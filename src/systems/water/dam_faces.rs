//! WM-3 — each dam's own control and its faces in the solver.
//!
//! A [`DamSite`] carries its own [`DamOps`] (gates, outlets, turbines). Its outlets, spillways and
//! turbines are not numbers that something teleports water for: they are pipes between the cell
//! above the dam and the cell below it, driven by the local head across the face with the orifice /
//! weir laws of [`BarrierHydraulics::face_flows`], and applied inside the 2D kernel
//! ([`super::step_kernel`]) with the same donor limiter as every other face. What reaches the river
//! below is exactly what left the reservoir.

use bevy::prelude::*;

use super::surface_water::{
    BarrierHydraulics, SurfaceWaterField, SPILLWAY_FREEBOARD_M,
};
use super::tiles::{WaterTileGrid, EDGE_DRY_M};
use super::BarrierControlIntent;

/// Dam cells whose bed is within this of the dam's invert are the channel (the river's own bed):
/// the outlet works discharge there.
pub const CHANNEL_BAND_M: f32 = 1.0;
/// Mid-level outlet centreline as a share of the dam height above the invert.
pub const MID_OUTLET_HEIGHT_FRAC: f32 = 0.4;
/// Turbines draw only while the head over the powerhouse intake is at least this (m).
pub const TURBINE_MIN_HEAD_M: f32 = 0.5;
/// Rows searched up / down from a dam cell for the open cell on each side of a thick dam.
const FACE_SEARCH_CELLS: usize = 8;
/// A source pipe (far-field release) has no donor cell in the field.
pub(super) const NO_DONOR: usize = usize::MAX;

/// Operating state of one dam's outlet works.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamOps {
    /// Gated spillway bays 0..1.
    pub gate_open01: f32,
    /// Low-level / bottom outlet 0..1.
    pub outlet_open01: f32,
    /// Mid-level outlet 0..1.
    pub mid_outlet_open01: f32,
    /// Effective turbine discharge (m3/s), availability already applied.
    pub turbine_m3s: f32,
}

impl DamOps {
    /// Every opening shut, no turbine.
    #[must_use]
    pub fn shut(&self) -> bool {
        self.outlet_open01 < 0.05
            && self.mid_outlet_open01 < 0.05
            && self.gate_open01 < 0.05
            && self.turbine_m3s < 0.5
    }

    /// Controlled releases at most a trickle (the reservoir is filling).
    #[must_use]
    pub fn mostly_shut(&self) -> bool {
        self.outlet_open01.max(self.mid_outlet_open01) <= 0.2
            && self.gate_open01 <= 0.2
            && self.turbine_m3s < 1.0
    }
}

impl From<&BarrierControlIntent> for DamOps {
    fn from(c: &BarrierControlIntent) -> Self {
        Self {
            gate_open01: c.gate_open01.clamp(0.0, 1.0),
            outlet_open01: c.outlet_open01.clamp(0.0, 1.0),
            mid_outlet_open01: c.mid_outlet_open01.clamp(0.0, 1.0),
            turbine_m3s: c.effective_turbine_m3s().max(0.0),
        }
    }
}

/// Discharge through one face (or a whole dam), by path.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceFlows {
    pub outlet: f32,
    pub mid: f32,
    pub spill: f32,
    pub turbine: f32,
    /// Over the crest (embankment overtopping); only the far-field release carries it here, the
    /// 2D solver moves crest flow through the wall faces themselves.
    pub over: f32,
}

impl FaceFlows {
    #[must_use]
    pub fn total(&self) -> f32 {
        self.outlet + self.mid + self.spill + self.turbine + self.over
    }

    fn scaled(&self, s: f32) -> Self {
        Self {
            outlet: self.outlet * s,
            mid: self.mid * s,
            spill: self.spill * s,
            turbine: self.turbine * s,
            over: self.over * s,
        }
    }
}

/// Released discharge of one dam over the last step, and its head (what hydro and the dump read).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamFlows {
    pub outlet_m3s: f32,
    pub mid_outlet_m3s: f32,
    /// Gated + emergency spillway over the sill.
    pub spillway_m3s: f32,
    /// Over the embankment crest (the 2D wall flux).
    pub overtop_m3s: f32,
    pub turbine_m3s: f32,
    /// Highest water surface right above the dam (m); the invert when dry.
    pub up_surface_m: f32,
    /// Gross head over the powerhouse intake: `up_surface - invert` (m).
    pub head_m: f32,
}

impl DamFlows {
    #[must_use]
    pub fn released_m3s(&self) -> f32 {
        self.outlet_m3s + self.mid_outlet_m3s + self.spillway_m3s + self.overtop_m3s + self.turbine_m3s
    }
}

/// Elevations a dam's openings sit at.
#[derive(Clone, Copy, Debug)]
pub struct DamGeometry {
    pub invert_m: f32,
    pub mid_sill_m: f32,
    /// Spillway sill (crest minus the freeboard); infinite without a crest.
    pub sill_m: f32,
}

impl DamGeometry {
    /// Lowest opening in use: the surface a pipe can drain its upstream cell down to.
    fn floor_for(&self, f: &FaceFlows) -> f32 {
        if f.outlet > 0.0 || f.turbine > 0.0 {
            self.invert_m
        } else if f.mid > 0.0 {
            self.mid_sill_m
        } else {
            self.sill_m
        }
    }
}

/// A channel column of a dam: the open cells just above and below its crest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DamFace {
    pub up: usize,
    pub down: usize,
}

/// One solver pipe for the current sub-step.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pipe {
    pub from: usize,
    pub to: usize,
    pub dam: usize,
    pub req: FaceFlows,
    /// Discharge actually moved (after the donor limiter).
    pub q: f32,
}

/// Which side of a dam is upstream. The river crosses the dam along `downstream` (a unit tile
/// axis, read from the ground at install); a cell is upstream when its position along that axis
/// falls short of the dam's upstream face `up_s`. A dam across an east-west river is as much a
/// dam as one across a north-south river.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct DamAxis {
    pub downstream: IVec2,
    /// Smallest `along` over the dam's cells (its upstream face).
    pub up_s: i32,
}

impl Default for DamAxis {
    fn default() -> Self {
        Self { downstream: IVec2::NEG_Y, up_s: 0 }
    }
}

impl DamAxis {
    /// Axis of a dam on `cells` (row-major, width `w`) whose river runs `downstream`.
    #[must_use]
    pub fn of_cells(cells: &[usize], w: usize, downstream: IVec2) -> Self {
        let mut axis = Self { downstream, up_s: 0 };
        axis.up_s = cells
            .iter()
            .map(|&i| axis.along((i % w.max(1)) as u32, (i / w.max(1)) as u32))
            .min()
            .unwrap_or(0);
        axis
    }

    /// Position of local cell `(x, z)` along the river (grows downstream).
    #[inline]
    #[must_use]
    pub fn along(&self, x: u32, z: u32) -> i32 {
        x as i32 * self.downstream.x + z as i32 * self.downstream.y
    }

    #[inline]
    #[must_use]
    pub fn is_upstream(&self, x: u32, z: u32) -> bool {
        self.along(x, z) < self.up_s
    }

