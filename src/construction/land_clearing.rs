//! CLEAR-AREA — the player marks a box of land; crews fell what grows there and trucks take the
//! wood to a depot.
//!
//! 1. With [`BuildTool::ClearLand`] armed, a drag sets the box ([`ClearAreaGhost`], preview only);
//!    release sends [`LandClearingRequest::Start`].
//! 2. [`apply_land_clearing_requests_system`] keeps the tiles that carry vegetation and spawns one
//!    [`LandClearing`] job, ordered from the side nearest the owner's depot inward, so the first
//!    tile felled is where trucks load.
//! 3. [`fell_land_clearing_system`] works through the tiles in sim time. Each felled tile goes into
//!    the job's [`StandClearArea`]; ecology (the owner of the stand) clears it. Timber stands give
//!    wood by how dense they are; grass, brush and burnt stands give none.
//! 4. [`haul_land_clearing_system`] stacks the wood as stock of the job's logistics site and orders
//!    it to the nearest depot, where it stays as `Timber`. A finished, empty job despawns.
//!
//! Stopping a job keeps what is felled and still brings in the wood already cut. A job older than
//! the world's terrain belongs to a replaced world and is dropped. One writer: this
//! module owns [`LandClearing`]; logistics changes only go out as [`LogisticsOrderRequest`].

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::build_tool_authority::{ActiveBuildTool, BuildTool};
use super::ruin::{nearest_depot, site_pile_state};
use super::visual_authority::ConstructionVisualRequests;
use crate::economy::logistics::orders::{
    CargoKind, LogisticsOrderCommand, LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId,
    LogisticsOrderSimRes, LogisticsOrdersSnapshot, LogisticsOrdersSnapshotRes, OrderStatus, OwnerId, Priority, SiteId, SiteRole,
    WaitReason,
};
use crate::gui::front_controls::FrontMapCursor;
use crate::gui::UiRgba;
use crate::systems::ecology::stand_works::{standing_cell, StandClearArea, StandingCell};
use crate::systems::ecology::ChunkCellStand;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Cargo tag of felled wood (Bulk, tonnes): timber bridges and rail sleepers use it.
pub const TIMBER_CARGO: &str = "Timber";
/// Longest side of one marked box (tiles): 512 m.
pub const CLEAR_MAX_SIDE_TILES: i32 = 32;
/// Crew time (sim seconds) to clear a tile of trees, and one of grass or brush.
const FELL_TREES_S: f32 = 8.0;
const FELL_BRUSH_S: f32 = 2.0;
/// Wood (t) that must be stacked before trucks are called while felling goes on.
const HAUL_BATCH_T: u32 = 20;
/// Order-sim snapshots to wait for stacked wood or a haul request to show up there.
const SETTLE_SNAPSHOTS: u16 = 30;

const MARK_RGBA: UiRgba = UiRgba { r: 236, g: 160, b: 48, a: 150 };

/// One area being cleared.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct LandClearing {
    pub owner: OwnerId,
    /// Tiles to clear in felling order; the first is where trucks load.
    pub tiles: Vec<IVec2>,
    /// How many of `tiles` are done.
    pub felled: usize,
    /// Wood (t) cut so far.
    pub timber_cut: u32,
    /// Wood (t) cut but not yet stacked at the site (fraction of a tonne included).
    pub unstacked_t: f32,
    /// Crew time saved up toward the next tile (sim seconds).
    pub work_s: f32,
    /// Order-sim snapshots left before the site's stock is trusted again.
    pub settle: u16,
    /// Wood (t) of the latest stacking request, and the order sim's command count when it was
    /// sent. A save whose order sim has not passed that count does not hold the wood yet.
    pub stacking_t: u32,
    pub stacking_seq: u64,
    /// The owner has no depot to take the wood.
    pub no_depot: bool,
    /// Trucks have no way to the loading place.
    pub no_way: bool,
}

