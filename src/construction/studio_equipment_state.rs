//! Per-site condition for authored equipment with stable instance IDs.

use bevy::prelude::*;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const FULL_HEALTH: u16 = 1000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudioEquipmentInstance {
    pub instance_id: String,
    pub piece_id: String,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Read stable identities after the package's placement and clearance checks.
/// Legacy equipment rows without an identity remain visual-only for condition tracking.
pub fn parse_equipment_instances(layout: &Value) -> Result<Vec<StudioEquipmentInstance>, String> {
    let Some(equipment) = layout.get("equipment") else {
        return Ok(Vec::new());
    };
    let rows = equipment.as_array().ok_or("invalid Studio equipment list")?;
    let mut instances = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter().enumerate() {
        if row.is_object() && row.get("instance_id").is_none() {
            continue;
        }
        let instance = StudioEquipmentInstance::deserialize(row)
            .map_err(|error| format!("invalid Studio equipment row {index}: {error}"))?;
        if !valid_id(&instance.instance_id) || !seen.insert(instance.instance_id.clone()) {
            return Err(format!("invalid or duplicate Studio equipment ID at row {index}"));
        }
        if instance.piece_id.is_empty() || instance.turn > 3
            || !layout["width"].as_u64().is_some_and(|width| u64::from(instance.x) < width)
            || !layout["depth"].as_u64().is_some_and(|depth| u64::from(instance.y) < depth)
        {
            return Err(format!("invalid Studio equipment placement at row {index}"));
        }
        instances.push(instance);
    }
    Ok(instances)
}

/// At most this many hit marks stay on one piece. A further hit merges into the nearest mark.
pub const MAX_HIT_MARKS: usize = 8;

/// Where a blast struck one piece. A record only: health, capacity and production ignore it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EquipmentHitMark {
    /// Metres from the piece's own corner, in the piece frame before the site is turned.
    pub x_m: f32,
    pub y_m: f32,
    pub radius_m: f32,
    /// Damage permille this strike applied.
    pub strength: u16,
    /// Blast sequence this mark came from.
    pub blast: u64,
    /// Component the strike landed on. Empty until EQ-PARTS is adopted.
    #[serde(default)]
    pub component: String,
}

impl Eq for EquipmentHitMark {}

impl EquipmentHitMark {
    /// Set in [`Self::blast`] of a tear made by heat. Blast sequences never reach it.
    pub const HEAT_TEAR: u64 = 1 << 32;
    /// Set in [`Self::blast`] when another tank going up did it.
    pub const NEIGHBOUR_BURST: u64 = 1 << 33;

    #[must_use]
    pub const fn torn_by_heat(&self) -> bool {
        self.blast & Self::HEAT_TEAR != 0
    }
}

/// Condition in permille. Identical pieces on the same site have independent condition.
#[derive(Component, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudioEquipmentState {
    #[serde(deserialize_with = "deserialize_health")]
    health_by_instance: BTreeMap<String, u16>,
    /// Operator-isolated instances (a choice, distinct from damage).
    #[serde(default)]
    isolated: BTreeSet<String>,
    /// Hit marks per instance, oldest first. Older saves omit the field.
    #[serde(default, deserialize_with = "deserialize_marks")]
    marks_by_instance: BTreeMap<String, Vec<EquipmentHitMark>>,
    /// Damaged component health. Empty means each component still matches the piece health.
    #[serde(default)]
    components_by_instance: BTreeMap<String, BTreeMap<String, u16>>,
    /// Piece kind for each tracked instance. Older saves omit the field.
    #[serde(default)]
    piece_by_instance: BTreeMap<String, String>,
    /// Lost-component threshold copied from the rules file.
    #[serde(default = "default_lost_below")]
    lost_below: u16,
}

fn default_lost_below() -> u16 {
    250
}

impl Default for StudioEquipmentState {
    fn default() -> Self {
        Self {
            health_by_instance: BTreeMap::new(),
            isolated: BTreeSet::new(),
            marks_by_instance: BTreeMap::new(),
            components_by_instance: BTreeMap::new(),
            piece_by_instance: BTreeMap::new(),
            lost_below: default_lost_below(),
        }
    }
}

fn component_table() -> &'static crate::construction::studio_equipment_parts::EquipmentComponentsTable {
    static TABLE: std::sync::OnceLock<crate::construction::studio_equipment_parts::EquipmentComponentsTable> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(crate::construction::studio_equipment_parts::EquipmentComponentsTable::default)
}

fn deserialize_marks<'de, D: Deserializer<'de>>(input: D) -> Result<BTreeMap<String, Vec<EquipmentHitMark>>, D::Error> {
    let marks = BTreeMap::<String, Vec<EquipmentHitMark>>::deserialize(input)?;
    for (id, rows) in &marks {
        if !valid_id(id) || rows.len() > MAX_HIT_MARKS {
            return Err(serde::de::Error::custom("invalid Studio equipment hit marks"));
        }
        for mark in rows {
            if !mark.x_m.is_finite() || !mark.y_m.is_finite() || !mark.radius_m.is_finite() || mark.radius_m < 0.0 {
                return Err(serde::de::Error::custom("invalid Studio equipment hit mark"));
            }
        }
    }
    Ok(marks)
}

fn deserialize_health<'de, D: Deserializer<'de>>(input: D) -> Result<BTreeMap<String, u16>, D::Error> {
    let health = BTreeMap::<String, u16>::deserialize(input)?;
    if health.iter().any(|(id, value)| !valid_id(id) || *value > FULL_HEALTH) {
        return Err(serde::de::Error::custom("invalid Studio equipment condition"));
    }
    Ok(health)
}

