//! RD-9 road and rail look (PLAN-ROADS-v1): how a committed line is drawn — presentation only.
//!
//! - Roads: ribbon width from tier and lanes, colour per tier; a motorway gets a median strip.
//! - State tints over the tier colour: flooded (blue), buried / blocked (rust), congested (amber),
//!   muddy (dark brown, unpaved tiers in wet ground).
//! - Rail: a ballast bed, two rails and sleeper ticks across the bed.
//! - Worn ground (RD-5) tints its tiles by how worn it is, before it becomes a track.
//!
//! Lines are emitted as [`PathLineRequest`]s with a [`PathLook`] (colour + sideways offset +
//! overlay flag); the 2D and 3D path layers draw them unchanged otherwise.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

pub use super::visual_authority::RoadProfile;
use super::corridor_network::CorridorSegment;
use super::visual_authority::{PathLineRequest, PathLook, VisualPathKind, ZoneTileRequest};
use super::way_in::ground_jobs::{road_crews::RoadJob, GroundJobsFrame};
use crate::gui::UiRgba;
use crate::infrastructure::RoadTier;
use crate::strategic::BuildSiteTile;

/// What a road stretch looks like right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoadState {
    pub flooded: bool,
    pub blocked: bool,
    pub congested: bool,
    pub muddy: bool,
    /// Washed out or blast-broken surface (RD-10), short of closed.
    pub damaged: bool,
    /// Broken through by a flood (RD-10 washed out): bare, scoured earth until rebuilt.
    pub washed_out: bool,
}

/// Ribbon width (path units, same scale as the old fixed 8) for a tier and lane count.
#[must_use]
pub fn tier_width(tier: RoadTier, lanes: u8) -> f32 {
    let per_lane = match tier {
        RoadTier::Track => 2.0,
        RoadTier::Dirt => 2.6,
        RoadTier::Gravel => 3.0,
        RoadTier::Paved => 3.6,
        RoadTier::Concrete => 3.8,
        RoadTier::Motorway => 3.8,
    };
    per_lane * f32::from(lanes.max(1)) + if tier == RoadTier::Motorway { 2.0 } else { 0.8 }
}

/// Base colour of a tier.
#[must_use]
pub fn tier_color(tier: RoadTier) -> UiRgba {
    match tier {
        RoadTier::Track => UiRgba::from_rgba_unmultiplied(150, 122, 86, 200),
        RoadTier::Dirt => UiRgba::from_rgba_unmultiplied(122, 92, 60, 225),
        RoadTier::Gravel => UiRgba::from_rgba_unmultiplied(150, 144, 128, 230),
        RoadTier::Paved => UiRgba::from_rgba_unmultiplied(58, 60, 66, 235),
        RoadTier::Concrete => UiRgba::from_rgba_unmultiplied(160, 160, 156, 235),
        RoadTier::Motorway => UiRgba::from_rgba_unmultiplied(44, 46, 54, 240),
    }
}

fn mix(a: UiRgba, b: UiRgba, t: f32) -> UiRgba {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    UiRgba { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: a.a.max(b.a) }
}

/// Tier colour with the stretch's state over it (worst state wins).
#[must_use]
pub fn road_color(tier: RoadTier, state: RoadState) -> UiRgba {
    let base = tier_color(tier);
    if state.washed_out {
        // The surface is gone: wet scoured earth with the road's own colour only as a trace.
        mix(base, UiRgba::from_rgba_unmultiplied(92, 70, 48, 235), 0.85)
    } else if state.flooded {
        mix(base, UiRgba::from_rgba_unmultiplied(50, 110, 210, 240), 0.7)
    } else if state.blocked {
        mix(base, UiRgba::from_rgba_unmultiplied(150, 60, 30, 240), 0.7)
    } else if state.congested {
        mix(base, UiRgba::from_rgba_unmultiplied(235, 160, 40, 240), 0.55)
    } else if state.damaged {
        mix(base, UiRgba::from_rgba_unmultiplied(95, 85, 75, 235), 0.6)
    } else if state.muddy {
        mix(base, UiRgba::from_rgba_unmultiplied(70, 50, 30, 235), 0.5)
    } else {
        base
    }
}

