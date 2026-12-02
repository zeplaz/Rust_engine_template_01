//! Utilities infrastructure roles — transformers, substations, power plants (not supply-chain steps).

/// Placeable grid / generation utilities (`utility_role` in building JSON).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UtilityInfrastructureRole {
    Transformer,
    Substation,
    PowerPlant,
}

impl UtilityInfrastructureRole {
    pub fn from_json(s: &str) -> Option<Self> {
        match s {
            "transformer" => Some(Self::Transformer),
            "substation" => Some(Self::Substation),
            // Generation / conversion plants all resolve to PowerPlant runtime.
            "power_plant" | "nuclear" | "hydro" | "gas" | "solar" | "wind" | "geothermal"
            | "biomass" | "oil" => Some(Self::PowerPlant),
            _ => None,
        }
    }

    pub fn from_catalog_id(catalog_id: &str) -> Option<Self> {
        match catalog_id {
            "grid_distribution_transformer" => Some(Self::Transformer),
            "grid_substation" => Some(Self::Substation),
            "utilities_coal_plant"
            | "nuclear_plant_pwr"
            | "dam_embankment_hydro_v1"
            | "dam_gravity_hydro_v1"
            | "gas_turbine_cc"
            | "solar_field_pv"
            | "wind_turbine_class_iii" => Some(Self::PowerPlant),
            _ => None,
        }
    }

    pub fn resolve(catalog_id: &str, json_role: Option<UtilityInfrastructureRole>) -> Option<Self> {
        json_role.or_else(|| Self::from_catalog_id(catalog_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_roles_map_to_power_plant() {
        assert_eq!(
            UtilityInfrastructureRole::from_json("nuclear"),
            Some(UtilityInfrastructureRole::PowerPlant)
        );
        assert_eq!(
            UtilityInfrastructureRole::from_json("hydro"),
            Some(UtilityInfrastructureRole::PowerPlant)
        );
        assert_eq!(
            UtilityInfrastructureRole::from_json("solar"),
            Some(UtilityInfrastructureRole::PowerPlant)
        );
    }
}