impl StudioEquipmentState {
    pub fn new(instances: &[StudioEquipmentInstance]) -> Self {
        Self {
            health_by_instance: instances
                .iter()
                .map(|instance| (instance.instance_id.clone(), FULL_HEALTH))
                .collect(),
            isolated: BTreeSet::new(),
            marks_by_instance: BTreeMap::new(),
            components_by_instance: BTreeMap::new(),
            piece_by_instance: instances
                .iter()
                .map(|instance| (instance.instance_id.clone(), instance.piece_id.clone()))
                .collect(),
            lost_below: default_lost_below(),
        }
    }

    pub fn is_isolated(&self, instance_id: &str) -> bool {
        self.isolated.contains(instance_id)
    }

    /// Set isolation; returns true when the value changed. Unknown IDs are ignored.
    pub fn set_isolated(&mut self, instance_id: &str, on: bool) -> bool {
        if !self.health_by_instance.contains_key(instance_id) {
            return false;
        }
        if on { self.isolated.insert(instance_id.to_owned()) } else { self.isolated.remove(instance_id) }
    }

    pub fn health(&self, instance_id: &str) -> Option<u16> {
        self.health_by_instance.get(instance_id).copied()
    }

    /// Track a commissioned addition. A known ID keeps its current condition.
    pub fn adopt_instance(&mut self, instance_id: &str) {
        self.health_by_instance.entry(instance_id.to_owned()).or_insert(FULL_HEALTH);
    }

    pub fn adopt_piece(&mut self, instance_id: &str, piece_id: &str) {
        self.adopt_instance(instance_id);
        self.piece_by_instance.entry(instance_id.to_owned()).or_insert_with(|| piece_id.to_owned());
    }

    pub fn set_lost_below(&mut self, lost_below: u16) {
        if (1..FULL_HEALTH).contains(&lost_below) {
            self.lost_below = lost_below;
        }
    }

    pub fn piece_id(&self, instance_id: &str) -> Option<&str> {
        self.piece_by_instance.get(instance_id).map(String::as_str)
    }

    pub fn component_health(&self, instance_id: &str, component: &str) -> Option<u16> {
        if let Some(health) = self.components_by_instance.get(instance_id).and_then(|rows| rows.get(component)) {
            return Some(*health);
        }
        self.health(instance_id)
    }

    pub fn component_lost(&self, instance_id: &str, component: &str) -> bool {
        self.component_health(instance_id, component).is_some_and(|health| health < self.lost_below)
    }

    /// Body below the lost threshold can release stored contents.
    pub fn containment_breached(&self, instance_id: &str) -> bool {
        let Some(piece) = self.piece_id(instance_id) else {
            return self.health(instance_id).is_some_and(|health| health < self.lost_below);
        };
        let Some(rules) = component_table().piece(piece) else {
            return matches!(self.operating(instance_id), Some(OperatingState::Offline | OperatingState::Destroyed));
        };
        rules.components.iter().any(|rule| {
            rule.role == crate::construction::studio_equipment_parts::ComponentRole::Body
                && self.component_lost(instance_id, rule.label())
        })
    }

    /// Restore the condition of IDs present in the current pinned design.
    pub fn restore_condition(&mut self, saved: &Self) {
        for (id, health) in &mut self.health_by_instance {
            if let Some(value) = saved.health(id) {
                *health = value;
            }
        }
        self.isolated = saved
            .isolated
            .iter()
            .filter(|id| self.health_by_instance.contains_key(*id))
            .cloned()
            .collect();
        self.marks_by_instance = saved
            .marks_by_instance
            .iter()
            .filter(|(id, _)| self.health_by_instance.contains_key(*id))
            .map(|(id, marks)| (id.clone(), marks.clone()))
            .collect();
        self.components_by_instance = saved
            .components_by_instance
            .iter()
            .filter(|(id, _)| self.health_by_instance.contains_key(*id))
            .map(|(id, rows)| (id.clone(), rows.clone()))
            .collect();
        for (id, piece) in &saved.piece_by_instance {
            if self.health_by_instance.contains_key(id) {
                self.piece_by_instance.entry(id.clone()).or_insert_with(|| piece.clone());
            }
        }
        if saved.lost_below > 0 {
            self.lost_below = saved.lost_below;
        }
        // An older save has piece health only: each component starts at that health.
        let ids: Vec<String> = self.health_by_instance.keys().cloned().collect();
        for id in ids {
            if self.components_by_instance.contains_key(&id) {
                continue;
            }
            let Some(piece) = self.piece_by_instance.get(&id).cloned() else { continue };
            let Some(rules) = component_table().piece(&piece) else { continue };
            let health = self.health_by_instance[&id];
            if health < FULL_HEALTH {
                self.components_by_instance.insert(
                    id,
                    rules.components.iter().map(|rule| (rule.label().to_owned(), health)).collect(),
                );
            }
        }
    }

