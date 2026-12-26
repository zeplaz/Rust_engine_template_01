//! DF-4 — dam placement validation + barrier install into general water.
//!
//! A dam is a hydraulic structure (geology / topography / hydrology). Hydro power is an
//! optional linked plant — not what makes a dam a dam. Construction owns the site;
//! water owns the crest via [`BarrierInstallRequest`].

use bevy::prelude::*;

use crate::strategic::{
    ConstructionSite, SiteArchetype, SiteConstructionPhase, SiteFootprint,
};
use crate::construction::demolish::{DestructibleDamage, DestructibleDamageStage};
use crate::construction::destruction::{DamageCause, DamageRecord};
use crate::systems::water::{BarrierInstallRequest, BarrierInstallSpec, SurfaceWaterField};
use bevy::math::UVec2;

/// Structural / hydraulic kind — drives placement gates and barrier profile, not “power tier.”
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Reflect)]
pub enum DamKind {
    /// Earth/rock fill; sloping faces; length typically ≫ height.
    #[default]
    Embankment,
    /// Weight-stable concrete/masonry/earth (includes crib fill chambers).
    Gravity,
    /// Arched upstream; needs rock abutments.
    Arch,
    /// Upstream face + downstream buttresses.
    Buttress,
    /// Low channel rise for intake / diversion / small ponds.
    Weir,
    /// Temporary pumped enclosure for construction staging.
    Coffer,
}

/// Crest / span / kind attached when a dam site is committed.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component)]
pub struct DamBody {
    pub kind: DamKind,
    pub crest_m: f32,
    pub half_span: u32,
    /// Built with a powerhouse (turbines + generators at the downstream toe): a hydro dam. Without
    /// one it is a storage / flood-control dam (gates and outlets only). Set from the catalog row on
    /// commit (or by the powerhouse upgrade); construction is the only writer.
    pub powerhouse: bool,
    /// Powerhouse structure 1 = intact → 0 = wrecked. Flood water over the toe (a breach wave
    /// pouring out over it) batters it; the turbines trip with it. Construction is the only writer.
    pub powerhouse_integrity_01: f32,
    /// What wore the powerhouse, apart from the dam structure's own record.
    #[reflect(ignore)]
    pub powerhouse_causes: DamageRecord,
    pub barrier_installed: bool,
    /// Unit map direction the river leaves the dam in (the powerhouse side). Set from the ground by
    /// [`aim_dam_at_its_river_system`]; not saved.
    pub downstream: IVec2,
    /// Aggregate structural integrity 1 = intact → 0 = collapsed (DF-8).
    pub integrity_01: f32,
    pub damage_stage: DestructibleDamageStage,
    /// Per-footprint-tile column integrity (same order as [`SiteFootprint::tiles`]).
    pub column_integrity: Vec<f32>,
}

impl Default for DamBody {
    fn default() -> Self {
        Self {
            kind: DamKind::Embankment,
            crest_m: 40.0,
            half_span: 6,
            powerhouse: false,
            powerhouse_integrity_01: 1.0,
            powerhouse_causes: DamageRecord::default(),
            barrier_installed: false,
            downstream: IVec2::NEG_Y,
            integrity_01: 1.0,
            damage_stage: DestructibleDamageStage::Intact,
            column_integrity: Vec::new(),
        }
    }
}

impl DamBody {
    pub fn ensure_columns(&mut self, n: usize) {
        if self.column_integrity.len() != n {
            self.column_integrity = vec![1.0; n];
        }
    }

    /// The dam card's cause line: the structure's causes (`Some` while it is damaged) and the
    /// powerhouse's, named as such. `None` when there is neither.
    #[must_use]
    pub fn damage_cause_line(&self, structure: Option<DamageRecord>) -> Option<String> {
        let house = (!self.powerhouse_causes.is_empty())
            .then(|| format!("powerhouse {}", self.powerhouse_causes.line().to_ascii_lowercase()));
        match (structure.map(|s| s.line()), house) {
            (Some(dam), Some(house)) => Some(format!("{dam}; {house}")),
            (Some(dam), None) => Some(dam),
            (None, Some(house)) => Some(house.replacen('p', "P", 1)),
            (None, None) => None,
        }
    }
}

/// Player / scenario multi-channel control on a dam site (DF-4).
/// Turbine bank is only meaningful when [`DamBody::powerhouse`] is set.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component)]
pub struct DamControl {
    /// Gated spillway bays.
    pub gate_open01: f32,
    /// Low-level / bottom outlet.
    pub outlet_open01: f32,
    /// Mid-level outlet (augment path).
    pub mid_outlet_open01: f32,
    /// Aggregate effective turbine Q — ignored unless a hydro plant is linked.
    pub turbine_setpoint_m3s: f32,
    pub turbines: [crate::systems::water::DamTurbineUnit;
        crate::systems::water::DAM_TURBINE_UNIT_COUNT],
}

impl Default for DamControl {
    fn default() -> Self {
        Self {
            gate_open01: 0.5,
            outlet_open01: 0.35,
            mid_outlet_open01: 0.0,
            turbine_setpoint_m3s: 0.0,
            turbines: [crate::systems::water::DamTurbineUnit::default();
                crate::systems::water::DAM_TURBINE_UNIT_COUNT],
        }
    }
}

impl DamControl {
    pub fn sync_turbine_aggregate(&mut self) {
        self.turbine_setpoint_m3s = self
            .turbines
            .iter()
            .map(|t| t.effective_m3s())
            .sum();
    }

    /// Legacy single-Q setpoint: unit 0 carries the flow, others clear.
    pub fn set_legacy_turbine_setpoint(&mut self, q_m3s: f32) {
        self.turbines[0].setpoint_m3s = q_m3s.max(0.0);
        if self.turbines[0].available01 <= 0.0 {
            self.turbines[0].available01 = 1.0;
        }
        for t in self.turbines.iter_mut().skip(1) {
            t.setpoint_m3s = 0.0;
        }
        self.sync_turbine_aggregate();
    }

    #[must_use]
    pub fn lost_turbine_m3s(&self) -> f32 {
        let commanded: f32 = self.turbines.iter().map(|t| t.setpoint_m3s.max(0.0)).sum();
        let effective: f32 = self.turbines.iter().map(|t| t.effective_m3s()).sum();
        (commanded - effective).max(0.0)
    }
}

/// Scripts / AI / UI enqueue dam setpoints; construction drains and writes [`DamControl`].
/// `target: None` applies to every dam site that exists *now*. With no dam the request does
/// nothing — there is nothing to operate (it used to write the global barrier intent, steering
/// the river through a dam that was not built, and replay onto dams committed later).
#[derive(Message, Clone, Debug)]
pub struct DamControlRequest {
    pub target: Option<Entity>,
    pub gate_open01: f32,
    pub outlet_open01: f32,
    pub mid_outlet_open01: f32,
    pub turbine_flow_setpoint_m3s: f32,
}

impl DamControlRequest {
    #[must_use]
    pub fn legacy(gate_open01: f32, outlet_open01: f32, turbine_flow_setpoint_m3s: f32) -> Self {
        Self {
            target: None,
            gate_open01,
            outlet_open01,
            mid_outlet_open01: 0.0,
            turbine_flow_setpoint_m3s,
        }
    }
}

fn apply_request_to_control(ctrl: &mut DamControl, req: &DamControlRequest) {
    ctrl.gate_open01 = req.gate_open01.clamp(0.0, 1.0);
    ctrl.outlet_open01 = req.outlet_open01.clamp(0.0, 1.0);
    ctrl.mid_outlet_open01 = req.mid_outlet_open01.clamp(0.0, 1.0);
    ctrl.set_legacy_turbine_setpoint(req.turbine_flow_setpoint_m3s.max(0.0));
}

/// Sole writer of scenario/UI dam setpoints onto site [`DamControl`].
pub fn apply_dam_control_requests_system(
    mut requests: MessageReader<DamControlRequest>,
    mut sites: Query<(Entity, &mut DamControl)>,
) {
    for req in requests.read() {
        let mut applied = 0usize;
        for (e, mut ctrl) in &mut sites {
            if req.target.is_some_and(|t| t != e) {
                continue;
            }
            apply_request_to_control(&mut ctrl, req);
            applied += 1;
        }
        if applied == 0 {
            debug!(target: "construction::dam", "DamControlRequest with no dam to operate — ignored");
        }
    }
}

