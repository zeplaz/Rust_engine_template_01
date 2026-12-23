//! What a map click or box-drag selects: everything, only buildings, only civilian things
//! (trucks and other vehicles), or only military formations. A strip of four buttons on the map
//! and the `selection_filter_cycle` key switch it.
//!
//! The front controls own the drag box and the formation selection
//! ([`crate::gui::front_controls`]); they publish each finished box ([`FrontDragBox::completed`]).
//! This module turns that box (and clicks) into the other selections, one domain each:
//! - buildings → [`SelectedSites`] + the site card focus ([`HudLogisticsFocus`]);
//! - civilian → [`SelectedVehicles`] + the vehicle card ([`HudVehicleFocus`]);
//! - military off → the formation selection is cleared.
//!
//! Presentation only: nothing here writes sim truth.

use bevy::prelude::*;

use crate::construction::ActiveBuildTool;
use crate::economy::logistics::orders::model::VehicleId;
use crate::gui::front_controls::{build_tool_blocks_front_orders, FrontDragBox, FrontMapCursor, SelectedFormation};
use crate::gui::hud::power_node_hover::footprint_contains_tile;
use crate::gui::hud::simulation_pointer_gate::{simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::presentation::truck_view::TruckPresentation;
use crate::strategic::{ConstructionSite, SiteFootprint};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// What the map selects.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionFilter {
    #[default]
    All,
    Buildings,
    Civilian,
    Military,
}

impl SelectionFilter {
    pub const ALL: [SelectionFilter; 4] =
        [SelectionFilter::All, SelectionFilter::Buildings, SelectionFilter::Civilian, SelectionFilter::Military];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            SelectionFilter::All => "All",
            SelectionFilter::Buildings => "Buildings",
            SelectionFilter::Civilian => "Civilian",
            SelectionFilter::Military => "Military",
        }
    }

    #[must_use]
    pub fn buildings(self) -> bool {
        matches!(self, SelectionFilter::All | SelectionFilter::Buildings)
    }

    #[must_use]
    pub fn civilian(self) -> bool {
        matches!(self, SelectionFilter::All | SelectionFilter::Civilian)
    }

    #[must_use]
    pub fn military(self) -> bool {
        matches!(self, SelectionFilter::All | SelectionFilter::Military)
    }

    #[must_use]
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|f| *f == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Sites in the last box selection (the first one is the site card's focus).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct SelectedSites(pub Vec<Entity>);

/// Vehicles in the last selection (the first one is the vehicle card's focus).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct SelectedVehicles(pub Vec<VehicleId>);

/// The vehicle the vehicle card shows.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct HudVehicleFocus(pub Option<VehicleId>);

/// A truck within this many tiles of a click is picked (at least; see [`vehicle_pick_radius`]).
const VEHICLE_PICK_TILES: f32 = 0.8;
/// ...and within this many screen pixels, so a truck is clickable when zoomed out, and in the 3D
/// view a click on its roof (whose ground hit lands a little behind it) still counts.
const VEHICLE_PICK_PX: f32 = 14.0;

/// Pick radius in tiles at the current zoom (`px_per_tile` from [`FrontMapCursor`]).
#[must_use]
pub fn vehicle_pick_radius(px_per_tile: f32) -> f32 {
    VEHICLE_PICK_TILES.max(VEHICLE_PICK_PX / px_per_tile.max(1e-3))
}

/// Sites with any footprint tile inside the tile box `lo..=hi`.
#[must_use]
pub fn sites_in_box(sites: &[(Entity, &SiteFootprint)], lo: Vec2, hi: Vec2) -> Vec<Entity> {
    let (l, h) = (lo.floor().as_ivec2(), hi.floor().as_ivec2());
    let mut out: Vec<Entity> = sites
        .iter()
        .filter(|(_, fp)| fp.tiles.iter().any(|t| t.x >= l.x && t.x <= h.x && t.y >= l.y && t.y <= h.y))
        .map(|(e, _)| *e)
        .collect();
    out.sort();
    out
}

/// Vehicles (tile position) inside the tile box.
#[must_use]
pub fn vehicles_in_box(vehicles: &[(VehicleId, Vec2)], lo: Vec2, hi: Vec2) -> Vec<VehicleId> {
    let mut out: Vec<VehicleId> = vehicles
        .iter()
        .filter(|(_, p)| p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y)
        .map(|(id, _)| *id)
        .collect();
    out.sort_by_key(|id| id.0);
    out
}

/// Nearest vehicle to `at` within `radius` tiles.
#[must_use]
pub fn vehicle_at(vehicles: &[(VehicleId, Vec2)], at: Vec2, radius: f32) -> Option<VehicleId> {
    vehicles
        .iter()
        .map(|(id, p)| (*id, p.distance(at)))
        .filter(|(_, d)| *d <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0 .0.cmp(&b.0 .0)))
        .map(|(id, _)| id)
}