pub(super) fn centre(t: BuildSiteTile) -> Vec3 {
    Vec3::new(t.x as f32 + 0.5, 0.0, t.z as f32 + 0.5)
}

fn line(kind: VisualPathKind, a: Vec3, b: Vec3, width: f32, look: PathLook) -> PathLineRequest {
    PathLineRequest { kind, start: a, end: b, width, valid: true, slope_ok: true, committed: true, look }
}

/// The lines one committed road stretch draws as.
#[must_use]
pub fn road_stretch_lines(a: BuildSiteTile, b: BuildSiteTile, tier: RoadTier, lanes: u8, state: RoadState) -> Vec<PathLineRequest> {
    road_lines_between(centre(a), centre(b), tier, lanes, state)
}

/// [`road_stretch_lines`] between any two points.
#[must_use]
pub fn road_lines_between(pa: Vec3, pb: Vec3, tier: RoadTier, lanes: u8, state: RoadState) -> Vec<PathLineRequest> {
    let mut out = vec![line(
        VisualPathKind::Road,
        pa,
        pb,
        tier_width(tier, lanes),
        PathLook { color: Some(road_color(tier, state)), road: Some(RoadProfile { tier, lanes }), ..default() },
    )];
    if tier == RoadTier::Motorway {
        // Median strip between the two carriageways.
        out.push(line(
            VisualPathKind::Road,
            pa,
            pb,
            1.0,
            PathLook { color: Some(UiRgba::from_rgba_unmultiplied(70, 110, 60, 240)), overlay: true, ..default() },
        ));
    }
    out
}

/// How far a road or railway being built has got at one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildStage {
    /// Pegged out: only the strip shows.
    Marked,
    /// Graded to bare earth.
    Levelled,
    /// Loose material spread on it.
    Laid,
    /// Rolled, or the track is tamped: it looks as it will stay.
    Finished,
}

/// Pieces `(from, to, stage)` of the stretch from `d0` to `d1` (shares of the whole line).
#[must_use]
pub fn stage_pieces(d0: f32, d1: f32, job: &RoadJob) -> Vec<(f32, f32, BuildStage)> {
    let ends = [
        (job.rolled, BuildStage::Finished),
        (job.laid, BuildStage::Laid),
        (job.levelled, BuildStage::Levelled),
        (1.0, BuildStage::Marked),
    ];
    let (mut from, mut out) = (d0, Vec::new());
    for (end, stage) in ends {
        let to = if stage == BuildStage::Marked { d1 } else { end.min(d1) };
        if to > from + 1e-5 {
            out.push((from, to, stage));
            from = to;
        }
    }
    out
}

/// The strip of a stretch still being built, `None` once it is finished. `full` is the colour it
/// will have.
#[must_use]
pub fn stage_line(a: Vec3, b: Vec3, stage: BuildStage, lanes: u8, full: UiRgba) -> Option<PathLineRequest> {
    let (tier, lanes, color) = match stage {
        BuildStage::Marked => (RoadTier::Track, 1, UiRgba::from_rgba_unmultiplied(134, 122, 78, 150)),
        BuildStage::Levelled => (RoadTier::Dirt, lanes, UiRgba::from_rgba_unmultiplied(216, 132, 74, 245)),
        BuildStage::Laid => (RoadTier::Dirt, lanes, mix(full, UiRgba::from_rgba_unmultiplied(232, 226, 210, 245), 0.92)),
        BuildStage::Finished => return None,
    };
    let look = PathLook { color: Some(color), road: Some(RoadProfile { tier, lanes }), ..default() };
    Some(line(VisualPathKind::Road, a, b, tier_width(tier, lanes), look))
}

