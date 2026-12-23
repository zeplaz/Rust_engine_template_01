//! RUIN-1 — a building destroyed outright becomes a ruin: a simple entity holding its rubble.
//!
//! The demolish funnel announces every removed site ([`SiteDestroyed`]); for a building (not a
//! dam, whose embankment keeps the DW-2 washout heap in the ground) that leaves wreckage,
//! [`spawn_ruins_from_destroyed_sites_system`] spawns one [`Ruin`] on the footprint instead of a
//! ground heap. The rubble it holds comes from what was built into it: the concrete and steel the
//! site consumed (falling back to a per-tile amount when the site had no bill).
//!
//! A ruin does almost nothing. It blocks road, rail and off-road movement on its tiles through
//! [`RuinBook`], which the transport domain folds into `DebrisRouteBlockBook`. The voxel view
//! draws it as a rubble pile. No other system reads it until a player asks for it to be cleared:
//!
//! 1. The ruin card sends [`RuinClearRequest`]. [`apply_ruin_clear_requests_system`] turns the
//!    ruin into a logistics site (role `Ruin`) whose starting stock is its rubble.
//! 2. [`drive_ruin_clearing_system`] asks the order sim for a one-off haul of all of it to the
//!    nearest depot of the player who ordered it. Depots act as the rubble sink:
//!    [`dump_rubble_at_sinks_system`] tips what arrives, so it never piles up as stock.
//! 3. When no rubble is left at the ruin and no truck is still carrying any, the ruin despawns.
//!    The logistics adapter drops the site, and [`RuinBook`] releases the tiles.
//!
//! Nothing is built on a ruin: the commit funnel refuses a footprint covering one
//! ([`footprint_on_ruin`]), and the build ghost shows [`FOOTPRINT_ON_RUIN_ERROR`] before commit.
//!
//! One writer per piece: this module spawns, updates and despawns `Ruin` entities and writes
//! [`RuinBook`]. Logistics changes only go out as [`LogisticsOrderRequest`] messages.

use std::collections::{BTreeMap, HashMap};

use bevy::prelude::*;

use super::destruction::{SiteDestroyed, SiteMaterial};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::{
    CargoKind, DepotStartingStock, LogisticsOrderCommand, LogisticsOrderRequest, LogisticsOrderSite,
    LogisticsOrderSiteId, LogisticsOrdersSnapshot, LogisticsOrdersSnapshotRes, OwnerId, Priority,
    SiteId, SiteRole,
};
use crate::strategic::{BuildSiteTile, ConstructionSite, SiteArchetype, SiteFootprint, SiteResourceManifest};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Cargo tag of rubble (Bulk, tonnes).
pub const RUBBLE_CARGO: &str = "Rubble";
/// Tonnes of rubble per unit of concrete or steel built into the building.
pub const RUBBLE_PER_BUILT_UNIT: f32 = 1.0;
/// Rubble (t) per footprint tile when the site had no material bill (scenario or dev spawns).
pub const RUBBLE_PER_TILE_FALLBACK: u32 = 20;
/// Pile height (m) of a ruin whose building reported no standing height.
pub const RUIN_DEFAULT_STANDING_M: f32 = 6.0;
/// Order-sim snapshots to wait for a haul request to show up as an order before asking again.
const REISSUE_WAIT_FRAMES: u16 = 30;

/// What a fully destroyed building left behind.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Ruin {
    pub tiles: Vec<IVec2>,
    pub origin: BuildSiteTile,
    /// What the building was.
    pub former: SiteArchetype,
    /// Catalog id of the building, when it had one.
    pub former_catalog_id: Option<String>,
    pub material: SiteMaterial,
    /// Pile height (m) while all the rubble is there.
    pub pile_height_m: f32,
    /// Rubble (t) the ruin held when it fell.
    pub rubble_total: u32,
    /// Rubble (t) still on the ruin.
    pub rubble_left: u32,
}

impl Ruin {
    /// Share of the rubble still on the ruin, 0..=1.
    #[must_use]
    pub fn left_fraction(&self) -> f32 {
        if self.rubble_total == 0 {
            return 0.0;
        }
        (self.rubble_left as f32 / self.rubble_total as f32).clamp(0.0, 1.0)
    }