fn truck_tiles(trucks: &Query<(&TruckPresentation, &Transform), Without<crate::presentation::InDepotShed>>) -> Vec<(VehicleId, Vec2)> {
    trucks
        .iter()
        .map(|(t, tf)| (t.vehicle_id, tf.translation.truncate() / TILE_METRES_GAMEPLAY))
        .collect()
}

/// The `selection_filter_cycle` key steps All → Buildings → Civilian → Military.
pub fn cycle_selection_filter_system(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<crate::gui::InputBindings>,
    mut filter: ResMut<SelectionFilter>,
) {
    if keys.just_pressed(bindings.selection_filter_cycle) {
        *filter = filter.next();
    }
}

/// Military off: drop whatever formations the front controls selected.
pub fn apply_selection_filter_to_formations_system(filter: Res<SelectionFilter>, mut selected: ResMut<SelectedFormation>) {
    if !filter.military() && !selected.0.is_empty() {
        selected.set(Vec::new());
    }
}

/// A finished box selects the sites in it (buildings allowed); the first is focused.
pub fn box_select_sites_system(
    filter: Res<SelectionFilter>,
    drag: Res<FrontDragBox>,
    sites: Query<(Entity, &SiteFootprint), With<ConstructionSite>>,
    mut selected: ResMut<SelectedSites>,
    mut focus: ResMut<HudLogisticsFocus>,
) {
    let Some((lo, hi, extend)) = drag.completed else {
        return;
    };
    if !filter.buildings() {
        return;
    }
    let list: Vec<(Entity, &SiteFootprint)> = sites.iter().collect();
    let mut v = sites_in_box(&list, lo, hi);
    if extend {
        v.extend(selected.0.iter().copied());
        v.sort();
        v.dedup();
    }
    focus.tracked_entity = v.first().copied();
    selected.0 = v;
}

/// A finished box selects the vehicles in it (civilian allowed); the first one gets the card.
pub fn box_select_vehicles_system(
    filter: Res<SelectionFilter>,
    drag: Res<FrontDragBox>,
    trucks: Query<(&TruckPresentation, &Transform), Without<crate::presentation::InDepotShed>>,
    mut selected: ResMut<SelectedVehicles>,
    mut focus: ResMut<HudVehicleFocus>,
) {
    let Some((lo, hi, extend)) = drag.completed else {
        return;
    };
    if !filter.civilian() {
        return;
    }
    let mut v = vehicles_in_box(&truck_tiles(&trucks), lo, hi);
    if extend {
        v.extend(selected.0.iter().copied());
        v.sort_by_key(|id| id.0);
        v.dedup();
    }
    focus.0 = v.first().copied();
    selected.0 = v;
}

