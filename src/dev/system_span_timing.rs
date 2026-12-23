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
/// Frames in the recent window: what play costs now, without the loading before it.
const RECENT_FRAMES: usize = 240;
/// Slowest frames of play kept, and for how many frames each one counts.
const SLOW_RECENT_KEPT: usize = 20;
const SLOW_RECENT_AGE: u64 = 1200;
/// A frame slower than this (ms) is a "slow frame" (30 fps floor).
pub const SLOW_FRAME_MS: f32 = 1000.0 / 30.0;

/// Busy ms by system id ([`Book::names`]), grown as systems turn up; 0 = did not run.
type Row = Vec<f64>;

#[derive(Default)]
struct Book {
    /// System names by id. Rows are indexed by id: thousands of names hashed per frame, and a
    /// quarter million per dump, made the recorder itself the longest pause of a run.
    names: Vec<String>,
    ids: HashMap<String, u32>,
    /// Busy ms this frame per system.
    frame: Row,
    /// When the last frame was closed. Bevy's clock comes from the render world a frame or more late,
    /// so a frame timed by it was paired with another frame's systems.
    closed_at: Option<Instant>,
    /// Per system: (sum ms, frames it ran in).
    totals: Vec<(f64, u64)>,
    frames: u64,
    slow_frames: u64,
    slowest: Vec<SlowFrame>,
    /// The last [`RECENT_FRAMES`] frames: wall ms and busy ms per system.
    recent: std::collections::VecDeque<(f32, Row)>,
    /// Slowest frames of the last [`SLOW_RECENT_AGE`], slowest first.
    slow_recent: Vec<SlowFrame>,
}

impl Book {
    fn id(&mut self, name: String) -> u32 {
        if let Some(id) = self.ids.get(&name) {
            return *id;
        }
        let id = self.names.len() as u32;
        self.names.push(name.clone());
        self.ids.insert(name, id);
        id
    }

    fn add(&mut self, id: u32, ms: f64) {
        let i = id as usize;
        if self.frame.len() <= i {
            self.frame.resize(self.names.len().max(i + 1), 0.0);
        }
        self.frame[i] += ms;
    }

    /// The `n` costliest systems of a row, costliest first.
    fn top(&self, row: &[f64], n: usize) -> Vec<(String, f64)> {
        let mut best: Vec<(usize, f64)> = Vec::with_capacity(n + 1);
        for (i, &ms) in row.iter().enumerate() {
            if ms > 0.0 && (best.len() < n || best.last().is_some_and(|b| ms > b.1)) {
                best.insert(best.partition_point(|b| b.1 >= ms), (i, ms));
                best.truncate(n);
            }
        }
        best.into_iter().map(|(i, ms)| (self.names[i].clone(), ms)).collect()
    }

    fn slow_frame(&self, wall_ms: f32, row: &[f64]) -> SlowFrame {
        let top = self.top(row, SLOW_FRAME_TOP).into_iter().map(|(n, ms)| (n, ms as f32)).collect();
        SlowFrame { frame: self.frames, wall_ms, top }
    }
}

/// One slow frame and the systems that cost most in it.
#[derive(Clone, Debug)]
pub struct SlowFrame {
    pub frame: u64,
    pub wall_ms: f32,
    pub top: Vec<(String, f32)>,
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

struct SpanName(u32);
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
        // Commands a system queued run outside its own span, on the main thread.
        let commands = match attrs.metadata().name() {
            "system" => false,
            "system_commands" => true,
            _ => return,
        };
        let mut v = NameVisit(None);
        attrs.record(&mut v);
        if let (Some(name), Some(span)) = (v.0, ctx.span(id)) {
            let name = if commands { format!("{name} [commands]") } else { name };
            let id = BOOK.lock().ok().map(|mut book| book.get_or_insert_with(Book::default).id(name));
            if let Some(id) = id {
                span.extensions_mut().insert(SpanName(id));
            }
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
            book.get_or_insert_with(Book::default).add(name.0, ms);
        }
    }
}

/// `LogPlugin::custom_layer` hook.
pub fn system_span_layer(_app: &mut App) -> Option<BoxedLayer> {
    Some(Box::new(SystemSpanLayer))
}

