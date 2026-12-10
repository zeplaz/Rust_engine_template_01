//! PG-2: power line works bill — poles then cable; line conducts only when supplied.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;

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
#[derive(Clone, Debug, PartialEq)]
pub struct PowerLineWorks {
    pub link_id: u64,
    pub owner: OwnerId,
    pub mid: Vec2,
    pub length_m: f32,
    pub voltage: VoltageClass,
    pub bill: Vec<WorksMaterial>,
    pub last_source: Option<SiteId>,
    pub site: Option<SiteId>,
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

/// Material bills for player-committed power links. Sole writers: register + supply systems.
#[derive(Resource, Debug, Default, Clone)]
pub struct PowerLineWorksBook {
    pub works: BTreeMap<u64, PowerLineWorks>,
    pub revision: u64,
    pub ordered_total: f32,
}

impl PowerLineWorksBook {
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

pub fn sync_power_works_sites_system(
    mut commands: Commands,
    book: Res<PowerLineWorksBook>,
    sites: Query<(Entity, &PowerWorksSite)>,
) {
    if !book.is_changed() {
        return;
    }
    let mut have = Vec::new();
    for (entity, site) in &sites {
        match book.works.get(&site.link_id) {
            Some(w) if !w.closed => have.push(site.link_id),
            _ => {
                commands.entity(entity).despawn();
            }
        }
    }
    for w in book.works.values().filter(|w| !w.closed && !have.contains(&w.link_id)) {
        let mid_m = w.mid * TILE_METRES_GAMEPLAY;
        commands.spawn((
            Name::new(format!("Power works {}", w.link_id)),
            PowerWorksSite { link_id: w.link_id },
            LogisticsOrderSite {
                name: format!("Power works {}", w.link_id),
                owner: w.owner,
                role: SiteRole::Construction,
                position_m: Some([mid_m.x, mid_m.y]),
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
}
