//! AI factions grow their own power grid as they build. Every [`AI_POWER_INTERVAL_STEPS`] sim
//! steps each enabled faction takes at most one step, through the same funnels a player uses
//! (billed to the faction, built by its trucks):
//!
//! 1. Knocked yards / damaged feeders first → [`PowerRepairQueue`] (PG-20).
//! 2. Its buildings draw power but it has no plant: commit the best one ([`choose_power_source`])
//!    beside them (from its first power-drawing building, [`AI_PLANT_MIN_LOADS`]). Only a spot
//!    with road access is asked for, and a spot already asked for waits until the roads change.
//! 3. Owned islands short of supply (`served/demand` &lt; [`AI_SERVED_TARGET`]): add the best source,
//!    which is another plant or a line to an own grid with power to spare.
//!    An own grid that is black and waits for a starter goes first: it gets one plant that can
//!    start alone, or a line from one, or from a live own grid ([`starter_for`]).
//!    A finished plant that stands off the short grid gets its line before another is built
//!    ([`extra_plant_line`]).
//! 4. Close own tripped/open switches that should conduct (not normally-open ties).
//! 5. Otherwise the next step of [`plan_power_hookup`]: a transformer beside an unwired load, the
//!    substation that feeds it, the MV and HV feeders, or the LV drop to the load.
//!
//! A step whose works are still being hauled is not repeated: a line touching the footprint
//! counts as wired and a committed substation counts as a yard. Nothing here runs at map
//! generation; a fresh map has no grid until someone builds one.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::FactionAiController;
use crate::construction::{
    hookup_commands, place_site_beside, plan_power_hookup, resolve_site_access, site_grid_role,
    BuildingDefinition, BuildingDefinitionRegistry, CorridorNetwork, HookupAction, HookupTuning,
    HookupView, PowerHookupInputs, PowerLineRequest, PowerLineSource, PowerLineWorksBook,
    PowerNodeDamageBook, PowerRepairQueue, SiteGridRole, YardKind,
};
use crate::construction::studio_entrance::StudioEntrances;
use crate::entities::production::power::flow::{IslandFlow, PowerFlowBook};
use crate::entities::production::power::frequency::Restart;
use crate::entities::production::power::protection::starters;
use crate::entities::production::power::switches::{PowerSwitchRequest, PowerSwitchState};
use crate::economy::logistics::orders::plant_demand::is_cargo_tag;
use crate::entities::production::power::{
    line_rating_mw, PlantDefinition, PlantDefinitionRegistry, PowerPlant, PowerPlantType, PowerSwitchBook,
};
use crate::entities::types::OperationalStatus;
use crate::infrastructure::{PowerAttachBook, UtilityGraph, VoltageClass};
use crate::research::ResearchCapabilityBook;
use crate::strategic::{
    validate_network_access_for_site, BuildSiteTile, CommitConstructionSiteEvent, ConstructionSite,
    FootprintTiles, LayerType, PlacementWorldContext, PlannedSite, SiteArchetype,
    SiteConstructionPhase, SiteId, SiteResourceManifest, ROAD_ACCESS_TILES,
};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Sim steps between a faction's power decisions.
pub const AI_POWER_INTERVAL_STEPS: u64 = 120;
/// Power-drawing buildings a faction has before it builds a plant for them.
pub const AI_PLANT_MIN_LOADS: usize = 1;
/// PG-20 — add generation when owned islands fall below this served share.
pub const AI_SERVED_TARGET: f32 = 0.8;
/// Reclose attempts the AI makes on one feeder before it stays locked out (feeder protection
/// recloses a shot or two, then locks out). Without it a yard overloaded 29.5 / 10 MW was
/// reclosed 72 times in one run and blacked its town out on every trip (12-10 run).
pub const AI_RECLOSE_SHOTS: u8 = 2;
/// Sim steps before a line between two own sites that did not help is asked for again.
pub const AI_LINE_RETRY_STEPS: u64 = 10 * AI_POWER_INTERVAL_STEPS;

/// One power decision.
#[derive(Clone, Debug, PartialEq)]
pub enum PowerStep {
    /// Add supply: a new plant, or a line to an own grid with power to spare.
    Supply(SourceChoice),
    /// A grid step from the hookup planner.
    Hookup(HookupAction),
    /// Queue repair for knocked yards / damaged segments the faction owns.
    RepairYards { queued: u32 },
    /// Close a conducting path after a trip / strike.
    CloseSwitch { link_id: u64 },
    /// A plant is wanted but no spot can be asked for.
    PlantBlocked(PlantBlock),
}

/// Why no plant spot can be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlantBlock {
    /// The catalog holds no plant this faction can build.
    NoPlant,
    /// No own producer of the plant's fuel on a road that reaches a spot.
    NoFuel,
    /// No free spot beside the town has road access.
    NoRoad,
    /// Every spot with road access was already asked for on the current roads.
    Refused,
    /// No free ground beside the town.
    NoRoom,
}

impl PlantBlock {
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoPlant => "the catalog has no plant this faction can build",
            Self::NoFuel => "no producer of its fuel on a road to the plant spot",
            Self::NoRoad => "no road in reach of a plant spot beside the town",
            Self::Refused => "every plant spot with a road was already refused; waiting for new roads",
            Self::NoRoom => "no free ground for a plant beside the town",
        }
    }
}

/// A plant the faction could build, from its catalog row and plant definition.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantOption {
    pub catalog_id: String,
    pub tiles: UVec2,
    /// MW it feeds a grid when running, after efficiency and availability.
    pub mw: f32,
    /// Units of building material on its construction bill.
    pub units: f32,
    /// Hauled fuels it cannot run without.
    pub fuel: Vec<String>,
}

/// A line that would bring spare power from another own grid.
#[derive(Clone, Debug, PartialEq)]
pub struct SpareLine {
    /// Site ids of the plant it leaves and the yard or plant it lands on.
    pub from: u64,
    pub to: u64,
    /// Spare MW of that grid, no more than the line can carry.
    pub mw: f32,
    /// Units of material on the line's bill. Length only ever adds to this.
    pub units: f32,
    pub line: HookupAction,
}

/// Where the power will come from.
#[derive(Clone, Debug, PartialEq)]
pub enum PowerSource {
    Plant { catalog_id: String, origin_tile: UVec2, tiles: UVec2 },
    OwnGrid { from: u64, to: u64, line: HookupAction },
}

/// Why a source was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceReason {
    /// Least material per MW, and its fuel can arrive by road.
    FuelByRoad,
    /// Least material per MW of the plants that can run here; it burns nothing.
    NoFuelNeeded,
    /// The line costs less than any plant that can run here.
    SpareOnOwnGrid,
    /// An own grid is black and this starts it again.
    StartsBlackGrid,
}

impl SourceReason {
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::FuelByRoad => "cheapest per MW, with its fuel in reach by road",
            Self::NoFuelNeeded => "cheapest per MW that runs here, and needs no fuel",
            Self::SpareOnOwnGrid => "a line to our own spare power costs less than a plant",
            Self::StartsBlackGrid => "our grid is dark and this can start it again",
        }
    }
}

/// The chosen source and what it was weighed on.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceChoice {
    pub source: PowerSource,
    pub mw: f32,
    pub units: f32,
    pub reason: SourceReason,
    /// Plants that are cheaper per MW but cannot deliver here, and why.
    pub ruled_out: Vec<(String, PlantBlock)>,
}

