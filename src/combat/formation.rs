//! **Formations** (PLAN-FRONT-COMBAT-v1 FC-5): military units that occupy a tile and project presence
//! through the existing `Zone` component (control; artillery also fire), so the control relaxation and
//! the zone pass remain the only writers of the overlay. No second control grid, no third threat writer.
//!
//! Systems here (in order, before the relaxation): clock -> supply -> (resolve, see `resolve.rs`) ->
//! advance -> zone sync. The deployment executor in `orders.rs` is the sole writer of posture/target
//! from orders; `resolve.rs` is the sole writer of strength/morale and break/rally postures.

use std::collections::HashMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::balance::{FrontBalance, UnitKind};
use super::drone_missions::DronePackage;
use super::formation_parts::{FormationCondition, SavedCondition};
use super::formation_members::{spawn_formation_members, FormationMember, FormationOverwatchClock};
use super::missile_supply::MissilePackage;
use super::supply::FrontSupplyCoverage;
use super::theater::TheaterBook;
use crate::strategic::{ChunkStrategicOverlay, Zone, ZoneKind, MAX_STRATEGIC_FACTION_SLOTS};
use crate::systems::sim_control::SimTimeMicros;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Posture {
    #[default]
    Hold,
    /// Relocating; fires at reduced weight (defensive multiplier).
    Move,
    /// Pressing an enemy position; no fortification cover.
    Attack,
    /// Broken: falls back and stays out of orders until it rallies.
    Retreat,
}

#[derive(Component, Clone, Debug, PartialEq)]
pub struct Formation {
    pub faction_slot: u8,
    pub kind: UnitKind,
    pub refitted: bool,
    /// Fraction of table-of-equipment strength left (0..1).
    pub strength: f32,
    pub morale: f32,
    pub supply: f32,
    pub posture: Posture,
    pub tile: IVec2,
    pub target: Option<IVec2>,
    /// In contact this combat step (set by the resolver).
    pub engaged: bool,
    /// Tile of the enemy fired at this combat step (set by the resolver); `None` when not firing.
    /// `target` is where the formation is going, this is where its guns point.
    pub aim: Option<IVec2>,
    /// Fractional progress toward the next tile.
    pub move_progress: f32,
    /// Ordered to dig in (Fortify): it entrenches while holding still out of contact.
    pub fortify: bool,
    /// Field works finished (0..1); gives trench cover scaled by this. Lost when the formation moves.
    pub dug_in: f32,
}

pub const REFIT: &str = "vehicle.refit";

#[derive(Default, Resource)]
pub struct RefitOrders(pub Vec<(u8, Entity)>);

pub(super) fn apply_refits(
    clock: Res<CombatClock>,
    mut orders: ResMut<RefitOrders>,
    research: Option<Res<crate::research::ResearchCapabilityBook>>,
    mut units: Query<&mut Formation>,
) {
    if clock.dt_s <= 0. { return; }
    for (slot, entity) in orders.0.drain(..) {
        let Ok(mut f) = units.get_mut(entity) else { continue };
        if f.faction_slot == slot && f.can_refit() && research.as_ref().is_some_and(|b| b.unlocked_for(slot, REFIT)) {
            f.refitted = true;
        }
    }
}

impl Formation {
    pub fn can_refit(&self) -> bool {
        self.kind != UnitKind::Infantry && !self.refitted && self.strength > 0. &&
            !self.engaged && self.target.is_none()
    }

    #[must_use]
    pub fn new(faction_slot: u8, kind: UnitKind, tile: IVec2) -> Self {
        Self {
            faction_slot,
            kind,
            refitted: false,
            strength: 1.0,
            morale: 1.0,
            supply: 1.0,
            posture: Posture::Hold,
            tile,
            target: None,
            engaged: false,
            aim: None,
            move_progress: 0.0,
            fortify: false,
            dug_in: 0.0,
        }
    }
}

/// Identity of a formation that outlives its entity: the same in a save and after loading it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FormationId(pub u64);

/// Hands out [`FormationId`]s and remembers whether a save decided which formations exist.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct FormationRoster {
    /// Next free id. Saved, so the id of a lost formation is never given to another one.
    next_id: u64,
    /// The formations came from a save, so a faction without any has lost them all.
    from_save: bool,
    /// Counts new worlds, so each one gets its own start force.
    world: u32,
}