/// Origin + footprint so a span-type building (dam, bridge) **centres** on the anchor.
///
/// Footprints expand +X/+Z from origin — placing at the channel centre only covers
/// the east/south half of the river.
#[must_use]
pub fn centred_span_footprint(
    anchor_xz: (i32, i32),
    span_tiles: u32,
    depth_tiles: u32,
) -> (crate::strategic::BuildSiteTile, crate::strategic::FootprintTiles) {
    let span = span_tiles.max(4);
    let depth = depth_tiles.max(1);
    let half_x = (span / 2) as i32;
    let half_z = (depth / 2) as i32;
    let ox = (anchor_xz.0 - half_x).max(0) as u32;
    let oz = (anchor_xz.1 - half_z).max(0) as u32;
    (
        crate::strategic::BuildSiteTile { x: ox, z: oz },
        crate::strategic::FootprintTiles {
            width: span,
            depth,
        },
    )
}

pub const DAM_BANKS_ERROR: &str = "dam_must_span_banks";
pub const DAM_KIND_SITE_ERROR: &str = "dam_kind_site_unsuitable";

/// Position of a tile along the dam's long axis, whichever way the dam is turned.
fn along_span(tiles: &[IVec2]) -> impl Fn(&IVec2) -> i32 {
    let across_x = crate::terrain::valley_axis::span_normal(tiles) != Some(IVec2::X);
    move |t| if across_x { t.x } else { t.y }
}

/// Span in tiles along the dam's long axis (last − first).
#[must_use]
pub fn dam_span_tiles(tiles: &[IVec2]) -> u32 {
    if tiles.is_empty() {
        return 0;
    }
    let along = along_span(tiles);
    let first = tiles.iter().map(&along).min().unwrap_or(0);
    let last = tiles.iter().map(&along).max().unwrap_or(0);
    (last - first).unsigned_abs().max(1)
}

/// Kind-specific site suitability after banks already span water.
/// `soft_foundation` = soft/wide valley proxy (true when span is wide and banks soft).
#[must_use]
pub fn dam_kind_site_suitable(
    kind: DamKind,
    tiles: &[IVec2],
    soft_foundation: bool,
) -> bool {
    let span = dam_span_tiles(tiles);
    match kind {
        DamKind::Arch => {
            // Narrow rock canyon — reject soft wide valleys.
            span <= 8 && !soft_foundation
        }
        DamKind::Weir => {
            // Low diversion — short/low spans OK.
            (2..=14).contains(&span)
        }
        DamKind::Coffer => (2..=20).contains(&span),
        DamKind::Embankment | DamKind::Gravity | DamKind::Buttress => span >= 3,
    }
}

/// Soft foundation proxy: wide span (≥10 tiles) treated as soft/wide valley.
#[must_use]
pub fn dam_soft_foundation_proxy(tiles: &[IVec2]) -> bool {
    dam_span_tiles(tiles) >= 10
}

#[must_use]
pub fn default_crest_m_for_kind(kind: DamKind) -> f32 {
    match kind {
        DamKind::Weir => 8.0,
        DamKind::Coffer => 12.0,
        DamKind::Embankment => 40.0,
        DamKind::Gravity | DamKind::Buttress => 45.0,
        DamKind::Arch => 55.0,
    }
}

/// DF-8: flow-driven erosion on dam columns. Embankment erodes above critical velocity;
/// concrete/gravity only past a higher threshold. Returns mean integrity.
#[must_use]
fn dam_flow_erosion_params(kind: DamKind) -> (f32, f32) {
    match kind {
        DamKind::Embankment | DamKind::Coffer => (0.8_f32, 0.045_f32),
        DamKind::Weir => (1.4, 0.02),
        DamKind::Gravity | DamKind::Buttress => (2.5, 0.008),
        DamKind::Arch => (3.0, 0.005),
    }
}

pub fn erode_dam_columns_by_flow(
    columns: &mut [f32],
    kind: DamKind,
    flow_speed_m_s: f32,
    dt_s: f32,
) -> f32 {
    if columns.is_empty() || dt_s <= 0.0 || flow_speed_m_s <= 0.0 {
        return if columns.is_empty() {
            1.0
        } else {
            columns.iter().copied().sum::<f32>() / columns.len() as f32
        };
    }
    let (v_crit, rate) = dam_flow_erosion_params(kind);
    let excess = (flow_speed_m_s - v_crit).max(0.0);
    if excess <= 0.0 {
        return columns.iter().copied().sum::<f32>() / columns.len() as f32;
    }
    let loss = (excess * rate * dt_s).clamp(0.0, 0.2);
    for c in columns.iter_mut() {
        *c = (*c - loss).clamp(0.0, 1.0);
    }
    columns.iter().copied().sum::<f32>() / columns.len() as f32
}

/// Whether a dam is a bank of loose earth, which running water carries off, or solid concrete.
#[must_use]
pub const fn dam_is_earth(kind: DamKind) -> bool {
    matches!(kind, DamKind::Embankment | DamKind::Coffer)
}

/// A gap in an earth dam washes sound earth from its sides until it is this many dam heights wide
/// (recorded breaches of earth dams average two to five).
pub const EARTH_BREACH_WIDTH_PER_HEIGHT: f32 = 4.0;

/// VD-D3: lateral undercutting — flow through an open notch also chips the taller neighbours,
/// so the breach widens instead of only deepening the same slot.
///
/// How far depends on their damage. A column already cracked through to its core
/// ([`DAM_CREST_HOLDS_ABOVE_INTEGRITY`]) crumbles beside any gap. A sound one holds in a concrete
/// dam, and in an earth dam once the gap is [`EARTH_BREACH_WIDTH_PER_HEIGHT`] heights (`height_m`) wide.
///
/// The columns a notch undercuts are its neighbours along the dam's span (across the river
/// `downstream`), found by tile position, so the breach widens along the crest whatever the
/// footprint's order or the river's direction.
///
/// Returns total integrity lost across the span (for sediment / debris accounting).
#[must_use]
pub fn widen_breach_notch_along_span(
    columns: &mut [f32],
    speeds: &[f32],
    tiles: &[IVec2],
    downstream: IVec2,
    kind: DamKind,
    height_m: f32,
    dt_s: f32,
) -> f32 {
    let span = IVec2::new(downstream.y.abs(), downstream.x.abs());
    let at: std::collections::HashMap<IVec2, usize> = tiles.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    let open: Vec<bool> = columns.iter().map(|c| *c <= NOTCH_OPEN_INTEGRITY).collect();
    let gap_m = |i: usize| -> f32 {
        let run = |step: IVec2| {
            (1..).take_while(|k| at.get(&(tiles[i] + step * *k)).is_some_and(|j| open.get(*j) == Some(&true))).count()
        };
        (1 + run(span) + run(-span)) as f32 * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY
    };
    let eats_sound = |i: usize| dam_is_earth(kind) && i < tiles.len() && gap_m(i) < height_m * EARTH_BREACH_WIDTH_PER_HEIGHT;
    widen_notch_kernel(columns, speeds, kind, dt_s, eats_sound, |i| {
        let Some(t) = tiles.get(i) else {
            return [None, None];
        };
        [at.get(&(*t - span)).copied(), at.get(&(*t + span)).copied()]
    })
}

/// A column at or below this is an open notch: water runs through it and undercuts its neighbours.
const NOTCH_OPEN_INTEGRITY: f32 = 0.55;

fn widen_notch_kernel(
    columns: &mut [f32],
    speeds: &[f32],
    kind: DamKind,
    dt_s: f32,
    eats_sound: impl Fn(usize) -> bool,
    neighbours: impl Fn(usize) -> [Option<usize>; 2],
) -> f32 {
    let n = columns.len().min(speeds.len());
    if n < 2 || dt_s <= 0.0 {
        return 0.0;
    }
    let (v_crit, rate) = dam_flow_erosion_params(kind);
    // Copy speeds so we can apply edge chips without order bias.
    let mut edge_loss = vec![0.0f32; n];
    for i in 0..n {
        let excess = (speeds[i] - v_crit).max(0.0);
        if excess <= 0.0 || columns[i] > NOTCH_OPEN_INTEGRITY {
            // Only an already-opened notch (low column) undercuts its neighbours.
            continue;
        }
        let chip = (excess * rate * 0.55 * dt_s).clamp(0.0, 0.12);
        let eats_sound = eats_sound(i);
        for j in neighbours(i).into_iter().flatten().filter(|j| *j < n) {
            if !eats_sound && columns[j] >= DAM_CREST_HOLDS_ABOVE_INTEGRITY {
                continue;
            }
            edge_loss[j] = edge_loss[j].max(chip);
        }
    }
    let mut total = 0.0f32;
    for i in 0..n {
        if edge_loss[i] <= 0.0 {
            continue;
        }
        let before = columns[i];
        columns[i] = (columns[i] - edge_loss[i]).clamp(0.0, 1.0);
        total += before - columns[i];
    }
    total
}

