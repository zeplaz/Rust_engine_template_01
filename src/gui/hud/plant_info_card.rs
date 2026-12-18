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

use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::gui::hud::panel_drag::HudCardPlacements;

use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::facility_inputs::FacilityInputs;
use crate::economy::facility_report::facility_report_lines;
use crate::economy::resource_flow::{FacilityFlowState, ResourceFlowNode};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::construction::{
    site_damage_card_line, DamBody, DestructibleDamage, SiteColumnIntegrity, SiteStageProgress,
};
use crate::ai::faction::LocalPlayerOwner;
use crate::strategic::{ConstructionSite, SiteMaterialStarved, SiteResourceManifest};
use crate::systems::fire::{SiteFireStage, SiteFireState};
use crate::systems::water::{FloodSiteReadinessBook, SurfaceWaterField, FLOOD_ROUTE_DEPTH_M};

#[derive(Component)]
pub struct FacilityInfoCardRoot;

#[derive(Component)]
pub struct FacilityInfoCardText;

/// Default distance of the card from the window's top-right corner (logical px).
const CARD_ANCHOR_RIGHT_TOP: Vec2 = Vec2::new(12.0, 120.0);

#[allow(clippy::type_complexity)]
pub fn sync_facility_info_card_system(
    mut commands: Commands,
    focus: Res<HudLogisticsFocus>,
    sites: Query<(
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
    )>,
    player_owner: Option<Res<LocalPlayerOwner>>,
    water: (Option<Res<SurfaceWaterField>>, Option<Res<FloodSiteReadinessBook>>),
    other_sites: Query<&crate::economy::logistics::orders::LogisticsOrderSite, Without<ConstructionSite>>,
    roots: Query<Entity, With<FacilityInfoCardRoot>>,
    mut texts: Query<&mut Text, With<FacilityInfoCardText>>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>, Res<HudCardPlacements>),
) {
    let (palette, mono, placements) = style;
    let (field, flooding) = water;
    let breach = field.as_deref().map(|f| f.breach_flow_m3s).unwrap_or(0.0);
    let lines = focus
        .tracked_entity
        .and_then(|e| sites.get(e).ok())
        .map(|(site, def, stage, manifest, starved, node, state, inputs, dam, dmg, cols, fire, footprint)| {
            // Catalog buildings by their row id; sites without one (towns, bases a map or a
            // settlement places) by what they are, not a bare "site".
            let id = def.map_or_else(
                || crate::gui::hud::validation_feedback::site_archetype_operational_name(site.archetype),
                |d| d.catalog_id.as_str(),
            );
            let mut lines =
                facility_report_lines(id, site, stage, manifest, starved, node, state, inputs);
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
                if let Some(area) = cols.and_then(damaged_area_line) {
                    lines.insert(1, area);
                }
            }
            lines.extend(hazard_lines(fire, flooding.as_deref(), footprint.map_or(&[], |f| f.tiles.as_slice())));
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
            Node {
                position_type: PositionType::Absolute,
                top,
                right,
                width: Val::Px(380.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                border_radius: BorderRadius::all(Val::Px(
                    crate::gui::style::UiSpacing::FRAME_RADIUS,
                )),
                ..default()
            },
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
            if let Some(&depth) = book.depth_by_tile.get(&(tile.x, tile.y)) {
                if depth > FLOOD_ROUTE_DEPTH_M {
                    count += 1;
                    peak = peak.max(depth);
                }
            }
        }
        if count > 0 {
            lines.push(format!("Flood: {count}/{} tiles above {FLOOD_ROUTE_DEPTH_M} m · peak {peak:.2} m", tiles.len()));
        }
    }
    lines
}

/// Footprint tiles below full health (the threshold the building view hides equipment at, PK-0
/// origin rule) with their area, and the cause: column integrity has one writer, the blast
/// carve. `None` when every tile is whole.
fn damaged_area_line(cols: &SiteColumnIntegrity) -> Option<String> {
    let hit = cols.columns.iter().filter(|c| **c < 0.999).count();
    if hit == 0 {
        return None;
    }
    let area_m2 = hit as f32 * TILE_AREA_M2;
    Some(format!(
        "Affected area: {hit} of {} tiles ({area_m2:.0} m²) - blast damage; equipment anchored there is out",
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
    fn hazards_are_independent_and_scoped_to_the_site() {
        let mut book = FloodSiteReadinessBook::default();
        book.depth_by_tile.insert((9, 9), 8.0);
        book.depth_by_tile.insert((0, 0), FLOOD_ROUTE_DEPTH_M);
        let mut fire = SiteFireState::default();
        let tiles = [IVec2::ZERO, IVec2::X];
        assert!(hazard_lines(Some(&fire), Some(&book), &tiles).is_empty());
        fire.integrity = 0.75;
        book.depth_by_tile.insert((1, 0), 1.25);
        let lines = hazard_lines(Some(&fire), Some(&book), &tiles);
        assert!(lines[0].contains("75%"));
        assert!(lines[1].contains("1/2") && lines[1].contains("1.25 m"));
    }

    #[test]
    fn damaged_area_line_counts_tiles_area_and_cause() {
        assert_eq!(damaged_area_line(&SiteColumnIntegrity::full(12)), None);
        let mut cols = SiteColumnIntegrity::full(12);
        cols.columns[0] = 0.5;
        cols.columns[3] = 0.0;
        cols.columns[7] = 0.998;
        let line = damaged_area_line(&cols).unwrap();
        assert!(line.starts_with("Affected area: 3 of 12 tiles (768 m²)"), "{line}");
        assert!(line.contains("blast damage"), "{line}");
    }
}