impl FormationRoster {
    /// Another world is played now: what a save said about formations no longer holds.
    fn begin_new_world(&mut self) {
        self.from_save = false;
        self.world = self.world.wrapping_add(1);
    }

    #[must_use]
    pub fn world(&self) -> u32 {
        self.world
    }

    fn allocate(&mut self) -> FormationId {
        let id = FormationId(self.next_id);
        self.next_id += 1;
        id
    }

    #[must_use]
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    #[must_use]
    pub fn from_save(&self) -> bool {
        self.from_save
    }
}

/// What a save keeps of one formation. Per-step values (`engaged`, `aim`) are left out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedFormation {
    pub id: FormationId,
    pub faction_slot: u8,
    pub kind: UnitKind,
    #[serde(default)]
    pub refitted: bool,
    pub strength: f32,
    pub morale: f32,
    pub supply: f32,
    pub posture: Posture,
    pub tile: [i32; 2],
    pub target: Option<[i32; 2]>,
    pub move_progress: f32,
    pub fortify: bool,
    pub dug_in: f32,
    pub condition: SavedCondition,
    pub drones: Option<DronePackage>,
    pub missiles: Option<MissilePackage>,
}

impl SavedFormation {
    #[must_use]
    pub fn of(
        id: FormationId,
        f: &Formation,
        condition: &FormationCondition,
        drones: Option<&DronePackage>,
        missiles: Option<&MissilePackage>,
    ) -> Self {
        Self {
            id,
            faction_slot: f.faction_slot,
            kind: f.kind,
            refitted: f.refitted,
            strength: f.strength,
            morale: f.morale,
            supply: f.supply,
            posture: f.posture,
            tile: f.tile.to_array(),
            target: f.target.map(|t| t.to_array()),
            move_progress: f.move_progress,
            fortify: f.fortify,
            dug_in: f.dug_in,
            condition: condition.to_saved(),
            drones: drones.cloned(),
            missiles: missiles.cloned(),
        }
    }

    fn formation(&self) -> Formation {
        Formation {
            refitted: self.refitted,
            strength: self.strength,
            morale: self.morale,
            supply: self.supply,
            posture: self.posture,
            target: self.target.map(IVec2::from),
            move_progress: self.move_progress,
            fortify: self.fortify,
            dug_in: self.dug_in,
            ..Formation::new(self.faction_slot, self.kind, self.tile.into())
        }
    }
}

/// Every formation of a save. An empty list means all were lost.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedFormations {
    pub next_id: u64,
    pub units: Vec<SavedFormation>,
}

/// What a play load, or a new world, means for the live formations.
#[derive(Clone, Debug, PartialEq)]
pub enum FormationLoad {
    Saved(SavedFormations),
    /// A save from before formations were kept: live ones stay and the start force still spawns.
    NotInSave,
    /// A new world replaced the one the live formations stood on: they go with it.
    NewWorld,
}

/// A play load or new world waiting for [`restore_saved_formations_system`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FormationLoadQueue(pub Option<FormationLoad>);

/// Artillery's `Zone{Fire}` child.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormationFireZone {
    pub owner: Entity,
}

/// Spawn a new formation with its control zone (and a fire zone for artillery) and a fresh
/// [`FormationId`].
pub fn spawn_formation(commands: &mut Commands, formation: Formation, balance: &FrontBalance) -> Entity {
    let mobile_aa = formation.kind == UnitKind::AirDefense;
    let e = spawn_formation_body(commands, formation, balance);
    // Only new units receive an initial load. Restore uses the saved package even at zero.
    commands.queue(move |world: &mut World| {
        if mobile_aa {
            let class = super::MissileClass::SamShort;
            let capacity = world.get_resource::<super::CapabilityToeRegistry>()
                .map_or_else(|| super::CapabilityToeRegistry::default().missile(class), |toe| toe.missile(class))
                .toe_count;
            let mut rack = MissilePackage::with_count(class, capacity);
            rack.mobile_aa = true;
            if let Ok(mut unit) = world.get_entity_mut(e) {
                unit.insert(rack);
            }
        }
        world.init_resource::<FormationRoster>();
        let id = world.resource_mut::<FormationRoster>().allocate();
        if let Ok(mut formation) = world.get_entity_mut(e) {
            formation.insert(id);
        }
    });
    e
}