impl LandClearing {
    #[must_use]
    pub fn new(owner: OwnerId, tiles: Vec<IVec2>) -> Self {
        Self {
            owner,
            tiles,
            felled: 0,
            timber_cut: 0,
            unstacked_t: 0.0,
            work_s: 0.0,
            settle: 0,
            stacking_t: 0,
            stacking_seq: 0,
            no_depot: false,
            no_way: false,
        }
    }

    #[must_use]
    pub fn done_felling(&self) -> bool {
        self.felled >= self.tiles.len()
    }

    /// Tiles still to be felled.
    #[must_use]
    pub fn remaining(&self) -> &[IVec2] {
        &self.tiles[self.felled.min(self.tiles.len())..]
    }

    fn site_name(&self) -> String {
        let t = self.tiles.first().copied().unwrap_or_default();
        format!("Clearing {},{}", t.x, t.y)
    }

    /// Everything the job's entity carries (also after a load: the site rebinds to its saved
    /// stock and orders by name and place).
    #[must_use]
    pub fn bundle(self) -> impl Bundle {
        let name = self.site_name();
        let load_at = (self.tiles.first().copied().unwrap_or_default().as_vec2() + Vec2::splat(0.5)) * TILE_METRES_GAMEPLAY;
        (
            Name::new(name.clone()),
            LogisticsOrderSite { name, owner: self.owner, role: SiteRole::Clearing, position_m: Some(load_at.to_array()) },
            StandClearArea { tiles: self.tiles[..self.felled.min(self.tiles.len())].to_vec() },
            self,
        )
    }
}

/// Player (or AI) orders about clearing land.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub enum LandClearingRequest {
    /// Clear what grows on `tiles`.
    Start { tiles: Vec<IVec2>, owner: OwnerId },
    /// Fell no more; wood already cut is still hauled.
    Stop { job: Entity },
}

/// The box being dragged (preview only) and what clearing it would give.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct ClearAreaGhost {
    /// Corner tiles, inclusive.
    pub area: Option<(IVec2, IVec2)>,
    /// Tiles in the box that carry vegetation.
    pub cells: Vec<IVec2>,
    /// Wood (t) they hold.
    pub timber_t: f32,
    anchor: Option<IVec2>,
}

/// Every tile of the box between two corners, the far one pulled in to the largest side allowed.
#[must_use]
pub fn clear_box(anchor: IVec2, cursor: IVec2) -> (IVec2, IVec2) {
    side_box(anchor, cursor, CLEAR_MAX_SIDE_TILES)
}

fn side_box(anchor: IVec2, cursor: IVec2, side: i32) -> (IVec2, IVec2) {
    let reach = IVec2::splat(side - 1);
    let far = cursor.clamp(anchor - reach, anchor + reach);
    (anchor.min(far), anchor.max(far))
}

/// One frame of dragging a box of at most `side` tiles each way: press sets the corner. Returns the box
/// when it is let go.
pub fn drag_box(
    side: i32,
    anchor: &mut Option<IVec2>,
    area: &mut Option<(IVec2, IVec2)>,
    buttons: &ButtonInput<MouseButton>,
    cursor: &FrontMapCursor,
) -> Option<(IVec2, IVec2)> {
    let tile = cursor.xy.filter(|_| cursor.free).map(|xy| xy.floor().as_ivec2())?;
    if buttons.just_pressed(MouseButton::Left) {
        *anchor = Some(tile);
    }
    let marked = side_box(anchor.unwrap_or(tile), tile, side);
    *area = Some(marked);
    (buttons.just_released(MouseButton::Left) && anchor.take().is_some()).then_some(marked)
}

/// Tiles of a box, row by row.
pub fn box_tiles((lo, hi): (IVec2, IVec2)) -> impl Iterator<Item = IVec2> {
    (lo.y..=hi.y).flat_map(move |y| (lo.x..=hi.x).map(move |x| IVec2::new(x, y)))
}

type StandChunks<'w, 's> = Query<'w, 's, (&'static Chunk, &'static ChunkCellMatrix, &'static ChunkCellStand)>;

/// Vegetation lookup by world tile.
struct StandMap<'a> {
    size: IVec2,
    chunks: HashMap<IVec2, &'a ChunkCellStand>,
}