/// Ballast colour, rail colour, sleeper colour.
pub const BALLAST: UiRgba = UiRgba { r: 112, g: 104, b: 96, a: 235 };
const RAIL: UiRgba = UiRgba { r: 40, g: 40, b: 44, a: 255 };
const SLEEPER: UiRgba = UiRgba { r: 92, g: 70, b: 48, a: 245 };
/// Rail gauge offset from the centre line (tile units) and sleeper spacing (tiles).
const RAIL_OFFSET: f32 = 0.11;
const SLEEPER_EVERY: f32 = 0.5;

/// The lines one committed rail stretch draws as: ballast, sleepers, two rails.
#[must_use]
pub fn rail_stretch_lines(a: BuildSiteTile, b: BuildSiteTile, state: RoadState) -> Vec<PathLineRequest> {
    rail_lines_between(centre(a), centre(b), state)
}

/// [`rail_stretch_lines`] between any two points.
#[must_use]
pub fn rail_lines_between(pa: Vec3, pb: Vec3, state: RoadState) -> Vec<PathLineRequest> {
    let ballast = if state.flooded || state.blocked { road_color(RoadTier::Gravel, state) } else { BALLAST };
    let mut out = vec![line(VisualPathKind::Rail, pa, pb, 6.0, PathLook { color: Some(ballast), ..default() })];
    let d = Vec2::new(pb.x - pa.x, pb.z - pa.z);
    let len = d.length();
    if len > 1e-3 {
        let (dir, perp) = (d / len, Vec2::new(-d.y, d.x) / len);
        let n = (len / SLEEPER_EVERY).floor() as usize;
        for i in 0..=n {
            let c = Vec2::new(pa.x, pa.z) + dir * (i as f32 * SLEEPER_EVERY).min(len);
            let (s0, s1) = (c - perp * 0.2, c + perp * 0.2);
            out.push(line(
                VisualPathKind::Rail,
                Vec3::new(s0.x, 0.0, s0.y),
                Vec3::new(s1.x, 0.0, s1.y),
                0.9,
                PathLook { color: Some(SLEEPER), overlay: true, ..default() },
            ));
        }
    }
    for side in [-RAIL_OFFSET, RAIL_OFFSET] {
        out.push(line(VisualPathKind::Rail, pa, pb, 0.5, PathLook { color: Some(RAIL), offset: side, overlay: true, ..default() }));
    }
    out
}

/// What one band of a road cross-section is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadBandKind {
    /// The carriageway (takes the stretch's state tint).
    Surface,
    /// Hard or soft shoulder outside the carriageway.
    Shoulder,
    /// Kerb / verge edge on paved tiers.
    Kerb,
    /// Motorway central reserve.
    Median,
    /// Crash barrier down the middle of the median.
    Barrier,
    /// Solid edge line along the carriageway.
    EdgeLine,
    /// Centre line (solid where two lanes or more run each way, dashed below).
    CentreLine,
    /// Dashed line between lanes running the same way.
    LaneLine,
}

impl RoadBandKind {
    /// Painted on top of the surface (drawn a little above it).
    #[must_use]
    pub fn is_marking(self) -> bool {
        matches!(self, Self::Barrier | Self::EdgeLine | Self::CentreLine | Self::LaneLine)
    }
}

/// One band across a road: from `lo_m` to `hi_m` metres left of the centre line (negative =
/// right). `dash` is `(paint, period)` metres along the road for dashed lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadBand {
    pub lo_m: f32,
    pub hi_m: f32,
    pub kind: RoadBandKind,
    pub dash: Option<(f32, f32)>,
}

/// Painted line width (metres). Wider than real paint (0.15 m) so it reads at map zoom on a
/// 16 m tile.
pub const MARKING_M: f32 = 0.45;
/// Dashed lines: 3 m of paint every 8 m.
pub const DASH_M: (f32, f32) = (3.0, 8.0);

