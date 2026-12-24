//! Play save: damage of power lines and grid yards, the repairs queued for them, and the material
//! bills of unfinished lines. Lines are keyed by link id (stored in the utility network), yards by
//! node key. Without the file the whole grid is sound and no line waits for material.

use std::io::ErrorKind;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::destruction::DamageRecord;
use crate::construction::{
    PowerLineCutToast, PowerLineDamageBook, PowerLineSegmentHealth, PowerLineWorksBook, PowerNodeDamageBook,
    PowerNodeHealth, PowerNodeKind, PowerRepairJob, PowerRepairQueue,
};
use crate::infrastructure::utility::UtilityGraph;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::io::save::{read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested, WorldSaveBundleSettings};

const POWER_DAMAGE_OVERLAY_REL_PATH: &str = "overlays/power_damage.ron";
const POWER_DAMAGE_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SavedLine {
    link_id: u64,
    hp: f32,
    max_hp: f32,
    destroyed: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SavedNode {
    key: String,
    hp: f32,
    max_hp: f32,
    destroyed: bool,
    causes: DamageRecord,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SavedRepair {
    id: u64,
    link_id: u64,
    /// Set for a transformer or substation job.
    node_key: Option<String>,
    label: String,
    priority: u8,
    parts_have: u32,
    parts_need: u32,
    ticks_remaining: u32,
    blocked_reason: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PowerDamageOverlaySnapshot {
    schema_version: u32,
    lines: Vec<SavedLine>,
    nodes: Vec<SavedNode>,
    repairs: Vec<SavedRepair>,
    cuts_applied: u32,
    knockouts_applied: u32,
    next_repair_id: u64,
    repairs_completed: u32,
    #[serde(default)]
    works: PowerLineWorksBook,
}

#[must_use]
pub fn build_power_damage_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: "power_damage".into(),
        artifact_path: POWER_DAMAGE_OVERLAY_REL_PATH.into(),
    }]
}

fn capture(
    graph: &UtilityGraph,
    lines: &PowerLineDamageBook,
    nodes: &PowerNodeDamageBook,
    queue: &PowerRepairQueue,
    works: Option<&PowerLineWorksBook>,
) -> PowerDamageOverlaySnapshot {
    let key_of = |id: u64| graph.nodes.iter().find(|n| n.id == id).map(|n| n.key.clone());
    let mut saved_lines: Vec<SavedLine> = lines
        .segments
        .values()
        .filter(|s| s.destroyed || s.hp != s.max_hp)
        .map(|s| SavedLine { link_id: s.link_id, hp: s.hp, max_hp: s.max_hp, destroyed: s.destroyed })
        .collect();
    saved_lines.sort_by_key(|s| s.link_id);
    let mut saved_nodes: Vec<SavedNode> = nodes
        .nodes
        .values()
        .filter(|n| n.destroyed || n.hp != n.max_hp || !n.causes.is_empty())
        .filter_map(|n| {
            let key = key_of(n.node_id)?;
            Some(SavedNode { key, hp: n.hp, max_hp: n.max_hp, destroyed: n.destroyed, causes: n.causes })
        })
        .collect();
    saved_nodes.sort_by(|a, b| a.key.cmp(&b.key));
    let repairs = queue
        .jobs
        .iter()
        .filter_map(|j| {
            let node_key = match j.node_id {
                Some(id) => Some(key_of(id)?),
                None => None,
            };
            Some(SavedRepair {
                id: j.id,
                link_id: j.link_id,
                node_key,
                label: j.label.clone(),
                priority: j.priority,
                parts_have: j.parts_have,
                parts_need: j.parts_need,
                ticks_remaining: j.ticks_remaining,
                blocked_reason: j.blocked_reason.clone(),
            })
        })
        .collect();
    PowerDamageOverlaySnapshot {
        schema_version: POWER_DAMAGE_SCHEMA_V1,
        lines: saved_lines,
        nodes: saved_nodes,
        repairs,
        cuts_applied: lines.cuts_applied,
        knockouts_applied: nodes.knockouts_applied,
        next_repair_id: queue.next_id,
        repairs_completed: queue.completed,
        works: works.map(PowerLineWorksBook::to_save).unwrap_or_default(),
    }
}

