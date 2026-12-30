//! Backup generators of a plant: diesel, LNG and solar units that carry what the grid does not.
//!
//! Units come from the design's equipment (kit field `backup`) or from the catalog row
//! (`backup_power`, built in). [`update_backup_power_system`] is the one writer of [`BackupPower`]
//! and runs between the power flow and `update_facility_inputs_system`, which adds the share.
//!
//! - **Order:** solar first, then LNG, then diesel, each only for the shortfall still open.
//! - **Diesel** burns the plant's own Diesel store. The tank is full when the unit is fitted and
//!   the plant then asks logistics for more (a plant that makes Diesel burns its own).
//! - **LNG** sets have no fuel stock yet (LNG-STOCK), so they never run short.
//! - **Solar** follows daylight and gives nothing at night.
//! - A damaged unit gives its remaining capacity; an isolated or broken one gives nothing.

use bevy::prelude::*;
use serde::Deserialize;

use crate::construction::studio_entrance::EquipmentSpecBook;
use crate::construction::studio_equipment_state::StudioEquipmentState;
use crate::construction::BuildingDefinitionRegistry;
use crate::economy::activation::{BuildingDefinitionRef, IndustrialFacilityActivated};
use crate::economy::resource_flow::{ResourceFlowNode, ResourceRate, INPUT_BUFFER_TARGET};
use crate::entities::production::power::PowerFlowBook;
use crate::entities::types::p_enumz::ResourceType;
use crate::systems::sim_control::{SimDayClock, SimStepClock, SIM_DAY_LENGTH_DEFAULT_SECS};

/// Diesel a generator set burns per megawatt-hour, tonnes.
pub const DIESEL_T_PER_MWH: f32 = 0.2;
const DIESEL_TAG: &str = "Diesel";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum BackupFuel {
    Solar,
    #[serde(rename = "LNG", alias = "Gas")]
    Lng,
    Diesel,
}

impl BackupFuel {
    /// The order units pick up load.
    pub const ORDER: [Self; 3] = [Self::Solar, Self::Lng, Self::Diesel];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Solar => "solar",
            Self::Lng => "LNG",
            Self::Diesel => "diesel",
        }
    }
}

/// Kit / catalog record of one unit.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct BackupRating {
    pub fuel: BackupFuel,
    /// Same units as `BuildingDefinition.power_consumption` (MW).
    pub mw: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BackupUnit {
    /// Studio instance; `None` for a unit built into the catalog row.
    pub instance_id: Option<String>,
    pub rating: BackupRating,
}

/// Megawatts per fuel, indexed by [`BackupFuel::ORDER`].
pub type BackupMix = [f32; 3];

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct BackupPower {
    pub units: Vec<BackupUnit>,
    /// Working capacity of the units, whatever the hour or the tank.
    pub installed_mw: BackupMix,
    /// What the units carry now.
    pub carried_mw: BackupMix,
    /// Share of the plant's demand they carry, `0..=1`.
    pub share: f32,
    /// The plant is short of power and its diesel tank is empty.
    pub out_of_fuel: bool,
    /// The diesel tank has been filled and added to the plant's inputs.
    pub(crate) tank_fitted: bool,
}

impl BackupPower {
    #[must_use]
    pub fn new(units: Vec<BackupUnit>) -> Self {
        Self { units, ..Default::default() }
    }

    #[must_use]
    pub fn has(&self, fuel: BackupFuel) -> bool {
        self.units.iter().any(|u| u.rating.fuel == fuel)
    }

    /// Load share of the units burning `fuel`: 0 on standby.
    #[must_use]
    pub fn running(&self, fuel: BackupFuel) -> f32 {
        let i = fuel as usize;
        if self.installed_mw[i] <= f32::EPSILON {
            0.0
        } else {
            (self.carried_mw[i] / self.installed_mw[i]).clamp(0.0, 1.0)
        }
    }
}

