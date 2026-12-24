//! Play save: what stands on the corridor network — bridges and their damage, the material bills of
//! unfinished lines, and link requests. The owners in `construction` put it back, after the
//! network; this file reads and writes. Without the file the books are filled from the loaded
//! network as if its lines were new (finished lines are not billed).

use std::io::ErrorKind;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::bridges::{BridgeBook, BridgeRepairQueue, SavedBridges};
use crate::construction::corridor_link::{CorridorLinkBook, SavedCorridorLinks};
use crate::construction::corridor_network::CorridorNetwork;
use crate::construction::corridor_works::{CorridorWorksBook, CorridorWorksSite, SavedWorks};
use crate::construction::site_staging::SiteStagingArea;
use crate::economy::logistics::orders::plugin::{LogisticsOrderSite, LogisticsOrderSiteId};
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::io::save::{read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested, WorldSaveBundleSettings};

pub const CORRIDOR_BOOKS_OVERLAY_NAME: &str = "corridor_books";
pub const CORRIDOR_BOOKS_OVERLAY_REL_PATH: &str = "overlays/corridor_books.ron";
pub const CORRIDOR_BOOKS_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CorridorBooksOverlaySnapshot {
    pub schema_version: u32,
    pub bridges: SavedBridges,
    /// Lines whose bridges wait to be rebuilt.
    pub bridge_repairs: Vec<u32>,
    pub works: SavedWorks,
    pub links: SavedCorridorLinks,
}

#[must_use]
pub fn build_corridor_books_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: CORRIDOR_BOOKS_OVERLAY_NAME.into(),
        artifact_path: CORRIDOR_BOOKS_OVERLAY_REL_PATH.into(),
    }]
}

/// Written even when empty, so a slot saved over does not keep the old rows.
#[allow(clippy::type_complexity)]
pub fn write_corridor_books_overlay_on_save_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    network: Option<Res<CorridorNetwork>>,
    bridges: Option<Res<BridgeBook>>,
    repairs: Option<Res<BridgeRepairQueue>>,
    works: Option<Res<CorridorWorksBook>>,
    links: Option<Res<CorridorLinkBook>>,
    yards: Query<(&CorridorWorksSite, &LogisticsOrderSite, Option<&SiteStagingArea>, Option<&LogisticsOrderSiteId>)>,
) {
    if !flush.0 {
        return;
    }
    let (Some(network), Some(bridges), Some(repairs), Some(works), Some(links)) = (network, bridges, repairs, works, links)
    else {
        return;
    };
    let snap = CorridorBooksOverlaySnapshot {
        schema_version: CORRIDOR_BOOKS_SCHEMA_V1,
        bridges: bridges.to_save(),
        bridge_repairs: repairs.segment_ids.clone(),
        works: works.to_save(&network, yards.iter()),
        links: links.to_save(),
    };
    let path = settings.bundle_dir.join(CORRIDOR_BOOKS_OVERLAY_REL_PATH);
    if let Err(e) = write_ron_file(&path, &snap) {
        bevy::log::warn!(target: "save::roads", "write {}: {e}", path.display());
    }
}

/// The books saved in a bundle; `None` when it has none (older saves) or they cannot be used.
#[must_use]
pub fn read_corridor_books_overlay(bundle_dir: &Path) -> Option<CorridorBooksOverlaySnapshot> {
    let path = bundle_dir.join(CORRIDOR_BOOKS_OVERLAY_REL_PATH);
    match read_ron_file::<CorridorBooksOverlaySnapshot>(&path) {
        Ok(snap) if snap.schema_version == CORRIDOR_BOOKS_SCHEMA_V1 => Some(snap),
        Ok(snap) => {
            bevy::log::warn!(target: "save::roads", "{}: unknown version {}", path.display(), snap.schema_version);
            None
        }
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => {
            bevy::log::warn!(target: "save::roads", "bad overlay {}: {e}", path.display());
            None
        }
    }
}

