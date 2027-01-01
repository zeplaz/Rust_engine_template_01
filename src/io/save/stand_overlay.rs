//! Per-chunk [`ChunkCellStand`] + per-cell fire overlay — RON sibling to chunk-mean fire
//! (`plan_weather_wind_v1.md` W2 burn-scar persistence).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::systems::ecology::{ChunkCellStand, StandKind, SuccessionState, NEVER_BURNT};
use crate::systems::fire::ChunkFireOverlay;
use crate::systems::sim_control::SimTimeMicros;
use crate::terrain::generation::Chunk;

pub const STAND_OVERLAY_NAME: &str = "chunk_cell_stand";
pub const STAND_STATE_REL_PATH: &str = "overlays/chunk_cell_stand.ron";
pub const STAND_STATE_SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedCellStandRow {
    pub chunk: [i32; 2],
    pub kind: Vec<u8>,
    pub full_cap: Vec<f32>,
    pub fuel_cap: Vec<f32>,
    /// Schema 2: seconds since each cell burnt out, -1 if it never did (sim time restarts at zero).
    /// Schema 1: absolute sim seconds, negative if never.
    pub burnt_at: Vec<f32>,
    #[serde(default, skip_serializing)]
    pub burnt_count: u32,
    pub seeded: bool,
    /// Cells cleared for good (works, craters, felled areas). `None` in saves from before it was kept.
    #[serde(default)]
    pub cleared: Option<Vec<u32>>,
    /// Legacy v1 stand-row fire. New saves write per-cell fire on
    /// `chunk_fire_state` schema v2. Still applied when a pre-move file has it.
    #[serde(default, skip_serializing)]
    pub heat: Vec<f32>,
    #[serde(default, skip_serializing)]
    pub fuel: Vec<f32>,
    #[serde(default, skip_serializing)]
    pub burn_hold: Vec<u16>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChunkCellStandSnapshot {
    pub schema_version: u32,
    pub rows: Vec<SavedCellStandRow>,
    /// Stand age in game days per chunk. Empty in saves from before it was kept.
    #[serde(default)]
    pub age_days: Vec<([i32; 2], u32)>,
}

#[must_use]
pub fn default_stand_overlay_ref() -> crate::io::save::OverlaySnapshotRef {
    crate::io::save::OverlaySnapshotRef {
        overlay_name: STAND_OVERLAY_NAME.into(),
        artifact_path: STAND_STATE_REL_PATH.into(),
    }
}

fn kind_to_u8(k: StandKind) -> u8 {
    k as u8
}

fn kind_from_u8(v: u8) -> StandKind {
    match v {
        1 => StandKind::Grass,
        2 => StandKind::Brush,
        3 => StandKind::Timber,
        _ => StandKind::Bare,
    }
}

fn sim_seconds(time: Option<&SimTimeMicros>) -> f32 {
    time.map_or(0.0, |t| (t.0 as f64 / 1_000_000.0) as f32)
}

fn collect_stand_rows<'a, I>(iter: I, now: f32) -> Vec<SavedCellStandRow>
where
    I: Iterator<Item = (&'a Chunk, &'a ChunkCellStand, Option<&'a ChunkFireOverlay>)>,
{
    let mut rows: Vec<SavedCellStandRow> = iter
        .map(|(chunk, stand, _ovl)| {
            let mut row = SavedCellStandRow {
                chunk: [chunk.coord.x, chunk.coord.y],
                kind: stand.kind.iter().copied().map(kind_to_u8).collect(),
                full_cap: stand.full_cap.clone(),
                fuel_cap: stand.fuel_cap.clone(),
                burnt_at: stand
                    .burnt_at
                    .iter()
                    .enumerate()
                    .map(|(i, &at)| if stand.is_burnt(i) { (now - at).max(0.0) } else { -1.0 })
                    .collect(),
                burnt_count: 0,
                seeded: stand.seeded,
                cleared: Some((0..stand.kind.len()).filter(|&i| stand.is_cleared(i)).map(|i| i as u32).collect()),
                heat: Vec::new(),
                fuel: Vec::new(),
                burn_hold: Vec::new(),
            };
            crate::io::save::strip_stand_row_derived_for_save(&mut row);
            row
        })
        .collect();
    rows.sort_by_key(|r| (r.chunk[0], r.chunk[1]));
    rows
}

#[must_use]
pub fn capture_chunk_cell_stand(
    query: &Query<(&Chunk, &ChunkCellStand, Option<&ChunkFireOverlay>)>,
    now: f32,
) -> ChunkCellStandSnapshot {
    ChunkCellStandSnapshot {
        schema_version: STAND_STATE_SCHEMA_VERSION,
        rows: collect_stand_rows(query.iter(), now),
        age_days: Vec::new(),
    }
}

fn apply_stand_row_to_components(
    row: &SavedCellStandRow,
    schema_version: u32,
    now: f32,
    stand: &mut ChunkCellStand,
    ovl: Option<&mut ChunkFireOverlay>,
) {
    let n = row.kind.len();
    if n == 0 {
        return;
    }
    // Everything that reads a stand looks up all its lists by one cell number. A row whose lists
    // differ in length is damaged: the chunk keeps the stand it has.
    if [row.full_cap.len(), row.fuel_cap.len(), row.burnt_at.len()] != [n; 3] {
        bevy::log::warn!("stand overlay: chunk {:?} has lists of different lengths, row skipped", row.chunk);
        return;
    }
    if stand.kind.len() != n {
        *stand = ChunkCellStand::new(n);
    }
    stand.kind = row.kind.iter().copied().map(kind_from_u8).collect();
    stand.full_cap = row.full_cap.clone();
    stand.fuel_cap = row.fuel_cap.clone();
    stand.burnt_at = row
        .burnt_at
        .iter()
        .map(|&saved| match saved {
            s if s.is_nan() || s < 0.0 => NEVER_BURNT,
            age if schema_version >= 2 => now - age,
            at => at,
        })
        .collect();
    stand.burnt_count = crate::io::save::burnt_count_from_burnt_at(&row.burnt_at);
    stand.seeded = row.seeded;
    if let Some(cleared) = &row.cleared {
        stand.cleared = vec![false; n];
        for &i in cleared {
            stand.clear_cell(i as usize);
        }
    }
    if let Some(ovl) = ovl {
        if row.heat.len() == n {
            ovl.heat = row.heat.clone();
        }
        if row.fuel.len() == n {
            ovl.fuel = row.fuel.clone();
        }
        if row.burn_hold.len() == n {
            ovl.burn_hold = row.burn_hold.clone();
        }
    }
}

pub fn apply_chunk_cell_stand(snapshot: &ChunkCellStandSnapshot, world: &mut World) {
    let now = sim_seconds(world.get_resource::<SimTimeMicros>());
    {
        let mut q = world.query::<(&Chunk, &mut SuccessionState)>();
        for (chunk, mut succession) in q.iter_mut(world) {
            apply_age_days(snapshot, chunk.coord, &mut succession);
        }
    }
    let mut rows: Vec<SavedCellStandRow> = snapshot.rows.clone();
    for row in &mut rows {
        crate::io::save::rebuild_saved_cell_stand_row_derived(row);
    }
    let wanted: HashMap<IVec2, &SavedCellStandRow> = rows
        .iter()
        .map(|r| (IVec2::new(r.chunk[0], r.chunk[1]), r))
        .collect();
    let mut seen = HashSet::new();
    {
        let mut q = world.query::<(&Chunk, &mut ChunkCellStand, Option<&mut ChunkFireOverlay>)>();
        for (chunk, mut stand, mut ovl) in q.iter_mut(world) {
            let Some(row) = wanted.get(&chunk.coord) else {
                continue;
            };
            seen.insert(chunk.coord);
            apply_stand_row_to_components(row, snapshot.schema_version, now, &mut stand, ovl.as_deref_mut());
        }
    }
    for (coord, row) in wanted {
        if seen.contains(&coord) || row.kind.is_empty() {
            continue;
        }
        let n = row.kind.len();
        let mut stand = ChunkCellStand::new(n);
        let mut ovl = ChunkFireOverlay {
            heat: vec![0.0; n],
            fuel: vec![0.0; n],
            smoke: vec![0.0; n],
            toxic: vec![0.0; n],
            burn_hold: vec![0; n],
        };
        apply_stand_row_to_components(row, snapshot.schema_version, now, &mut stand, Some(&mut ovl));
        world.spawn((Chunk { coord }, stand, ovl));
    }
}

fn apply_age_days(snapshot: &ChunkCellStandSnapshot, coord: IVec2, succession: &mut SuccessionState) {
    if let Some((_, days)) = snapshot.age_days.iter().find(|(c, _)| *c == [coord.x, coord.y]) {
        succession.age_days = *days;
    }
}

pub fn write_chunk_cell_stand_ron(path: impl AsRef<Path>, snapshot: &ChunkCellStandSnapshot) -> std::io::Result<()> {
    crate::io::save::write_ron_file(path, snapshot)
}

pub fn read_chunk_cell_stand_ron(path: impl AsRef<Path>) -> std::io::Result<ChunkCellStandSnapshot> {
    crate::io::save::read_ron_file(path)
}

/// Write stand + per-cell fire overlay when a save flush is armed.
pub fn write_stand_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    q: Query<(&Chunk, &ChunkCellStand, Option<&ChunkFireOverlay>)>,
    ages: Query<(&Chunk, &SuccessionState)>,
    sim_time: Option<Res<SimTimeMicros>>,
) {
    if !flush.0 {
        return;
    }
    let mut snap = capture_chunk_cell_stand(&q, sim_seconds(sim_time.as_deref()));
    snap.age_days = ages.iter().map(|(c, s)| ([c.coord.x, c.coord.y], s.age_days)).collect();
    snap.age_days.sort_unstable();
    if snap.rows.is_empty() {
        return;
    }
    let path = settings.bundle_dir.join(STAND_STATE_REL_PATH);
    if let Err(err) = write_chunk_cell_stand_ron(&path, &snap) {
        bevy::log::warn!("stand overlay write failed at {path:?}: {err}");
    }
}

#[derive(Resource, Default, Debug)]
pub struct StandOverlayHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    pub hydrated_from_manifest: bool,
}

