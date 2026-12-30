//! Fire against equipment: every unit has its own temperature.
//!
//! A unit warms by the share of it that stands in flames, by flames close by and by hot ground, and cools
//! once they are gone. A full tank warms slowly, an empty one fast. Hot steel loses strength, the
//! sooner the more volatile the contents are, and worn units go first. Only then does a unit lose
//! health, through [`StudioEquipmentRequestQueue`] like any other damage. A tank whose shell gives
//! way tears open, and its contents spill by the same path as after a hit.
//!
//! [`warm_equipment_system`] is the sole writer of [`EquipmentHeatBook`]. The fire overlay saves the
//! book, so a loaded game goes on with steel as hot as it was.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::building_definitions::BuildingDefinitionRegistry;
use super::studio_equipment_blast::site_unit_rects;
use super::studio_equipment_parts::{ComponentRole, EquipmentComponentsTable, PieceComponents};
use super::studio_equipment_state::{
    EquipmentHitMark, StudioEquipmentRequest, StudioEquipmentRequestKind, StudioEquipmentRequestQueue,
    StudioEquipmentState,
};
use crate::economy::resource_flow::{slot_feeds_fire, CompartmentId, PlantContentsBook};
use crate::strategic::{ConstructionSite, PlannedSite};
use crate::systems::fire::contents_spill::{ContentsSpill, ContentsSpillBook, SpillFuel, AMBIENT_C};
use crate::systems::fire::ember_physics::hash01;
use crate::systems::fire::entity_exposure::{build_heat_index, sample_heat_at_tile, tile_center_world_m, xz_to_world_tile};
use crate::systems::fire::fire_department::FireHoses;
use crate::systems::fire::types::ChunkFireOverlay;
use crate::systems::sim_control::FixedSimSteps;
use crate::systems::weather::ChunkWeather;
use crate::terrain::generation::{Chunk, ChunkCellMatrix};

/// Flame temperature of a pool fire (degrees C).
const FLAME_C: f32 = 1000.0;
/// Seconds an empty unit takes to get most of the way to the temperature around it.
const WARM_SECS: f32 = 22.0;
/// How much longer a full tank takes to warm than an empty one, as a share.
const FULL_TANK_SLOWDOWN: f32 = 1.2;
const COOL_SECS: f32 = 60.0;
/// Heated ground counts for this much of standing in the flames.
const GROUND_SHARE: f32 = 0.28;
/// Flames beside a unit heat it with this share of standing in them, less with distance.
const RADIANT_SHARE: f32 = 0.8;
const RADIANT_REACH_M: f32 = 14.0;
/// Steel starts to give way here when the contents are not volatile.
const STEEL_WEAK_C: f32 = 450.0;
/// Health permille lost per second at [`STEEL_WEAK_C`] doubled.
const WEAR_PER_SEC: f32 = 40.0;

/// A film of water keeps the rest of the flames' heat off.
const WET_SHARE: f32 = 0.35;
/// Seconds one stream takes to bring a shell most of the way down.
const SPRAY_COOLS_SECS: f32 = 14.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HotUnit {
    pub piece_id: String,
    /// Middle and half size on the ground (m).
    pub centre_m: Vec2,
    pub half_m: Vec2,
    pub temp_c: f32,
    /// Share of full flames the unit takes, 0..1.
    pub exposure: f32,
    /// The shell loses strength above this.
    pub weak_from_c: f32,
}

/// Units warmer than their surroundings, by site id and instance.
#[derive(Resource, Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EquipmentHeatBook {
    pub units: BTreeMap<(u64, String), HotUnit>,
}

/// How much of full flames a rectangle takes, 0..1: all of it where it stands in burning liquid,
/// part of it from flames close by.
fn flame_exposure(lo: Vec2, hi: Vec2, spills: &[ContentsSpill]) -> f32 {
    const SIDE: u32 = 4;
    let burning: Vec<(Vec2, f32, f32)> = spills
        .iter()
        .filter(|s| !s.suppressed && s.fire_secs > 0.0)
        .flat_map(|s| {
            let (origin, radiant) = (tile_center_world_m(s.tile), s.fuel.law().radiant);
            s.patches().into_iter().filter(|p| p.lit > 0.0).map(move |p| (origin + p.offset_m, p.radius_m * p.lit.sqrt(), radiant))
        })
        .collect();
    let at_point = |point: Vec2| {
        burning.iter().fold(0.0f32, |most, &(centre, radius, radiant)| {
            let gap = point.distance(centre) - radius;
            // Big fires have tall flames and are felt farther away.
            let reach = (radius * 1.5).min(RADIANT_REACH_M);
            let here = if gap <= 0.0 { 1.0 } else { RADIANT_SHARE * radiant * (1.0 - gap / reach.max(0.1)).max(0.0) };
            most.max(here)
        })
    };
    let total: f32 = (0..SIDE * SIDE)
        .map(|k| at_point(lo + (hi - lo) * (Vec2::new((k % SIDE) as f32 + 0.5, (k / SIDE) as f32 + 0.5) / SIDE as f32)))
        .sum();
    (total / (SIDE * SIDE) as f32).min(1.0)
}

