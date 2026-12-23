//! Workforce and power inputs for operational facilities.
//!
//! `Labour` and `Electricity` are not stockpiled goods, so they never sit in a flow-node buffer.
//! Instead each facility carries a [`FacilityInputs`] ratio per input, and
//! `propagate_resource_flow_system` scales output by the scarcer of the two.
//!
//! - **Workforce** comes from the settlement authority ([`TownBook`]): a facility draws
//!   `workers_required` (catalog) from the nearest town within [`COMMUTE_RANGE_TILES`]; a town's
//!   industrial labour pool is [`INDUSTRIAL_LABOUR_SHARE`] of its population minus the jobs it
//!   already has (never below a quarter of the pool). Facilities that share a town share its pool.
//! - **Power** comes from the one supply model, [`PowerFlowBook`]: [`UtilityConnection`] says
//!   whether the facility reaches a plant at all (`sync_utility_connection_power_system`), and the
//!   flow says what share of its demand its island serves (shed by priority, then rationed).
//!   A connected facility that draws no power (no `ElectricalComponent`) is fully supplied.
//!
//! A model that is not loaded does not constrain: no towns in the book means workforce is
//! unmodelled (ratio 1), and a scene without a power flow does not limit power. Everywhere else a
//! plant that draws power and gets none **stands still and reports it**, whether its feeder was
//! cut or no line ever reached it. The exception is a plant with backup units
//! ([`crate::economy::backup_power`]): they add their share to what the grid serves.
//! [`FacilityInputs::grid_fed`] only records that a grid has reached the plant.

use bevy::prelude::*;

use crate::construction::BuildingDefinitionRegistry;
use crate::economy::backup_power::{BackupMix, BackupPower};
use crate::economy::resource_flow::ResourceFlowNode;
use crate::entities::production::power::PowerFlowBook;
use crate::infrastructure::{UtilityConnection, UtilityNetworkKind};
use crate::strategic::{TownBook, TownRecord};

/// Tiles a worker commutes to a facility.
pub const COMMUTE_RANGE_TILES: f32 = 64.0;
/// Share of a town's population available to industry before existing jobs are subtracted.
pub const INDUSTRIAL_LABOUR_SHARE: f32 = 0.3;
const METRES_PER_TILE: f32 = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Where a facility's power stands, for the info panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PowerState {
    /// No power flow, no utility connection, or a plant that makes power: not a constraint.
    #[default]
    Unmodelled,
    /// Not reachable from any power plant (or on an island with no graph node).
    Disconnected,
    Connected,
    /// On an island whose demand exceeds its supply: shed or rationed.
    Overloaded,
    /// The plant's own backup units carry load the grid does not.
    Backup,
}

/// Per-facility labour and power supply, each `0..=1` (1 = fully supplied / not modelled).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct FacilityInputs {
    pub workforce: f32,
    pub power: f32,
    /// The town the workers commute from and its distance in metres (`None`: unmodelled or no
    /// town within commute range).
    pub town: Option<(String, f32)>,
    pub power_state: PowerState,
    /// A grid has energised this facility at least once (latched).
    pub grid_fed: bool,
    /// Megawatts its backup units carry, by [`BackupFuel::ORDER`](crate::economy::backup_power::BackupFuel::ORDER).
    pub backup_mw: BackupMix,
    /// Short of power with an empty diesel tank.
    pub backup_dry: bool,
}

impl Default for FacilityInputs {
    fn default() -> Self {
        Self {
            workforce: 1.0,
            power: 1.0,
            town: None,
            power_state: PowerState::Unmodelled,
            grid_fed: false,
            backup_mw: BackupMix::default(),
            backup_dry: false,
        }
    }
}

impl FacilityInputs {
    /// Output multiplier: the scarcer input limits the plant.
    #[must_use]
    pub fn factor(&self) -> f32 {
        self.workforce.min(self.power).clamp(0.0, 1.0)
    }
}

/// Tags that are inputs-by-supply (workforce, grid) rather than hauled or buffered goods.
#[must_use]
pub fn is_supply_input_tag(tag: &str) -> bool {
    matches!(
        tag.to_ascii_lowercase().as_str(),
        "labour" | "electricity" | "energy" | "knowledge"
    )
}

fn town_labour_pool(population: u32, jobs: u32) -> f32 {
    let pool = population as f32 * INDUSTRIAL_LABOUR_SHARE;
    (pool - jobs as f32).max(pool * 0.25)
}