/// Everything [`spawn_formation`] spawns except the id, which a restored formation brings along.
fn spawn_formation_body(commands: &mut Commands, formation: Formation, balance: &FrontBalance) -> Entity {
    let zone = control_zone(&formation, balance);
    let fire = formation.kind == UnitKind::Artillery;
    let tile = formation.tile;
    let slot = formation.faction_slot;
    let e = commands
        .spawn((formation.clone(), zone, FormationOverwatchClock::default(), FormationCondition::default()))
        .id();
    if fire {
        commands.spawn(FormationFireZone { owner: e }).insert(Zone {
            kind: ZoneKind::Fire,
            faction_slot: slot,
            center_tile: tile,
            radius_tiles: 0.0,
            intensity: 0.0,
        });
    }
    spawn_formation_members(commands, e, &formation);
    e
}

/// Replace all live formations with those of a loaded save, once per load. Their members and fire
/// zones go with them. Waits until the balance table is there.
pub fn restore_saved_formations_system(
    mut commands: Commands,
    mut queue: ResMut<FormationLoadQueue>,
    mut roster: ResMut<FormationRoster>,
    balance: Option<Res<FrontBalance>>,
    formations: Query<Entity, With<Formation>>,
    members: Query<Entity, With<FormationMember>>,
    fires: Query<Entity, With<FormationFireZone>>,
) {
    if queue.0.is_none() {
        return;
    }
    let Some(balance) = balance else { return };
    let saved = match queue.0.take() {
        Some(FormationLoad::Saved(saved)) => Some(saved),
        Some(FormationLoad::NewWorld) => None,
        Some(FormationLoad::NotInSave) => {
            roster.from_save = false;
            return;
        }
        None => return,
    };
    for e in formations.iter().chain(members.iter()).chain(fires.iter()) {
        commands.entity(e).despawn();
    }
    let Some(saved) = saved else {
        roster.begin_new_world();
        return;
    };
    let mut next_id = roster.next_id.max(saved.next_id);
    for unit in saved.units {
        next_id = next_id.max(unit.id.0.saturating_add(1));
        let e = spawn_formation_body(&mut commands, unit.formation(), &balance);
        commands.entity(e).insert((unit.id, FormationCondition::from_saved(&unit.condition)));
        if let Some(drones) = unit.drones {
            commands.entity(e).insert(drones);
        }
        if let Some(missiles) = unit.missiles {
            commands.entity(e).insert(missiles);
        }
    }
    roster.next_id = next_id;
    roster.from_save = true;
}

fn control_zone(f: &Formation, b: &FrontBalance) -> Zone {
    let r0 = b.metres_to_tiles(b.unit(f.kind).control_radius_m);
    Zone {
        kind: ZoneKind::Control,
        faction_slot: f.faction_slot,
        center_tile: f.tile,
        radius_tiles: (r0 * (0.5 + 0.5 * f.strength)).max(1.0),
        intensity: (f.strength * (0.5 + 0.5 * f.morale)).clamp(0.0, 1.0),
    }
}

/// Frame delta in sim seconds, plus the combat-step accumulator.
#[derive(Resource, Clone, Debug, Default)]
pub struct CombatClock {
    last_micros: Option<u64>,
    /// Sim seconds since the previous frame (0 when paused), capped so a jump cannot teleport units.
    pub dt_s: f32,
    pub(crate) resolve_acc_s: f32,
}

const MAX_FRAME_DT_S: f32 = 5.0;

pub fn advance_combat_clock_system(time: Option<Res<SimTimeMicros>>, mut clock: ResMut<CombatClock>) {
    let Some(time) = time else {
        clock.dt_s = 0.0;
        return;
    };
    clock.dt_s = match clock.last_micros {
        Some(prev) if time.0 >= prev => ((time.0 - prev) as f32 / 1_000_000.0).min(MAX_FRAME_DT_S),
        _ => 0.0,
    };
    clock.last_micros = Some(time.0);
    clock.resolve_acc_s += clock.dt_s;
}

/// Chunk lookup so per-tile reads do not scan every overlay.
pub struct OverlayIndex<'a> {
    by_chunk: HashMap<(i32, i32), &'a ChunkStrategicOverlay>,
}