/// Click on a truck (civilian allowed) → vehicle card; a click elsewhere closes it.
pub fn click_pick_vehicle_system(
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    filter: Res<SelectionFilter>,
    tool: Option<Res<ActiveBuildTool>>,
    gate: Option<Res<SimulationMapPointerGate>>,
    trucks: Query<(&TruckPresentation, &Transform), Without<crate::presentation::InDepotShed>>,
    mut focus: ResMut<HudVehicleFocus>,
) {
    if !buttons.just_released(MouseButton::Left) || !cursor.free {
        return;
    }
    if simulation_tool_pointer(gate.as_deref()) != SimulationToolPointer::Free
        || build_tool_blocks_front_orders(tool.as_deref())
    {
        return;
    }
    let Some(at) = cursor.xy else {
        return;
    };
    let radius = vehicle_pick_radius(cursor.px_per_tile);
    let hit = if filter.civilian() { vehicle_at(&truck_tiles(&trucks), at, radius) } else { None };
    if focus.0 != hit {
        focus.0 = hit;
    }
}

/// Click near a freight yard that is not a building (scenario yards), on a depot's truck yard or on
/// a road works drop-off yard: focus that site (buildings allowed). Runs after the footprint pick, which clears the focus on a
/// miss.
pub fn click_pick_yard_system(
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    filter: Res<SelectionFilter>,
    gate: Option<Res<SimulationMapPointerGate>>,
    yards: Query<
        (
            Entity,
            &crate::economy::logistics::orders::LogisticsOrderSite,
            Option<&Transform>,
            Option<&crate::construction::site_staging::DepotYard>,
            Option<&crate::construction::site_staging::SiteStagingArea>,
        ),
        Without<ConstructionSite>,
    >,
    mut focus: ResMut<HudLogisticsFocus>,
) {
    if !buttons.just_released(MouseButton::Left) || !cursor.free || !filter.buildings() || focus.tracked_entity.is_some() {
        return;
    }
    if simulation_tool_pointer(gate.as_deref()) != SimulationToolPointer::Free {
        return;
    }
    let Some(at) = cursor.xy else {
        return;
    };
    // A depot's truck yard (its kerb included) or a works yard: a click on the lot selects its site.
    let tile = at.floor().as_ivec2();
    let lot = yards
        .iter()
        .find(|(_, _, _, lot, pad)| {
            lot.is_some_and(|l| l.contains(at, 0.1)) || pad.is_some_and(|p| p.tiles.contains(&tile))
        })
        .map(|(e, ..)| e);
    let hit = lot.or_else(|| {
        yards
            .iter()
            .filter(|(_, s, ..)| s.role == crate::economy::logistics::orders::snapshot::SiteRole::Yard)
            .filter_map(|(e, _, tf, ..)| Some((e, Vec2::new(tf?.translation.x, tf?.translation.z) / TILE_METRES_GAMEPLAY)))
            .filter(|(_, p)| p.distance(at) <= 2.5)
            .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
            .map(|(e, _)| e)
    });
    if hit.is_some() {
        focus.tracked_entity = hit;
    }
}

/// Does a click at `tile` focus a site? (buildings allowed, tile inside a footprint)
#[must_use]
pub fn site_click_allowed(filter: SelectionFilter, sites: &[(Entity, &SiteFootprint)], tile: IVec2) -> bool {
    filter.buildings() && sites.iter().any(|(_, fp)| footprint_contains_tile(fp, tile))
}

// ───────────────────────── Filter strip (play UI) ─────────────────────────

#[derive(Component)]
pub struct SelectionFilterStripRoot;

#[derive(Component, Clone, Copy)]
pub struct SelectionFilterButton(pub SelectionFilter);

/// Label inside a [`SelectionFilterButton`]; coloured accent when its filter is active.
#[derive(Component, Clone, Copy)]
pub struct SelectionFilterLabel(pub SelectionFilter);

