//! Site / plant info card (Bevy UI): for the focused site, shows build progress and the material
//! bill while it is being built, and once operational its production rate, workforce and power
//! (with the town / grid they come from), input and output buffers and every reason output is
//! held back. Presentation only: the text comes from `economy::facility_report`.
//!
//! Focus: the logistics focus (`HudLogisticsFocus`: map pick or the F9 cycle).
//!
//! One card per focused site: a dam's operations section is a child of this card
//! (`dam_ops_card`), not a second card on top of it. The card moves by dragging it anywhere and
//! reopens where the player left it ([`crate::gui::hud::panel_drag::HudCardPlacements`]).

use crate::gui::style::widgets::{button_node, UiButton, UiButtonLabel, UiButtonVariant};
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::{Activate, Button};

use crate::gui::hud::panel_drag::HudCardPlacements;
use crate::gui::hud::power_grid_copy::{add_site_voltage, SiteSupply};

use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::facility_inputs::FacilityInputs;
use crate::economy::facility_report::{facility_report_lines, GridFeed};
use crate::economy::logistics::orders::construction_demand::{
    manifest_material, site_accepts_materials, CONSTRUCTION_MATERIALS,
};
use crate::economy::logistics::orders::plugin::{LogisticsOrderSiteId, LogisticsOrdersSnapshotRes};
use crate::economy::shortage_hint::shortage_lines;
use crate::economy::resource_flow::{FacilityFlowState, ResourceFlowNode};
use crate::entities::production::power::{PowerFlowBook, PowerPlant, PowerRatings};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::construction::{
    refit_change_lines, site_damage_card_line, BuildingDefinitionRegistry, DamBody,
    DestructibleDamage, SiteColumnIntegrity, SiteStageProgress, SiteUpgradeBook, SiteUpgradeKind,
    SiteUpgradeQueue, SiteUpgradeRequest,
};
use crate::ai::faction::LocalPlayerOwner;
use crate::strategic::{
    ConstructionSite, SiteMaterialStarved, SitePackagePin, SiteRecallNote, SiteResourceManifest,
};
use crate::systems::fire::{SiteFireStage, SiteFireState};
use crate::systems::water::{FloodSiteReadinessBook, SurfaceWaterField, FLOOD_ROUTE_DEPTH_M};

#[derive(Component)]
pub struct FacilityInfoCardRoot;

#[derive(Component)]
pub struct FacilityInfoCardText;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LookUpdateButton {
    site: Entity,
    from_revision: u32,
    to_revision: u32,
}

#[derive(Component, Clone, PartialEq, Eq)]
pub(crate) struct RefitButton {
    site: Entity,
    from_revision: u32,
    to_revision: u32,
    to_catalog: String,
}

/// Material the focused building site waits for that the player has none of anywhere.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct HudSiteShortage {
    pub site: Option<Entity>,
    pub lines: Vec<String>,
}

/// Sole writer of [`HudSiteShortage`].
pub fn sync_site_shortage_system(
    focus: Res<HudLogisticsFocus>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    catalog: Option<Res<BuildingDefinitionRegistry>>,
    sites: Query<(&ConstructionSite, &SiteResourceManifest, &LogisticsOrderSiteId)>,
    mut shortage: ResMut<HudSiteShortage>,
) {
    let next = focus
        .tracked_entity
        .zip(snapshot)
        .and_then(|(e, snapshot)| {
            let (site, manifest, id) = sites.get(e).ok()?;
            let owner = snapshot.0.site(id.0).filter(|_| site_accepts_materials(site.phase))?.owner;
            let missing: Vec<(String, f32)> = CONSTRUCTION_MATERIALS
                .iter()
                .map(|&tag| {
                    let (required, delivered) = manifest_material(manifest, tag);
                    (tag.to_owned(), required - delivered)
                })
                .collect();
            let lines = shortage_lines(&snapshot.0, catalog.as_deref(), owner, &missing);
            Some(HudSiteShortage { site: Some(e), lines })
        })
        .unwrap_or_default();
    if *shortage != next {
        *shortage = next;
    }
}

/// What the focused power plant sends to the grid, or the voltage the focused site gets from it.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct HudGridFeed(pub Option<GridFeed>, pub Option<SiteSupply>);