impl<'a> OverlayIndex<'a> {
    pub fn new(overlays: impl Iterator<Item = &'a ChunkStrategicOverlay>) -> Self {
        Self { by_chunk: overlays.map(|o| ((o.chunk_coord.x, o.chunk_coord.y), o)).collect() }
    }

    /// `(overlay, cell index)` of a world tile.
    #[must_use]
    pub fn cell(&self, tile: IVec2) -> Option<(&'a ChunkStrategicOverlay, usize)> {
        // Chunk size is uniform per overlay but not known up front: probe by the overlays' own size.
        let any = self.by_chunk.values().next()?;
        let (w, h) = (any.size.x.max(1) as i32, any.size.y.max(1) as i32);
        let ov = self.by_chunk.get(&(tile.x.div_euclid(w), tile.y.div_euclid(h)))?;
        let (lx, ly) = (tile.x.rem_euclid(w) as usize, tile.y.rem_euclid(h) as usize);
        Some((*ov, ly * ov.size.x as usize + lx))
    }
}

/// Supply moves toward what the front's logistics feed delivers: up at `supply_recover_per_s`, down at
/// the burn rate (faster in contact). Feed = delivered stock coverage of the front supply point for the
/// theater side the formation stands in; elsewhere the overlay `logistics_strength` at its tile.
pub fn formation_supply_system(
    clock: Res<CombatClock>,
    balance: Res<FrontBalance>,
    coverage: Res<FrontSupplyCoverage>,
    theaters: Res<TheaterBook>,
    overlays: Query<&ChunkStrategicOverlay>,
    mut formations: Query<&mut Formation>,
) {
    if clock.dt_s <= 0.0 {
        return;
    }
    let idx = OverlayIndex::new(overlays.iter());
    let c = &balance.combat;
    for mut f in &mut formations {
        let slot = f.faction_slot;
        let feed = theaters
            .theaters
            .iter()
            .filter(|t| (t.pair.0 == slot || t.pair.1 == slot) && t.aor_contains(f.tile, theaters.depth_tiles))
            .find_map(|t| coverage.by_point.get(&(t.id, slot)).copied())
            .or_else(|| idx.cell(f.tile).map(|(ov, i)| ov.logistics_strength[i][(slot as usize).min(MAX_STRATEGIC_FACTION_SLOTS - 1)]))
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let burn = balance.combat.supply_burn_per_s * (1.0 + if f.engaged { c.engaged_burn_mult } else { 0.0 });
        let s = f.supply;
        f.supply = if s < feed {
            (s + c.supply_recover_per_s * clock.dt_s).min(feed)
        } else {
            (s - burn * clock.dt_s).max(feed)
        };
    }
}

/// Next tile toward `target`: the dominant axis first, the other axis when that tile is a wall in
/// the off-road field (RD-2); `None` when both are walls (the formation holds).
#[must_use]
pub fn next_formation_step(
    tile: IVec2,
    target: IVec2,
    field: Option<&crate::systems::navigation::offroad_speed::OffroadSpeedField>,
) -> Option<IVec2> {
    let d = target - tile;
    let x = (d.x != 0).then(|| tile + IVec2::new(d.x.signum(), 0));
    let y = (d.y != 0).then(|| tile + IVec2::new(0, d.y.signum()));
    let order = if d.x.abs() >= d.y.abs() { [x, y] } else { [y, x] };
    let open = |t: IVec2| field.is_none_or(|f| f.mul_at(t) > 0.0);
    order.into_iter().flatten().find(|t| open(*t))
}