/// Pinned top-right just under the ops strip: a small row of text buttons, no panel box, not
/// draggable. The minimap's default spot starts below it.
pub fn spawn_selection_filter_strip_system(
    mut commands: Commands,
    existing: Query<(), With<SelectionFilterStripRoot>>,
    palette: Option<Res<crate::gui::style::UiPalette>>,
    mono: Option<Res<crate::gui::style::CmdUiMonoFont>>,
) {
    if !existing.is_empty() {
        return;
    }
    let (Some(palette), Some(mono)) = (palette, mono) else {
        return;
    };
    use crate::gui::style::widgets::{UiTooltip, FONT_SMALL};
    let font = TextFont::from_font_size(FONT_SMALL).with_font(mono.0.clone());
    use crate::gui::style::UiSpacing;
    commands
        .spawn((
            SelectionFilterStripRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(UiSpacing::SPACE_MD),
                top: Val::Px(
                    crate::gui::in_game_hud::SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX
                        + UiSpacing::SPACE_XS,
                ),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(UiSpacing::SPACE_SM),
                padding: UiRect::axes(Val::Px(UiSpacing::SPACE_SM), Val::Px(UiSpacing::SPACE_XS)),
                border: UiRect::all(Val::Px(UiSpacing::FRAME_BORDER)),
                border_radius: BorderRadius::all(Val::Px(UiSpacing::FRAME_RADIUS)),
                ..default()
            },
            BackgroundColor(palette.bevy_hud_panel_fill().with_alpha(0.92)),
            BorderColor::all(palette.bevy_border_subtle()),
            bevy::ui::FocusPolicy::Block,
            ZIndex(940),
        ))
        .with_children(|row| {
            row.spawn((
                Text::new("Select"),
                font.clone(),
                TextColor(palette.bevy_text_muted()),
            ));
            for f in SelectionFilter::ALL {
                row.spawn((
                    bevy::ui_widgets::Button,
                    Node {
                        padding: UiRect::axes(Val::Px(UiSpacing::SPACE_XS), Val::Px(0.0)),
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    crate::gui::DeprecatedInteraction::default(),
                    SelectionFilterButton(f),
                    UiTooltip(format!(
                        "Click / box-drag selects {} (F4 cycles)",
                        f.label().to_lowercase()
                    )),
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new(f.label()),
                        font.clone(),
                        TextColor(palette.bevy_text_muted()),
                        SelectionFilterLabel(f),
                    ));
                });
            }
        });
}

