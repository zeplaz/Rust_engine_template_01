//! Refinery operations section of the site card: feed grade, capacity, planned and measured
//! product output, per-unit equipment state and a plain-text outage explanation.
//! Presentation only: reads `RefineryOperation`, `StudioEquipmentState` and
//! `FlowProductionMeasurements`; writes nothing but its own UI nodes.

use bevy::prelude::*;

use crate::ai::faction::LocalPlayerOwner;
use crate::construction::studio_entrance::EquipmentSpecBook;
use crate::construction::studio_equipment_repair::{
    RepairJob, RepairJobState, StudioEquipmentAction, StudioEquipmentCommand, StudioEquipmentRepairBook,
};
use crate::construction::studio_equipment_state::{OperatingState, StudioEquipmentInstance, StudioEquipmentState};
use crate::construction::BuildingDefinitionRegistry;
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::petroleum_inventory::CrudeGrade;
use crate::economy::production_metrics::{FlowProductionMeasurements, RefineryLimit, RefineryTickMeasurement};
use crate::economy::refinery_operation::{
    compute_operation_with, preview_without, RefineryFeedRequest, RefineryOperation, RefineryProcessData, REFINERY_CATALOG_ID,
};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::widgets::{
    spawn_section_header, ui_button_fired, UiButton, UiButtonVariant, UiKit, UiTooltip, FONT_SMALL, GAP,
};
use crate::gui::DeprecatedInteraction;
use crate::strategic::ConstructionSite;

const MAX_UNIT_ROWS: usize = 12;
const PRODUCTS: [&str; 4] = ["Gasoline", "Diesel", "JetFuel", "Residue"];
const GRADES: [CrudeGrade; 4] = [CrudeGrade::LightSweet, CrudeGrade::LightSour, CrudeGrade::HeavySweet, CrudeGrade::HeavySour];

#[derive(Component)]
pub struct RefineryOpsSection(pub Entity);

#[derive(Component)]
pub struct RefineryOpsText;

/// Feed comparison and the selected-unit what-if for one site (presentation text only).
#[derive(Component)]
pub struct RefineryPreviewText(pub Entity);

/// Control rows of one site. Holds UI-only state: the selected unit and the signature of the
/// last built rows (rows are rebuilt only when it changes, so clicks are not eaten).
#[derive(Component)]
pub struct RefineryControls {
    pub site: Entity,
    pub selected: Option<String>,
    sig: Option<String>,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefineryFeedButton(pub CrudeGrade);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitControl {
    Select,
    Isolate,
    Restore,
    Repair,
}

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct RefineryUnitButton {
    pub instance_id: String,
    pub control: UnitControl,
}

/// One equipment instance as shown in the unit list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitView {
    pub piece_id: String,
    pub instance_id: String,
    pub state: OperatingState,
    /// Health in permille.
    pub health: u16,
    /// Plain-text repair progress when a job exists.
    pub repair: Option<String>,
}

/// "Repair: waiting for steel X, machinery Y" / "Repair: N work left".
#[must_use]
pub fn repair_job_line(job: &RepairJob) -> String {
    match job.state {
        RepairJobState::WaitingMaterials => format!(
            "Repair: waiting for steel {:.0}, machinery {:.0}",
            job.steel_needed.ceil(),
            job.machinery_needed.ceil()
        ),
        RepairJobState::Working => format!("Repair: {:.0} work left", job.remaining_work.ceil()),
    }
}

/// Local player may command a site unless a known local owner differs (same rule as the site card).
#[must_use]
pub fn is_local_site(site_owner: Entity, local: Option<Entity>) -> bool {
    local.is_none_or(|l| site_owner == l || site_owner == Entity::PLACEHOLDER)
}

fn pct(permille: u16) -> u16 {
    permille / 10
}