impl<'a> StandMap<'a> {
    fn read(stands: &'a StandChunks) -> Self {
        let mut size = IVec2::ONE;
        let chunks = stands
            .iter()
            .map(|(chunk, matrix, stand)| {
                size = matrix.size.as_ivec2().max(IVec2::ONE);
                (chunk.coord, stand)
            })
            .collect();
        Self { size, chunks }
    }

    fn cell(&self, t: IVec2) -> Option<StandingCell> {
        let coord = t.div_euclid(self.size);
        let at = t - coord * self.size;
        standing_cell(self.chunks.get(&coord)?, (at.y * self.size.x + at.x) as usize)
    }
}

/// Drag a box: press sets the corner, release orders it cleared. Right button drops the drag.
pub fn clear_area_input_system(
    tool: Res<ActiveBuildTool>,
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    mut ghost: ResMut<ClearAreaGhost>,
    mut requests: MessageWriter<LandClearingRequest>,
) {
    if tool.tool != BuildTool::ClearLand || buttons.just_pressed(MouseButton::Right) {
        if *ghost != ClearAreaGhost::default() {
            *ghost = ClearAreaGhost::default();
        }
        return;
    }
    let marking = &mut *ghost;
    if let Some(area) = drag_box(CLEAR_MAX_SIDE_TILES, &mut marking.anchor, &mut marking.area, &buttons, &cursor) {
        requests.write(LandClearingRequest::Start { tiles: box_tiles(area).collect(), owner: OwnerId::PLAYER });
        *ghost = ClearAreaGhost::default();
    }
}

/// What the dragged box would clear, so the card can say it before the player lets go.
pub fn estimate_clear_area_system(mut ghost: ResMut<ClearAreaGhost>, stands: StandChunks, mut seen: Local<Option<(IVec2, IVec2)>>) {
    if *seen == ghost.area {
        return;
    }
    *seen = ghost.area;
    let Some(area) = ghost.area else {
        return;
    };
    let map = StandMap::read(&stands);
    let found: Vec<(IVec2, StandingCell)> = box_tiles(area).filter_map(|t| Some((t, map.cell(t)?))).collect();
    ghost.timber_t = found.iter().map(|(_, c)| c.timber_t).sum();
    ghost.cells = found.into_iter().map(|(t, _)| t).collect();
}

/// Start and stop orders.
pub fn apply_land_clearing_requests_system(
    mut commands: Commands,
    mut requests: MessageReader<LandClearingRequest>,
    mut jobs: Query<(Entity, &mut LandClearing)>,
    stands: StandChunks,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    terrain: Option<Res<WorldGenDenseTerrainCache>>,
) {
    // Terrain inserted after a job was made is another world's.
    let stale = |added| terrain.as_ref().is_some_and(|t| t.added().is_newer_than(added, t.this_run()));
    let mut dropped = HashSet::new();
    for (e, job) in &mut jobs {
        if stale(job.added()) {
            commands.entity(e).try_despawn();
            dropped.insert(e);
        }
    }
    for req in requests.read() {
        match req {
            LandClearingRequest::Stop { job } => {
                if let Ok((e, mut job)) = jobs.get_mut(*job) {
                    let felled = job.felled;
                    if felled == 0 {
                        // Nothing cut, so nothing to haul; a kept tile would read as felled.
                        commands.entity(e).try_despawn();
                    } else {
                        job.tiles.truncate(felled);
                    }
                }
            }
            LandClearingRequest::Start { tiles, owner } => {
                let kept = jobs.iter().filter(|(e, _)| !dropped.contains(e));
                let taken: HashSet<IVec2> = kept.flat_map(|(_, j)| j.remaining().iter().copied()).collect();
                let map = StandMap::read(&stands);
                let mut todo: Vec<IVec2> =
                    tiles.iter().copied().filter(|t| !taken.contains(t) && map.cell(*t).is_some()).collect();
                let Some(first) = todo.first().copied() else {
                    continue;
                };
                let from = snapshot
                    .as_deref()
                    .and_then(|s| {
                        let depot = nearest_depot(&s.0, *owner, first.as_vec2() * TILE_METRES_GAMEPLAY)?;
                        Some((Vec2::from(s.0.site(depot)?.world_xz) / TILE_METRES_GAMEPLAY).floor().as_ivec2())
                    })
                    .unwrap_or(first);
                todo.sort_by_key(|t| (t.distance_squared(from), t.y, t.x));
                todo.dedup();
                info!(target: "construction::clearing", tiles = todo.len(), load_at = ?todo[0], "clearing ordered");
                commands.spawn(LandClearing::new(*owner, todo).bundle());
            }
        }
    }
}