/// Split a shortfall over the units in [`BackupFuel::ORDER`].
#[must_use]
pub fn carry(shortfall_mw: f32, available_mw: BackupMix) -> BackupMix {
    let mut left = shortfall_mw.max(0.0);
    available_mw.map(|mw| {
        let take = mw.max(0.0).min(left);
        left -= take;
        take
    })
}

fn working_capacity(units: &[BackupUnit], state: Option<&StudioEquipmentState>) -> BackupMix {
    let mut out = BackupMix::default();
    for unit in units {
        let permille = match (&unit.instance_id, state) {
            (Some(id), Some(state)) => state.capacity_permille(id).unwrap_or(0),
            _ => 1000,
        };
        out[unit.rating.fuel as usize] += unit.rating.mw.max(0.0) * f32::from(permille) / 1000.0;
    }
    out
}

/// Fill the tank of a newly fitted diesel unit and list Diesel as an input the plant keeps in store.
/// The rate is zero: only the generator burns it.
fn fit_tank(node: &mut ResourceFlowNode) {
    let store = node.inventory.entry(ResourceType::Diesel).or_default();
    *store = store.max(INPUT_BUFFER_TARGET);
    if !node.production.iter().chain(&node.consumption).any(|r| r.tag == DIESEL_TAG) {
        node.consumption.push(ResourceRate {
            tag: DIESEL_TAG.into(),
            resource: Some(ResourceType::Diesel),
            rate_per_tick: 0.0,
        });
    }
}

/// Give each active plant the backup units of its design; a refit replaces them.
pub fn fit_backup_power_system(
    registry: Option<Res<BuildingDefinitionRegistry>>,
    specs: Option<Res<EquipmentSpecBook>>,
    mut commands: Commands,
    plants: Query<
        (Entity, &BuildingDefinitionRef, Has<BackupPower>),
        (
            With<IndustrialFacilityActivated>,
            Or<(Added<IndustrialFacilityActivated>, Changed<BuildingDefinitionRef>)>,
        ),
    >,
) {
    let (Some(registry), Some(specs)) = (registry, specs) else { return };
    for (entity, def_ref, fitted) in &plants {
        let units = registry.backup_units(&specs, &def_ref.catalog_id);
        if !units.is_empty() {
            commands.entity(entity).insert(BackupPower::new(units));
        } else if fitted {
            commands.entity(entity).remove::<BackupPower>();
        }
    }
}

/// Run the backup units for this sim step and burn their fuel.
pub fn update_backup_power_system(
    clock: Res<SimStepClock>,
    day: Option<Res<SimDayClock>>,
    flow: Option<Res<PowerFlowBook>>,
    mut plants: Query<(
        Entity,
        &mut BackupPower,
        Option<&StudioEquipmentState>,
        Option<&mut ResourceFlowNode>,
    )>,
) {
    let day_secs = day.as_deref().map_or(SIM_DAY_LENGTH_DEFAULT_SECS, SimDayClock::day_length_secs).max(1);
    let step_secs = clock.step_micros as f32 / 1_000_000.0 * clock.due.max(1) as f32;
    let hours = step_secs * 24.0 / day_secs as f32;
    let sun = day.as_deref().map_or(1.0, |d| sun_strength(d.time_of_day()));
    for (entity, mut backup, state, mut node) in &mut plants {
        let mut next = backup.clone();
        if let Some(node) = node.as_deref_mut().filter(|_| !next.tank_fitted && next.has(BackupFuel::Diesel)) {
            fit_tank(node);
            next.tank_fitted = true;
        }
        let load = flow.as_deref().and_then(|f| f.building(entity)).filter(|b| !b.source);
        let demand = load.map_or(0.0, |b| b.demand_mw.max(0.0));
        let shortfall = load.map_or(0.0, |b| (b.demand_mw - b.served_mw).max(0.0));
        next.installed_mw = working_capacity(&next.units, state);
        let mut available = next.installed_mw;
        available[BackupFuel::Solar as usize] *= sun;
        // Factories without a goods store draw no other input either, so their tank is not limited.
        let diesel = node.as_deref().map(|n| n.inventory.get(&ResourceType::Diesel).copied().unwrap_or(0.0));
        if let Some(tonnes) = diesel {
            let i = BackupFuel::Diesel as usize;
            available[i] = available[i].min(tonnes.max(0.0) / (DIESEL_T_PER_MWH * hours));
        }
        next.carried_mw = carry(shortfall, available);
        let carried: f32 = next.carried_mw.iter().sum();
        next.share = if demand > f32::EPSILON { (carried / demand).clamp(0.0, 1.0) } else { 0.0 };
        next.out_of_fuel = next.installed_mw[BackupFuel::Diesel as usize] > 0.0
            && diesel.is_some_and(|t| t <= 1e-4)
            && shortfall - carried > 1e-3;
        let burned = next.carried_mw[BackupFuel::Diesel as usize] * DIESEL_T_PER_MWH * hours;
        if burned > 0.0 {
            if let Some(store) = node.as_deref_mut().and_then(|n| n.inventory.get_mut(&ResourceType::Diesel)) {
                *store = (*store - burned).max(0.0);
            }
        }
        if *backup != next {
            *backup = next;
        }
    }
}