/// Velocity (m/s) of water crossing each dam column, from the water field (DF-8).
///
/// Water crosses a column only when the upstream surface is above that column's crest
/// (overtopping) or the crest has been cleared/lowered by a breach. Head = upstream surface −
/// max(downstream surface, crest); orifice/weir velocity `v = C_d·√(2g·head)`, `C_d` = 0.6.
/// Columns outside the ROI or without water on both faces report 0.
#[must_use]
pub fn dam_face_velocities_m_s(
    field: &crate::systems::water::SurfaceWaterField,
    tiles: &[IVec2],
) -> Vec<f32> {
    const G: f32 = 9.81;
    const CD: f32 = 0.6;
    let at = |x: i32, z: i32| -> Option<usize> {
        field.contains_world(x, z).then(|| {
            field.idx((x - field.origin_x) as u32, (z - field.origin_z) as u32)
        })
    };
    // The river crosses this dam along its own downstream axis (any map direction).
    let down = field.dam_downstream_of_tiles(tiles);
    tiles
        .iter()
        .map(|t| {
            let (Some(i), Some(u), Some(d)) =
                (at(t.x, t.y), at(t.x - down.x, t.y - down.y), at(t.x + down.x, t.y + down.y))
            else {
                return 0.0;
            };
            let crest = field
                .hydraulics
                .barrier_crest_m
                .get(i)
                .copied()
                .unwrap_or(0.0)
                .max(field.bed_m[i]);
            let eta_u = field.surface_at(u);
            let head = eta_u - field.surface_at(d).max(crest);
            if field.depth_m[u] <= 0.05 || head <= 0.0 {
                0.0
            } else {
                CD * (2.0 * G * head).sqrt()
            }
        })
        .collect()
}

/// Orifice leak intensity from mean integrity (m³/s), zero while nearly intact.
#[must_use]
pub fn leak_flow_from_integrity(integrity_01: f32) -> f32 {
    let loss = (1.0 - integrity_01.clamp(0.0, 1.0)).max(0.0);
    if loss < 0.08 {
        0.0
    } else {
        (loss * loss * 1200.0).clamp(5.0, 2500.0)
    }
}

#[must_use]
fn turbine_availability_caps(integrity_01: f32) -> [f32; crate::systems::water::DAM_TURBINE_UNIT_COUNT] {
    // Soft trip schedule: T3 first, then T2, then T1 as structure degrades.
    if integrity_01 >= 0.85 {
        [1.0, 1.0, 1.0]
    } else if integrity_01 >= 0.65 {
        [1.0, 1.0, 0.0]
    } else if integrity_01 >= 0.45 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// Turns between the map and a dam's own axes, in which the river always runs toward −y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamTurn {
    downstream: IVec2,
}

impl DamTurn {
    /// `downstream`: unit map direction the river leaves the dam in.
    #[must_use]
    pub fn new(downstream: IVec2) -> Self {
        Self { downstream: if downstream == IVec2::ZERO { IVec2::NEG_Y } else { downstream } }
    }

    /// Map position of a point given on the dam's axes.
    #[must_use]
    pub fn to_map(self, p: Vec2) -> Vec2 {
        let d = self.downstream.as_vec2();
        p.x * Vec2::new(-d.y, d.x) - p.y * d
    }

    /// Map tile of a tile given on the dam's axes.
    #[must_use]
    pub fn tile_to_map(self, t: IVec2) -> IVec2 {
        self.to_map(t.as_vec2() + Vec2::splat(0.5)).floor().as_ivec2()
    }

    /// Tile on the dam's axes of a map tile.
    #[must_use]
    pub fn tile_to_dam(self, t: IVec2) -> IVec2 {
        let (d, p) = (self.downstream.as_vec2(), t.as_vec2() + Vec2::splat(0.5));
        Vec2::new(p.dot(Vec2::new(-d.y, d.x)), -p.dot(d)).floor().as_ivec2()
    }
}

/// Tiles of a hydro dam's powerhouse: the row just `downstream` of the dam footprint, across the
/// middle of its span (sim damage and the voxel model use the same cells).
#[must_use]
pub fn dam_powerhouse_tiles(dam_tiles: &[IVec2], downstream: IVec2) -> Vec<IVec2> {
    let turn = DamTurn::new(downstream);
    let own: Vec<IVec2> = dam_tiles.iter().map(|t| turn.tile_to_dam(*t)).collect();
    let Some(min_y) = own.iter().map(|t| t.y).min() else {
        return Vec::new();
    };
    let (x_lo, x_hi) = own.iter().fold((i32::MAX, i32::MIN), |(a, b), t| (a.min(t.x), b.max(t.x)));
    let cx = (x_lo + x_hi + 1) as f32 * 0.5;
    let half_w = ((x_hi - x_lo + 1) as f32 * 0.3).clamp(1.0, 2.5);
    let (a, b) = ((cx - half_w).round() as i32, (cx + half_w).round() as i32);
    (a.max(x_lo)..b.min(x_hi + 1)).map(|x| turn.tile_to_map(IVec2::new(x, min_y - 1))).collect()
}

/// Read each new (or loaded) dam's river direction from the ground, once.
pub fn aim_dam_at_its_river_system(
    ground: super::rubble::DamGround,
    mut dams: Query<(&SiteFootprint, &mut DamBody), Added<DamBody>>,
) {
    for (fp, mut body) in &mut dams {
        body.downstream =
            crate::terrain::valley_axis::downstream_across(&fp.tiles, |t| ground.height_m(t));
    }
}

/// Flood depth (m) over the powerhouse tiles that starts damage: well above normal tailwater (the
/// hall stands in the tailrace, so ordinary river depth there is by design).
pub const POWERHOUSE_FLOOD_DEPTH_M: f32 = 7.0;
/// Extra depth over [`POWERHOUSE_FLOOD_DEPTH_M`] that wrecks it outright.
pub const POWERHOUSE_FLOOD_WRECK_M: f32 = 8.0;
/// Integrity lost per sim second at the wreck depth (lower depths scale down): a breach wave
/// pouring over the toe takes it apart in about a minute, a brief surge only scars it.
pub const POWERHOUSE_FLOOD_LOSS_PER_S: f32 = 1.0 / 60.0;

/// Integrity after `dt_s` seconds of `depth_m` flood over the powerhouse (never recovers).
#[must_use]
pub fn powerhouse_integrity_after_flood(integrity: f32, depth_m: f32, dt_s: f32) -> f32 {
    let over = ((depth_m - POWERHOUSE_FLOOD_DEPTH_M) / POWERHOUSE_FLOOD_WRECK_M).clamp(0.0, 1.0);
    (integrity - over * POWERHOUSE_FLOOD_LOSS_PER_S * dt_s.max(0.0)).clamp(0.0, 1.0)
}

/// Breach / overtopping water pouring over a hydro dam's toe batters its powerhouse (the
/// powerhouse is open to the water: the flood runs over it, not around it). A dam still being built
/// has no hall to lose yet.
pub fn flood_damage_dam_powerhouse_system(
    water: crate::systems::water::WaterTileProbe,
    clock: Res<crate::systems::sim_control::SimStepClock>,
    mut dams: Query<(&mut DamBody, &SiteFootprint, Option<&ConstructionSite>)>,
) {
    if !water.seeded() || clock.due == 0 {
        return;
    }
    let dt_s = clock.step_micros.saturating_mul(u64::from(clock.due)) as f32 * 1e-6;
    for (mut body, fp, site) in &mut dams {
        let building = site.is_some_and(|s| !s.phase.is_built());
        if building || !body.powerhouse || body.powerhouse_integrity_01 <= 0.0 {
            continue;
        }
        let depth = dam_powerhouse_tiles(&fp.tiles, body.downstream).into_iter().map(|t| water.depth_m(t)).fold(0.0_f32, f32::max);
        let next = powerhouse_integrity_after_flood(body.powerhouse_integrity_01, depth, dt_s);
        if next < body.powerhouse_integrity_01 {
            let body = &mut *body;
            let house = std::slice::from_mut(&mut body.powerhouse_integrity_01);
            body.powerhouse_causes.set(DamageCause::Flood, house, 0, next);
        }
    }
}