/// Crews fell tile after tile in sim time.
pub fn fell_land_clearing_system(
    clock: Option<Res<SimStepClock>>,
    mut jobs: Query<(&mut LandClearing, &mut StandClearArea)>,
    stands: StandChunks,
) {
    let Some(secs) = clock.map(|c| c.due as f32 * c.step_secs()).filter(|s| *s > 0.0) else {
        return;
    };
    if jobs.iter().all(|(job, _)| job.done_felling()) {
        return;
    }
    let map = StandMap::read(&stands);
    for (mut job, mut area) in &mut jobs {
        if job.done_felling() {
            continue;
        }
        job.work_s += secs;
        let mut cleared = Vec::new();
        while let Some(&tile) = job.tiles.get(job.felled) {
            // Something else (a road, a crater, a fire) may have cleared the tile meanwhile.
            if let Some(cell) = map.cell(tile) {
                let cost = if cell.trees { FELL_TREES_S } else { FELL_BRUSH_S };
                if job.work_s < cost {
                    break;
                }
                job.work_s -= cost;
                job.unstacked_t += cell.timber_t;
            }
            cleared.push(tile);
            job.felled += 1;
        }
        if job.done_felling() {
            // The last part tonne is not worth a truck of its own.
            job.unstacked_t = job.unstacked_t.round();
        }
        if !cleared.is_empty() {
            area.tiles.extend(cleared);
        }
    }
}

/// What the haul driver does for one job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HaulStep {
    Wait,
    Haul(u32),
    Done,
}

/// `pile`: (stacked at the site, on trucks, an order is live), `None` while the site is unknown.
fn haul_step(job: &LandClearing, pile: Option<(u32, u32, bool)>) -> HaulStep {
    let finished = job.done_felling() && job.unstacked_t < 1.0;
    if finished && job.timber_cut == 0 {
        return HaulStep::Done;
    }
    match pile {
        Some((on_hand, in_flight, false)) if job.settle == 0 => {
            if finished && on_hand == 0 && in_flight == 0 {
                HaulStep::Done
            } else if on_hand >= HAUL_BATCH_T || (finished && on_hand > 0) {
                HaulStep::Haul(on_hand)
            } else {
                HaulStep::Wait
            }
        }
        _ => HaulStep::Wait,
    }
}

/// A live haul from `site` that trucks cannot drive.
fn no_way_from(snap: &LogisticsOrdersSnapshot, site: SiteId) -> bool {
    snap.orders
        .iter()
        .any(|o| o.source == site && matches!(o.status, OrderStatus::Waiting(WaitReason::Unreachable)))
}

