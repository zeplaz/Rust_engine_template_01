//! Per-system frame-time attribution (feature `perf_spans`, which turns on `bevy/trace`).
//!
//! `PerfScope` labels cover a few hand-picked systems; most of a slow frame was "unscoped". With
//! `bevy/trace` every system run (main and render world) is a `system` span carrying its name. This
//! tracing layer sums each span's busy time per system name, and [`roll_system_span_frame`] closes
//! a frame: totals for the dump (`system_span_ms`) and the costliest systems of the slowest frames.
//! Times are CPU time summed over worker threads, so they can add up to more than the frame.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use bevy::log::tracing_subscriber::layer::Context;
use bevy::log::tracing_subscriber::registry::LookupSpan;
use bevy::log::tracing_subscriber::Layer;
use bevy::log::BoxedLayer;
use bevy::prelude::*;
use tracing::field::{Field, Visit};
use tracing::{span, Subscriber};

/// Systems kept per slow frame.
const SLOW_FRAME_TOP: usize = 8;
/// Slow frames kept (the slowest ones).
const SLOW_FRAMES_KEPT: usize = 6;
/// A frame slower than this (ms) is a "slow frame" (30 fps floor).
pub const SLOW_FRAME_MS: f32 = 1000.0 / 30.0;

#[derive(Default)]
struct Book {
    /// Busy ms this frame per system.
    frame: HashMap<String, f64>,
    /// Previous frame's table, waiting for its wall time (known one frame later).
    prev: HashMap<String, f64>,
    /// name -> (sum ms, frames it ran in).
    totals: HashMap<String, (f64, u64)>,
    frames: u64,
    slow_frames: u64,
    slowest: Vec<SlowFrame>,
}

/// One slow frame and the systems that cost most in it.
#[derive(Clone, Debug)]
pub struct SlowFrame {
    pub frame: u64,
    pub wall_ms: f32,
    pub top: Vec<(String, f32)>,
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

struct SpanName(String);
struct Entered(Instant);

struct NameVisit(Option<String>);

impl Visit for NameVisit {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "name" {
            self.0 = Some(value.to_owned());
        }
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "name" && self.0.is_none() {
            self.0 = Some(format!("{value:?}").trim_matches('"').to_owned());
        }
    }
}

/// Tracing layer: busy time of `system` spans by system name.
pub struct SystemSpanLayer;

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for SystemSpanLayer {
    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        if attrs.metadata().name() != "system" {
            return;
        }
        let mut v = NameVisit(None);
        attrs.record(&mut v);
        if let (Some(name), Some(span)) = (v.0, ctx.span(id)) {
            span.extensions_mut().insert(SpanName(name));
        }
    }

    fn on_enter(&self, id: &span::Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            let mut ext = span.extensions_mut();
            if ext.get_mut::<SpanName>().is_some() {
                ext.replace(Entered(Instant::now()));
            }
        }
    }

    fn on_exit(&self, id: &span::Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let ext = span.extensions();
        let (Some(name), Some(at)) = (ext.get::<SpanName>(), ext.get::<Entered>()) else {
            return;
        };
        let ms = at.0.elapsed().as_secs_f64() * 1000.0;
        if let Ok(mut book) = BOOK.lock() {
            *book.get_or_insert_with(Book::default).frame.entry(name.0.clone()).or_default() += ms;
        }
    }
}

/// `LogPlugin::custom_layer` hook.
pub fn system_span_layer(_app: &mut App) -> Option<BoxedLayer> {
    Some(Box::new(SystemSpanLayer))
}