/// Temperature after `dt` seconds with `exposure` (0..1) of full flames and a tank `fill` full.
#[must_use]
pub fn warmed(temp_c: f32, exposure: f32, fill: f32, dt: f32) -> f32 {
    let around = AMBIENT_C + (FLAME_C - AMBIENT_C) * exposure.clamp(0.0, 1.0).sqrt();
    let slow = 1.0 + FULL_TANK_SLOWDOWN * fill.clamp(0.0, 1.0);
    let secs = if around > temp_c { WARM_SECS * slow } else { COOL_SECS };
    around + (temp_c - around) * (-dt / secs).exp()
}

/// Temperature after `jets` streams of water ran over the shell for `dt` seconds.
#[must_use]
pub fn sprayed(temp_c: f32, jets: usize, dt: f32) -> f32 {
    AMBIENT_C + (temp_c - AMBIENT_C) * (-dt * jets as f32 / SPRAY_COOLS_SECS).exp()
}

/// Where the shell starts to give way: vapour pressure of volatile contents bursts it sooner.
#[must_use]
pub fn weak_from_c(contents: Option<SpillFuel>) -> f32 {
    contents.map_or(STEEL_WEAK_C, |f| STEEL_WEAK_C - (60.0 - f.law().flash_point_c).clamp(0.0, 110.0))
}

/// Health permille lost per second.
#[must_use]
pub fn wear_per_sec(temp_c: f32, weak_from_c: f32, health: u16) -> f32 {
    let over = ((temp_c - weak_from_c) / STEEL_WEAK_C).clamp(0.0, 1.2);
    // What is already torn and buckled carries less.
    over * WEAR_PER_SEC * (1.0 + 0.8 * (1.0 - f32::from(health) / 1000.0))
}

type HeatChunks<'w, 's> = Query<
    'w,
    's,
    (&'static Chunk, &'static ChunkCellMatrix, &'static ChunkFireOverlay, Option<&'static ChunkWeather>),
>;

/// Sole writer of [`EquipmentHeatBook`].
pub fn warm_equipment_system(
    steps: FixedSimSteps,
    registry: Res<BuildingDefinitionRegistry>,
    chunks: HeatChunks,
    spills: Option<Res<ContentsSpillBook>>,
    contents: Option<Res<PlantContentsBook>>,
    sites: Query<
        (&ConstructionSite, &PlannedSite, Option<&crate::construction::SiteEquipmentAdditions>),
        With<StudioEquipmentState>,
    >,
    hoses: Option<Res<FireHoses>>,
    mut book: ResMut<EquipmentHeatBook>,
) {
    let Some((_, dt)) = steps.whole_steps() else { return };
    let any_heat = chunks.iter().any(|(_, _, o, _)| o.heat.iter().any(|h| *h > 0.05));
    if !any_heat && book.units.is_empty() {
        return;
    }
    let index = build_heat_index(chunks.iter());
    let spills = spills.as_deref().map_or(&[][..], |b| b.spills.as_slice());
    let mut next = BTreeMap::new();
    let mut standing = BTreeSet::new();
    for (site, planned, added) in &sites {
        standing.insert(site.site_id);
        for (id, piece_id, lo, hi) in site_unit_rects(planned, &registry, registry.equipment_specs(), added) {
            let centre = (lo + hi) * 0.5;
            let ground = sample_heat_at_tile(&index, xz_to_world_tile(centre)).0;
            let key = (site.site_id, id);
            let before = book.units.get(&key).map_or(AMBIENT_C, |u| u.temp_c);
            if ground < 0.05 && before <= AMBIENT_C + 1.0 {
                continue;
            }
            let jets = hoses.as_deref().map_or(0, |h| h.on_rect(lo, hi, 2.0));
            let wet = if jets > 0 { WET_SHARE } else { 1.0 };
            let exposure = flame_exposure(lo, hi, spills) * wet;
            let held = contents.as_deref().and_then(|c| {
                let slot = c.slot_of_tank(site.site_id, &key.1, &piece_id)?;
                let balance = c.slots.get(&(site.site_id, slot.clone()))?;
                let amount = *balance.compartments.get(&CompartmentId(key.1.clone()))?;
                (amount > 0.0).then(|| (slot, amount / (amount + 50.0)))
            });
            let fill = held.as_ref().map_or(0.0, |(_, fill)| *fill);
            let fuel = held.filter(|(slot, _)| slot_feeds_fire(slot)).map(|(slot, _)| SpillFuel::from_slot(&slot));
            let temp_c = sprayed(warmed(before, exposure.max(ground * GROUND_SHARE * wet), fill, dt), jets, dt);
            next.insert(
                key,
                HotUnit { piece_id, centre_m: centre, half_m: (hi - lo) * 0.5, temp_c, exposure, weak_from_c: weak_from_c(fuel) },
            );
        }
    }
    // A load brings the temperatures back before the sites. What stays gone cools off the book.
    for (key, unit) in book.units.iter().filter(|((site, _), _)| !standing.contains(site)) {
        let temp_c = warmed(unit.temp_c, 0.0, 0.0, dt);
        if temp_c > AMBIENT_C + 1.0 {
            next.insert(key.clone(), HotUnit { temp_c, exposure: 0.0, ..unit.clone() });
        }
    }
    book.units = next;
}