    pub fn marks(&self, instance_id: &str) -> &[EquipmentHitMark] {
        self.marks_by_instance.get(instance_id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Record a hit. A ninth mark merges into its nearest neighbour and is never dropped.
    pub fn record_mark(&mut self, instance_id: &str, mark: EquipmentHitMark) {
        if !self.health_by_instance.contains_key(instance_id) {
            return;
        }
        let marks = self.marks_by_instance.entry(instance_id.to_owned()).or_default();
        if marks.len() < MAX_HIT_MARKS {
            marks.push(mark);
            return;
        }
        let nearest = marks
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let da = (a.x_m - mark.x_m).hypot(a.y_m - mark.y_m);
                let db = (b.x_m - mark.x_m).hypot(b.y_m - mark.y_m);
                da.total_cmp(&db)
            })
            .map(|(i, _)| i)
            .unwrap_or(0);
        let kept = &mut marks[nearest];
        let dist = (kept.x_m - mark.x_m).hypot(kept.y_m - mark.y_m);
        kept.radius_m = kept.radius_m.max(dist + mark.radius_m);
        kept.strength = kept.strength.saturating_add(mark.strength);
    }

    pub fn apply_damage(&mut self, instance_id: &str, amount: u16) -> Option<u16> {
        let health = self.health_by_instance.get_mut(instance_id)?;
        *health = health.saturating_sub(amount);
        Some(*health)
    }

    pub fn apply_component_damage(
        &mut self,
        instance_id: &str,
        component: &str,
        amount: u16,
        rules: &crate::construction::studio_equipment_parts::PieceComponents,
    ) -> Option<u16> {
        if !self.health_by_instance.contains_key(instance_id) {
            return None;
        }
        let piece_health = self.health_by_instance[instance_id];
        let rows = self.components_by_instance.entry(instance_id.to_owned()).or_insert_with(|| {
            rules.components.iter().map(|rule| (rule.label().to_owned(), piece_health)).collect()
        });
        let health = rows.entry(component.to_owned()).or_insert(piece_health);
        *health = health.saturating_sub(amount);
        let mut total = 0.0f32;
        for rule in &rules.components {
            let value = rows.get(rule.label()).copied().unwrap_or(piece_health);
            total += f32::from(value) * rule.share;
        }
        let weighted = total.round().clamp(0.0, f32::from(FULL_HEALTH)) as u16;
        self.health_by_instance.insert(instance_id.to_owned(), weighted);
        if rows.values().all(|value| *value >= FULL_HEALTH) {
            self.components_by_instance.remove(instance_id);
        }
        Some(weighted)
    }

    /// Restore one component to full health and recompute the piece total.
    /// Marks that struck this component clear; other marks stay.
    pub fn repair_component(
        &mut self,
        instance_id: &str,
        component: &str,
        rules: &crate::construction::studio_equipment_parts::PieceComponents,
    ) -> Option<u16> {
        if !self.health_by_instance.contains_key(instance_id) {
            return None;
        }
        let piece_health = self.health_by_instance[instance_id];
        let rows = self.components_by_instance.entry(instance_id.to_owned()).or_insert_with(|| {
            rules.components.iter().map(|rule| (rule.label().to_owned(), piece_health)).collect()
        });
        let health = rows.entry(component.to_owned()).or_insert(piece_health);
        if *health >= FULL_HEALTH {
            return Some(piece_health);
        }
        *health = FULL_HEALTH;
        let mut total = 0.0f32;
        for rule in &rules.components {
            let value = rows.get(rule.label()).copied().unwrap_or(piece_health);
            total += f32::from(value) * rule.share;
        }
        let weighted = total.round().clamp(0.0, f32::from(FULL_HEALTH)) as u16;
        self.health_by_instance.insert(instance_id.to_owned(), weighted);
        if let Some(marks) = self.marks_by_instance.get_mut(instance_id) {
            marks.retain(|mark| mark.component != component);
            if marks.is_empty() {
                self.marks_by_instance.remove(instance_id);
            }
        }
        if rows.values().all(|value| *value >= FULL_HEALTH) {
            self.components_by_instance.remove(instance_id);
            self.marks_by_instance.remove(instance_id);
            self.health_by_instance.insert(instance_id.to_owned(), FULL_HEALTH);
            return Some(FULL_HEALTH);
        }
        Some(weighted)
    }

    pub fn repair(&mut self, instance_id: &str, amount: u16) -> Option<u16> {
        let health = self.health_by_instance.get_mut(instance_id)?;
        let before = *health;
        *health = health.saturating_add(amount).min(FULL_HEALTH);
        let after = *health;
        if let Some(rows) = self.components_by_instance.get_mut(instance_id) {
            for value in rows.values_mut() {
                *value = value.saturating_add(amount).min(FULL_HEALTH);
            }
            if rows.values().all(|value| *value >= FULL_HEALTH) {
                self.components_by_instance.remove(instance_id);
            }
        }
        if after > before {
            if after >= FULL_HEALTH {
                self.marks_by_instance.remove(instance_id);
            } else if let Some(marks) = self.marks_by_instance.get_mut(instance_id) {
                if !marks.is_empty() {
                    marks.remove(0);
                }
                if marks.is_empty() {
                    self.marks_by_instance.remove(instance_id);
                }
            }
        }
        Some(after)
    }

    pub fn operating(&self, instance_id: &str) -> Option<OperatingState> {
        let health = self.health(instance_id)?;
        Some(if self.body_or_support_lost(instance_id) {
            OperatingState::Destroyed
        } else if health > 0 && self.is_isolated(instance_id) {
            OperatingState::Isolated
        } else if self.drive_lost(instance_id) {
            OperatingState::Offline
        } else {
            operating_from_health(health)
        })
    }