/// Close the frame: fold the previous frame (now that its wall time is known) into the totals and
/// the slow-frame list, and start a new one.
pub fn roll_system_span_frame(time: Res<Time<Real>>) {
    let wall_ms = time.delta_secs() * 1000.0;
    let Ok(mut guard) = BOOK.lock() else {
        return;
    };
    let book = guard.get_or_insert_with(Book::default);
    let prev = std::mem::take(&mut book.prev);
    if !prev.is_empty() {
        book.frames += 1;
        for (name, ms) in &prev {
            let t = book.totals.entry(name.clone()).or_default();
            t.0 += ms;
            t.1 += 1;
        }
        if wall_ms > SLOW_FRAME_MS {
            book.slow_frames += 1;
            let worst_kept = book.slowest.iter().map(|f| f.wall_ms).fold(f32::INFINITY, f32::min);
            if book.slowest.len() < SLOW_FRAMES_KEPT || wall_ms > worst_kept {
                let mut top: Vec<(String, f32)> = prev.into_iter().map(|(n, ms)| (n, ms as f32)).collect();
                top.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
                top.truncate(SLOW_FRAME_TOP);
                book.slowest.push(SlowFrame { frame: book.frames, wall_ms, top });
                book.slowest.sort_unstable_by(|a, b| b.wall_ms.total_cmp(&a.wall_ms));
                book.slowest.truncate(SLOW_FRAMES_KEPT);
            }
        }
    }
    book.prev = std::mem::take(&mut book.frame);
}

/// Snapshot for the dump: `(frames, slow frames, per-system (name, avg ms per frame, max-share
/// frames ran), slowest frames)`, systems sorted by cost per frame, `limit` of them.
#[must_use]
pub fn system_span_snapshot(limit: usize) -> Option<(u64, u64, Vec<(String, f64, u64)>, Vec<SlowFrame>)> {
    let guard = BOOK.lock().ok()?;
    let book = guard.as_ref()?;
    let frames = book.frames.max(1);
    let mut rows: Vec<(String, f64, u64)> =
        book.totals.iter().map(|(n, (sum, hits))| (n.clone(), sum / frames as f64, *hits)).collect();
    rows.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
    rows.truncate(limit);
    Some((book.frames, book.slow_frames, rows, book.slowest.clone()))
}

/// Main-world asset churn: images / meshes added or modified per frame. Every modified image is
/// re-uploaded and every modified mesh re-allocated in the render world (`prepare_assets`,
/// `allocate_and_free_meshes`), so an asset rewritten every frame with the same content is
/// needless GPU traffic. Counts by asset; the dump names the worst images by texture label.
#[derive(Resource, Default, Debug)]
pub struct AssetChurnBook {
    pub frames: u64,
    pub image_modified: u64,
    pub image_added: u64,
    pub mesh_modified: u64,
    pub mesh_added: u64,
    pub by_image: HashMap<AssetId<Image>, u64>,
    pub by_mesh: HashMap<AssetId<Mesh>, u64>,
}

/// Count this frame's image / mesh asset events into [`AssetChurnBook`].
pub fn count_asset_churn(
    mut images: MessageReader<AssetEvent<Image>>,
    mut meshes: MessageReader<AssetEvent<Mesh>>,
    mut book: ResMut<AssetChurnBook>,
) {
    book.frames += 1;
    for ev in images.read() {
        match ev {
            AssetEvent::Modified { id } => {
                book.image_modified += 1;
                *book.by_image.entry(*id).or_default() += 1;
            }
            AssetEvent::Added { id } => {
                book.image_added += 1;
                *book.by_image.entry(*id).or_default() += 1;
            }
            _ => {}
        }
    }
    for ev in meshes.read() {
        match ev {
            AssetEvent::Modified { id } => {
                book.mesh_modified += 1;
                *book.by_mesh.entry(*id).or_default() += 1;
            }
            AssetEvent::Added { id } => {
                book.mesh_added += 1;
                *book.by_mesh.entry(*id).or_default() += 1;
            }
            _ => {}
        }
    }
}

pub struct SystemSpanTimingPlugin;

impl Plugin for SystemSpanTimingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AssetChurnBook>()
            .add_systems(Last, (roll_system_span_frame, count_asset_churn));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::log::tracing_subscriber::prelude::*;

    #[test]
    fn system_spans_are_summed_by_name() {
        let subscriber = bevy::log::tracing_subscriber::registry().with(SystemSpanLayer);
        tracing::subscriber::with_default(subscriber, || {
            let a = tracing::info_span!("system", name = "alpha");
            for _ in 0..3 {
                let _e = a.enter();
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let other = tracing::info_span!("not_a_system", name = "beta");
            let _e = other.enter();
        });
        let guard = BOOK.lock().unwrap();
        let frame = &guard.as_ref().unwrap().frame;
        assert!(frame.get("alpha").copied().unwrap_or(0.0) >= 6.0);
        assert!(!frame.contains_key("beta"));
    }
}