/// What a player should know: units hot enough to fail, hottest first.
#[must_use]
pub fn hot_units_line(book: &EquipmentHeatBook, site: u64) -> Option<String> {
    let mut hot: Vec<(&str, &HotUnit)> = book
        .units
        .iter()
        .filter(|((owner, _), unit)| *owner == site && unit.temp_c > unit.weak_from_c * 0.6)
        .map(|((_, id), unit)| (id.as_str(), unit))
        .collect();
    hot.sort_by(|a, b| b.1.temp_c.total_cmp(&a.1.temp_c));
    let (id, unit) = hot.first()?;
    let state = if unit.temp_c > unit.weak_from_c { "failing" } else { "heating" };
    let more = if hot.len() > 1 { format!(", {} more hot", hot.len() - 1) } else { String::new() };
    let step = |c: f32| (c / 10.0).round() * 10.0;
    Some(format!("{id} {state} at {:.0} \u{b0}C, weakens from {:.0} \u{b0}C{more}", step(unit.temp_c), step(unit.weak_from_c)))
}

/// Splits a whole-unit loss over the unit's parts; the shell takes it in full.
fn requests_for(site: Entity, id: &str, amount: u16, rules: Option<&PieceComponents>) -> Vec<StudioEquipmentRequest> {
    let request = |kind| StudioEquipmentRequest { site, instance_id: id.to_owned(), kind, mark: None };
    let Some(rules) = rules else {
        return vec![request(StudioEquipmentRequestKind::Damage(amount))];
    };
    rules
        .components
        .iter()
        .map(|rule| {
            let hardness = if rule.role == ComponentRole::Body { 1.0 } else { rule.toughness.max(0.5) };
            let amount = (f32::from(amount) / hardness).round().max(1.0) as u16;
            request(StudioEquipmentRequestKind::DamageComponent { component: rule.label().to_owned(), amount })
        })
        .collect()
}

/// The tear in a shell that gives way: somewhere on it, never the same twice.
fn rupture(unit: &HotUnit, seed: u32) -> EquipmentHitMark {
    let side = unit.half_m.min_element() * 2.0;
    EquipmentHitMark {
        x_m: side * (0.1 + 0.8 * hash01(seed, 1)),
        y_m: side * (0.1 + 0.8 * hash01(seed, 2)),
        radius_m: side * (0.3 + 0.3 * hash01(seed, 3)),
        strength: 1000,
        blast: EquipmentHitMark::HEAT_TEAR | u64::from(seed),
        component: ComponentRole::Body.name().to_owned(),
    }
}