fn nearest_town<'a>(towns: &'a TownBook, at: Option<&Transform>) -> Option<&'a TownRecord> {
    let t = at?;
    let tile = Vec2::new(t.translation.x, t.translation.z) / METRES_PER_TILE;
    towns
        .towns
        .values()
        .map(|town| (town, town.center_tile.as_vec2().distance(tile)))
        .filter(|(_, d)| *d <= COMMUTE_RANGE_TILES)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.0.cmp(&b.0.id.0)))
        .map(|(town, _)| town)
}

/// Does the facility's island carry generation this pass?
#[must_use]
pub fn energised_by_grid(flow: Option<&PowerFlowBook>, entity: Entity) -> bool {
    flow.is_some_and(|f| {
        f.building(entity)
            .and_then(|b| b.island)
            .and_then(|i| f.island(i))
            .is_some_and(|i| i.supply_total_mw() > f32::EPSILON)
    })
}

/// Power share the grid gives one facility, and its state (see module docs).
#[must_use]
pub fn facility_power(
    conn: Option<&UtilityConnection>,
    flow: Option<&PowerFlowBook>,
    entity: Entity,
) -> (f32, PowerState) {
    if !conn.is_some_and(|c| c.kind == UtilityNetworkKind::Power) {
        return (1.0, PowerState::Unmodelled);
    }
    match flow.and_then(|f| f.building(entity)) {
        None => (1.0, PowerState::Unmodelled),
        Some(b) if b.source => (1.0, PowerState::Unmodelled),
        Some(b) if b.demand_mw <= f32::EPSILON => (1.0, PowerState::Connected),
        Some(b) if b.island.is_none() => (0.0, PowerState::Disconnected),
        Some(b) => {
            let r = b.served_ratio();
            if r <= f32::EPSILON {
                (0.0, PowerState::Disconnected)
            } else if r < 1.0 - 1e-4 {
                (r, PowerState::Overloaded)
            } else {
                (1.0, PowerState::Connected)
            }
        }
    }
}

/// Add what the plant's backup units carry to its grid share.
#[must_use]
pub fn with_backup((grid, state): (f32, PowerState), backup: Option<&BackupPower>) -> (f32, PowerState) {
    match backup.map(|b| b.share).filter(|share| *share > f32::EPSILON) {
        Some(share) => ((grid + share).min(1.0), PowerState::Backup),
        None => (grid, state),
    }
}