/// Move formations along the tile grid toward their target (dominant axis first), slowed by overlay
/// mobility cost (weather, logistics) and the RD-2 off-road field (land, slope, water, rubble);
/// they step round a wall tile and hold when boxed in. Engaged non-retreating formations hold
/// their ground and fight. Broken vehicles set the pace through [`FormationCondition`].
pub fn advance_formations_system(
    clock: Res<CombatClock>,
    balance: Res<FrontBalance>,
    overlays: Query<&ChunkStrategicOverlay>,
    offroad: Option<Res<crate::systems::navigation::offroad_speed::OffroadSpeedField>>,
    mut formations: Query<(&mut Formation, Option<&FormationCondition>)>,
) {
    if clock.dt_s <= 0.0 {
        return;
    }
    let idx = OverlayIndex::new(overlays.iter());
    let field = offroad.as_deref().filter(|f| !f.is_empty());
    for (mut f, condition) in &mut formations {
        let Some(target) = f.target else { continue };
        if f.engaged && f.posture != Posture::Retreat {
            continue;
        }
        let mobility = idx.cell(f.tile).map_or(0.0, |(ov, i)| ov.mobility_cost[i]);
        let ground = field.map_or(1.0, |fl| {
            fl.mul_at(f.tile).max(crate::systems::navigation::offroad_speed::MIN_PASSABLE_MUL)
        });
        let speed_mul = if f.refitted { balance.vehicle_refit.motor.speed_mul } else { 1.0 };
        let tiles_per_s = balance.unit(f.kind).speed_mps * speed_mul / balance.tile_size_m().max(f32::EPSILON);
        let able = condition.map_or(1.0, |c| c.speed);
        f.move_progress += able * ground * tiles_per_s * clock.dt_s / (1.0 + balance.combat.mobility_slow_k * mobility);
        while f.move_progress >= 1.0 && f.tile != target {
            let Some(next) = next_formation_step(f.tile, target, field) else {
                f.move_progress = 0.0;
                break;
            };
            f.move_progress -= 1.0;
            f.tile = next;
            f.dug_in = 0.0;
        }
        if f.tile == target {
            f.target = None;
            f.move_progress = 0.0;
            if matches!(f.posture, Posture::Move | Posture::Attack) {
                f.posture = Posture::Hold;
            }
        }
    }
}

/// Entrench formations under a Fortify order: they dig while holding still out of contact, at
/// `trench effort / (personnel * strength)` sped up by `dig_in_rate_mult` (engineers faster).
pub fn dig_in_system(clock: Res<CombatClock>, balance: Res<FrontBalance>, mut formations: Query<&mut Formation>) {
    if clock.dt_s <= 0.0 {
        return;
    }
    let Some(trench) = balance.fortification(super::balance::FortKind::Trench) else { return };
    let effort_s = (trench.build_effort_person_hours * 3600.0).max(1.0);
    for mut f in &mut formations {
        if !f.fortify || f.posture != Posture::Hold || f.target.is_some() || f.engaged || f.dug_in >= 1.0 {
            continue;
        }
        let kind_mult = if f.kind == UnitKind::Engineer { balance.combat.engineer_dig_mult } else { 1.0 };
        let persons = balance.unit(f.kind).toe_personnel as f32 * f.strength;
        f.dug_in = (f.dug_in + clock.dt_s * persons * kind_mult * balance.combat.dig_in_rate_mult / effort_s).min(1.0);
    }
}