/// When dam integrity falls, trip hydro units offline so the operator must augment
/// release via mid/low outlets (or risk overtop). Writes site [`DamControl`] only
/// (construction must not depend on scenario resources).
pub fn derate_turbines_from_dam_damage_system(mut dams: Query<(&DamBody, &mut DamControl)>) {
    for (body, mut ctrl) in &mut dams {
        if !body.powerhouse {
            continue;
        }
        // The dam structure and the powerhouse both trip units; the worse one wins.
        let (dam, house) = (
            turbine_availability_caps(body.integrity_01),
            turbine_availability_caps(body.powerhouse_integrity_01),
        );
        let caps: [f32; crate::systems::water::DAM_TURBINE_UNIT_COUNT] = std::array::from_fn(|i| dam[i].min(house[i]));
        for (i, t) in ctrl.turbines.iter_mut().enumerate() {
            t.available01 = t.available01.min(caps[i]);
        }
        ctrl.turbine_setpoint_m3s = ctrl.turbines.iter().map(|t| t.effective_m3s()).sum();
    }
}

/// Seconds of erosion this step: the water the dam sees runs on the 2D flow's clock
/// (`flow_elapsed_s`), so erosion does too. A slow-domain time skip moves sim time by hours per
/// step while the 2D flow advances its capped step; on the sim clock a few seconds of spill through the spillway bay scoured a column
/// by the per-step cap each tick and washed the dam out during an impound skip (12-10 run).
/// Falls back to the sim step only when there is no water field.
#[must_use]
pub fn dam_erosion_dt_s(water_elapsed_s: Option<f64>, last: &mut Option<f64>, sim_step_s: f32) -> f32 {
    let Some(now) = water_elapsed_s else {
        return sim_step_s.max(0.0);
    };
    let prev = last.replace(now);
    prev.map_or(0.0, |p| (now - p).max(0.0) as f32)
}

/// Progress dam leaks / erosion / collapse → water breach + hydrology DamBreach.
/// Construction domain; water owns crest via [`BarrierBreachRequest`].
pub fn dam_integrity_progress_system(
    mut dams: Query<(
        Entity,
        &mut DamBody,
        &SiteFootprint,
        Option<&mut super::SiteStructuralRoles>,
        Option<&mut DestructibleDamage>,
        Has<super::site_repair::DamGapHeld>,
    )>,
    field: Option<Res<crate::systems::water::SurfaceWaterField>>,
    clock: Res<crate::systems::sim_control::SimStepClock>,
    mut breach: ResMut<crate::systems::water::BarrierBreachRequest>,
    mut hydro_q: Option<ResMut<crate::substrate::hydrology::HydrologyEventQueue>>,
    mut hydro_stats: Option<
        ResMut<crate::substrate::hydrology::HydrologyConstructionCouplingStats>,
    >,
    mut destruction_mask: Option<ResMut<crate::render::pixel_world::DestructionMaskBook>>,
    // (dams already collapsed, water clock at the last step)
    mut memo: Local<(std::collections::HashSet<u64>, Option<f64>)>,
) {
    let (collapsed, water_s) = &mut *memo;
    let dt = dam_erosion_dt_s(
        field.as_deref().map(|f| f.flow_elapsed_s),
        water_s,
        clock.step_secs() * clock.due.max(1) as f32,
    );
    if dt <= 0.0 {
        return;
    }
    // DF-8 erosion input: the real velocity of water passing each dam column (overtopping
    // sheet or an open breach), from the water field. Controlled outlet / spillway releases go
    // through the outlet works and never touch the body.
    for (entity, mut body, footprint, roles, damage, gap_held) in &mut dams {
        // A collapsed dam keeps eroding: columns still standing hold water until they fail.
        let was_terminal = body.damage_stage.is_terminal();
        body.ensure_columns(footprint.tiles.len());
        // STRUCT-ROLE production writer: keep roles parallel to footprint / columns.
        if let Some(mut roles) = roles {
            roles.ensure_dam_span(footprint.tiles.len());
        }
        // A dam erodes only once it is a barrier (crest installed). An unbuilt site has no body
        // for the river to attack — it ran through the footprint and "eroded" the plan.
        let speeds = field
            .as_deref()
            .filter(|_| body.barrier_installed)
            .map(|f| dam_face_velocities_m_s(f, &footprint.tiles))
            .unwrap_or_default();
        if speeds.iter().any(|v| *v > 0.0) && body.column_integrity.len() == speeds.len() {
            let kind = body.kind;
            let mut next = body.column_integrity.clone();
            for (col, v) in next.iter_mut().zip(&speeds) {
                let _ = erode_dam_columns_by_flow(std::slice::from_mut(col), kind, *v, dt);
            }
            // VD-D3: flow through the notch undercuts adjacent columns → breach widens.
            let downstream = field.as_deref().map_or(IVec2::NEG_Y, |f| f.dam_downstream_of_tiles(&footprint.tiles));
            if !gap_held {
                let _widened = widen_breach_notch_along_span(
                    &mut next,
                    &speeds,
                    &footprint.tiles,
                    downstream,
                    kind,
                    body.crest_m,
                    dt,
                );
            }
            // Book what the water wore off, so the card and dump can say why.
            let mut lost = DamageRecord::default();
            for (i, to) in next.into_iter().enumerate() {
                lost.set(DamageCause::Flood, &mut body.column_integrity, i, to);
            }
            if let Some(mut damage) = damage.filter(|_| lost.total() > 0.0) {
                damage.causes.merge(&lost);
            }
            let n = body.column_integrity.len().max(1) as f32;
            body.integrity_01 = body.column_integrity.iter().sum::<f32>() / n;
            if !was_terminal {
                body.damage_stage = crate::construction::demolish::destructible_stage_from_integrity(
                    body.integrity_01,
                    crate::construction::demolish::DESTRUCTIBLE_COLLAPSE_INTEGRITY,
                );
            }
        }

        let id = entity.to_bits();
        if was_terminal {
            // Already reported (by this system or by the blast that brought it down).
            collapsed.insert(id);
            continue;
        }
        if body.damage_stage.is_terminal()
            || body.integrity_01
                <= crate::construction::demolish::DESTRUCTIBLE_COLLAPSE_INTEGRITY
        {
            body.damage_stage = DestructibleDamageStage::Collapsed;
            if collapsed.insert(id) {
                // DESTROY-T2: dam collapse → same-frame ground mask.
                if let Some(mask) = destruction_mask.as_mut() {
                    mask.mark_destroyed_tiles(footprint.tiles.iter().copied());
                }
                // No crest clear: the failed columns open through their own crests.
                breach.push(crate::systems::water::BarrierBreachSpec {
                    dam: Some(entity),
                    clear_crest: false,
                    breach_flow_m3s: leak_flow_from_integrity(0.0).max(200.0),
                });
                if let (Some(q), Some(stats)) = (hydro_q.as_mut(), hydro_stats.as_mut()) {
                    if let Some(mid) = footprint.tiles.get(footprint.tiles.len() / 2) {
                        super::hydro_coupling::emit_dam_breach_hydro_dirty(
                            q,
                            stats,
                            id,
                            *mid,
                            UVec2::new(32, 32),
                        );
                    }
                }
            }
        } else if collapsed.remove(&id) {
            // Repaired: end the breach outflow.
            breach.push(crate::systems::water::BarrierBreachSpec {
                dam: Some(entity),
                clear_crest: false,
                breach_flow_m3s: 0.0,
            });
        }
        // Partial damage is no global leak any more: each damaged column lowers its own crest
        // (`publish_dam_column_crests_system`), so water flows through that notch in 2D.
    }
}

