//! Ecology program summary read by the info tabs. Growth approve/reject/policy lives in
//! [`crate::gui::hud::growth_approve_panel`] (Build tray).

use bevy::prelude::*;

use crate::systems::ecology::LandscapeProgramOnChunk;

/// Growth pressure kinds the player can show one by one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrowthUsage {
    Homes,
    Shops,
    Industry,
}

impl GrowthUsage {
    /// Left-to-right band order on the minimap and main map, so a kind keeps its place alone or combined.
    pub const ALL: [Self; 3] = [Self::Homes, Self::Shops, Self::Industry];
}

/// Which growth pressures the minimap and main map show (UI-owned; does not mutate sim).
/// All off by default so streets stay readable.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GrowthLensState {
    pub homes: bool,
    pub shops: bool,
    pub industry: bool,
}

impl GrowthLensState {
    #[must_use]
    pub const fn shows(&self, usage: GrowthUsage) -> bool {
        match usage {
            GrowthUsage::Homes => self.homes,
            GrowthUsage::Shops => self.shops,
            GrowthUsage::Industry => self.industry,
        }
    }

    pub fn toggle(&mut self, usage: GrowthUsage) {
        let on = match usage {
            GrowthUsage::Homes => &mut self.homes,
            GrowthUsage::Shops => &mut self.shops,
            GrowthUsage::Industry => &mut self.industry,
        };
        *on = !*on;
    }
}

/// Ecology program summary for growth HUD hints (CDR-B-GROWTH-HUD-VEG-001).
#[derive(Resource, Debug, Default, Clone)]
pub struct EcologyGrowthHint {
    pub program_chunks: u32,
    pub unique_presets: u32,
    pub topology_kind_count: u32,
}

pub fn sync_ecology_growth_hint(
    programs: Query<&LandscapeProgramOnChunk>,
    mut hint: ResMut<EcologyGrowthHint>,
) {
    let mut presets = std::collections::BTreeSet::new();
    let mut kinds = std::collections::BTreeSet::new();
    let mut count = 0u32;
    for program in &programs {
        count = count.saturating_add(1);
        presets.insert(program.preset_id.clone());
        for kind in &program.evaluation.topology_kinds {
            kinds.insert(kind.clone());
        }
    }
    hint.program_chunks = count;
    hint.unique_presets = presets.len() as u32;
    hint.topology_kind_count = kinds.len() as u32;
}

#[cfg(test)]
mod growth_hud_tests {
    use super::*;

    #[test]
    fn growth_layers_start_off_and_switch_alone() {
        let mut lens = GrowthLensState::default();
        assert!(GrowthUsage::ALL.iter().all(|u| !lens.shows(*u)));
        lens.toggle(GrowthUsage::Shops);
        assert!(lens.shops && !lens.homes && !lens.industry);
        lens.toggle(GrowthUsage::Shops);
        assert_eq!(lens, GrowthLensState::default());
    }
}