/// Shoulder width (metres, each side) inside the tier's [`tier_width`].
fn shoulder_m(tier: RoadTier) -> f32 {
    match tier {
        RoadTier::Track => 0.3,
        RoadTier::Dirt => 0.4,
        RoadTier::Gravel => 0.5,
        RoadTier::Paved | RoadTier::Concrete => 0.6,
        RoadTier::Motorway => 1.2,
    }
}

fn paved(tier: RoadTier) -> bool {
    matches!(tier, RoadTier::Paved | RoadTier::Concrete | RoadTier::Motorway)
}

/// The tier's cross-section, spanning exactly [`tier_width`]: surface, shoulders and (paved tiers)
/// kerbs first, then the markings over them. Gravel or better with 2+ lanes gets a centre line;
/// paved tiers get edge lines; a motorway is two carriageways either side of a median with a
/// barrier, lane lines between same-way lanes.
#[must_use]
pub fn road_cross_section(tier: RoadTier, lanes: u8) -> Vec<RoadBand> {
    let lanes = lanes.max(1);
    let half = tier_width(tier, lanes) * 0.5;
    let sh = shoulder_m(tier);
    let kerb = if paved(tier) { 0.3 } else { 0.0 };
    // Carriageway edge, measured from the centre line.
    let edge = half - sh - kerb;
    let band = |a: f32, b: f32, kind| RoadBand { lo_m: a.min(b), hi_m: a.max(b), kind, dash: None };
    let line = |at: f32, kind, dash| RoadBand { lo_m: at - MARKING_M * 0.5, hi_m: at + MARKING_M * 0.5, kind, dash };
    let mut out = Vec::new();
    for s in [-1.0_f32, 1.0] {
        out.push(band(s * edge, s * (edge + sh), RoadBandKind::Shoulder));
        if kerb > 0.0 {
            out.push(band(s * (half - kerb), s * half, RoadBandKind::Kerb));
        }
    }
    if tier == RoadTier::Motorway {
        let med = 1.0;
        out.push(band(-med, med, RoadBandKind::Median));
        out.push(band(med, edge, RoadBandKind::Surface));
        out.push(band(-edge, -med, RoadBandKind::Surface));
        out.push(line(0.0, RoadBandKind::Barrier, None));
        let per_side = (lanes / 2).max(1);
        let lane_w = (edge - med) / f32::from(per_side);
        for s in [-1.0_f32, 1.0] {
            out.push(line(s * (med + MARKING_M * 0.5), RoadBandKind::EdgeLine, None));
            out.push(line(s * (edge - MARKING_M * 0.5), RoadBandKind::EdgeLine, None));
            for k in 1..per_side {
                out.push(line(s * (med + lane_w * f32::from(k)), RoadBandKind::LaneLine, Some(DASH_M)));
            }
        }
        return out;
    }
    out.push(band(-edge, edge, RoadBandKind::Surface));
    if paved(tier) {
        for s in [-1.0_f32, 1.0] {
            out.push(line(s * (edge - MARKING_M * 0.5), RoadBandKind::EdgeLine, None));
        }
    }
    if lanes >= 2 && !matches!(tier, RoadTier::Track | RoadTier::Dirt) {
        let lane_w = 2.0 * edge / f32::from(lanes);
        for k in 1..lanes {
            let at = -edge + lane_w * f32::from(k);
            if at.abs() < 1e-3 {
                let dash = if lanes >= 4 { None } else { Some(DASH_M) };
                out.push(line(at, RoadBandKind::CentreLine, dash));
            } else {
                out.push(line(at, RoadBandKind::LaneLine, Some(DASH_M)));
            }
        }
    }
    out
}