    /// Usable capacity in permille: full when online, health when derated, else zero.
    pub fn capacity_permille(&self, instance_id: &str) -> Option<u16> {
        let health = self.health(instance_id)?;
        if self.is_isolated(instance_id) || self.body_or_support_lost(instance_id) || self.drive_lost(instance_id) {
            return Some(0);
        }
        let mut capacity = match operating_from_health(health) {
            OperatingState::Online => FULL_HEALTH,
            OperatingState::Derated => health,
            _ => 0,
        };
        if self.controls_lost(instance_id) {
            capacity = ((u32::from(capacity) * 9) / 10) as u16;
        }
        Some(capacity)
    }

    fn role_lost(&self, instance_id: &str, role: crate::construction::studio_equipment_parts::ComponentRole) -> bool {
        let Some(piece) = self.piece_id(instance_id) else { return false };
        component_table().piece(piece).is_some_and(|rules| {
            rules.components.iter().any(|rule| rule.role == role && self.component_lost(instance_id, rule.label()))
        })
    }

    fn body_or_support_lost(&self, instance_id: &str) -> bool {
        self.role_lost(instance_id, crate::construction::studio_equipment_parts::ComponentRole::Body)
            || self.role_lost(instance_id, crate::construction::studio_equipment_parts::ComponentRole::Support)
    }

    fn drive_lost(&self, instance_id: &str) -> bool {
        self.role_lost(instance_id, crate::construction::studio_equipment_parts::ComponentRole::Drive)
    }

    pub fn controls_lost(&self, instance_id: &str) -> bool {
        self.role_lost(instance_id, crate::construction::studio_equipment_parts::ComponentRole::Controls)
    }

    pub fn lost_ports(&self, instance_id: &str) -> Vec<String> {
        let Some(piece) = self.piece_id(instance_id) else { return Vec::new() };
        component_table().piece(piece).map(|rules| {
            rules.components.iter().filter(|rule| {
                rule.role == crate::construction::studio_equipment_parts::ComponentRole::Connection
                    && self.component_lost(instance_id, rule.label())
            }).map(|rule| rule.label().to_owned()).collect()
        }).unwrap_or_default()
    }

    pub fn port_open(&self, instance_id: &str, port: &str) -> bool {
        !self.lost_ports(instance_id).iter().any(|lost| lost == port)
    }

    /// A stage that cannot take feed, or a piece whose every connection is lost, publishes no capacity.
    pub fn published_capacity_permille(&self, instance_id: &str) -> Option<u16> {
        let capacity = self.capacity_permille(instance_id)?;
        if capacity == 0 {
            return Some(0);
        }
        let lost = self.lost_ports(instance_id);
        if lost.iter().any(|port| matches!(port.as_str(), "feed" | "in" | "fill")) {
            return Some(0);
        }
        let Some(piece) = self.piece_id(instance_id) else { return Some(capacity) };
        let connections = component_table().piece(piece).map(|rules| {
            rules.components.iter().filter(|rule| {
                rule.role == crate::construction::studio_equipment_parts::ComponentRole::Connection
            }).count()
        }).unwrap_or(0);
        if connections > 0 && lost.len() == connections {
            Some(0)
        } else {
            Some(capacity)
        }
    }

    pub fn stopped_by(&self, instance_id: &str) -> Option<String> {
        let piece = self.piece_id(instance_id)?;
        let rules = component_table().piece(piece)?;
        for role in [
            crate::construction::studio_equipment_parts::ComponentRole::Body,
            crate::construction::studio_equipment_parts::ComponentRole::Support,
            crate::construction::studio_equipment_parts::ComponentRole::Drive,
            crate::construction::studio_equipment_parts::ComponentRole::Controls,
        ] {
            if let Some(rule) = rules.components.iter().find(|rule| {
                rule.role == role && self.component_lost(instance_id, rule.label())
            }) {
                return Some(rule.label().to_owned());
            }
        }
        None
    }

    pub fn support_blocks_bay(&self, instance_id: &str) -> bool {
        self.role_lost(instance_id, crate::construction::studio_equipment_parts::ComponentRole::Support)
    }

    pub fn component_rows(&self, instance_id: &str) -> BTreeMap<String, u16> {
        self.components_by_instance.get(instance_id).cloned().unwrap_or_default()
    }