/// The cheapest source that really delivers. Plants rank by material per MW they can feed, and one
/// without a usable `spot` is passed over. A plant outlives today's shortage, so its whole output
/// counts there; the line is then weighed against it on the `need_mw` each would cover now.
pub fn choose_power_source(
    need_mw: f32,
    plants: &[PlantOption],
    lines: &[SpareLine],
    spot: &dyn Fn(&PlantOption) -> Result<UVec2, PlantBlock>,
) -> Result<SourceChoice, PlantBlock> {
    let mut ranked: Vec<&PlantOption> = plants.iter().filter(|p| p.mw > 0.0).collect();
    ranked.sort_by(|a, b| {
        (a.units / a.mw).total_cmp(&(b.units / b.mw)).then_with(|| a.catalog_id.cmp(&b.catalog_id))
    });
    let mut ruled_out = Vec::new();
    let mut plant = None;
    for p in ranked {
        match spot(p) {
            Ok(tile) => {
                plant = Some((p, tile));
                break;
            }
            Err(block) => ruled_out.push((p.catalog_id.clone(), block)),
        }
    }
    let per_needed_mw = |units: f32, mw: f32| units / mw.min(need_mw).max(f32::EPSILON);
    let line = lines
        .iter()
        .filter(|l| l.mw > 0.0)
        .min_by(|a, b| per_needed_mw(a.units, a.mw).total_cmp(&per_needed_mw(b.units, b.mw)));
    if let Some(l) = line {
        if plant.is_none_or(|(p, _)| per_needed_mw(l.units, l.mw) < per_needed_mw(p.units, p.mw)) {
            return Ok(SourceChoice {
                source: PowerSource::OwnGrid { from: l.from, to: l.to, line: l.line.clone() },
                mw: l.mw,
                units: l.units,
                reason: SourceReason::SpareOnOwnGrid,
                ruled_out,
            });
        }
    }
    let Some((p, origin_tile)) = plant else {
        // Name the block closest to a plant: that is the one worth solving.
        return Err([PlantBlock::Refused, PlantBlock::NoRoad, PlantBlock::NoRoom, PlantBlock::NoFuel]
            .into_iter()
            .find(|b| ruled_out.iter().any(|(_, r)| r == b))
            .unwrap_or(PlantBlock::NoPlant));
    };
    Ok(SourceChoice {
        source: PowerSource::Plant { catalog_id: p.catalog_id.clone(), origin_tile, tiles: p.tiles },
        mw: p.mw,
        units: p.units,
        reason: if p.fuel.is_empty() { SourceReason::NoFuelNeeded } else { SourceReason::FuelByRoad },
        ruled_out,
    })
}

/// `d` as a plant to build beside a town. Dams need a river and are planned elsewhere. A plant that
/// burns something its catalog row does not name is left out: nothing can show it would run.
fn plant_option(d: &BuildingDefinition, def: &PlantDefinition) -> Option<PlantOption> {
    use PowerPlantType::{Geothermal, Hydro, Solar, Wind};
    if d.site_archetype == SiteArchetype::Dam {
        return None;
    }
    let fuel: Vec<String> = if matches!(def.plant_type, Solar | Wind | Hydro | Geothermal) {
        Vec::new()
    } else {
        let fuel: Vec<String> =
            d.consumes.iter().filter(|c| is_cargo_tag(c) && !c.eq_ignore_ascii_case("Water")).cloned().collect();
        if fuel.is_empty() {
            return None;
        }
        fuel
    };
    let running = OperationalStatus::Operational;
    let mw = def.output_model.nameplate_mw
        * def.base_efficiency_factor()
        * def.status_efficiency_mult(running)
        * def.status_output_fraction(running)
        * def.economics.expected_availability;
    let bill = SiteResourceManifest::bill_for_construction_cost(d.construction_cost);
    Some(PlantOption {
        catalog_id: d.id.clone(),
        tiles: UVec2::new(d.footprint.width.max(1), d.footprint.depth.max(1)),
        mw,
        units: bill.short_materials().iter().map(|(_, n)| *n as f32).sum(),
        fuel,
    })
}

/// Which own producers trucks can drive from, by connected stretch of finished road.
#[derive(Default)]
struct FuelRoads {
    /// Road node → the connected stretch it belongs to.
    stretch: HashMap<(u32, u32), u32>,
    /// Cargo made → a stretch its producer stands on.
    made: Vec<(String, u32)>,
}

impl FuelRoads {
    fn new(net: &CorridorNetwork) -> Self {
        let mut next: HashMap<(u32, u32), Vec<(u32, u32)>> = HashMap::new();
        for s in net.segments.iter().filter(|s| !s.kind.is_rail() && !net.awaits_works(s.id)) {
            for (a, b) in s.spans() {
                next.entry((a.x, a.z)).or_default().push((b.x, b.z));
                next.entry((b.x, b.z)).or_default().push((a.x, a.z));
            }
        }
        let mut stretch = HashMap::new();
        // In map order, so a stretch has the same number in every run.
        let mut starts: Vec<_> = next.keys().copied().collect();
        starts.sort_unstable();
        for (id, start) in starts.into_iter().enumerate() {
            let mut open = vec![start];
            while let Some(n) = open.pop() {
                if stretch.contains_key(&n) {
                    continue;
                }
                stretch.insert(n, id as u32);
                open.extend(next.get(&n).into_iter().flatten());
            }
        }
        Self { stretch, made: Vec::new() }
    }

    /// Stretches within the placement gate's road reach of a footprint.
    fn beside(&self, origin: UVec2, tiles: UVec2) -> BTreeSet<u32> {
        let off = |n: u32, lo: u32, len: u32| lo.saturating_sub(n).max(n.saturating_sub(lo + len.max(1) - 1));
        self.stretch
            .iter()
            .filter(|((x, z), _)| {
                off(*x, origin.x, tiles.x).max(off(*z, origin.y, tiles.y)) <= ROAD_ACCESS_TILES as u32
            })
            .map(|(_, &id)| id)
            .collect()
    }

    fn add_producer(&mut self, cargos: &[String], origin: UVec2, tiles: UVec2) {
        for id in self.beside(origin, tiles) {
            self.made.extend(cargos.iter().map(|c| (c.clone(), id)));
        }
    }

    /// Every fuel of `plant` has a producer on a road that also reaches this spot.
    fn supply(&self, plant: &PlantOption, origin: UVec2) -> bool {
        let here = self.beside(origin, plant.tiles);
        plant.fuel.iter().all(|f| self.made.iter().any(|(c, id)| c.eq_ignore_ascii_case(f) && here.contains(id)))
    }
}

/// The own substation or plant on `island` nearest to `p`, where a line can land.
fn landing(
    view: &HookupView,
    island_of: &HashMap<u64, u32>,
    island: u32,
    p: Vec2,
) -> Option<crate::construction::GridSite> {
    view.yards
        .iter()
        .filter(|y| y.kind == YardKind::Substation)
        .map(|y| y.site)
        .chain(view.plants.iter().copied())
        .filter(|s| island_of.get(&s.id) == Some(&island))
        .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
}

/// Lines from the faction's plants on other islands with power to spare to the `short` one.
/// `island_of` maps a site id to its island.
fn spare_lines(view: &HookupView, flow: &PowerFlowBook, island_of: &HashMap<u64, u32>, short: u32) -> Vec<SpareLine> {
    let on_short = |id: u64| island_of.get(&id) == Some(&short);
    let mut out = Vec::new();
    for plant in view.plants.iter().filter(|p| !on_short(p.id)) {
        let Some(isl) = island_of.get(&plant.id).and_then(|&i| flow.island(i)) else { continue };
        let mw = (isl.supply_total_mw() - isl.demand_mw).min(line_rating_mw(VoltageClass::High));
        let Some(to) = landing(view, island_of, short, plant.centre()).filter(|_| mw > 0.0) else {
            continue;
        };
        let line = view.tie_line(plant, &to);
        out.push(SpareLine { from: plant.id, to: to.id, mw, units: line.material_units(), line });
    }
    out
}

/// How a grid gets its starter, or the line of an extra plant.
#[derive(Debug, PartialEq)]
enum Starter {
    /// None is there yet.
    Build,
    /// A finished one stands idle off the grid: tie it in.
    Tie(SpareLine),
    /// One is being fitted, or starts on that grid.
    OnItsWay,
    /// One stands idle, but no own yard or plant on that grid can take its line. More of them
    /// would not help.
    NoLanding,
}

/// `own`: the faction's finished plants that can start alone, by site id; `None` while the plant
/// is still being fitted. One starter is enough, so a usable one always comes before a new one.
fn starter_for(
    view: &HookupView,
    flow: &PowerFlowBook,
    island_of: &HashMap<u64, u32>,
    black: u32,
    own: &[(u64, Option<&PowerPlant>)],
) -> Starter {
    use OperationalStatus::{Operational, Standby, StartingUp};
    let mut idle = Vec::new();
    for &(id, plant) in own {
        let Some(plant) = plant else { return Starter::OnItsWay };
        if plant.fuel_cover <= f32::EPSILON || !matches!(plant.status, Operational | Standby | StartingUp) {
            continue;
        }
        let at = island_of.get(&id);
        if at == Some(&black) {
            // Without water or fuel it runs but gives nothing: it starts no grid.
            if plant.status != Operational || plant.current_output > 0.0 {
                return Starter::OnItsWay;
            }
        } else if at.and_then(|&i| flow.island(i)).is_none_or(|i| i.demand_mw <= f32::EPSILON) {
            idle.push((id, plant.max_output));
        }
    }
    tie_idle(view, island_of, black, idle)
}