/// Written even when empty, so a slot saved over does not keep the old rows.
pub fn write_power_damage_overlay_on_save_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    graph: Option<Res<UtilityGraph>>,
    lines: Option<Res<PowerLineDamageBook>>,
    nodes: Option<Res<PowerNodeDamageBook>>,
    queue: Option<Res<PowerRepairQueue>>,
    works: Option<Res<PowerLineWorksBook>>,
) {
    if !flush.0 {
        return;
    }
    let (Some(graph), Some(lines), Some(nodes), Some(queue)) = (graph, lines, nodes, queue) else {
        return;
    };
    let snap = capture(&graph, &lines, &nodes, &queue, works.as_deref());
    let path = settings.bundle_dir.join(POWER_DAMAGE_OVERLAY_REL_PATH);
    if let Err(e) = write_ron_file(&path, &snap) {
        bevy::log::warn!(target: "save::power", "write {}: {e}", path.display());
    }
}

fn read_power_damage_overlay(bundle_dir: &Path) -> Option<PowerDamageOverlaySnapshot> {
    let path = bundle_dir.join(POWER_DAMAGE_OVERLAY_REL_PATH);
    match read_ron_file::<PowerDamageOverlaySnapshot>(&path) {
        Ok(snap) if snap.schema_version == POWER_DAMAGE_SCHEMA_V1 => Some(snap),
        Ok(snap) => {
            bevy::log::warn!(target: "save::power", "{}: unknown version {}", path.display(), snap.schema_version);
            None
        }
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => {
            bevy::log::warn!(target: "save::power", "bad overlay {}: {e}", path.display());
            None
        }
    }
}

