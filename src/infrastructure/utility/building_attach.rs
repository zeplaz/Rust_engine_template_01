//! Building ↔ power graph attachment by footprint (PG-7).
//!
//! Sites sit at footprint centres (footprint tiles are [`TILE_METRES_GAMEPLAY`] m map tiles)
//! while line ends snap to 1 m cells, so a building rarely has a node on the exact metre under
//! its transform. A building instead attaches to **every graph node whose 1 m cell centre lies
//! inside its footprint, or within [`POWER_ATTACH_SNAP_M`] of its edge**.
//!
//! Utility buildings also conduct across their own footprint: a plant, substation or
//! transformer fuses its role node and every attached line end into one [`PowerBus`] (a plant
//! bus is a source; a sub/xfmr bus passes any voltage). Ordinary loads never conduct — a
//! factory between two lines does not join them.
//!
//! [`publish_power_attach_book_system`] is the one writer of [`PowerAttachBook`]; it also
//! publishes the powered node set, which [`super::sync_utility_connection_power_system`]
//! turns into `UtilityConnection::connected` and grid topology reads for islands.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use bevy::prelude::*;

use crate::construction::{BuildingDefinitionRegistry, UtilityInfrastructureRole};
use crate::economy::activation::BuildingDefinitionRef;
use bevy::ecs::system::SystemParam;

use crate::entities::production::power::{PowerRatings, PowerSwitchBook, PowerTripBook};
use crate::strategic::SiteFootprint;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::activation_link::{power_blocked_link_ids, powered_utility_node_ids_with_buses};
use super::{UtilityConnection, UtilityGraph, UtilityNetworkKind};

/// Snap tolerance past a footprint edge (m). A line end committed beside a building sits in
/// the 1 m cell next to the edge (cell centre 0.5 m out, 0.71 m on a corner); the cell after
/// that (1.5 m out) is a different lot and does not attach.
pub const POWER_ATTACH_SNAP_M: f32 = 1.0;

/// Index bucket edge (m): one map tile, so a footprint tile probes at most 3×3 buckets.
const ATTACH_BUCKET_M: f32 = TILE_METRES_GAMEPLAY;