/// Sole writer of [`HudGridFeed`].
pub fn sync_grid_feed_system(
    focus: Res<HudLogisticsFocus>,
    flow: Option<Res<PowerFlowBook>>,
    plants: Query<&PowerPlant>,
    ratings: Option<Res<PowerRatings>>,
    mut feed: ResMut<HudGridFeed>,
) {
    let next = focus.tracked_entity.and_then(|e| {
        let plant = plants.get(e).ok()?;
        let on_grid = flow.as_deref().and_then(|f| f.building(e)).filter(|b| b.island.is_some());
        Some(GridFeed {
            connected: on_grid.is_some(),
            sent_mw: on_grid.map_or(0.0, |b| b.dispatched_mw),
            available_mw: plant.current_output,
            rated_mw: plant.max_output,
        })
    });
    let supply = focus.tracked_entity.zip(flow.as_deref()).zip(ratings.as_deref()).and_then(|((e, flow), ratings)| {
        let (voltage, site) = (*flow.site_voltage.get(&e)?, flow.building(e)?);
        let low = voltage.share < ratings.voltage.brownout;
        Some(SiteSupply { voltage, low, stopped: low && !site.shed && site.served_mw <= f32::EPSILON, shed: site.shed })
    });
    let next = HudGridFeed(next, supply);
    if *feed != next {
        *feed = next;
    }
}

/// Default distance of the card from the window's top-right corner (logical px).
const CARD_ANCHOR_RIGHT_TOP: Vec2 = Vec2::new(12.0, 120.0);

