//! Street-lamp runs on committed roads. Presentation only: fixtures follow the road
//! surface, condition and a paint book. They are not construction entities.
//!
//! Studio and the engine share [`STYLE_PACK_PATH`]. See
//! `src/dev/plan_street_lamps_art_requests_v1.md`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use bevy::prelude::*;

use super::layers::mix64;
use super::power_lights::lamp_kinds::{lamp_table, LampKind, LampMount};
use super::roads::{PixelWorldRoadSurface, RoadSurfaceSeg};
use crate::construction::find_edge_id_for_segment;
use crate::economy::logistics::road_condition::RoadConditionBook;
use crate::infrastructure::RoadTier;
use crate::strategic::BuildSiteTile;
use crate::systems::transport::TransportEdgeDirectory;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Shared style pack read by the engine and the Artist Studio preview.
pub const STYLE_PACK_PATH: &str = "assets/config/infrastructure/street_lamp_styles_v1.json";

/// The plain road styles, from light to heavy. Each is the default of its road tier.
pub(crate) const TIER_STYLES: [&str; 4] = ["gravel", "paved", "concrete", "motorway"];

/// Damage at which a still-open road starts losing lamps.
pub const LAMP_DAMAGE_DARK: f32 = 0.3;

/// How a street lamp fixture stands on the road.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StreetLampFixture {
    /// Intact post and bulb.
    #[default]
    Standing,
    /// Broken stub; the lamp does not light.
    Stub,
    /// Missing from the run (washed out, fallen deck, or painted out).
    Gone,
    /// Post remains after the road was rebuilt; dark until relit.
    BurntOut,
}

impl StreetLampFixture {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Standing => "standing",
            Self::Stub => "stub",
            Self::Gone => "gone",
            Self::BurntOut => "burnt_out",
        }
    }

    #[must_use]
    pub fn drawn(self) -> bool {
        !matches!(self, Self::Gone)
    }

    #[must_use]
    pub fn can_light(self) -> bool {
        matches!(self, Self::Standing)
    }
}

/// One named lamp style. Defaults follow road tier.
#[derive(Clone, Debug, PartialEq)]
pub struct StreetLampStyle {
    pub id: String,
    pub pole_h_m: f32,
    pub bulb_half: f32,
    pub spacing_m: f32,
    pub on_from_night: f32,
    pub colour: [f32; 4],
    /// Shape and light from the lamp table; `None` is a plain post with a bulb.
    pub kind: Option<&'static LampKind>,
}

impl StreetLampStyle {
    /// Style of a road kind; `None` for one that hangs on a wall.
    #[must_use]
    pub fn of_kind(kind: &'static LampKind) -> Option<Self> {
        let LampMount::Road { spacing_m, on_from_night, colour, .. } = &kind.mount else {
            return None;
        };
        Some(Self {
            id: kind.id.clone(),
            pole_h_m: kind.height_m(),
            bulb_half: kind.size.measures().bulb_half,
            spacing_m: *spacing_m,
            on_from_night: *on_from_night,
            colour: parse_hex_colour(colour)?,
            kind: Some(kind),
        })
    }

    /// Name the player reads.
    #[must_use]
    pub fn label(&self) -> &str {
        self.kind.map_or(self.id.as_str(), |k| k.name.as_str())
    }

    #[must_use]
    pub fn for_tier(tier: RoadTier) -> Self {
        match tier {
            RoadTier::Motorway => Self {
                id: "motorway".into(),
                pole_h_m: 8.0,
                bulb_half: 0.08,
                spacing_m: 36.0,
                on_from_night: 0.22,
                colour: [1.0, 0.95, 0.78, 1.0],
                kind: None,
            },
            RoadTier::Concrete => Self {
                id: "concrete".into(),
                pole_h_m: 6.5,
                bulb_half: 0.07,
                spacing_m: 28.0,
                on_from_night: 0.25,
                colour: [1.0, 0.88, 0.63, 1.0],
                kind: None,
            },
            RoadTier::Paved => Self {
                id: "paved".into(),
                pole_h_m: 6.0,
                bulb_half: 0.07,
                spacing_m: 30.0,
                on_from_night: 0.25,
                colour: [1.0, 0.82, 0.48, 1.0],
                kind: None,
            },
            _ => Self {
                id: "gravel".into(),
                pole_h_m: 5.0,
                bulb_half: 0.06,
                spacing_m: 40.0,
                on_from_night: 0.30,
                colour: [0.94, 0.76, 0.35, 1.0],
                kind: None,
            },
        }
    }
}