    /// Footprint centre in world metres (x, z).
    #[must_use]
    pub fn centre_m(&self) -> Vec2 {
        if self.tiles.is_empty() {
            return Vec2::ZERO;
        }
        let sum = self.tiles.iter().fold(Vec2::ZERO, |a, t| a + t.as_vec2() + Vec2::splat(0.5));
        sum / self.tiles.len() as f32 * TILE_METRES_GAMEPLAY
    }

    /// Name of the ruin's logistics site (stable, so a saved site rebinds on load).
    #[must_use]
    pub fn site_name(&self) -> String {
        format!("Ruin {},{}", self.origin.x, self.origin.z)
    }
}

/// Clearing ordered: the ruin is a logistics site and its rubble is being hauled away.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct RuinClearing {
    /// Faction whose trucks haul the rubble.
    pub owner: OwnerId,
    /// The order sim has reported the ruin's rubble at least once (guards the despawn).
    pub seen_rubble: bool,
    /// Order-sim snapshots left before a haul request with no visible order is sent again.
    pub reissue_wait: u16,
    /// The owner has no depot to take the rubble.
    pub no_sink: bool,
}

impl RuinClearing {
    #[must_use]
    pub const fn new(owner: OwnerId) -> Self {
        Self { owner, seen_rubble: false, reissue_wait: 0, no_sink: false }
    }
}

/// Player (or AI) asks for a ruin to be cleared.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuinClearRequest {
    pub ruin: Entity,
    pub owner: OwnerId,
}

/// Published view of the ruins: which tiles each blocks. Sole writer: [`publish_ruin_book_system`].
#[derive(Resource, Clone, Debug, Default)]
pub struct RuinBook {
    pub tiles: HashMap<IVec2, Entity>,
    /// Bumped whenever a ruin appears, changes or goes.
    pub revision: u64,
}

impl RuinBook {
    #[must_use]
    pub fn ruin_at(&self, tile: IVec2) -> Option<Entity> {
        self.tiles.get(&tile).copied()
    }
}

/// Placement error when a footprint covers a ruin (clear the ruin first).
pub const FOOTPRINT_ON_RUIN_ERROR: &str = "footprint_on_ruin";

/// True when any of `tiles` lies under a ruin: nothing is built there until it is cleared.
#[must_use]
pub fn footprint_on_ruin(book: &RuinBook, tiles: &[IVec2]) -> bool {
    !book.tiles.is_empty() && tiles.iter().any(|t| book.tiles.contains_key(t))
}

/// Rubble (t) a building leaves: the concrete and steel built into it, or a per-tile amount when
/// it had no bill. A standing building that reports nothing consumed counts its full bill.
#[must_use]
pub fn ruin_rubble_units(manifest: Option<&SiteResourceManifest>, tiles: usize) -> u32 {
    let fallback = (tiles as u32).max(1) * RUBBLE_PER_TILE_FALLBACK;
    let Some(m) = manifest else {
        return fallback;
    };
    let consumed = m.consumed_concrete + m.consumed_steel;
    let built = if consumed > 0.0 { consumed } else { m.concrete_required + m.steel_required };
    if built <= 0.0 {
        return fallback;
    }
    (built * RUBBLE_PER_BUILT_UNIT).ceil().max(1.0) as u32
}

/// What a standing building would leave if it fell now (local memory of the spawner).
#[derive(Clone, Debug)]
pub struct RuinMemory {
    archetype: SiteArchetype,
    catalog_id: Option<String>,
    rubble: u32,
}