/// Panel output share by time of day: nothing from 18:00 to 06:00, full at noon.
#[must_use]
pub fn sun_strength(time_of_day: f64) -> f32 {
    (((time_of_day - 0.25) * std::f64::consts::TAU).sin() as f32).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::BuildingPowerState;

    fn unit(id: &str, fuel: BackupFuel, mw: f32) -> BackupUnit {
        BackupUnit { instance_id: Some(id.into()), rating: BackupRating { fuel, mw } }
    }

    fn node() -> ResourceFlowNode {
        ResourceFlowNode {
            catalog_id: "test".into(),
            inventory: Default::default(),
            buffer_by_tag: Default::default(),
            throughput_limit: 1.0,
            production: Vec::new(),
            consumption: Vec::new(),
            output_buffer_cap: 200.0,
        }
    }

    /// One plant asking for 20 MW with `served` from the grid, at `hour` o'clock.
    fn plant(units: Vec<BackupUnit>, served: f32, hour: u64) -> (App, Entity) {
        let mut app = App::new();
        let day = SIM_DAY_LENGTH_DEFAULT_SECS;
        // The clock starts at 08:00.
        let since_start = (hour + 24 - 8) % 24 * day / 24;
        app.insert_resource(SimStepClock { due: 1, ..Default::default() })
            .insert_resource(SimDayClock::at(since_start * 1_000_000, day))
            .add_systems(Update, update_backup_power_system);
        let e = app.world_mut().spawn((BackupPower::new(units), node())).id();
        let mut flow = PowerFlowBook::default();
        flow.buildings.insert(e, BuildingPowerState { demand_mw: 20.0, served_mw: served, ..Default::default() });
        app.insert_resource(flow);
        app.update();
        (app, e)
    }

    fn read(app: &App, e: Entity) -> BackupPower {
        app.world().get::<BackupPower>(e).unwrap().clone()
    }

    fn tank(app: &App, e: Entity) -> f32 {
        app.world().get::<ResourceFlowNode>(e).unwrap().inventory[&ResourceType::Diesel]
    }

    #[test]
    fn solar_then_lng_then_diesel_cover_the_shortfall() {
        assert_eq!(carry(20.0, [5.0, 10.0, 10.0]), [5.0, 10.0, 5.0]);
        assert_eq!(carry(3.0, [5.0, 10.0, 10.0]), [3.0, 0.0, 0.0]);
        assert_eq!(carry(0.0, [5.0, 10.0, 10.0]), [0.0; 3]);
    }

    #[test]
    fn diesel_starts_on_a_full_tank_burns_it_and_stops_when_dry() {
        let (mut app, e) = plant(vec![unit("d", BackupFuel::Diesel, 10.0)], 0.0, 12);
        assert_eq!(read(&app, e).share, 0.5, "10 of 20 MW");
        assert!(tank(&app, e) < INPUT_BUFFER_TARGET && tank(&app, e) > INPUT_BUFFER_TARGET - 0.1);
        let wants = &app.world().get::<ResourceFlowNode>(e).unwrap().consumption;
        assert!(wants.iter().any(|r| r.tag == "Diesel" && r.rate_per_tick == 0.0), "logistics keeps the tank filled");
        app.world_mut().get_mut::<ResourceFlowNode>(e).unwrap().inventory.insert(ResourceType::Diesel, 0.0);
        app.update();
        let dry = read(&app, e);
        assert_eq!((dry.share, dry.out_of_fuel), (0.0, true));
    }

    #[test]
    fn units_stand_by_while_the_grid_serves_the_plant() {
        let (app, e) = plant(vec![unit("d", BackupFuel::Diesel, 10.0)], 20.0, 12);
        let b = read(&app, e);
        assert_eq!((b.share, b.running(BackupFuel::Diesel), b.out_of_fuel), (0.0, 0.0, false));
        assert_eq!(tank(&app, e), INPUT_BUFFER_TARGET);
    }

    #[test]
    fn solar_works_by_day_only() {
        let (app, e) = plant(vec![unit("s", BackupFuel::Solar, 5.0)], 0.0, 12);
        assert!((read(&app, e).share - 0.25).abs() < 1e-3, "{:?}", read(&app, e));
        let (app, e) = plant(vec![unit("s", BackupFuel::Solar, 5.0)], 0.0, 0);
        assert_eq!(read(&app, e).share, 0.0);
    }

    #[test]
    fn a_broken_unit_gives_nothing() {
        let units = vec![unit("g1", BackupFuel::Lng, 10.0), unit("g2", BackupFuel::Lng, 10.0)];
        let row = |id: &str| crate::construction::studio_equipment_state::StudioEquipmentInstance {
            instance_id: id.into(), piece_id: "backup_generator_gas".into(), x: 0, y: 0, turn: 0,
        };
        let mut state = StudioEquipmentState::new(&[row("g1"), row("g2")]);
        assert_eq!(working_capacity(&units, Some(&state)), [0.0, 20.0, 0.0]);
        state.apply_damage("g1", 1000);
        assert_eq!(working_capacity(&units, Some(&state)), [0.0, 10.0, 0.0]);
    }

    #[test]
    fn shipped_kit_and_terminal_carry_backup_units() {
        // The game's own startup, then its own fitting system: ratings must survive both.
        let mut app = App::new();
        app.add_systems(Startup, crate::construction::building_definitions::init_building_definition_registry)
            .add_systems(Update, fit_backup_power_system);
        app.update();
        let specs = app.world_mut().remove_resource::<EquipmentSpecBook>().unwrap();
        let mut registry = app.world_mut().remove_resource::<BuildingDefinitionRegistry>().unwrap();
        let built_in = registry.backup_units(&specs, "materials_import_terminal");
        assert_eq!(built_in.len(), 1, "imports must run before any power plant can be built");
        assert!(built_in[0].rating.mw >= registry.get("materials_import_terminal").unwrap().power_consumption);
        assert!(registry.backup_units(&specs, "industrial_fuel_refinery").is_empty());
        let rows = ["backup_generator_diesel", "backup_generator_gas", "backup_solar_array"];
        registry.set_draft_equipment("industrial_fuel_refinery", rows.iter().enumerate().map(|(i, id)| {
            crate::construction::studio_equipment_state::StudioEquipmentInstance {
                instance_id: format!("u{i}"), piece_id: (*id).into(), x: 0, y: 0, turn: 0,
            }
        }).collect());
        app.insert_resource(registry).insert_resource(specs);
        let plant = app.world_mut().spawn((
            BuildingDefinitionRef { catalog_id: "industrial_fuel_refinery".into() },
            IndustrialFacilityActivated,
        )).id();
        app.update();
        let fitted = app.world().get::<BackupPower>(plant).expect("placed units are fitted");
        let fuels: Vec<_> = fitted.units.iter().map(|u| u.rating.fuel).collect();
        assert_eq!(fuels, [BackupFuel::Diesel, BackupFuel::Lng, BackupFuel::Solar]);
    }
}