    /// The river runs along x (the dam spans z).
    #[inline]
    #[must_use]
    pub fn river_along_x(&self) -> bool {
        self.downstream.x != 0
    }
}

/// One installed dam: crest cells, per-dam numbers for the column-damage model, its own control
/// and the discharge it released. Runtime only (rebuilt from the crest cells on load).
#[derive(Clone, Debug, Default)]
pub struct DamSite {
    pub cells: Vec<usize>,
    pub invert_m: f32,
    /// Dam height above its invert; 0 = installed as a bare row (no column damage model).
    pub height_m: f32,
    pub damaged: bool,
    /// Which way the river crosses it.
    pub axis: DamAxis,
    pub owner: Option<Entity>,
    /// This dam's gates / outlets / turbines.
    pub ops: DamOps,
    /// Released discharge of the last step.
    pub flows: DamFlows,
    pub(super) faces: Vec<DamFace>,
    /// Volumes (m3) released since the step began, by path.
    pub(super) acc: DamFlows,
}

impl DamSite {
    #[must_use]
    pub fn new(cells: Vec<usize>, invert_m: f32, height_m: f32, axis: DamAxis, owner: Option<Entity>) -> Self {
        Self { cells, invert_m, height_m, axis, owner, ..Self::default() }
    }

    /// Spill crest of this dam: the lowest standing crest cell (0 when none stands).
    #[must_use]
    pub fn crest_m(&self, barrier_crest_m: &[f32]) -> f32 {
        let c = self
            .cells
            .iter()
            .filter_map(|&i| barrier_crest_m.get(i).copied())
            .filter(|c| *c > 0.0)
            .fold(f32::INFINITY, f32::min);
        if c.is_finite() { c } else { 0.0 }
    }

    /// Openings of this dam while `crest_m` ([`Self::crest_m`]) stands. The spillway sill belongs to
    /// the dam as built: a damaged column spills over its own notch and must not lower every bay.
    #[must_use]
    pub fn geometry(&self, crest_m: f32) -> DamGeometry {
        let built_m = if self.height_m > 0.0 { self.invert_m + self.height_m } else { crest_m };
        DamGeometry {
            invert_m: self.invert_m,
            mid_sill_m: self.invert_m + MID_OUTLET_HEIGHT_FRAC * self.height_m.max(0.0),
            sill_m: if crest_m > 0.0 {
                (built_m - SPILLWAY_FREEBOARD_M).max(self.invert_m)
            } else {
                f32::INFINITY
            },
        }
    }
}

impl BarrierHydraulics {
    /// Discharge through one dam face that carries `share` of the dam's openings, from the local
    /// water surfaces above (`eta_up`) and below (`eta_down`, `-inf` = free discharge).
    ///
    /// Orifices (low + mid outlet): `Cd·A·open·sqrt(2g·h)` with `h` over the higher of the tailwater
    /// and the opening's centreline; a minimum release floors the low outlet. Spillways (gated bay
    /// + the ungated emergency bay) are weirs over the sill, throttled by submergence. A turbine
    /// draws its setpoint while the intake head holds.
    #[must_use]
    pub fn face_flows(
        &self,
        ops: &DamOps,
        geo: &DamGeometry,
        eta_up: f32,
        eta_down: f32,
        share: f32,
    ) -> FaceFlows {
        let tail = |sill: f32| eta_down.max(sill);
        let mut f = FaceFlows::default();
        if ops.outlet_open01 >= 0.05 {
            let head = eta_up - tail(geo.invert_m);
            if head > 0.0 {
                f.outlet = self
                    .outlet_flow_m3s(head, ops.outlet_open01)
                    .max(self.min_release_m3s * ops.outlet_open01.clamp(0.0, 1.0))
                    * share;
            }
        }
        if ops.mid_outlet_open01 >= 0.05 {
            let head = eta_up - tail(geo.mid_sill_m);
            if head > 0.0 {
                f.mid = self.mid_outlet_flow_m3s(head, ops.mid_outlet_open01) * share;
            }
        }
        let h_sill = eta_up - geo.sill_m;
        if h_sill > 0.0 {
            // Villemonte submergence: a drowned weir passes less than a free one.
            let s = ((eta_down - geo.sill_m).max(0.0) / h_sill).min(1.0);
            let free = (1.0 - s.powf(1.5)).max(0.0).powf(0.385);
            f.spill = (self.spillway_flow_m3s(h_sill, ops.gate_open01)
                + self.emergency_spillway_flow_m3s(h_sill))
                * share
                * free;
        }
        if ops.turbine_m3s > 0.0 && eta_up - geo.invert_m > TURBINE_MIN_HEAD_M {
            f.turbine = ops.turbine_m3s.clamp(0.0, self.turbine_design_m3s.max(0.0)) * share;
        }
        f
    }
}

impl SurfaceWaterField {
    /// Set every dam's control: `f` is asked once per dam with its owner entity.
    pub fn set_dam_ops(&mut self, mut f: impl FnMut(Option<Entity>) -> DamOps) {
        for d in &mut self.dams {
            d.ops = f(d.owner);
        }
    }

    /// Control of the dam at `index` (0 = primary).
    #[must_use]
    pub fn dam_ops(&self, index: usize) -> Option<DamOps> {
        self.dams.get(index).map(|d| d.ops)
    }

