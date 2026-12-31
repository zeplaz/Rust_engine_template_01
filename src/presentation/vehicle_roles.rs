//! Which vehicle family does which job, from `vehicle_roles.ron`. Looks only: no role changes
//! speed, load or price. The game owns the roles and the kinds each accepts.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde::Deserialize;

use crate::combat::UnitKind;
use crate::presentation::vehicle_grammar::{VehicleGrammarRegistry, VehicleGrammarRegistryRes, VehicleKind};

pub const VEHICLE_ROLES_PATH: &str = "assets/configs/vehicles/vehicle_roles.ron";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VehicleRole {
    CargoLight,
    CargoHeavy,
    CargoTanker,
    Passenger,
    RailEngine,
    RailWagon,
    UnitArmor,
    UnitMechanized,
    UnitArtillery,
    UnitAirDefense,
    UnitRecon,
    UnitEngineer,
    MachineDozer,
    MachineExcavator,
    MachineLoader,
    MachineGrader,
    MachineRoller,
    FireEngine,
}

impl VehicleRole {
    /// In declaration order: a role's place here is its place in the table.
    pub const ALL: [VehicleRole; 18] = [
        Self::CargoLight,
        Self::CargoHeavy,
        Self::CargoTanker,
        Self::Passenger,
        Self::RailEngine,
        Self::RailWagon,
        Self::UnitArmor,
        Self::UnitMechanized,
        Self::UnitArtillery,
        Self::UnitAirDefense,
        Self::UnitRecon,
        Self::UnitEngineer,
        Self::MachineDozer,
        Self::MachineExcavator,
        Self::MachineLoader,
        Self::MachineGrader,
        Self::MachineRoller,
        Self::FireEngine,
    ];

    /// Name in the role file.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::CargoLight => "cargo_light",
            Self::CargoHeavy => "cargo_heavy",
            Self::CargoTanker => "cargo_tanker",
            Self::Passenger => "passenger",
            Self::RailEngine => "rail_engine",
            Self::RailWagon => "rail_wagon",
            Self::UnitArmor => "unit_armor",
            Self::UnitMechanized => "unit_mechanized",
            Self::UnitArtillery => "unit_artillery",
            Self::UnitAirDefense => "unit_air_defense",
            Self::UnitRecon => "unit_recon",
            Self::UnitEngineer => "unit_engineer",
            Self::MachineDozer => "machine_dozer",
            Self::MachineExcavator => "machine_excavator",
            Self::MachineLoader => "machine_loader",
            Self::MachineGrader => "machine_grader",
            Self::MachineRoller => "machine_roller",
            Self::FireEngine => "fire_engine",
        }
    }

    /// Family used when the file does not give a usable one.
    #[must_use]
    pub const fn built_in(self) -> &'static str {
        match self {
            Self::CargoLight => "civ_truck_01",
            Self::CargoHeavy | Self::UnitEngineer => "ural_01",
            Self::CargoTanker => "tanker_01",
            Self::Passenger => "bus_01",
            Self::RailEngine => "train_engine_01",
            Self::RailWagon => "train_wagon_01",
            Self::UnitArmor => "mbt_01",
            Self::UnitMechanized => "ifv_01",
            Self::UnitArtillery => "spg_01",
            Self::UnitAirDefense => "aa_01",
            Self::UnitRecon => "recon_01",
            Self::MachineDozer => "dozer_01",
            Self::MachineExcavator => "excavator_01",
            Self::MachineLoader => "loader_01",
            Self::MachineGrader => "grader_01",
            Self::MachineRoller => "roller_01",
            Self::FireEngine => "fire_engine_01",
        }
    }

    /// Vehicle kinds that can do this job.
    #[must_use]
    pub const fn kinds(self) -> &'static [VehicleKind] {
        use VehicleKind as K;
        match self {
            Self::CargoLight | Self::CargoHeavy | Self::CargoTanker | Self::FireEngine => &[K::Truck],
            Self::Passenger => &[K::Bus],
            Self::RailEngine => &[K::TrainEngine],
            Self::RailWagon => &[K::TrainWagon],
            Self::UnitArmor => &[K::Armor],
            Self::UnitMechanized => &[K::Ifv],
            Self::UnitArtillery => &[K::Spg],
            Self::UnitAirDefense => &[K::Aa],
            Self::UnitRecon => &[K::Recon],
            Self::UnitEngineer => &[K::Truck, K::Dozer, K::Excavator, K::Loader, K::Grader],
            Self::MachineDozer => &[K::Dozer],
            Self::MachineExcavator => &[K::Excavator],
            Self::MachineLoader => &[K::Loader],
            Self::MachineGrader => &[K::Grader],
            Self::MachineRoller => &[K::Roller],
        }
    }

    /// Role of a unit's vehicle; `None` is a soldier on foot.
    #[must_use]
    pub const fn for_unit(kind: UnitKind) -> Option<Self> {
        match kind {
            UnitKind::Infantry => None,
            UnitKind::Armor => Some(Self::UnitArmor),
            UnitKind::Mechanized => Some(Self::UnitMechanized),
            UnitKind::Artillery => Some(Self::UnitArtillery),
            UnitKind::AirDefense => Some(Self::UnitAirDefense),
            UnitKind::Recon => Some(Self::UnitRecon),
            UnitKind::Engineer => Some(Self::UnitEngineer),
        }
    }
}

#[derive(Debug, Deserialize)]
struct RoleRow {
    id: String,
    family: String,
    /// Shown to the artist; the game goes by [`VehicleRole::kinds`].
    #[allow(dead_code)]
    #[serde(default)]
    kinds: Vec<VehicleKind>,
}

#[derive(Debug, Deserialize)]
struct RoleFile {
    schema_version: u32,
    roles: Vec<RoleRow>,
}