/// Remember every standing building; when the funnel announces one destroyed with a
/// wreckage-leaving cause, spawn its ruin. Dams are left to the DW-2 washout heap.
pub fn spawn_ruins_from_destroyed_sites_system(
    mut commands: Commands,
    sites: Query<
        (Entity, &ConstructionSite, &SiteFootprint, Option<&SiteResourceManifest>, Option<&BuildingDefinitionRef>),
        Without<super::DamBody>,
    >,
    mut destroyed: MessageReader<SiteDestroyed>,
    mut standing: Local<HashMap<Entity, RuinMemory>>,
) {
    for (e, site, fp, manifest, catalog) in &sites {
        if site.archetype == SiteArchetype::Dam {
            continue;
        }
        let rubble = ruin_rubble_units(manifest, fp.tiles.len());
        match standing.get_mut(&e) {
            Some(r) => r.rubble = rubble,
            None => {
                standing.insert(
                    e,
                    RuinMemory {
                        archetype: site.archetype,
                        catalog_id: catalog.map(|c| c.catalog_id.clone()),
                        rubble,
                    },
                );
            }
        }
    }
    for ev in destroyed.read() {
        let remembered = standing.remove(&ev.entity);
        // An earth structure we never saw standing is a dam: its rubble is the washout heap.
        if !ev.leaves_wreckage() || ev.tiles.is_empty() || (remembered.is_none() && ev.material == SiteMaterial::Earth) {
            continue;
        }
        let (former, former_catalog_id, rubble) = match remembered {
            Some(r) => (r.archetype, r.catalog_id, r.rubble),
            None => (SiteArchetype::CivilHousing, None, ruin_rubble_units(None, ev.tiles.len())),
        };
        let standing_m = if ev.height_m > 0.0 { ev.height_m } else { RUIN_DEFAULT_STANDING_M };
        let ruin = Ruin {
            tiles: ev.tiles.clone(),
            origin: ev.origin,
            former,
            former_catalog_id,
            material: ev.material,
            pile_height_m: (standing_m * ev.material.rubble_solid_fraction()).max(1.0),
            rubble_total: rubble,
            rubble_left: rubble,
        };
        bevy::log::info!(
            target: "construction::ruin",
            origin = ?ev.origin,
            former = ?former,
            rubble,
            "building fell to a ruin"
        );
        commands.spawn((Name::new(ruin.site_name()), ruin));
    }
    standing.retain(|e, _| sites.contains(*e));
}

/// Components that make a ruin a logistics site being cleared by `owner`.
#[must_use]
pub fn clearing_bundle(ruin: &Ruin, owner: OwnerId) -> (RuinClearing, LogisticsOrderSite, DepotStartingStock) {
    let c = ruin.centre_m();
    (
        RuinClearing::new(owner),
        LogisticsOrderSite { name: ruin.site_name(), owner, role: SiteRole::Ruin, position_m: Some([c.x, c.y]) },
        DepotStartingStock(vec![(RUBBLE_CARGO.to_owned(), ruin.rubble_left)]),
    )
}

/// Put a ruin back into the world (save hydrate), still being cleared by `clearing` if it was.
/// A cleared ruin's logistics site rebinds to its saved stock and orders by name and place.
pub fn spawn_ruin(commands: &mut Commands, ruin: Ruin, clearing: Option<OwnerId>) -> Entity {
    let mut e = commands.spawn((Name::new(ruin.site_name()), ruin.clone()));
    if let Some(owner) = clearing {
        e.insert(clearing_bundle(&ruin, owner));
    }
    e.id()
}

/// Every archetype a ruin can remember, for its save key.
pub const RUIN_ARCHETYPES: [SiteArchetype; 16] = [
    SiteArchetype::CivilHousing,
    SiteArchetype::Factory,
    SiteArchetype::PowerPlant,
    SiteArchetype::RailDepot,
    SiteArchetype::MilitaryBase,
    SiteArchetype::Airbase,
    SiteArchetype::RadarSite,
    SiteArchetype::SensorPost,
    SiteArchetype::TrenchLine,
    SiteArchetype::BunkerComplex,
    SiteArchetype::DefensiveWall,
    SiteArchetype::DragonTeeth,
    SiteArchetype::Minefield,
    SiteArchetype::FuelDepot,
    SiteArchetype::WaterPlant,
    SiteArchetype::Dam,
];

/// Save key of an archetype (its variant name).
#[must_use]
pub fn archetype_save_key(a: SiteArchetype) -> String {
    format!("{a:?}")
}

/// Archetype of a save key; `None` for an unknown key.
#[must_use]
pub fn archetype_from_save_key(key: &str) -> Option<SiteArchetype> {
    RUIN_ARCHETYPES.into_iter().find(|a| archetype_save_key(*a) == key)
}

/// Clear requests: the ruin becomes a logistics site holding its rubble. A ruin already being
/// cleared, or one with nothing left, ignores the request (the latter just goes).
pub fn apply_ruin_clear_requests_system(
    mut commands: Commands,
    mut requests: MessageReader<RuinClearRequest>,
    ruins: Query<(&Ruin, Has<RuinClearing>)>,
) {
    for req in requests.read() {
        let Ok((ruin, clearing)) = ruins.get(req.ruin) else {
            continue;
        };
        if clearing {
            continue;
        }
        if ruin.rubble_left == 0 {
            commands.entity(req.ruin).despawn();
            continue;
        }
        commands.entity(req.ruin).insert(clearing_bundle(ruin, req.owner));
    }
}

