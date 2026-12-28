//! Repair window: the building the player opened it for, with its losses, price and time, then every
//! other damaged building, each with a button that puts its repair in the queue or stops it.
//! Presentation only: the buttons ask `construction::site_repair`, which bills, hauls and builds.

use bevy::prelude::*;

use crate::construction::{SiteRepairQueue, SiteUpgradeBook, SiteUpgradeQueue};
use crate::gui::hud::panel_drag::HudCardPlacements;
use crate::gui::hud::repair_card_section::{RepairKind, RepairSites, RepairView};
use crate::gui::style::widgets::{
    panel_bundle, spawn_button, spawn_header, spawn_note, spawn_section_header, ui_button_fired, UiButton,
    UiButtonVariant, UiKit, FONT_BODY, FONT_SMALL,
};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::DeprecatedInteraction;

/// Other damaged buildings listed at once.
const OTHERS_SHOWN: usize = 6;
/// Left of the site card (px in from the window's top-right corner).
const ANCHOR_RIGHT_TOP: Vec2 = Vec2::new(404.0, 120.0);

/// The building the window is open for.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RepairWindow(pub Option<Entity>);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepairWindowButton {
    Open(Entity),
    Close,
    Queue(Entity),
    Stop(Entity),
    QueueAll,
    RemoveRefit(Entity),
}