    /// Released discharge of every installed dam over the last step, with its owner.
    pub fn dam_flows(&self) -> impl Iterator<Item = (Option<Entity>, DamFlows)> + '_ {
        self.dams.iter().map(|d| (d.owner, d.flows))
    }

    /// Discharge of the dam owned by `owner` over the last step.
    #[must_use]
    pub fn dam_flows_of(&self, owner: Entity) -> Option<DamFlows> {
        self.dams.iter().find(|d| d.owner == Some(owner)).map(|d| d.flows)
    }

    /// Rebuild each dam's channel faces from its crest cells (a dam may lose columns).
    pub(super) fn refresh_dam_faces(&mut self) {
        let (w, h) = (self.width.max(1) as usize, self.height as usize);
        for k in 0..self.dams.len() {
            let mut faces: Vec<DamFace> = Vec::new();
            let site = &self.dams[k];
            for &i in &site.cells {
                let standing = self.hydraulics.barrier_crest_m.get(i).is_some_and(|c| *c > 0.0);
                if !standing || self.bed_m[i] > site.invert_m + CHANNEL_BAND_M {
                    continue;
                }
                let p = IVec2::new((i % w) as i32, (i / w) as i32);
                let d = site.axis.downstream;
                let open = |j: usize| self.hydraulics.barrier_crest_m[j] <= 0.0;
                let cell = |q: IVec2| {
                    (q.x >= 0 && q.y >= 0 && (q.x as usize) < w && (q.y as usize) < h)
                        .then(|| q.y as usize * w + q.x as usize)
                };
                // Search across a thick dam: upstream against the river, downstream with it.
                let search = |dir: IVec2| {
                    (1..=FACE_SEARCH_CELLS as i32)
                        .map(|s| cell(p + dir * s))
                        .take_while(Option::is_some)
                        .flatten()
                        .find(|j| open(*j))
                };
                let (up, down) = (search(-d), search(d));
                if let (Some(up), Some(down)) = (up, down) {
                    let face = DamFace { up, down };
                    if !faces.contains(&face) {
                        faces.push(face);
                    }
                }
            }
            self.dams[k].faces = faces;
        }
    }

    /// Pipes of the current sub-step. With `far` set, the primary dam's release comes from the
    /// far-field reservoir (no donor cell); every other face is driven by its own local head.
    pub(super) fn collect_dam_pipes(
        &self,
        dt_s: f32,
        tg: &WaterTileGrid,
        far: Option<&FaceFlows>,
        out: &mut Vec<Pipe>,
    ) {
        let w = self.width.max(1) as usize;
        let cell_a = self.dx_m * self.dx_m;
        for (k, d) in self.dams.iter().enumerate() {
            let n = d.faces.len();
            let crest = d.crest_m(&self.hydraulics.barrier_crest_m);
            if n == 0 || crest <= 0.0 {
                continue;
            }
            let geo = d.geometry(crest);
            let share = 1.0 / n as f32;
            let far_release = if k == 0 { far } else { None };
            for f in &d.faces {
                let (tu, td) = (tg.tile_of((f.up % w) as u32, (f.up / w) as u32), tg.tile_of((f.down % w) as u32, (f.down / w) as u32));
                if !tg.is_active(tu) || !tg.is_active(td) {
                    continue;
                }
                if let Some(rel) = far_release {
                    let req = rel.scaled(share);
                    if req.total() > 0.0 {
                        out.push(Pipe { from: NO_DONOR, to: f.down, dam: k, q: req.total(), req });
                    }
                    continue;
                }
                if self.depth_m[f.up] < EDGE_DRY_M {
                    continue;
                }
                let (eta_up, eta_down) = (self.surface_at(f.up), self.surface_at(f.down));
                let mut fl = self.hydraulics.face_flows(&d.ops, &geo, eta_up, eta_down, share);
                let total = fl.total();
                if total <= 0.0 {
                    continue;
                }
                // Explicit-step bound: one sub-step may move at most a quarter of the head across
                // the face, so the two cells never swap sides.
                let cap = cell_a * (eta_up - eta_down.max(geo.floor_for(&fl))).max(0.0) / (4.0 * dt_s);
                if total > cap {
                    fl = fl.scaled(cap / total);
                }
                out.push(Pipe { from: f.up, to: f.down, dam: k, q: fl.total(), req: fl });
            }
        }
    }

    /// Wake the tiles of every face that is passing (or being fed) water this step, so a sleeping
    /// reservoir with an opened gate starts to flow.
    pub(super) fn wake_dam_tiles(&self, tg: &mut WaterTileGrid) {
        let w = self.width.max(1) as usize;
        for (k, d) in self.dams.iter().enumerate() {
            let crest = d.crest_m(&self.hydraulics.barrier_crest_m);
            if d.faces.is_empty() || crest <= 0.0 {
                continue;
            }
            let geo = d.geometry(crest);
            let share = 1.0 / d.faces.len() as f32;
            for f in &d.faces {
                let flowing = if k == 0 && self.far_release.is_some() {
                    true
                } else {
                    self.depth_m[f.up] >= EDGE_DRY_M
                        && self
                            .hydraulics
                            .face_flows(&d.ops, &geo, self.surface_at(f.up), self.surface_at(f.down), share)
                            .total()
                            > 0.0
                };
                if flowing {
                    for c in [f.up, f.down] {
                        let t = tg.tile_of((c % w) as u32, (c / w) as u32);
                        tg.add_base(t);
                    }
                }
            }
        }
    }

    /// Fold the volumes released during this step into per-dam discharge and the field totals.
    /// `dt_basis_s` is the time the accumulated volumes cover.
    pub(super) fn publish_dam_flows(&mut self, dt_basis_s: f32) {
        if self.dams.is_empty() || dt_basis_s <= 0.0 {
            return;
        }
        let inv = 1.0 / dt_basis_s;
        let ups: Vec<f32> = self
            .dams
            .iter()
            .map(|d| {
                d.faces
                    .iter()
                    .filter(|f| self.depth_m[f.up] > 0.05)
                    .map(|f| self.surface_at(f.up))
                    .fold(d.invert_m, f32::max)
            })
            .collect();
        let mut total = DamFlows::default();
        for (d, up) in self.dams.iter_mut().zip(ups) {
            d.flows = DamFlows {
                outlet_m3s: d.acc.outlet_m3s * inv,
                mid_outlet_m3s: d.acc.mid_outlet_m3s * inv,
                spillway_m3s: d.acc.spillway_m3s * inv,
                overtop_m3s: d.acc.overtop_m3s * inv,
                turbine_m3s: d.acc.turbine_m3s * inv,
                up_surface_m: up,
                head_m: (up - d.invert_m).max(0.0),
            };
            total.outlet_m3s += d.flows.outlet_m3s;
            total.mid_outlet_m3s += d.flows.mid_outlet_m3s;
            total.spillway_m3s += d.flows.spillway_m3s;
            total.overtop_m3s += d.flows.overtop_m3s;
            total.turbine_m3s += d.flows.turbine_m3s;
        }
        self.outlet_flow_m3s = total.outlet_m3s;
        self.mid_outlet_flow_m3s = total.mid_outlet_m3s;
        self.spillway_flow_m3s = total.spillway_m3s;
        self.overtopping_flow_m3s = total.overtop_m3s;
        self.turbine_flow_m3s = total.turbine_m3s;
    }

    /// Add the discharge a pipe moved this sub-step (`dt_s` long) to its dam's tally.
    pub(super) fn tally_pipe(&mut self, p: &Pipe, dt_s: f32) {
        let req = p.req.total();
        if req <= 0.0 {
            return;
        }
        let r = (p.q / req).clamp(0.0, 1.0) * dt_s;
        if let Some(d) = self.dams.get_mut(p.dam) {
            d.acc.outlet_m3s += p.req.outlet * r;
            d.acc.mid_outlet_m3s += p.req.mid * r;
            d.acc.spillway_m3s += p.req.spill * r;
            d.acc.turbine_m3s += p.req.turbine * r;
            d.acc.overtop_m3s += p.req.over * r;
        }
    }

    /// Flow over each dam's standing crest this sub-step, from the final face fluxes: water that
    /// leaves a crest cell on the dam's downstream side. `flux_x[i]` / `flux_y[i]` are positive
    /// toward +x / +z, so a downstream step along -x / -z reads the neighbour's face, negated.
    pub(super) fn tally_overtop(&mut self, tg: &WaterTileGrid, flux_x: &[f32], flux_y: &[f32], dt_s: f32) {
        let (w, h) = (self.width.max(1) as i32, self.height as i32);
        for k in 0..self.dams.len() {
            let d = self.dams[k].axis.downstream;
            let mut over = 0.0_f32;
            for &i in &self.dams[k].cells {
                if self.hydraulics.barrier_crest_m.get(i).is_none_or(|c| *c <= 0.0) {
                    continue;
                }
                let (x, z) = (i as i32 % w, i as i32 / w);
                let (nx, nz) = (x + d.x, z + d.y);
                if nx < 0 || nz < 0 || nx >= w || nz >= h {
                    continue;
                }
                if !tg.is_active(tg.tile_of(x as u32, z as u32))
                    || !tg.is_active(tg.tile_of(nx as u32, nz as u32))
                {
                    continue;
                }
                let j = (nz * w + nx) as usize;
                let q = match (d.x, d.y) {
                    (1, _) => flux_x[i],
                    (-1, _) => -flux_x[j],
                    (_, 1) => flux_y[i],
                    _ => -flux_y[j],
                };
                over += q.max(0.0);
            }
            self.dams[k].acc.overtop_m3s += over * dt_s;
        }
    }

    /// Zero the per-dam tallies at the start of a step.
    pub(super) fn begin_dam_tally(&mut self) {
        for d in &mut self.dams {
            d.acc = DamFlows::default();
        }
    }

    /// Reservoir: the primary dam is shut in (nothing to release but a full pool's spill) and
    /// intact, so a fast far-field fill may stand in for the 2D solve of its reservoir window.
    #[must_use]
    pub fn far_field_eligible(&self) -> bool {
        self.dams.first().is_some_and(|d| d.ops.mostly_shut())
            && self.has_barrier()
            && self.breach_flow_m3s <= 0.0
            && !self.hydraulics.barrier_damaged
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::water::surface_water::{SurfaceWaterMode, FAR_FIELD_2D_DT_CAP_S};

    fn hyd() -> BarrierHydraulics {
        BarrierHydraulics { turbine_design_m3s: 80.0, ..BarrierHydraulics::default_earth_fill(8.0) }
    }

    fn geo() -> DamGeometry {
        DamGeometry { invert_m: 0.0, mid_sill_m: 16.0, sill_m: 37.0 }
    }

    #[test]
    fn faces_split_the_openings_and_obey_the_laws() {
        let h = hyd();
        let ops = DamOps { gate_open01: 0.5, outlet_open01: 0.35, mid_outlet_open01: 0.0, turbine_m3s: 40.0 };
        let whole = h.face_flows(&ops, &geo(), 38.0, f32::NEG_INFINITY, 1.0);
        let half = h.face_flows(&ops, &geo(), 38.0, f32::NEG_INFINITY, 0.5);
        assert!((whole.total() - 2.0 * half.total()).abs() < 1e-3, "flow scales with the share of the openings");
        let want = 0.6 * 8.0 * 0.35 * (2.0 * 9.81 * 38.0_f32).sqrt();
        assert!((whole.outlet - want).abs() / want < 1e-3, "orifice law: {} vs {want}", whole.outlet);
        assert!(whole.spill > 0.0 && whole.turbine == 40.0);
        // Below the sill nothing spills; below the turbine head nothing is drawn.
        let low = h.face_flows(&ops, &geo(), 30.0, f32::NEG_INFINITY, 1.0);
        assert_eq!(low.spill, 0.0);
        assert_eq!(h.face_flows(&ops, &geo(), 0.3, f32::NEG_INFINITY, 1.0).turbine, 0.0);
        // A drowned tailwater throttles the spill.
        let drowned = h.face_flows(&ops, &geo(), 38.0, 37.9, 1.0);
        assert!(drowned.spill < 0.5 * whole.spill);
    }

    #[test]
    fn a_shut_dam_passes_only_the_ungated_spill_over_the_sill() {
        let h = hyd();
        let shut = DamOps::default();
        assert!(shut.shut());
        let below = h.face_flows(&shut, &geo(), 36.0, f32::NEG_INFINITY, 1.0);
        assert_eq!(below.total(), 0.0);
        let above = h.face_flows(&shut, &geo(), 38.0, f32::NEG_INFINITY, 1.0);
        assert!(above.spill > 0.0 && above.outlet == 0.0 && above.mid == 0.0 && above.turbine == 0.0);
    }

    /// Dam run, 2026-12-24: one damaged column lowered the spillway of the whole dam, which then
    /// spilled seven times the river before anything had broken.
    #[test]
    fn a_damaged_column_does_not_lower_the_spillway() {
        let site = DamSite::new(vec![0, 1, 2], 10.0, 40.0, DamAxis::default(), None);
        let sill = |crests: [f32; 3]| site.geometry(site.crest_m(&crests)).sill_m;
        assert_eq!(sill([50.0; 3]), 50.0 - SPILLWAY_FREEBOARD_M);
        assert_eq!(sill([50.0, 20.0, 50.0]), sill([50.0; 3]), "the notch spills by itself");
        assert_eq!(sill([0.0; 3]), f32::INFINITY, "nothing stands");
    }

    // ---- behaviour on the 2D solver --------------------------------------------------------

    const VW: u32 = 24;
    const H: u32 = 40;
    const DAM_Z: i32 = 10;

    fn owner(k: u64) -> Entity {
        Entity::from_bits(1 << 32 | (k + 7))
    }

    /// `n` side-by-side valleys (+ `extra_w` flat columns): channel column bed 0, terrace 5 m, side
    /// and back walls 100 m (the reservoir never touches the open north edge). Valley `k` is closed
    /// by a dam `crest_h` high across row `DAM_Z`, owned by `owner(k)`.
    fn valleys(n: u32, crest_h: f32, extra_w: u32) -> SurfaceWaterField {
        let w = n * VW + extra_w;
        let mut bed = vec![5.0_f32; (w * H) as usize];
        for z in 0..H {
            for x in 0..n * VW {
                let lx = x % VW;
                bed[(z * w + x) as usize] = if z >= H - 6 || lx < 2 || lx + 2 >= VW {
                    100.0
                } else if lx == VW / 2 {
                    0.0
                } else {
                    5.0
                };
            }
        }
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, w, H, bed, 0.0);
        f.hydraulics.min_release_m3s = 0.0;
        for k in 0..n {
            let tiles: Vec<IVec2> = (0..VW as i32).map(|x| IVec2::new((k * VW) as i32 + x, DAM_Z)).collect();
            f.install_barrier_tiles_for(&tiles, crest_h, Some(owner(u64::from(k))));
        }
        f
    }

    /// Fill valley `k` above its dam up to the water `surface_m` (still water).
    fn fill_reservoir(f: &mut SurfaceWaterField, k: u32, surface_m: f32) {
        for z in (DAM_Z as u32 + 1)..(H - 6) {
            for lx in 2..VW - 2 {
                let i = f.idx(k * VW + lx, z);
                f.depth_m[i] = (surface_m - f.bed_m[i]).max(0.0);
            }
        }
        f.recompute_mass();
        f.wake_all_tiles();
    }

    fn reservoir_m3(f: &SurfaceWaterField, k: u32) -> f64 {
        let a = f64::from(f.dx_m * f.dx_m);
        let mut v = 0.0;
        for z in (DAM_Z as u32 + 1)..H {
            for lx in 0..VW {
                v += f64::from(f.depth_m[f.idx(k * VW + lx, z)]) * a;
            }
        }
        v
    }

    fn below_dam_m3(f: &SurfaceWaterField, k: u32) -> f64 {
        let a = f64::from(f.dx_m * f.dx_m);
        let mut v = 0.0;
        for z in 0..DAM_Z as u32 {
            for lx in 0..VW {
                v += f64::from(f.depth_m[f.idx(k * VW + lx, z)]) * a;
            }
        }
        v
    }

    /// Two dams on one map, same reservoir, different gate settings: each releases by its own
    /// control, so the more open dam drains more and delivers more to its river.
    #[test]
    fn two_dams_with_different_gates_release_different_flows() {
        let mut f = valleys(2, 40.0, 0);
        fill_reservoir(&mut f, 0, 30.0);
        fill_reservoir(&mut f, 1, 30.0);
        let (v0, v1) = (reservoir_m3(&f, 0), reservoir_m3(&f, 1));
        assert!((v0 - v1).abs() < 1e-6 * v0, "same start");
        let open = DamOps { outlet_open01: 0.8, ..DamOps::default() };
        let barely = DamOps { outlet_open01: 0.2, ..DamOps::default() };
        f.set_dam_ops(|o| if o == Some(owner(0)) { open } else { barely });
        for _ in 0..20 {
            f.advance(1.0);
        }
        let (a, b) = (f.dam_flows_of(owner(0)).unwrap(), f.dam_flows_of(owner(1)).unwrap());
        assert!(b.outlet_m3s > 1.0, "the nearly shut dam still passes a little: {}", b.outlet_m3s);
        assert!(a.outlet_m3s > 2.5 * b.outlet_m3s, "outlet flows follow each dam's own gate: {} vs {}", a.outlet_m3s, b.outlet_m3s);
        assert_eq!(a.spillway_m3s + b.spillway_m3s, 0.0, "pool under both sills");
        let (d0, d1) = (v0 - reservoir_m3(&f, 0), v1 - reservoir_m3(&f, 1));
        assert!(d0 > 2.0 * d1 && d1 > 0.0, "the open dam drained more: {d0} vs {d1}");
        assert!(below_dam_m3(&f, 0) > below_dam_m3(&f, 1), "and fed its river more");
        assert!(f.mass_error_frac < 1e-3, "mass kept: {}", f.mass_error_frac);
    }

    /// Gates shut, bottom outlet open: the water goes through the outlet face only; the crest and
    /// the spillway see none of it.
    #[test]
    fn an_open_outlet_passes_water_through_the_outlet_face_only() {
        let mut f = valleys(1, 40.0, 0);
        fill_reservoir(&mut f, 0, 30.0);
        let v0 = reservoir_m3(&f, 0);
        f.set_dam_ops(|_| DamOps { outlet_open01: 0.4, ..DamOps::default() });
        let crest_cells: Vec<usize> = f.dams[0].cells.clone();
        for _ in 0..20 {
            f.advance(1.0);
            assert_eq!(f.dam_flows_of(owner(0)).unwrap().overtop_m3s, 0.0, "nothing over the crest");
            assert!(crest_cells.iter().all(|&i| f.depth_m[i] == 0.0), "no water stands on the dam body");
        }
        let fl = f.dam_flows_of(owner(0)).unwrap();
        let want = 0.6 * 8.0 * 0.4 * (2.0 * 9.81 * 30.0_f32).sqrt();
        assert!(fl.outlet_m3s > 0.5 * want && fl.outlet_m3s < 1.2 * want, "orifice flow {} ~ {want}", fl.outlet_m3s);
        assert_eq!(fl.spillway_m3s + fl.mid_outlet_m3s + fl.turbine_m3s, 0.0);
        assert!(reservoir_m3(&f, 0) < v0, "the reservoir drained");
        assert!(below_dam_m3(&f, 0) > 100.0, "the river below got what left the dam");
        let tiles: Vec<IVec2> = (0..VW as i32).map(|x| IVec2::new(x, DAM_Z)).collect();
        assert!(crate::construction::dam_face_velocities_m_s(&f, &tiles).iter().all(|v| *v == 0.0));
    }

    /// A full reservoir behind shut gates spills at the sill (crest minus freeboard) through the
    /// ungated bay; the embankment crest is never overtopped.
    #[test]
    fn a_full_dam_spills_at_the_sill_not_over_the_crest() {
        let crest_h = 10.0;
        let mut f = valleys(1, crest_h, 0);
        let sill = crest_h - SPILLWAY_FREEBOARD_M;
        fill_reservoir(&mut f, 0, 9.0); // between the sill (7 m) and the crest (10 m)
        f.set_dam_ops(|_| DamOps::default());
        let up = f.idx(VW / 2, DAM_Z as u32 + 1);
        let mut peak = 0.0_f32;
        for k in 0..40 {
            f.advance(1.0);
            let fl = f.dam_flows_of(owner(0)).unwrap();
            peak = peak.max(f.surface_at(up));
            assert_eq!(fl.overtop_m3s, 0.0, "step {k}: crest overtopped");
            if k == 0 {
                assert!(fl.spillway_m3s > 10.0, "spills over the sill at once: {}", fl.spillway_m3s);
                assert_eq!(fl.outlet_m3s + fl.mid_outlet_m3s + fl.turbine_m3s, 0.0, "controlled outlets stay shut");
            }
        }
        assert!(peak < crest_h, "the surface stayed under the crest: {peak}");
        let fl = f.dam_flows_of(owner(0)).unwrap();
        // The spill is tens of m3/s off a pool of ~10^5 m2, so in 40 s it takes centimetres off the
        // pool, not metres: the surface stays between the sill and where it started.
        assert!(f.surface_at(up) < 9.0 && f.surface_at(up) > sill, "the spill drew the pool down toward the sill: {}", f.surface_at(up));
        assert!(fl.up_surface_m < crest_h);
        assert!(below_dam_m3(&f, 0) > 100.0, "the spill reached the river below");
    }

    /// Time skip: the reservoir window is filled by the level pool, but the rest of the map keeps
    /// stepping in 2D — a river elsewhere still gets its inflow and carries it, and what the dam
    /// releases is delivered at its toe, not painted.
    #[test]
    fn under_time_skip_the_rest_of_the_map_still_flows() {
        let mut f = valleys(1, 40.0, 64);
        // Beyond the dam's reservoir window (48 cells either side of its footprint).
        let (river_x0, river_x1) = (VW + 56, VW + 60);
        for z in 0..H {
            for x in river_x0..river_x1 {
                let i = f.idx(x, z);
                f.bed_m[i] = 0.0;
                f.depth_m[i] = 1.0;
                f.ref_depth_m[i] = 1.0;
            }
        }
        // 40 m3/s enters the strip at its upstream edge.
        let head: Vec<(u32, f32)> =
            (river_x0..river_x1).map(|x| (f.idx(x, H - 1) as u32, 40.0 / (river_x1 - river_x0) as f32)).collect();
        f.set_river_sources(&head);
        f.recompute_mass();
        f.wake_all_tiles();
        f.set_dam_ops(|_| DamOps::default());
        let strip = |f: &SurfaceWaterField| -> f64 {
            let mut v = 0.0;
            for z in 0..H {
                for x in river_x0..river_x1 {
                    v += f64::from(f.depth_m[f.idx(x, z)]);
                }
            }
            v * f64::from(f.dx_m * f.dx_m)
        };
        let before = strip(&f);
        f.mode = SurfaceWaterMode::LevelPool;
        assert!(f.far_field_eligible());
        f.advance(600.0);
        assert!(f.pool.storage_m3 > 5.0e3, "the reservoir window was filled by the pool: {}", f.pool.storage_m3);
        let gained = strip(&f) - before;
        assert!(
            gained > 0.5 * 40.0 * f64::from(FAR_FIELD_2D_DT_CAP_S),
            "the river kept its inflow under time skip: +{gained} m3"
        );
        let qy: f32 = (0..H).map(|z| f.qy_m3s[f.idx(river_x0 + 1, z)].abs()).fold(0.0, f32::max);
        assert!(qy > 0.05, "the river carries flow: {qy}");
        assert!(f.tile_stats().1 > 0, "tiles outside the window ran");
        assert!(f.mass_error_frac < 1e-3, "mass kept: {}", f.mass_error_frac);
    }

    /// A full dam in far-field mode releases over its sill: that water enters the river at the toe
    /// as a source (nothing painted), and the books still balance.
    #[test]
    fn far_field_release_arrives_below_the_dam_as_real_water() {
        let mut f = valleys(1, 40.0, 0);
        f.inflow_m3s = 100.0;
        f.set_dam_ops(|_| DamOps::default());
        f.mode = SurfaceWaterMode::LevelPool;
        for _ in 0..40 {
            f.advance(24_000.0);
            assert!(f.mass_error_frac < 1e-3, "mass kept: {}", f.mass_error_frac);
        }
        let fl = f.dam_flows_of(owner(0)).unwrap();
        assert!((fl.spillway_m3s - 100.0).abs() < 8.0, "the full pool passes its inflow over the sill: {}", fl.spillway_m3s);
        assert_eq!(fl.overtop_m3s, 0.0);
        assert!(below_dam_m3(&f, 0) > 10.0, "the toe holds the released water");
    }

    // ---- the same valley with its river running any map direction --------------------------

    /// Canonical valley cell `(cx, cz)` (river toward -z) in a field whose river runs `flow`.
    fn rotate(flow: IVec2, cx: u32, cz: u32) -> (u32, u32) {
        match (flow.x, flow.y) {
            (0, -1) => (cx, cz),
            (0, 1) => (cx, H - 1 - cz),
            (-1, 0) => (cz, cx),
            _ => (H - 1 - cz, cx),
        }
    }

    /// The canonical dam's footprint, turned with the river.
    fn dam_tiles_running(flow: IVec2) -> Vec<IVec2> {
        (0..VW)
            .map(|cx| {
                let (x, z) = rotate(flow, cx, DAM_Z as u32);
                IVec2::new(x as i32, z as i32)
            })
            .collect()
    }

    /// One canonical valley ([`valleys`]) turned so its river runs `flow`, dammed the same way.
    fn valley_running(flow: IVec2, crest_h: f32) -> SurfaceWaterField {
        let mut canon = SurfaceWaterField::default();
        {
            // The canonical bed, without its dam.
            let v = valleys(1, 0.0, 0);
            canon.allocate(0, 0, v.width, v.height, v.bed_m.clone(), 0.0);
        }
        let (w, h) = if flow.x != 0 { (H, VW) } else { (VW, H) };
        let mut bed = vec![0.0_f32; (w * h) as usize];
        for cz in 0..H {
            for cx in 0..VW {
                let (x, z) = rotate(flow, cx, cz);
                bed[(z * w + x) as usize] = canon.bed_m[canon.idx(cx, cz)];
            }
        }
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, w, h, bed, 0.0);
        f.hydraulics.min_release_m3s = 0.0;
        f.install_barrier_tiles_for(&dam_tiles_running(flow), crest_h, Some(owner(0)));
        f
    }

    fn canon_cells(zs: std::ops::Range<u32>, xs: std::ops::Range<u32>) -> Vec<(u32, u32)> {
        zs.flat_map(|z| xs.clone().map(move |x| (x, z))).collect()
    }

    fn fill_running(f: &mut SurfaceWaterField, flow: IVec2, surface_m: f32) {
        for (cx, cz) in canon_cells(DAM_Z as u32 + 1..H - 6, 2..VW - 2) {
            let (x, z) = rotate(flow, cx, cz);
            let i = f.idx(x, z);
            f.depth_m[i] = (surface_m - f.bed_m[i]).max(0.0);
        }
        f.recompute_mass();
        f.wake_all_tiles();
    }

    fn volume_running(f: &SurfaceWaterField, flow: IVec2, zs: std::ops::Range<u32>) -> f64 {
        let a = f64::from(f.dx_m * f.dx_m);
        canon_cells(zs, 0..VW)
            .into_iter()
            .map(|(cx, cz)| {
                let (x, z) = rotate(flow, cx, cz);
                f64::from(f.depth_m[f.idx(x, z)]) * a
            })
            .sum()
    }

    const FLOWS: [IVec2; 4] = [IVec2::NEG_Y, IVec2::Y, IVec2::NEG_X, IVec2::X];

    /// The dam reads its river's direction from the ground, and the reservoir side, the outlet
    /// faces and the river below follow it: the same valley releases the same way whichever
    /// way the river runs across the map.
    #[test]
    fn a_dam_works_the_same_on_a_river_running_any_direction() {
        let mut outlet = Vec::new();
        for flow in FLOWS {
            let mut f = valley_running(flow, 40.0);
            assert_eq!(f.dams[0].axis.downstream, flow, "downstream read from the ground");
            for (cx, cz) in canon_cells(0..H, 0..VW) {
                let (x, z) = rotate(flow, cx, cz);
                assert_eq!(f.is_upstream(x, z), cz > DAM_Z as u32, "{flow}: cell ({cx},{cz}) side");
            }
            fill_running(&mut f, flow, 30.0);
            let v0 = volume_running(&f, flow, DAM_Z as u32 + 1..H);
            f.set_dam_ops(|_| DamOps { outlet_open01: 0.4, ..DamOps::default() });
            for _ in 0..20 {
                f.advance(1.0);
            }
            let fl = f.dam_flows_of(owner(0)).unwrap();
            assert!(fl.outlet_m3s > 10.0, "{flow}: the outlet passes water ({})", fl.outlet_m3s);
            assert_eq!(fl.overtop_m3s, 0.0, "{flow}: nothing over the crest");
            assert!(volume_running(&f, flow, DAM_Z as u32 + 1..H) < v0, "{flow}: the reservoir drained");
            assert!(volume_running(&f, flow, 0..DAM_Z as u32) > 100.0, "{flow}: the river below got it");
            assert!(f.mass_error_frac < 1e-3, "{flow}: mass kept {}", f.mass_error_frac);
            outlet.push(fl.outlet_m3s);
        }
        let ref_q = outlet[0];
        assert!(outlet.iter().all(|q| (q - ref_q).abs() < 0.02 * ref_q), "same release every way: {outlet:?}");
    }

    /// Over the crest and through a breach, the head is taken across the dam along its own
    /// river: an overtopped dam reports crest flow, and a cleared channel column erodes.
    #[test]
    fn overtopping_and_breach_head_follow_the_river_direction() {
        let mid = VW as usize / 2;
        for flow in FLOWS {
            let mut f = valley_running(flow, 10.0);
            fill_running(&mut f, flow, 25.0);
            f.set_dam_ops(|_| DamOps::default());
            // Real-time 2D: the sheet crosses the crest cells themselves.
            f.mode = SurfaceWaterMode::VirtualPipes;
            let mut over = 0.0_f32;
            for _ in 0..10 {
                f.advance(1.0);
                over = over.max(f.dam_flows_of(owner(0)).unwrap().overtop_m3s);
            }
            assert!(over > 1.0, "{flow}: the overtopping sheet is counted ({over})");


            let mut f = valley_running(flow, 40.0);
            fill_running(&mut f, flow, 30.0);
            let tiles = dam_tiles_running(flow);
            let gap = f.idx(tiles[mid].x as u32, tiles[mid].y as u32);
            f.hydraulics.barrier_crest_m[gap] = 0.0;
            let v = crate::construction::dam_face_velocities_m_s(&f, &tiles);
            let want = 0.6 * (2.0 * 9.81 * 30.0_f32).sqrt();
            assert!((v[mid] - want).abs() < 0.5, "{flow}: breach velocity {} ~ {want}", v[mid]);
            assert!(v.iter().enumerate().all(|(k, s)| k == mid || *s == 0.0), "{flow}: only the gap flows {v:?}");
        }
    }

    /// Time skip on a river running any direction: the level pool fills the reservoir on the
    /// upstream side and the full pool passes its inflow at the toe.
    #[test]
    fn far_field_pool_fills_upstream_whichever_way_the_river_runs() {
        for flow in FLOWS {
            let mut f = valley_running(flow, 40.0);
            f.inflow_m3s = 100.0;
            f.set_dam_ops(|_| DamOps::default());
            f.mode = SurfaceWaterMode::LevelPool;
            for _ in 0..40 {
                f.advance(24_000.0);
            }
            let fl = f.dam_flows_of(owner(0)).unwrap();
            assert!((fl.spillway_m3s - 100.0).abs() < 8.0, "{flow}: full pool spills its inflow ({})", fl.spillway_m3s);
            assert!(volume_running(&f, flow, DAM_Z as u32 + 1..H) > 1.0e4, "{flow}: the reservoir is upstream");
            assert!(volume_running(&f, flow, 0..DAM_Z as u32) > 10.0, "{flow}: the toe holds the release");
            assert!(f.mass_error_frac < 1e-3, "{flow}: mass kept {}", f.mass_error_frac);
        }
    }

    /// A notch widens along the dam's crest (by tile position), not by footprint order.
    #[test]
    fn breach_widens_along_the_span_for_any_river_direction() {
        // A 2-thick dam spanning z (river along x), listed row by row: index order mixes the
        // thickness and the span.
        let tiles: Vec<IVec2> = (0..5).flat_map(|z| (0..2).map(move |x| IVec2::new(x, z))).collect();
        let mut cols = vec![1.0_f32; tiles.len()];
        let mut speeds = vec![0.0_f32; tiles.len()];
        let notch = 4; // tile (0, 2)
        cols[notch] = 0.2;
        speeds[notch] = 8.0;
        let _ = crate::construction::widen_breach_notch_along_span(
            &mut cols,
            &speeds,
            &tiles,
            IVec2::NEG_X,
            crate::construction::DamKind::Embankment,
            40.0,
            20.0,
        );
        let chipped: Vec<IVec2> =
            (0..tiles.len()).filter(|&k| k != notch && cols[k] < 1.0).map(|k| tiles[k]).collect();
        assert_eq!(chipped, vec![IVec2::new(0, 1), IVec2::new(0, 3)], "neighbours along the span only");
    }

    // ---- dams of different sizes on different rivers ---------------------------------------

    /// One dam case: a V-shaped valley `2·half + 5` cells across (2-cell bank walls), its river
    /// falling `slope` m per cell toward `flow`, closed by a dam `thick` cells thick and `crest_h`
    /// high a dozen cells from the downstream edge. A wall closes the upstream end.
    #[derive(Clone, Copy, Debug)]
    struct DamCase {
        half: u32,
        thick: u32,
        slope: f32,
        crest_h: f32,
        flow: IVec2,
    }

    const CASE_LEN: u32 = 56;
    const CASE_DAM_S: u32 = 12;

    impl DamCase {
        fn across(&self) -> u32 {
            2 * self.half + 5
        }
        fn centre(&self) -> u32 {
            self.half + 2
        }
        fn dims(&self) -> (u32, u32) {
            if self.flow.x != 0 { (CASE_LEN, self.across()) } else { (self.across(), CASE_LEN) }
        }
        /// Canonical (across, along) — along grows upstream — to a field cell.
        fn cell(&self, a: u32, s: u32) -> (u32, u32) {
            match (self.flow.x, self.flow.y) {
                (0, -1) => (a, s),
                (0, 1) => (a, CASE_LEN - 1 - s),
                (-1, 0) => (s, a),
                _ => (CASE_LEN - 1 - s, a),
            }
        }
        fn bed(&self, a: u32, s: u32) -> f32 {
            if a < 2 || a + 2 >= self.across() || s + 4 >= CASE_LEN {
                return 400.0;
            }
            let off = (a as i32 - self.centre() as i32).unsigned_abs();
            let cross = if off == 0 { 0.0 } else { 2.0 + 0.5 * off as f32 };
            s as f32 * self.slope + cross
        }
        fn dam_rows(&self) -> std::ops::Range<u32> {
            CASE_DAM_S..CASE_DAM_S + self.thick
        }
        fn dam_tiles(&self) -> Vec<IVec2> {
            self.dam_rows()
                .flat_map(|s| (0..self.across()).map(move |a| (a, s)))
                .map(|(a, s)| {
                    let (x, z) = self.cell(a, s);
                    IVec2::new(x as i32, z as i32)
                })
                .collect()
        }
        fn invert(&self) -> f32 {
            CASE_DAM_S as f32 * self.slope
        }
        fn field(&self) -> SurfaceWaterField {
            let (w, h) = self.dims();
            let mut bed = vec![0.0_f32; (w * h) as usize];
            for s in 0..CASE_LEN {
                for a in 0..self.across() {
                    let (x, z) = self.cell(a, s);
                    bed[(z * w + x) as usize] = self.bed(a, s);
                }
            }
            let mut f = SurfaceWaterField::default();
            f.allocate(0, 0, w, h, bed, 0.0);
            f.hydraulics.min_release_m3s = 0.0;
            f.install_barrier_tiles_for(&self.dam_tiles(), self.crest_h, Some(owner(0)));
            f
        }
        /// Still water at `surface_m` over every cell upstream of the dam.
        fn fill(&self, f: &mut SurfaceWaterField, surface_m: f32) {
            for s in self.dam_rows().end..CASE_LEN {
                for a in 0..self.across() {
                    let (x, z) = self.cell(a, s);
                    let i = f.idx(x, z);
                    f.depth_m[i] = (surface_m - f.bed_m[i]).max(0.0);
                }
            }
            f.recompute_mass();
            f.wake_all_tiles();
        }
        fn volume(&self, f: &SurfaceWaterField, along: std::ops::Range<u32>) -> f64 {
            let a_m2 = f64::from(f.dx_m * f.dx_m);
            along
                .flat_map(|s| (0..self.across()).map(move |a| (a, s)))
                .map(|(a, s)| {
                    let (x, z) = self.cell(a, s);
                    f64::from(f.depth_m[f.idx(x, z)]) * a_m2
                })
                .sum()
        }
    }

    const CASES: [DamCase; 5] = [
        // Small farm weir on a steep creek, flowing west.
        DamCase { half: 5, thick: 1, slope: 0.03, crest_h: 8.0, flow: IVec2::NEG_X },
        // Wide, thick embankment on a gentle river, flowing east.
        DamCase { half: 20, thick: 3, slope: 0.005, crest_h: 30.0, flow: IVec2::X },
        // Lowland river barely falling (1:2000), flowing north.
        DamCase { half: 10, thick: 2, slope: 0.0005, crest_h: 12.0, flow: IVec2::Y },
        // Tall dam in a steep mountain gorge, flowing south.
        DamCase { half: 7, thick: 2, slope: 0.08, crest_h: 40.0, flow: IVec2::NEG_Y },
        // Mid-size dam, flowing west, the river falling 1:100.
        DamCase { half: 12, thick: 2, slope: 0.01, crest_h: 20.0, flow: IVec2::NEG_X },
    ];

    /// Every case: the dam finds its river's direction from the ground, holds the reservoir on
    /// the upstream side, passes water through its outlet to the river below, and keeps mass.
    #[test]
    fn dams_of_any_size_hold_and_release_on_their_own_river() {
        for c in CASES {
            let mut f = c.field();
            assert_eq!(f.dams[0].axis.downstream, c.flow, "{c:?}: downstream from the ground");
            for s in 0..CASE_LEN {
                let (x, z) = c.cell(c.centre(), s);
                assert_eq!(f.is_upstream(x, z), s >= c.dam_rows().end, "{c:?}: along {s}");
            }
            c.fill(&mut f, c.invert() + 0.75 * c.crest_h);
            let up = c.dam_rows().end..CASE_LEN;
            let v0 = c.volume(&f, up.clone());
            assert!(v0 > 0.0, "{c:?}: a reservoir stands");
            f.mode = SurfaceWaterMode::VirtualPipes;
            f.set_dam_ops(|_| DamOps { outlet_open01: 0.5, ..DamOps::default() });
            for _ in 0..20 {
                f.advance(1.0);
            }
            let fl = f.dam_flows_of(owner(0)).unwrap();
            assert!(fl.outlet_m3s > 1.0, "{c:?}: outlet passes water ({})", fl.outlet_m3s);
            assert_eq!(fl.overtop_m3s, 0.0, "{c:?}: nothing over the crest");
            assert!(c.volume(&f, up) < v0, "{c:?}: the reservoir drained");
            assert!(c.volume(&f, 0..CASE_DAM_S) > 10.0, "{c:?}: the river below got it");
            assert!(f.mass_error_frac < 1e-3, "{c:?}: mass kept {}", f.mass_error_frac);
        }
    }

    /// Every case: water well over the crest is counted as overtopping, and a cleared channel
    /// column is the only one the river attacks.
    #[test]
    fn dams_of_any_size_overtop_and_breach_along_their_river() {
        for c in CASES {
            let mut f = c.field();
            c.fill(&mut f, c.invert() + 1.6 * c.crest_h);
            f.mode = SurfaceWaterMode::VirtualPipes;
            f.set_dam_ops(|_| DamOps::default());
            let mut over = 0.0_f32;
            for _ in 0..10 {
                f.advance(1.0);
                over = over.max(f.dam_flows_of(owner(0)).unwrap().overtop_m3s);
            }
            assert!(over > 1.0, "{c:?}: overtopping counted ({over})");

            let mut f = c.field();
            c.fill(&mut f, c.invert() + 0.75 * c.crest_h);
            // Clear the channel column through the dam's whole thickness.
            for s in c.dam_rows() {
                let (x, z) = c.cell(c.centre(), s);
                let i = f.idx(x, z);
                f.hydraulics.barrier_crest_m[i] = 0.0;
            }
            let tiles = c.dam_tiles();
            let v = crate::construction::dam_face_velocities_m_s(&f, &tiles);
            let (cx, cz) = c.cell(c.centre(), c.dam_rows().end - 1);
            let face = tiles.iter().position(|t| *t == IVec2::new(cx as i32, cz as i32)).unwrap();
            assert!(v[face] > 1.0, "{c:?}: the breach's upstream face flows ({})", v[face]);
            for (k, t) in tiles.iter().enumerate() {
                let (a, _) = (0..c.across())
                    .flat_map(|a| c.dam_rows().map(move |s| (a, s)))
                    .find(|&(a, s)| {
                        let (x, z) = c.cell(a, s);
                        IVec2::new(x as i32, z as i32) == *t
                    })
                    .unwrap();
                if a != c.centre() {
                    assert_eq!(v[k], 0.0, "{c:?}: standing column {t} is not attacked");
                }
            }
        }
    }

    /// On a dead-flat floodplain the ground cannot tell which way the river runs; the water
    /// already flowing through the dam site does.
    #[test]
    fn on_flat_ground_the_flowing_river_sets_the_direction() {
        let (w, h) = (40_u32, 30_u32);
        for (flow, sign) in [(IVec2::X, 1.0_f32), (IVec2::NEG_X, -1.0)] {
            let mut f = SurfaceWaterField::default();
            f.allocate(0, 0, w, h, vec![5.0; (w * h) as usize], 0.0);
            for i in 0..(w * h) as usize {
                f.depth_m[i] = 1.0;
                f.qx_m3s[i] = 2.0 * sign;
            }
            let tiles: Vec<IVec2> = (0..h as i32).map(|z| IVec2::new(20, z)).collect();
            f.install_barrier_tiles_for(&tiles, 6.0, Some(owner(0)));
            assert_eq!(f.dams[0].axis.downstream, flow, "flow sets the direction");
            assert!(f.is_upstream(if sign > 0.0 { 10 } else { 30 }, 5));
        }
        // No ground fall and no flow: the legacy -z.
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, w, h, vec![5.0; (w * h) as usize], 0.0);
        let row: Vec<IVec2> = (0..w as i32).map(|x| IVec2::new(x, 15)).collect();
        f.install_barrier_tiles_for(&row, 6.0, None);
        assert_eq!(f.dams[0].axis.downstream, IVec2::NEG_Y);
    }
}
