//! Fire Control drawer — Strike Package planner (PLAN-FIRE-MISSION-CONTROL-v1).
//! Presentation only: reads [`FireControlSnapshotRes`], writes [`StrikePackageIntentQueue`].

mod panel;
mod targeting;

pub use panel::FireControlPanelPlugin;
pub use targeting::FireControlTargetingPlugin;

use bevy::prelude::*;

pub struct FireControlUiPlugin;

impl Plugin for FireControlUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((FireControlPanelPlugin, FireControlTargetingPlugin));
    }
}