/// Family per role. Single writer: [`load_vehicle_role_table_system`].
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct VehicleRoleTable {
    families: [String; VehicleRole::ALL.len()],
}

impl Default for VehicleRoleTable {
    fn default() -> Self {
        Self { families: VehicleRole::ALL.map(|r| r.built_in().to_string()) }
    }
}

impl VehicleRoleTable {
    #[must_use]
    pub fn family(&self, role: VehicleRole) -> &str {
        &self.families[role as usize]
    }

    /// The table a role file gives, and one line for each thing that fell back to built-in.
    #[must_use]
    pub fn from_ron(text: &str, registry: &VehicleGrammarRegistry) -> (Self, Vec<String>) {
        let mut table = Self::default();
        let file: RoleFile = match ron::from_str(text) {
            Ok(f) => f,
            Err(e) => return (table, vec![format!("unreadable, using built-in vehicles: {e}")]),
        };
        if file.schema_version != 1 {
            let why = format!("schema_version {} unsupported, using built-in vehicles", file.schema_version);
            return (table, vec![why]);
        }
        let mut problems = Vec::new();
        for role in VehicleRole::ALL {
            let why = match file.roles.iter().find(|r| r.id == role.id()) {
                None => "has no entry".to_string(),
                Some(row) => match registry.get(&row.family) {
                    None => format!("names unknown vehicle {}", row.family),
                    Some(g) if !role.kinds().contains(&g.kind) => {
                        format!("cannot be done by {} ({:?})", row.family, g.kind)
                    }
                    Some(_) => {
                        table.families[role as usize].clone_from(&row.family);
                        continue;
                    }
                },
            };
            problems.push(format!("role {} {why}, using {}", role.id(), role.built_in()));
        }
        for row in &file.roles {
            if !VehicleRole::ALL.iter().any(|r| r.id() == row.id) {
                problems.push(format!("unknown role {}", row.id));
            }
        }
        (table, problems)
    }
}

#[must_use]
pub fn vehicle_roles_path() -> PathBuf {
    crate::construction::pilot_catalog::repo_asset_path(VEHICLE_ROLES_PATH)
}

/// [`VehicleRoleTable::from_ron`] of a file; a missing one gives the built-in table.
#[must_use]
pub fn load_vehicle_role_table(path: &Path, registry: &VehicleGrammarRegistry) -> (VehicleRoleTable, Vec<String>) {
    match std::fs::read_to_string(path) {
        Ok(text) => VehicleRoleTable::from_ron(&text, registry),
        Err(e) => (VehicleRoleTable::default(), vec![format!("missing, using built-in vehicles: {e}")]),
    }
}

/// Startup, after the vehicle files are loaded.
pub fn load_vehicle_role_table_system(
    grammar: Res<VehicleGrammarRegistryRes>,
    mut table: ResMut<VehicleRoleTable>,
) {
    let (loaded, problems) = load_vehicle_role_table(&vehicle_roles_path(), &grammar.registry);
    for why in problems {
        warn!("vehicle roles: {why}");
    }
    *table = loaded;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::vehicle_grammar::load_vehicle_grammar_registry;

    fn file_with(swaps: &[(VehicleRole, &str)]) -> String {
        let rows: String = VehicleRole::ALL
            .iter()
            .map(|r| {
                let family = swaps.iter().find(|s| s.0 == *r).map_or(r.built_in(), |s| s.1);
                format!("(id: \"{}\", family: \"{family}\"),", r.id())
            })
            .collect();
        format!("(schema_version: 1, roles: [{rows}])")
    }

    #[test]
    fn the_shipped_file_keeps_the_built_in_looks() {
        let registry = load_vehicle_grammar_registry();
        let (table, problems) = load_vehicle_role_table(&vehicle_roles_path(), &registry);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(table, VehicleRoleTable::default());
        let text = std::fs::read_to_string(vehicle_roles_path()).expect("role file");
        let file: RoleFile = ron::from_str(&text).expect("ron");
        assert_eq!(file.roles.len(), VehicleRole::ALL.len());
        for (row, role) in file.roles.iter().zip(VehicleRole::ALL) {
            assert_eq!(row.id, role.id(), "plan order");
            assert_eq!(row.kinds, role.kinds(), "{}", row.id);
        }
    }

    #[test]
    fn a_swapped_family_takes_the_role() {
        let registry = load_vehicle_grammar_registry();
        let text = file_with(&[(VehicleRole::CargoLight, "ural_01")]);
        let (table, problems) = VehicleRoleTable::from_ron(&text, &registry);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(table.family(VehicleRole::CargoLight), "ural_01");
        assert_eq!(table.family(VehicleRole::Passenger), "bus_01");
    }

    #[test]
    fn a_wrong_kind_or_unknown_vehicle_falls_back_with_one_warning_each() {
        let registry = load_vehicle_grammar_registry();
        let text = file_with(&[(VehicleRole::UnitArmor, "bus_01"), (VehicleRole::Passenger, "no_such_01")]);
        let (table, problems) = VehicleRoleTable::from_ron(&text, &registry);
        assert_eq!(table, VehicleRoleTable::default());
        assert_eq!(problems.len(), 2, "{problems:?}");
    }

    #[test]
    fn a_missing_or_broken_file_gives_the_built_in_table() {
        let registry = load_vehicle_grammar_registry();
        let none = Path::new("no_such_folder/vehicle_roles.ron");
        for (table, problems) in [load_vehicle_role_table(none, &registry), VehicleRoleTable::from_ron("(", &registry)] {
            assert_eq!(table, VehicleRoleTable::default());
            assert_eq!(problems.len(), 1, "{problems:?}");
        }
    }
}
