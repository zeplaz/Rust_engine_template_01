//! Refinery operations section of the site card: feed grade, capacity, planned and measured
//! product output, per-unit equipment state and a plain-text outage explanation.
//! Presentation only: reads `RefineryOperation`, `StudioEquipmentState` and
//! `FlowProductionMeasurements`; writes nothing but its own UI nodes.

use bevy::prelude::*;

use crate::ai::faction::LocalPlayerOwner;
use crate::construction::studio_entrance::EquipmentSpecBook;
use crate::construction::studio_equipment_parts::{ComponentRole, EquipmentComponentsTable};
use crate::construction::studio_equipment_repair::{
    RepairJob, RepairJobState, StudioEquipmentAction, StudioEquipmentCommand, StudioEquipmentRepairBook,
};
use crate::construction::studio_equipment_state::{OperatingState, StudioEquipmentState};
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
    RepairComponent,
    Cancel,
}

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct RefineryUnitButton {
    pub instance_id: String,
    pub control: UnitControl,
    pub component: Option<String>,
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
    /// Component that stopped the unit, when one is lost.
    pub stopped_by: Option<String>,
    /// Ports whose connections are lost.
    pub lost_ports: Vec<String>,
}

/// "Repair: waiting for steel X, machinery Y" / "Repair: N work left".
#[must_use]
pub fn repair_job_line(job: &RepairJob) -> String {
    let who = job.component.as_deref().unwrap_or("unit");
    match job.state {
        RepairJobState::WaitingMaterials => format!(
            "Repair {who}: waiting for steel {:.0}, machinery {:.0}",
            job.steel_needed.ceil(),
            job.machinery_needed.ceil()
        ),
        RepairJobState::Working => format!("Repair {who}: {:.0} work left", job.remaining_work.ceil()),
    }
}

/// One damaged component: condition, effect, time and bill.
#[must_use]
pub fn component_repair_line(label: &str, health: u16, lost_below: u16, role: ComponentRole, repair_s: f32, steel: f32, machinery: f32, stopping: bool) -> String {
    let effect = if health >= lost_below {
        "damaged"
    } else {
        match role {
            ComponentRole::Body => "lost: tank empties",
            ComponentRole::Drive => "lost: unit stopped",
            ComponentRole::Controls => "lost: rate reduced",
            ComponentRole::Connection => "lost: port stopped",
            ComponentRole::Support => "lost: bay blocked",
        }
    };
    let mark = if stopping { " · stopping" } else { "" };
    format!("{label} · {} %{mark} · {effect} · {repair_s:.0} s · steel {steel:.0}, machinery {machinery:.0}", health / 10)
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
    let spaced = id.replace("cdu_", "CDU ").replace('_', " ");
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
    refinery_ops_text_with_hazard(op, units, measured, None)
}

/// Same card text, plus one hazard line when the selected site has contents or a spill.
#[must_use]
pub fn refinery_ops_text_with_hazard(
    op: Option<&RefineryOperation>,
    units: &[UnitView],
    measured: Option<&RefineryTickMeasurement>,
    hazard: Option<&str>,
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
    // Working units show as button rows below; only the others need words here.
    let faulty: Vec<&&UnitView> = sorted
        .iter()
        .filter(|u| {
            u.state != OperatingState::Online || u.repair.is_some() || u.stopped_by.is_some() || !u.lost_ports.is_empty()
        })
        .collect();
    if !sorted.is_empty() {
        lines.push(format!("{} of {} units working normally", sorted.len() - faulty.len(), sorted.len()));
    }
    for unit in faulty.iter().take(MAX_UNIT_ROWS) {
        let mut row = format!("{} {} · {}", humanise(&unit.piece_id), unit.instance_id, state_label(unit.state));
        if unit.state != OperatingState::Online {
            row.push_str(&format!(" {} %", unit.health / 10));
        }
        if let Some(cause) = &unit.stopped_by {
            row.push_str(&format!(" · stopped by {cause}"));
        }
        if !unit.lost_ports.is_empty() {
            row.push_str(&format!(" · dead port {}", unit.lost_ports.join(", ")));
        }
        lines.push(row);
        if let Some(job) = &unit.repair {
            lines.push(format!("  {job}"));
        }
    }
    if faulty.len() > MAX_UNIT_ROWS {
        lines.push(format!("+{} more", faulty.len() - MAX_UNIT_ROWS));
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
    if let Some(hazard) = hazard {
        lines.push(hazard.to_owned());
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
                crate::gui::hud::tank_product_rows::TankProductRows { site, sig: String::new() },
                Node { width: Val::Percent(100.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(GAP), ..default() },
            ));
            sec.spawn((
                RefineryControls { site, selected: None, sig: None },
                Node { width: Val::Percent(100.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(GAP), ..default() },
            ));
            sec.spawn((RefineryPreviewText(site), Text::new(""), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
        });
    });
}