/// Stack cut wood at the site, keep one haul to the nearest depot going, end the finished job.
pub fn haul_land_clearing_system(
    mut commands: Commands,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut jobs: Query<(Entity, &mut LandClearing, &LogisticsOrderSite, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    orders: Option<Res<LogisticsOrderSimRes>>,
) {
    let Some(snapshot) = snapshot.filter(|s| s.is_changed()) else {
        return;
    };
    let snap = &snapshot.0;
    for (e, mut job, at, site) in &mut jobs {
        let site = site.0;
        job.settle = job.settle.saturating_sub(1);
        let whole = job.unstacked_t.floor();
        if whole >= 1.0 && snap.site(site).is_some() {
            job.unstacked_t -= whole;
            job.timber_cut += whole as u32;
            job.settle = SETTLE_SNAPSHOTS;
            job.stacking_t = whole as u32;
            job.stacking_seq = orders.as_ref().map_or(0, |o| o.sim.command_seq);
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::AddStock {
                site,
                cargo: CargoKind::new(TIMBER_CARGO),
                amount: whole as u32,
            }));
        }
        job.no_way = no_way_from(snap, site);
        match haul_step(&job, site_pile_state(snap, site, TIMBER_CARGO)) {
            HaulStep::Wait => {}
            HaulStep::Haul(quantity) => {
                let sink = nearest_depot(snap, job.owner, Vec2::from(at.position_m.unwrap_or_default()));
                job.no_depot = sink.is_none();
                if let Some(sink) = sink {
                    job.settle = SETTLE_SNAPSHOTS;
                    requests.write(LogisticsOrderRequest(LogisticsOrderCommand::CreateOneOffRun {
                        owner: job.owner,
                        source: site,
                        sink,
                        cargo: CargoKind::new(TIMBER_CARGO),
                        quantity,
                        priority: Priority::Normal,
                        vehicle_cap: None,
                    }));
                }
            }
            HaulStep::Done => {
                info!(target: "construction::clearing", tiles = job.tiles.len(), timber_t = job.timber_cut, "area cleared");
                commands.entity(e).despawn();
            }
        }
    }
}