/// A finished plant that waits off the running but `short` grid is tied in before another one is
/// built: off a grid it stays in standby at 0 MW, so [`spare_lines`] never offers it.
/// `hauling`: own power lines still wait for material.
fn extra_plant_line(
    view: &HookupView,
    flow: &PowerFlowBook,
    island_of: &HashMap<u64, u32>,
    short: u32,
    own: &[(u64, Option<&PowerPlant>)],
    hauling: bool,
) -> Starter {
    use OperationalStatus::{Operational, Standby, StartingUp};
    let mut idle = Vec::new();
    for &(id, plant) in own.iter().filter(|(id, _)| view.plants.iter().any(|p| p.id == *id)) {
        let Some(plant) = plant else { return Starter::OnItsWay };
        let at = island_of.get(&id);
        let feeds = at == Some(&short)
            || at.and_then(|&i| flow.island(i)).is_some_and(|i| i.demand_mw > f32::EPSILON);
        let runs = plant.fuel_cover > f32::EPSILON && matches!(plant.status, Operational | Standby | StartingUp);
        if feeds || !runs {
            continue;
        }
        if !view.tied_plants.contains(&id) {
            idle.push((id, plant.max_output));
        } else if hauling {
            return Starter::OnItsWay;
        }
    }
    tie_idle(view, island_of, short, idle)
}

/// The cheapest line that ties one of the `idle` plants (site id, MW) to `grid`.
fn tie_idle(view: &HookupView, island_of: &HashMap<u64, u32>, grid: u32, idle: Vec<(u64, f32)>) -> Starter {
    if idle.is_empty() {
        return Starter::Build;
    }
    let ties = idle.into_iter().filter_map(|(id, mw)| {
        let from = view.plants.iter().find(|p| p.id == id)?;
        let to = landing(view, island_of, grid, from.centre())?;
        let line = view.tie_line(from, &to);
        Some(SpareLine { from: id, to: to.id, mw, units: line.material_units(), line })
    });
    ties.min_by(|a, b| a.units.total_cmp(&b.units)).map_or(Starter::NoLanding, Starter::Tie)
}