/// Nearest depot of `owner` to `from_xz` (metres): where rubble and felled wood go.
#[must_use]
pub fn nearest_depot(snap: &LogisticsOrdersSnapshot, owner: OwnerId, from_xz: Vec2) -> Option<SiteId> {
    snap.sites_of(owner, SiteRole::Depot)
        .map(|s| (Vec2::from(s.world_xz).distance_squared(from_xz), s.id))
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)))
        .map(|(_, id)| id)
}

/// Pile of `cargo` at a site being emptied, from the snapshot: (on hand there, still carried by
/// live haul orders from it, any live order from it).
#[must_use]
pub fn site_pile_state(snap: &LogisticsOrdersSnapshot, site: SiteId, cargo: &str) -> Option<(u32, u32, bool)> {
    let row = snap.site(site)?;
    let on_hand = row.stock.iter().find(|s| s.cargo == cargo).map_or(0, |s| s.on_hand);
    let mut in_flight = 0u32;
    let mut live = false;
    for o in snap.orders.iter().filter(|o| o.source == site && o.cargo == cargo) {
        if !o.status.is_terminal() {
            live = true;
            in_flight = in_flight.saturating_add(o.in_flight);
        }
    }
    Some((on_hand, in_flight, live))
}

/// What the clearing driver does for one ruin this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearStep {
    /// Nothing new (waiting on the order sim).
    Wait,
    /// Ask for a haul of this many tonnes to the sink.
    Haul { sink: SiteId, quantity: u32 },
    /// No depot to take the rubble.
    NoSink,
    /// All rubble gone: remove the ruin.
    Done,
}

/// Pure decision of [`drive_ruin_clearing_system`].
#[must_use]
pub fn clear_step(state: Option<(u32, u32, bool)>, clearing: &RuinClearing, sink: Option<SiteId>) -> ClearStep {
    let Some((on_hand, in_flight, live)) = state else {
        return ClearStep::Wait;
    };
    if on_hand == 0 && in_flight == 0 && !live {
        return if clearing.seen_rubble { ClearStep::Done } else { ClearStep::Wait };
    }
    if live || on_hand == 0 || clearing.reissue_wait > 0 {
        return ClearStep::Wait;
    }
    match sink {
        Some(sink) => ClearStep::Haul { sink, quantity: on_hand },
        None => ClearStep::NoSink,
    }
}

/// Drive clearing from the order-sim snapshot: mirror what is left onto the ruin, keep one haul
/// order to the nearest depot alive, and remove the ruin once it is empty.
pub fn drive_ruin_clearing_system(
    mut commands: Commands,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut ruins: Query<(Entity, &mut Ruin, &mut RuinClearing, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let Some(snapshot) = snapshot else { return };
    let snap = &snapshot.0;
    for (e, mut ruin, mut clearing, site) in &mut ruins {
        let state = site_pile_state(snap, site.0, RUBBLE_CARGO);
        if let Some((on_hand, in_flight, _)) = state {
            if on_hand > 0 {
                clearing.seen_rubble = true;
            }
            let left = on_hand.saturating_add(in_flight).min(ruin.rubble_total);
            if clearing.seen_rubble && ruin.rubble_left != left {
                ruin.rubble_left = left;
            }
        }
        // Count the wait in order-sim snapshots, so a paused sim never sees a request twice.
        if clearing.reissue_wait > 0 && snapshot.is_changed() {
            clearing.reissue_wait -= 1;
        }
        let sink = nearest_depot(snap, clearing.owner, ruin.centre_m());
        match clear_step(state, &clearing, sink) {
            ClearStep::Wait => {}
            ClearStep::Haul { sink, quantity } => {
                requests.write(LogisticsOrderRequest(LogisticsOrderCommand::CreateOneOffRun {
                    owner: clearing.owner,
                    source: site.0,
                    sink,
                    cargo: CargoKind::new(RUBBLE_CARGO),
                    quantity,
                    priority: Priority::Normal,
                    vehicle_cap: None,
                }));
                clearing.reissue_wait = REISSUE_WAIT_FRAMES;
                clearing.no_sink = false;
            }
            ClearStep::NoSink => {
                if !clearing.no_sink {
                    clearing.no_sink = true;
                }
            }
            ClearStep::Done => {
                bevy::log::info!(target: "construction::ruin", origin = ?ruin.origin, "ruin cleared");
                commands.entity(e).despawn();
            }
        }
    }
}

/// Depots are the rubble sink: rubble delivered to one is tipped, not stocked.
pub fn dump_rubble_at_sinks_system(
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let Some(snapshot) = snapshot else { return };
    if !snapshot.is_changed() {
        return;
    }
    for site in snapshot.0.sites.iter().filter(|s| s.role == SiteRole::Depot) {
        let Some(row) = site.stock.iter().find(|s| s.cargo == RUBBLE_CARGO) else {
            continue;
        };
        let dumpable = row.on_hand.saturating_sub(row.reserved_out);
        if dumpable > 0 {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::ConsumeStock {
                site: site.id,
                cargo: CargoKind::new(RUBBLE_CARGO),
                amount: dumpable,
            }));
        }
    }
}