/// Marks what is being dragged and what is still to be felled, in both map views.
pub fn sync_land_clearing_visual_requests(
    ghost: Res<ClearAreaGhost>,
    jobs: Query<&LandClearing>,
    mut requests: ResMut<ConstructionVisualRequests>,
) {
    let marks = ghost.area.into_iter().flat_map(box_tiles).map(|t| (t, if ghost.cells.contains(&t) { 1.0 } else { 0.2 }));
    let open = jobs.iter().flat_map(|j| j.remaining().iter().map(|t| (*t, 0.6)));
    for (tile, weight) in marks.chain(open) {
        requests.mark(tile, weight, MARK_RGBA);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::{LogisticsOrdersPlugin, LogisticsOrdersSet};
    use crate::systems::ecology::stand_works::{stand_works_clearing_system, StandClearingRevision};
    use crate::systems::ecology::StandKind;
    use crate::systems::sim_control::{SimStepClockPlugin, SimTimeMicros};

    const SIDE: i32 = 32;

    /// One chunk of dense timber east of column 8, open grassless ground west of it.
    fn wooded_app(depot: bool) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTimeMicros>()
            .add_plugins(SimStepClockPlugin)
            .add_plugins(LogisticsOrdersPlugin)
            .init_resource::<StandClearingRevision>()
            .add_message::<LandClearingRequest>()
            .add_systems(
                Update,
                (
                    (apply_land_clearing_requests_system, fell_land_clearing_system, stand_works_clearing_system)
                        .chain()
                        .before(LogisticsOrdersSet::TagSites),
                    haul_land_clearing_system.after(LogisticsOrdersSet::Snapshot),
                ),
            );
        let mut stand = ChunkCellStand::new((SIDE * SIDE) as usize);
        for i in 0..stand.kind.len() {
            if i as i32 % SIDE >= 8 {
                stand.kind[i] = StandKind::Timber;
                stand.full_cap[i] = 0.95;
                stand.fuel_cap[i] = 0.95;
            }
        }
        app.world_mut().spawn((Chunk { coord: IVec2::ZERO }, ChunkCellMatrix::new(UVec2::splat(SIDE as u32)), stand));
        if depot {
            app.world_mut().spawn((
                LogisticsOrderSite { name: "Depot".into(), owner: OwnerId::PLAYER, role: SiteRole::Depot, position_m: Some([24.0, 88.0]) },
                Transform::default(),
            ));
        }
        step(&mut app, 3);
        app
    }

    fn step(app: &mut App, secs: u32) {
        for _ in 0..secs {
            app.world_mut().resource_mut::<SimTimeMicros>().0 += 1_000_000;
            app.update();
        }
    }

    fn order(app: &mut App, a: IVec2, b: IVec2) {
        let tiles = box_tiles(clear_box(a, b)).collect();
        app.world_mut().write_message(LandClearingRequest::Start { tiles, owner: OwnerId::PLAYER });
    }

    fn job(app: &mut App) -> Option<(Entity, LandClearing)> {
        let mut q = app.world_mut().query::<(Entity, &LandClearing)>();
        q.iter(app.world()).next().map(|(e, j)| (e, j.clone()))
    }

    fn cleared(app: &mut App, t: IVec2) -> bool {
        let mut q = app.world_mut().query::<&ChunkCellStand>();
        q.single(app.world()).unwrap().is_cleared((t.y * SIDE + t.x) as usize)
    }

    fn depot_timber(app: &App) -> u32 {
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        snap.sites_of(OwnerId::PLAYER, SiteRole::Depot)
            .flat_map(|s| s.stock.iter())
            .find(|s| s.cargo == TIMBER_CARGO)
            .map_or(0, |s| s.on_hand)
    }

    #[test]
    fn a_marked_area_is_felled_from_the_depot_side_and_its_wood_reaches_the_depot() {
        let mut app = wooded_app(true);
        // Three columns of open ground in the box: only the trees become work.
        order(&mut app, IVec2::new(5, 4), IVec2::new(11, 7));
        step(&mut app, 2);
        let (e, started) = job(&mut app).expect("job");
        assert_eq!(started.tiles.len(), 16, "4 x 4 tiles of trees");
        assert_eq!(started.tiles[0], IVec2::new(8, 5), "starts at the edge nearest the depot");
        assert!(!cleared(&mut app, IVec2::new(11, 7)), "felling takes time");
        for _ in 0..3000 {
            if app.world().get_entity(e).is_err() {
                break;
            }
            step(&mut app, 1);
        }
        assert!(app.world().get_entity(e).is_err(), "job ends once its wood is away: {:?}", job(&mut app));
        assert!(cleared(&mut app, IVec2::new(11, 7)) && cleared(&mut app, IVec2::new(8, 4)));
        assert!(!cleared(&mut app, IVec2::new(12, 7)), "nothing outside the box");
        let expected = 16.0 * crate::systems::ecology::stand_works::TIMBER_T_PER_TILE;
        assert!((depot_timber(&app) as f32 - expected).abs() <= 1.0, "{} of {expected} t", depot_timber(&app));
    }

    #[test]
    fn stopping_keeps_what_is_felled_and_still_brings_in_the_wood() {
        let mut app = wooded_app(true);
        order(&mut app, IVec2::new(8, 0), IVec2::new(15, 7));
        step(&mut app, 60);
        let (e, half) = job(&mut app).expect("job");
        assert!(half.felled > 0 && !half.done_felling());
        app.world_mut().write_message(LandClearingRequest::Stop { job: e });
        step(&mut app, 3000);
        assert!(job(&mut app).is_none(), "{:?}", job(&mut app));
        assert!(!cleared(&mut app, *half.tiles.last().unwrap()));
        assert!(depot_timber(&app) > 0);
    }

    #[test]
    fn a_save_made_halfway_carries_on_in_a_fresh_world() {
        use crate::economy::logistics::orders::plugin::PlantStockMirror;
        use crate::economy::logistics::orders::{
            capture_logistics_orders_save, install_logistics_orders_save, LogisticsOrderSimRes, LogisticsSiteRegistry,
        };
        use crate::io::save;

        let dir = std::env::temp_dir().join(format!("land_clearing_halfway_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("tmpdir");

        let mut a = wooded_app(true);
        order(&mut a, IVec2::new(8, 0), IVec2::new(15, 7));
        step(&mut a, 120);
        // Let the last stacking request land before the save.
        a.update();
        let (_, half) = job(&mut a).expect("job");
        assert!(half.felled > 0 && !half.done_felling());
        a.insert_resource(save::SaveFlushRequested(true))
            .insert_resource(save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .add_systems(
                Last,
                (save::write_destruction_overlay_on_save_flush, save::write_stand_overlay_on_save_flush),
            );
        a.update();
        let orders = capture_logistics_orders_save(
            a.world().resource::<LogisticsOrderSimRes>(),
            a.world().resource::<LogisticsSiteRegistry>(),
        );

        // A fresh world: all trees standing, the order sim installed, then the sites come back.
        let mut b = wooded_app(false);
        b.world_mut().resource_scope(|world, mut res: Mut<LogisticsOrderSimRes>| {
            world.resource_scope(|world, mut registry: Mut<LogisticsSiteRegistry>| {
                let mut mirror = world.resource_mut::<PlantStockMirror>();
                install_logistics_orders_save(&mut res, &mut registry, &mut mirror, orders, false).expect("orders");
            });
        });
        b.world_mut().spawn((
            LogisticsOrderSite { name: "Depot".into(), owner: OwnerId::PLAYER, role: SiteRole::Depot, position_m: Some([24.0, 88.0]) },
            Transform::default(),
        ));
        b.insert_resource(save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<save::DestructionOverlayHydrateState>()
            .init_resource::<save::StandOverlayHydrateState>()
            .add_systems(
                Update,
                (
                    save::load_destruction_overlay_on_bundle_dir,
                    save::hydrate_clearings_from_destruction_overlay,
                    save::try_hydrate_stand_overlay_on_bundle_dir,
                )
                    .chain()
                    .before(LogisticsOrdersSet::TagSites),
            );
        b.update();
        let (e, loaded) = job(&mut b).expect("the job comes back");
        assert_eq!((loaded.felled, &loaded.tiles), (half.felled, &half.tiles));
        assert!(cleared(&mut b, half.tiles[0]) && !cleared(&mut b, *half.tiles.last().unwrap()));
        for _ in 0..8000 {
            if b.world().get_entity(e).is_err() {
                break;
            }
            step(&mut b, 1);
        }
        assert!(b.world().get_entity(e).is_err(), "{:?}", job(&mut b));
        let expected = 64.0 * crate::systems::ecology::stand_works::TIMBER_T_PER_TILE;
        assert!((depot_timber(&b) as f32 - expected).abs() <= 1.0, "{} of {expected} t", depot_timber(&b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_before_anything_is_felled_leaves_no_job_to_save() {
        let mut app = wooded_app(true);
        order(&mut app, IVec2::new(8, 0), IVec2::new(11, 3));
        step(&mut app, 2);
        let (e, fresh) = job(&mut app).expect("job");
        assert_eq!(fresh.felled, 0);
        app.world_mut().write_message(LandClearingRequest::Stop { job: e });
        step(&mut app, 2);
        assert!(job(&mut app).is_none(), "{:?}", job(&mut app));
        assert!(!cleared(&mut app, fresh.tiles[0]));
    }

    #[test]
    fn a_save_made_while_wood_is_being_stacked_keeps_it() {
        use bevy::ecs::system::RunSystemOnce;

        use crate::economy::logistics::orders::persistence::write_logistics_orders_overlay;
        use crate::economy::logistics::orders::plugin::PlantStockMirror;
        use crate::economy::logistics::orders::{
            capture_logistics_orders_save, install_logistics_orders_save, LogisticsSiteRegistry,
        };
        use crate::io::save;

        let dir = std::env::temp_dir().join(format!("land_clearing_stacking_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("tmpdir");

        let mut a = wooded_app(true);
        order(&mut a, IVec2::new(8, 0), IVec2::new(15, 7));
        let mut pending = false;
        for _ in 0..400 {
            step(&mut a, 1);
            let seq = a.world().resource::<LogisticsOrderSimRes>().sim.command_seq;
            if job(&mut a).is_some_and(|(_, j)| j.stacking_t > 0 && j.stacking_seq == seq) {
                pending = true;
                break;
            }
        }
        assert!(pending, "a stacking request is on its way");
        // Save now, before the order sim has applied it.
        let orders = capture_logistics_orders_save(
            a.world().resource::<LogisticsOrderSimRes>(),
            a.world().resource::<LogisticsSiteRegistry>(),
        );
        write_logistics_orders_overlay(&dir, &orders).expect("orders file");
        a.insert_resource(save::SaveFlushRequested(true))
            .insert_resource(save::WorldSaveBundleSettings { bundle_dir: dir.clone() });
        a.world_mut().run_system_once(save::write_destruction_overlay_on_save_flush).expect("write");

        let mut b = wooded_app(false);
        b.world_mut().resource_scope(|world, mut res: Mut<LogisticsOrderSimRes>| {
            world.resource_scope(|world, mut registry: Mut<LogisticsSiteRegistry>| {
                let mut mirror = world.resource_mut::<PlantStockMirror>();
                install_logistics_orders_save(&mut res, &mut registry, &mut mirror, orders, false).expect("orders");
            });
        });
        b.world_mut().spawn((
            LogisticsOrderSite { name: "Depot".into(), owner: OwnerId::PLAYER, role: SiteRole::Depot, position_m: Some([24.0, 88.0]) },
            Transform::default(),
        ));
        b.insert_resource(save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<save::DestructionOverlayHydrateState>()
            .add_systems(
                Update,
                (save::load_destruction_overlay_on_bundle_dir, save::hydrate_clearings_from_destruction_overlay)
                    .chain()
                    .before(LogisticsOrdersSet::TagSites),
            );
        b.update();
        let (e, _) = job(&mut b).expect("the job comes back");
        for _ in 0..8000 {
            if b.world().get_entity(e).is_err() {
                break;
            }
            step(&mut b, 1);
        }
        assert!(b.world().get_entity(e).is_err(), "{:?}", job(&mut b));
        let expected = 64.0 * crate::systems::ecology::stand_works::TIMBER_T_PER_TILE;
        assert!((depot_timber(&b) as f32 - expected).abs() <= 1.0, "{} of {expected} t", depot_timber(&b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_newly_generated_world_drops_the_old_clearing_jobs() {
        let terrain = || WorldGenDenseTerrainCache {
            width: 1,
            height: 1,
            elevation: vec![0.5],
            moisture: vec![0.5],
            temperature: vec![0.5],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID],
            region_index: vec![0],
        };
        let mut app = wooded_app(true);
        app.insert_resource(terrain());
        order(&mut app, IVec2::new(8, 0), IVec2::new(11, 3));
        step(&mut app, 2);
        assert!(job(&mut app).is_some(), "a job of this world stays");
        app.world_mut().remove_resource::<WorldGenDenseTerrainCache>();
        step(&mut app, 1);
        app.insert_resource(terrain());
        step(&mut app, 1);
        assert!(job(&mut app).is_none(), "{:?}", job(&mut app));
    }

    #[test]
    fn wood_waits_at_the_clearing_until_there_is_a_depot() {
        let mut app = wooded_app(false);
        order(&mut app, IVec2::new(8, 0), IVec2::new(11, 3));
        step(&mut app, 400);
        let (_, waiting) = job(&mut app).expect("the job stays while its wood does");
        assert!(waiting.done_felling() && waiting.no_depot && waiting.timber_cut > 0);
    }

    #[test]
    fn open_ground_and_ground_already_marked_make_no_job() {
        let mut app = wooded_app(true);
        order(&mut app, IVec2::new(0, 0), IVec2::new(5, 5));
        step(&mut app, 2);
        assert!(job(&mut app).is_none(), "nothing grows there");
        order(&mut app, IVec2::new(20, 20), IVec2::new(27, 27));
        step(&mut app, 2);
        order(&mut app, IVec2::new(20, 20), IVec2::new(27, 27));
        step(&mut app, 2);
        let mut q = app.world_mut().query::<&LandClearing>();
        assert_eq!(q.iter(app.world()).count(), 1, "the same trees are not felled twice");
    }

    #[test]
    fn a_box_is_capped_from_the_corner_the_drag_began_at() {
        assert_eq!(clear_box(IVec2::new(10, 10), IVec2::new(4, 12)), (IVec2::new(4, 10), IVec2::new(10, 12)));
        let (lo, hi) = clear_box(IVec2::new(100, 100), IVec2::new(900, 0));
        assert_eq!((lo, hi), (IVec2::new(100, 69), IVec2::new(131, 100)));
    }
}