/// Style pack (sole writer: [`load_street_lamp_styles`]).
#[derive(Resource, Debug, Clone)]
pub struct StreetLampStyleBook {
    pub by_id: HashMap<String, StreetLampStyle>,
}

impl Default for StreetLampStyleBook {
    fn default() -> Self {
        let mut by_id = HashMap::new();
        for tier in [RoadTier::Gravel, RoadTier::Paved, RoadTier::Concrete, RoadTier::Motorway] {
            let style = StreetLampStyle::for_tier(tier);
            by_id.insert(style.id.clone(), style);
        }
        for style in lamp_table().kinds.iter().filter_map(StreetLampStyle::of_kind) {
            by_id.insert(style.id.clone(), style);
        }
        Self { by_id }
    }
}

impl StreetLampStyleBook {
    /// The style of that name. A name the game does not know (from a save with other kinds) gives
    /// the plain style of the road's tier; the save keeps the name.
    #[must_use]
    pub fn style(&self, id: &str, tier: RoadTier) -> StreetLampStyle {
        self.by_id.get(id).cloned().unwrap_or_else(|| StreetLampStyle::for_tier(tier))
    }

    /// Every style for a picker: the road-tier styles from light to heavy, the kinds in the order
    /// of their table, then pack extras by id.
    #[must_use]
    pub fn ordered(&self) -> Vec<&StreetLampStyle> {
        let kinds = &lamp_table().kinds;
        let mut out: Vec<&StreetLampStyle> = TIER_STYLES.iter().filter_map(|id| self.by_id.get(*id)).collect();
        let mut extra: Vec<&StreetLampStyle> = self.by_id.values().filter(|s| !TIER_STYLES.contains(&s.id.as_str())).collect();
        let place = |s: &StreetLampStyle| kinds.iter().position(|k| k.id == s.id).unwrap_or(kinds.len());
        extra.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| a.id.cmp(&b.id)));
        out.extend(extra);
        out
    }
}

/// One drawn lit stretch with the road condition lamps read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreetLampCorridor {
    pub seg: RoadSurfaceSeg,
    pub edge: u64,
    pub damage: f32,
    pub washed_out: bool,
    pub flooded: bool,
    pub blocked: bool,
}

/// Lamp corridors (sole writer: [`publish_street_lamp_corridors`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct StreetLampCorridorBook {
    pub rows: Vec<StreetLampCorridor>,
    pub revision: u64,
}

/// Per-edge paint. Missing fields keep the tier default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreetLampRunPaint {
    pub style: Option<String>,
    pub removed: bool,
    pub punched: Vec<u16>,
    pub spacing_m: Option<f32>,
    pub on_from_night: Option<f32>,
    /// Inclusive start hour and exclusive end hour on the 24 h clock.
    pub hours: Option<(u8, u8)>,
}

/// Brush / stroke overrides (sole writer: [`drain_street_lamp_strokes`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct StreetLampPaintBook {
    pub by_edge: HashMap<u64, StreetLampRunPaint>,
    pub revision: u64,
}

/// Burnt-out residue that survives a road rebuild (sole writer: [`apply_street_lamp_residuals`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct StreetLampResidualBook {
    pub burnt: HashMap<u64, bool>,
    pub revision: u64,
}

/// Relight requests drained with the paint strokes (sole writer: [`drain_street_lamp_strokes`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct StreetLampResidualOps {
    pub relight: Vec<u64>,
    pub relight_all: bool,
}