/// Colour of one band. `surface` is the stretch's carriageway colour ([`road_color`]): shoulders,
/// kerbs and median are shaded from it, and markings fade into it when the stretch carries a
/// state tint (flooded, blocked, congested, damaged, muddy), so the tint reads across the road.
#[must_use]
pub fn road_band_color(tier: RoadTier, kind: RoadBandKind, surface: UiRgba) -> UiRgba {
    let rgb = |r, g, b| UiRgba::from_rgba_unmultiplied(r, g, b, 255);
    let tinted = surface != tier_color(tier);
    let paint = if paved(tier) { rgb(232, 232, 222) } else { rgb(206, 200, 184) };
    let c = match kind {
        RoadBandKind::Surface => return surface,
        RoadBandKind::Shoulder if paved(tier) => mix(surface, rgb(128, 126, 120), 0.4),
        RoadBandKind::Shoulder => mix(surface, rgb(96, 82, 58), 0.4),
        RoadBandKind::Kerb => mix(surface, rgb(186, 184, 176), 0.75),
        RoadBandKind::Median => mix(surface, rgb(74, 108, 60), 0.85),
        RoadBandKind::Barrier => rgb(176, 176, 170),
        RoadBandKind::EdgeLine | RoadBandKind::CentreLine | RoadBandKind::LaneLine if tinted => mix(paint, surface, 0.6),
        RoadBandKind::EdgeLine | RoadBandKind::CentreLine | RoadBandKind::LaneLine => paint,
    };
    UiRgba { a: surface.a.max(215), ..c }
}

/// 3D rail cross-section (metres from the centre line): ballast bed bottom / top half widths and
/// height; sleeper half length, thickness along the track and spacing; rail half gauge and head
/// width. Gauge and head are wider than real (0.72 m, 0.07 m) so they read on a 16 m tile.
pub const RAIL_BALLAST_BOTTOM_M: f32 = 3.2;
pub const RAIL_BALLAST_TOP_M: f32 = 2.0;
pub const RAIL_BALLAST_HEIGHT_M: f32 = 0.45;
pub const RAIL_SLEEPER_HALF_M: f32 = 1.5;
pub const RAIL_SLEEPER_ALONG_M: f32 = 0.5;
pub const RAIL_SLEEPER_EVERY_M: f32 = 1.6;
pub const RAIL_HALF_GAUGE_M: f32 = 0.85;
pub const RAIL_HEAD_M: f32 = 0.28;
/// 3D sleeper and rail colours.
pub const RAIL_SLEEPER_COLOR: UiRgba = SLEEPER;
pub const RAIL_STEEL_COLOR: UiRgba = UiRgba { r: 128, g: 124, b: 120, a: 255 };

/// Worn ground (RD-5) as a tint on its tiles, stronger the closer it is to becoming a track.
#[must_use]
pub fn wear_tiles(wear: &std::collections::HashMap<IVec2, f32>, passes_to_form: f32) -> Vec<ZoneTileRequest> {
    let mut v: Vec<(IVec2, f32)> = wear.iter().filter(|(_, w)| **w >= passes_to_form * 0.25).map(|(t, w)| (*t, *w)).collect();
    v.sort_by_key(|(t, _)| (t.x, t.y));
    v.into_iter()
        .map(|(t, w)| {
            let k = (w / passes_to_form).clamp(0.25, 1.0);
            ZoneTileRequest {
                center: Vec3::new(t.x as f32 + 0.5, 0.0, t.y as f32 + 0.5),
                color: UiRgba::from_rgba_unmultiplied(120, 96, 64, (40.0 + 110.0 * k) as u8),
            }
        })
        .collect()
}