/// Spatial key for one building. Footprint tiles win; a missing footprint uses the transform cell.
fn building_spatial_key(transform: &Transform, footprint: Option<&SiteFootprint>) -> u64 {
    let mut hasher = DefaultHasher::new();
    match footprint.filter(|foot| !foot.tiles.is_empty()) {
        Some(foot) => {
            foot.tiles.len().hash(&mut hasher);
            for tile in &foot.tiles {
                tile.x.hash(&mut hasher);
                tile.y.hash(&mut hasher);
            }
        }
        None => {
            transform.translation.x.to_bits().hash(&mut hasher);
            transform.translation.z.to_bits().hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// Graph identity for attachment. Node keys place the 1 m cells; links do not move them.
fn topology_stamp(utility: &UtilityGraph) -> u64 {
    let mut hasher = DefaultHasher::new();
    utility.nodes.len().hash(&mut hasher);
    for node in &utility.nodes {
        node.id.hash(&mut hasher);
        node.key.hash(&mut hasher);
    }
    hasher.finish()
}

/// The 1 m cell a `<kind>_<x>_<z>` node key names (`pwr_`, `plant_`, `sub_`, `xfmr_`, …).
#[must_use]
pub fn utility_node_cell(key: &str) -> Option<IVec2> {
    let mut parts = key.rsplit('_');
    let z = parts.next()?.parse::<i32>().ok()?;
    let x = parts.next()?.parse::<i32>().ok()?;
    parts.next()?; // a kind prefix must remain
    Some(IVec2::new(x, z))
}

/// An axis-aligned world XZ rectangle (m) a building occupies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttachRect {
    pub lo: Vec2,
    pub hi: Vec2,
}

impl AttachRect {
    /// One footprint tile of `tile_m` metres.
    #[must_use]
    pub fn tile(tile: IVec2, tile_m: f32) -> Self {
        let lo = tile.as_vec2() * tile_m;
        Self { lo, hi: lo + Vec2::splat(tile_m) }
    }

    /// The 1 m cell under a transform (entities without a footprint).
    #[must_use]
    pub fn cell_under(transform: &Transform) -> Self {
        let p = transform.translation;
        let lo = Vec2::new(p.x.floor(), p.z.floor());
        Self { lo, hi: lo + Vec2::ONE }
    }

    #[must_use]
    pub fn centre(&self) -> Vec2 {
        (self.lo + self.hi) * 0.5
    }

    fn contains_within(&self, p: Vec2, snap_m: f32) -> bool {
        p.x >= self.lo.x - snap_m
            && p.x <= self.hi.x + snap_m
            && p.y >= self.lo.y - snap_m
            && p.y <= self.hi.y + snap_m
    }
}

/// Footprint tiles as metre rectangles, or the transform's 1 m cell without a footprint.
#[must_use]
pub fn footprint_attach_rects(
    footprint: Option<&SiteFootprint>,
    transform: &Transform,
) -> Vec<AttachRect> {
    match footprint.filter(|f| !f.tiles.is_empty()) {
        Some(f) => f.tiles.iter().map(|t| AttachRect::tile(*t, TILE_METRES_GAMEPLAY)).collect(),
        None => vec![AttachRect::cell_under(transform)],
    }
}

/// Graph nodes bucketed per map tile by their 1 m cell centre (built once per pass).
#[derive(Debug, Default)]
pub struct NodeCellIndex {
    buckets: HashMap<IVec2, Vec<(u64, Vec2)>>,
}

impl NodeCellIndex {
    #[must_use]
    pub fn build(utility: &UtilityGraph) -> Self {
        let mut buckets: HashMap<IVec2, Vec<(u64, Vec2)>> = HashMap::new();
        for node in &utility.nodes {
            if let Some(cell) = utility_node_cell(&node.key) {
                let p = cell.as_vec2() + Vec2::splat(0.5);
                buckets.entry(bucket_of(p)).or_default().push((node.id, p));
            }
        }
        Self { buckets }
    }

    /// Nodes inside any rect or within `snap_m` of its edge, nearest to the rects' centroid
    /// first (ties by id, so the order is stable).
    #[must_use]
    pub fn attach(&self, rects: &[AttachRect], snap_m: f32) -> Vec<u64> {
        if rects.is_empty() || self.buckets.is_empty() {
            return Vec::new();
        }
        let snap_m = snap_m.max(0.0);
        let mut found: HashMap<u64, Vec2> = HashMap::new();
        for rect in rects {
            let b0 = bucket_of(rect.lo - Vec2::splat(snap_m));
            let b1 = bucket_of(rect.hi + Vec2::splat(snap_m));
            for bz in b0.y..=b1.y {
                for bx in b0.x..=b1.x {
                    let Some(nodes) = self.buckets.get(&IVec2::new(bx, bz)) else {
                        continue;
                    };
                    for (id, p) in nodes {
                        if rect.contains_within(*p, snap_m) {
                            found.insert(*id, *p);
                        }
                    }
                }
            }
        }
        let centroid = rects.iter().fold(Vec2::ZERO, |a, r| a + r.centre()) / rects.len() as f32;
        let mut out: Vec<(u64, f32)> = found
            .into_iter()
            .map(|(id, p)| (id, p.distance_squared(centroid)))
            .collect();
        out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        out.into_iter().map(|(id, _)| id).collect()
    }

    /// Nearest node to a transform's 1 m cell within `snap_m`.
    #[must_use]
    pub fn nearest_to_transform(&self, transform: &Transform, snap_m: f32) -> Option<u64> {
        self.attach(&[AttachRect::cell_under(transform)], snap_m).first().copied()
    }
}

fn bucket_of(p: Vec2) -> IVec2 {
    IVec2::new(
        (p.x / ATTACH_BUCKET_M).floor() as i32,
        (p.y / ATTACH_BUCKET_M).floor() as i32,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerBusRole {
    /// Generation: every bus node is a source.
    Plant,
    /// Substation / transformer: any voltage in, any voltage out.
    Bridge,
}

/// A utility building's footprint fused into one electrical node.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerBus {
    pub role: PowerBusRole,
    pub node_ids: Vec<u64>,
    /// The building whose yard this is (`None` in hand-built test graphs).
    pub owner: Option<Entity>,
    /// Yard transfer rating (MW, from `transfer_capacity_mva`); 0 = unrated.
    pub rating_mw: f32,
    /// Most this yard adds to a low voltage, as a share of the rated value; 0 = none.
    pub lift: f32,
}

impl PowerBus {
    #[must_use]
    pub fn new(role: PowerBusRole, node_ids: Vec<u64>) -> Self {
        Self { role, node_ids, owner: None, rating_mw: 0.0, lift: 0.0 }
    }

    #[must_use]
    pub fn owned(mut self, owner: Entity, rating_mw: f32) -> Self {
        self.owner = Some(owner);
        self.rating_mw = if rating_mw.is_finite() { rating_mw.max(0.0) } else { 0.0 };
        self
    }
}

/// Published by [`publish_power_attach_book_system`] (power domain); read-only elsewhere.
#[derive(Resource, Debug, Default)]
pub struct PowerAttachBook {
    /// Graph nodes each power-attached building touches (nearest first).
    pub attach: HashMap<Entity, Vec<u64>>,
    /// Utility-building footprints that conduct.
    pub buses: Vec<PowerBus>,
    /// Nodes energised from a plant this pass (blocked links, works, KO nodes applied).
    pub powered: HashSet<u64>,
    /// Links that do not conduct this pass (damage, works, knocked-out bridge nodes).
    pub blocked_links: HashSet<u64>,
    /// Transformer / substation nodes knocked out (PG-6 / PG-8 strikes).
    pub knocked_out_nodes: HashSet<u64>,
    /// Lines and yards opened by overload protection ([`PowerTripBook`]).
    pub tripped_links: HashSet<u64>,
    pub tripped_yards: HashSet<Entity>,
    /// Hash of the graph links this pass saw.
    pub link_stamp: u64,
    /// Bumped when links, attachment or conduction differ from the previous pass.
    pub revision: u64,
    /// Node-cell index reused while [`topology_stamp`] is unchanged.
    spatial_topology: u64,
    spatial_index: NodeCellIndex,
    /// Per-building footprint key. Attachment ids stay in [`Self::attach`].
    spatial_keys: HashMap<Entity, u64>,
}

impl PowerAttachBook {
    #[must_use]
    pub fn building_powered(&self, entity: Entity) -> bool {
        self.attach
            .get(&entity)
            .is_some_and(|ids| ids.iter().any(|id| self.powered.contains(id)))
    }

    fn same_grid(&self, other: &Self) -> bool {
        self.link_stamp == other.link_stamp
            && self.blocked_links == other.blocked_links
            && self.powered == other.powered
            && self.attach == other.attach
            && self.buses == other.buses
    }
}

fn link_stamp(utility: &UtilityGraph) -> u64 {
    let mut hasher = DefaultHasher::new();
    for e in &utility.power_edges {
        (e.link_id, e.from, e.to).hash(&mut hasher);
    }
    hasher.finish()
}

/// The bus a utility building forms over its attached nodes, if it is one.
#[must_use]
pub fn power_bus_for_role(role: UtilityInfrastructureRole, node_ids: Vec<u64>) -> Option<PowerBus> {
    if node_ids.is_empty() {
        return None;
    }
    let role = match role {
        UtilityInfrastructureRole::PowerPlant => PowerBusRole::Plant,
        UtilityInfrastructureRole::Substation | UtilityInfrastructureRole::Transformer => {
            PowerBusRole::Bridge
        }
    };
    Some(PowerBus::new(role, node_ids))
}

/// Protection + intentional opens (same power domain — one SystemParam).
#[derive(SystemParam)]
pub struct PowerOpenSources<'w> {
    pub trips: Option<Res<'w, PowerTripBook>>,
    pub switches: Option<Res<'w, PowerSwitchBook>>,
}

/// Building defs + PG-18 ratings (keeps publish ≤8 params).
#[derive(SystemParam)]
pub struct PowerAttachDefs<'w> {
    pub registry: Option<Res<'w, BuildingDefinitionRegistry>>,
    pub ratings: Option<Res<'w, PowerRatings>>,
}

/// Rebuild [`PowerAttachBook`] from the graph and power-attached buildings.
pub fn publish_power_attach_book_system(
    utility: Option<Res<UtilityGraph>>,
    presentation: Option<Res<crate::render::PowerMapOverlayPresentation>>,
    works: Option<Res<crate::construction::PowerLineWorksBook>>,
    node_damage: Option<Res<crate::construction::PowerNodeDamageBook>>,
    defs: PowerAttachDefs,
    open: PowerOpenSources,
    buildings: Query<(
        Entity,
        &Transform,
        &UtilityConnection,
        Option<&SiteFootprint>,
        Option<&BuildingDefinitionRef>,
    )>,
    mut book: ResMut<PowerAttachBook>,
) {
    let spatial_topology = book.spatial_topology;
    let mut spatial_index = std::mem::take(&mut book.spatial_index);
    let mut spatial_keys = std::mem::take(&mut book.spatial_keys);
    let cached_attach = book.attach.clone();
    let before = std::mem::take(&mut *book);
    book.revision = before.revision;
    let Some(utility) = utility else {
        return;
    };
    book.link_stamp = link_stamp(&utility);
    let topology = topology_stamp(&utility);
    if spatial_topology != topology || spatial_index.buckets.is_empty() && !utility.nodes.is_empty() {
        spatial_index = NodeCellIndex::build(&utility);
        spatial_keys.clear();
    }
    let destroyed: HashSet<u64> = node_damage
        .as_deref()
        .map(crate::construction::PowerNodeDamageBook::destroyed_node_ids)
        .unwrap_or_default();
    if let Some(sw) = open.switches.as_deref() {
        book.tripped_links.extend(sw.open_link_ids());
    }
    if let Some(t) = open.trips.as_deref() {
        book.tripped_links.extend(t.tripped_links());
    }
    let mut live = HashSet::new();
    for (entity, tf, conn, footprint, def_ref) in &buildings {
        if conn.kind != UtilityNetworkKind::Power {
            continue;
        }
        live.insert(entity);
        let key = building_spatial_key(tf, footprint);
        let ids = if spatial_keys.get(&entity) == Some(&key) {
            cached_attach.get(&entity).cloned().unwrap_or_default()
        } else {
            let rects = footprint_attach_rects(footprint, tf);
            let ids = spatial_index.attach(&rects, POWER_ATTACH_SNAP_M);
            spatial_keys.insert(entity, key);
            ids
        };
        let def = def_ref
            .zip(defs.registry.as_deref())
            .and_then(|(r, reg)| reg.get(r.catalog_id.as_str()));
        let role = def.and_then(|def| UtilityInfrastructureRole::resolve(def.base_catalog_id.as_str(), def.utility_role));
        let bridge = role.is_some_and(|r| r != UtilityInfrastructureRole::PowerPlant);
        // A knocked-out sub/xfmr stops conducting across its yard (PG-6).
        let knocked_out = bridge && ids.iter().any(|id| destroyed.contains(id));
        let tripped = bridge && open.trips.as_deref().is_some_and(|t| t.yard_tripped(entity));
        if tripped {
            book.tripped_yards.insert(entity);
            book.tripped_links.extend(
                utility
                    .power_edges
                    .iter()
                    .filter(|e| ids.contains(&e.from) || ids.contains(&e.to))
                    .map(|e| e.link_id),
            );
        }
        // PG-18: RON yard ratings win when present; else catalog transfer_capacity_mva.
        let catalog_rating = def.map_or(0.0, |d| d.transfer_capacity_mva);
        let rating = match (role, defs.ratings.as_deref()) {
            (Some(UtilityInfrastructureRole::Transformer), Some(r)) => r.yard_mva.transformer,
            (Some(UtilityInfrastructureRole::Substation), Some(r)) => r.yard_mva.substation,
            _ => catalog_rating,
        };
        if let Some(mut bus) = role
            .filter(|_| !knocked_out && !tripped)
            .and_then(|r| power_bus_for_role(r, ids.clone()))
        {
            // GRID-VOLT: a substation adjusts itself, a distribution transformer does not.
            if let (Some(UtilityInfrastructureRole::Substation), Some(r)) = (role, defs.ratings.as_deref()) {
                bus.lift = r.voltage.substation_lift;
            }
            book.buses.push(bus.owned(entity, rating));
        }
        if !ids.is_empty() {
            book.attach.insert(entity, ids);
        }
    }
    let mut blocked = power_blocked_link_ids(
        &utility,
        presentation.as_deref(),
        works.as_deref(),
        node_damage.as_deref(),
    );
    blocked.extend(book.tripped_links.iter().copied());
    let powered = powered_utility_node_ids_with_buses(&utility, &blocked, &book.buses);
    book.powered = powered;
    book.blocked_links = blocked;
    book.knocked_out_nodes = destroyed;
    spatial_keys.retain(|entity, _| live.contains(entity));
    book.spatial_topology = topology;
    book.spatial_index = spatial_index;
    book.spatial_keys = spatial_keys;
    if !book.same_grid(&before) {
        book.revision = before.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::graph::hydrate_utility_graph_from_snapshot;
    use crate::infrastructure::utility::powered_utility_node_ids_with_buses;
    use crate::infrastructure::{PowerLine, UtilityLink, UtilityNetworkSnapshot, VoltageClass};

    fn graph(links: &[(u64, &str, &str, VoltageClass)], extra: &[&str]) -> UtilityGraph {
        let mut nodes: Vec<String> = extra.iter().map(|k| (*k).to_string()).collect();
        for (_, a, b, _) in links {
            for k in [*a, *b] {
                if !nodes.iter().any(|n| n == k) {
                    nodes.push(k.into());
                }
            }
        }
        hydrate_utility_graph_from_snapshot(&UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes,
            edges: links
                .iter()
                .map(|(id, a, b, _)| UtilityLink {
                    id: *id,
                    head: (*a).into(),
                    tail: (*b).into(),
                    utility_type: "power".into(),
                })
                .collect(),
            power_lines: links.iter().map(|(id, _, _, v)| PowerLine { link_id: *id, voltage: *v, owner_slot: 0 }).collect(),
            water_pipes: vec![],
        })
    }

    fn id(g: &UtilityGraph, key: &str) -> u64 {
        g.nodes.iter().find(|n| n.key == key).unwrap().id
    }

    /// 1 m cells x0..=x1, z0..=z1 as one metre rectangle.
    fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> Vec<AttachRect> {
        vec![AttachRect {
            lo: Vec2::new(x0 as f32, z0 as f32),
            hi: Vec2::new(x1 as f32 + 1.0, z1 as f32 + 1.0),
        }]
    }

    #[test]
    fn revision_moves_only_when_the_grid_changes() {
        let mut app = App::new();
        app.init_resource::<PowerAttachBook>()
            .insert_resource(graph(&[(1, "plant_0_0", "pwr_9_0", VoltageClass::Low)], &[]))
            .add_systems(Update, publish_power_attach_book_system);
        app.update();
        let first = app.world().resource::<PowerAttachBook>().revision;
        app.update();
        assert_eq!(app.world().resource::<PowerAttachBook>().revision, first);
        app.insert_resource(graph(
            &[
                (1, "plant_0_0", "pwr_9_0", VoltageClass::Low),
                (2, "plant_0_0", "pwr_9_0", VoltageClass::Low),
            ],
            &[],
        ));
        app.update();
        assert_ne!(app.world().resource::<PowerAttachBook>().revision, first);
    }

    #[test]
    fn cached_attachment_still_follows_a_moved_footprint() {
        let mut app = App::new();
        app.init_resource::<PowerAttachBook>()
            .insert_resource(graph(
                &[(1, "pwr_9_5", "pwr_30_5", VoltageClass::Low)],
                &["pwr_18_5"],
            ))
            .add_systems(Update, publish_power_attach_book_system);
        let near = app
            .world_mut()
            .spawn((
                Transform::from_xyz(13.5, 0.0, 5.5),
                UtilityConnection::power(1, 1.0, false),
                SiteFootprint {
                    tiles: vec![IVec2::ZERO],
                    layer: crate::strategic::LayerType::Surface,
                },
            ))
            .id();
        app.update();
        let first = app.world().resource::<PowerAttachBook>().attach.get(&near).cloned().unwrap_or_default();
        assert!(first.contains(&id(app.world().resource::<UtilityGraph>(), "pwr_9_5")));
        app.update();
        let again = app.world().resource::<PowerAttachBook>().attach.get(&near).cloned().unwrap_or_default();
        assert_eq!(first, again);
        app.world_mut().entity_mut(near).insert(SiteFootprint {
            tiles: vec![IVec2::new(10, 10)],
            layer: crate::strategic::LayerType::Surface,
        });
        app.update();
        let moved = app.world().resource::<PowerAttachBook>().attach.get(&near).cloned().unwrap_or_default();
        assert!(moved.is_empty(), "a footprint away from the line must drop the cached attach");
    }

    #[test]
    fn node_cell_parses_kind_x_z_keys() {
        assert_eq!(utility_node_cell("pwr_12_-3"), Some(IVec2::new(12, -3)));
        assert_eq!(utility_node_cell("plant_4_9"), Some(IVec2::new(4, 9)));
        assert_eq!(utility_node_cell("power_plant_main"), None);
        assert_eq!(utility_node_cell("12_3"), None, "a kind prefix is required");
    }

    #[test]
    fn footprint_attaches_line_end_within_one_cell_only() {
        let g = graph(
            &[(1, "pwr_20_5", "pwr_30_5", VoltageClass::Low), (2, "pwr_9_5", "pwr_9_20", VoltageClass::Low)],
            &["pwr_18_5"],
        );
        let index = NodeCellIndex::build(&g);
        // Footprint x 10..=17, z 2..=8: pwr_9_5 touches the west edge, pwr_18_5 the east edge;
        // pwr_20_5 is two cells out and must not attach.
        let attached = index.attach(&rect(10, 2, 17, 8), POWER_ATTACH_SNAP_M);
        assert_eq!(attached.len(), 2);
        assert!(attached.contains(&id(&g, "pwr_9_5")));
        assert!(attached.contains(&id(&g, "pwr_18_5")));
        assert!(!attached.contains(&id(&g, "pwr_20_5")));
        // Site centre (13.5, 5.5) has no node on its metre: the old exact-key lookup missed.
        let centre = Transform::from_xyz(13.5, 0.0, 5.5);
        assert_eq!(index.nearest_to_transform(&centre, POWER_ATTACH_SNAP_M), None);
    }

    #[test]
    fn map_tile_footprint_attaches_line_end_beside_its_metre_edge() {
        // Real site (DamFlood dump): tiles x 210..=212, z 206..=207 of 16 m, centre (3384, 3312) m.
        let tiles: Vec<IVec2> =
            (206..=207).flat_map(|z| (210..=212).map(move |x| IVec2::new(x, z))).collect();
        let footprint = SiteFootprint { tiles, layer: crate::strategic::LayerType::Surface };
        let centre = Transform::from_xyz(3384.0, 0.0, 3312.0);
        // East edge is x = 3408 m: pwr_3408 sits beside it, pwr_3409 is 1.5 m out.
        let g = graph(
            &[(1, "pwr_3408_3300", "pwr_3500_3300", VoltageClass::Low)],
            &["pwr_3409_3310"],
        );
        let index = NodeCellIndex::build(&g);
        let rects = footprint_attach_rects(Some(&footprint), &centre);
        assert_eq!(index.attach(&rects, POWER_ATTACH_SNAP_M), vec![id(&g, "pwr_3408_3300")]);
        // The footprint's tile indices (210, 206) are not metres: nothing attaches there.
        let g2 = graph(&[(1, "pwr_211_207", "pwr_250_207", VoltageClass::Low)], &[]);
        assert!(NodeCellIndex::build(&g2).attach(&rects, POWER_ATTACH_SNAP_M).is_empty());
    }

    #[test]
    fn attach_is_nearest_first_and_diagonal_counts() {
        let g = graph(&[], &["pwr_7_7", "pwr_3_3", "pwr_5_5"]);
        let index = NodeCellIndex::build(&g);
        let got = index.attach(&rect(4, 4, 6, 6), 1.0);
        // pwr_3_3 and pwr_7_7 tie on distance: lower id (pwr_7_7, listed first) wins.
        assert_eq!(got, vec![id(&g, "pwr_5_5"), id(&g, "pwr_7_7"), id(&g, "pwr_3_3")]);
        assert!(index.attach(&rect(4, 4, 6, 6), 0.0) == vec![id(&g, "pwr_5_5")]);
    }

    #[test]
    fn plant_and_substation_buses_power_a_load_beside_the_line() {
        // plant yard (node plant_2_2) -- HV from its edge -- sub yard -- LV to beside a factory.
        let g = graph(
            &[(1, "pwr_5_2", "pwr_19_2", VoltageClass::High), (2, "pwr_24_2", "pwr_39_2", VoltageClass::Low)],
            &["plant_2_2", "sub_22_2"],
        );
        let index = NodeCellIndex::build(&g);
        let plant = index.attach(&rect(0, 0, 4, 4), POWER_ATTACH_SNAP_M);
        let sub = index.attach(&rect(20, 0, 23, 4), POWER_ATTACH_SNAP_M);
        let factory = index.attach(&rect(40, 0, 45, 5), POWER_ATTACH_SNAP_M);
        assert_eq!(factory, vec![id(&g, "pwr_39_2")]);

        let none = std::collections::HashSet::new();
        let no_bus = powered_utility_node_ids_with_buses(&g, &none, &[]);
        assert!(!no_bus.contains(&id(&g, "pwr_39_2")), "without buses the plant node is an island");

        let buses = [
            power_bus_for_role(UtilityInfrastructureRole::PowerPlant, plant).unwrap(),
            power_bus_for_role(UtilityInfrastructureRole::Substation, sub).unwrap(),
        ];
        let powered = powered_utility_node_ids_with_buses(&g, &none, &buses);
        assert!(powered.contains(&id(&g, "pwr_39_2")), "HV -> sub yard -> LV reaches the factory");

        // Only the plant bus: HV cannot step down onto the LV feeder without the substation.
        let powered = powered_utility_node_ids_with_buses(&g, &none, &buses[..1]);
        assert!(powered.contains(&id(&g, "pwr_19_2")));
        assert!(!powered.contains(&id(&g, "pwr_39_2")));
    }

    #[test]
    fn a_load_does_not_bridge_two_lines() {
        // Live feeder ends west of the factory, a dead spur leaves its east side.
        let g = graph(
            &[(1, "plant_0_0", "pwr_9_0", VoltageClass::Low), (2, "pwr_16_0", "pwr_30_0", VoltageClass::Low)],
            &[],
        );
        let index = NodeCellIndex::build(&g);
        let factory = index.attach(&rect(10, -2, 15, 2), POWER_ATTACH_SNAP_M);
        assert_eq!(factory.len(), 2);
        let powered = powered_utility_node_ids_with_buses(&g, &std::collections::HashSet::new(), &[]);
        assert!(factory.iter().any(|n| powered.contains(n)), "factory is fed from the west end");
        assert!(!powered.contains(&id(&g, "pwr_30_0")), "a load is not a bus");
    }
}