/// Hot units lose health. Writes requests only.
pub fn enqueue_equipment_fire_damage_system(
    steps: FixedSimSteps,
    book: Res<EquipmentHeatBook>,
    table: Option<Res<EquipmentComponentsTable>>,
    sites: Query<(Entity, &ConstructionSite, &StudioEquipmentState)>,
    mut queue: ResMut<StudioEquipmentRequestQueue>,
) {
    let Some((step, dt)) = steps.whole_steps() else { return };
    if book.units.is_empty() {
        return;
    }
    let by_id: BTreeMap<u64, _> = sites.iter().map(|(entity, site, state)| (site.site_id, (entity, state))).collect();
    for ((site, id), unit) in &book.units {
        let Some(&(entity, state)) = by_id.get(site) else { continue };
        let Some(health) = state.health(id).filter(|h| *h > 0) else { continue };
        let seed = id.bytes().fold(unit.centre_m.x.to_bits(), |h, b| h.wrapping_mul(16_777_619) ^ u32::from(b));
        // Every unit has its own strength, and the wind-blown flames lick it unevenly.
        let luck = (0.7 + 0.6 * hash01(seed, 9)) * (0.5 + hash01(seed, 100 + (step / 4) as u32));
        let loss = wear_per_sec(unit.temp_c, unit.weak_from_c, health) * luck * dt;
        let amount = (loss + hash01(seed, 7_000 + step as u32)) as u16;
        if amount == 0 {
            continue;
        }
        let rules = table.as_deref().and_then(|t| t.piece(&unit.piece_id));
        let mut requests = requests_for(entity, id, amount, rules);
        let shell = state.component_health(id, ComponentRole::Body.name()).unwrap_or(health);
        let lost_below = table.as_deref().map_or(250, |t| t.lost_below);
        if shell >= lost_below && shell.saturating_sub(amount) < lost_below {
            let mark = rupture(unit, seed ^ step as u32);
            if let Some(first) = requests.iter_mut().find(|r| match &r.kind {
                StudioEquipmentRequestKind::DamageComponent { component, .. } => *component == mark.component,
                _ => true,
            }) {
                first.mark = Some(mark);
            }
        }
        for request in requests {
            queue.push(request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::studio_equipment_state::{apply_studio_equipment_requests_system, StudioEquipmentInstance};
    use crate::economy::resource_flow::IncidentId;
    use crate::systems::sim_control::SimStepClock;

    /// Seconds until the shell of a new unit gives way at a constant exposure.
    fn secs_to_fail(exposure: f32, fill: f32, fuel: Option<SpillFuel>) -> u32 {
        let (mut temp, mut health) = (AMBIENT_C, 1000.0f32);
        for s in 1..2000 {
            temp = warmed(temp, exposure, fill, 1.0);
            health -= wear_per_sec(temp, weak_from_c(fuel), health as u16);
            if health < 250.0 {
                return s;
            }
        }
        u32::MAX
    }

    #[test]
    fn units_fail_by_exposure_fill_and_contents() {
        let empty = secs_to_fail(1.0, 0.0, None);
        assert!((25..90).contains(&empty), "time to see it coming: {empty}");
        assert!(secs_to_fail(0.4, 0.0, None) > empty, "less of it in the flames");
        assert!(secs_to_fail(1.0, 1.0, Some(SpillFuel::Diesel)) > empty, "a full tank warms slowly");
        assert!(secs_to_fail(1.0, 0.5, Some(SpillFuel::Gasoline)) < secs_to_fail(1.0, 0.5, Some(SpillFuel::Diesel)));
        assert_eq!(secs_to_fail(0.1, 0.0, None), u32::MAX, "warm ground alone breaks nothing");
    }

    #[test]
    fn the_hottest_unit_is_named_before_it_fails() {
        let (site, other) = (1, 2);
        let unit = |temp_c| HotUnit {
            piece_id: "p".into(), centre_m: Vec2::ZERO, half_m: Vec2::ONE, temp_c, exposure: 0.5, weak_from_c: STEEL_WEAK_C,
        };
        let mut book = EquipmentHeatBook::default();
        book.units.insert((site, "cool".into()), unit(100.0));
        assert_eq!(hot_units_line(&book, site), None);
        book.units.insert((site, "warm".into()), unit(301.0));
        book.units.insert((site, "tank".into()), unit(398.0));
        assert_eq!(hot_units_line(&book, site).unwrap(), "tank heating at 400 \u{b0}C, weakens from 450 \u{b0}C, 1 more hot");
        assert_eq!(hot_units_line(&book, other), None);
    }

    #[test]
    fn water_saves_a_full_tank_that_stands_in_flames() {
        let mut temp = 300.0;
        for _ in 0..600 {
            temp = sprayed(warmed(temp, WET_SHARE, 0.8, 1.0), 1, 1.0);
        }
        assert!(temp < weak_from_c(Some(SpillFuel::Gasoline)), "{temp}");
        assert!(warmed(300.0, 1.0, 0.8, 600.0) > 900.0);
    }

    #[test]
    fn a_unit_cools_when_the_flames_are_gone() {
        let hot = warmed(700.0, 0.0, 0.0, 30.0);
        assert!(hot < 700.0 && hot > 300.0);
        assert!(warmed(700.0, 0.0, 0.0, 1000.0) < AMBIENT_C + 1.0);
    }

    #[test]
    fn a_loaded_unit_stays_hot_until_its_site_stands_and_a_lost_site_cools_away() {
        let mut app = App::new();
        app.init_resource::<BuildingDefinitionRegistry>()
            .init_resource::<EquipmentHeatBook>()
            .insert_resource(SimStepClock { due: 1, steps: 1, ..default() })
            .add_systems(Update, warm_equipment_system);
        let unit = HotUnit {
            piece_id: "p".into(), centre_m: Vec2::ZERO, half_m: Vec2::ONE, temp_c: 600.0, exposure: 1.0, weak_from_c: STEEL_WEAK_C,
        };
        app.world_mut().resource_mut::<EquipmentHeatBook>().units.insert((9, "tank".into()), unit);
        app.update();
        let kept = app.world().resource::<EquipmentHeatBook>().units[&(9, "tank".to_owned())].temp_c;
        assert!((580.0..600.0).contains(&kept), "{kept}");
        for _ in 0..600 {
            app.world_mut().resource_mut::<SimStepClock>().steps += 1;
            app.update();
        }
        assert!(app.world().resource::<EquipmentHeatBook>().units.is_empty());
    }

    #[test]
    fn only_the_part_in_burning_liquid_counts() {
        let id = IncidentId { owner: 1, instance_generation: 1, sequence: 1 };
        let mut pool = ContentsSpill::new(id, 1, IVec2::ZERO, SpillFuel::Gasoline, 200.0);
        let at = tile_center_world_m(IVec2::ZERO);
        assert_eq!(flame_exposure(at - 2.0, at + 2.0, &[pool.clone()]), 0.0, "not alight yet");
        (pool.age_secs, pool.fire_secs) = (30.0, 30.0);
        assert_eq!(flame_exposure(at - 2.0, at + 2.0, &[pool.clone()]), 1.0);
        let r = pool.pool_radius_m();
        let edge = flame_exposure(at + Vec2::new(-r - 10.0, -5.0), at + Vec2::new(-r + 10.0, 5.0), &[pool.clone()]);
        assert!(edge > 0.0 && edge < 1.0, "{edge}");
        let beside = |gap: f32| flame_exposure(at + Vec2::new(r + gap, -4.0), at + Vec2::new(r + gap + 8.0, 4.0), &[pool.clone()]);
        assert!(beside(1.0) > beside(5.0) && beside(5.0) > 0.0);
        assert_eq!(beside(40.0), 0.0);
    }

    #[test]
    fn two_units_in_the_same_fire_wear_differently_and_tear_once() {
        let row = |id: &str| StudioEquipmentInstance { instance_id: id.into(), piece_id: "p".into(), x: 0, y: 0, turn: 0 };
        let mut app = App::new();
        app.init_resource::<StudioEquipmentRequestQueue>()
            .init_resource::<EquipmentHeatBook>()
            .insert_resource(SimStepClock { due: 1, steps: 1, ..default() })
            .add_systems(Update, (enqueue_equipment_fire_damage_system, apply_studio_equipment_requests_system).chain());
        let built = ConstructionSite {
            site_id: 9,
            owner: Entity::PLACEHOLDER,
            archetype: crate::strategic::SiteArchetype::Factory,
            phase: crate::strategic::SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        };
        let site = app.world_mut().spawn((built, StudioEquipmentState::new(&[row("a"), row("b")]))).id();
        for id in ["a", "b"] {
            let unit = HotUnit {
                piece_id: "p".into(), centre_m: Vec2::ZERO, half_m: Vec2::splat(6.0),
                temp_c: 800.0, exposure: 1.0, weak_from_c: STEEL_WEAK_C,
            };
            app.world_mut().resource_mut::<EquipmentHeatBook>().units.insert((9, id.into()), unit);
        }
        let step = |app: &mut App, n: u32| {
            for _ in 0..n {
                app.world_mut().resource_mut::<SimStepClock>().steps += 1;
                app.update();
            }
        };
        step(&mut app, 20);
        let state = app.world().get::<StudioEquipmentState>(site).unwrap();
        assert!(state.health("a").unwrap() < 1000 && state.health("a") != state.health("b"));
        step(&mut app, 300);
        let state = app.world().get::<StudioEquipmentState>(site).unwrap();
        for id in ["a", "b"] {
            assert_eq!((state.health(id), state.marks(id).len()), (Some(0), 1));
            assert!(state.marks(id)[0].torn_by_heat());
        }
        assert_ne!(state.marks("a")[0].x_m, state.marks("b")[0].x_m);
    }
}