/// Debris closes this stretch to trucks, by the routes' own rule: rubble or a crater under an open
/// bridge deck does not. Only stretches with debris at an end pay for the route check.
#[must_use]
pub(crate) fn debris_closes_road(
    debris: Option<&crate::economy::logistics::debris_block::DebrisRouteBlockBook>,
    bridges: Option<&crate::construction::bridges::BridgeBook>,
    directory: Option<&crate::systems::transport::TransportEdgeDirectory>,
    id: crate::systems::transport::TransportEdgeId,
) -> bool {
    use crate::economy::logistics::routes::{debris_blocks_route_edge, route_edge_cost_with_nav};
    debris_blocks_route_edge(debris, directory, id)
        && route_edge_cost_with_nav(None, None, None, directory, None, debris, bridges, None, 0, id).is_infinite()
}

/// Road condition inputs (read only; each owner publishes its own).
#[derive(SystemParam)]
pub struct RoadLookReads<'w, 's> {
    directory: Option<Res<'w, crate::systems::transport::TransportEdgeDirectory>>,
    flood: Option<Res<'w, crate::systems::water::FloodRouteBlockBook>>,
    debris: Option<Res<'w, crate::economy::logistics::debris_block::DebrisRouteBlockBook>>,
    bridges: Option<Res<'w, crate::construction::bridges::BridgeBook>>,
    flow: Option<Res<'w, crate::economy::logistics::road_flow::RoadFlowBook>>,
    wear: Option<Res<'w, crate::economy::logistics::track_wear::TrackWearBook>>,
    condition: Option<Res<'w, crate::economy::logistics::road_condition::RoadConditionBook>>,
    crews: Option<Res<'w, GroundJobsFrame>>,
    weather: Query<'w, 's, (&'static crate::terrain::generation::Chunk, &'static crate::systems::weather::ChunkWeather)>,
}

impl RoadLookReads<'_, '_> {
    /// State of the road stretch `a → b` of a `tier` road.
    #[must_use]
    pub fn state(&self, a: BuildSiteTile, b: BuildSiteTile, tier: RoadTier) -> RoadState {
        let dir = self.directory.as_deref();
        let id = dir.and_then(|d| super::find_edge_id_for_segment(d, a, b));
        let flooded = id.is_some_and(|id| crate::economy::logistics::routes::flood_blocks_route_edge(self.flood.as_deref(), dir, id));
        let blocked = id.is_some_and(|id| debris_closes_road(self.debris.as_deref(), self.bridges.as_deref(), dir, id));
        let congested = id.is_some_and(|id| self.flow.as_deref().and_then(|f| f.by_edge.get(&id)).is_some_and(|f| f.vc() > 0.8));
        let unpaved = matches!(tier, RoadTier::Track | RoadTier::Dirt | RoadTier::Gravel);
        let muddy = unpaved && {
            let mid = IVec2::new(((a.x + b.x) / 2) as i32, ((a.z + b.z) / 2) as i32);
            let chunk = mid.div_euclid(IVec2::splat(crate::terrain::world_scale_contract::CHUNK_TILES_SIM as i32));
            let wet = crate::infrastructure::road_tier_table().offroad.mud_from_moisture;
            self.weather.iter().any(|(c, w)| c.coord == chunk && w.soil_moisture > wet)
        };
        let condition = self.condition.as_deref();
        let muddy = muddy || id.is_some_and(|id| condition.is_some_and(|c| c.muddy(id)));
        let damaged = id.is_some_and(|id| condition.is_some_and(|c| c.damage(id) >= 0.3));
        let washed_out = id.is_some_and(|id| condition.is_some_and(|c| c.washed_out(id)));
        RoadState { flooded, blocked, congested, muddy, damaged, washed_out }
    }