/// Refresh every flow node's [`FacilityInputs`] from the settlement and utility authorities.
#[allow(clippy::type_complexity)]
pub fn update_facility_inputs_system(
    mut commands: Commands,
    towns: Option<Res<TownBook>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    flow: Option<Res<PowerFlowBook>>,
    mut nodes: Query<(
        Entity,
        Option<&ResourceFlowNode>,
        Option<&crate::economy::activation::BuildingDefinitionRef>,
        Option<&Transform>,
        Option<&UtilityConnection>,
        Option<&BackupPower>,
        Option<&mut FacilityInputs>,
    ), Or<(With<ResourceFlowNode>, With<crate::entities::production::core::ManufacturingNode>)>>,
) {
    let towns = towns.as_deref().filter(|t| !t.towns.is_empty());
    let workers_of = |catalog_id: &str| -> f32 {
        registry
            .as_deref()
            .and_then(|r| r.get(catalog_id))
            .map_or(0.0, |d| d.workers_required as f32)
    };

    // Workforce demand per nearest in-range town (facilities share their town's pool).
    let mut demand_by_town: Vec<(String, f32)> = Vec::new();
    if let Some(book) = towns {
        for (_, node, def_ref, t, ..) in &nodes {
            if let Some(town) = nearest_town(book, t) {
                let w = workers_of(def_ref.map(|row| row.catalog_id.as_str()).or_else(|| node.map(|node| node.catalog_id.as_str())).unwrap_or(""));
                match demand_by_town.iter_mut().find(|(id, _)| *id == town.id.0) {
                    Some((_, d)) => *d += w,
                    None => demand_by_town.push((town.id.0.clone(), w)),
                }
            }
        }
    }

    for (entity, node, def_ref, t, conn, backup, current) in &mut nodes {
        let workers = workers_of(def_ref.map(|row| row.catalog_id.as_str()).or_else(|| node.map(|node| node.catalog_id.as_str())).unwrap_or(""));
        let town = towns.and_then(|book| nearest_town(book, t)).map(|town| {
            let at = t.map_or(Vec2::ZERO, |t| Vec2::new(t.translation.x, t.translation.z));
            (town.name.clone(), (town.center_tile.as_vec2() * METRES_PER_TILE).distance(at))
        });
        let workforce = match towns {
            None => 1.0,
            Some(_) if workers <= 0.0 => 1.0,
            Some(book) => nearest_town(book, t).map_or(0.0, |town| {
                let demand = demand_by_town
                    .iter()
                    .find(|(id, _)| *id == town.id.0)
                    .map_or(workers, |(_, d)| *d)
                    .max(workers);
                (town_labour_pool(town.population, town.jobs) / demand).clamp(0.0, 1.0)
            }),
        };
        let grid_fed = current.as_ref().is_some_and(|c| c.grid_fed) || energised_by_grid(flow.as_deref(), entity);
        let (power, power_state) = with_backup(facility_power(conn, flow.as_deref(), entity), backup);
        let next = FacilityInputs {
            workforce,
            power,
            town,
            power_state,
            grid_fed,
            backup_mw: backup.map_or_else(BackupMix::default, |b| b.carried_mw),
            backup_dry: backup.is_some_and(|b| b.out_of_fuel),
        };
        match current {
            Some(mut c) => {
                if *c != next {
                    *c = next;
                }
            }
            None => {
                commands.entity(entity).insert(next);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::BuildingPowerState;

    #[test]
    fn power_share_comes_from_the_flow_book() {
        let e = Entity::from_bits(42);
        let conn = UtilityConnection::power(1, 1.0, true);
        let mut flow = PowerFlowBook::default();
        assert_eq!(facility_power(Some(&conn), None, e), (1.0, PowerState::Unmodelled), "no power model");
        assert_eq!(facility_power(Some(&conn), Some(&flow), e), (1.0, PowerState::Unmodelled), "draws no power");
        let state = |island, served| BuildingPowerState { island, demand_mw: 2.0, served_mw: served, ..Default::default() };
        for (row, want, why) in [
            (state(Some(0), 2.0), (1.0, PowerState::Connected), "served"),
            (state(Some(0), 0.5), (0.25, PowerState::Overloaded), "rationed"),
            (state(Some(0), 0.0), (0.0, PowerState::Disconnected), "island with nothing to give"),
            (state(None, 0.0), (0.0, PowerState::Disconnected), "no line ever reached it"),
            (BuildingPowerState { source: true, ..Default::default() }, (1.0, PowerState::Unmodelled), "makes power"),
        ] {
            flow.buildings.insert(e, row);
            assert_eq!(facility_power(Some(&conn), Some(&flow), e), want, "{why}");
        }
        assert_eq!(facility_power(None, Some(&flow), e), (1.0, PowerState::Unmodelled));
    }

    #[test]
    fn backup_units_add_to_the_grid_share() {
        let run = |share| BackupPower { share, ..Default::default() };
        assert_eq!(with_backup((0.0, PowerState::Disconnected), None), (0.0, PowerState::Disconnected));
        assert_eq!(with_backup((0.0, PowerState::Disconnected), Some(&run(0.0))), (0.0, PowerState::Disconnected));
        assert_eq!(with_backup((0.25, PowerState::Overloaded), Some(&run(0.5))), (0.75, PowerState::Backup));
        assert_eq!(with_backup((0.0, PowerState::Disconnected), Some(&run(1.0))), (1.0, PowerState::Backup));
    }

    #[test]
    fn grid_fed_latches_on_the_first_energised_pass() {
        let e = Entity::from_bits(7);
        let mut flow = PowerFlowBook::default();
        assert!(!energised_by_grid(Some(&flow), e), "not on any island");
        flow.buildings.insert(e, BuildingPowerState { island: Some(3), demand_mw: 1.0, ..Default::default() });
        flow.islands.push(crate::entities::production::power::IslandFlow { id: 3, ..Default::default() });
        assert!(!energised_by_grid(Some(&flow), e), "island with no generation (lines still under works)");
        flow.islands[0].supply_mw.insert("Coal".into(), 650.0);
        assert!(energised_by_grid(Some(&flow), e));
    }
}