/// One paint stroke. Presentation only.
#[derive(Clone, Debug, PartialEq)]
pub enum StreetLampStroke {
    SetStyle { edge: u64, style: String },
    RemoveRun { edge: u64 },
    RestoreRun { edge: u64 },
    Punch { edge: u64, index: u16 },
    SetHours { edge: u64, hours: Option<(u8, u8)> },
    Relight { edge: u64 },
    RelightAll,
}

/// Pending strokes, drained by the paint owner.
#[derive(Resource, Debug, Default)]
pub struct StreetLampStrokeQueue {
    pub strokes: Vec<StreetLampStroke>,
}

impl StreetLampStrokeQueue {
    pub fn push(&mut self, stroke: StreetLampStroke) {
        self.strokes.push(stroke);
    }
}

fn tile_of(t: IVec2) -> BuildSiteTile {
    BuildSiteTile { x: t.x.max(0) as u32, z: t.y.max(0) as u32 }
}

pub(crate) fn parse_hex_colour(hex: &str) -> Option<[f32; 4]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([
        ((n >> 16) & 0xff) as f32 / 255.0,
        ((n >> 8) & 0xff) as f32 / 255.0,
        (n & 0xff) as f32 / 255.0,
        1.0,
    ])
}

/// Load the shared style pack, keeping built-in defaults for any missing row.
#[must_use]
pub fn load_style_pack(path: &Path) -> StreetLampStyleBook {
    let mut book = StreetLampStyleBook::default();
    let Ok(text) = fs::read_to_string(path) else {
        return book;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return book;
    };
    let Some(styles) = value.get("styles").and_then(|s| s.as_object()) else {
        return book;
    };
    for (id, row) in styles {
        let mut style = book.style(id, RoadTier::Paved);
        style.id = id.clone();
        if let Some(v) = row.get("pole_h_m").and_then(|v| v.as_f64()) {
            style.pole_h_m = v as f32;
        }
        if let Some(v) = row.get("bulb_half").and_then(|v| v.as_f64()) {
            style.bulb_half = v as f32;
        }
        if let Some(v) = row.get("spacing_m").and_then(|v| v.as_f64()) {
            style.spacing_m = v as f32;
        }
        if let Some(v) = row.get("on_from_night").and_then(|v| v.as_f64()) {
            style.on_from_night = (v as f32).clamp(0.0, 1.0);
        }
        if let Some(c) = row.get("colour").and_then(|v| v.as_str()).and_then(parse_hex_colour) {
            style.colour = c;
        }
        book.by_id.insert(id.clone(), style);
    }
    book
}

pub(crate) fn load_street_lamp_styles(mut book: ResMut<StreetLampStyleBook>) {
    *book = load_style_pack(Path::new(STYLE_PACK_PATH));
}