    pub fn instances(&self) -> impl Iterator<Item = (&str, u16)> {
        self.health_by_instance.iter().map(|(id, h)| (id.as_str(), *h))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatingState {
    Online,
    Derated,
    Offline,
    Destroyed,
    /// Operator-isolated while health remains.
    Isolated,
}

fn operating_from_health(health: u16) -> OperatingState {
    match health {
        700.. => OperatingState::Online,
        300..=699 => OperatingState::Derated,
        1..=299 => OperatingState::Offline,
        0 => OperatingState::Destroyed,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StudioEquipmentRequestKind {
    Damage(u16),
    DamageComponent { component: String, amount: u16 },
    Repair(u16),
    RepairComponent { component: String },
    Isolate(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudioEquipmentRequest {
    pub site: Entity,
    pub instance_id: String,
    pub kind: StudioEquipmentRequestKind,
    /// Hit to record with a damage request. Absent on repair, isolate, and older callers.
    pub mark: Option<EquipmentHitMark>,
}

/// Published copy of equipment condition and marks. Readers use this, not the live component.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct StudioEquipmentFrame {
    pub sites: Vec<StudioEquipmentSiteFrame>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudioEquipmentSiteFrame {
    pub site: Entity,
    pub pieces: Vec<StudioEquipmentPieceFrame>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudioEquipmentPieceFrame {
    pub instance_id: String,
    pub health: u16,
    pub isolated: bool,
    pub marks: Vec<EquipmentHitMark>,
    pub components: BTreeMap<String, u16>,
    pub stopped_by: Option<String>,
    pub lost_ports: Vec<String>,
    pub blocks_bay: bool,
}

/// One writer of [`StudioEquipmentFrame`]: copies state after the apply step.
pub fn publish_studio_equipment_frame_system(
    sites: Query<(Entity, &StudioEquipmentState)>,
    mut frame: ResMut<StudioEquipmentFrame>,
) {
    let mut next: Vec<_> = sites
        .iter()
        .map(|(site, state)| {
            let mut pieces: Vec<_> = state
                .instances()
                .map(|(id, health)| StudioEquipmentPieceFrame {
                    instance_id: id.to_owned(),
                    health,
                    isolated: state.is_isolated(id),
                    marks: state.marks(id).to_vec(),
                    components: state.component_rows(id),
                    stopped_by: state.stopped_by(id),
                    lost_ports: state.lost_ports(id),
                    blocks_bay: state.support_blocks_bay(id),
                })
                .collect();
            pieces.sort_by(|a, b| a.instance_id.cmp(&b.instance_id));
            StudioEquipmentSiteFrame { site, pieces }
        })
        .collect();
    next.sort_by_key(|row| row.site);
    if frame.sites != next {
        frame.sites = next;
    }
}

/// Request queue drained by the single writer of [`StudioEquipmentState`].
#[derive(Resource, Default)]
pub struct StudioEquipmentRequestQueue {
    pending: Vec<StudioEquipmentRequest>,
}

impl StudioEquipmentRequestQueue {
    pub fn push(&mut self, request: StudioEquipmentRequest) {
        self.pending.push(request);
    }

    fn drain(&mut self) -> Vec<StudioEquipmentRequest> {
        std::mem::take(&mut self.pending)
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum StudioEquipmentSet {
    Apply,
}

/// Sole writer of [`StudioEquipmentState`]; mutates only when the value changes.
pub fn apply_studio_equipment_requests_system(
    mut queue: ResMut<StudioEquipmentRequestQueue>,
    mut sites: Query<&mut StudioEquipmentState>,
    table: Option<Res<crate::construction::studio_equipment_parts::EquipmentComponentsTable>>,
    mut warned: Local<bool>,
) {
    let lost_below = table.as_ref().map(|table| table.lost_below).unwrap_or(250);
    for request in queue.drain() {
        let Ok(mut state) = sites.get_mut(request.site) else {
            if !*warned {
                *warned = true;
                warn!("studio equipment request for unknown site {:?}", request.site);
            }
            continue;
        };
        state.set_lost_below(lost_below);
        let Some(current) = state.health(&request.instance_id) else {
            if !*warned {
                *warned = true;
                warn!("studio equipment request for unknown instance '{}'", request.instance_id);
            }
            continue;
        };
        let kind = request.kind.clone();
        let next = match &kind {
            StudioEquipmentRequestKind::Damage(a) => current.saturating_sub(*a),
            StudioEquipmentRequestKind::DamageComponent { .. } => current,
            StudioEquipmentRequestKind::Repair(a) => current.saturating_add(*a).min(FULL_HEALTH),
            StudioEquipmentRequestKind::RepairComponent { .. } => current,
            StudioEquipmentRequestKind::Isolate(on) => {
                if state.controls_lost(&request.instance_id) {
                    if !*warned {
                        *warned = true;
                        warn!(
                            "{} refused for '{}': controls are lost",
                            if *on { "isolate" } else { "restart" },
                            request.instance_id
                        );
                    }
                    continue;
                }
                if state.is_isolated(&request.instance_id) != *on {
                    state.set_isolated(&request.instance_id, *on);
                }
                continue;
            }
        };
        if matches!(
            kind,
            StudioEquipmentRequestKind::DamageComponent { .. } | StudioEquipmentRequestKind::RepairComponent { .. }
        ) || next != current
        {
            match kind {
                StudioEquipmentRequestKind::Damage(a) => {
                    let before = current;
                    state.apply_damage(&request.instance_id, a);
                    if state.health(&request.instance_id).is_some_and(|health| health < before) {
                        if let Some(mark) = request.mark {
                            state.record_mark(&request.instance_id, mark);
                        }
                    }
                }
                StudioEquipmentRequestKind::DamageComponent { component, amount } => {
                    let before = current;
                    let piece = state.piece_id(&request.instance_id).map(str::to_owned);
                    let rules = piece.as_deref().and_then(|piece| table.as_ref().and_then(|table| table.piece(piece)).cloned());
                    if let Some(rules) = rules {
                        state.apply_component_damage(&request.instance_id, &component, amount, &rules);
                    } else {
                        state.apply_damage(&request.instance_id, amount);
                    }
                    if let Some(mut mark) = request.mark {
                        mark.component = component;
                        state.record_mark(&request.instance_id, mark);
                    }
                    let _ = before;
                }
                StudioEquipmentRequestKind::Repair(a) => {
                    state.repair(&request.instance_id, a);
                }
                StudioEquipmentRequestKind::RepairComponent { component } => {
                    let piece = state.piece_id(&request.instance_id).map(str::to_owned);
                    let rules = piece.as_deref().and_then(|piece| table.as_ref().and_then(|table| table.piece(piece)).cloned());
                    if let Some(rules) = rules {
                        state.repair_component(&request.instance_id, &component, &rules);
                    }
                }
                StudioEquipmentRequestKind::Isolate(_) => {}
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn inst(id: &str) -> StudioEquipmentInstance {
        StudioEquipmentInstance { instance_id: id.into(), piece_id: "p".into(), x: 0, y: 0, turn: 0 }
    }

    #[test]
    fn thresholds() {
        let mut s = StudioEquipmentState::new(&[inst("a")]);
        assert_eq!(s.operating("a"), Some(OperatingState::Online));
        s.apply_damage("a", 300);
        assert_eq!(s.operating("a"), Some(OperatingState::Online));
        assert_eq!(s.capacity_permille("a"), Some(1000));
        s.apply_damage("a", 1);
        assert_eq!(s.operating("a"), Some(OperatingState::Derated));
        assert_eq!(s.capacity_permille("a"), Some(699));
        s.apply_damage("a", 399);
        assert_eq!(s.operating("a"), Some(OperatingState::Derated));
        s.apply_damage("a", 1);
        assert_eq!(s.operating("a"), Some(OperatingState::Offline));
        assert_eq!(s.capacity_permille("a"), Some(0));
        s.apply_damage("a", 299);
        assert_eq!(s.operating("a"), Some(OperatingState::Destroyed));
    }

    #[test]
    fn identical_instances_independent() {
        let mut s = StudioEquipmentState::new(&[inst("a"), inst("b")]);
        s.apply_damage("a", 500);
        assert_eq!(s.health("a"), Some(500));
        assert_eq!(s.health("b"), Some(1000));
        assert_eq!(s.instances().count(), 2);
    }

    #[test]
    fn damage_clamps_and_unknown_ignored() {
        let mut s = StudioEquipmentState::new(&[inst("a")]);
        s.apply_damage("a", 5000);
        s.apply_damage("a", 10);
        assert_eq!(s.operating("a"), Some(OperatingState::Destroyed));
        assert_eq!(s.apply_damage("zzz", 10), None);
        assert_eq!(s.operating("zzz"), None);
    }

    #[test]
    fn isolate_zeroes_capacity_and_restore_returns_it() {
        let mut world = World::new();
        world.init_resource::<StudioEquipmentRequestQueue>();
        let site = world.spawn(StudioEquipmentState::new(&[inst("a")])).id();
        let send = |world: &mut World, on: bool| {
            world.resource_mut::<StudioEquipmentRequestQueue>().push(StudioEquipmentRequest {
                site,
                instance_id: "a".into(),
                kind: StudioEquipmentRequestKind::Isolate(on),
                mark: None,
            });
            let _ = world.run_system_once(apply_studio_equipment_requests_system);
        };
        send(&mut world, true);
        let s = world.get::<StudioEquipmentState>(site).unwrap();
        assert_eq!(s.capacity_permille("a"), Some(0));
        assert_eq!(s.operating("a"), Some(OperatingState::Isolated));
        assert_eq!(s.health("a"), Some(1000));
        send(&mut world, false);
        let s = world.get::<StudioEquipmentState>(site).unwrap();
        assert_eq!(s.capacity_permille("a"), Some(1000));
        assert_eq!(s.operating("a"), Some(OperatingState::Online));
    }

    #[test]
    fn repair_clamps() {
        let mut s = StudioEquipmentState::new(&[inst("a")]);
        s.apply_damage("a", 100);
        assert_eq!(s.repair("a", 5000), Some(1000));
    }

    #[test]
    fn system_applies_and_skips_unchanged() {
        let mut world = World::new();
        world.init_resource::<StudioEquipmentRequestQueue>();
        let site = world.spawn(StudioEquipmentState::new(&[inst("a")])).id();
        {
            let mut q = world.resource_mut::<StudioEquipmentRequestQueue>();
            q.push(StudioEquipmentRequest { site, instance_id: "a".into(), kind: StudioEquipmentRequestKind::Damage(400), mark: None });
            q.push(StudioEquipmentRequest { site, instance_id: "nope".into(), kind: StudioEquipmentRequestKind::Damage(400), mark: None });
        }
        let _ = world.run_system_once(apply_studio_equipment_requests_system);
        assert_eq!(world.get::<StudioEquipmentState>(site).unwrap().health("a"), Some(600));
    }

    fn mark(x: f32, blast: u64) -> EquipmentHitMark {
        EquipmentHitMark { x_m: x, y_m: 1.0, radius_m: 2.0, strength: 100, blast, component: String::new() }
    }

    #[test]
    fn ninth_mark_merges_and_covered_radius_does_not_shrink() {
        let mut s = StudioEquipmentState::new(&[inst("a")]);
        for i in 0..8 {
            s.record_mark("a", mark(i as f32 * 3.0, i));
        }
        let before: f32 = s.marks("a").iter().map(|m| m.radius_m).sum();
        s.record_mark("a", mark(0.2, 9));
        assert_eq!(s.marks("a").len(), MAX_HIT_MARKS);
        let after: f32 = s.marks("a").iter().map(|m| m.radius_m).sum();
        assert!(after >= before, "{after} < {before}");
        assert!(s.marks("a")[0].radius_m >= 2.0);
    }

    #[test]
    fn repair_clears_marks_oldest_first_and_none_remain_at_full() {
        let mut s = StudioEquipmentState::new(&[inst("a")]);
        s.apply_damage("a", 400);
        s.record_mark("a", mark(0.0, 1));
        s.record_mark("a", mark(4.0, 2));
        s.repair("a", 50);
        assert_eq!(s.marks("a").len(), 1);
        assert_eq!(s.marks("a")[0].blast, 2);
        s.repair("a", 1000);
        assert!(s.marks("a").is_empty());
    }

    #[test]
    fn marks_round_trip_and_old_save_loads_empty() {
        let mut s = StudioEquipmentState::new(&[inst("a")]);
        s.apply_damage("a", 200);
        s.record_mark("a", mark(1.5, 4));
        let json = serde_json::to_string(&s).unwrap();
        let loaded: StudioEquipmentState = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.marks("a"), s.marks("a"));
        let old: StudioEquipmentState = serde_json::from_str(
            r#"{"health_by_instance":{"a":800},"isolated":[]}"#,
        ).unwrap();
        assert_eq!(old.health("a"), Some(800));
        assert!(old.marks("a").is_empty());
    }

    #[test]
    fn published_frame_carries_state_and_marks() {
        let mut world = World::new();
        world.init_resource::<StudioEquipmentFrame>();
        let mut state = StudioEquipmentState::new(&[inst("a"), inst("b")]);
        state.apply_damage("a", 100);
        state.record_mark("a", mark(0.5, 1));
        world.spawn(state);
        let _ = world.run_system_once(publish_studio_equipment_frame_system);
        let frame = world.resource::<StudioEquipmentFrame>();
        assert_eq!(frame.sites.len(), 1);
        assert_eq!(frame.sites[0].pieces.len(), 2);
        let a = frame.sites[0].pieces.iter().find(|p| p.instance_id == "a").unwrap();
        assert_eq!(a.health, 900);
        assert!(!a.isolated);
        assert_eq!(a.marks.len(), 1);
    }

    #[test]
    fn marks_leave_health_capacity_and_operating_unchanged() {
        let mut plain = StudioEquipmentState::new(&[inst("a")]);
        let mut marked = StudioEquipmentState::new(&[inst("a")]);
        plain.apply_damage("a", 400);
        marked.apply_damage("a", 400);
        marked.record_mark("a", mark(1.0, 3));
        assert_eq!(plain.health("a"), marked.health("a"));
        assert_eq!(plain.capacity_permille("a"), marked.capacity_permille("a"));
        assert_eq!(plain.operating("a"), marked.operating("a"));
        assert!(plain.marks("a").is_empty());
        assert_eq!(marked.marks("a").len(), 1);
    }

    #[test]
    fn a_damage_request_with_a_mark_records_it() {
        let mut world = World::new();
        world.init_resource::<StudioEquipmentRequestQueue>();
        let site = world.spawn(StudioEquipmentState::new(&[inst("a")])).id();
        world.resource_mut::<StudioEquipmentRequestQueue>().push(StudioEquipmentRequest {
            site,
            instance_id: "a".into(),
            kind: StudioEquipmentRequestKind::Damage(200),
            mark: Some(mark(0.0, 3)),
        });
        let _ = world.run_system_once(apply_studio_equipment_requests_system);
        let hit = world.get::<StudioEquipmentState>(site).unwrap();
        assert_eq!(hit.health("a"), Some(800));
        assert_eq!(hit.marks("a").len(), 1);
        assert_eq!(hit.marks("a")[0].blast, 3);
        assert!(hit.marks("a")[0].component.is_empty());
    }

    #[test]
    fn marked_refinery_save_size_is_recorded() {
        let ids: Vec<_> = (0..10).map(|i| inst(&format!("p{i}"))).collect();
        let mut s = StudioEquipmentState::new(&ids);
        for id in &ids {
            s.apply_damage(&id.instance_id, 100);
            for n in 0..8 {
                s.record_mark(&id.instance_id, mark(n as f32, n));
            }
        }
        let bytes = serde_json::to_vec(&s).unwrap().len();
        assert!(bytes > 0);
        // Size of a refinery with every piece marked, for the DMG-MARKS card.
        eprintln!("marked refinery equipment state bytes: {bytes}");
        assert!(bytes < 64_000, "{bytes}");
    }

    fn tank(id: &str) -> StudioEquipmentInstance {
        StudioEquipmentInstance { instance_id: id.into(), piece_id: "product_tank_pen".into(), x: 0, y: 0, turn: 0 }
    }

    fn pump(id: &str) -> StudioEquipmentInstance {
        StudioEquipmentInstance { instance_id: id.into(), piece_id: "cdu_column".into(), x: 0, y: 0, turn: 0 }
    }

    fn rules(piece: &str) -> crate::construction::studio_equipment_parts::PieceComponents {
        crate::construction::studio_equipment_parts::EquipmentComponentsTable::default()
            .piece(piece)
            .expect("piece rules")
            .clone()
    }

    #[test]
    fn component_damage_weights_piece_health_and_old_save_fills_components() {
        let mut state = StudioEquipmentState::new(&[tank("t")]);
        let piece = rules("product_tank_pen");
        state.apply_component_damage("t", "Body", 400, &piece);
        let body = state.component_health("t", "Body").unwrap();
        let controls = state.component_health("t", "Controls").unwrap();
        assert_eq!(body, 600);
        assert_eq!(controls, 1000);
        let weighted = state.health("t").unwrap();
        assert!(weighted < 1000 && weighted > body, "{weighted}");
        let json = serde_json::to_string(&state).unwrap();
        let loaded: StudioEquipmentState = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.component_health("t", "Body"), Some(600));

        let mut fresh = StudioEquipmentState::new(&[tank("t")]);
        let old: StudioEquipmentState = serde_json::from_str(r#"{"health_by_instance":{"t":800},"isolated":[]}"#).unwrap();
        fresh.restore_condition(&old);
        assert_eq!(fresh.health("t"), Some(800));
        assert_eq!(fresh.component_health("t", "Body"), Some(800));
        assert_eq!(fresh.component_health("t", "fill"), Some(800));
    }

    #[test]
    fn lost_roles_stop_the_piece_and_name_the_cause() {
        let tank_rules = rules("product_tank_pen");
        let mut drive_piece = StudioEquipmentState::new(&[pump("c")]);
        let column = rules("cdu_column");
        drive_piece.apply_component_damage("c", "Drive", 800, &column);
        assert!(drive_piece.component_health("c", "Drive").unwrap() < 250);
        assert_eq!(drive_piece.operating("c"), Some(OperatingState::Offline));
        assert_eq!(drive_piece.capacity_permille("c"), Some(0));
        assert!(!drive_piece.containment_breached("c"));
        assert_eq!(drive_piece.stopped_by("c").as_deref(), Some("Drive"));

        let mut body = StudioEquipmentState::new(&[tank("t")]);
        body.apply_component_damage("t", "Body", 800, &tank_rules);
        assert_eq!(body.operating("t"), Some(OperatingState::Destroyed));
        assert!(body.containment_breached("t"));

        let mut ports = StudioEquipmentState::new(&[tank("t")]);
        ports.apply_component_damage("t", "fill", 800, &tank_rules);
        assert!(!ports.port_open("t", "fill"));
        assert!(ports.port_open("t", "draw"));
        assert_eq!(ports.published_capacity_permille("t"), Some(0));

        let mut controls = StudioEquipmentState::new(&[tank("t")]);
        let before = controls.capacity_permille("t").unwrap();
        controls.apply_component_damage("t", "Controls", 800, &tank_rules);
        assert!(controls.controls_lost("t"));
        assert!(controls.capacity_permille("t").unwrap() < before);

        let mut support = StudioEquipmentState::new(&[tank("t")]);
        support.apply_component_damage("t", "Support", 800, &tank_rules);
        assert_eq!(support.operating("t"), Some(OperatingState::Destroyed));
        assert!(support.support_blocks_bay("t"));
        assert!(!support.containment_breached("t"));
    }

    #[test]
    fn isolate_is_refused_while_controls_are_lost() {
        let mut world = World::new();
        world.init_resource::<StudioEquipmentRequestQueue>();
        world.insert_resource(crate::construction::studio_equipment_parts::EquipmentComponentsTable::default());
        let mut state = StudioEquipmentState::new(&[tank("t")]);
        state.apply_component_damage("t", "Controls", 800, &rules("product_tank_pen"));
        let site = world.spawn(state).id();
        world.resource_mut::<StudioEquipmentRequestQueue>().push(StudioEquipmentRequest {
            site,
            instance_id: "t".into(),
            kind: StudioEquipmentRequestKind::Isolate(true),
            mark: None,
        });
        let _ = world.run_system_once(apply_studio_equipment_requests_system);
        let state = world.get::<StudioEquipmentState>(site).unwrap();
        assert!(!state.is_isolated("t"));
    }

    #[test]
    fn repairing_one_component_restarts_the_unit_and_clears_only_its_marks() {
        let mut world = World::new();
        world.init_resource::<StudioEquipmentRequestQueue>();
        world.insert_resource(crate::construction::studio_equipment_parts::EquipmentComponentsTable::default());
        let mut state = StudioEquipmentState::new(&[pump("c")]);
        let column = rules("cdu_column");
        state.apply_component_damage("c", "Drive", 800, &column);
        state.apply_component_damage("c", "Body", 100, &column);
        state.record_mark("c", EquipmentHitMark {
            x_m: 6.0, y_m: 3.0, radius_m: 1.0, strength: 800, blast: 1, component: "Drive".into(),
        });
        state.record_mark("c", EquipmentHitMark {
            x_m: 3.0, y_m: 4.0, radius_m: 1.0, strength: 100, blast: 2, component: "Body".into(),
        });
        assert_eq!(state.operating("c"), Some(OperatingState::Offline));
        let site = world.spawn(state).id();
        world.resource_mut::<StudioEquipmentRequestQueue>().push(StudioEquipmentRequest {
            site,
            instance_id: "c".into(),
            kind: StudioEquipmentRequestKind::RepairComponent { component: "Drive".into() },
            mark: None,
        });
        let _ = world.run_system_once(apply_studio_equipment_requests_system);
        let state = world.get::<StudioEquipmentState>(site).unwrap();
        assert_eq!(state.component_health("c", "Drive"), Some(1000));
        assert!(state.component_health("c", "Body").unwrap() < 1000);
        assert_ne!(state.operating("c"), Some(OperatingState::Offline));
        assert_eq!(state.marks("c").len(), 1);
        assert_eq!(state.marks("c")[0].component, "Body");
    }

    #[test]
    fn component_shares_rebuild_piece_health() {
        let mut state = StudioEquipmentState::new(&[tank("t")]);
        let piece = rules("product_tank_pen");
        state.apply_component_damage("t", "Body", 400, &piece);
        state.apply_component_damage("t", "Controls", 200, &piece);
        let mut total = 0.0f32;
        for rule in &piece.components {
            total += f32::from(state.component_health("t", rule.label()).unwrap()) * rule.share;
        }
        assert_eq!(state.health("t"), Some(total.round() as u16));
    }
}