/// Integrity above which a column keeps its full crest: surface scour of the faces does not
/// lower the crest until the core is reached (Compromised). Without this, the first wave over
/// the crest cut a notch at once and the notch flow tore alternate columns out (checkerboard).
pub const DAM_CREST_HOLDS_ABOVE_INTEGRITY: f32 = 0.6;

/// Remaining crest fraction of a dam column from its integrity: full down to
/// [`DAM_CREST_HOLDS_ABOVE_INTEGRITY`], then falling to nothing at the collapse threshold.
#[must_use]
pub fn dam_column_crest_fraction(integrity: f32) -> f32 {
    let c = crate::construction::demolish::DESTRUCTIBLE_COLLAPSE_INTEGRITY;
    let hold = DAM_CREST_HOLDS_ABOVE_INTEGRITY.max(c + 1e-3);
    ((integrity - c) / (hold - c)).clamp(0.0, 1.0)
}

/// DW-3: publish each installed dam's per-column crest when its column integrity changes
/// (blast carve or flow erosion). Construction publishes; water applies
/// ([`crate::systems::water::BarrierColumnRequest`]).
pub fn publish_dam_column_crests_system(
    dams: Query<(Entity, &DamBody, &SiteFootprint)>,
    mut request: ResMut<crate::systems::water::BarrierColumnRequest>,
    mut published: Local<std::collections::HashMap<Entity, Vec<f32>>>,
) {
    published.retain(|e, _| dams.contains(*e));
    for (e, body, fp) in &dams {
        if !body.barrier_installed || body.column_integrity.len() != fp.tiles.len() {
            continue;
        }
        let fracs: Vec<f32> = body.column_integrity.iter().map(|i| dam_column_crest_fraction(*i)).collect();
        let last = published.entry(e).or_insert_with(|| vec![1.0; fracs.len()]);
        if last.len() != fracs.len() {
            *last = vec![1.0; fracs.len()];
        }
        for ((t, f), l) in fp.tiles.iter().zip(&fracs).zip(last.iter_mut()) {
            // Publish in 2 % steps: erosion moves every tick, the crest needn't.
            if (*f - *l).abs() >= 0.02 || (*f <= 0.0 && *l > 0.0) {
                request.push(*t, *f);
                *l = *f;
            }
        }
    }
}

/// A dam that leaves the world by any path (demolish confirm, structural collapse, scenario
/// teardown) releases its barrier: the crest lives in the water field, so without this the
/// despawned dam kept blocking the river as an invisible wall. Construction publishes the
/// request; water clears the crest (sole writer, [`crate::systems::water::BarrierBreachRequest`]).
pub fn release_barrier_of_removed_dams_system(
    dams: Query<(Entity, &DamBody)>,
    mut removed: RemovedComponents<DamBody>,
    mut breach: ResMut<crate::systems::water::BarrierBreachRequest>,
    mut installed: Local<std::collections::HashSet<Entity>>,
) {
    for e in removed.read() {
        if installed.remove(&e) {
            breach.push(crate::systems::water::BarrierBreachSpec {
                dam: Some(e),
                clear_crest: true,
                breach_flow_m3s: 0.0,
            });
        }
    }
    for (e, body) in &dams {
        if body.barrier_installed {
            installed.insert(e);
        } else {
            installed.remove(&e);
        }
    }
}

/// Dam must cover ≥1 water tile and reach a dry bank: not both ends of its span may be wet. The
/// span is the footprint's long axis, so a dam may be turned to cross a river running any way.
#[must_use]
pub fn dam_spans_banks(
    tiles: &[IVec2],
    is_water: impl Fn(i32, i32) -> bool,
) -> bool {
    if tiles.len() < 3 {
        return false;
    }
    let along = along_span(tiles);
    let first = tiles.iter().map(&along).min().unwrap_or(0);
    let last = tiles.iter().map(&along).max().unwrap_or(0);
    let wet = |t: &&IVec2| is_water(t.x, t.y);
    let end_wet = |end: i32| tiles.iter().filter(|t| along(t) == end).any(|t| is_water(t.x, t.y));
    last > first && tiles.iter().any(|t| wet(&t)) && !(end_wet(first) && end_wet(last))
}

/// When a dam becomes operational (and the map water field is wired), enqueue crest install. The
/// field covers the whole map, so a dam anywhere gets its barrier.
/// Re-checks every frame until installed so a late field seed still attaches the barrier.
pub fn install_barrier_from_operational_dam_system(
    mut q: Query<(Entity, &ConstructionSite, &SiteFootprint, &mut DamBody, Option<&super::dam_works::DamWorks>)>,
    mut request: ResMut<BarrierInstallRequest>,
    field: Option<Res<SurfaceWaterField>>,
) {
    if request.pending.is_some() {
        return;
    }
    for (dam, site, footprint, mut body, works) in &mut q {
        if site.archetype != SiteArchetype::Dam {
            continue;
        }
        // Its reservoir would run off over banks that are not raised yet.
        if works.is_some_and(|w| !w.done()) {
            continue;
        }
        if site.phase != SiteConstructionPhase::Operational {
            continue;
        }
        if body.barrier_installed {
            continue;
        }
        if field.as_ref().is_none_or(|f| !f.wired) {
            continue;
        }
        let Some(mid) = footprint.tiles.get(footprint.tiles.len() / 2) else {
            continue;
        };
        let half = body.half_span.max(
            footprint
                .tiles
                .iter()
                .map(|t| (t.x - mid.x).unsigned_abs())
                .max()
                .unwrap_or(1),
        );
        // DF-4.4: the barrier is exactly the dam's footprint (a single row + per-kind half span
        // missed footprint rows, so the river ran through the dam and eroded it).
        request.pending = Some(BarrierInstallSpec {
            tiles: footprint.tiles.clone(),
            world_z: mid.y,
            crest_m: body.crest_m.max(1.0),
            half_span: half.max(1),
            center_world_x: Some(mid.x),
            dam: Some(dam),
        });
        body.barrier_installed = true;
        info!(
            target: "construction::dam",
            "Dam site operational → BarrierInstallRequest z={} crest_m={}",
            mid.y,
            body.crest_m
        );
    }
}

/// Attach [`DamBody`] + [`DamControl`] on dam commits (catalog / archetype).
pub fn attach_dam_body_on_commit_system(
    mut commands: Commands,
    registry: Option<Res<crate::construction::building_definitions::BuildingDefinitionRegistry>>,
    q: Query<
        (Entity, &ConstructionSite, Option<&crate::economy::activation::BuildingDefinitionRef>),
        (Added<ConstructionSite>, Without<DamBody>),
    >,
) {
    for (e, site, def_ref) in &q {
        if site.archetype != SiteArchetype::Dam {
            continue;
        }
        let catalog_id = def_ref.map(|d| d.catalog_id.as_str());
        let def = catalog_id.and_then(|id| registry.as_ref().and_then(|r| r.get(id)));
        let kind = def
            .and_then(|d| d.dam_kind.as_deref())
            .map(|k| dam_kind_from_catalog_id(Some(k)))
            .unwrap_or_else(|| dam_kind_from_catalog_id(catalog_id));
        let crest = def
            .and_then(|d| d.crest_m)
            .unwrap_or_else(|| default_crest_m_for_kind(kind));
        // A hydro dam's catalog row is also a power plant (`utility_role: "hydro"` + plant def).
        let powerhouse = def.is_some_and(dam_def_has_powerhouse);
        let mut body = DamBody {
            kind,
            crest_m: crest.max(1.0),
            powerhouse,
            ..DamBody::default()
        };
        body.half_span = match kind {
            DamKind::Weir => 3,
            DamKind::Arch => 3,
            DamKind::Coffer => 4,
            _ => 6,
        };
        // STRUCT-ROLE: dam span tags (ends Foundation, mid Column) — filled once footprint known.
        commands.entity(e).insert((
            body,
            DamControl::default(),
            super::SiteStructuralRoles::default(),
        ));
    }
}

/// A dam catalog row that includes a powerhouse: it is also a power plant (`utility_role: "hydro"`).
#[must_use]
pub fn dam_def_has_powerhouse(def: &crate::construction::building_definitions::BuildingDefinition) -> bool {
    use crate::construction::utility_infrastructure_role::UtilityInfrastructureRole as R;
    matches!(R::resolve(def.id.as_str(), def.utility_role), Some(R::PowerPlant))
}