/// Hands each owner its saved rows once per successful play load, after the network is back. Rows of
/// the replaced world go either way: segment ids start again in every world.
pub fn restore_corridor_books_on_play_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    network: Option<Res<CorridorNetwork>>,
    bridges: Option<ResMut<BridgeBook>>,
    repairs: Option<ResMut<BridgeRepairQueue>>,
    works: Option<ResMut<CorridorWorksBook>>,
    links: Option<ResMut<CorridorLinkBook>>,
) {
    let Some(network) = network.filter(|_| flag.0) else {
        return;
    };
    let saved = read_corridor_books_overlay(&settings.bundle_dir).unwrap_or_default();
    if let Some(mut bridges) = bridges {
        bridges.restore(saved.bridges, &network);
    }
    if let Some(mut repairs) = repairs {
        repairs.restore(saved.bridge_repairs);
    }
    if let Some(mut works) = works {
        works.restore(saved.works, &network);
    }
    if let Some(mut links) = links {
        links.restore(saved.links, &network);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::construction::bridges::{
        bridge_for_run, enqueue_bridge_repair_on_corridor_revision_system, register_bridges_system, WetRun,
    };
    use crate::construction::corridor_link::{enqueue_driveway, enqueue_link_request, CorridorLinkRequest, LinkKind};
    use crate::construction::corridor_network::{restore_corridor_network_on_play_load, CorridorKind};
    use crate::construction::corridor_works::register_corridor_works_system;
    use crate::construction::site_staging::depot_yard_link_key;
    use crate::infrastructure::RoadTier;
    use crate::io::save::write_corridor_network_overlay_on_save_flush;
    use crate::strategic::BuildSiteTile;

    fn gravel() -> CorridorKind {
        CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 }
    }

    fn temp_bundle(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("corridor_books_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// A game with a finished line 0 and a line 1 that waits for its material, both along `z`.
    fn game(dir: &Path, z: u32) -> App {
        let t = |x, z| BuildSiteTile { x, z };
        let mut net = CorridorNetwork::default();
        let done = net.add_segment(gravel(), t(5, z), t(45, z)).expect("line");
        let waits = net.add_segment(gravel(), t(5, z + 20), t(45, z + 20)).expect("line");
        assert_eq!((done, waits), (0, 1), "every world counts its lines from the start");
        net.mark_charged(done, 0);
        net.mark_charged(waits, 0);
        net.finish_works(done);
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .init_resource::<SaveFlushRequested>()
            .init_resource::<PlayHydrateResetRequested>()
            .insert_resource(net)
            .init_resource::<BridgeBook>()
            .init_resource::<BridgeRepairQueue>()
            .init_resource::<CorridorWorksBook>()
            .init_resource::<CorridorLinkBook>()
            .add_systems(
                Update,
                (
                    write_corridor_network_overlay_on_save_flush,
                    write_corridor_books_overlay_on_save_flush,
                    restore_corridor_network_on_play_load,
                    restore_corridor_books_on_play_load,
                    register_bridges_system,
                    enqueue_bridge_repair_on_corridor_revision_system,
                    register_corridor_works_system,
                )
                    .chain(),
            );
        app.update();
        app
    }

    fn add_bridge(app: &mut App, z: f32) {
        let run = WetRun { a: Vec2::new(10.5, z), b: Vec2::new(30.5, z), top_m: 0.0, depth_m: 2.0, current_mps: 0.0 };
        app.world_mut().resource_mut::<BridgeBook>().bridges.push(bridge_for_run(0, &gravel(), run, 1.0, None));
    }

    fn save(app: &mut App) {
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;
    }

    fn load(app: &mut App) {
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = false;
        app.update();
    }

    #[test]
    fn a_damaged_bridge_stays_damaged_and_no_crew_is_sent_to_it() {
        let dir = temp_bundle("bridge");
        let mut a = game(&dir, 10);
        add_bridge(&mut a, 10.5);
        {
            let mut book = a.world_mut().resource_mut::<BridgeBook>();
            let s = &mut book.bridges[0].sections[0];
            (s.integrity, s.fallen, s.blast_loss) = (0.0, true, 1.0);
        }
        save(&mut a);

        // The old world had no line 0, so the loaded one looks new to the repair crews.
        let mut b = game(&dir, 60);
        b.world_mut().resource_mut::<CorridorNetwork>().remove_segment(0).expect("line");
        b.update();
        load(&mut b);
        let back = &b.world().resource::<BridgeBook>().bridges;
        assert_eq!(back, &a.world().resource::<BridgeBook>().bridges);
        assert!(back[0].closed());
        assert!(b.world().resource::<BridgeRepairQueue>().segment_ids.is_empty(), "loaded lines are not newly laid");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_half_supplied_road_keeps_its_material_and_links_come_back_without_yard_driveways() {
        let dir = temp_bundle("works");
        let mut a = game(&dir, 10);
        {
            let mut book = a.world_mut().resource_mut::<CorridorWorksBook>();
            for m in &mut book.works.get_mut(&1).expect("bill").bill {
                m.delivered = m.needed * 0.5;
            }
        }
        let bill = a.world().resource::<CorridorWorksBook>().works[&1].clone();
        {
            let mut links = a.world_mut().resource_mut::<CorridorLinkBook>();
            let (from, to) = (Vec2::new(5.5, 40.5), Vec2::new(5.5, 90.5));
            let kind = LinkKind::Road(RoadTier::Gravel);
            enqueue_link_request(&mut links, CorridorLinkRequest { owner_slot: 0, kind, from, to });
            for (k, site) in [7, depot_yard_link_key(Entity::PLACEHOLDER)].into_iter().enumerate() {
                let at = from + Vec2::X * 10.0 * (k + 1) as f32;
                enqueue_driveway(&mut links, 0, site, (at, at + Vec2::ONE), kind, at, to, Vec::new());
            }
        }
        save(&mut a);

        let mut b = game(&dir, 60);
        load(&mut b);
        let works = &b.world().resource::<CorridorWorksBook>().works;
        assert_eq!(works.values().collect::<Vec<_>>(), [&bill], "and the finished line is not billed");
        let links = b.world().resource::<CorridorLinkBook>();
        assert_eq!(links.intents.iter().map(|i| i.driveway_site).collect::<Vec<_>>(), [None, Some(7)]);
        assert_eq!(links.next_id, 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_without_the_file_bills_the_unfinished_line_anew_and_drops_the_old_worlds_rows() {
        let dir = temp_bundle("none");
        save(&mut game(&dir, 10));
        std::fs::remove_file(dir.join(CORRIDOR_BOOKS_OVERLAY_REL_PATH)).expect("written");

        let mut b = game(&dir, 60);
        add_bridge(&mut b, 60.5);
        let world = b.world_mut();
        world.resource_mut::<BridgeRepairQueue>().enqueue(0);
        world.resource_mut::<CorridorWorksBook>().works.get_mut(&1).expect("bill").bill[0].delivered = 5.0;
        let request = CorridorLinkRequest { owner_slot: 0, kind: LinkKind::Rail, from: Vec2::ZERO, to: Vec2::splat(50.0) };
        enqueue_link_request(&mut world.resource_mut::<CorridorLinkBook>(), request);
        load(&mut b);
        let world = b.world();
        assert!(world.resource::<BridgeBook>().bridges.is_empty());
        assert!(world.resource::<BridgeRepairQueue>().segment_ids.is_empty());
        assert!(world.resource::<CorridorLinkBook>().intents.is_empty());
        let works = &world.resource::<CorridorWorksBook>().works;
        assert_eq!(works.keys().copied().collect::<Vec<_>>(), [1]);
        assert!(works[&1].bill.iter().all(|m| m.delivered == 0.0));
        assert!(works[&1].mid.y < 60.0, "the loaded line, not the old one");
        let _ = std::fs::remove_dir_all(dir);
    }
}
