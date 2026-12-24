//! PG-2: power line works bill — poles then cable; line conducts only when supplied.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::economy::logistics::orders::model::{OwnerId, SiteId};
use crate::economy::logistics::orders::plugin::{
    LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::snapshot::SiteRole;
use crate::infrastructure::VoltageClass;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::super::corridor_works::{
    add_to_bill, is_local_works_cargo, supply_works_bill, WorksBillRow, WorksMaterial, WorksSupplyPass,
};

/// Build stage visible on the sheet / overlay (poles first, then cable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerWorksStage {
    Poles,
    Cable,
    Live,
}

/// One committed power link waiting on materials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PowerLineWorks {
    pub link_id: u64,
    pub owner: OwnerId,
    pub mid: Vec2,
    pub length_m: f32,
    pub voltage: VoltageClass,
    pub bill: Vec<WorksMaterial>,
    /// Not saved: the order sim numbers sites anew after a load.
    #[serde(skip)]
    pub last_source: Option<SiteId>,
    #[serde(skip)]
    pub site: Option<SiteId>,
    /// Not saved: only open works are.
    #[serde(skip)]
    pub closed: bool,
}

impl PowerLineWorks {
    #[must_use]
    pub fn delivered_ratio(&self) -> f32 {
        self.bill
            .iter()
            .filter(|m| m.needed > 0.0)
            .map(|m| (m.delivered / m.needed).clamp(0.0, 1.0))
            .fold(1.0, f32::min)
    }

    #[must_use]
    pub fn supplied(&self) -> bool {
        self.delivered_ratio() >= 1.0 - 1e-4
    }

    /// Poles = Steel/Concrete delivered; cable = conductor metal; live = all.
    #[must_use]
    pub fn stage(&self) -> PowerWorksStage {
        if self.supplied() {
            return PowerWorksStage::Live;
        }
        let poles_ok = self
            .bill
            .iter()
            .filter(|m| {
                m.cargo.eq_ignore_ascii_case("Steel")
                    || m.cargo.eq_ignore_ascii_case("Concrete")
                    || is_local_works_cargo(&m.cargo)
            })
            .all(|m| m.delivered + 1e-3 >= m.needed);
        if poles_ok {
            PowerWorksStage::Cable
        } else {
            PowerWorksStage::Poles
        }
    }
}

/// Material bills for player-committed power links. Sole writers: register + supply systems,
/// and [`Self::restore`] on a play load.
#[derive(Resource, Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerLineWorksBook {
    pub works: BTreeMap<u64, PowerLineWorks>,
    #[serde(skip)]
    pub revision: u64,
    #[serde(skip)]
    pub ordered_total: f32,
}

impl PowerLineWorksBook {
    /// The part a play save keeps: links still waiting for material.
    #[must_use]
    pub fn to_save(&self) -> Self {
        let works = self.works.iter().filter(|(_, w)| !w.closed).map(|(id, w)| (*id, w.clone())).collect();
        Self { works, ..Self::default() }
    }

    /// Replaces every bill by a loaded save's.
    pub fn restore(&mut self, saved: Self) {
        let revision = self.revision.wrapping_add(1);
        *self = Self { revision, ..saved };
    }

    /// Links that must not conduct yet (open works).
    #[must_use]
    pub fn blocked_link_ids(&self) -> HashSet<u64> {
        self.works
            .values()
            .filter(|w| !w.closed && !w.supplied())
            .map(|w| w.link_id)
            .collect()
    }

    #[must_use]
    pub fn link_conducts(&self, link_id: u64) -> bool {
        self.works
            .get(&link_id)
            .is_none_or(|w| w.closed || w.supplied())
    }
}

/// Cargo the conductor (cable) is strung from: drawn metal. No building makes a "Cable" cargo,
/// so a bill asking for it never closed and no billed line — AI or player — ever conducted
/// (12-10 run: the AI town's lines got poles, never cable; PG-20).
pub const CONDUCTOR_CARGO: &str = "Metal";

/// Steel / concrete / conductor metal / labour per metre by voltage (PG-2).
#[must_use]
pub fn power_line_materials_per_m(voltage: VoltageClass) -> Vec<(String, f32)> {
    // Poles (steel+concrete) then cable — Labour local.
    match voltage {
        VoltageClass::Low => vec![
            ("Steel".into(), 0.15),
            ("Concrete".into(), 0.25),
            (CONDUCTOR_CARGO.into(), 0.4),
            ("Labour".into(), 0.2),
        ],
        VoltageClass::Medium => vec![
            ("Steel".into(), 0.35),
            ("Concrete".into(), 0.45),
            (CONDUCTOR_CARGO.into(), 0.7),
            ("Labour".into(), 0.3),
        ],
        VoltageClass::High => vec![
            ("Steel".into(), 0.8),
            ("Concrete".into(), 1.0),
            (CONDUCTOR_CARGO.into(), 1.2),
            ("Labour".into(), 0.5),
        ],
    }
}