/// One line per grade: the shares it would give. `>` marks the current feed.
#[must_use]
pub fn feed_comparison_text(current: CrudeGrade, shares: &[(CrudeGrade, [u16; 4])]) -> String {
    shares
        .iter()
        .map(|(g, s)| {
            let mark = if *g == current { '>' } else { ' ' };
            format!("{mark}{}: Gasoline {} %, Diesel {} %, Jet {} %", grade_label(*g), pct(s[0]), pct(s[1]), pct(s[2]))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reversible one-unit-unavailable comparison.
#[must_use]
pub fn what_if_text(unit: &str, now: [u16; 4], without: [u16; 4]) -> String {
    format!(
        "If {unit} were offline: Gasoline {} %, Diesel {} %, Jet {} % (now {} / {} / {} %)",
        pct(without[0]),
        pct(without[1]),
        pct(without[2]),
        pct(now[0]),
        pct(now[1]),
        pct(now[2])
    )
}

fn grade_label(grade: CrudeGrade) -> &'static str {
    match grade {
        CrudeGrade::LightSweet => "Light sweet",
        CrudeGrade::LightSour => "Light sour",
        CrudeGrade::HeavySweet => "Heavy sweet",
        CrudeGrade::HeavySour => "Heavy sour",
    }
}

fn state_label(state: OperatingState) -> &'static str {
    match state {
        OperatingState::Online => "Online",
        OperatingState::Derated => "Derated",
        OperatingState::Offline => "Offline",
        OperatingState::Destroyed => "Destroyed",
        OperatingState::Isolated => "isolated",
    }
}

/// "hydro_cracker" -> "Hydro cracker".
#[must_use]
pub fn humanise(id: &str) -> String {
    let spaced = id.replace('_', " ");
    let mut chars = spaced.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

fn is_down(state: OperatingState) -> bool {
    matches!(state, OperatingState::Offline | OperatingState::Destroyed)
}

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// Pure text for the whole section. `measured` is `None` when no measurement exists for the site.
#[must_use]
pub fn refinery_ops_text(
    op: Option<&RefineryOperation>,
    units: &[UnitView],
    measured: Option<&RefineryTickMeasurement>,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(op) = op {
        lines.push(format!("Feed: {} · Capacity {} %", grade_label(op.feed), op.capacity_permille / 10));
        if op.shares_permille.iter().all(|s| *s == 0) {
            let why = if op.missing.is_empty() {
                "no process data".to_owned()
            } else {
                op.missing.iter().map(|m| m.replace('_', " ")).collect::<Vec<_>>().join(", ")
            };
            lines.push(format!("Stopped: {why}"));
        } else {
            if let Some(sample) = measured {
                let stages = sample.limiting_stages().map(|stage| match stage {
                    RefineryLimit::ProcessCapacity => "process capacity",
                    RefineryLimit::CrudeSupply => "crude supply",
                    RefineryLimit::Workforce => "workforce",
                    RefineryLimit::Power => "power",
                    RefineryLimit::OutputRoom => "output space",
                }.to_owned()).collect::<Vec<_>>();
                lines.push(format!("Tick {} processed {:.2} batches", sample.tick, sample.processed));
                lines.push(format!("Limited by {}", join_and(&stages)));
            } else {
                lines.push("Throughput measurement unavailable".to_owned());
            }
            for (index, (name, share)) in PRODUCTS.iter().zip(op.shares_permille).enumerate() {
                let out = measured
                    .map_or_else(|| "—".to_owned(), |sample| format!("{:.1}", sample.products[index]));
                lines.push(format!("{name}: plan {} % · last step {out}", share / 10));
            }
        }
    }
    let mut sorted: Vec<&UnitView> = units.iter().collect();
    sorted.sort_by(|a, b| a.instance_id.cmp(&b.instance_id));
    for unit in sorted.iter().take(MAX_UNIT_ROWS) {
        let mut row = format!("{} {} · {}", humanise(&unit.piece_id), unit.instance_id, state_label(unit.state));
        if unit.state != OperatingState::Online {
            row.push_str(&format!(" {} %", unit.health / 10));
        }
        lines.push(row);
        if let Some(job) = &unit.repair {
            lines.push(format!("  {job}"));
        }
    }
    if sorted.len() > MAX_UNIT_ROWS {
        lines.push(format!("+{} more", sorted.len() - MAX_UNIT_ROWS));
    }
    let down: Vec<String> = sorted
        .iter()
        .filter(|u| is_down(u.state))
        .map(|u| format!("{} {}", humanise(&u.piece_id), u.instance_id))
        .collect();
    if !down.is_empty() {
        let mut line = format!("{} offline.", join_and(&down));
        let affected: Vec<String> = op
            .map(|o| {
                PRODUCTS
                    .iter()
                    .zip(o.shares_permille)
                    .filter(|(name, share)| *share > 0 && **name != "Residue")
                    .map(|(name, _)| (*name).to_owned())
                    .collect()
            })
            .unwrap_or_default();
        if !affected.is_empty() {
            line.push_str(&format!(" {} output may be reduced. Repair or reroute feed.", join_and(&affected)));
        } else {
            line.push_str(" Repair it to restore capacity.");
        }
        lines.push(line);
    }
    lines.join("\n")
}

type SiteFilter = Or<(With<RefineryOperation>, With<StudioEquipmentState>)>;

fn focused_site(focus: &HudLogisticsFocus, sites: &Query<(), SiteFilter>) -> Option<Entity> {
    let e = focus.tracked_entity?;
    sites.get(e).ok().map(|()| e)
}

/// Spawn / remove the section inside the site card as refinery focus comes and goes.
pub fn sync_refinery_ops_section_system(
    mut commands: Commands,
    focus: Res<HudLogisticsFocus>,
    sites: Query<(), SiteFilter>,
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    sections: Query<(Entity, &RefineryOpsSection)>,
    palette: Option<Res<crate::gui::style::UiPalette>>,
    mono: Option<Res<crate::gui::style::CmdUiMonoFont>>,
) {
    let focused = focused_site(&focus, &sites);
    for (e, s) in &sections {
        if Some(s.0) != focused {
            commands.entity(e).despawn();
        }
    }
    let Some(site) = focused else {
        return;
    };
    if sections.iter().any(|(_, s)| s.0 == site) {
        return;
    }
    let (Ok(card), Some(palette), Some(mono)) = (card.single(), palette, mono) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    commands.entity(card).with_children(|root| {
        root.spawn((
            RefineryOpsSection(site),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(GAP),
                margin: UiRect::top(Val::Px(6.0)),
                padding: UiRect::top(Val::Px(6.0)),
                border: UiRect::top(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(palette.bevy_border_subtle()),
        ))
        .with_children(|sec| {
            spawn_section_header(sec, &kit, "REFINERY OPERATIONS");
            sec.spawn((RefineryOpsText, Text::new(""), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
            sec.spawn((
                RefineryControls { site, selected: None, sig: None },
                Node { width: Val::Percent(100.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(GAP), ..default() },
            ));
            sec.spawn((RefineryPreviewText(site), Text::new(""), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
        });
    });
}

/// Refresh the section text from sim state.
pub fn refresh_refinery_ops_text_system(
    sections: Query<(&RefineryOpsSection, &Children)>,
    sites: Query<(Option<&RefineryOperation>, Option<&StudioEquipmentState>, &BuildingDefinitionRef)>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    measurements: Option<Res<FlowProductionMeasurements>>,
    repairs: Option<Res<StudioEquipmentRepairBook>>,
    mut texts: Query<&mut Text, With<RefineryOpsText>>,
) {
    for (section, children) in &sections {
        let Ok((op, state, def_ref)) = sites.get(section.0) else {
            continue;
        };
        let pieces = registry.as_deref().map_or(&[][..], |r| r.equipment_instances(&def_ref.catalog_id));
        let units: Vec<UnitView> = state
            .map(|s| {
                s.instances()
                    .map(|(id, health)| UnitView {
                        piece_id: pieces.iter().find(|p| p.instance_id == id).map_or_else(|| "unit".to_owned(), |p| p.piece_id.clone()),
                        instance_id: id.to_owned(),
                        state: s.operating(id).unwrap_or(OperatingState::Destroyed),
                        health,
                        repair: repairs.as_deref().and_then(|b| b.job(section.0, id)).map(repair_job_line),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let measured = measurements.as_deref().and_then(|m| m.refinery_by_entity.get(&section.0));
        let body = refinery_ops_text(op, &units, measured);
        for child in children.iter() {
            if let Ok(mut t) = texts.get_mut(child) {
                if t.0 != body {
                    t.0 = body.clone();
                }
            }
        }
    }
}

/// Feed comparison (all four grades) and the selected-unit what-if. Read-only what-if math.
pub fn refresh_refinery_preview_system(
    controls: Query<&RefineryControls>,
    mut previews: Query<(&RefineryPreviewText, &mut Text)>,
    sites: Query<(Option<&RefineryOperation>, Option<&StudioEquipmentState>, &BuildingDefinitionRef)>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    data: Option<Res<RefineryProcessData>>,
    specs: Option<Res<EquipmentSpecBook>>,
) {
    let Some(data) = data else {
        return;
    };
    let kit = specs.as_deref().and_then(|s| s.kit_stages(REFINERY_CATALOG_ID));
    for (preview, mut text) in &mut previews {
        let Ok((op, state, def_ref)) = sites.get(preview.0) else {
            continue;
        };
        let instances: &[StudioEquipmentInstance] =
            registry.as_deref().map_or(&[][..], |r| r.equipment_instances(&def_ref.catalog_id));
        let equipment = state.map(|s| (s, instances));
        let current = op.map_or(CrudeGrade::LightSweet, |o| o.feed);
        let shares: Vec<(CrudeGrade, [u16; 4])> =
            GRADES.iter().map(|g| (*g, compute_operation_with(&data, *g, kit, equipment, None).shares_permille)).collect();
        let mut body = feed_comparison_text(current, &shares);
        let selected = controls.iter().find(|c| c.site == preview.0).and_then(|c| c.selected.as_deref());
        if let (Some(id), Some(now)) = (selected, shares.iter().find(|(g, _)| *g == current).map(|(_, s)| *s)) {
            let off = preview_without(&data, current, kit, equipment, id);
            let piece = instances.iter().find(|p| p.instance_id == id).map_or("unit", |p| p.piece_id.as_str());
            body.push('\n');
            body.push_str(&what_if_text(&format!("{} {id}", humanise(piece)), now, off));
        }
        if text.0 != body {
            text.0 = body;
        }
    }
}

type SiteUnits<'a> = (&'a ConstructionSite, Option<&'a RefineryOperation>, Option<&'a StudioEquipmentState>, &'a BuildingDefinitionRef);

/// Rebuild the control rows when what they show changes (owned sites only).
pub fn rebuild_refinery_controls_system(
    mut commands: Commands,
    mut controls: Query<(Entity, &mut RefineryControls)>,
    sites: Query<SiteUnits>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    repairs: Option<Res<StudioEquipmentRepairBook>>,
    owner: Option<Res<LocalPlayerOwner>>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let (Some(palette), Some(mono)) = style else {
        return;
    };
    let local = owner.as_deref().and_then(|o| o.0);
    for (entity, mut ctl) in &mut controls {
        let Ok((site, op, state, def_ref)) = sites.get(ctl.site) else {
            continue;
        };
        let owned = is_local_site(site.owner, local);
        let instances: &[StudioEquipmentInstance] =
            registry.as_deref().map_or(&[][..], |r| r.equipment_instances(&def_ref.catalog_id));
        let current = op.map_or(CrudeGrade::LightSweet, |o| o.feed);
        let mut rows: Vec<(String, String, bool, bool, bool)> = Vec::new(); // id, label, isolated, repairable, has job
        if let (true, Some(state)) = (owned, state) {
            for (id, health) in state.instances() {
                let has_job = repairs.as_deref().is_some_and(|b| b.job(ctl.site, id).is_some());
                let piece = instances.iter().find(|p| p.instance_id == id).map_or("unit", |p| p.piece_id.as_str());
                rows.push((id.to_owned(), format!("{} {id}", humanise(piece)), state.is_isolated(id), health < 1000 && !has_job, has_job));
            }
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            rows.truncate(MAX_UNIT_ROWS);
        }
        if ctl.selected.as_ref().is_some_and(|s| !rows.iter().any(|r| &r.0 == s)) {
            ctl.selected = None;
        }
        let sig = format!("{owned}|{current:?}|{:?}|{rows:?}", ctl.selected);
        if ctl.sig.as_deref() == Some(sig.as_str()) {
            continue;
        }
        ctl.sig = Some(sig);
        let selected = ctl.selected.clone();
        commands.entity(entity).despawn_related::<Children>();
        if !owned {
            continue;
        }
        let kit = UiKit::new(&palette, mono.0.clone());
        let is_refinery = op.is_some();
        commands.entity(entity).with_children(|col| {
            if is_refinery {
                col.spawn(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(GAP), row_gap: Val::Px(GAP), ..default() })
                    .with_children(|row| {
                        for g in GRADES {
                            crate::gui::style::widgets::spawn_button(
                                row,
                                &kit,
                                grade_label(g),
                                UiButton::new(UiButtonVariant::Normal).selected(g == current),
                                (RefineryFeedButton(g), UiTooltip(format!("Feed {} crude (compare shares below)", grade_label(g)))),
                            );
                        }
                    });
            }
            for (id, label, isolated, repairable, _has_job) in &rows {
                col.spawn(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(GAP), row_gap: Val::Px(GAP), align_items: AlignItems::Center, ..default() })
                    .with_children(|row| {
                        let btn = |c| RefineryUnitButton { instance_id: id.clone(), control: c };
                        crate::gui::style::widgets::spawn_button(
                            row,
                            &kit,
                            label,
                            UiButton::new(UiButtonVariant::Tab).selected(selected.as_deref() == Some(id.as_str())),
                            (btn(UnitControl::Select), UiTooltip("Select to preview the plant with this unit offline".into())),
                        );
                        let (name, control, tip) = if *isolated {
                            ("Restore", UnitControl::Restore, "Bring the isolated unit back into service")
                        } else {
                            ("Isolate", UnitControl::Isolate, "Take the unit out of service (reversible)")
                        };
                        crate::gui::style::widgets::spawn_button(row, &kit, name, UiButton::new(UiButtonVariant::Normal), (btn(control), UiTooltip(tip.into())));
                        crate::gui::style::widgets::spawn_button(
                            row,
                            &kit,
                            "Repair",
                            UiButton::new(UiButtonVariant::Normal).disabled(!*repairable),
                            (btn(UnitControl::Repair), UiTooltip("Needs steel and machinery delivered to the site".into())),
                        );
                    });
            }
        });
    }
}

/// Button presses become request messages; selection is UI-only state on the controls.
#[allow(clippy::type_complexity)]
pub fn refinery_buttons_to_requests_system(
    feed: Query<(&DeprecatedInteraction, &RefineryFeedButton, &UiButton), Changed<DeprecatedInteraction>>,
    units: Query<(&DeprecatedInteraction, &RefineryUnitButton, &UiButton), Changed<DeprecatedInteraction>>,
    mut controls: Query<&mut RefineryControls>,
    mut feeds: MessageWriter<RefineryFeedRequest>,
    mut commands_out: MessageWriter<StudioEquipmentCommand>,
) {
    let Ok(mut ctl) = controls.single_mut() else {
        return;
    };
    for (i, b, ui) in &feed {
        if ui_button_fired(i, ui) {
            feeds.write(RefineryFeedRequest { site: ctl.site, feed: b.0 });
        }
    }
    for (i, b, ui) in &units {
        if !ui_button_fired(i, ui) {
            continue;
        }
        let action = match b.control {
            UnitControl::Select => {
                ctl.selected = if ctl.selected.as_deref() == Some(b.instance_id.as_str()) { None } else { Some(b.instance_id.clone()) };
                continue;
            }
            UnitControl::Isolate => StudioEquipmentAction::Isolate,
            UnitControl::Restore => StudioEquipmentAction::Restore,
            UnitControl::Repair => StudioEquipmentAction::Repair,
        };
        commands_out.write(StudioEquipmentCommand { site: ctl.site, instance_id: b.instance_id.clone(), action });
    }
}

pub struct RefineryOpsCardPlugin;

impl Plugin for RefineryOpsCardPlugin {
    fn build(&self, app: &mut App) {
        // Idempotent: the writers below need both message types registered.
        app.add_message::<StudioEquipmentCommand>().add_message::<RefineryFeedRequest>();
        app.add_systems(
            Update,
            (
                sync_refinery_ops_section_system,
                refresh_refinery_ops_text_system,
                rebuild_refinery_controls_system,
                refinery_buttons_to_requests_system,
                refresh_refinery_preview_system,
            )
                .chain()
                .after(crate::gui::hud::plant_info_card::sync_facility_info_card_system)
                .run_if(crate::gui::ui_gates::in_simulation_or_editor),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(piece: &str, id: &str, health: u16) -> UnitView {
        let state = match health {
            700.. => OperatingState::Online,
            300..=699 => OperatingState::Derated,
            1..=299 => OperatingState::Offline,
            0 => OperatingState::Destroyed,
        };
        UnitView { piece_id: piece.into(), instance_id: id.into(), state, health, repair: None }
    }

    #[test]
    fn isolated_unit_and_repair_job_lines_read_plainly() {
        let mut isolated = unit("pump", "eq002", 800);
        isolated.state = OperatingState::Isolated;
        let mut hurt = unit("hydrocracker", "eq004", 0);
        hurt.repair = Some(repair_job_line(&RepairJob::for_missing(0, 100.0, 40.0).unwrap()));
        let text = refinery_ops_text(None, &[isolated, hurt], None);
        assert!(text.contains("Pump eq002 · isolated 80 %"), "{text}");
        assert!(text.contains("Repair: waiting for steel 50, machinery 25"), "{text}");
        let mut job = RepairJob::for_missing(500, 100.0, 40.0).unwrap();
        job.state = RepairJobState::Working;
        assert_eq!(repair_job_line(&job), "Repair: 20 work left");
    }

    #[test]
    fn comparison_and_what_if_lines_and_ownership() {
        let shares = [(CrudeGrade::LightSweet, [300, 250, 120, 330]), (CrudeGrade::HeavySour, [100, 200, 50, 650])];
        let text = feed_comparison_text(CrudeGrade::HeavySour, &shares);
        assert!(text.contains(" Light sweet: Gasoline 30 %, Diesel 25 %, Jet 12 %"));
        assert!(text.contains(">Heavy sour: Gasoline 10 %"));
        assert_eq!(
            what_if_text("Hydrocracker eq004", [300, 250, 120, 330], [100, 250, 0, 650]),
            "If Hydrocracker eq004 were offline: Gasoline 10 %, Diesel 25 %, Jet 0 % (now 30 / 25 / 12 %)"
        );
        let (a, b) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
        assert!(is_local_site(a, Some(a)) && !is_local_site(a, Some(b)) && is_local_site(a, None));
    }

    #[test]
    fn stopped_plant_lists_missing_stages_and_no_zero_products() {
        let op = RefineryOperation {
            missing: vec!["hydrotreating".into(), "sulfur_recovery".into()],
            ..RefineryOperation::default()
        };
        let text = refinery_ops_text(Some(&op), &[], None);
        assert!(text.contains("Feed: Light sweet · Capacity 100 %"));
        assert!(text.contains("Stopped: hydrotreating, sulfur recovery"));
        assert!(!text.contains("Gasoline"));
    }

    #[test]
    fn unmeasured_output_is_a_dash_and_offline_unit_is_explained() {
        let op = RefineryOperation {
            shares_permille: [300, 250, 120, 330],
            capacity_permille: 700,
            ..RefineryOperation::default()
        };
        let units = [unit("hydrocracker", "eq004", 0), unit("fired_heater", "eq001", 1000)];
        let text = refinery_ops_text(Some(&op), &units, None);
        assert!(text.contains("Throughput measurement unavailable"));
        assert!(text.contains("Gasoline: plan 30 % · last step —"));
        assert!(text.contains("Fired heater eq001 · Online\nHydrocracker eq004 · Destroyed 0 %".replace('\n', "\n").as_str()));
        assert!(text.contains("Hydrocracker eq004 offline. Gasoline, Diesel and JetFuel output may be reduced."));
        let sample = RefineryTickMeasurement {
            tick: 18,
            processed: 50.0,
            products: [15.0, 12.5, 6.0, 16.5],
            process_capacity: 100.0,
            crude_supply: 75.0,
            staffed_capacity: None,
            powered_capacity: Some(50.0),
            output_room: 50.0,
        };
        let text = refinery_ops_text(Some(&op), &units, Some(&sample));
        assert!(text.contains("Diesel: plan 25 % · last step 12.5"));
        assert!(text.contains("Tick 18 processed 50.00 batches\nLimited by power and output space"));
    }

    #[test]
    fn unit_rows_are_capped() {
        let units: Vec<UnitView> = (0..15).map(|i| unit("pump", &format!("eq{i:03}"), 1000)).collect();
        let text = refinery_ops_text(None, &units, None);
        assert!(text.ends_with("+3 more"));
        assert_eq!(text.lines().count(), 13);
    }
}
