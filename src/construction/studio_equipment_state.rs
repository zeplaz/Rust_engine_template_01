//! Per-site condition for authored equipment with stable instance IDs.

use bevy::prelude::*;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const FULL_HEALTH: u16 = 1000;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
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

/// Condition in permille. Identical pieces on the same site have independent condition.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudioEquipmentState {
    #[serde(deserialize_with = "deserialize_health")]
    health_by_instance: BTreeMap<String, u16>,
    /// Operator-isolated instances (a choice, distinct from damage).
    #[serde(default)]
    isolated: BTreeSet<String>,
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
    }

    pub fn apply_damage(&mut self, instance_id: &str, amount: u16) -> Option<u16> {
        let health = self.health_by_instance.get_mut(instance_id)?;
        *health = health.saturating_sub(amount);
        Some(*health)
    }

    pub fn repair(&mut self, instance_id: &str, amount: u16) -> Option<u16> {
        let health = self.health_by_instance.get_mut(instance_id)?;
        *health = health.saturating_add(amount).min(FULL_HEALTH);
        Some(*health)
    }

    pub fn operating(&self, instance_id: &str) -> Option<OperatingState> {
        let health = self.health(instance_id)?;
        Some(if health > 0 && self.is_isolated(instance_id) {
            OperatingState::Isolated
        } else {
            operating_from_health(health)
        })
    }

    /// Usable capacity in permille: full when online, health when derated, else zero.
    pub fn capacity_permille(&self, instance_id: &str) -> Option<u16> {
        let health = self.health(instance_id)?;
        if self.is_isolated(instance_id) {
            return Some(0);
        }
        Some(match operating_from_health(health) {
            OperatingState::Online => FULL_HEALTH,
            OperatingState::Derated => health,
            _ => 0,
        })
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioEquipmentRequestKind {
    Damage(u16),
    Repair(u16),
    Isolate(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudioEquipmentRequest {
    pub site: Entity,
    pub instance_id: String,
    pub kind: StudioEquipmentRequestKind,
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
    mut warned: Local<bool>,
) {
    for request in queue.drain() {
        let Ok(mut state) = sites.get_mut(request.site) else {
            if !*warned {
                *warned = true;
                warn!("studio equipment request for unknown site {:?}", request.site);
            }
            continue;
        };
        let Some(current) = state.health(&request.instance_id) else {
            if !*warned {
                *warned = true;
                warn!("studio equipment request for unknown instance '{}'", request.instance_id);
            }
            continue;
        };
        let next = match request.kind {
            StudioEquipmentRequestKind::Damage(a) => current.saturating_sub(a),
            StudioEquipmentRequestKind::Repair(a) => current.saturating_add(a).min(FULL_HEALTH),
            StudioEquipmentRequestKind::Isolate(on) => {
                if state.is_isolated(&request.instance_id) != on {
                    state.set_isolated(&request.instance_id, on);
                }
                continue;
            }
        };
        if next != current {
            match request.kind {
                StudioEquipmentRequestKind::Damage(a) => state.apply_damage(&request.instance_id, a),
                StudioEquipmentRequestKind::Repair(a) => state.repair(&request.instance_id, a),
                StudioEquipmentRequestKind::Isolate(_) => None,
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
            q.push(StudioEquipmentRequest { site, instance_id: "a".into(), kind: StudioEquipmentRequestKind::Damage(400) });
            q.push(StudioEquipmentRequest { site, instance_id: "nope".into(), kind: StudioEquipmentRequestKind::Damage(400) });
        }
        let _ = world.run_system_once(apply_studio_equipment_requests_system);
        assert_eq!(world.get::<StudioEquipmentState>(site).unwrap().health("a"), Some(600));
    }
}