/// Replaces the damage books, repair queue and works bills once per successful play load. Runs after the
/// utility network is loaded, so node keys give the loaded ids.
pub fn restore_power_damage_on_play_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    graph: Option<Res<UtilityGraph>>,
    lines: Option<ResMut<PowerLineDamageBook>>,
    nodes: Option<ResMut<PowerNodeDamageBook>>,
    queue: Option<ResMut<PowerRepairQueue>>,
    works: Option<ResMut<PowerLineWorksBook>>,
    toast: Option<ResMut<PowerLineCutToast>>,
) {
    if !flag.0 {
        return;
    }
    let saved = read_power_damage_overlay(&settings.bundle_dir).unwrap_or_default();
    let node_of = |key: &str| {
        graph.as_deref().and_then(|g| g.nodes.iter().find(|n| n.key == key)).map(|n| n.id)
    };
    if let Some(mut lines) = lines {
        lines.cuts_applied = saved.cuts_applied;
        lines.segments = saved
            .lines
            .iter()
            .map(|s| {
                let seg = PowerLineSegmentHealth { link_id: s.link_id, hp: s.hp, max_hp: s.max_hp, destroyed: s.destroyed };
                (s.link_id, seg)
            })
            .collect();
    }
    if let Some(mut nodes) = nodes {
        nodes.knockouts_applied = saved.knockouts_applied;
        nodes.nodes = saved
            .nodes
            .iter()
            .filter_map(|s| {
                let id = node_of(&s.key)?;
                let mut node = PowerNodeHealth::new(id, PowerNodeKind::from_key(&s.key));
                node.hp = s.hp;
                node.max_hp = s.max_hp;
                node.destroyed = s.destroyed;
                node.causes = s.causes;
                Some((id, node))
            })
            .collect();
    }
    if let Some(mut queue) = queue {
        queue.next_id = saved.next_repair_id;
        queue.completed = saved.repairs_completed;
        queue.jobs = saved
            .repairs
            .into_iter()
            .filter_map(|j| {
                let node_id = match j.node_key.as_deref() {
                    Some(key) => Some(node_of(key)?),
                    None => None,
                };
                // A yard job's label ends in the node id.
                let mut label = j.label;
                if let Some(id) = node_id {
                    if let Some(at) = label.find(" · node ") {
                        label.truncate(at);
                        label = format!("{label} · node {id}");
                    }
                }
                Some(PowerRepairJob {
                    id: j.id,
                    link_id: j.link_id,
                    node_id,
                    label,
                    priority: j.priority,
                    parts_have: j.parts_have,
                    parts_need: j.parts_need,
                    ticks_remaining: j.ticks_remaining,
                    blocked_reason: j.blocked_reason,
                })
            })
            .collect();
    }
    if let Some(mut works) = works {
        works.restore(saved.works);
    }
    if let Some(mut toast) = toast {
        *toast = PowerLineCutToast::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::destruction::DamageCause;
    use crate::infrastructure::utility::hydrate_utility_graph_from_snapshot;
    use crate::infrastructure::{UtilityNetworkSnapshot, UTILITY_NETWORK_SCHEMA_V1};

    fn graph(keys: &[&str]) -> UtilityGraph {
        hydrate_utility_graph_from_snapshot(&UtilityNetworkSnapshot {
            schema_version: UTILITY_NETWORK_SCHEMA_V1,
            nodes: keys.iter().map(|k| (*k).into()).collect(),
            edges: vec![],
            power_lines: vec![],
            water_pipes: vec![],
        })
    }

    fn id_of(g: &UtilityGraph, key: &str) -> u64 {
        g.nodes.iter().find(|n| n.key == key).unwrap().id
    }

    fn app(dir: &Path, g: UtilityGraph) -> App {
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .init_resource::<SaveFlushRequested>()
            .init_resource::<PlayHydrateResetRequested>()
            .insert_resource(g)
            .init_resource::<PowerLineDamageBook>()
            .init_resource::<PowerNodeDamageBook>()
            .init_resource::<PowerRepairQueue>()
            .add_systems(Update, (write_power_damage_overlay_on_save_flush, restore_power_damage_on_play_load).chain());
        app
    }

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("power_damage_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn grid_damage_and_queued_repairs_come_back_from_a_save() {
        let dir = temp("rt");
        let old = graph(&["sub_5_0", "xfmr_9_0"]);
        let old_id = id_of(&old, "xfmr_9_0");
        let mut app = app(&dir, old);
        app.world_mut().resource_mut::<PowerLineDamageBook>().cut_segment(11);
        {
            let mut nodes = app.world_mut().resource_mut::<PowerNodeDamageBook>();
            nodes.ensure_node(old_id, PowerNodeKind::Transformer);
            nodes.damage_node_by(old_id, 200.0, DamageCause::Blast);
            let node = nodes.nodes[&old_id].clone();
            let mut queue = app.world_mut().resource_mut::<PowerRepairQueue>();
            queue.enqueue_knocked_node(&node, 1).unwrap();
        }
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;

        // The loaded graph numbers the nodes differently; damage follows the key.
        let loaded = graph(&["xfmr_9_0", "sub_5_0"]);
        let id = id_of(&loaded, "xfmr_9_0");
        assert_ne!(id, old_id);
        app.insert_resource(loaded);
        app.insert_resource(PowerLineDamageBook::default());
        app.insert_resource(PowerNodeDamageBook::default());
        app.insert_resource(PowerRepairQueue::default());
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();

        assert!(app.world().resource::<PowerLineDamageBook>().destroyed_link_ids().contains(&11));
        let nodes = app.world().resource::<PowerNodeDamageBook>();
        assert!(nodes.destroyed_node_ids().contains(&id));
        assert_eq!(nodes.damage_cause_line(id).as_deref(), Some("Damaged by explosions"));
        let queue = app.world().resource::<PowerRepairQueue>();
        assert_eq!(queue.jobs.len(), 1);
        assert_eq!(queue.jobs[0].node_id, Some(id));
        assert_eq!(queue.jobs[0].label, format!("transformer · node {id}"));
        assert_eq!(queue.next_id, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_without_power_damage_loads_a_sound_grid() {
        let dir = temp("old");
        let mut app = app(&dir, graph(&["xfmr_9_0"]));
        app.world_mut().resource_mut::<PowerLineDamageBook>().cut_segment(11);
        app.world_mut().resource_mut::<PowerRepairQueue>().queue_all_damaged(&{
            let mut book = PowerLineDamageBook::default();
            book.cut_segment(11);
            book
        }, 2);
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();
        assert!(app.world().resource::<PowerLineDamageBook>().segments.is_empty());
        assert!(app.world().resource::<PowerRepairQueue>().jobs.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