/// Hydrate stand scars from the bundle when the overlay file is present.
pub fn try_hydrate_stand_overlay_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<StandOverlayHydrateState>,
    mut commands: Commands,
    mut q: Query<(
        Entity,
        &Chunk,
        &mut ChunkCellStand,
        Option<&mut ChunkFireOverlay>,
    )>,
    mut ages: Query<(&Chunk, &mut SuccessionState)>,
    sim_time: Option<Res<SimTimeMicros>>,
) {
    let Some(settings) = settings else {
        return;
    };
    let bundle = settings.bundle_dir.clone();
    if state.last_bundle_dir.as_ref() == Some(&bundle) && state.hydrate_attempted {
        return;
    }
    state.last_bundle_dir = Some(bundle.clone());
    state.hydrate_attempted = true;
    let path = bundle.join(STAND_STATE_REL_PATH);
    let Ok(mut snap) = read_chunk_cell_stand_ron(&path) else {
        return;
    };
    for row in &mut snap.rows {
        crate::io::save::rebuild_saved_cell_stand_row_derived(row);
    }
    let now = sim_seconds(sim_time.as_deref());
    for (chunk, mut succession) in &mut ages {
        apply_age_days(&snap, chunk.coord, &mut succession);
    }
    let mut seen = HashSet::new();
    let wanted: HashMap<IVec2, &SavedCellStandRow> = snap
        .rows
        .iter()
        .map(|r| (IVec2::new(r.chunk[0], r.chunk[1]), r))
        .collect();
    for (_e, chunk, mut stand, mut ovl) in &mut q {
        let Some(row) = wanted.get(&chunk.coord) else {
            continue;
        };
        seen.insert(chunk.coord);
        apply_stand_row_to_components(row, snap.schema_version, now, &mut stand, ovl.as_deref_mut());
    }
    for (coord, row) in wanted {
        if seen.contains(&coord) || row.kind.is_empty() {
            continue;
        }
        let n = row.kind.len();
        let mut stand = ChunkCellStand::new(n);
        let mut ovl = ChunkFireOverlay {
            heat: vec![0.0; n],
            fuel: vec![0.0; n],
            smoke: vec![0.0; n],
            toxic: vec![0.0; n],
            burn_hold: vec![0; n],
        };
        apply_stand_row_to_components(row, snap.schema_version, now, &mut stand, Some(&mut ovl));
        commands.spawn((Chunk { coord }, stand, ovl));
    }
    state.hydrated_from_manifest = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::ecology::StandKind;

    #[test]
    fn capture_omits_derived_fire_and_burnt_count_on_wire() {
        let mut stand = ChunkCellStand::new(2);
        stand.burnt_at = vec![1.0, NEVER_BURNT];
        stand.burnt_count = 1;
        let mut world = World::new();
        world.spawn((
            Chunk {
                coord: IVec2::ZERO,
            },
            stand,
            ChunkFireOverlay {
                heat: vec![0.9, 0.0],
                fuel: vec![0.1, 0.0],
                smoke: vec![0.5; 2],
                toxic: vec![0.0; 2],
                burn_hold: vec![1, 0],
            },
        ));
        let mut q = world.query::<(&Chunk, &ChunkCellStand, Option<&ChunkFireOverlay>)>();
        let snap = ChunkCellStandSnapshot {
            schema_version: STAND_STATE_SCHEMA_VERSION,
            rows: collect_stand_rows(q.iter(&world), 2.0),
            age_days: Vec::new(),
        };
        let row = &snap.rows[0];
        assert!(row.heat.is_empty());
        assert!(row.burnt_count == 0);
        let ron = ron::ser::to_string(&snap).unwrap();
        assert!(!ron.contains("heat"));
        assert!(!ron.contains("burnt_count"));
    }

    #[test]
    fn roundtrip_preserves_burnt_clock() {
        let mut stand = ChunkCellStand::new(4);
        stand.kind = vec![StandKind::Timber; 4];
        stand.full_cap = vec![0.5; 4];
        stand.fuel_cap = vec![0.0; 4];
        stand.burnt_at = vec![12.0, -1.0, 40.0, -1.0];
        stand.burnt_count = 2;
        stand.seeded = true;
        let mut world = World::new();
        let e = world
            .spawn((
                Chunk {
                    coord: IVec2::new(2, -1),
                },
                stand,
                ChunkFireOverlay {
                    heat: vec![0.1; 4],
                    fuel: vec![0.0; 4],
                    smoke: vec![0.0; 4],
                    toxic: vec![0.0; 4],
                    burn_hold: vec![2, 0, 0, 0],
                },
            ))
            .id();
        let snap = {
            let stand = world.get::<ChunkCellStand>(e).unwrap();
            let ovl = world.get::<ChunkFireOverlay>(e).unwrap();
            let chunk = world.get::<Chunk>(e).unwrap();
            ChunkCellStandSnapshot {
                schema_version: 1,
                age_days: Vec::new(),
                rows: vec![SavedCellStandRow {
                    chunk: [chunk.coord.x, chunk.coord.y],
                    kind: stand.kind.iter().copied().map(|k| k as u8).collect(),
                    full_cap: stand.full_cap.clone(),
                    fuel_cap: stand.fuel_cap.clone(),
                    burnt_at: stand.burnt_at.clone(),
                    burnt_count: stand.burnt_count,
                    seeded: stand.seeded,
                    cleared: None,
                    heat: ovl.heat.clone(),
                    fuel: ovl.fuel.clone(),
                    burn_hold: ovl.burn_hold.clone(),
                }],
            }
        };
        world.clear_entities();
        apply_chunk_cell_stand(&snap, &mut world);
        let mut q = world.query::<(&Chunk, &ChunkCellStand, &ChunkFireOverlay)>();
        let (chunk, stand, ovl) = q.iter(&world).next().expect("hydrated");
        assert_eq!(chunk.coord, IVec2::new(2, -1));
        assert_eq!(stand.burnt_count, 2);
        assert!((stand.burnt_at[0] - 12.0).abs() < 1e-5);
        assert_eq!(ovl.burn_hold[0], 2);
        assert!(stand.seeded);
    }

    #[test]
    fn a_burn_keeps_its_age_across_a_restart_and_an_earlier_load() {
        let mut stand = ChunkCellStand::new(2);
        stand.kind = vec![StandKind::Timber; 2];
        stand.burnt_at = vec![6_400.0, NEVER_BURNT];
        let chunk = Chunk { coord: IVec2::ZERO };
        let snap = ChunkCellStandSnapshot {
            schema_version: STAND_STATE_SCHEMA_VERSION,
            rows: collect_stand_rows([(&chunk, &stand, None)].into_iter(), 10_000.0),
            age_days: vec![([0, 0], 200)],
        };
        let back: ChunkCellStandSnapshot = ron::from_str(&ron::to_string(&snap).unwrap()).unwrap();
        // A fresh app at time zero, then a session that has run past the save.
        for now_s in [0u64, 50_000] {
            let mut world = World::new();
            world.insert_resource(SimTimeMicros(now_s * 1_000_000));
            let e = world.spawn((chunk, ChunkCellStand::new(2), SuccessionState::default())).id();
            apply_chunk_cell_stand(&back, &mut world);
            let loaded = world.get::<ChunkCellStand>(e).unwrap();
            assert_eq!(loaded.burnt_at[0], now_s as f32 - 3_600.0);
            assert!(loaded.is_burnt(0) && !loaded.is_burnt(1));
            assert_eq!(loaded.burnt_count, 1);
            assert_eq!(world.get::<SuccessionState>(e).unwrap().age_days, 200);
        }
    }

    #[test]
    fn a_first_schema_save_loads_its_absolute_burn_times() {
        let text = "(schema_version:1,rows:[(chunk:(0,0),kind:[3,3],full_cap:[0.5,0.5],\
                    fuel_cap:[0.0,0.5],burnt_at:[12.0,-1.0],seeded:true)])";
        let snap: ChunkCellStandSnapshot = ron::from_str(text).unwrap();
        let mut stand = ChunkCellStand::new(2);
        apply_stand_row_to_components(&snap.rows[0], snap.schema_version, 500.0, &mut stand, None);
        assert_eq!(stand.burnt_at, vec![12.0, NEVER_BURNT]);
        assert!(snap.age_days.is_empty());
    }

    #[test]
    fn a_row_with_a_short_list_leaves_the_stand_as_it_was() {
        let text = "(schema_version:2,rows:[(chunk:(0,0),kind:[3,3],full_cap:[],\
                    fuel_cap:[0.5,0.5],burnt_at:[-1.0,-1.0],seeded:true,cleared:Some([1]))])";
        let snap: ChunkCellStandSnapshot = ron::from_str(text).unwrap();
        let mut stand = ChunkCellStand::new(2);
        apply_stand_row_to_components(&snap.rows[0], snap.schema_version, 0.0, &mut stand, None);
        assert_eq!((stand.kind.len(), stand.full_cap.len()), (2, 2));
        assert!(!stand.seeded && !stand.is_cleared(1));
    }

    #[test]
    fn felled_ground_stays_felled_after_a_load() {
        let mut stand = ChunkCellStand::new(4);
        stand.kind = vec![StandKind::Timber; 4];
        stand.clear_cell(2);
        let chunk = Chunk { coord: IVec2::ZERO };
        let rows = collect_stand_rows([(&chunk, &stand, None)].into_iter(), 0.0);
        let text = ron::to_string(&rows[0]).unwrap();
        let back: SavedCellStandRow = ron::from_str(&text).unwrap();
        // The world loaded into had another cell cleared since the save.
        let mut now = ChunkCellStand::new(4);
        now.clear_cell(0);
        apply_stand_row_to_components(&back, 2, 0.0, &mut now, None);
        assert!(now.is_cleared(2) && !now.is_cleared(0));
        // A save from before clearings were kept leaves the ground as it finds it.
        apply_stand_row_to_components(&SavedCellStandRow { cleared: None, ..back }, 2, 0.0, &mut now, None);
        assert!(now.is_cleared(2));
    }
}