    /// The stretch `a → b` of `seg` cut where the stages of building it have got to; `None` when it
    /// is finished, or a bridge carries it (that stands whole or not at all).
    #[must_use]
    pub fn building(&self, seg: &CorridorSegment, a: BuildSiteTile, b: BuildSiteTile) -> Option<Vec<(Vec3, Vec3, BuildStage)>> {
        let job = self.crews.as_deref()?.roads.get(&seg.id)?;
        let (pa, pb) = (centre(a), centre(b));
        let (qa, qb) = (Vec2::new(pa.x, pa.z), Vec2::new(pb.x, pb.z));
        if self.bridges.as_deref().is_some_and(|book| book.bridges.iter().any(|r| r.segment_id == seg.id && r.overlaps(qa, qb))) {
            return None;
        }
        let step = |w: (BuildSiteTile, BuildSiteTile)| centre(w.0).distance(centre(w.1));
        let whole: f32 = seg.spans().map(step).sum();
        let before: f32 = seg.spans().take_while(|w| *w != (a, b)).map(step).sum();
        let own = pa.distance(pb);
        if whole <= 0.0 || own <= 0.0 || before >= whole {
            return None;
        }
        // Half a tile is as fine as it is drawn: the road is not meshed anew every second.
        let snap = |share: f32| if share >= 1.0 - 1e-4 { 1.0 } else { (share * whole * 2.0).floor() / (whole * 2.0) };
        let drawn = RoadJob { levelled: snap(job.levelled), laid: snap(job.laid), rolled: snap(job.rolled), ..job.clone() };
        let at = |share: f32| pa.lerp(pb, ((share * whole - before) / own).clamp(0.0, 1.0));
        let (from, to) = (before / whole, (before + own) / whole);
        if job.backwards {
            let pieces = stage_pieces(1.0 - to, 1.0 - from, &drawn);
            return Some(pieces.into_iter().rev().map(|(from, to, stage)| (at(1.0 - to), at(1.0 - from), stage)).collect());
        }
        Some(stage_pieces(from, to, &drawn).into_iter().map(|(from, to, stage)| (at(from), at(to), stage)).collect())
    }

    /// What building `seg` has got to; `None` once it is finished.
    #[must_use]
    pub fn progress(&self, seg: &CorridorSegment) -> Option<String> {
        self.crews.as_deref()?.roads.get(&seg.id).map(RoadJob::label)
    }

