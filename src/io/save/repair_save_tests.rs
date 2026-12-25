//! A damaged dam and its repair through the real save and load systems (REPAIR-BILL, DAM-REPAIR).

use std::path::{Path, PathBuf};

use bevy::prelude::*;

use crate::construction::site_repair::{
    advance_site_repairs_system, order_site_repairs_system, supply_site_repairs_system,
    sync_site_repair_works_sites_system, DamGapHeld, SiteRepairWorksSite,
};
use crate::construction::{
    attach_dam_body_on_commit_system, ClearRubbleQueue, DamBody, DamControl, SiteRepairBook, SiteRepairQueue,
};
use crate::economy::logistics::orders::model::{CargoKind, OwnerId, SiteId};
use crate::economy::logistics::orders::plugin::{
    apply_logistics_order_requests_system, publish_logistics_orders_snapshot_system,
    sync_logistics_order_sites_system, try_hydrate_logistics_orders_overlay_on_bundle_dir,
    write_logistics_orders_overlay_on_save_flush, DepotFleetSeed, LogisticsOrderRequest, LogisticsOrderSite,
    LogisticsOrderSiteId, LogisticsOrderSimRes, LogisticsOrdersHydrateState, LogisticsOrdersSnapshotRes,
    LogisticsSiteRegistry, PlantStockMirror,
};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::SiteRole;
use crate::io::save::{
    hydrate_site_destruction_from_destruction_overlay, load_destruction_overlay_on_bundle_dir,
    try_hydrate_construction_sites_on_bundle_dir, write_construction_sites_overlay_on_save_flush,
    write_destruction_overlay_on_save_flush, ConstructionSitesHydrateState, DestructionOverlayHydrateState,
    SaveFlushRequested, WorldSaveBundleSettings,
};
use crate::strategic::{
    commit_construction_site_system, CommitConstructionSiteEvent, ConstructionSite, LayerType, SiteArchetype,
    SiteConstructionBook, SiteConstructionPhase, SiteFootprint, SiteIdIssuer,
};
use crate::systems::sim_control::SimStepClock;