/// Mirror formation state into its `Zone`s (the zone pass / relaxation read these).
pub fn sync_formation_zones_system(
    mut commands: Commands,
    balance: Res<FrontBalance>,
    stations: Res<crate::systems::weather::WeatherPollingStations>,
    mut arty_dump: Option<ResMut<super::weather::ArtilleryWeatherDump>>,
    mut controls: Query<(&Formation, &mut Zone)>,
    mut fires: Query<(Entity, &FormationFireZone, &mut Zone), Without<Formation>>,
    formations: Query<&Formation>,
) {
    for (f, mut z) in &mut controls {
        let want = control_zone(f, &balance);
        if *z != want {
            *z = want;
        }
    }
    for (fire_entity, fz, mut z) in &mut fires {
        let Ok(f) = formations.get(fz.owner) else {
            // Owner died: its fire zone goes with it.
            if let Ok(mut e) = commands.get_entity(fire_entity) {
                e.despawn();
            }
            continue;
        };
        let profile = balance.unit(f.kind);
        let mut range_tiles =
            balance.metres_to_tiles(profile.range_m) * balance.combat.fire_zone_range_fraction;
        let mut center = f.tile;
        if stations.ready {
            let sample = stations.sample_at_tile(f.tile);
            let facing = f
                .target
                .map(|tgt| (tgt - f.tile).as_vec2())
                .unwrap_or(Vec2::X);
            // Flight time proxy: range / muzzle-ish speed (~400 m/s shell).
            let flight_s = (profile.range_m / 400.0).clamp(2.0, 30.0);
            let (offset, radius_mul) = super::weather::artillery_weather_stamp(
                &sample,
                facing,
                profile.wind_drift_coef,
                profile.max_wind_mps,
                balance.tile_size_m(),
                flight_s,
            );
            center += offset;
            range_tiles *= radius_mul;
            if let Some(dump) = arty_dump.as_mut() {
                dump.record(offset, radius_mul);
            }
        }
        z.center_tile = center;
        z.faction_slot = f.faction_slot;
        z.radius_tiles = range_tiles.max(1.0);
        // No ammunition, no fire.
        z.intensity = (f.strength * f.morale * f.supply).clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn refit_checks_research_ownership_pause_and_save() {
        use crate::research::ResearchCapabilityBook;
        let mut app = App::new();
        app.init_resource::<RefitOrders>().init_resource::<CombatClock>()
            .init_resource::<ResearchCapabilityBook>().add_systems(Update, apply_refits);
        let e = app.world_mut().spawn(Formation::new(0, UnitKind::Armor, IVec2::ZERO)).id();
        for (slot, dt, unlocked) in [(0, 1., false), (1, 1., true), (0, 0., true)] {
            if unlocked {
                app.world_mut().resource_mut::<ResearchCapabilityBook>().unlock_for(slot, REFIT);
            }
            app.world_mut().resource_mut::<CombatClock>().dt_s = dt;
            app.world_mut().resource_mut::<RefitOrders>().0.push((slot, e));
            app.update();
            assert!(!app.world().get::<Formation>(e).unwrap().refitted);
        }
        app.world_mut().resource_mut::<CombatClock>().dt_s = 1.;
        app.update();
        let f = app.world().get::<Formation>(e).unwrap();
        assert!(SavedFormation::of(FormationId(1), f, &FormationCondition::default(), None, None).formation().refitted);
    }

    use super::*;
    use crate::combat::{
        CombatPlugin, DeploymentKind, DeploymentOrder, DeploymentOrderQueue,
    };

    #[test]
    fn motor_figure_changes_travel_and_a_barrel_change_does_not() {
        let travel = |motor: f32, barrel: f32| {
            let mut app = App::new();
            let mut balance = FrontBalance::default();
            balance.vehicle_refit.motor.speed_mul = motor;
            balance.vehicle_refit.barrel.firepower_mul = barrel;
            app.insert_resource(balance)
                .init_resource::<CombatClock>()
                .add_systems(Update, advance_formations_system);
            app.world_mut().resource_mut::<CombatClock>().dt_s = 1.0;
            let mut formation = Formation::new(0, UnitKind::Armor, IVec2::ZERO);
            formation.refitted = true;
            formation.posture = Posture::Move;
            formation.target = Some(IVec2::new(40, 0));
            let entity = app.world_mut().spawn(formation).id();
            app.update();
            let moved = app.world().get::<Formation>(entity).unwrap();
            (moved.tile, moved.move_progress)
        };
        let today = travel(1.1, 1.1);
        assert_eq!(travel(1.1, 1.1), today);
        assert_ne!(travel(1.6, 1.1), today, "motor changes travel");
        assert_eq!(travel(1.1, 1.5), today, "barrel does not change travel");
    }
    use crate::strategic::{derive_frontline_from_control_system, FrontlineState, StrategicFieldPipeline};

    const W: u32 = 64;

    /// Headless world: one 64x1 overlay row, slot 0 owns x < 32, slot 1 owns x >= 32, full supply.
    fn world(supply: [f32; 2]) -> App {
        let mut app = App::new();
        app.init_resource::<FrontlineState>()
            .insert_resource(SimTimeMicros(0))
            // Front / theater cadence counts sim ticks (one per test second here).
            .insert_resource(crate::systems::sim_control::SimTick(0))
            // Fronts need a declared war: an empty relation book is peace (no 0-vs-1 fallback).
            .insert_resource({
                use crate::strategic::{EngagementPosture, FactionRelationBook};
                let mut book = FactionRelationBook::empty();
                book.set_posture(0, 1, EngagementPosture::TotalWar);
                book.set_posture(1, 0, EngagementPosture::TotalWar);
                book
            })
            // Resources/messages other plugins own; Bevy 0.20 panics on failed param validation.
            .init_resource::<crate::audio::AudioOneShotQueue>()
            .init_resource::<crate::construction::BlastCraterBook>()
            .init_resource::<crate::systems::weather::WeatherPollSiteBook>()
            .init_resource::<crate::systems::weather::WeatherPollingStations>()
            .init_resource::<crate::systems::weather::AirOpsTuning>()
            .init_resource::<crate::research::ResearchCapabilityBook>()
            .add_message::<crate::economy::logistics::orders::LogisticsOrderRequest>()
            .add_plugins(CombatPlugin)
            // Production runs orders -> resolve/move -> control relaxation -> zone projection
            // -> frontline -> theaters. This headless fixture has no zone projection system,
            // so preserve the same dependency directly, rather than racing the theater writer
            // against orders at the next front-derivation tick.
            .add_systems(Update, derive_frontline_from_control_system
                .after(crate::combat::control_relaxation_system)
                .in_set(StrategicFieldPipeline::ZoneAndReadModel));
        let mut ov = ChunkStrategicOverlay::new(IVec2::ZERO, UVec2::new(W, 1));
        for x in 0..W as usize {
            ov.faction_control[x][usize::from(x >= 32)] = 0.8;
            ov.logistics_strength[x][0] = supply[0];
            ov.logistics_strength[x][1] = supply[1];
        }
        app.world_mut().spawn(ov);
        app
    }

    fn tick(app: &mut App, secs: u32) {
        for _ in 0..secs {
            app.world_mut().resource_mut::<SimTimeMicros>().0 += 1_000_000;
            app.world_mut().resource_mut::<crate::systems::sim_control::SimTick>().0 += 1;
            app.update();
        }
    }

    fn spawn(app: &mut App, f: Formation) -> Entity {
        let b = app.world().resource::<FrontBalance>().clone();
        let mut cmds = app.world_mut().commands();
        let e = spawn_formation(&mut cmds, f, &b);
        app.world_mut().flush();
        e
    }

    fn owner_at(app: &mut App, x: usize) -> Option<usize> {
        let mut q = app.world_mut().query::<&ChunkStrategicOverlay>();
        let ov = q.single(app.world()).unwrap();
        let c = &ov.faction_control[x];
        (c[0].max(c[1]) >= 0.25).then(|| usize::from(c[1] > c[0]))
    }

    #[test]
    fn a_play_load_leaves_no_credits_missions_or_orders_of_the_old_world() {
        use crate::combat::{MissionBook, PersonnelRestockBook};
        let mut app = world([1.0, 1.0]);
        let e = spawn(&mut app, Formation::new(0, UnitKind::Infantry, IVec2::new(5, 0)));
        app.init_resource::<crate::io::save::PlayHydrateResetRequested>();
        app.world_mut().resource_mut::<PersonnelRestockBook>().by_side.insert(0, 40);
        app.world_mut().resource_mut::<MissionBook>().supply_share.insert((0, 1), 0.5);
        app.update();
        assert_eq!(app.world().resource::<PersonnelRestockBook>().by_side.get(&0), Some(&40), "kept without a load");
        let order = DeploymentOrder { formation: e, kind: DeploymentKind::Move(IVec2::new(9, 0)), issued_by: 0, priority: 0 };
        app.world_mut().resource_mut::<DeploymentOrderQueue>().enqueue(order).unwrap();
        app.world_mut().resource_mut::<crate::io::save::PlayHydrateResetRequested>().0 = true;
        app.update();
        assert!(app.world().resource::<PersonnelRestockBook>().by_side.is_empty());
        assert!(app.world().resource::<MissionBook>().supply_share.is_empty());
        assert_eq!(app.world().get::<Formation>(e).unwrap().target, None, "the old order was dropped");
    }

    #[test]
    fn deployment_order_moves_a_formation_to_its_target() {
        let mut app = world([1.0, 1.0]);
        let e = spawn(&mut app, Formation::new(0, UnitKind::Mechanized, IVec2::new(5, 0)));
        let order = DeploymentOrder { formation: e, kind: DeploymentKind::Move(IVec2::new(15, 0)), issued_by: 0, priority: 0 };
        app.world_mut().resource_mut::<DeploymentOrderQueue>().enqueue(order).unwrap();
        tick(&mut app, 120);
        let f = app.world().entity(e).get::<Formation>().unwrap();
        assert_eq!(f.tile, IVec2::new(15, 0));
        assert_eq!(f.posture, Posture::Hold, "arrived");
        // Wrong faction cannot command it.
        let bad = DeploymentOrder { formation: e, kind: DeploymentKind::Hold, issued_by: 1, priority: 0 };
        app.world_mut().resource_mut::<DeploymentOrderQueue>().enqueue(bad).unwrap();
        tick(&mut app, 1);
        let out = app.world().resource::<crate::combat::DeploymentOutcomes>();
        assert_eq!(out.last[0].1, Err(crate::combat::DeploymentReject::NotOwner));
    }

    #[test]
    fn supplied_three_to_one_attack_wins_ground() {
        let mut app = world([1.0, 1.0]);
        let mut attackers = Vec::new();
        for x in [20, 21, 22] {
            attackers.push(spawn(&mut app, Formation::new(0, UnitKind::Mechanized, IVec2::new(x, 0))));
        }
        let defender = spawn(&mut app, Formation::new(1, UnitKind::Infantry, IVec2::new(44, 0)));
        assert_eq!(owner_at(&mut app, 36), Some(1));
        for a in &attackers {
            let o = DeploymentOrder { formation: *a, kind: DeploymentKind::Attack(IVec2::new(44, 0)), issued_by: 0, priority: 0 };
            app.world_mut().resource_mut::<DeploymentOrderQueue>().enqueue(o).unwrap();
        }
        tick(&mut app, 1500);
        let defender_gone = app.world().get_entity(defender).is_err()
            || app.world().entity(defender).get::<Formation>().is_some_and(|f| f.posture == Posture::Retreat);
        assert!(defender_gone, "defender destroyed or broken");
        assert_eq!(owner_at(&mut app, 36), Some(0), "ground changed hands");
    }

    #[test]
    fn fortify_order_digs_in_over_time_and_queues_construction_rows() {
        let mut app = world([1.0, 1.0]);
        app.init_resource::<crate::construction::PendingConstructionQueue>();
        let e = spawn(&mut app, Formation::new(0, UnitKind::Infantry, IVec2::new(28, 0)));
        tick(&mut app, 30);
        let theater = app.world().resource::<TheaterBook>().theaters.first().map(|t| t.id).expect("front -> theater");
        let o = DeploymentOrder { formation: e, kind: DeploymentKind::Fortify(theater), issued_by: 0, priority: 0 };
        app.world_mut().resource_mut::<DeploymentOrderQueue>().enqueue(o).unwrap();
        tick(&mut app, 2);
        let f0 = app.world().entity(e).get::<Formation>().unwrap();
        let outcomes = app.world().resource::<crate::combat::DeploymentOutcomes>();
        let latest = outcomes.latest_for(e);
        assert!(latest.is_some_and(|r| r.result.is_ok()),
            "Fortify order rejected or missing: requested {theater:?}, latest {latest:?}, theaters {:?}",
            app.world().resource::<TheaterBook>().theaters.iter().map(|t| t.id).collect::<Vec<_>>());
        let early = f0.dug_in;
        assert!(
            early > 0.0 && early < 1.0,
            "digging takes time, got {early} (posture {:?}, target {:?}, engaged {}, fortify {})",
            f0.posture, f0.target, f0.engaged, f0.fortify
        );
        tick(&mut app, 900);
        let f = app.world().entity(e).get::<Formation>().unwrap();
        assert!(f.fortify && f.dug_in >= 1.0, "dug in: {}", f.dug_in);
        let q = app.world().resource::<crate::construction::PendingConstructionQueue>();
        assert!(!q.entries.is_empty() && q.entries.iter().all(|e| !e.approved), "rows wait for the construction funnel");
        // Moving away abandons the works.
        let mv = DeploymentOrder { formation: e, kind: DeploymentKind::Move(IVec2::new(20, 0)), issued_by: 0, priority: 0 };
        app.world_mut().resource_mut::<DeploymentOrderQueue>().enqueue(mv).unwrap();
        tick(&mut app, 2);
        assert_eq!(app.world().entity(e).get::<Formation>().unwrap().dug_in, 0.0);
    }
}