/// The control a dam site publishes to water: its own gates / outlets, and the turbine bank only
/// when a hydro plant is linked.
#[must_use]
pub fn dam_ops_from_control(ctrl: &DamControl, has_hydro: bool) -> crate::systems::water::DamOps {
    let turbine_m3s = if has_hydro {
        ctrl.turbines.iter().map(|t| t.effective_m3s()).sum()
    } else {
        0.0
    };
    crate::systems::water::DamOps {
        gate_open01: ctrl.gate_open01.clamp(0.0, 1.0),
        outlet_open01: ctrl.outlet_open01.clamp(0.0, 1.0),
        mid_outlet_open01: ctrl.mid_outlet_open01.clamp(0.0, 1.0),
        turbine_m3s,
    }
}

/// Publish every dam site's [`DamControl`] to water, keyed by the dam entity (WM-3). Each dam in
/// the field runs on its own entry; water is the only reader. Control may be set before the
/// barrier is installed, so a scenario can pre-set gates. Entries of dams that left the world
/// are dropped.
pub fn mirror_dam_control_to_barrier_system(
    dams: Query<(Entity, &DamBody, &DamControl)>,
    mut book: ResMut<crate::systems::water::BarrierControlBook>,
) {
    let mut seen = 0_usize;
    for (e, body, ctrl) in &dams {
        seen += 1;
        let ops = dam_ops_from_control(ctrl, body.powerhouse);
        if book.get(e) != Some(ops) {
            book.set(e, ops);
        }
    }
    if book.len() != seen {
        book.retain(|e| dams.contains(e));
    }
}