const SITE: u64 = 1;
const BROKEN: [f32; 6] = [1.0, 1.0, 0.0, 0.0, 0.0, 1.0];

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("repair_save_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// One world with its depot. Saves into `dir` on a flush, loads what is there on its first frame.
fn world(dir: &Path) -> App {
    let mut app = App::new();
    app.add_message::<CommitConstructionSiteEvent>()
        .add_message::<LogisticsOrderRequest>()
        .insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
        .insert_resource(SaveFlushRequested(false))
        .insert_resource(SimStepClock { due: 1, step_micros: 5_000_000, ..Default::default() })
        .insert_resource(DepotFleetSeed { enabled: false, vehicles: Vec::new() })
        .init_resource::<ConstructionSitesHydrateState>()
        .init_resource::<DestructionOverlayHydrateState>()
        .init_resource::<LogisticsOrdersHydrateState>()
        .init_resource::<LogisticsOrderSimRes>()
        .init_resource::<LogisticsSiteRegistry>()
        .init_resource::<LogisticsOrdersSnapshotRes>()
        .init_resource::<PlantStockMirror>()
        .init_resource::<SiteConstructionBook>()
        .init_resource::<SiteIdIssuer>()
        .init_resource::<SiteRepairQueue>()
        .init_resource::<SiteRepairBook>()
        .init_resource::<ClearRubbleQueue>()
        .add_systems(
            Update,
            (
                try_hydrate_construction_sites_on_bundle_dir,
                commit_construction_site_system,
                attach_dam_body_on_commit_system,
                load_destruction_overlay_on_bundle_dir,
                hydrate_site_destruction_from_destruction_overlay,
                try_hydrate_logistics_orders_overlay_on_bundle_dir,
                order_site_repairs_system,
                sync_site_repair_works_sites_system,
                supply_site_repairs_system,
                advance_site_repairs_system,
                sync_logistics_order_sites_system,
                apply_logistics_order_requests_system,
                publish_logistics_orders_snapshot_system,
                write_construction_sites_overlay_on_save_flush,
                write_destruction_overlay_on_save_flush,
                write_logistics_orders_overlay_on_save_flush,
            )
                .chain(),
        );
    app.world_mut().spawn(LogisticsOrderSite {
        name: "Depot".into(),
        owner: OwnerId::PLAYER,
        role: SiteRole::Depot,
        position_m: Some([0.0, 0.0]),
    });
    app
}

fn run(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

fn set_gates() -> DamControl {
    let mut set = DamControl { gate_open01: 0.9, outlet_open01: 0.1, mid_outlet_open01: 0.6, ..Default::default() };
    set.turbines[1].setpoint_m3s = 40.0;
    set.sync_turbine_aggregate();
    set
}

fn works_site(app: &mut App) -> SiteId {
    let mut q = app.world_mut().query_filtered::<&LogisticsOrderSiteId, With<SiteRepairWorksSite>>();
    let id = q.single(app.world()).expect("one registered works site").0;
    id
}

fn stock(app: &App, site: SiteId, cargo: &str) -> u32 {
    let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
    sim.stock.entries.get(&(site, CargoKind::new(cargo))).map_or(0, |e| e.on_hand)
}

/// The same over every site: what exists of a cargo.
fn total(app: &App, cargo: &str) -> u32 {
    let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
    sim.stock.entries.iter().filter(|((_, c), _)| c.0 == cargo).map(|(_, e)| e.on_hand).sum()
}

/// `(cargo, needed)` of the repair's bill.
fn bill(app: &App) -> Vec<(String, u32)> {
    let job = &app.world().resource::<SiteRepairBook>().jobs[&SITE];
    job.bill.iter().map(|m| (m.cargo.clone(), m.needed as u32)).collect()
}

fn deliver(app: &mut App, rows: &[(String, u32)]) {
    let site = works_site(app);
    for (cargo, amount) in rows {
        app.world_mut().write_message(LogisticsOrderRequest(LogisticsOrderCommand::AddStock {
            site,
            cargo: CargoKind::new(cargo.clone()),
            amount: *amount,
        }));
    }
}

/// A broken dam with half of its bill delivered and one of three tiles back.
fn half_repaired(dir: &Path) -> (App, Entity) {
    let mut app = world(dir);
    let dam = app
        .world_mut()
        .spawn((
            ConstructionSite {
                site_id: SITE,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::Dam,
                phase: SiteConstructionPhase::Operational,
                operational_readiness: 1.0,
            },
            SiteFootprint { tiles: (20..26).map(|x| IVec2::new(x, 20)).collect(), layer: LayerType::Surface },
        ))
        .id();
    run(&mut app, 1);
    app.world_mut().entity_mut(dam).insert((
        DamBody { integrity_01: 0.5, column_integrity: BROKEN.to_vec(), ..Default::default() },
        set_gates(),
    ));
    app.world_mut().resource_mut::<SiteRepairQueue>().enqueue(dam);
    run(&mut app, 3);
    let half: Vec<_> = bill(&app).into_iter().map(|(cargo, needed)| (cargo, needed.div_ceil(2))).collect();
    deliver(&mut app, &half);
    run(&mut app, 10);
    assert_eq!(app.world().resource::<SiteRepairBook>().jobs[&SITE].restored, 1.0);
    (app, dam)
}

fn save(app: &mut App) {
    app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
    app.update();
    app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;
}

fn loaded_dam(app: &mut App) -> Entity {
    let mut q = app.world_mut().query_filtered::<Entity, With<DamBody>>();
    let dam = q.single(app.world()).expect("the dam exists once");
    dam
}

#[test]
fn a_dam_repair_goes_on_after_a_load_and_finishes() {
    let dir = temp_dir("running");
    let (mut old, old_dam) = half_repaired(&dir);
    let columns = old.world().get::<DamBody>(old_dam).unwrap().column_integrity.clone();
    let works = works_site(&mut old);
    let held: Vec<_> = bill(&old).into_iter().map(|(c, _)| (c.clone(), stock(&old, works, &c))).collect();
    save(&mut old);

    let mut app = world(&dir);
    run(&mut app, 10);
    let dam = loaded_dam(&mut app);
    assert_eq!(app.world().get::<DamBody>(dam).unwrap().column_integrity, columns);
    let (got, set) = (app.world().get::<DamControl>(dam).unwrap(), set_gates());
    assert_eq!(
        (got.gate_open01, got.outlet_open01, got.mid_outlet_open01, got.turbines[1].setpoint_m3s),
        (set.gate_open01, set.outlet_open01, set.mid_outlet_open01, 40.0)
    );
    assert!(app.world().get::<DamGapHeld>(dam).is_some(), "the gap is still shored");
    let job = &app.world().resource::<SiteRepairBook>().jobs[&SITE];
    assert_eq!((job.planned, job.restored, job.closing), (3.0, 1.0, false));
    let delivered: Vec<_> = job.bill.iter().map(|m| (m.cargo.clone(), m.delivered as u32)).collect();
    assert_eq!(delivered, held);
    let works = works_site(&mut app);
    for (cargo, units) in &held {
        assert_eq!((stock(&app, works, cargo), total(&app, cargo)), (*units, *units), "{cargo}");
    }

    let rest: Vec<_> = bill(&app).into_iter().map(|(c, needed)| (c.clone(), needed - stock(&app, works, &c))).collect();
    deliver(&mut app, &rest);
    run(&mut app, 12);
    assert!(app.world().resource::<SiteRepairBook>().jobs.is_empty());
    assert_eq!(app.world().get::<DamBody>(dam).unwrap().column_integrity, vec![1.0; 6]);
    assert!(app.world().get::<DamGapHeld>(dam).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_repair_called_off_before_the_save_still_sends_its_material_back() {
    let dir = temp_dir("called_off");
    let (mut old, old_dam) = half_repaired(&dir);
    let works = works_site(&mut old);
    let job = old.world().resource::<SiteRepairBook>().jobs[&SITE].clone();
    // What is left once the used share is taken.
    let left: Vec<_> = job
        .bill
        .iter()
        .map(|m| (m.cargo.clone(), stock(&old, works, &m.cargo) - (m.needed * job.progress()).ceil() as u32))
        .collect();
    // Called off while paused: nothing has been taken or sent yet.
    old.world_mut().resource_mut::<SimStepClock>().due = 0;
    old.world_mut().resource_mut::<SiteRepairQueue>().cancel.push(old_dam);
    save(&mut old);

    let mut app = world(&dir);
    run(&mut app, 16);
    assert!(app.world().resource::<SiteRepairBook>().jobs.is_empty());
    let depot = app
        .world()
        .resource::<LogisticsSiteRegistry>()
        .meta
        .iter()
        .find(|(_, m)| m.role == SiteRole::Depot)
        .map(|(id, _)| *id)
        .expect("depot registered");
    for (cargo, units) in &left {
        assert_eq!((stock(&app, depot, cargo), total(&app, cargo)), (*units, *units), "{cargo}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