/// Register a freshly committed link for works (player-charged).
pub fn register_power_link_works(
    book: &mut PowerLineWorksBook,
    link_id: u64,
    start: Vec2,
    end: Vec2,
    voltage: VoltageClass,
    owner: OwnerId,
) {
    if book.works.contains_key(&link_id) {
        return;
    }
    let length_m = start.distance(end) * TILE_METRES_GAMEPLAY;
    let mut raw = Vec::new();
    add_to_bill(&mut raw, &power_line_materials_per_m(voltage), length_m);
    let bill = raw
        .into_iter()
        .map(|(cargo, needed)| WorksMaterial {
            cargo,
            needed: needed.ceil().max(1.0),
            delivered: 0.0,
        })
        .collect();
    book.works.insert(
        link_id,
        PowerLineWorks {
            link_id,
            owner,
            mid: (start + end) * 0.5,
            length_m,
            voltage,
            bill,
            last_source: None,
            site: None,
            closed: false,
        },
    );
    book.revision = book.revision.wrapping_add(1);
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerWorksSite {
    pub link_id: u64,
}

fn site_position_m(w: &PowerLineWorks) -> [f32; 2] {
    (w.mid * TILE_METRES_GAMEPLAY).to_array()
}

pub fn sync_power_works_sites_system(
    mut commands: Commands,
    book: Res<PowerLineWorksBook>,
    sites: Query<(Entity, &PowerWorksSite, &LogisticsOrderSite)>,
) {
    if !book.is_changed() {
        return;
    }
    let mut have = Vec::new();
    for (entity, site, order) in &sites {
        match book.works.get(&site.link_id) {
            // A load can reuse a link id for another span: that site is spawned anew, so the
            // order sim finds the saved stock by owner and place.
            Some(w) if !w.closed && w.owner == order.owner && order.position_m == Some(site_position_m(w)) => {
                have.push(site.link_id)
            }
            _ => {
                commands.entity(entity).despawn();
            }
        }
    }
    for w in book.works.values().filter(|w| !w.closed && !have.contains(&w.link_id)) {
        commands.spawn((
            Name::new(format!("Power works {}", w.link_id)),
            PowerWorksSite { link_id: w.link_id },
            LogisticsOrderSite {
                name: format!("Power works {}", w.link_id),
                owner: w.owner,
                role: SiteRole::Construction,
                position_m: Some(site_position_m(w)),
            },
        ));
    }
}

pub fn supply_power_works_system(
    clock: Option<Res<SimStepClock>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut book: ResMut<PowerLineWorksBook>,
    sites: Query<(&PowerWorksSite, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut asked: Local<HashMap<(SiteId, String), u32>>,
) {
    let (Some(clock), Some(snapshot)) = (clock, snapshot) else {
        return;
    };
    if snapshot.is_changed() {
        asked.clear();
    }
    if clock.due == 0 || book.works.values().all(|w| w.closed) {
        return;
    }
    let site_of: BTreeMap<u64, SiteId> = sites.iter().map(|(w, id)| (w.link_id, id.0)).collect();
    let works_sites: Vec<SiteId> = site_of.values().copied().collect();
    let mut pass = WorksSupplyPass { snap: &snapshot.0, works_sites: &works_sites, asked: &mut asked, requests: &mut requests };
    let mut ordered = 0.0;
    let mut changed = false;
    for w in book.works.values_mut().filter(|w| !w.closed) {
        let Some(&site) = site_of.get(&w.link_id) else {
            continue;
        };
        if w.site != Some(site) {
            w.site = Some(site);
            changed = true;
        }
        let row = WorksBillRow { owner: w.owner, mid: w.mid, bill: &mut w.bill, last_source: &mut w.last_source, closed: &mut w.closed };
        let (c, o) = supply_works_bill(row, site, &mut pass);
        changed |= c;
        ordered += o;
    }
    if changed {
        book.ordered_total += ordered;
        book.revision = book.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{PowerLineDamageBook, PowerNodeDamageBook, PowerRepairQueue};
    use crate::infrastructure::utility::UtilityGraph;
    use crate::io::save::{
        restore_power_damage_on_play_load, write_power_damage_overlay_on_save_flush, PlayHydrateResetRequested,
        SaveFlushRequested, WorldSaveBundleSettings,
    };

    #[test]
    fn bill_has_poles_then_cable_cargos() {
        let per_m = power_line_materials_per_m(VoltageClass::Medium);
        assert!(per_m.iter().any(|(c, _)| c == "Steel"));
        assert!(per_m.iter().any(|(c, _)| c == "Concrete"));
        assert!(per_m.iter().any(|(c, _)| c == CONDUCTOR_CARGO));
        assert!(per_m.iter().any(|(c, _)| c == "Labour"));
    }

    #[test]
    fn unfinished_works_block_conduction() {
        let mut book = PowerLineWorksBook::default();
        register_power_link_works(
            &mut book,
            7,
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            VoltageClass::Low,
            OwnerId::PLAYER,
        );
        assert!(!book.link_conducts(7));
        assert!(book.blocked_link_ids().contains(&7));
        {
            let w = book.works.get_mut(&7).unwrap();
            for m in &mut w.bill {
                m.delivered = m.needed;
            }
            w.closed = true;
        }
        assert!(book.link_conducts(7));
        assert_eq!(book.works.get(&7).unwrap().stage(), PowerWorksStage::Live);
    }

    #[test]
    fn poles_stage_before_cable() {
        let mut book = PowerLineWorksBook::default();
        register_power_link_works(
            &mut book,
            3,
            Vec2::ZERO,
            Vec2::new(5.0, 0.0),
            VoltageClass::High,
            OwnerId::PLAYER,
        );
        let w = book.works.get_mut(&3).unwrap();
        assert_eq!(w.stage(), PowerWorksStage::Poles);
        for m in &mut w.bill {
            if m.cargo.eq_ignore_ascii_case(CONDUCTOR_CARGO) {
                continue;
            }
            m.delivered = m.needed;
        }
        assert_eq!(w.stage(), PowerWorksStage::Cable);
    }

    fn save_app(dir: &std::path::Path) -> App {
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .init_resource::<SaveFlushRequested>()
            .init_resource::<PlayHydrateResetRequested>()
            .init_resource::<UtilityGraph>()
            .init_resource::<PowerLineDamageBook>()
            .init_resource::<PowerNodeDamageBook>()
            .init_resource::<PowerRepairQueue>()
            .init_resource::<PowerLineWorksBook>()
            .add_systems(Update, (write_power_damage_overlay_on_save_flush, restore_power_damage_on_play_load).chain());
        app
    }

    fn register(app: &mut App, link_id: u64, end: Vec2) {
        let mut book = app.world_mut().resource_mut::<PowerLineWorksBook>();
        register_power_link_works(&mut book, link_id, Vec2::ZERO, end, VoltageClass::Low, OwnerId(1));
    }

    fn load(app: &mut App) {
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = false;
    }

    #[test]
    fn unfinished_bills_come_back_from_a_save_once() {
        let dir = std::env::temp_dir().join(format!("power_works_rt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = save_app(&dir);
        register(&mut app, 7, Vec2::new(10.0, 0.0));
        register(&mut app, 8, Vec2::new(0.0, 10.0));
        {
            let mut book = app.world_mut().resource_mut::<PowerLineWorksBook>();
            book.works.get_mut(&7).unwrap().bill[0].delivered = 3.0;
            book.works.get_mut(&8).unwrap().closed = true;
        }
        let bill = app.world().resource::<PowerLineWorksBook>().works[&7].clone();
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;

        app.insert_resource(PowerLineWorksBook::default());
        register(&mut app, 99, Vec2::new(4.0, 0.0));
        for _ in 0..2 {
            load(&mut app);
            let book = app.world().resource::<PowerLineWorksBook>();
            assert_eq!(book.works.keys().copied().collect::<Vec<_>>(), vec![7]);
            assert_eq!(book.works[&7], bill);
            assert!(!book.link_conducts(7));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_without_bills_drops_those_of_the_last_session() {
        let dir = std::env::temp_dir().join(format!("power_works_old_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("overlays")).unwrap();
        // An overlay from before bills were saved.
        std::fs::write(
            dir.join("overlays/power_damage.ron"),
            "(schema_version: 1, lines: [(link_id: 11, hp: 0.0, max_hp: 100.0, destroyed: true)], nodes: [], \
             repairs: [], cuts_applied: 1, knockouts_applied: 0, next_repair_id: 0, repairs_completed: 0)",
        )
        .unwrap();
        let mut app = save_app(&dir);
        register(&mut app, 7, Vec2::new(10.0, 0.0));
        load(&mut app);
        assert!(app.world().resource::<PowerLineDamageBook>().destroyed_link_ids().contains(&11));
        assert!(app.world().resource::<PowerLineWorksBook>().works.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_reused_link_id_gets_a_new_works_site() {
        let mut app = App::new();
        app.init_resource::<PowerLineWorksBook>().add_systems(Update, sync_power_works_sites_system);
        register(&mut app, 7, Vec2::new(10.0, 0.0));
        app.update();
        let mut other = PowerLineWorksBook::default();
        register_power_link_works(&mut other, 7, Vec2::ZERO, Vec2::new(30.0, 0.0), VoltageClass::Low, OwnerId(1));
        let want = site_position_m(&other.works[&7]);
        app.world_mut().resource_mut::<PowerLineWorksBook>().restore(other);
        app.update();
        let mut sites = app.world_mut().query::<(&PowerWorksSite, &LogisticsOrderSite)>();
        let got: Vec<_> = sites.iter(app.world()).map(|(_, o)| o.position_m).collect();
        assert_eq!(got, vec![Some(want)]);
    }
}