/// True when `hour` sits in `[start, end)` on a 24 h clock, wrapping midnight.
#[must_use]
pub fn hour_in_window(hour: u8, window: (u8, u8)) -> bool {
    let (start, end) = (window.0 % 24, window.1 % 24);
    if start == end {
        return true;
    }
    if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

/// Fixture and whether the lamp is allowed to light, before the grid feed.
#[must_use]
pub fn fixture_for_lamp(
    corridor: &StreetLampCorridor,
    paint: Option<&StreetLampRunPaint>,
    residual_burnt: bool,
    index: u16,
) -> StreetLampFixture {
    if corridor.seg.fallen || corridor.washed_out {
        return StreetLampFixture::Gone;
    }
    if paint.is_some_and(|p| p.removed || p.punched.contains(&index)) {
        return StreetLampFixture::Gone;
    }
    if residual_burnt {
        return StreetLampFixture::BurntOut;
    }
    if corridor.damage >= 0.8 {
        return StreetLampFixture::Stub;
    }
    StreetLampFixture::Standing
}

/// Darken a standing lamp from flood, debris, damage or the clock, before power.
#[must_use]
pub fn lamp_forced_dark(
    corridor: &StreetLampCorridor,
    fixture: StreetLampFixture,
    index: u16,
    night_factor: f32,
    hour: u8,
    on_from_night: f32,
    hours: Option<(u8, u8)>,
) -> bool {
    if !fixture.can_light() {
        return true;
    }
    if corridor.flooded || corridor.blocked {
        return true;
    }
    if corridor.damage >= LAMP_DAMAGE_DARK && index % 2 == 1 {
        return true;
    }
    if night_factor + 1e-4 < on_from_night {
        return true;
    }
    hours.is_some_and(|w| !hour_in_window(hour, w))
}

pub(crate) fn publish_street_lamp_corridors(
    road: Res<PixelWorldRoadSurface>,
    directory: Option<Res<TransportEdgeDirectory>>,
    condition: Option<Res<RoadConditionBook>>,
    flood: Option<Res<crate::systems::water::FloodRouteBlockBook>>,
    debris: Option<Res<crate::economy::logistics::debris_block::DebrisRouteBlockBook>>,
    bridges: Option<Res<crate::construction::bridges::BridgeBook>>,
    mut out: ResMut<StreetLampCorridorBook>,
) {
    let mut rows = Vec::new();
    for seg in road.0.iter().copied().filter(|s| s.lit) {
        let id = directory.as_deref().and_then(|d| {
            find_edge_id_for_segment(d, tile_of(seg.tile_a), tile_of(seg.tile_b))
        });
        let edge = id.map(|e| e.0).unwrap_or(0);
        let damage = id.map_or(0.0, |e| condition.as_deref().map_or(0.0, |c| c.damage(e)));
        let washed_out = id.is_some_and(|e| condition.as_deref().is_some_and(|c| c.washed_out(e)));
        let flooded = id.is_some_and(|e| {
            crate::economy::logistics::routes::flood_blocks_route_edge(
                flood.as_deref(),
                directory.as_deref(),
                e,
            )
        });
        let blocked = id.is_some_and(|e| {
            crate::construction::road_look::debris_closes_road(
                debris.as_deref(),
                bridges.as_deref(),
                directory.as_deref(),
                e,
            )
        });
        rows.push(StreetLampCorridor { seg, edge, damage, washed_out, flooded, blocked });
    }
    if out.rows != rows {
        out.rows = rows;
        out.revision = out.revision.wrapping_add(1);
    }
}

/// Apply washout notes and drained relight ops. Relight cannot clear a still-washed stretch.
pub fn apply_residual_ops(
    residual: &mut StreetLampResidualBook,
    corridors: &[StreetLampCorridor],
    ops: &StreetLampResidualOps,
) {
    let mut changed = false;
    if ops.relight_all && !residual.burnt.is_empty() {
        residual.burnt.clear();
        changed = true;
    } else {
        for edge in &ops.relight {
            if residual.burnt.remove(edge).is_some() {
                changed = true;
            }
        }
    }
    for row in corridors {
        if row.edge == 0 {
            continue;
        }
        if (row.washed_out || row.seg.fallen) && residual.burnt.get(&row.edge) != Some(&true) {
            residual.burnt.insert(row.edge, true);
            changed = true;
        }
    }
    if changed {
        residual.revision = residual.revision.wrapping_add(1);
    }
}

pub(crate) fn apply_street_lamp_residuals(
    corridors: Res<StreetLampCorridorBook>,
    ops: Res<StreetLampResidualOps>,
    mut residual: ResMut<StreetLampResidualBook>,
) {
    apply_residual_ops(&mut residual, &corridors.rows, &ops);
}

pub(crate) fn drain_street_lamp_strokes(
    mut queue: ResMut<StreetLampStrokeQueue>,
    mut paint: ResMut<StreetLampPaintBook>,
    mut ops: ResMut<StreetLampResidualOps>,
) {
    ops.relight.clear();
    ops.relight_all = false;
    if queue.strokes.is_empty() {
        return;
    }
    let strokes = std::mem::take(&mut queue.strokes);
    let mut paint_changed = false;
    for stroke in strokes {
        match stroke {
            StreetLampStroke::SetStyle { edge, style } => {
                paint.by_edge.entry(edge).or_default().style = Some(style);
                paint_changed = true;
            }
            StreetLampStroke::RemoveRun { edge } => {
                paint.by_edge.entry(edge).or_default().removed = true;
                paint_changed = true;
            }
            StreetLampStroke::RestoreRun { edge } => {
                let row = paint.by_edge.entry(edge).or_default();
                row.removed = false;
                row.punched.clear();
                paint_changed = true;
            }
            StreetLampStroke::Punch { edge, index } => {
                let row = paint.by_edge.entry(edge).or_default();
                if !row.punched.contains(&index) {
                    row.punched.push(index);
                    row.punched.sort_unstable();
                }
                paint_changed = true;
            }
            StreetLampStroke::SetHours { edge, hours } => {
                paint.by_edge.entry(edge).or_default().hours = hours;
                paint_changed = true;
            }
            StreetLampStroke::Relight { edge } => ops.relight.push(edge),
            StreetLampStroke::RelightAll => ops.relight_all = true,
        }
    }
    if paint_changed {
        paint.revision = paint.revision.wrapping_add(1);
    }
}


/// Name the player reads for the style `id`.
#[must_use]
pub fn lamp_style_name(id: &str) -> &str {
    lamp_table().kind(id).map_or(id, |k| k.name.as_str())
}

/// Player-facing lamp read for one committed stretch.
#[must_use]
pub fn lamp_run_label(
    corridor: Option<&StreetLampCorridor>,
    paint: Option<&StreetLampRunPaint>,
    residual_burnt: bool,
) -> String {
    let Some(corridor) = corridor else {
        return "Lamps: none on this stretch".into();
    };
    if paint.is_some_and(|p| p.removed) {
        return "Lamps: stripped from this run".into();
    }
    if corridor.washed_out || corridor.seg.fallen {
        return "Lamps: washed out / missing".into();
    }
    if residual_burnt {
        return "Lamps: burnt-out posts, dark until relit".into();
    }
    if corridor.flooded || corridor.blocked {
        return "Lamps: standing, dark".into();
    }
    if corridor.damage >= LAMP_DAMAGE_DARK {
        return "Lamps: damaged, every other post dark".into();
    }
    match paint.and_then(|p| p.style.as_deref()) {
        Some(style) => format!("Lamps: {} style", lamp_style_name(style)),
        None => "Lamps: standing".into(),
    }
}

/// Content key for street-lamp republish.
#[must_use]
pub fn street_lamp_publish_key(
    corridors: u64,
    paint: u64,
    residual: u64,
    night_step: u8,
    hour: u8,
) -> u64 {
    mix64(corridors ^ paint.rotate_left(11) ^ residual.rotate_left(23) ^ u64::from(night_step) << 3 ^ u64::from(hour))
}

pub fn hour_from_clock(clock: Option<&crate::systems::sim_control::SimDayClock>) -> u8 {
    clock.map_or(20, |c| ((c.time_of_day() * 24.0).floor() as u8) % 24)
}

/// Paint spacing wins, then the distance set in Options, then the style's own.
pub fn spacing_tiles(style: &StreetLampStyle, paint: Option<&StreetLampRunPaint>, options_m: Option<f32>) -> f32 {
    let used = paint.and_then(|p| p.spacing_m).or(options_m).unwrap_or(style.spacing_m);
    used.max(1.0) / TILE_METRES_GAMEPLAY
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::pixel_world::roads::RoadSurfaceSeg;

    #[test]
    fn road_styles_keep_their_own_lamp_colour() {
        let paved = StreetLampStyle::for_tier(RoadTier::Paved).colour;
        let concrete = StreetLampStyle::for_tier(RoadTier::Concrete).colour;
        let motorway = StreetLampStyle::for_tier(RoadTier::Motorway).colour;
        assert_ne!(paved, concrete);
        assert_ne!(concrete, motorway);
        assert_ne!(paved, motorway);
    }

    #[test]
    fn lamps_follow_the_style_until_a_distance_is_set() {
        let book = StreetLampStyleBook::default();
        let style = StreetLampStyle { spacing_m: 40.0, ..book.style("paved", RoadTier::Paved).clone() };
        let metres = |paint: Option<&StreetLampRunPaint>, set| (spacing_tiles(&style, paint, set) * TILE_METRES_GAMEPLAY).round();
        assert_eq!(metres(None, None), 40.0);
        assert_eq!(metres(None, Some(30.0)), 30.0);
        let paint = StreetLampRunPaint { spacing_m: Some(20.0), ..Default::default() };
        assert_eq!(metres(Some(&paint), Some(30.0)), 20.0);
    }

    fn corridor(damage: f32, washed_out: bool, flooded: bool, fallen: bool) -> StreetLampCorridor {
        StreetLampCorridor {
            seg: RoadSurfaceSeg {
                a: Vec2::ZERO,
                b: Vec2::X,
                half_width: 0.2,
                deck: None,
                lit: true,
                tier: RoadTier::Paved,
                tile_a: IVec2::ZERO,
                tile_b: IVec2::X,
                fallen,
            },
            edge: 7,
            damage,
            washed_out,
            flooded,
            blocked: false,
        }
    }

    #[test]
    fn washed_out_and_fallen_remove_the_fixture() {
        assert_eq!(fixture_for_lamp(&corridor(0.9, true, false, false), None, false, 0), StreetLampFixture::Gone);
        assert_eq!(fixture_for_lamp(&corridor(0.0, false, false, true), None, false, 0), StreetLampFixture::Gone);
    }

    #[test]
    fn rebuilt_road_keeps_burnt_out_posts_until_relit() {
        assert_eq!(fixture_for_lamp(&corridor(0.0, false, false, false), None, true, 0), StreetLampFixture::BurntOut);
        assert!(!StreetLampFixture::BurntOut.can_light());
    }

    #[test]
    fn paint_can_punch_or_remove_a_run() {
        let paint = StreetLampRunPaint { removed: true, ..default() };
        assert_eq!(fixture_for_lamp(&corridor(0.0, false, false, false), Some(&paint), false, 0), StreetLampFixture::Gone);
        let punched = StreetLampRunPaint { punched: vec![2], ..default() };
        assert_eq!(fixture_for_lamp(&corridor(0.0, false, false, false), Some(&punched), false, 2), StreetLampFixture::Gone);
        assert_eq!(fixture_for_lamp(&corridor(0.0, false, false, false), Some(&punched), false, 1), StreetLampFixture::Standing);
    }

    #[test]
    fn flood_damage_and_hours_force_dark() {
        let c = corridor(0.0, false, true, false);
        assert!(lamp_forced_dark(&c, StreetLampFixture::Standing, 0, 1.0, 22, 0.25, None));
        let damaged = corridor(0.4, false, false, false);
        assert!(lamp_forced_dark(&damaged, StreetLampFixture::Standing, 1, 1.0, 22, 0.25, None));
        assert!(!lamp_forced_dark(&damaged, StreetLampFixture::Standing, 0, 1.0, 22, 0.25, None));
        let dry = corridor(0.0, false, false, false);
        assert!(lamp_forced_dark(&dry, StreetLampFixture::Standing, 0, 1.0, 10, 0.25, Some((18, 6))));
        assert!(!lamp_forced_dark(&dry, StreetLampFixture::Standing, 0, 1.0, 22, 0.25, Some((18, 6))));
    }

    #[test]
    fn a_crater_darkens_lamps_only_where_trucks_cannot_pass() {
        use crate::construction::bridges::{BridgeBook, BridgeRecord};
        use crate::economy::logistics::debris_block::DebrisRouteBlockBook;
        use crate::systems::transport::{TransportEdgeId, TransportEdgeMeta};
        use bevy::ecs::system::RunSystemOnce;

        fn blocked(world: &mut World) -> bool {
            world.run_system_once(publish_street_lamp_corridors).unwrap();
            world.resource::<StreetLampCorridorBook>().rows[0].blocked
        }
        let mut world = World::new();
        let mut seg = corridor(0.0, false, false, false).seg;
        seg.tile_a = IVec2::new(1, 0);
        seg.tile_b = IVec2::new(2, 0);
        world.insert_resource(PixelWorldRoadSurface(vec![seg]));
        world.init_resource::<StreetLampCorridorBook>();
        let mut directory = TransportEdgeDirectory::default();
        let meta = TransportEdgeMeta { head_key: "t1_0".into(), tail_key: "t2_0".into(), ..default() };
        directory.by_edge.insert(TransportEdgeId(9), meta);
        world.insert_resource(directory);
        let mut debris = DebrisRouteBlockBook::default();
        debris.blocked.insert("t2_0".into());
        world.insert_resource(debris);
        assert!(blocked(&mut world), "ordinary road");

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
        assert!(!blocked(&mut world), "crater under an open deck");
        world.resource_mut::<BridgeBook>().bridges[0].overtopped = true;
        assert!(blocked(&mut world), "closed deck");
    }

    #[test]
    fn hour_window_wraps_midnight() {
        assert!(hour_in_window(22, (18, 6)));
        assert!(hour_in_window(2, (18, 6)));
        assert!(!hour_in_window(12, (18, 6)));
    }

    #[test]
    fn stroke_queue_accepts_every_brush_kind() {
        let mut queue = StreetLampStrokeQueue::default();
        queue.push(StreetLampStroke::SetStyle { edge: 1, style: "paved".into() });
        queue.push(StreetLampStroke::RemoveRun { edge: 1 });
        queue.push(StreetLampStroke::RestoreRun { edge: 1 });
        queue.push(StreetLampStroke::Punch { edge: 1, index: 2 });
        queue.push(StreetLampStroke::SetHours { edge: 1, hours: Some((18, 6)) });
        queue.push(StreetLampStroke::Relight { edge: 1 });
        queue.push(StreetLampStroke::RelightAll);
        assert_eq!(queue.strokes.len(), 7);
    }

    #[test]
    fn picker_lists_tier_styles_light_to_heavy() {
        let book = StreetLampStyleBook::default();
        let ids: Vec<&str> = book.ordered().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids[..4], ["gravel", "paved", "concrete", "motorway"]);
    }

    #[test]
    fn style_pack_overrides_paved_spacing() {
        let path = Path::new(STYLE_PACK_PATH);
        if !path.is_file() {
            return;
        }
        let book = load_style_pack(path);
        assert!((book.style("paved", RoadTier::Paved).spacing_m - 30.0).abs() < 1e-3);
        assert!(book.style("motorway", RoadTier::Motorway).pole_h_m > book.style("gravel", RoadTier::Gravel).pole_h_m);
    }

    #[test]
    fn relight_cannot_clear_a_still_washed_stretch() {
        let mut residual = StreetLampResidualBook::default();
        residual.burnt.insert(7, true);
        let washed = corridor(0.9, true, false, false);
        apply_residual_ops(
            &mut residual,
            &[washed],
            &StreetLampResidualOps { relight: vec![7], relight_all: false },
        );
        assert_eq!(residual.burnt.get(&7), Some(&true));
        let rebuilt = corridor(0.0, false, false, false);
        apply_residual_ops(
            &mut residual,
            &[rebuilt],
            &StreetLampResidualOps { relight: vec![7], relight_all: false },
        );
        assert!(residual.burnt.get(&7).is_none());
    }

    #[test]
    fn lamp_run_label_reads_washout_and_residue() {
        assert_eq!(lamp_run_label(Some(&corridor(0.9, true, false, false)), None, false), "Lamps: washed out / missing");
        assert_eq!(lamp_run_label(Some(&corridor(0.0, false, false, false)), None, true), "Lamps: burnt-out posts, dark until relit");
    }
}