/// Buttons set the filter; the active label is accent-coloured.
pub fn selection_filter_strip_system(
    mut filter: ResMut<SelectionFilter>,
    buttons: Query<(&crate::gui::DeprecatedInteraction, &SelectionFilterButton), Changed<crate::gui::DeprecatedInteraction>>,
    mut labels: Query<(&SelectionFilterLabel, &mut TextColor)>,
    palette: Option<Res<crate::gui::style::UiPalette>>,
) {
    for (i, b) in &buttons {
        if *i == crate::gui::DeprecatedInteraction::Pressed && *filter != b.0 {
            *filter = b.0;
        }
    }
    if let Some(palette) = palette.as_ref() {
        for (l, mut color) in &mut labels {
            let want = if l.0 == *filter { palette.bevy_accent_terminal() } else { palette.bevy_text_muted() };
            if color.0 != want {
                color.0 = want;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::LayerType;

    #[test]
    fn selection_systems_have_disjoint_queries() {
        use crate::gui::style::widgets::test_support::init_ok;
        init_ok(cycle_selection_filter_system);
        init_ok(apply_selection_filter_to_formations_system);
        init_ok(box_select_sites_system);
        init_ok(box_select_vehicles_system);
        init_ok(click_pick_vehicle_system);
        init_ok(click_pick_yard_system);
        init_ok(spawn_selection_filter_strip_system);
        init_ok(selection_filter_strip_system);
        init_ok(crate::gui::hud::vehicle_info_card::sync_vehicle_info_card_system);
        init_ok(crate::gui::hud::site_map_pick::map_pick_site_focus_system);
    }

    #[test]
    fn a_click_on_a_works_yard_selects_it() {
        use crate::construction::site_staging::SiteStagingArea;
        use crate::economy::logistics::orders::{model::OwnerId, snapshot::SiteRole, LogisticsOrderSite};
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<FrontMapCursor>()
            .init_resource::<SelectionFilter>()
            .init_resource::<HudLogisticsFocus>()
            .insert_resource(SimulationMapPointerGate { cursor_known: true, chrome_blocks: false, egui_blocks: false, ..Default::default() })
            .add_systems(Update, click_pick_yard_system);
        // Works yards have no Transform: only their pad says where they are.
        let yard = app
            .world_mut()
            .spawn((
                LogisticsOrderSite {
                    name: "Works 3".into(),
                    owner: OwnerId::PLAYER,
                    role: SiteRole::Construction,
                    position_m: None,
                },
                SiteStagingArea { tiles: vec![IVec2::new(4, 5), IVec2::new(5, 5)], centre: Vec2::new(5.0, 5.5) },
            ))
            .id();
        for (at, hit) in [(Vec2::new(5.4, 5.6), Some(yard)), (Vec2::new(6.2, 5.6), None)] {
            app.world_mut().resource_mut::<HudLogisticsFocus>().tracked_entity = None;
            let mut cursor = app.world_mut().resource_mut::<FrontMapCursor>();
            cursor.free = true;
            cursor.xy = Some(at);
            let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            buttons.press(MouseButton::Left);
            buttons.release(MouseButton::Left);
            app.update();
            assert_eq!(app.world().resource::<HudLogisticsFocus>().tracked_entity, hit, "click at {at}");
        }
    }

    #[test]
    fn filters_cover_their_kinds_and_cycle() {
        assert!(SelectionFilter::All.buildings() && SelectionFilter::All.civilian() && SelectionFilter::All.military());
        assert!(SelectionFilter::Buildings.buildings() && !SelectionFilter::Buildings.military());
        assert!(SelectionFilter::Civilian.civilian() && !SelectionFilter::Civilian.buildings());
        assert!(SelectionFilter::Military.military() && !SelectionFilter::Military.civilian());
        let mut f = SelectionFilter::All;
        for _ in 0..4 {
            f = f.next();
        }
        assert_eq!(f, SelectionFilter::All);
    }

    #[test]
    fn a_box_takes_the_sites_and_trucks_inside_it() {
        let a = SiteFootprint { tiles: vec![IVec2::new(2, 2), IVec2::new(3, 2)], layer: LayerType::Surface };
        let b = SiteFootprint { tiles: vec![IVec2::new(20, 20)], layer: LayerType::Surface };
        let (ea, eb) = (Entity::from_bits(1), Entity::from_bits(2));
        assert_eq!(sites_in_box(&[(ea, &a), (eb, &b)], Vec2::new(3.0, 0.0), Vec2::new(10.0, 10.0)), vec![ea]);
        let trucks = [(VehicleId(1), Vec2::new(5.0, 5.0)), (VehicleId(2), Vec2::new(50.0, 5.0))];
        assert_eq!(vehicles_in_box(&trucks, Vec2::ZERO, Vec2::splat(10.0)), vec![VehicleId(1)]);
        assert_eq!(vehicle_at(&trucks, Vec2::new(5.4, 5.3), 0.8), Some(VehicleId(1)));
        assert_eq!(vehicle_at(&trucks, Vec2::new(8.0, 5.0), 0.8), None);
        // Zoomed out (4 px per tile) the 14 px radius reaches 3.5 tiles; zoomed in, 0.8 holds.
        assert!((vehicle_pick_radius(4.0) - 3.5).abs() < 1e-4);
        assert!((vehicle_pick_radius(64.0) - 0.8).abs() < 1e-4);
        assert_eq!(vehicle_at(&trucks, Vec2::new(8.0, 5.0), vehicle_pick_radius(4.0)), Some(VehicleId(1)));
    }
}