#[allow(clippy::type_complexity)]
pub(crate) fn sync_facility_info_card_system(
    mut commands: Commands,
    focus: (Res<HudLogisticsFocus>, Option<Res<HudSiteShortage>>, Option<Res<HudGridFeed>>),
    sites: (
        Query<(
        &ConstructionSite,
        Option<&BuildingDefinitionRef>,
        Option<&SiteStageProgress>,
        Option<&SiteResourceManifest>,
        Option<&SiteMaterialStarved>,
        Option<&ResourceFlowNode>,
        Option<&FacilityFlowState>,
        Option<&FacilityInputs>,
        Option<&DamBody>,
        Option<&DestructibleDamage>,
        Option<&SiteColumnIntegrity>,
        Option<&SiteFireState>,
        Option<&crate::strategic::SiteFootprint>,
        Option<&SitePackagePin>,
        Option<&SiteRecallNote>,
        )>,
        Query<&crate::economy::logistics::orders::LogisticsOrderSite, Without<ConstructionSite>>,
    ),
    player_owner: Option<Res<LocalPlayerOwner>>,
    water: (Option<Res<SurfaceWaterField>>, Option<Res<FloodSiteReadinessBook>>),
    refits: (Option<Res<BuildingDefinitionRegistry>>, Option<Res<SiteUpgradeBook>>, Option<Res<crate::construction::SiteAdditionBook>>),
    card: (
        Query<Entity, With<FacilityInfoCardRoot>>,
        Query<&mut Text, With<FacilityInfoCardText>>,
        Query<(Entity, &LookUpdateButton)>,
        Query<(Entity, &RefitButton)>,
    ),
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>, Res<HudCardPlacements>),
) {
    let (palette, mono, placements) = style;
    let (focus, shortage, grid) = focus;
    let supply = grid.as_ref().and_then(|g| g.1);
    let grid = grid.and_then(|g| g.0);
    let (field, flooding) = water;
    let (sites, other_sites) = sites;
    let (registry, upgrades, additions) = refits;
    let (roots, mut texts, buttons, refit_buttons) = card;
    let mut action = None;
    let mut refit_actions: Vec<RefitButton> = Vec::new();
    let breach = field.as_deref().map(|f| f.breach_flow_m3s).unwrap_or(0.0);
    let lines = focus
        .tracked_entity
        .and_then(|e| sites.get(e).ok().map(|site| (e, site)))
        .map(|(entity, (site, def, stage, manifest, starved, node, state, inputs, dam, dmg, cols, fire, footprint, pin, recall))| {
            // Catalog buildings by their row id; sites without one (towns, bases a map or a
            // settlement places) by what they are, not a bare "site".
            let id = def.map_or_else(
                || crate::gui::hud::validation_feedback::site_archetype_operational_name(site.archetype),
                |d| d.catalog_id.as_str(),
            );
            let mut lines =
                facility_report_lines(id, site, stage, manifest, starved, node, state, inputs, grid.as_ref());
            if let Some(supply) = supply.filter(|_| site.phase.is_built()) {
                add_site_voltage(&mut lines, &supply);
            }
            if let Some(works) = additions.as_ref().and_then(|book| book.works_on(entity)) {
                let state = if works.supplied { "Building" } else { "Waiting for materials" };
                lines.push(format!("Plot works: {state} · {}", works.piece_id));
            } else if site.phase.is_built()
                && registry.as_ref().is_some_and(|r| !r.expansion_mask(id).is_empty())
            {
                lines.push("Edit plot to add equipment in the expansion yard.".into());
            }
            // A standing site with no production line: say what it gives its zone.
            if node.is_none() && site.phase == crate::strategic::SiteConstructionPhase::Operational {
                if let Some(line) = zone_role_line(crate::strategic::zone_emitter_for_archetype(site.archetype)) {
                    lines.push(line);
                }
            }
            // VD-D1: damage status from DamBody / DestructibleDamage (not construction phase alone).
            // An unbuilt dam has a DamBody from commit on, but no structure yet: its phase line
            // ("UnderConstruction N%") is the status, not "Operational — 100% integrity".
            if let Some(body) = dam.filter(|_| site.phase.is_built()) {
                let status = crate::construction::dam_structure_damage_read(body, breach);
                lines.insert(0, crate::construction::dam_damage_card_line(body, breach));
                let structure = (status != crate::construction::StructureDamageRead::Operational)
                    .then(|| dmg.map(|d| d.causes).unwrap_or_default());
                if let Some(line) = body.damage_cause_line(structure) {
                    lines.insert(1, line);
                }
                // Don't leave a misleading "operational" tag when the dam is breached/failed.
                if status != crate::construction::StructureDamageRead::Operational {
                    for line in &mut lines {
                        if line.contains(" - operational") {
                            *line = format!("{id} - {}", status.label().to_ascii_lowercase());
                        }
                    }
                }
            } else if dam.is_some() {
                // Under construction: the facility report's phase line already says so.
            } else if let Some(line) = site_damage_card_line(dmg, cols) {
                lines.insert(0, line);
                lines.insert(1, dmg.map(|d| d.causes).unwrap_or_default().line());
                if let Some(area) = cols.and_then(damaged_area_line) {
                    lines.insert(2, area);
                }
            }
            if let Some(s) = shortage.as_deref().filter(|s| s.site == Some(entity)) {
                lines.extend(s.lines.iter().cloned());
            }
            lines.extend(hazard_lines(fire, flooding.as_deref(), footprint.map_or(&[], |f| f.tiles.as_slice())));
            if let Some(note) = recall {
                lines.push(recall_line(note));
            }
            if let (Some(registry), Some(pin)) = (registry.as_deref(), pin) {
                if let Some(line) = withdrawal_line(registry, id, pin) {
                    lines.push(line);
                }
                let built = site.phase.is_built();
                let mine = player_owner.as_ref().and_then(|o| o.0) == Some(site.owner);
                let idle = upgrades.as_ref().is_some_and(|book| book.for_site(entity).is_none());
                // Free look update: a newer published revision of the same profile.
                if let Some(update) = registry.site_look_update(id, pin) {
                    if update.blocked.is_none() {
                        lines.push(format!("Revision {} available", update.revision));
                        if built && mine && idle {
                            lines.push("Free look update · same power, workers and access".into());
                            action = Some(LookUpdateButton {
                                site: entity,
                                from_revision: pin.package_revision,
                                to_revision: update.revision,
                            });
                        }
                    }
                }
                // Paid cross-profile refits: newer cross-profile revision, sibling, or replacement.
                for target in registry.site_refit_targets(id, pin) {
                    lines.extend(refit_change_lines(id, &target.to_catalog, target.to_revision, registry));
                    if built && mine && idle {
                        refit_actions.push(RefitButton {
                            site: entity,
                            from_revision: pin.package_revision,
                            to_revision: target.to_revision,
                            to_catalog: target.to_catalog.clone(),
                        });
                    }
                }
            }
            if let Some((target, reason)) = upgrades.as_ref().and_then(|book| book.last_refusal.as_ref()) {
                if *target == entity && pin.is_some() {
                    lines.push(format!("Update refused · {reason}"));
                }
            }
            // Intel floor: always report; mark foreign when local player owner is known and differs.
            if let Some(local) = player_owner.as_ref().and_then(|o| o.0) {
                if site.owner != local && site.owner != Entity::PLACEHOLDER {
                    lines.insert(0, "Intel: foreign / limited contact".into());
                }
            }
            lines
        })
        // Logistics sites that are not buildings (a scenario's freight yards, depots): a title
        // line so the card (and its yard / depot section) shows for them too.
        .or_else(|| {
            let s = other_sites.get(focus.tracked_entity?).ok()?;
            Some(vec![format!("{} — {}", s.name, s.role.label())])
        })
        .unwrap_or_default();

    if lines.is_empty() {
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    }
    let body = lines.join("\n");
    let root = roots.iter().next();
    let mut have_action = false;
    for (entity, button) in &buttons {
        if Some(*button) == action {
            have_action = true;
        } else {
            commands.entity(entity).despawn();
        }
    }
    if let (Some(root), Some(action), Some(palette), Some(mono)) = (root, action, palette.as_deref(), mono.as_deref()) {
        if !have_action {
            commands.entity(root).with_children(|card| {
                card.spawn((
                    Button,
                    UiButton::new(UiButtonVariant::Normal),
                    action,
                    button_node(),
                    BackgroundColor(palette.bevy_border_subtle()),
                    FocusPolicy::Block,
                ))
                .observe(request_look_update)
                .with_children(|button| {
                    button.spawn((
                        UiButtonLabel, Text::new(format!("Apply revision {}", action.to_revision)),
                        TextFont::from_font_size(11.5).with_font(mono.0.clone()),
                        TextColor(palette.bevy_primary_text()),
                    ));
                });
            });
        }
    }
    if let (Some(root), Some(palette), Some(mono)) = (root, palette.as_deref(), mono.as_deref()) {
        let mut have_refit = vec![false; refit_actions.len()];
        for (entity, button) in &refit_buttons {
            match refit_actions.iter().position(|r| r == button) {
                Some(i) => have_refit[i] = true,
                None => commands.entity(entity).despawn(),
            }
        }
        for (i, want) in refit_actions.iter().enumerate() {
            if have_refit[i] {
                continue;
            }
            let want = want.clone();
            let label = registry
                .as_deref()
                .and_then(|r| r.get(&want.to_catalog))
                .map(|d| format!("Refit to {}", d.display_name))
                .unwrap_or_else(|| format!("Refit to {}", want.to_catalog));
            commands.entity(root).with_children(|card| {
                card.spawn((
                    Button,
                    UiButton::new(UiButtonVariant::Normal),
                    want,
                    button_node(),
                    BackgroundColor(palette.bevy_border_subtle()),
                    FocusPolicy::Block,
                ))
                .observe(request_refit)
                .with_children(|button| {
                    button.spawn((
                        UiButtonLabel, Text::new(label),
                        TextFont::from_font_size(11.5).with_font(mono.0.clone()),
                        TextColor(palette.bevy_primary_text()),
                    ));
                });
            });
        }
    }
    if let Some(mut text) = texts.iter_mut().next() {
        if text.0 != body {
            text.0 = body;
        }
        return;
    }
    let (Some(palette), Some(mono)) = (palette, mono) else {
        return;
    };
    let (anchor, drag, right, top) = placements.card("site_card", CARD_ANCHOR_RIGHT_TOP);
    commands
        .spawn((
            FacilityInfoCardRoot,
            // A big plant lists more than fits, so the card scrolls inside the window.
            crate::gui::style::widgets::scroll_column_bundle(Node {
                position_type: PositionType::Absolute,
                top,
                right,
                width: Val::Px(380.0),
                max_height: Val::Vh(76.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                border_radius: BorderRadius::all(Val::Px(
                    crate::gui::style::UiSpacing::FRAME_RADIUS,
                )),
                ..default()
            }),
            anchor,
            drag,
            BackgroundColor(palette.bevy_hud_panel_fill()),
            BorderColor::all(palette.bevy_border_subtle()),
            FocusPolicy::Block,
            crate::gui::style::FloatingWindowRoot { focused: true },
            ZIndex(950),
        ))
        .with_children(|root| {
            root.spawn((
                FacilityInfoCardText,
                Text::new(body),
                TextFont::from_font_size(11.5).with_font(mono.0.clone()),
                TextColor(palette.bevy_primary_text()),
            ));
        });
}

fn request_look_update(
    event: On<Activate>,
    buttons: Query<&LookUpdateButton>,
    focus: Res<HudLogisticsFocus>,
    player_owner: Option<Res<LocalPlayerOwner>>,
    sites: Query<&ConstructionSite>,
    owners: Query<&crate::economy::logistics::orders::FactionSlot>,
    queue: Option<ResMut<SiteUpgradeQueue>>,
) {
    let (Ok(button), Some(mut queue)) = (buttons.get(event.entity), queue) else {
        return;
    };
    let Some(owner) = player_owner.and_then(|owner| owner.0) else {
        return;
    };
    if focus.tracked_entity == Some(button.site) && sites.get(button.site).is_ok_and(|site| site.owner == owner) {
        queue.requests.push(SiteUpgradeRequest {
            site: button.site,
            owner_slot: owners.get(owner).map_or(0, |slot| slot.0),
            kind: SiteUpgradeKind::LookUpdate {
                from_revision: button.from_revision,
                to_revision: button.to_revision,
            },
            to_catalog: None,
        });
    }
}

fn request_refit(
    event: On<Activate>,
    buttons: Query<&RefitButton>,
    focus: Res<HudLogisticsFocus>,
    player_owner: Option<Res<LocalPlayerOwner>>,
    sites: Query<&ConstructionSite>,
    owners: Query<&crate::economy::logistics::orders::FactionSlot>,
    queue: Option<ResMut<SiteUpgradeQueue>>,
) {
    let (Ok(button), Some(mut queue)) = (buttons.get(event.entity), queue) else {
        return;
    };
    let Some(owner) = player_owner.and_then(|owner| owner.0) else {
        return;
    };
    if focus.tracked_entity == Some(button.site) && sites.get(button.site).is_ok_and(|site| site.owner == owner) {
        queue.requests.push(SiteUpgradeRequest {
            site: button.site,
            owner_slot: owners.get(owner).map_or(0, |slot| slot.0),
            kind: SiteUpgradeKind::Refit {
                from_revision: button.from_revision,
                to_revision: button.to_revision,
            },
            to_catalog: Some(button.to_catalog.clone()),
        });
    }
}

fn withdrawal_line(
    registry: &BuildingDefinitionRegistry,
    catalog_id: &str,
    pin: &SitePackagePin,
) -> Option<String> {
    let package = crate::construction::building_definitions::studio_package_id(catalog_id);
    let revision = registry.variant_pins.get(package)?.revisions.iter()
        .find(|row| row.revision == pin.package_revision && row.status == "withdrawn")?;
    let reason = revision.reason.as_deref().unwrap_or("reason unavailable");
    Some(format!("Art updated · revision {} withdrawn ({reason})", revision.revision))
}

fn recall_line(note: &SiteRecallNote) -> String {
    format!("Revision {} recalled · revision {} applied ({})", note.from_revision, note.to_revision, note.reason)
}

// Fire integrity is site-wide. Flood depth describes current exposure, never a cause
// of permanent column loss. Keep both independent of the blast footprint.
fn hazard_lines(
    fire: Option<&SiteFireState>,
    flooding: Option<&FloodSiteReadinessBook>,
    tiles: &[IVec2],
) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(f) = fire.filter(|f| f.stage != SiteFireStage::Clear || f.integrity < 0.999) {
        lines.push(format!("Fire: {:?} · {:.0}% integrity", f.stage, f.integrity * 100.0));
    }
    if let Some(book) = flooding {
        let mut count = 0;
        let mut peak = 0.0_f32;
        for tile in tiles {
            let depth = book.depth_at(tile.x, tile.y);
            if depth > FLOOD_ROUTE_DEPTH_M {
                count += 1;
                peak = peak.max(depth);
            }
        }
        if count > 0 {
            lines.push(format!("Flood: {count}/{} tiles above {FLOOD_ROUTE_DEPTH_M} m · peak {peak:.2} m", tiles.len()));
        }
    }
    lines
}