/// True while a stretch of `line` still waits for its material.
fn line_in_works(works: &PowerLineWorksBook, line: &HookupAction, slot: u8) -> bool {
    /// Works sit on the line they build; this only absorbs rounding (metres).
    const ON_LINE_M: f32 = 2.0;
    let HookupAction::Line { points, .. } = line else {
        return false;
    };
    works.works.values().filter(|w| w.owner.0 == slot && !w.closed && !w.supplied()).any(|w| {
        let p = w.mid * TILE_METRES_GAMEPLAY;
        points.windows(2).any(|s| {
            let d = s[1] - s[0];
            let t = ((p - s[0]).dot(d) / d.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
            p.distance(s[0] + d * t) <= ON_LINE_M
        })
    })
}

/// Plant origins each slot has asked for, valid for one road network revision, and run-long
/// counts of how often spots come up again. Sole writer: [`ai_power_grid_system`].
#[derive(Resource, Default)]
pub struct PlantSpotMemory {
    asked: BTreeMap<u8, (u64, Vec<UVec2>)>,
    /// Times `(slot, x, z)` was sent to the commit funnel.
    pub sent: BTreeMap<(u8, u32, u32), u32>,
    /// Planning passes that proposed no plant while `(slot, x, z)` was held as already asked.
    pub held: BTreeMap<(u8, u32, u32), u32>,
    /// Planning passes that proposed no plant, per slot and reason.
    pub blocked: BTreeMap<(u8, &'static str), u32>,
    /// Last reason logged per slot (log once per change).
    said: BTreeMap<u8, PlantBlock>,
    /// Step at which a line between own sites was last asked for, by `(slot, from site, to site)`:
    /// not again within [`AI_LINE_RETRY_STEPS`].
    lines_asked: BTreeMap<(u8, u64, u64), u64>,
    /// Each slot's latest choice of source, with its reason (dump, AI explanation).
    pub choice: BTreeMap<u8, SourceChoice>,
    /// Sim step of each slot's latest choice.
    pub choice_step: BTreeMap<u8, u64>,
}

impl PlantSpotMemory {
    /// Spots not to ask for again. A changed road network forgets them.
    pub fn asked(&mut self, slot: u8, road_revision: u64) -> &[UVec2] {
        let entry = self.asked.entry(slot).or_default();
        if entry.0 != road_revision {
            *entry = (road_revision, Vec::new());
        }
        &entry.1
    }

    pub fn note(&mut self, slot: u8, road_revision: u64, origin: UVec2) {
        self.asked(slot, road_revision);
        self.asked.entry(slot).or_default().1.push(origin);
        *self.sent.entry((slot, origin.x, origin.y)).or_default() += 1;
    }

    /// Counts a pass that proposed no plant.
    pub fn note_blocked(&mut self, slot: u8, block: PlantBlock) {
        *self.blocked.entry((slot, block.reason())).or_default() += 1;
        if block == PlantBlock::Refused {
            for tile in self.asked.get(&slot).map_or(&[][..], |e| &e.1) {
                *self.held.entry((slot, tile.x, tile.y)).or_default() += 1;
            }
        }
    }
}

/// The placement gate's road verdict for plant `catalog_id` at `origin`.
#[must_use]
pub fn plant_has_road(
    corridors: Option<&CorridorNetwork>,
    entrances: Option<&StudioEntrances>,
    catalog_id: &str,
    origin: UVec2,
    tiles: UVec2,
) -> bool {
    let origin = BuildSiteTile { x: origin.x, z: origin.y };
    let footprint = FootprintTiles { width: tiles.x, depth: tiles.y };
    let Ok(access) =
        resolve_site_access(entrances, Some(catalog_id), origin, footprint, 0, false, &[])
    else {
        return false;
    };
    let world = PlacementWorldContext::with_world(None, corridors)
        .with_authored_access(access.entrances.as_ref().and_then(|s| s.authored_access()));
    validate_network_access_for_site(origin, footprint, world)
}

/// A spot beside the load nearest the loads' centroid (else the next nearest), on its outward
/// side, that has a road and was not already asked for.
fn plant_spot(
    view: &HookupView,
    plant_tiles: UVec2,
    gap_m: f32,
    road_ok: &dyn Fn(UVec2) -> bool,
    asked: &[UVec2],
) -> Result<UVec2, PlantBlock> {
    let centroid = view.loads.iter().map(|l| l.site.centre()).sum::<Vec2>() / view.loads.len().max(1) as f32;
    let mut anchors: Vec<_> = view.loads.iter().map(|l| l.site).collect();
    anchors.sort_by(|a, b| a.distance(centroid).total_cmp(&b.distance(centroid)));
    let find = |ok: &dyn Fn(UVec2) -> bool| {
        anchors.iter().find_map(|a| {
            let outward = a.centre() * 2.0 - centroid + Vec2::X;
            place_site_beside(a, outward, plant_tiles, gap_m, view, &[], ok).map(|(tile, _)| tile)
        })
    };
    if let Some(tile) = find(&|tile| !asked.contains(&tile) && road_ok(tile)) {
        Ok(tile)
    } else if find(road_ok).is_some() {
        Err(PlantBlock::Refused)
    } else if find(&|_| true).is_some() {
        Err(PlantBlock::NoRoad)
    } else {
        Err(PlantBlock::NoRoom)
    }
}

/// The island touched by this slot's lines that is furthest short of the AI served target, and
/// the MW it lacks.
#[must_use]
pub fn short_island(flow: &PowerFlowBook, graph: &UtilityGraph, owner_slot: u8) -> Option<(u32, f32)> {
    neediest_island(flow, graph, owner_slot, |isl| isl.served_share() + f32::EPSILON < AI_SERVED_TARGET)
}

/// The island touched by this slot's lines that is black and waits for a starter, and its demand.
#[must_use]
pub fn black_island(flow: &PowerFlowBook, graph: &UtilityGraph, owner_slot: u8) -> Option<(u32, f32)> {
    neediest_island(flow, graph, owner_slot, |isl| isl.frequency.restart == Some(Restart::NeedsStarter))
}

/// Of the islands with demand touched by this slot's lines that `want` admits, the one that lacks
/// the most MW.
fn neediest_island(
    flow: &PowerFlowBook,
    graph: &UtilityGraph,
    owner_slot: u8,
    want: impl Fn(&IslandFlow) -> bool,
) -> Option<(u32, f32)> {
    let mut owned = BTreeSet::new();
    for e in &graph.power_edges {
        if e.owner_slot != owner_slot {
            continue;
        }
        if let Some(&isl) = flow.island_of_node.get(&e.from) {
            owned.insert(isl);
        }
        if let Some(&isl) = flow.island_of_node.get(&e.to) {
            owned.insert(isl);
        }
    }
    flow.islands
        .iter()
        .filter(|isl| {
            owned.contains(&isl.id) && isl.demand_mw > f32::EPSILON && want(isl)
        })
        .map(|isl| (isl.id, isl.demand_mw - isl.served_mw))
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// True when a line laid by `owner_slot` ends at `node_id` — the faction's own yard / node.
#[must_use]
pub fn node_owned_by(graph: &UtilityGraph, node_id: u64, owner_slot: u8) -> bool {
    graph
        .power_edges
        .iter()
        .any(|e| e.owner_slot == owner_slot && (e.from == node_id || e.to == node_id))
}

/// True when `link_id` is a line laid by `owner_slot`.
#[must_use]
pub fn link_owned_by(graph: &UtilityGraph, link_id: u64, owner_slot: u8) -> bool {
    graph.power_edges.iter().any(|e| e.link_id == link_id && e.owner_slot == owner_slot)
}

/// What the faction could draw power from this pass.
pub struct SupplyOptions<'a> {
    pub plants: &'a [PlantOption],
    pub lines: &'a [SpareLine],
    /// The placement gate's road verdict for a plant at an origin tile.
    pub road_ok: &'a dyn Fn(&PlantOption, UVec2) -> bool,
    /// Its fuel can be driven there.
    pub fuel_ok: &'a dyn Fn(&PlantOption, UVec2) -> bool,
    /// Origin tiles already asked for.
    pub asked: &'a [UVec2],
}

impl SupplyOptions<'_> {
    fn choose(&self, view: &HookupView, gap_m: f32, need_mw: f32) -> PowerStep {
        let spot = |p: &PlantOption| {
            let road = |tile: UVec2| (self.road_ok)(p, tile);
            if p.fuel.is_empty() {
                return plant_spot(view, p.tiles, gap_m, &road, self.asked);
            }
            let fuelled = |tile: UVec2| road(tile) && (self.fuel_ok)(p, tile);
            match plant_spot(view, p.tiles, gap_m, &fuelled, self.asked) {
                // A road is there; it is the fuel that is missing.
                Err(PlantBlock::NoRoad) if plant_spot(view, p.tiles, gap_m, &road, &[]).is_ok() => {
                    Err(PlantBlock::NoFuel)
                }
                found => found,
            }
        };
        match choose_power_source(need_mw, self.plants, self.lines, &spot) {
            Ok(choice) => PowerStep::Supply(choice),
            Err(block) => PowerStep::PlantBlocked(block),
        }
    }
}

/// The faction's next power step, if any. `short_mw`: what its shortest island lacks, unless
/// supply for it is already on the way.
#[must_use]
pub fn plan_power_step(
    view: &HookupView,
    plants_any_phase: usize,
    t: &HookupTuning,
    short_mw: Option<f32>,
    supply: &SupplyOptions,
) -> Option<PowerStep> {
    let gap_m = t.yard_gap_m * 2.0;
    if view.plants.is_empty() {
        if plants_any_phase > 0 || view.loads.len() < AI_PLANT_MIN_LOADS {
            return None; // one is being built, or nothing worth a plant yet
        }
        return Some(supply.choose(view, gap_m, view.loads.iter().map(|l| l.mw).sum()));
    }
    // PG-20 — short islands get another source before more wiring.
    let mut blocked = None;
    if let Some(need_mw) = short_mw.filter(|_| plants_any_phase <= view.plants.len() && !view.loads.is_empty()) {
        match supply.choose(view, gap_m, need_mw) {
            step @ PowerStep::PlantBlocked(_) => blocked = Some(step),
            step => return Some(step),
        }
    }
    plan_power_hookup(view, t).into_iter().next().map(PowerStep::Hookup).or(blocked)
}

/// What a power source is chosen from: catalog, own sites and open line works (reads only).
#[derive(SystemParam)]
pub struct AiSupplyInputs<'w, 's> {
    registry: Option<Res<'w, BuildingDefinitionRegistry>>,
    plant_defs: Option<Res<'w, PlantDefinitionRegistry>>,
    research: Option<Res<'w, ResearchCapabilityBook>>,
    attach: Option<Res<'w, PowerAttachBook>>,
    works: Option<Res<'w, PowerLineWorksBook>>,
    sites: Query<'w, 's, (Entity, &'static ConstructionSite, &'static PlannedSite, Option<&'static PowerPlant>)>,
}

impl AiSupplyInputs<'_, '_> {
    /// Catalog plants open to `slot`, of the kinds in `only` if given. Studio variants share their
    /// role's row, so only roles count.
    fn plant_options(&self, slot: u8, only: Option<&[PowerPlantType]>) -> Vec<PlantOption> {
        let (Some(reg), Some(defs)) = (self.registry.as_deref(), self.plant_defs.as_deref()) else {
            return Vec::new();
        };
        reg.by_id
            .values()
            .filter(|d| d.id == d.base_catalog_id && d.is_player_visible())
            .filter(|d| site_grid_role(Some(reg), Some(&d.id), d.site_archetype) == SiteGridRole::Plant)
            .filter_map(|d| {
                let def = defs.get(d.plant_definition_id.as_deref()?)?;
                if only.is_some_and(|kinds| !kinds.contains(&def.plant_type)) {
                    return None;
                }
                let needs = d.required_research_ids.iter().chain(&def.research.required_research_ids);
                let open = self.research.as_deref().is_none_or(|b| b.all_unlocked_for(slot, needs.map(String::as_str)));
                open.then(|| plant_option(d, def)).flatten()
            })
            .collect()
    }

    fn operational(&self, owner: Entity) -> Vec<(Entity, &PlannedSite, Option<&PowerPlant>)> {
        self.sites
            .iter()
            .filter(|(_, site, ..)| site.owner == owner && site.phase == SiteConstructionPhase::Operational)
            .map(|(e, _, planned, plant)| (e, planned, plant))
            .collect()
    }

    /// `owner`'s finished plants, of the kinds in `only` if given, by site id.
    fn own_plants(&self, owner: Entity, only: Option<&[PowerPlantType]>) -> Vec<(u64, Option<&PowerPlant>)> {
        let kind = |planned: &PlannedSite| {
            let row = self.registry.as_deref()?.get(planned.catalog_id.as_deref()?)?;
            Some(self.plant_defs.as_deref()?.get(row.plant_definition_id.as_deref()?)?.plant_type)
        };
        let mut own: Vec<_> = self
            .operational(owner)
            .into_iter()
            .filter(|(_, planned, _)| kind(planned).is_some_and(|k| only.is_none_or(|o| o.contains(&k))))
            .map(|(_, planned, plant)| (planned.site_id.0, plant))
            .collect();
        own.sort_unstable_by_key(|(id, _)| *id);
        own
    }

    fn fuel_roads(&self, net: Option<&CorridorNetwork>, owner: Entity) -> FuelRoads {
        let (Some(net), Some(reg)) = (net, self.registry.as_deref()) else {
            return FuelRoads::default();
        };
        let mut roads = FuelRoads::new(net);
        for (_, planned, _) in self.operational(owner) {
            let Some(d) = planned.catalog_id.as_deref().and_then(|id| reg.get(id)) else { continue };
            if d.produces.iter().any(|p| is_cargo_tag(p)) {
                let tiles = UVec2::new(planned.footprint.width, planned.footprint.depth);
                roads.add_producer(&d.produces, UVec2::new(planned.origin.x, planned.origin.z), tiles);
            }
        }
        roads
    }

    /// Island of each of `owner`'s wired sites, by site id.
    fn islands(&self, flow: &PowerFlowBook, owner: Entity) -> HashMap<u64, u32> {
        let Some(attach) = self.attach.as_deref() else {
            return HashMap::new();
        };
        self.operational(owner)
            .into_iter()
            .filter_map(|(e, planned, _)| {
                let node = attach.attach.get(&e)?.first()?;
                Some((planned.site_id.0, *flow.island_of_node.get(node)?))
            })
            .collect()
    }

    /// A fuelled plant of `owner` on `island` has not finished starting: its power is on the way.
    fn plant_starting(&self, owner: Entity, islands: &HashMap<u64, u32>, island: u32) -> bool {
        self.operational(owner).into_iter().any(|(_, planned, plant)| {
            islands.get(&planned.site_id.0) == Some(&island)
                && plant.is_some_and(|p| {
                    p.fuel_cover > f32::EPSILON
                        && matches!(p.status, OperationalStatus::Standby | OperationalStatus::StartingUp)
                })
        })
    }
}

/// Power-domain reads + command sinks for AI grid keeping (one SystemParam, one domain).
#[derive(SystemParam)]
pub struct AiPowerCtx<'w, 's> {
    flow: Option<Res<'w, PowerFlowBook>>,
    graph: Option<Res<'w, UtilityGraph>>,
    nodes: Option<Res<'w, PowerNodeDamageBook>>,
    repair: Option<ResMut<'w, PowerRepairQueue>>,
    switches: Option<Res<'w, PowerSwitchBook>>,
    switch_reqs: Option<ResMut<'w, Messages<PowerSwitchRequest>>>,
    commits: Option<ResMut<'w, Messages<CommitConstructionSiteEvent>>>,
    lines: Option<ResMut<'w, Messages<PowerLineRequest>>>,
    corridors: Option<Res<'w, CorridorNetwork>>,
    entrances: Option<Res<'w, StudioEntrances>>,
    supply: AiSupplyInputs<'w, 's>,
}

/// Each enabled AI faction takes at most one power step per [`AI_POWER_INTERVAL_STEPS`].
pub fn ai_power_grid_system(
    clock: Option<Res<SimStepClock>>,
    controllers: Query<(Entity, &FactionAiController)>,
    inputs: PowerHookupInputs,
    mut ctx: AiPowerCtx,
    mut last: Local<BTreeMap<u8, u64>>,
    mut idle_said: Local<BTreeMap<u8, usize>>,
    mut reclosed: Local<BTreeMap<u64, u8>>,
    mut spots: ResMut<PlantSpotMemory>,
) {
    let Some(clock) = clock else {
        return;
    };
    let tuning = inputs.tuning();
    for (owner, c) in &controllers {
        if !c.enabled {
            continue;
        }
        // Stagger factions so they do not all plan in the same step.
        let due = last
            .get(&c.slot)
            .map_or(clock.steps >= 60 + u64::from(c.slot) * 11, |s| clock.steps >= s + AI_POWER_INTERVAL_STEPS);
        if !due {
            continue;
        }
        last.insert(c.slot, clock.steps);

        // PG-20 priority 1 — repair the faction's own knocked yards before building more
        // (never another faction's: the AI was restoring the player's struck town for free).
        if let (Some(nodes), Some(repair), Some(graph)) =
            (ctx.nodes.as_ref(), ctx.repair.as_deref_mut(), ctx.graph.as_deref())
        {
            let before = repair.jobs.len();
            for node in nodes.nodes.values() {
                if node.circuit_open() && node_owned_by(graph, node.node_id, c.slot) {
                    let _ = repair.enqueue_knocked_node(node, 99);
                }
            }
            let queued = (repair.jobs.len().saturating_sub(before)) as u32;
            if queued > 0 {
                info!(target: "ai::power", slot = c.slot, queued, "AI power repair yards");
                continue;
            }
        }

        // PG-20 priority 1b — a transformer wired past its rating trips for good: shed its
        // biggest load (the drop goes normally-open, so the reclose step leaves it) and let the
        // rest of the circuit back on. 12-10 run: a 17.5 MW terminal glued onto a 10 MVA town
        // transformer kept the whole AI town dark.
        let open: std::collections::HashSet<u64> = ctx
            .switches
            .as_ref()
            .map(|b| b.by_link.iter().filter(|(_, sw)| sw.normally_open).map(|(&id, _)| id).collect())
            .unwrap_or_default();
        if let (Some(opened), Some(reqs)) = (inputs.lv_overload_shed(owner, &open), ctx.switch_reqs.as_deref_mut()) {
            {
                for &link_id in &opened {
                    reqs.write(PowerSwitchRequest::EnsureNormallyOpen { link_id });
                }
                info!(target: "ai::power", slot = c.slot, links = ?opened, "AI power shed overloaded transformer load");
                continue;
            }
        }

        // PG-20 priority 2 — reclose own tripped feeders (leave normally-open ties alone).
        if let (Some(book), Some(reqs), Some(graph)) =
            (ctx.switches.as_ref(), ctx.switch_reqs.as_deref_mut(), ctx.graph.as_deref())
        {
            let mut candidates: Vec<u64> = book
                .by_link
                .iter()
                .filter(|(&id, sw)| {
                    !sw.normally_open
                        && matches!(sw.state, PowerSwitchState::Tripped | PowerSwitchState::Open)
                        && link_owned_by(graph, id, c.slot)
                        && reclosed.get(&id).copied().unwrap_or(0) < AI_RECLOSE_SHOTS
                })
                .map(|(&id, _)| id)
                .collect();
            candidates.sort_unstable();
            if let Some(&link_id) = candidates.first() {
                *reclosed.entry(link_id).or_insert(0) += 1;
                reqs.write(PowerSwitchRequest::Close { link_id });
                info!(target: "ai::power", slot = c.slot, link_id, "AI power close switch");
                continue;
            }
        }

        let view = inputs.view(owner, |_| true);
        let plants_any_phase = inputs.plants_owned(owner);
        let grid = ctx.flow.as_deref().zip(ctx.graph.as_deref());
        // A black grid comes first: nothing on it runs before it has a starter.
        let black = grid.and_then(|(f, g)| black_island(f, g, c.slot));
        let mut short = black.or_else(|| grid.and_then(|(f, g)| short_island(f, g, c.slot)));
        let mut lines = Vec::new();
        // An own idle plant only needs its line: no other plant is offered.
        let mut tie_only = false;
        if let (Some((island, _)), Some(flow)) = (short, ctx.flow.as_deref()) {
            let islands = ctx.supply.islands(flow, owner);
            lines = spare_lines(&view, flow, &islands, island);
            let own = ctx.supply.own_plants(owner, black.map(|_| starters()));
            let from_own = if black.is_some() {
                // Only a live grid can start another one.
                lines.retain(|l| {
                    islands.get(&l.from).and_then(|&i| flow.island(i)).is_some_and(|i| i.frequency.hz > 0.0)
                });
                starter_for(&view, flow, &islands, island, &own)
            } else {
                let hauling = ctx.supply.works.as_deref().is_some_and(|w| {
                    w.works.values().any(|w| w.owner.0 == c.slot && !w.closed && !w.supplied())
                });
                extra_plant_line(&view, flow, &islands, island, &own, hauling)
            };
            let mut plant_coming = false;
            match from_own {
                Starter::Build => {}
                Starter::Tie(line) => {
                    lines = vec![line];
                    tie_only = true;
                }
                Starter::OnItsWay | Starter::NoLanding => plant_coming = true,
            }
            let tie_open = ctx
                .supply
                .works
                .as_deref()
                .is_some_and(|w| lines.iter().any(|l| line_in_works(w, &l.line, c.slot)));
            if tie_open || plant_coming || ctx.supply.plant_starting(owner, &islands, island) {
                short = None; // that supply is on its way
            }
            lines.retain(|l| {
                let asked = spots.lines_asked.get(&(c.slot, l.from, l.to));
                asked.is_none_or(|s| clock.steps.wrapping_sub(*s) >= AI_LINE_RETRY_STEPS)
            });
            if tie_only && lines.is_empty() {
                short = None; // its line was asked for a short while ago
            }
        }
        let road_revision = ctx.corridors.as_ref().map_or(0, |n| n.revision);
        let (net, entrances) = (ctx.corridors.as_deref(), ctx.entrances.as_deref());
        // Sources are only surveyed on a pass that may pick one.
        let picks = (view.plants.is_empty() || short.is_some())
            && plants_any_phase <= view.plants.len()
            && !view.loads.is_empty();
        let (plants, roads) = if picks {
            let plants = if tie_only {
                Vec::new()
            } else {
                ctx.supply.plant_options(c.slot, black.map(|_| starters()))
            };
            (plants, ctx.supply.fuel_roads(net, owner))
        } else {
            (Vec::new(), FuelRoads::default())
        };
        let supply = SupplyOptions {
            plants: &plants,
            lines: &lines,
            road_ok: &|p, tile| plant_has_road(net, entrances, &p.catalog_id, tile, p.tiles),
            // A plant runs until its first delivery is used up (`thermal_fuel_cover`), which is
            // enough to start a black grid.
            fuel_ok: &|p, tile| black.is_some() || roads.supply(p, tile),
            asked: spots.asked(c.slot, road_revision),
        };
        let Some(step) = plan_power_step(&view, plants_any_phase, &tuning, short.map(|(_, mw)| mw), &supply) else {
            // Own loads left unwired with nothing planned: say which (once per change), so a
            // stranded town is traceable to placement / routing instead of silent.
            let unwired: Vec<Vec2> = view.loads.iter().filter(|l| !l.attached).map(|l| l.site.centre()).collect();
            if idle_said.insert(c.slot, unwired.len()) != Some(unwired.len()) && !unwired.is_empty() {
                info!(
                    target: "ai::power",
                    slot = c.slot,
                    plants = view.plants.len(),
                    yards = view.yards.len(),
                    short = short.is_some(),
                    "AI power idle: {} own loads unwired, no hookup planned; first at {:?}",
                    unwired.len(),
                    unwired.first()
                );
            }
            continue;
        };
        if let PowerStep::PlantBlocked(block) = step {
            spots.note_blocked(c.slot, block);
            if spots.said.insert(c.slot, block) != Some(block) {
                info!(target: "ai::power", slot = c.slot, "AI power proposes no plant: {}", block.reason());
            }
            continue;
        }
        spots.said.remove(&c.slot);
        info!(target: "ai::power", slot = c.slot, ?step, "AI power step");
        match step {
            PowerStep::Supply(mut choice) => {
                if black.is_some() {
                    choice.reason = SourceReason::StartsBlackGrid;
                }
                info!(target: "ai::power", slot = c.slot, "AI power source: {}", choice.reason.text());
                match &choice.source {
                    PowerSource::Plant { catalog_id, origin_tile, tiles } => {
                        let Some(commits) = ctx.commits.as_deref_mut() else { continue };
                        spots.note(c.slot, road_revision, *origin_tile);
                        commits.write(CommitConstructionSiteEvent {
                            site_id: SiteId::UNASSIGNED,
                            owner,
                            archetype: inputs.archetype_of(catalog_id),
                            origin: BuildSiteTile { x: origin_tile.x, z: origin_tile.y },
                            footprint: FootprintTiles { width: tiles.x, depth: tiles.y },
                            layer: LayerType::Surface,
                            catalog_id: Some(catalog_id.clone()),
                            placement: None,
                            start_built: false,
                            package_revision: 0,
                            recall_from: None,
                            recall_reason: None,
                            equipment_state: None,
                        });
                    }
                    PowerSource::OwnGrid { from, to, line } => {
                        let Some(requests) = ctx.lines.as_deref_mut() else { continue };
                        spots.lines_asked.insert((c.slot, *from, *to), clock.steps);
                        let (_, reqs) = hookup_commands(
                            std::slice::from_ref(line),
                            owner,
                            c.slot,
                            PowerLineSource::Ai,
                            |id| inputs.archetype_of(id),
                        );
                        requests.write_batch(reqs);
                    }
                }
                spots.choice.insert(c.slot, choice);
                spots.choice_step.insert(c.slot, clock.steps);
            }
            PowerStep::Hookup(action) => {
                let (sites, reqs) = hookup_commands(&[action], owner, c.slot, PowerLineSource::Ai, |id| inputs.archetype_of(id));
                if let Some(commits) = ctx.commits.as_deref_mut() {
                    commits.write_batch(sites);
                }
                if let Some(lines) = ctx.lines.as_deref_mut() {
                    lines.write_batch(reqs);
                }
            }
            PowerStep::RepairYards { .. }
            | PowerStep::CloseSwitch { .. }
            | PowerStep::PlantBlocked(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{GridLoad, GridSite};

    #[test]
    fn repeated_refusals_are_counted_per_slot_and_tile() {
        let mut memory = PlantSpotMemory::default();
        memory.note(1, 3, UVec2::new(5, 6));
        memory.note_blocked(1, PlantBlock::Refused);
        memory.note_blocked(1, PlantBlock::Refused);
        memory.note_blocked(1, PlantBlock::NoRoad);
        memory.note(1, 4, UVec2::new(5, 6));
        assert_eq!(memory.sent[&(1, 5, 6)], 2);
        assert_eq!(memory.held[&(1, 5, 6)], 2);
        assert_eq!(memory.blocked[&(1, PlantBlock::NoRoad.reason())], 1);
    }

    fn load(id: u64, tx: f32, tz: f32) -> GridLoad {
        let lo = Vec2::new(tx, tz) * TILE_METRES_GAMEPLAY;
        GridLoad { site: GridSite { id, lo, hi: lo + Vec2::splat(3.0 * TILE_METRES_GAMEPLAY) }, mw: 0.5, attached: false }
    }

    fn plant(id: &str, mw: f32, units: f32, fuel: &[&str]) -> PlantOption {
        PlantOption {
            catalog_id: id.into(),
            tiles: UVec2::new(4, 4),
            mw,
            units,
            fuel: fuel.iter().map(|f| (*f).into()).collect(),
        }
    }

    /// One step with a wind farm in the catalog and every spot on a road.
    fn step(v: &HookupView, plants_any_phase: usize, short_mw: Option<f32>) -> Option<PowerStep> {
        let supply = SupplyOptions {
            plants: &[plant("wind", 30.0, 900.0, &[])],
            lines: &[],
            road_ok: &|_, _| true,
            fuel_ok: &|_, _| false,
            asked: &[],
        };
        plan_power_step(v, plants_any_phase, &HookupTuning::default(), short_mw, &supply)
    }

    fn plant_of(step: Option<PowerStep>) -> Option<(String, UVec2)> {
        match step {
            Some(PowerStep::Supply(SourceChoice {
                source: PowerSource::Plant { catalog_id, origin_tile, .. }, ..
            })) => Some((catalog_id, origin_tile)),
            _ => None,
        }
    }

    #[test]
    fn a_faction_builds_a_plant_for_its_first_load_and_only_once() {
        let mut v = HookupView::default();
        assert_eq!(step(&v, 0, None), None, "nothing draws power yet");
        v.loads.push(load(2, 46.0, 40.0));
        assert!(plant_of(step(&v, 0, None)).is_some());
        assert_eq!(step(&v, 1, None), None, "a plant is already being built");
    }

    fn road_along(z: u32) -> CorridorNetwork {
        use crate::construction::CorridorKind;
        use crate::infrastructure::RoadTier;
        let mut net = CorridorNetwork::default();
        net.add_segment(
            CorridorKind::Road { tier: RoadTier::Gravel, lanes: 1 },
            BuildSiteTile { x: 30, z },
            BuildSiteTile { x: 64, z },
        )
        .expect("road");
        net
    }

    fn step_on(net: &CorridorNetwork, asked: &[UVec2]) -> Option<PowerStep> {
        let v = HookupView { loads: vec![load(2, 46.0, 40.0)], ..Default::default() };
        let supply = SupplyOptions {
            plants: &[plant("wind", 30.0, 900.0, &[])],
            lines: &[],
            road_ok: &|p, tile| plant_has_road(Some(net), None, &p.catalog_id, tile, p.tiles),
            fuel_ok: &|_, _| false,
            asked,
        };
        plan_power_step(&v, 0, &HookupTuning::default(), None, &supply)
    }

    #[test]
    fn a_town_with_no_road_in_reach_proposes_no_plant_and_names_the_road() {
        let step = step_on(&road_along(200), &[]);
        assert_eq!(step, Some(PowerStep::PlantBlocked(PlantBlock::NoRoad)));
        assert!(PlantBlock::NoRoad.reason().contains("road"));
    }

    #[test]
    fn a_town_with_a_road_gets_its_plant() {
        let net = road_along(34);
        let Some((id, origin_tile)) = plant_of(step_on(&net, &[])) else {
            panic!("a road beside the town allows a plant");
        };
        assert!(plant_has_road(Some(&net), None, &id, origin_tile, UVec2::new(4, 4)));
    }

    #[test]
    fn repeat_ticks_never_ask_for_a_refused_spot_until_roads_change() {
        let mut net = road_along(34);
        let mut memory = PlantSpotMemory::default();
        let mut sent = Vec::new();
        for _ in 0..40 {
            let step = step_on(&net, memory.asked(1, net.revision));
            match plant_of(step.clone()) {
                Some((_, origin_tile)) => {
                    assert!(!sent.contains(&origin_tile), "{origin_tile} asked twice");
                    sent.push(origin_tile);
                    memory.note(1, net.revision, origin_tile);
                }
                None => assert_eq!(step, Some(PowerStep::PlantBlocked(PlantBlock::Refused))),
            }
        }
        assert!(!sent.is_empty() && sent.len() < 40, "requests stop: {}", sent.len());
        net.revision += 1;
        assert!(plant_of(step_on(&net, memory.asked(1, net.revision))).is_some());
    }

    #[test]
    fn with_a_plant_the_first_hookup_step_is_a_transformer() {
        let plant = GridSite { id: 9, lo: Vec2::splat(160.0), hi: Vec2::splat(224.0) };
        let v = HookupView { plants: vec![plant], loads: vec![load(1, 60.0, 10.0)], ..Default::default() };
        assert!(matches!(
            step(&v, 1, None),
            Some(PowerStep::Hookup(HookupAction::Yard { kind: crate::construction::YardKind::Transformer, .. }))
        ));
    }

    #[test]
    fn short_island_asks_for_another_plant() {
        let plant = GridSite { id: 9, lo: Vec2::splat(160.0), hi: Vec2::splat(224.0) };
        let v = HookupView {
            plants: vec![plant],
            loads: vec![load(1, 60.0, 10.0)],
            ..Default::default()
        };
        assert!(plant_of(step(&v, 1, Some(5.0))).is_some());
    }

    /// The shipped catalog's plants beside a town at (46, 40) with a road past it. `coal_road`:
    /// the coal terminal's road joins the town's.
    fn catalog_choice(coal_road: bool) -> SourceChoice {
        use crate::construction::{default_buildings_dir, load_building_definitions_from_dir};
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let defs = PlantDefinitionRegistry::from_embedded_json();
        let option = |id: &str| {
            let d = reg.get(id).expect("catalog plant");
            plant_option(d, defs.get(d.plant_definition_id.as_deref().expect("definition")).expect("row"))
        };
        assert!(option("nuclear_plant_pwr").is_none(), "its row names no fuel");
        let plants: Vec<PlantOption> =
            ["utilities_coal_plant", "gas_turbine_cc", "solar_field_pv", "wind_turbine_class_iii"]
                .into_iter()
                .filter_map(option)
                .collect();
        assert_eq!(plants.len(), 4);
        let mut net = road_along(34);
        use crate::construction::CorridorKind;
        use crate::infrastructure::RoadTier;
        let from = if coal_road { 64 } else { 100 };
        net.add_segment(
            CorridorKind::Road { tier: RoadTier::Gravel, lanes: 1 },
            BuildSiteTile { x: from, z: 34 },
            BuildSiteTile { x: 140, z: 34 },
        )
        .expect("road");
        let mut roads = FuelRoads::new(&net);
        roads.add_producer(&["Coal".into()], UVec2::new(138, 36), UVec2::new(4, 4));
        let v = HookupView { loads: vec![load(2, 46.0, 40.0)], ..Default::default() };
        let supply = SupplyOptions {
            plants: &plants,
            lines: &[],
            road_ok: &|p, tile| plant_has_road(Some(&net), None, &p.catalog_id, tile, p.tiles),
            fuel_ok: &|p, tile| roads.supply(p, tile),
            asked: &[],
        };
        match plan_power_step(&v, 0, &HookupTuning::default(), None, &supply) {
            Some(PowerStep::Supply(choice)) => choice,
            other => panic!("a source is chosen: {other:?}"),
        }
    }

    #[test]
    fn coal_wins_only_with_a_producer_on_the_same_road() {
        let fuelled = catalog_choice(true);
        assert!(matches!(&fuelled.source, PowerSource::Plant { catalog_id, .. } if catalog_id == "utilities_coal_plant"));
        assert_eq!(fuelled.reason, SourceReason::FuelByRoad);

        let dry = catalog_choice(false);
        assert!(matches!(&dry.source, PowerSource::Plant { catalog_id, .. }
            if catalog_id == "solar_field_pv" || catalog_id == "wind_turbine_class_iii"));
        assert_eq!(dry.reason, SourceReason::NoFuelNeeded);
        assert!(dry.ruled_out.contains(&("utilities_coal_plant".into(), PlantBlock::NoFuel)));
    }

    #[test]
    fn spare_power_on_an_own_far_grid_wins_while_its_line_costs_less() {
        let at = |id: u64, x: f32| GridSite { id, lo: Vec2::new(x, 0.0), hi: Vec2::new(x + 64.0, 64.0) };
        let flow = PowerFlowBook {
            islands: vec![
                IslandFlow { id: 0, demand_mw: 20.0, served_mw: 5.0, ..Default::default() },
                IslandFlow {
                    id: 1,
                    demand_mw: 10.0,
                    served_mw: 10.0,
                    supply_mw: [("Coal".to_string(), 200.0)].into_iter().collect(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let line_to = |x: f32| {
            let view = HookupView { plants: vec![at(1, 0.0), at(2, x)], ..Default::default() };
            let lines = spare_lines(&view, &flow, &[(1, 0), (2, 1)].into_iter().collect(), 0);
            assert_eq!(lines.len(), 1, "only the grid with spare power, however far");
            assert_eq!((lines[0].from, lines[0].to, lines[0].mw), (2, 1, 190.0));
            lines
        };
        let (near, far) = (line_to(5_000.0), line_to(50_000.0));
        assert!(far[0].units > near[0].units * 5.0, "distance costs material");
        let plants = [plant("coal", 250.0, near[0].units * 2.0, &["Coal"])];
        let pick = |lines: &[SpareLine]| choose_power_source(15.0, &plants, lines, &|_| Ok(UVec2::ONE)).expect("source");
        assert_eq!(pick(&near).reason, SourceReason::SpareOnOwnGrid);
        assert!(matches!(pick(&far).source, PowerSource::Plant { .. }));
        // With no plant possible the long line is still a way out.
        let only_line = choose_power_source(15.0, &plants, &far, &|_| Err(PlantBlock::NoRoad)).expect("line");
        assert_eq!(only_line.reason, SourceReason::SpareOnOwnGrid);
    }

    /// Slot 1 with a coal plant (site 1) and a steel mill (site 2) on one grid, island 0.
    fn coal_town(frequency: crate::entities::production::power::frequency::IslandFrequency) -> (App, Entity) {
        use crate::ai::faction::FactionDoctrine;
        use crate::construction::{default_buildings_dir, load_building_definitions_from_dir};
        use crate::infrastructure::utility::graph::UtilityGraphEdge;
        let mut app = App::new();
        app.insert_resource(load_building_definitions_from_dir(default_buildings_dir()))
            .init_resource::<PlantDefinitionRegistry>()
            .init_resource::<PlantSpotMemory>()
            .init_resource::<PowerFlowBook>()
            .init_resource::<PowerAttachBook>()
            .init_resource::<UtilityGraph>()
            .init_resource::<SimStepClock>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_message::<PowerLineRequest>()
            .add_systems(Update, ai_power_grid_system);
        let ai = app.world_mut().spawn(FactionAiController::new(1, FactionDoctrine::default())).id();
        let coal = town_site(&mut app, ai, 1, "utilities_coal_plant", UVec2::new(330, 300));
        app.world_mut().entity_mut(coal).insert(runtime(PowerPlantType::Coal, OperationalStatus::Operational, 200.0));
        let mill = town_site(&mut app, ai, 2, "industrial_steel_mill", UVec2::new(300, 300));
        app.world_mut().resource_mut::<UtilityGraph>().power_edges.push(UtilityGraphEdge {
            from: 1,
            to: 2,
            link_id: 1,
            throughput: 1.0,
            voltage: VoltageClass::High,
            owner_slot: 1,
        });
        app.world_mut().resource_mut::<PowerAttachBook>().attach.extend([(coal, vec![1]), (mill, vec![2])]);
        let mut flow = app.world_mut().resource_mut::<PowerFlowBook>();
        flow.island_of_node.extend([(1, 0), (2, 0), (3, 1)]);
        flow.islands = vec![
            IslandFlow { id: 0, plants: 1, demand_mw: 15.0, frequency, ..Default::default() },
            IslandFlow { id: 1, plants: 1, ..Default::default() },
        ];
        (app, ai)
    }

    fn runtime(plant_type: PowerPlantType, status: OperationalStatus, current_output: f32) -> PowerPlant {
        PowerPlant {
            definition_id: String::new(),
            plant_type,
            max_output: 500.0,
            current_output,
            status,
            efficiency: 1.0,
            fuel_cover: 1.0,
        }
    }

    fn town_site(app: &mut App, owner: Entity, id: u64, catalog_id: &str, origin: UVec2) -> Entity {
        let archetype = SiteArchetype::Factory;
        app.world_mut()
            .spawn((
                ConstructionSite {
                    site_id: id,
                    owner,
                    archetype,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                PlannedSite {
                    site_id: SiteId(id),
                    origin: BuildSiteTile { x: origin.x, z: origin.y },
                    footprint: FootprintTiles { width: 4, depth: 4 },
                    archetype,
                    layer: LayerType::Surface,
                    catalog_id: Some(catalog_id.into()),
                    placement: None,
                },
                crate::economy::activation::BuildingDefinitionRef { catalog_id: catalog_id.into() },
            ))
            .id()
    }

    /// Plants and lines the faction orders over `passes` decisions. Yards are left out.
    fn orders(app: &mut App, passes: u32) -> (Vec<(String, UVec2)>, usize) {
        let (mut plants, mut lines) = (Vec::new(), 0);
        for _ in 0..passes {
            app.world_mut().resource_mut::<SimStepClock>().steps += AI_POWER_INTERVAL_STEPS;
            app.update();
            for e in app.world_mut().resource_mut::<Messages<CommitConstructionSiteEvent>>().drain() {
                let id = e.catalog_id.unwrap_or_default();
                if !id.contains("substation") && !id.contains("transformer") {
                    plants.push((id, UVec2::new(e.origin.x, e.origin.z)));
                }
            }
            lines += app.world_mut().resource_mut::<Messages<PowerLineRequest>>().drain().count();
        }
        (plants, lines)
    }

    #[test]
    fn a_black_steam_grid_gets_exactly_one_starter_and_its_line() {
        use crate::entities::production::power::frequency::IslandFrequency;
        let black = IslandFrequency { hz: 0.0, restart: Some(Restart::NeedsStarter), ..Default::default() };
        let (mut app, ai) = coal_town(black);
        let (plants, lines) = orders(&mut app, 1);
        assert_eq!((plants.len(), lines), (1, 0), "{plants:?}");
        let (id, origin) = plants[0].clone();
        assert_eq!(id, "gas_turbine_cc", "the one kind beside a town that starts alone");
        let choice = app.world().resource::<PlantSpotMemory>().choice[&1].clone();
        assert_eq!(choice.reason, SourceReason::StartsBlackGrid);

        // Nothing more while it is built and fitted.
        let gas = town_site(&mut app, ai, 3, &id, origin);
        let phase = |app: &mut App, phase| app.world_mut().get_mut::<ConstructionSite>(gas).unwrap().phase = phase;
        phase(&mut app, SiteConstructionPhase::UnderConstruction);
        assert_eq!(orders(&mut app, 5), (Vec::new(), 0));
        phase(&mut app, SiteConstructionPhase::Operational);
        assert_eq!(orders(&mut app, 2), (Vec::new(), 0));

        // Finished, on a grid of its own: one line to the black grid, asked for once.
        app.world_mut().entity_mut(gas).insert(runtime(PowerPlantType::Gas, OperationalStatus::Standby, 0.0));
        app.world_mut().resource_mut::<PowerAttachBook>().attach.insert(gas, vec![3]);
        assert_eq!(orders(&mut app, 5), (Vec::new(), 1));

        // Tied in, it starts up.
        app.world_mut().resource_mut::<PowerFlowBook>().island_of_node.insert(3, 0);
        assert_eq!(orders(&mut app, 2), (Vec::new(), 0));
    }

    #[test]
    fn a_short_grid_that_runs_still_gets_the_cheapest_plant() {
        let (mut app, _) = coal_town(Default::default());
        let (plants, lines) = orders(&mut app, 1);
        assert_eq!((plants.len(), lines), (1, 0));
        assert_eq!(plants[0].0, "solar_field_pv", "nobody here makes coal or gas");
        let choice = &app.world().resource::<PlantSpotMemory>().choice[&1];
        assert_eq!(choice.reason, SourceReason::NoFuelNeeded);
    }

    #[test]
    fn a_short_running_grid_gets_one_extra_plant_and_its_line() {
        let (mut app, ai) = coal_town(Default::default());
        let (plants, _) = orders(&mut app, 1);
        let (id, origin) = plants[0].clone();
        let extra = town_site(&mut app, ai, 3, &id, origin);
        assert_eq!(orders(&mut app, 2), (Vec::new(), 0), "it is being fitted");

        // Finished, it waits in standby on a grid of its own: its line, not another plant.
        app.world_mut().entity_mut(extra).insert(runtime(PowerPlantType::Solar, OperationalStatus::Standby, 0.0));
        app.world_mut().resource_mut::<PowerAttachBook>().attach.insert(extra, vec![3]);
        let retry = (AI_LINE_RETRY_STEPS / AI_POWER_INTERVAL_STEPS) as u32;
        assert_eq!(orders(&mut app, retry), (Vec::new(), 1), "asked for once");
        // Nothing was laid, so the line was refused: again after a while.
        assert_eq!(orders(&mut app, retry), (Vec::new(), 1), "and once more later");

        // Tied in, it starts up.
        app.world_mut().resource_mut::<PowerFlowBook>().island_of_node.insert(3, 0);
        assert_eq!(orders(&mut app, 2), (Vec::new(), 0));
    }

    #[test]
    fn an_extra_plant_whose_line_is_being_hauled_is_waited_for() {
        let at = |id: u64, x: f32| GridSite { id, lo: Vec2::new(x, 0.0), hi: Vec2::new(x + 64.0, 64.0) };
        let flow = PowerFlowBook {
            islands: vec![IslandFlow { id: 0, demand_mw: 20.0, served_mw: 5.0, ..Default::default() }],
            ..Default::default()
        };
        let view = HookupView { plants: vec![at(1, 0.0), at(2, 800.0)], tied_plants: vec![1, 2], ..Default::default() };
        let coal = runtime(PowerPlantType::Coal, OperationalStatus::Operational, 5.0);
        let solar = runtime(PowerPlantType::Solar, OperationalStatus::Standby, 0.0);
        let own = [(1, Some(&coal)), (2, Some(&solar))];
        let islands = [(1, 0)].into_iter().collect();
        let line = |hauling| extra_plant_line(&view, &flow, &islands, 0, &own, hauling);
        assert_eq!(line(true), Starter::OnItsWay);
        assert_eq!(line(false), Starter::Build, "a cut line does not stop new supply");
    }

    #[test]
    fn grid_keeping_only_touches_own_nodes_and_links() {
        use crate::infrastructure::utility::graph::UtilityGraphEdge;
        use crate::infrastructure::VoltageClass;
        let mut graph = UtilityGraph::default();
        for (from, to, link_id, owner_slot) in [(1, 2, 10, 0), (3, 4, 20, 1)] {
            graph.power_edges.push(UtilityGraphEdge {
                from,
                to,
                link_id,
                throughput: 1.0,
                voltage: VoltageClass::Medium,
                owner_slot,
            });
        }
        assert!(node_owned_by(&graph, 4, 1));
        assert!(!node_owned_by(&graph, 2, 1), "the player's yard is not the AI's to repair");
        assert!(link_owned_by(&graph, 20, 1));
        assert!(!link_owned_by(&graph, 10, 1), "the player's switch is not the AI's to reclose");
    }

    #[test]
    fn short_island_uses_served_share_and_owner_edges() {
        use crate::infrastructure::utility::graph::UtilityGraphEdge;
        use crate::infrastructure::VoltageClass;
        let mut flow = PowerFlowBook::default();
        flow.islands.push(IslandFlow {
            id: 0,
            demand_mw: 10.0,
            served_mw: 5.0,
            ..Default::default()
        });
        flow.island_of_node.insert(10, 0);
        flow.island_of_node.insert(11, 0);
        let mut graph = UtilityGraph::default();
        graph.power_edges.push(UtilityGraphEdge {
            from: 10,
            to: 11,
            link_id: 1,
            throughput: 1.0,
            voltage: VoltageClass::Medium,
            owner_slot: 1,
        });
        assert_eq!(short_island(&flow, &graph, 1), Some((0, 5.0)));
        assert_eq!(short_island(&flow, &graph, 0), None);
        flow.islands[0].served_mw = 9.0;
        assert_eq!(short_island(&flow, &graph, 1), None);
    }
}