/// One selected-site hazard line built from published view data.
#[derive(Resource, Debug, Default, Clone)]
pub struct RefineryHazardFrame {
    pub by_site: std::collections::BTreeMap<u64, String>,
}

pub(crate) fn slot_label(slot: &crate::economy::resource_flow::CanonicalSlot) -> String {
    use crate::economy::resource_flow::CanonicalSlot;
    match slot {
        CanonicalSlot::Typed(resource) => format!("{resource:?}"),
        CanonicalSlot::Tag(tag) => tag.clone(),
    }
}

/// Seconds as a player reads them: "40 s", "3 min".
fn about_time(secs: f32) -> String {
    if secs < 55.0 {
        format!("{:.0} s", (secs / 10.0).ceil().max(1.0) * 10.0)
    } else {
        format!("{:.0} min", (secs / 60.0).round().max(1.0))
    }
}

#[must_use]
pub fn hazard_line_for_site(
    site_id: u64,
    cause: Option<&str>,
    contents: Option<&crate::economy::resource_flow::PlantContentsBook>,
    spills: Option<&crate::systems::fire::contents_spill::ContentsSpillBook>,
    affected_orders: u32,
) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(cause) = cause {
        parts.push(format!("Cause: {cause}"));
    }
    if let Some(book) = contents {
        let mut known = false;
        let mut unknown = false;
        let mut held: Vec<String> = Vec::new();
        for ((owner, slot), balance) in &book.slots {
            if *owner != site_id {
                continue;
            }
            match balance.placement {
                crate::economy::resource_flow::PlacementState::Unknown => unknown = true,
                crate::economy::resource_flow::PlacementState::Known => {
                    known = true;
                    let amount: f32 = balance.compartments.values().sum();
                    if amount > 1e-4 {
                        held.push(format!("{} {amount:.1}", slot_label(slot)));
                    }
                }
            }
        }
        if unknown {
            parts.push("Contents unknown".to_owned());
        }
        if known && held.is_empty() {
            parts.push("Contents empty".to_owned());
        } else if known {
            parts.push(format!("Tanks: {}", held.join(", ")));
        }
    }
    if let Some(book) = spills {
        let (mut spilled, mut out_in_secs) = (0.0f32, 0.0f32);
        let mut suppressed = false;
        let mut seen = std::collections::BTreeSet::new();
        for spill in book.spills.iter().filter(|spill| spill.site_id == site_id) {
            let key = (spill.incident.owner, spill.incident.instance_generation, spill.incident.sequence);
            if !seen.insert(key) {
                continue;
            }
            spilled += spill.remaining;
            out_in_secs = out_in_secs.max(spill.burns_out_in_secs());
            suppressed |= spill.suppressed;
        }
        if spilled > 0.0 {
            if suppressed {
                parts.push(format!("Spill {spilled:.1} suppressed"));
            } else {
                parts.push(format!("Spill {spilled:.1} left, burns out in {}", about_time(out_in_secs)));
            }
        }
    }
    if affected_orders > 0 {
        parts.push(format!("{affected_orders} orders affected"));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Publish one hazard line per site. The card reads this frame and never writes sim state.
pub fn publish_refinery_hazard_frame_system(
    mut frame: ResMut<RefineryHazardFrame>,
    contents: Option<Res<crate::economy::resource_flow::PlantContentsBook>>,
    spills: Option<Res<crate::systems::fire::contents_spill::ContentsSpillBook>>,
    orders: Option<Res<crate::economy::logistics::orders::LogisticsOrdersSnapshotRes>>,
    heat: Option<Res<crate::construction::studio_equipment_fire::EquipmentHeatBook>>,
    sites: Query<(
        &ConstructionSite,
        Option<&StudioEquipmentState>,
        Option<&crate::economy::logistics::orders::LogisticsOrderSiteId>,
    )>,
) {
    frame.by_site.clear();
    for (site, equipment, logistics) in &sites {
        let cause = equipment.and_then(|state| {
            state.instances().find_map(|(id, _)| state.containment_breached(id).then_some("containment"))
        });
        let affected = match (orders.as_deref(), logistics) {
            (Some(snapshot), Some(id)) => snapshot
                .0
                .orders
                .iter()
                .filter(|order| (order.source == id.0 || order.sink == id.0) && order.remaining > 0)
                .count() as u32,
            _ => 0,
        };
        let hot = heat.as_deref().and_then(|book| crate::construction::studio_equipment_fire::hot_units_line(book, site.site_id));
        let hazard = hazard_line_for_site(
            site.site_id,
            cause,
            contents.as_deref(),
            spills.as_deref(),
            affected,
        );
        let lines: Vec<String> = hot.into_iter().chain(hazard).collect();
        if !lines.is_empty() {
            frame.by_site.insert(site.site_id, lines.join(" \u{b7} "));
        }
    }
}

/// Refresh the section text from sim state.
pub fn refresh_refinery_ops_text_system(
    sections: Query<(&RefineryOpsSection, &Children)>,
    sites: Query<(
        Option<&RefineryOperation>,
        Option<&StudioEquipmentState>,
        &BuildingDefinitionRef,
        Option<&crate::construction::SiteEquipmentAdditions>,
        Option<&ConstructionSite>,
    )>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    measurements: Option<Res<FlowProductionMeasurements>>,
    repairs: Option<Res<StudioEquipmentRepairBook>>,
    hazards: Option<Res<RefineryHazardFrame>>,
    mut texts: Query<&mut Text, With<RefineryOpsText>>,
) {
    for (section, children) in &sections {
        let Ok((op, state, def_ref, added, site)) = sites.get(section.0) else {
            continue;
        };
        let pieces = crate::construction::site_instances(
            registry.as_deref().map_or(&[][..], |r| r.equipment_instances(&def_ref.catalog_id)),
            added,
        );
        let units: Vec<UnitView> = state
            .map(|s| {
                s.instances()
                    .map(|(id, health)| UnitView {
                        piece_id: pieces.iter().find(|p| p.instance_id == id).map_or_else(|| "unit".to_owned(), |p| p.piece_id.clone()),
                        instance_id: id.to_owned(),
                        state: s.operating(id).unwrap_or(OperatingState::Destroyed),
                        health,
                        repair: repairs.as_deref().and_then(|b| b.job(section.0, id)).map(repair_job_line),
                        stopped_by: s.stopped_by(id),
                        lost_ports: s.lost_ports(id),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let measured = measurements.as_deref().and_then(|m| m.refinery_by_entity.get(&section.0));
        let hazard = site.and_then(|site| hazards.as_deref().and_then(|frame| frame.by_site.get(&site.site_id).cloned()));
        let body = refinery_ops_text_with_hazard(op, &units, measured, hazard.as_deref());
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
    sites: Query<(Option<&RefineryOperation>, Option<&StudioEquipmentState>, &BuildingDefinitionRef, Option<&crate::construction::SiteEquipmentAdditions>)>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    data: Option<Res<RefineryProcessData>>,
    specs: Option<Res<EquipmentSpecBook>>,
) {
    let Some(data) = data else {
        return;
    };
    let kit = specs.as_deref().and_then(|s| s.kit_stages(REFINERY_CATALOG_ID));
    for (preview, mut text) in &mut previews {
        let Ok((op, state, def_ref, added)) = sites.get(preview.0) else {
            continue;
        };
        let instances = crate::construction::site_instances(
            registry.as_deref().map_or(&[][..], |r| r.equipment_instances(&def_ref.catalog_id)),
            added,
        );
        let equipment = state.map(|s| (s, instances.as_slice()));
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

type SiteUnits<'a> = (&'a ConstructionSite, Option<&'a RefineryOperation>, Option<&'a StudioEquipmentState>, &'a BuildingDefinitionRef, Option<&'a crate::construction::SiteEquipmentAdditions>);

/// Rebuild the control rows when what they show changes (owned sites only).
pub fn rebuild_refinery_controls_system(
    mut commands: Commands,
    mut controls: Query<(Entity, &mut RefineryControls)>,
    sites: Query<SiteUnits>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    repairs: Option<Res<StudioEquipmentRepairBook>>,
    table: Option<Res<EquipmentComponentsTable>>,
    owner: Option<Res<LocalPlayerOwner>>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let (Some(palette), Some(mono)) = style else {
        return;
    };
    let local = owner.as_deref().and_then(|o| o.0);
    for (entity, mut ctl) in &mut controls {
        let Ok((site, op, state, def_ref, added)) = sites.get(ctl.site) else {
            continue;
        };
        let owned = is_local_site(site.owner, local);
        let instances = crate::construction::site_instances(
            registry.as_deref().map_or(&[][..], |r| r.equipment_instances(&def_ref.catalog_id)),
            added,
        );
        let current = op.map_or(CrudeGrade::LightSweet, |o| o.feed);
        let mut rows: Vec<(String, String, bool, bool, bool)> = Vec::new(); // id, label, isolated, repairable, has job
        if let (true, Some(state)) = (owned, state) {
            for (id, health) in state.instances() {
                let has_job = repairs.as_deref().is_some_and(|b| b.job(ctl.site, id).is_some());
                let piece = instances.iter().find(|p| p.instance_id == id).map_or("unit", |p| p.piece_id.as_str());
                rows.push((id.to_owned(), format!("{} {id}", humanise(piece)), state.is_isolated(id), health < 1000 && !has_job, has_job));
            }
            rows.sort_by(|a, b| a.0.cmp(&b.0));
        }
        if ctl.selected.as_ref().is_some_and(|s| !rows.iter().any(|r| &r.0 == s)) {
            ctl.selected = None;
        }
        let selected_rows = selected_component_rows(state, table.as_deref(), ctl.selected.as_deref());
        let sig = format!("{owned}|{current:?}|{:?}|{rows:?}|{selected_rows:?}", ctl.selected);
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
            for (id, label, isolated, repairable, has_job) in &rows {
                col.spawn(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(GAP), row_gap: Val::Px(GAP), align_items: AlignItems::Center, ..default() })
                    .with_children(|row| {
                        let btn = |c, component: Option<String>| RefineryUnitButton { instance_id: id.clone(), control: c, component };
                        crate::gui::style::widgets::spawn_button(
                            row,
                            &kit,
                            label,
                            UiButton::new(UiButtonVariant::Tab).selected(selected.as_deref() == Some(id.as_str())),
                            (btn(UnitControl::Select, None), UiTooltip("Select to preview the plant with this unit offline".into())),
                        )
                        // One width, so Isolate and Repair line up from row to row.
                        .insert(Node {
                            width: Val::Px(190.0),
                            justify_content: JustifyContent::FlexStart,
                            ..crate::gui::style::widgets::button_node()
                        });
                        let (name, control, tip) = if *isolated {
                            ("Restore", UnitControl::Restore, "Bring the isolated unit back into service")
                        } else {
                            ("Isolate", UnitControl::Isolate, "Take the unit out of service (reversible)")
                        };
                        crate::gui::style::widgets::spawn_button(row, &kit, name, UiButton::new(UiButtonVariant::Normal), (btn(control, None), UiTooltip(tip.into())));
                        crate::gui::style::widgets::spawn_button(
                            row,
                            &kit,
                            "Repair",
                            UiButton::new(UiButtonVariant::Normal).disabled(!*repairable),
                            (btn(UnitControl::Repair, None), UiTooltip("Repair in the default order. R repairs the selected unit. 1-8 repairs a listed component.".into())),
                        );
                        if *has_job {
                            crate::gui::style::widgets::spawn_button(
                                row,
                                &kit,
                                "Cancel",
                                UiButton::new(UiButtonVariant::Normal),
                                (btn(UnitControl::Cancel, None), UiTooltip("Cancel this repair. Undelivered demand is withdrawn. C also cancels.".into())),
                            );
                        }
                    });
                if selected.as_deref() == Some(id.as_str()) {
                    for (index, (component, line)) in selected_rows.iter().enumerate() {
                        col.spawn(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(GAP), row_gap: Val::Px(GAP), align_items: AlignItems::Center, ..default() })
                            .with_children(|row| {
                                crate::gui::style::widgets::spawn_button(
                                    row,
                                    &kit,
                                    &format!("{} {line}", index + 1),
                                    UiButton::new(UiButtonVariant::Normal).disabled(*has_job),
                                    (
                                        RefineryUnitButton {
                                            instance_id: id.clone(),
                                            control: UnitControl::RepairComponent,
                                            component: Some(component.clone()),
                                        },
                                        UiTooltip("Repair only this component".into()),
                                    ),
                                );
                            });
                    }
                }
            }
        });
    }
}

fn selected_component_rows(
    state: Option<&StudioEquipmentState>,
    table: Option<&EquipmentComponentsTable>,
    selected: Option<&str>,
) -> Vec<(String, String)> {
    let (Some(state), Some(table), Some(id)) = (state, table, selected) else {
        return Vec::new();
    };
    let Some(piece) = state.piece_id(id) else { return Vec::new() };
    let Some(rules) = table.piece(piece) else { return Vec::new() };
    let stopping = state.stopped_by(id);
    rules
        .components
        .iter()
        .filter_map(|rule| {
            let health = state.component_health(id, rule.label()).unwrap_or(1000);
            if health >= 1000 {
                return None;
            }
            let missing = f32::from(1000 - health) / 1000.0;
            Some((
                rule.label().to_owned(),
                component_repair_line(
                    rule.label(),
                    health,
                    table.lost_below,
                    rule.role,
                    (rule.repair_s * missing).max(1.0),
                    rule.bill.steel * missing,
                    rule.bill.machinery * missing,
                    stopping.as_deref() == Some(rule.label()),
                ),
            ))
        })
        .collect()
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
            UnitControl::RepairComponent => StudioEquipmentAction::Repair,
            UnitControl::Cancel => StudioEquipmentAction::Cancel,
        };
        commands_out.write(StudioEquipmentCommand {
            site: ctl.site,
            instance_id: b.instance_id.clone(),
            action,
            component: b.component.clone(),
        });
    }
}

/// Keyboard path for the selected unit: R repairs in default order, 1-8 repairs a listed component, C cancels.
pub fn refinery_repair_keys_system(
    keys: Res<ButtonInput<KeyCode>>,
    controls: Query<&RefineryControls>,
    sites: Query<&StudioEquipmentState>,
    table: Option<Res<EquipmentComponentsTable>>,
    mut commands_out: MessageWriter<StudioEquipmentCommand>,
) {
    let Ok(ctl) = controls.single() else { return };
    let Some(id) = ctl.selected.as_deref() else { return };
    if keys.just_pressed(KeyCode::KeyC) {
        commands_out.write(StudioEquipmentCommand::new(ctl.site, id, StudioEquipmentAction::Cancel));
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        commands_out.write(StudioEquipmentCommand::new(ctl.site, id, StudioEquipmentAction::Repair));
        return;
    }
    let digits = [
        KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4,
        KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8,
    ];
    let Some(index) = digits.iter().position(|key| keys.just_pressed(*key)) else { return };
    let Ok(state) = sites.get(ctl.site) else { return };
    let rows = selected_component_rows(Some(state), table.as_deref(), Some(id));
    let Some((component, _)) = rows.get(index) else { return };
    commands_out.write(StudioEquipmentCommand {
        site: ctl.site,
        instance_id: id.to_owned(),
        action: StudioEquipmentAction::Repair,
        component: Some(component.clone()),
    });
}

pub struct RefineryOpsCardPlugin;

impl Plugin for RefineryOpsCardPlugin {
    fn build(&self, app: &mut App) {
        // Idempotent: the writers below need both message types registered.
        app.add_message::<StudioEquipmentCommand>().add_message::<RefineryFeedRequest>()
            .add_message::<crate::economy::resource_flow::TankProductRequest>();
        app.init_resource::<RefineryHazardFrame>();
        app.add_systems(
            Update,
            (
                publish_refinery_hazard_frame_system,
                sync_refinery_ops_section_system,
                refresh_refinery_ops_text_system,
                rebuild_refinery_controls_system,
                refinery_buttons_to_requests_system,
                refinery_repair_keys_system,
                super::tank_product_rows::rebuild_tank_product_rows_system,
                super::tank_product_rows::refresh_tank_row_text_system,
                super::tank_product_rows::tank_product_buttons_system,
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
        UnitView {
            piece_id: piece.into(),
            instance_id: id.into(),
            state,
            health,
            repair: None,
            stopped_by: None,
            lost_ports: Vec::new(),
        }
    }

    #[test]
    fn isolated_unit_and_repair_job_lines_read_plainly() {
        let mut isolated = unit("pump", "eq002", 800);
        isolated.state = OperatingState::Isolated;
        let mut hurt = unit("hydrocracker", "eq004", 0);
        hurt.repair = Some(repair_job_line(&RepairJob::for_missing(0, 100.0, 40.0).unwrap()));
        let text = refinery_ops_text(None, &[isolated, hurt], None);
        assert!(text.contains("Pump eq002 · isolated 80 %"), "{text}");
        assert!(text.contains("Repair unit: waiting for steel 50, machinery 25"), "{text}");
        let mut job = RepairJob::for_missing(500, 100.0, 40.0).unwrap();
        job.state = RepairJobState::Working;
        assert_eq!(repair_job_line(&job), "Repair unit: 20 work left");
        let line = component_repair_line("Drive", 200, 250, ComponentRole::Drive, 864.0, 0.0, 3.6, true);
        assert!(line.contains("Drive") && line.contains("stopping") && line.contains("unit stopped"), "{line}");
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
        assert!(text.contains("1 of 2 units working normally\nHydrocracker eq004 · Destroyed 0 %"));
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
        let units: Vec<UnitView> = (0..15).map(|i| unit("pump", &format!("eq{i:03}"), 500)).collect();
        let text = refinery_ops_text(None, &units, None);
        assert!(text.ends_with("+3 more"));
        assert_eq!(text.lines().count(), 14);
    }

    #[test]
    fn hazard_line_separates_empty_unknown_suppression_and_orders() {
        let mut unknown = crate::economy::resource_flow::PlantContentsBook::default();
        unknown.slots.insert(
            (7, crate::economy::resource_flow::CanonicalSlot::Typed(crate::entities::types::p_enumz::ResourceType::Diesel)),
            crate::economy::resource_flow::SlotBalance::unknown(
                7,
                1,
                crate::economy::resource_flow::CanonicalSlot::Typed(crate::entities::types::p_enumz::ResourceType::Diesel),
                12.0,
            ),
        );
        let unknown_line = hazard_line_for_site(7, None, Some(&unknown), None, 0).unwrap();
        assert!(unknown_line.contains("Contents unknown"), "{unknown_line}");
        assert!(!unknown_line.contains("Contents empty"));

        let mut empty = crate::economy::resource_flow::PlantContentsBook::default();
        empty.slots.insert(
            (7, crate::economy::resource_flow::CanonicalSlot::Typed(crate::entities::types::p_enumz::ResourceType::Diesel)),
            crate::economy::resource_flow::SlotBalance::known(
                7,
                1,
                crate::economy::resource_flow::CanonicalSlot::Typed(crate::entities::types::p_enumz::ResourceType::Diesel),
                0.0,
                std::collections::BTreeMap::from([(crate::economy::resource_flow::CompartmentId("tank".into()), 0.0)]),
            )
            .unwrap(),
        );
        let empty_line = hazard_line_for_site(7, Some("containment"), Some(&empty), None, 2).unwrap();
        assert!(empty_line.contains("Cause: containment"));
        assert!(empty_line.contains("Contents empty"));
        assert!(empty_line.contains("2 orders affected"));

        let spills = crate::systems::fire::contents_spill::ContentsSpillBook {
            spills: vec![
                crate::systems::fire::contents_spill::ContentsSpill {
                    incident: crate::economy::resource_flow::IncidentId { owner: 7, instance_generation: 1, sequence: 1 },
                    site_id: 7,
                    tile: bevy::prelude::IVec2::ZERO,
                    remaining: 18.0,
                    flashed: true,
                    consumed: 12.0,
                    neighbour_exposed: true,
                    suppressed: true,
                fuel: Default::default(),
                flow: Vec2::ZERO,
                age_secs: 0.0,
                fire_secs: 0.0,
                place_m: Vec2::ZERO,
                escape: Default::default(),
                wind_mps: Vec2::ZERO,
                foam: 0.0,
                },
                crate::systems::fire::contents_spill::ContentsSpill {
                    incident: crate::economy::resource_flow::IncidentId { owner: 7, instance_generation: 1, sequence: 1 },
                    site_id: 7,
                    tile: bevy::prelude::IVec2::ZERO,
                    remaining: 18.0,
                    flashed: true,
                    consumed: 12.0,
                    neighbour_exposed: true,
                    suppressed: true,
                fuel: Default::default(),
                flow: Vec2::ZERO,
                age_secs: 0.0,
                fire_secs: 0.0,
                place_m: Vec2::ZERO,
                escape: Default::default(),
                wind_mps: Vec2::ZERO,
                foam: 0.0,
                },
            ],
            consumed_ids: Default::default(),
        };
        let spill_line = hazard_line_for_site(7, Some("containment"), None, Some(&spills), 0).unwrap();
        assert!(spill_line.contains("Spill 18.0 suppressed"), "{spill_line}");
        assert_eq!(spill_line.matches("Spill").count(), 1);
        let mut burning = spills.clone();
        burning.spills.iter_mut().for_each(|s| s.suppressed = false);
        let line = hazard_line_for_site(7, None, None, Some(&burning), 0).unwrap();
        assert!(line.starts_with("Spill 18.0 left, burns out in ") && line.ends_with("min"), "{line}");
        assert_eq!((about_time(3.0), about_time(41.0), about_time(200.0)), ("10 s".into(), "50 s".into(), "3 min".into()));
        assert!(spill_line.len() < 80, "150% text stays one short line: {spill_line}");
    }

    #[test]
    fn mixed_known_and_unknown_slots_keep_uncertainty_local() {
        let mut mixed = crate::economy::resource_flow::PlantContentsBook::default();
        mixed.slots.insert(
            (7, crate::economy::resource_flow::CanonicalSlot::Typed(crate::entities::types::p_enumz::ResourceType::Diesel)),
            crate::economy::resource_flow::SlotBalance::known(
                7,
                1,
                crate::economy::resource_flow::CanonicalSlot::Typed(crate::entities::types::p_enumz::ResourceType::Diesel),
                18.0,
                std::collections::BTreeMap::from([(crate::economy::resource_flow::CompartmentId("tank".into()), 18.0)]),
            )
            .unwrap(),
        );
        mixed.slots.insert(
            (7, crate::economy::resource_flow::CanonicalSlot::Tag("Cement".into())),
            crate::economy::resource_flow::SlotBalance::unknown(
                7,
                1,
                crate::economy::resource_flow::CanonicalSlot::Tag("Cement".into()),
                4.0,
            ),
        );
        mixed.slots.insert(
            (8, crate::economy::resource_flow::CanonicalSlot::Typed(crate::entities::types::p_enumz::ResourceType::Diesel)),
            crate::economy::resource_flow::SlotBalance::known(
                8,
                1,
                crate::economy::resource_flow::CanonicalSlot::Typed(crate::entities::types::p_enumz::ResourceType::Diesel),
                9.0,
                std::collections::BTreeMap::from([(crate::economy::resource_flow::CompartmentId("tank".into()), 9.0)]),
            )
            .unwrap(),
        );
        let line = hazard_line_for_site(7, Some("containment"), Some(&mixed), None, 1).unwrap();
        assert!(line.contains("Contents unknown"), "{line}");
        assert!(line.contains("Tanks: Diesel 18.0"), "{line}");
        let other = hazard_line_for_site(8, None, Some(&mixed), None, 0).unwrap();
        assert!(other.contains("Tanks: Diesel 9.0"), "{other}");
        assert!(!other.contains("unknown"), "{other}");
        assert!(!other.contains("containment"), "{other}");
    }

    #[test]
    fn repair_keys_order_default_and_one_component() {
        use bevy::ecs::message::Messages;
        use bevy::ecs::system::RunSystemOnce;
        use crate::construction::studio_equipment_state::StudioEquipmentInstance;

        let mut world = World::new();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.insert_resource(EquipmentComponentsTable::default());
        world.init_resource::<Messages<StudioEquipmentCommand>>();
        let instances = [StudioEquipmentInstance {
            instance_id: "c".into(),
            piece_id: "cdu_column".into(),
            x: 0,
            y: 0,
            turn: 0,
        }];
        let mut state = StudioEquipmentState::new(&instances);
        let rules = world.resource::<EquipmentComponentsTable>().piece("cdu_column").unwrap().clone();
        state.apply_component_damage("c", "Drive", 400, &rules);
        let site = world.spawn(state).id();
        world.spawn(RefineryControls { site, selected: Some("c".into()), sig: None });

        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyR);
        world.run_system_once(refinery_repair_keys_system).unwrap();
        let first = world.resource::<Messages<StudioEquipmentCommand>>().iter_current_update_messages().next().cloned();
        let first = first.expect("R repair");
        assert_eq!(first.action, StudioEquipmentAction::Repair);
        assert_eq!(first.component, None);

        world.resource_mut::<Messages<StudioEquipmentCommand>>().clear();
        {
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyR);
            keys.clear();
            keys.press(KeyCode::Digit1);
        }
        world.run_system_once(refinery_repair_keys_system).unwrap();
        let named = world.resource::<Messages<StudioEquipmentCommand>>().iter_current_update_messages().next().cloned();
        let named = named.expect("digit repair");
        assert_eq!(named.action, StudioEquipmentAction::Repair);
        assert_eq!(named.component.as_deref(), Some("Drive"));
    }
}