/// Footprint tiles below full health (the threshold the building view hides equipment at, PK-0
/// origin rule) with their area. The cause has its own line. `None` when every tile is whole.
fn damaged_area_line(cols: &SiteColumnIntegrity) -> Option<String> {
    let hit = cols.columns.iter().filter(|c| **c < 0.999).count();
    if hit == 0 {
        return None;
    }
    let area_m2 = hit as f32 * TILE_AREA_M2;
    Some(format!(
        "Affected area: {hit} of {} tiles ({area_m2:.0} m²); equipment anchored there is out",
        cols.columns.len()
    ))
}

/// One 16 m gameplay tile in square metres.
const TILE_AREA_M2: f32 = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY
    * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// "Provides: …" from a site's zone emitter strengths (what an operational site stamps onto the
/// strategic overlay); `None` when it emits nothing.
fn zone_role_line(z: crate::strategic::ZoneEmitter) -> Option<String> {
    let parts: Vec<String> = [
        ("supply", z.supply_strength),
        ("fire control", z.fire_control_strength),
        ("sensor cover", z.sensor_strength),
        ("civil authority", z.civil_authority_strength),
    ]
    .into_iter()
    .filter(|(_, v)| *v > 0.0)
    .map(|(tag, v)| format!("{tag} {:.0}%", v * 100.0))
    .collect();
    (!parts.is_empty()).then(|| format!("Provides to its zone: {}", parts.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_status_identifies_the_withdrawal_and_applied_recall() {
        use crate::construction::building_definitions::{VariantPin, VariantRevision};
        let mut registry = BuildingDefinitionRegistry::default();
        registry.variant_pins.insert("role.variant".into(), VariantPin {
            live_profile_id: "role.variant-p1".into(),
            live_revision: 4,
            revisions: vec![VariantRevision {
                revision: 3,
                profile: 1,
                status: "withdrawn".into(),
                reason: Some("bad masks".into()),
                fix_revision: None,
            }],
            replaced_by: None,
        });
        let pin = SitePackagePin { package_revision: 3, recall_from: None, recall_reason: None };
        assert_eq!(
            withdrawal_line(&registry, "role.variant-p1", &pin).as_deref(),
            Some("Art updated · revision 3 withdrawn (bad masks)"),
        );
        let note = SiteRecallNote { from_revision: 2, to_revision: 3, reason: "blocked door".into() };
        assert_eq!(recall_line(&note), "Revision 2 recalled · revision 3 applied (blocked door)");
    }

    #[test]
    fn a_building_site_nobody_can_supply_says_so() {
        use crate::economy::logistics::orders::model::{OwnerId, SiteId};
        use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole, SiteRow};
        let snap = LogisticsOrdersSnapshot {
            sites: vec![SiteRow {
                id: SiteId(3),
                name: "site".into(),
                owner: OwnerId::PLAYER,
                role: SiteRole::Construction,
                world_xz: [0.0; 2],
                tile: [0; 2],
                stock: Vec::new(),
                priority: 8,
            }],
            ..Default::default()
        };
        let mut app = App::new();
        app.insert_resource(LogisticsOrdersSnapshotRes(snap))
            .init_resource::<HudLogisticsFocus>()
            .init_resource::<HudSiteShortage>()
            .add_systems(Update, sync_site_shortage_system);
        let site = app
            .world_mut()
            .spawn((
                ConstructionSite {
                    site_id: 1,
                    owner: Entity::PLACEHOLDER,
                    archetype: crate::strategic::SiteArchetype::Factory,
                    phase: crate::strategic::SiteConstructionPhase::Foundation,
                    operational_readiness: 0.0,
                },
                SiteResourceManifest { steel_required: 30.0, delivered_steel: 10.0, ..Default::default() },
                LogisticsOrderSiteId(SiteId(3)),
            ))
            .id();
        app.world_mut().resource_mut::<HudLogisticsFocus>().tracked_entity = Some(site);
        app.update();
        let shortage = app.world().resource::<HudSiteShortage>();
        assert_eq!(shortage.site, Some(site));
        assert!(shortage.lines.iter().any(|l| l.contains("any Steel left: 20 t missing")), "{:?}", shortage.lines);
    }

    #[test]
    fn hazards_are_independent_and_scoped_to_the_site() {
        let mut book = FloodSiteReadinessBook::dry(IVec2::ZERO, 10, 10);
        book.set(99, 8.0);
        book.set(0, FLOOD_ROUTE_DEPTH_M);
        let mut fire = SiteFireState::default();
        let tiles = [IVec2::ZERO, IVec2::X];
        assert!(hazard_lines(Some(&fire), Some(&book), &tiles).is_empty());
        fire.integrity = 0.75;
        book.set(1, 1.25);
        let lines = hazard_lines(Some(&fire), Some(&book), &tiles);
        assert!(lines[0].contains("75%"));
        assert!(lines[1].contains("1/2") && lines[1].contains("1.25 m"));
    }

    #[test]
    fn damaged_area_line_counts_tiles_and_area() {
        assert_eq!(damaged_area_line(&SiteColumnIntegrity::full(12)), None);
        let mut cols = SiteColumnIntegrity::full(12);
        cols.columns[0] = 0.5;
        cols.columns[3] = 0.0;
        cols.columns[7] = 0.998;
        let line = damaged_area_line(&cols).unwrap();
        assert!(line.starts_with("Affected area: 3 of 12 tiles (768 m²)"), "{line}");
        assert!(!line.contains("blast"), "the cause line says why: {line}");
    }
}