/// The window, for this content (built again when it changes; the texts are refreshed in place).
#[derive(Component, Clone, PartialEq, Eq)]
pub struct RepairWindowRoot {
    open_for: Entity,
    first: Option<(Entity, RepairKind)>,
    others: Vec<(Entity, RepairKind)>,
    more: usize,
    refits: Vec<Entity>,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct RepairWindowText(Entity);

/// The opened building in full, the others in one line.
fn row_text(v: &RepairView, full: bool) -> String {
    if full {
        format!("{}\n{}", v.brief, v.detail)
    } else {
        format!("{}: {}", v.name, v.brief)
    }
}

fn layout(open_for: Entity, rows: &[RepairView], upgrades: Option<&SiteUpgradeBook>) -> RepairWindowRoot {
    let key = |v: &RepairView| (v.site, v.kind);
    let others: Vec<_> = rows.iter().filter(|v| v.site != open_for).map(key).collect();
    let mut refits = Vec::new();
    if let Some(book) = upgrades {
        refits.extend(book.waiting.values().map(|w| w.target));
        refits.extend(book.works.values().filter(|w| matches!(w.kind, crate::construction::SiteUpgradeKind::Refit { .. })).map(|w| w.target));
    }
    RepairWindowRoot {
        open_for,
        first: rows.iter().find(|v| v.site == open_for).map(key),
        more: others.len().saturating_sub(OTHERS_SHOWN),
        others: others.into_iter().take(OTHERS_SHOWN).collect(),
        refits,
    }
}

fn spawn_row(parent: &mut ChildSpawnerCommands<'_>, kit: &UiKit, palette: &UiPalette, v: &RepairView, full: bool) {
    parent.spawn((
        RepairWindowText(v.site),
        Text::new(row_text(v, full)),
        kit.text_font(FONT_SMALL),
        TextColor(palette.bevy_primary_text()),
    ));
    let (label, variant, action) = if v.kind == RepairKind::UnderWay {
        ("Stop repair", UiButtonVariant::Normal, RepairWindowButton::Stop(v.site))
    } else {
        ("Queue repair", UiButtonVariant::Primary, RepairWindowButton::Queue(v.site))
    };
    spawn_button(parent, kit, label, UiButton::new(variant), action);
}

/// Spawn / remove / refresh the window.
pub fn sync_repair_window_system(
    mut commands: Commands,
    window: Res<RepairWindow>,
    damaged: RepairSites,
    roots: Query<(Entity, &RepairWindowRoot)>,
    mut texts: Query<(&RepairWindowText, &mut Text)>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>, Option<Res<HudCardPlacements>>),
    upgrades: Option<Res<SiteUpgradeBook>>,
) {
    let Some(open_for) = window.0 else {
        for (e, _) in &roots {
            commands.entity(e).despawn();
        }
        return;
    };
    let rows = damaged.all();
    let want = layout(open_for, &rows, upgrades.as_deref());
    if roots.iter().any(|(_, r)| *r == want) {
        for (row, mut text) in &mut texts {
            let Some(v) = rows.iter().find(|v| v.site == row.0) else { continue };
            let body = row_text(v, v.site == open_for);
            if text.0 != body {
                text.0 = body;
            }
        }
        return;
    }
    let (Some(palette), Some(mono), Some(placements)) = style else {
        return;
    };
    for (e, _) in &roots {
        commands.entity(e).despawn();
    }
    let kit = UiKit::new(&palette, mono.0.clone());
    let row = |site: Entity| rows.iter().find(|v| v.site == site);
    let (anchor, drag, right, top) = placements.card("repair_window", ANCHOR_RIGHT_TOP);
    let node = Node { position_type: PositionType::Absolute, right, top, width: Val::Px(380.0), ..default() };
    let offers = rows.iter().filter(|v| v.kind == RepairKind::Offer).count();
    commands.spawn((want.clone(), panel_bundle(&palette, node), anchor, drag, ZIndex(955))).with_children(|root| {
        spawn_header(root, &kit, "Repairs", (), Some(RepairWindowButton::Close));
        match want.first.and_then(|(site, _)| row(site)) {
            Some(v) => {
                root.spawn((Text::new(v.name.clone()), kit.text_font(FONT_BODY), TextColor(palette.bevy_primary_text())));
                spawn_row(root, &kit, &palette, v, true);
            }
            None => spawn_note(root, &kit, "Nothing left to repair here.", true, ()),
        }
        if !want.others.is_empty() {
            spawn_section_header(root, &kit, "Other damaged buildings");
            for v in want.others.iter().filter_map(|(site, _)| row(*site)) {
                spawn_row(root, &kit, &palette, v, false);
            }
        }
        if want.more > 0 {
            spawn_note(root, &kit, &format!("and {} more", want.more), true, ());
        }
        if offers > 1 {
            let label = format!("Queue all {offers} repairs");
            spawn_button(root, &kit, &label, UiButton::new(UiButtonVariant::Normal), RepairWindowButton::QueueAll);
        }
        if let Some(book) = upgrades.as_deref() {
            if !want.refits.is_empty() {
                spawn_section_header(root, &kit, "Refits");
                let mut waiting_for: Vec<(String, usize)> = Vec::new();
                for site in &want.refits {
                    let line = if let Some(wait) = book.waiting_for(*site) {
                        waiting_for.push((wait.shortage.clone(), 1));
                        format!("Waiting · {} · {}", wait.to_catalog, wait.shortage)
                    } else if let Some(works) = book.for_site(*site) {
                        let begun = works.bill.iter().any(|m| m.delivered > 0.0);
                        format!(
                            "{} · {} · {}",
                            works.to_catalog,
                            if begun { "deliveries begun" } else { "waiting for the first load" },
                            works.bill.iter().filter(|m| m.delivered + 1e-3 < m.needed).map(|m| m.cargo.as_str()).collect::<Vec<_>>().join(", ")
                        )
                    } else {
                        continue;
                    };
                    root.spawn((Text::new(line), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
                    spawn_button(root, &kit, "Remove refit", UiButton::new(UiButtonVariant::Normal), RepairWindowButton::RemoveRefit(*site));
                }
                for (shortage, _) in waiting_for {
                    let n = book.waiting.values().filter(|w| w.shortage == shortage).count();
                    if n > 1 {
                        spawn_note(root, &kit, &format!("{n} wait for the same material ({shortage})"), true, ());
                        break;
                    }
                }
            }
        }
    });
}

/// Opens and closes the window, and asks the repair owner.
pub fn repair_window_buttons_system(
    buttons: Query<(&DeprecatedInteraction, &UiButton, &RepairWindowButton), Changed<DeprecatedInteraction>>,
    damaged: RepairSites,
    mut window: ResMut<RepairWindow>,
    queue: Option<ResMut<SiteRepairQueue>>,
    upgrades: Option<ResMut<SiteUpgradeQueue>>,
) {
    let Some(action) = buttons.iter().find(|(i, b, _)| ui_button_fired(i, b)).map(|(_, _, a)| *a) else {
        return;
    };
    match action {
        RepairWindowButton::Open(site) => window.0 = Some(site),
        RepairWindowButton::Close => window.0 = None,
        RepairWindowButton::RemoveRefit(site) => {
            if let Some(mut upgrades) = upgrades {
                if !upgrades.cancel.contains(&site) {
                    upgrades.cancel.push(site);
                }
            }
        }
        RepairWindowButton::Queue(site) => {
            if let Some(mut queue) = queue {
                queue.enqueue(site);
            }
        }
        RepairWindowButton::Stop(site) => {
            if let Some(mut queue) = queue {
                queue.cancel.push(site);
            }
        }
        RepairWindowButton::QueueAll => {
            if let Some(mut queue) = queue {
                for v in damaged.all().iter().filter(|v| v.kind == RepairKind::Offer) {
                    queue.enqueue(v.site);
                }
            }
        }
    }
}

/// Esc closes the window. Backspace removes the first listed refit.
pub fn repair_window_escape_system(
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mut window: ResMut<RepairWindow>,
    upgrades: Option<Res<SiteUpgradeBook>>,
    queue: Option<ResMut<SiteUpgradeQueue>>,
) {
    let Some(mut keys) = keys else { return };
    if window.0.is_some() && keys.just_pressed(KeyCode::Escape) {
        keys.reset(KeyCode::Escape);
        window.0 = None;
        return;
    }
    if window.0.is_some() && keys.just_pressed(KeyCode::Backspace) {
        keys.reset(KeyCode::Backspace);
        if let (Some(book), Some(mut queue)) = (upgrades, queue) {
            if let Some(site) = book.waiting.values().map(|w| w.target).chain(book.works.values().map(|w| w.target)).next() {
                if !queue.cancel.contains(&site) {
                    queue.cancel.push(site);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::site_repair::order_site_repairs_system;
    use crate::construction::{DamBody, SiteColumnIntegrity, SiteRepairBook};
    use crate::gui::hud::plant_info_card::FacilityInfoCardRoot;
    use crate::gui::hud::repair_card_section::{sync_repair_card_section_system, RepairCardSection};
    use crate::gui::logistics_focus::HudLogisticsFocus;
    use crate::strategic::{ConstructionSite, LayerType, SiteArchetype, SiteConstructionPhase, SiteFootprint};

    fn site(app: &mut App, site_id: u64, columns: Vec<f32>) -> Entity {
        let tiles = (0..columns.len() as i32).map(|x| IVec2::new(x, site_id as i32)).collect();
        app.world_mut()
            .spawn((
                ConstructionSite {
                    site_id,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                SiteFootprint { tiles, layer: LayerType::Surface },
                SiteColumnIntegrity { columns },
            ))
            .id()
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<RepairWindow>()
            .init_resource::<SiteRepairBook>()
            .init_resource::<SiteRepairQueue>()
            .init_resource::<HudCardPlacements>()
            .init_resource::<HudLogisticsFocus>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(UiPalette::default())
            .insert_resource(CmdUiMonoFont(Handle::default()))
            .add_systems(
                Update,
                (
                    repair_window_escape_system,
                    repair_window_buttons_system,
                    order_site_repairs_system,
                    sync_repair_card_section_system,
                    sync_repair_window_system,
                )
                    .chain(),
            );
        app
    }

    fn press(app: &mut App, want: RepairWindowButton) {
        let mut q = app.world_mut().query::<(Entity, &RepairWindowButton)>();
        let e = q.iter(app.world()).find(|(_, b)| **b == want).unwrap_or_else(|| panic!("no {want:?}")).0;
        app.world_mut().entity_mut(e).insert(DeprecatedInteraction::Pressed);
        app.update();
    }

    fn all_text(app: &mut App) -> String {
        let mut q = app.world_mut().query::<&Text>();
        q.iter(app.world()).map(|t| t.0.as_str()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn the_card_button_opens_the_window_which_queues_and_stops_repairs() {
        let mut app = app();
        let hit = site(&mut app, 7, vec![1.0, 0.5]);
        let other = site(&mut app, 8, vec![0.0, 1.0]);
        let whole = site(&mut app, 9, vec![1.0, 1.0]);
        app.world_mut().resource_mut::<HudLogisticsFocus>().tracked_entity = Some(hit);
        // A card with a text and a long section, as on a dam.
        let card = app.world_mut().spawn((FacilityInfoCardRoot, Node::default())).id();
        let (text, dam_controls) = (app.world_mut().spawn(Node::default()).id(), app.world_mut().spawn(Node::default()).id());
        app.world_mut().entity_mut(card).add_children(&[text, dam_controls]);
        app.update();
        let under_text = app.world().get::<Children>(card).unwrap()[1];
        assert!(app.world().get::<RepairCardSection>(under_text).is_some(), "above the dam controls");
        assert!(app.world().resource::<SiteRepairBook>().jobs.is_empty(), "looking orders nothing");

        press(&mut app, RepairWindowButton::Open(hit));
        let text = all_text(&mut app);
        assert!(text.contains("Structure 25% lost") && text.contains("Repair costs"), "{text}");
        assert!(text.contains("Structure 50% lost") && text.contains("Queue all 2 repairs"), "{text}");

        press(&mut app, RepairWindowButton::Queue(hit));
        let book = app.world().resource::<SiteRepairBook>();
        assert_eq!(book.for_site(hit).unwrap().planned, 0.5);
        assert!(book.for_site(other).is_none());
        let text = all_text(&mut app);
        assert!(text.contains("Repair 0% done, waiting for materials") && text.contains("Delivered:"), "{text}");

        press(&mut app, RepairWindowButton::Stop(hit));
        assert!(app.world().resource::<SiteRepairBook>().for_site(hit).is_none());

        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        app.update();
        assert_eq!(app.world().resource::<RepairWindow>().0, None);
        let mut roots = app.world_mut().query::<&RepairWindowRoot>();
        assert_eq!(roots.iter(app.world()).count(), 0);

        press(&mut app, RepairWindowButton::Open(hit));
        press(&mut app, RepairWindowButton::QueueAll);
        let book = app.world().resource::<SiteRepairBook>();
        assert!(book.for_site(hit).is_some() && book.for_site(other).is_some() && book.for_site(whole).is_none());
    }

    #[test]
    fn a_dam_with_only_its_powerhouse_wrecked_can_be_queued() {
        let mut app = app();
        app.insert_resource(crate::construction::building_definitions::load_building_definitions_from_dir(
            crate::construction::building_definitions::default_buildings_dir(),
        ));
        let dam = site(&mut app, 3, vec![1.0; 8]);
        app.world_mut().entity_mut(dam).insert((
            crate::economy::activation::BuildingDefinitionRef { catalog_id: "dam_embankment_hydro_v1".into() },
            DamBody { powerhouse: true, powerhouse_integrity_01: 0.0, column_integrity: vec![1.0; 8], ..Default::default() },
        ));
        app.world_mut().resource_mut::<RepairWindow>().0 = Some(dam);
        app.update();
        let text = all_text(&mut app);
        assert!(text.contains("Powerhouse 100% lost") && !text.contains("Structure"), "{text}");
        press(&mut app, RepairWindowButton::Queue(dam));
        assert!(app.world().resource::<SiteRepairBook>().for_site(dam).is_some());
    }

    #[test]
    fn refits_are_listed_and_removed_by_button_or_backspace() {
        let mut app = app();
        app.init_resource::<SiteUpgradeBook>().init_resource::<SiteUpgradeQueue>();
        let hit = site(&mut app, 7, vec![1.0, 0.5]);
        app.world_mut().resource_mut::<SiteUpgradeBook>().waiting.insert(
            1,
            crate::construction::SiteUpgradeWait {
                id: 1,
                target: hit,
                kind: crate::construction::SiteUpgradeKind::Refit { from_revision: 1, to_revision: 2 },
                to_catalog: "plant-p2".into(),
                owner: crate::economy::logistics::orders::OwnerId::PLAYER,
                at: Vec2::ZERO,
                bill: vec![crate::construction::corridor_works::WorksMaterial {
                    cargo: "Steel".into(),
                    needed: 4.0,
                    delivered: 0.0,
                }],
                shortage: "waiting for Steel".into(),
            },
        );
        app.world_mut().resource_mut::<RepairWindow>().0 = Some(hit);
        app.update();
        let text = all_text(&mut app);
        assert!(text.contains("REFITS") && text.contains("waiting for Steel") && text.contains("Remove refit"), "{text}");
        press(&mut app, RepairWindowButton::RemoveRefit(hit));
        assert_eq!(app.world().resource::<SiteUpgradeQueue>().cancel, vec![hit]);

        app.world_mut().resource_mut::<SiteUpgradeQueue>().cancel.clear();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Backspace);
        app.update();
        assert_eq!(app.world().resource::<SiteUpgradeQueue>().cancel, vec![hit]);
    }
}