/// Close the frame: everything since the last close, and the time that took, goes into the totals and
/// the slow-frame list.
pub fn roll_system_span_frame() {
    let now = Instant::now();
    let Ok(mut guard) = BOOK.lock() else {
        return;
    };
    let book = guard.get_or_insert_with(Book::default);
    let wall_ms = book.closed_at.replace(now).map_or(0.0, |t| (now - t).as_secs_f32() * 1000.0);
    let prev = std::mem::take(&mut book.frame);
    if !prev.is_empty() && wall_ms > 0.0 {
        book.frames += 1;
        if book.totals.len() < prev.len() {
            book.totals.resize(prev.len(), (0.0, 0));
        }
        for (t, ms) in book.totals.iter_mut().zip(&prev).filter(|(_, ms)| **ms > 0.0) {
            t.0 += ms;
            t.1 += 1;
        }
        if wall_ms > SLOW_FRAME_MS {
            book.slow_frames += 1;
            let worst_kept = book.slowest.iter().map(|f| f.wall_ms).fold(f32::INFINITY, f32::min);
            if book.slowest.len() < SLOW_FRAMES_KEPT || wall_ms > worst_kept {
                let slow = book.slow_frame(wall_ms, &prev);
                book.slowest.push(slow);
                book.slowest.sort_unstable_by(|a, b| b.wall_ms.total_cmp(&a.wall_ms));
                book.slowest.truncate(SLOW_FRAMES_KEPT);
            }
        }
        let frame = book.frames;
        book.slow_recent.retain(|f| frame - f.frame < SLOW_RECENT_AGE);
        if book.slow_recent.len() < SLOW_RECENT_KEPT || book.slow_recent.last().is_some_and(|f| wall_ms > f.wall_ms) {
            let slow = book.slow_frame(wall_ms, &prev);
            book.slow_recent.push(slow);
            book.slow_recent.sort_unstable_by(|a, b| b.wall_ms.total_cmp(&a.wall_ms));
            book.slow_recent.truncate(SLOW_RECENT_KEPT);
        }
        book.recent.push_back((wall_ms, prev));
        if book.recent.len() > RECENT_FRAMES {
            book.recent.pop_front();
        }
    }
}

/// Snapshot for the dump: `(frames, slow frames, per-system (name, avg ms per frame, max-share
/// frames ran), slowest frames)`, systems sorted by cost per frame, `limit` of them.
#[must_use]
pub fn system_span_snapshot(limit: usize) -> Option<(u64, u64, Vec<(String, f64, u64)>, Vec<SlowFrame>)> {
    let guard = BOOK.lock().ok()?;
    let book = guard.as_ref()?;
    let frames = book.frames.max(1);
    let sums: Row = book.totals.iter().map(|t| t.0).collect();
    let rows = book.top(&sums, limit).into_iter().map(|(n, sum)| {
        let hits = book.totals[book.ids[&n] as usize].1;
        (n, sum / frames as f64, hits)
    }).collect();
    Some((book.frames, book.slow_frames, rows, book.slowest.clone()))
}

/// The recent window: `(mean wall ms of the slower half, of the faster half, per-system (name, ms per
/// frame in the slower half, in the faster half))`, costliest first, `limit` of them. The difference
/// between the halves is what makes a frame slow.
#[must_use]
pub fn recent_span_snapshot(limit: usize) -> Option<(f32, f32, Vec<(String, f64, f64)>)> {
    let guard = BOOK.lock().ok()?;
    let book = guard.as_ref()?;
    let mut frames: Vec<_> = book.recent.iter().collect();
    if frames.len() < 2 {
        return None;
    }
    frames.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let (slow, fast) = frames.split_at(frames.len() / 2);
    let wall = |f: &[&(f32, Row)]| f.iter().map(|x| x.0).sum::<f32>() / f.len() as f32;
    let mean = |f: &[&(f32, Row)]| {
        let mut sum = vec![0.0; book.names.len()];
        for (_, row) in f {
            for (s, ms) in sum.iter_mut().zip(row) {
                *s += ms;
            }
        }
        sum.iter_mut().for_each(|s| *s /= f.len() as f64);
        sum
    };
    let (in_slow, in_fast) = (mean(slow), mean(fast));
    let rows = book.top(&in_slow, limit).into_iter().map(|(n, ms)| {
        let fast = in_fast[book.ids[&n] as usize];
        (n, ms, fast)
    }).collect();
    Some((wall(slow), wall(fast), rows))
}

/// The last `frames` frames in order: wall ms and the `top` costliest systems of each.
#[must_use]
pub fn last_frames_snapshot(frames: usize, top: usize) -> Vec<(f32, Vec<(String, f64)>)> {
    let Ok(guard) = BOOK.lock() else {
        return Vec::new();
    };
    let Some(book) = guard.as_ref() else {
        return Vec::new();
    };
    let skip = book.recent.len().saturating_sub(frames);
    book.recent
        .iter()
        .skip(skip)
        .map(|(wall, row)| (*wall, book.top(row, top)))
        .collect()
}

/// The slowest frames of play lately, slowest first, each with its costliest systems.
#[must_use]
pub fn slowest_recent_snapshot() -> Vec<(f32, Vec<(String, f32)>)> {
    BOOK.lock()
        .ok()
        .and_then(|b| b.as_ref().map(|b| b.slow_recent.iter().map(|f| (f.wall_ms, f.top.clone())).collect()))
        .unwrap_or_default()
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
        let book = guard.as_ref().unwrap();
        assert!(book.frame[book.ids["alpha"] as usize] >= 6.0);
        assert!(!book.ids.contains_key("beta"));
    }

    #[test]
    fn the_costliest_systems_come_first_and_idle_ones_are_left_out() {
        let mut book = Book::default();
        for (name, ms) in [("a", 1.0), ("b", 5.0), ("c", 0.0), ("d", 3.0), ("a", 3.5)] {
            let id = book.id(name.into());
            book.add(id, ms);
        }
        let top = |n| book.top(&book.frame, n);
        assert_eq!(top(2), [("b".to_owned(), 5.0), ("a".to_owned(), 4.5)]);
        assert_eq!(top(9).len(), 3);
    }
}