/// Infer kind from catalog id / display tokens (embankment default).
#[must_use]
pub fn dam_kind_from_catalog_id(catalog_id: Option<&str>) -> DamKind {
    let Some(id) = catalog_id.map(str::to_ascii_lowercase) else {
        return DamKind::Embankment;
    };
    if id.contains("arch") {
        DamKind::Arch
    } else if id.contains("buttress") {
        DamKind::Buttress
    } else if id.contains("weir") {
        DamKind::Weir
    } else if id.contains("coffer") {
        DamKind::Coffer
    } else if id.contains("gravity") || id.contains("crib") {
        DamKind::Gravity
    } else {
        DamKind::Embankment
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Erosion runs on water time: a time skip that moves the sim clock by hours while the
    /// solver advances seconds erodes for seconds.
    #[test]
    fn dam_erosion_counts_water_seconds_not_skipped_sim_time() {
        let mut last = None;
        assert_eq!(dam_erosion_dt_s(Some(100.0), &mut last, 24_000.0), 0.0, "first look only arms the clock");
        assert_eq!(dam_erosion_dt_s(Some(102.0), &mut last, 24_000.0), 2.0);
        assert_eq!(dam_erosion_dt_s(Some(101.0), &mut last, 24_000.0), 0.0, "a reset never erodes backwards");
        assert_eq!(dam_erosion_dt_s(None, &mut last, 1.5), 1.5, "no water field: sim step");
    }

    /// A dam despawned by any path (demolish funnel) releases its crest in the water field.
    #[test]
    fn removed_dam_releases_its_barrier() {
        let mut app = App::new();
        app.init_resource::<crate::systems::water::BarrierBreachRequest>()
            .add_systems(Update, release_barrier_of_removed_dams_system);
        let dam = app
            .world_mut()
            .spawn(DamBody { barrier_installed: true, ..default() })
            .id();
        let unbuilt = app.world_mut().spawn(DamBody::default()).id();
        app.update();
        app.world_mut().despawn(unbuilt);
        app.update();
        assert!(
            app.world_mut().resource_mut::<crate::systems::water::BarrierBreachRequest>().drain_merged().is_none(),
            "a dam with no barrier releases nothing"
        );
        app.world_mut().despawn(dam);
        app.update();
        let spec = app
            .world_mut()
            .resource_mut::<crate::systems::water::BarrierBreachRequest>()
            .drain_merged()
            .expect("despawned dam must release its crest");
        assert!(spec.clear_crest);
    }

    /// Every dam site publishes its own control (turbines only with a linked plant); entries of
    /// dams that left the world are dropped.
    #[test]
    fn centred_span_centers_on_anchor() {
        let (origin, fp) = centred_span_footprint((160, 160), 12, 2);
        assert_eq!(origin.x, 154);
        assert_eq!(origin.z, 159);
        assert_eq!(fp.width, 12);
        assert_eq!(fp.depth, 2);
        assert!(origin.x <= 160 && origin.x + fp.width > 160);
    }

    #[test]
    fn breach_flood_over_the_toe_wrecks_the_powerhouse_tailwater_does_not() {
        // Ordinary tailwater: no loss however long.
        assert_eq!(powerhouse_integrity_after_flood(1.0, 3.5, 3600.0), 1.0);
        // Breach wave at the wreck depth for a minute: gone.
        let wave = POWERHOUSE_FLOOD_DEPTH_M + POWERHOUSE_FLOOD_WRECK_M;
        assert!(powerhouse_integrity_after_flood(1.0, wave, 60.0) <= 1e-4);
        // A shallower surge only scars it.
        let scar = powerhouse_integrity_after_flood(1.0, POWERHOUSE_FLOOD_DEPTH_M + 2.0, 20.0);
        assert!(scar > 0.8 && scar < 1.0, "{scar}");
        // The powerhouse row sits just downstream of the dam, across the middle of its span.
        let dam: Vec<IVec2> = (154..166).flat_map(|x| [IVec2::new(x, 159), IVec2::new(x, 160)]).collect();
        let ph = dam_powerhouse_tiles(&dam, IVec2::NEG_Y);
        assert!(!ph.is_empty() && ph.iter().all(|t| t.y == 158), "{ph:?}");
        assert!(ph.iter().any(|t| t.x == 160), "covers the river axis: {ph:?}");
    }

    #[test]
    fn hydro_dam_rows_carry_a_powerhouse_and_stay_dams() {
        use crate::construction::{default_buildings_dir, load_building_definitions_from_dir};
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        for (id, powerhouse) in [
            ("dam_embankment_hydro_v1", true),
            ("dam_gravity_hydro_v1", true),
            ("dam_embankment_v1", false),
            ("dam_gravity_v1", false),
        ] {
            let def = reg.get(id).unwrap_or_else(|| panic!("{id} in catalog"));
            assert_eq!(def.site_archetype, SiteArchetype::Dam, "{id} is a dam");
            assert_eq!(dam_def_has_powerhouse(def), powerhouse, "{id} powerhouse");
        }
    }

    #[test]
    fn flooded_powerhouse_is_recorded_and_named_apart_from_the_dam() {
        let mut water = dam_field(0.0);
        water.depth_m.fill(20.0);
        let mut clock = crate::systems::sim_control::SimStepClock::default();
        clock.due = 1;
        let mut app = App::new();
        app.insert_resource(water)
            .insert_resource(clock)
            .add_systems(Update, flood_damage_dam_powerhouse_system);
        let footprint = SiteFootprint { tiles: vec![IVec2::new(2, 2)], layer: crate::strategic::LayerType::Surface };
        let dam = app.world_mut().spawn((DamBody { powerhouse: true, ..default() }, footprint.clone())).id();
        let rising = ConstructionSite {
            site_id: 1,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Dam,
            phase: crate::strategic::SiteConstructionPhase::UnderConstruction,
            operational_readiness: 0.0,
        };
        let unbuilt = app.world_mut().spawn((DamBody { powerhouse: true, ..default() }, footprint, rising)).id();
        app.update();
        assert_eq!(app.world().get::<DamBody>(unbuilt).unwrap().powerhouse_integrity_01, 1.0, "no hall there yet");
        let body = app.world().get::<DamBody>(dam).unwrap();
        let lost = 1.0 - body.powerhouse_integrity_01;
        assert!(lost > 0.0);
        assert!((body.powerhouse_causes.amount(DamageCause::Flood) - lost).abs() < 1e-6);
        assert_eq!(body.damage_cause_line(None).unwrap(), "Powerhouse damaged by flood water");
        let mut columns = [1.0_f32];
        let mut structure = DamageRecord::default();
        structure.set(DamageCause::Blast, &mut columns, 0, 0.5);
        assert_eq!(
            body.damage_cause_line(Some(structure)).unwrap(),
            "Damaged by explosions; powerhouse damaged by flood water"
        );
    }

    #[test]
    fn mirror_publishes_each_dams_own_control() {
        use crate::systems::water::{BarrierControlBook, DamTurbineUnit};
        let mut app = App::new();
        app.init_resource::<BarrierControlBook>()
            .add_systems(Update, mirror_dam_control_to_barrier_system);
        let turbines = [DamTurbineUnit { setpoint_m3s: 20.0, available01: 1.0 }; 3];
        let a = app
            .world_mut()
            .spawn((
                DamBody { powerhouse: true, ..default() },
                DamControl { gate_open01: 0.9, outlet_open01: 0.1, turbines, ..default() },
            ))
            .id();
        let b = app
            .world_mut()
            .spawn((
                DamBody::default(),
                DamControl { gate_open01: 0.0, outlet_open01: 0.7, turbines, ..default() },
            ))
            .id();
        app.update();
        let book = app.world().resource::<BarrierControlBook>();
        let (oa, ob) = (book.get(a).unwrap(), book.get(b).unwrap());
        assert_eq!((oa.gate_open01, oa.outlet_open01, oa.turbine_m3s), (0.9, 0.1, 60.0));
        assert_eq!((ob.gate_open01, ob.outlet_open01, ob.turbine_m3s), (0.0, 0.7, 0.0), "no powerhouse, no turbine");
        app.world_mut().despawn(b);
        app.update();
        let book = app.world().resource::<BarrierControlBook>();
        assert!(book.get(b).is_none() && book.get(a).is_some() && book.len() == 1);
    }

    /// 5×5 ROI on a 300 m valley floor (real terrain metres), dam row at z=2.
    fn dam_field(up_depth: f32) -> crate::systems::water::SurfaceWaterField {
        let mut f = crate::systems::water::SurfaceWaterField::default();
        f.allocate(0, 0, 5, 5, vec![300.0; 25], 0.0);
        f.install_barrier_row(2, 10.0, 1, Some(2));
        for z in 3..5 {
            for x in 0..5 {
                let i = f.idx(x, z);
                f.depth_m[i] = up_depth;
            }
        }
        f
    }

    /// CLOSE-D2: crest is the dam height above the span's bed (not an absolute elevation).
    #[test]
    fn close_d2_crest_is_height_above_bed() {
        let f = dam_field(0.0);
        let i = f.idx(2, 2);
        assert!((f.hydraulics.barrier_crest_m[i] - 310.0).abs() < 1e-3);
    }

    /// CLOSE-D2: a full reservoir below the crest does not erode the dam body.
    #[test]
    fn close_d2_no_erosion_below_crest() {
        let f = dam_field(8.0);
        let v = dam_face_velocities_m_s(&f, &[IVec2::new(2, 2)]);
        assert_eq!(v, vec![0.0]);
    }

    /// CLOSE-D2: overtopping gives a real face velocity that erodes an embankment.
    #[test]
    fn close_d2_overtopping_erodes_embankment() {
        let f = dam_field(12.0); // 2 m over a 10 m crest
        let v = dam_face_velocities_m_s(&f, &[IVec2::new(2, 2)])[0];
        assert!((v - 0.6 * (2.0 * 9.81 * 2.0_f32).sqrt()).abs() < 1e-3);
        let mut cols = [1.0_f32];
        let mean = erode_dam_columns_by_flow(&mut cols, DamKind::Embankment, v, 10.0);
        assert!(mean < 1.0);
    }

    #[test]
    fn overtopping_wear_on_a_dam_is_recorded_as_flood_water() {
        let mut app = App::new();
        app.insert_resource(dam_field(12.0))
            .init_resource::<crate::systems::sim_control::SimStepClock>()
            .init_resource::<crate::systems::water::BarrierBreachRequest>()
            .add_systems(Update, dam_integrity_progress_system);
        let dam = app
            .world_mut()
            .spawn((
                DamBody { barrier_installed: true, ..default() },
                SiteFootprint { tiles: vec![IVec2::new(2, 2)], layer: crate::strategic::LayerType::Surface },
                DestructibleDamage::default(),
            ))
            .id();
        app.update();
        app.world_mut().resource_mut::<SurfaceWaterField>().flow_elapsed_s += 10.0;
        app.update();
        let world = app.world();
        let lost = 1.0 - world.get::<DamBody>(dam).unwrap().integrity_01;
        let causes = world.get::<DestructibleDamage>(dam).unwrap().causes;
        assert!(lost > 0.0);
        assert!((causes.amount(DamageCause::Flood) - lost).abs() < 1e-6);
        assert_eq!(causes.line(), "Damaged by flood water");
    }

    fn breach_app(field: SurfaceWaterField, tiles: Vec<IVec2>, body: DamBody) -> (App, Entity) {
        use crate::systems::water as water;
        let mut app = App::new();
        app.insert_resource(field)
            .init_resource::<crate::systems::sim_control::SimStepClock>()
            .init_resource::<water::BarrierBreachRequest>()
            .init_resource::<water::BarrierColumnRequest>()
            .add_systems(
                Update,
                (
                    dam_integrity_progress_system,
                    publish_dam_column_crests_system,
                    water::apply_barrier_breach_request_system,
                    water::apply_barrier_column_request_system,
                )
                    .chain(),
            );
        let layer = crate::strategic::LayerType::Surface;
        let dam = app.world_mut().spawn((body, SiteFootprint { tiles, layer })).id();
        (app, dam)
    }

    fn step_water_clock(app: &mut App) {
        app.world_mut().resource_mut::<SurfaceWaterField>().flow_elapsed_s += 1.0;
        app.update();
    }

    /// A collapse opens the failed columns only; repair closes them all again.
    #[test]
    fn collapse_keeps_standing_columns_and_repair_restores_all() {
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 9, 9, vec![100.0; 81], 0.0);
        let tiles: Vec<IVec2> = (0..9).map(|x| IVec2::new(x, 4)).collect();
        f.install_barrier_tiles(&tiles, 10.0);
        let mut columns = vec![0.0; 9];
        columns[0] = 1.0;
        columns[8] = 1.0;
        let body = DamBody { barrier_installed: true, column_integrity: columns, integrity_01: 2.0 / 9.0, ..default() };
        let (mut app, dam) = breach_app(f, tiles.clone(), body);
        app.update();
        step_water_clock(&mut app);
        let crest = |app: &App, x: usize| {
            let f = app.world().resource::<SurfaceWaterField>();
            f.hydraulics.barrier_crest_m[f.idx(x as u32, 4)]
        };
        assert!(app.world().get::<DamBody>(dam).unwrap().damage_stage.is_terminal());
        assert_eq!((crest(&app, 0), crest(&app, 4), crest(&app, 8)), (110.0, 0.0, 110.0));
        assert!(app.world().resource::<SurfaceWaterField>().breach_flow_m3s > 0.0);

        let mut water = app.world().resource::<SurfaceWaterField>().clone();
        for z in 5..9 {
            for x in 0..9 {
                let i = water.idx(x, z);
                water.depth_m[i] = 5.0;
            }
        }
        water.recompute_mass();
        water.step_virtual_pipes_sub(0.5);
        assert_eq!(water.depth_m[water.idx(0, 4)], 0.0, "a standing column blocks water");
        assert!(water.depth_m[water.idx(4, 4)] > 0.0, "a failed column passes it");

        let mut body = app.world_mut().get_mut::<DamBody>(dam).unwrap();
        assert!(crate::construction::site_repair::repair_site_columns(None, None, Some(&mut body)) > 0);
        step_water_clock(&mut app);
        assert!((0..9).all(|x| crest(&app, x) == 110.0), "repair restores every column");
        assert_eq!(app.world().resource::<SurfaceWaterField>().breach_flow_m3s, 0.0);
    }

    #[test]
    fn standing_column_of_a_collapsed_dam_still_erodes() {
        let body = DamBody {
            barrier_installed: true,
            damage_stage: DestructibleDamageStage::Collapsed,
            ..default()
        };
        let (mut app, dam) = breach_app(dam_field(12.0), vec![IVec2::new(2, 2)], body);
        app.update();
        step_water_clock(&mut app);
        let body = app.world().get::<DamBody>(dam).unwrap();
        assert!(body.column_integrity[0] < 1.0);
        assert!(body.damage_stage.is_terminal());
    }

    #[test]
    fn dam_spans_banks_validation_requires_water_and_dry_ends() {
        let tiles = vec![
            IVec2::new(0, 5),
            IVec2::new(1, 5),
            IVec2::new(2, 5),
            IVec2::new(3, 5),
            IVec2::new(4, 5),
        ];
        let is_water = |x: i32, _z: i32| x == 2 || x == 3;
        assert!(dam_spans_banks(&tiles, is_water));
        let all_dry = |_x: i32, _z: i32| false;
        assert!(!dam_spans_banks(&tiles, all_dry));
        let all_wet = |_x: i32, _z: i32| true;
        assert!(!dam_spans_banks(&tiles, all_wet));
    }

    /// A river may run any way: the same dam turned a quarter is just as good, and its powerhouse
    /// stands on the downstream side.
    #[test]
    fn a_turned_dam_crosses_an_east_west_river() {
        let dam: Vec<IVec2> = (0..12).flat_map(|y| [IVec2::new(7, y), IVec2::new(8, y)]).collect();
        let river = |_x: i32, y: i32| (4..=8).contains(&y);
        assert!(dam_spans_banks(&dam, river));
        assert!(!dam_spans_banks(&dam, |_, _| true));
        assert_eq!(dam_span_tiles(&dam), 11);
        assert!(dam_kind_site_suitable(DamKind::Gravity, &dam, true));
        for (downstream, x) in [(IVec2::X, 9), (IVec2::NEG_X, 6)] {
            let hall = dam_powerhouse_tiles(&dam, downstream);
            assert_eq!(hall.len(), 5, "{hall:?}");
            assert!(hall.iter().all(|t| t.x == x && river(t.x, t.y)), "{downstream}: {hall:?}");
        }
        for downstream in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            let turn = DamTurn::new(downstream);
            let t = IVec2::new(3, -5);
            assert_eq!(turn.tile_to_dam(turn.tile_to_map(t)), t);
            assert_eq!(turn.to_map(Vec2::NEG_Y), downstream.as_vec2());
        }
    }

    #[test]
    fn dam_kind_site_suitability_arch_rejects_wide_soft() {
        let narrow: Vec<IVec2> = (0..=5).map(|x| IVec2::new(x, 0)).collect();
        assert!(dam_kind_site_suitable(DamKind::Arch, &narrow, false));
        let wide: Vec<IVec2> = (0..=12).map(|x| IVec2::new(x, 0)).collect();
        assert!(!dam_kind_site_suitable(DamKind::Arch, &wide, true));
        assert!(dam_kind_site_suitable(DamKind::Embankment, &wide, true));
        let weir: Vec<IVec2> = (0..=4).map(|x| IVec2::new(x, 0)).collect();
        assert!(dam_kind_site_suitable(DamKind::Weir, &weir, false));
    }

    #[test]
    fn dam_barrier_profile_spillway_orifice_within_2pct() {
        use crate::systems::water::BarrierHydraulics;
        let h = BarrierHydraulics {
            barrier_crest_m: vec![40.0; 8],
            spillway_length_m: 40.0,
            outlet_area_m2: 8.0,
            mid_outlet_area_m2: 4.0,
            turbine_design_m3s: 0.0,
            min_release_m3s: 0.0,
            spillway_c: 1.7,
            orifice_cd: 0.6,
            ..Default::default()
        };
        let head = 2.0_f32;
        let gate = 0.5_f32;
        let outlet = 0.35_f32;
        let q_spill = h.spillway_flow_m3s(head, gate);
        let q_orifice = h.outlet_flow_m3s(head, outlet);
        let expect_spill = 1.7 * 40.0 * gate * head.powf(1.5);
        let expect_orifice = 0.6 * 8.0 * outlet * (2.0 * crate::systems::water::G_MPS2 * head).sqrt();
        assert!(
            (q_spill - expect_spill).abs() / expect_spill <= 0.02,
            "spillway ±2%: got {q_spill} expect {expect_spill}"
        );
        assert!(
            (q_orifice - expect_orifice).abs() / expect_orifice <= 0.02,
            "orifice ±2%: got {q_orifice} expect {expect_orifice}"
        );
        // Operational dam crest install feeds the same hydraulics profile.
        let crest_m = 40.0_f32;
        assert!((h.barrier_crest_m.iter().copied().sum::<f32>() / 8.0 - crest_m).abs() < 1e-3);
    }

    #[test]
    fn leak_grows_by_erosion() {
        let mut cols = vec![1.0_f32; 4];
        let mean0 = erode_dam_columns_by_flow(&mut cols, DamKind::Embankment, 0.2, 10.0);
        assert!((mean0 - 1.0).abs() < 1e-4, "below critical velocity: no erosion");
        let mean1 = erode_dam_columns_by_flow(&mut cols, DamKind::Embankment, 2.5, 30.0);
        assert!(mean1 < mean0, "embankment erodes above critical velocity");
        let q0 = leak_flow_from_integrity(mean0);
        let q1 = leak_flow_from_integrity(mean1);
        assert!(q1 > q0, "leak orifice grows as integrity falls");
        let mut concrete = vec![1.0_f32; 4];
        let c_mean = erode_dam_columns_by_flow(&mut concrete, DamKind::Gravity, 2.5, 30.0);
        assert!(
            c_mean > mean1,
            "gravity concrete resists more than embankment at same flow"
        );
    }

    #[test]
    fn vd_d3_notch_flow_widens_adjacent_columns() {
        // Open mid notch with fast flow; abutments start intact — undercutting chips them.
        let mut cols = vec![1.0, 1.0, 0.2, 1.0, 1.0];
        let speeds = vec![0.0, 0.0, 3.5, 0.0, 0.0];
        let tiles: Vec<IVec2> = (0..5).map(|x| IVec2::new(x, 0)).collect();
        let lost =
            widen_breach_notch_along_span(&mut cols, &speeds, &tiles, IVec2::NEG_Y, DamKind::Embankment, 40.0, 20.0);
        assert!(lost > 0.0, "edge chip should remove integrity");
        assert!(cols[1] < 1.0 && cols[3] < 1.0, "neighbours of the notch must erode: {cols:?}");
        assert!((cols[0] - 1.0).abs() < 1e-4, "far abutment stays until the notch reaches it");
    }

    /// Fast water runs through every open column of a 20-column dam until nothing changes.
    fn after_a_long_flood(kind: DamKind, height_m: f32, mut cols: Vec<f32>) -> Vec<f32> {
        let tiles: Vec<IVec2> = (0..cols.len() as i32).map(|x| IVec2::new(x, 0)).collect();
        for _ in 0..2_000 {
            let speeds: Vec<f32> = cols.iter().map(|c| if *c <= 0.55 { 8.0 } else { 0.0 }).collect();
            let _ = widen_breach_notch_along_span(&mut cols, &speeds, &tiles, IVec2::NEG_Y, kind, height_m, 1.0);
        }
        cols
    }

    #[test]
    fn a_gap_takes_cracked_columns_and_leaves_sound_ends() {
        let mut dam = vec![1.0; 20];
        dam[10] = 0.0;
        dam[11] = 0.5;
        dam[12] = 0.59;
        let concrete = after_a_long_flood(DamKind::Gravity, 40.0, dam.clone());
        assert!(concrete[10..=12].iter().all(|c| *c <= 0.0), "cracked blocks crumble: {concrete:?}");
        assert!(concrete[..10].iter().chain(&concrete[13..]).all(|c| *c == 1.0), "sound blocks stand: {concrete:?}");

        // 40 m high: the gap grows to about 160 m, ten tiles.
        let earth = after_a_long_flood(DamKind::Embankment, 40.0, dam.clone());
        let gap = earth.iter().filter(|c| **c <= 0.55).count();
        assert!((10..=12).contains(&gap), "{gap}: {earth:?}");
        assert!(earth[0] == 1.0 && earth[19] == 1.0, "ends stand: {earth:?}");
        let low = after_a_long_flood(DamKind::Embankment, 12.0, dam);
        assert!(low.iter().filter(|c| **c <= 0.55).count() < gap, "a lower dam breaks narrower");
    }
}