    /// Worn-ground tint tiles.
    #[must_use]
    pub fn wear_tiles(&self) -> Vec<ZoneTileRequest> {
        let to_form = crate::infrastructure::road_tier_table().worn_tracks.passes_to_form;
        self.wear.as_deref().map(|w| wear_tiles(&w.wear, to_form)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wider_tiers_and_more_lanes_draw_wider_and_each_tier_has_its_colour() {
        assert!(tier_width(RoadTier::Track, 1) < tier_width(RoadTier::Paved, 2));
        assert!(tier_width(RoadTier::Paved, 2) < tier_width(RoadTier::Motorway, 4));
        assert_ne!(tier_color(RoadTier::Gravel), tier_color(RoadTier::Paved));
        assert_eq!(road_stretch_lines(BuildSiteTile { x: 0, z: 0 }, BuildSiteTile { x: 8, z: 0 }, RoadTier::Motorway, 4, RoadState::default()).len(), 2, "motorway median");
    }

    #[test]
    fn a_road_being_built_shows_every_stage_in_order_and_without_gaps() {
        let line = crate::construction::way_in::ground_jobs::road_crews::RoadJob { levelled: 0.8, laid: 0.5, rolled: 0.2, ..Default::default() };
        let whole = stage_pieces(0.0, 1.0, &line);
        assert_eq!(whole.iter().map(|p| p.2).collect::<Vec<_>>(), [BuildStage::Finished, BuildStage::Laid, BuildStage::Levelled, BuildStage::Marked]);
        assert!(whole.windows(2).all(|w| w[0].1 == w[1].0) && whole[0].0 == 0.0 && whole[3].1 == 1.0);
        assert_eq!(stage_pieces(0.3, 0.4, &line), [(0.3, 0.4, BuildStage::Laid)], "a stretch inside one stage");
        let full = tier_color(RoadTier::Paved);
        let colours: Vec<_> = [BuildStage::Marked, BuildStage::Levelled, BuildStage::Laid]
            .map(|s| stage_line(Vec3::ZERO, Vec3::X, s, 2, full).expect("drawn").look.color)
            .into();
        assert!(colours[0] != colours[1] && colours[1] != colours[2] && colours[2] != Some(full));
    }

    #[test]
    fn states_tint_the_road() {
        let base = road_color(RoadTier::Gravel, RoadState::default());
        for s in [
            RoadState { flooded: true, ..default() },
            RoadState { blocked: true, ..default() },
            RoadState { congested: true, ..default() },
            RoadState { muddy: true, ..default() },
            RoadState { damaged: true, ..default() },
            RoadState { washed_out: true, ..default() },
        ] {
            assert_ne!(road_color(RoadTier::Gravel, s), base, "{s:?}");
        }
        let flooded = road_color(RoadTier::Gravel, RoadState { flooded: true, ..default() });
        assert!(flooded.b > flooded.r, "flooded reads blue");
    }

    #[test]
    fn rail_is_ballast_sleepers_and_two_rails() {
        let lines = rail_stretch_lines(BuildSiteTile { x: 0, z: 0 }, BuildSiteTile { x: 4, z: 0 }, RoadState::default());
        let rails = lines.iter().filter(|l| l.look.offset != 0.0).count();
        let sleepers = lines.iter().filter(|l| l.look.overlay && l.look.offset == 0.0).count();
        assert_eq!(rails, 2);
        assert!(sleepers >= 8, "a sleeper every half tile: {sleepers}");
        assert!(!lines[0].look.overlay, "the ballast bed is the base line (bridges hang off it)");
    }

    #[test]
    fn a_crater_blocks_the_drawn_road_only_where_trucks_cannot_pass() {
        use crate::construction::bridges::{BridgeBook, BridgeRecord};
        use crate::economy::logistics::debris_block::DebrisRouteBlockBook;
        use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId, TransportEdgeMeta};
        use bevy::ecs::system::RunSystemOnce;

        fn drawn(look: RoadLookReads) -> bool {
            look.state(BuildSiteTile { x: 1, z: 0 }, BuildSiteTile { x: 2, z: 0 }, RoadTier::Paved).blocked
        }
        let mut world = World::new();
        let mut directory = TransportEdgeDirectory::default();
        let meta = TransportEdgeMeta { head_key: "t1_0".into(), tail_key: "t2_0".into(), ..default() };
        directory.by_edge.insert(TransportEdgeId(9), meta);
        world.insert_resource(directory);
        let mut debris = DebrisRouteBlockBook::default();
        debris.blocked.insert("t2_0".into());
        world.insert_resource(debris);
        assert!(world.run_system_once(drawn).unwrap(), "ordinary road");

        let mut bridges = BridgeBook::default();
        bridges.bridges.push(BridgeRecord {
            segment_id: 0,
            a: Vec2::new(2.0, 0.5),
            b: Vec2::new(5.0, 0.5),
            bridge_type: crate::infrastructure::bridge_types::BridgeType::Bailey,
            deck_m: 0.0,
            sections: Vec::new(),
            overtopped: false,
            peak_load: 0.0,
            rail: false,
            is_overpass: false,
        });
        world.insert_resource(bridges);
        assert!(!world.run_system_once(drawn).unwrap(), "crater under an open deck");
        world.resource_mut::<BridgeBook>().bridges[0].overtopped = true;
        assert!(world.run_system_once(drawn).unwrap(), "closed deck");
    }

    #[test]
    fn worn_ground_shows_before_it_becomes_a_track() {
        let wear = std::collections::HashMap::from([(IVec2::ZERO, 2.0), (IVec2::ONE, 20.0), (IVec2::X, 40.0)]);
        let tiles = wear_tiles(&wear, 30.0);
        assert_eq!(tiles.len(), 2, "faint wear is not drawn");
        assert!(tiles.iter().any(|t| t.color.a > 140), "nearly a track: strong tint");
    }
}