/// Keep [`RuinBook`] in step with the ruins (tiles each blocks). Sole writer of the book.
pub fn publish_ruin_book_system(
    ruins: Query<(Entity, Ref<Ruin>)>,
    mut removed: RemovedComponents<Ruin>,
    mut book: ResMut<RuinBook>,
) {
    let gone = removed.read().count() > 0;
    let changed = ruins.iter().any(|(_, r)| r.is_changed());
    if !gone && !changed {
        return;
    }
    let mut tiles: BTreeMap<(i32, i32), Entity> = BTreeMap::new();
    for (e, r) in &ruins {
        for t in &r.tiles {
            tiles.insert((t.x, t.y), e);
        }
    }
    book.tiles = tiles.into_iter().map(|((x, z), e)| (IVec2::new(x, z), e)).collect();
    book.revision = book.revision.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::{OrderRow, SiteRow, StockRow};
    use crate::strategic::{LayerType, SiteConstructionPhase};
    use crate::construction::destruction::DestroyCause;

    #[test]
    fn rubble_follows_what_was_built_in() {
        let mut m = SiteResourceManifest::bill_for_construction_cost(1000);
        // Standing, nothing reported consumed: the full concrete + steel bill.
        assert_eq!(ruin_rubble_units(Some(&m), 4), (m.concrete_required + m.steel_required) as u32);
        // Half built: what went in.
        m.consumed_concrete = 50.0;
        m.consumed_steel = 10.0;
        assert_eq!(ruin_rubble_units(Some(&m), 4), 60);
        // No bill: per-tile fallback.
        assert_eq!(ruin_rubble_units(None, 3), 3 * RUBBLE_PER_TILE_FALLBACK);
        // A bigger building leaves more.
        let big = SiteResourceManifest::bill_for_construction_cost(5000);
        assert!(ruin_rubble_units(Some(&big), 4) > ruin_rubble_units(Some(&SiteResourceManifest::bill_for_construction_cost(1000)), 4));
    }

    fn site_row(id: u32, owner: OwnerId, role: SiteRole, xz: [f32; 2], rubble: Option<u32>) -> SiteRow {
        SiteRow {
            id: SiteId(id),
            name: format!("s{id}"),
            owner,
            role,
            world_xz: xz,
            tile: [0, 0],
            stock: rubble
                .map(|n| vec![StockRow { cargo: RUBBLE_CARGO.into(), unit: "t", on_hand: n, reserved_out: 0, inbound: 0 }])
                .unwrap_or_default(),
            priority: 8,
        }
    }

    #[test]
    fn a_footprint_touching_a_ruin_is_refused() {
        let mut book = RuinBook::default();
        assert!(!footprint_on_ruin(&book, &[IVec2::new(1, 1)]));
        book.tiles.insert(IVec2::new(2, 1), Entity::PLACEHOLDER);
        assert!(footprint_on_ruin(&book, &[IVec2::new(1, 1), IVec2::new(2, 1)]));
        assert!(!footprint_on_ruin(&book, &[IVec2::new(3, 1)]), "next to a ruin is fine");
    }

    /// The commit funnel (every player, AI and scripted build) refuses a footprint on a ruin and
    /// accepts the same placement once the ruin is cleared.
    #[test]
    fn the_commit_funnel_builds_nothing_on_a_ruin() {
        use crate::strategic::{CommitConstructionSiteEvent, FootprintTiles, SiteConstructionBook, SiteIdIssuer};
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SiteConstructionBook>()
            .init_resource::<SiteIdIssuer>()
            .init_resource::<RuinBook>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_systems(Update, crate::strategic::commit_construction_site_system);
        app.world_mut().resource_mut::<RuinBook>().tiles.insert(IVec2::new(5, 5), Entity::PLACEHOLDER);
        let owner = app.world_mut().spawn_empty().id();
        let commit = CommitConstructionSiteEvent {
            site_id: crate::strategic::SiteId::UNASSIGNED,
            owner,
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile { x: 4, z: 4 },
            footprint: FootprintTiles { width: 2, depth: 2 },
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        };
        let sites = |app: &mut App| app.world_mut().query::<&ConstructionSite>().iter(app.world()).count();
        app.world_mut().write_message(commit.clone());
        app.update();
        assert_eq!(sites(&mut app), 0, "a 2x2 covering the ruin tile is refused");
        app.world_mut().resource_mut::<RuinBook>().tiles.clear();
        app.world_mut().write_message(commit);
        app.update();
        assert_eq!(sites(&mut app), 1, "built once the ruin is cleared");
    }

    #[test]
    fn sink_is_the_owners_nearest_depot() {
        let mut snap = LogisticsOrdersSnapshot::default();
        snap.sites = vec![
            site_row(1, OwnerId::PLAYER, SiteRole::Depot, [1000.0, 0.0], None),
            site_row(2, OwnerId::PLAYER, SiteRole::Depot, [100.0, 0.0], None),
            site_row(3, OwnerId(1), SiteRole::Depot, [10.0, 0.0], None),
            site_row(4, OwnerId::PLAYER, SiteRole::Plant, [5.0, 0.0], None),
        ];
        assert_eq!(nearest_depot(&snap, OwnerId::PLAYER, Vec2::ZERO), Some(SiteId(2)));
        assert_eq!(nearest_depot(&snap, OwnerId(7), Vec2::ZERO), None);
    }

    #[test]
    fn clearing_hauls_waits_then_finishes() {
        let fresh = RuinClearing::new(OwnerId::PLAYER);
        // Site not in the snapshot yet.
        assert_eq!(clear_step(None, &fresh, Some(SiteId(2))), ClearStep::Wait);
        // Registered, stock not reported yet: never "done" before rubble was seen.
        assert_eq!(clear_step(Some((0, 0, false)), &fresh, Some(SiteId(2))), ClearStep::Wait);
        // Rubble on hand, no order: haul all of it.
        assert_eq!(
            clear_step(Some((120, 0, false)), &fresh, Some(SiteId(2))),
            ClearStep::Haul { sink: SiteId(2), quantity: 120 }
        );
        assert_eq!(clear_step(Some((120, 0, false)), &fresh, None), ClearStep::NoSink);
        let seen = RuinClearing { seen_rubble: true, ..fresh.clone() };
        // Order live: wait.
        assert_eq!(clear_step(Some((80, 20, true)), &seen, Some(SiteId(2))), ClearStep::Wait);
        // Last load still on a truck: wait.
        assert_eq!(clear_step(Some((0, 20, true)), &seen, Some(SiteId(2))), ClearStep::Wait);
        // Request sent recently: do not ask twice.
        let waiting = RuinClearing { reissue_wait: 5, ..seen.clone() };
        assert_eq!(clear_step(Some((80, 0, false)), &waiting, Some(SiteId(2))), ClearStep::Wait);
        // Order failed with rubble left: ask again.
        assert_eq!(clear_step(Some((80, 0, false)), &seen, Some(SiteId(2))), ClearStep::Haul { sink: SiteId(2), quantity: 80 });
        // Empty and nothing carried: done.
        assert_eq!(clear_step(Some((0, 0, false)), &seen, Some(SiteId(2))), ClearStep::Done);
    }

    #[test]
    fn rubble_state_counts_live_orders_from_the_ruin_only() {
        let mut snap = LogisticsOrdersSnapshot::default();
        snap.sites = vec![site_row(9, OwnerId::PLAYER, SiteRole::Ruin, [0.0, 0.0], Some(40))];
        use crate::economy::logistics::orders::{OrderId, OrderStatus};
        let order = |source: u32, status: OrderStatus, in_flight: u32| OrderRow {
            id: OrderId(source),
            owner: OwnerId::PLAYER,
            standing: false,
            source: SiteId(source),
            sink: SiteId(1),
            source_name: String::new(),
            sink_name: String::new(),
            cargo: RUBBLE_CARGO.into(),
            unit: "t",
            priority: Priority::Normal,
            status,
            status_label: String::new(),
            quantity: Some(100),
            delivered: 0,
            in_flight,
            remaining: 0,
            trips_done: 0,
            trips_planned: 0,
            vehicles: 0,
            vehicle_cap: None,
            next_eta_ticks: None,
            fill_ratio: None,
            throughput_per_min: 0.0,
            lost: 0,
            created_tick: 0,
            finished_tick: None,
        };
        snap.orders = vec![
            order(9, OrderStatus::Active, 20),
            order(9, OrderStatus::Completed, 99),
            order(3, OrderStatus::Active, 50),
        ];
        assert_eq!(site_pile_state(&snap, SiteId(9), RUBBLE_CARGO), Some((40, 20, true)));
        assert_eq!(site_pile_state(&snap, SiteId(5), RUBBLE_CARGO), None);
    }

    /// Through the real order sim: clear a ruin, trucks haul its rubble to the depot, the depot
    /// tips it, and the ruin entity is gone at zero.
    #[test]
    fn a_cleared_ruin_is_hauled_to_the_depot_and_despawns() {
        use crate::economy::logistics::orders::{LogisticsOrdersPlugin, LogisticsOrdersSet};
        use crate::systems::sim_control::{SimStepClockPlugin, SimTimeMicros};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTimeMicros>()
            .add_plugins(SimStepClockPlugin)
            .add_plugins(LogisticsOrdersPlugin)
            .add_message::<RuinClearRequest>()
            .init_resource::<RuinBook>()
            .add_systems(
                Update,
                (
                    apply_ruin_clear_requests_system.before(LogisticsOrdersSet::TagSites),
                    (drive_ruin_clearing_system, dump_rubble_at_sinks_system, publish_ruin_book_system)
                        .chain()
                        .after(LogisticsOrdersSet::Snapshot),
                ),
            );
        let depot = app
            .world_mut()
            .spawn((
                LogisticsOrderSite { name: "Depot".into(), owner: OwnerId::PLAYER, role: SiteRole::Depot, position_m: None },
                Transform::from_xyz(0.0, 0.0, 0.0),
            ))
            .id();
        let ruin = app
            .world_mut()
            .spawn(Ruin {
                tiles: vec![IVec2::new(15, 0), IVec2::new(16, 0)],
                origin: BuildSiteTile { x: 15, z: 0 },
                former: SiteArchetype::Factory,
                former_catalog_id: None,
                material: SiteMaterial::Brick,
                pile_height_m: 3.0,
                rubble_total: 90,
                rubble_left: 90,
            })
            .id();
        let step = |app: &mut App, secs: u64| {
            for _ in 0..secs {
                app.world_mut().resource_mut::<SimTimeMicros>().0 += 1_000_000;
                app.update();
            }
        };
        step(&mut app, 2);
        assert!(app.world().resource::<RuinBook>().ruin_at(IVec2::new(16, 0)).is_some(), "standing ruin blocks");
        assert!(app.world().get::<LogisticsOrderSiteId>(ruin).is_none(), "an idle ruin is no logistics site");

        app.world_mut().write_message(RuinClearRequest { ruin, owner: OwnerId::PLAYER });
        step(&mut app, 5);
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        let site = app.world().get::<LogisticsOrderSiteId>(ruin).expect("cleared ruin is a site").0;
        assert_eq!(snap.site(site).map(|s| s.role), Some(SiteRole::Ruin));
        let run = snap.orders.iter().find(|o| o.source == site).expect("haul order");
        assert_eq!(run.cargo, RUBBLE_CARGO);
        assert_eq!(run.quantity, Some(90));
        assert_eq!(snap.orders.iter().filter(|o| o.source == site).count(), 1, "asked once");

        for _ in 0..1200 {
            if app.world().get_entity(ruin).is_err() {
                break;
            }
            step(&mut app, 1);
        }
        assert!(app.world().get_entity(ruin).is_err(), "empty ruin despawns");
        step(&mut app, 3);
        assert!(app.world().resource::<RuinBook>().tiles.is_empty(), "tiles released");
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        assert!(snap.site(site).is_none(), "ruin site removed from the order sim");
        let depot_id = app.world().get::<LogisticsOrderSiteId>(depot).unwrap().0;
        let tipped = snap.site(depot_id).unwrap().stock.iter().find(|s| s.cargo == RUBBLE_CARGO).map_or(0, |s| s.on_hand);
        assert_eq!(tipped, 0, "the depot tips rubble instead of stocking it");
        let run = snap.orders.iter().find(|o| o.cargo == RUBBLE_CARGO).expect("run kept for review");
        assert_eq!(run.delivered, 90);
    }

    fn ruin_app() -> App {
        let mut app = App::new();
        app.add_message::<SiteDestroyed>()
            .add_message::<RuinClearRequest>()
            .init_resource::<RuinBook>()
            .add_systems(
                Update,
                (spawn_ruins_from_destroyed_sites_system, apply_ruin_clear_requests_system, publish_ruin_book_system).chain(),
            );
        app
    }

    fn announce(app: &mut App, entity: Entity, cause: DestroyCause, phase: SiteConstructionPhase, material: SiteMaterial) {
        app.world_mut().resource_mut::<Messages<SiteDestroyed>>().write(SiteDestroyed {
            entity,
            origin: BuildSiteTile { x: 10, z: 10 },
            tiles: vec![IVec2::new(10, 10), IVec2::new(11, 10)],
            height_m: 8.0,
            material,
            cause,
            phase,
        });
    }

    #[test]
    fn a_destroyed_building_becomes_a_ruin_that_blocks_its_tiles() {
        let mut app = ruin_app();
        let site = app
            .world_mut()
            .spawn((
                ConstructionSite {
                    site_id: 1,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                SiteFootprint { tiles: vec![IVec2::new(10, 10), IVec2::new(11, 10)], layer: LayerType::Surface },
                SiteResourceManifest::bill_for_construction_cost(1000),
            ))
            .id();
        app.update();
        app.world_mut().entity_mut(site).despawn();
        announce(&mut app, site, DestroyCause::Fire, SiteConstructionPhase::Operational, SiteMaterial::Brick);
        app.update();
        let mut q = app.world_mut().query::<(Entity, &Ruin)>();
        let ruins: Vec<(Entity, Ruin)> = q.iter(app.world()).map(|(e, r)| (e, r.clone())).collect();
        assert_eq!(ruins.len(), 1);
        let (ruin_e, ruin) = &ruins[0];
        assert_eq!(ruin.former, SiteArchetype::Factory);
        assert_eq!(ruin.rubble_total, 280, "concrete 200 + steel 80 of a cost-1000 bill");
        assert_eq!(ruin.rubble_left, ruin.rubble_total);
        let book = app.world().resource::<RuinBook>();
        assert_eq!(book.ruin_at(IVec2::new(11, 10)), Some(*ruin_e));
        assert_eq!(book.ruin_at(IVec2::new(12, 10)), None);

        // Clear: becomes a Ruin logistics site holding its rubble.
        app.world_mut().resource_mut::<Messages<RuinClearRequest>>().write(RuinClearRequest { ruin: *ruin_e, owner: OwnerId::PLAYER });
        app.update();
        let site = app.world().get::<LogisticsOrderSite>(*ruin_e).expect("ruin site");
        assert_eq!(site.role, SiteRole::Ruin);
        let stock = app.world().get::<DepotStartingStock>(*ruin_e).expect("rubble stock");
        assert_eq!(stock.0, vec![(RUBBLE_CARGO.to_owned(), 280)]);
        assert!(app.world().get::<RuinClearing>(*ruin_e).is_some());

        // Gone: the book lets the tiles go.
        app.world_mut().entity_mut(*ruin_e).despawn();
        app.update();
        assert!(app.world().resource::<RuinBook>().tiles.is_empty());
    }

    #[test]
    fn cancelled_builds_and_dams_leave_no_ruin() {
        let mut app = ruin_app();
        // A build cancelled before it stood.
        announce(&mut app, Entity::PLACEHOLDER, DestroyCause::PlayerDemolish, SiteConstructionPhase::UnderConstruction, SiteMaterial::Brick);
        // An earth embankment never seen standing (a dam).
        announce(&mut app, Entity::PLACEHOLDER, DestroyCause::Structural, SiteConstructionPhase::Operational, SiteMaterial::Earth);
        app.update();
        let mut q = app.world_mut().query::<&Ruin>();
        assert_eq!(q.iter(app.world()).count(), 0);
    }
}
