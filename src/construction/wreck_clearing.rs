//! Clearing burnt-out vehicles off the roads: the nearest free machine that can drag one away is
//! sent beside it once it has burnt out. Without a machine a crew does it by hand, slowly.

use super::*;
use crate::economy::logistics::orders::snapshot::WreckRow;

/// Distance (m) from the wreck the machine is sent to: clear of the trucks passing it.
const STAND_OFF_M: f32 = 1.9 * TILE_METRES_GAMEPLAY;
/// Seconds a crew with winches and cutters needs without a machine.
const HAND_CLEAR_S: f32 = 900.0;

/// Seconds a machine needs to drag a wreck off the road; `None` when it cannot.
const fn clear_secs(kind: MachineKind) -> Option<f32> {
    match kind {
        MachineKind::Excavator | MachineKind::Loader => Some(60.0),
        MachineKind::Dozer => Some(90.0),
        MachineKind::Grader | MachineKind::FireEngine => None,
    }
}

/// One wreck being cleared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WreckJob {
    pub wreck: VehicleId,
    pub owner: OwnerId,
    pub stand: [i32; 2],
    pub sent: Option<SentMachine>,
    pub done_01: f32,
    /// Off once the player takes its machine.
    pub auto_send: bool,
}

/// The tile beside the wreck, on the side the owner's nearest depot is.
fn stand_beside(row: &WreckRow, snap: &LogisticsOrdersSnapshot) -> [i32; 2] {
    let (at, way) = (Vec2::from(row.wreck.at_m), Vec2::from(row.wreck.heading));
    let tile = |p: Vec2| (p / TILE_METRES_GAMEPLAY).floor().as_ivec2();
    let sides = [1.0, -1.0].map(|s| tile(at + way * (s * STAND_OFF_M)));
    let far = |t: &IVec2| {
        let depots = snap.sites_of(row.wreck.owner, SiteRole::Depot);
        depots.map(|d| IVec2::from_array(d.tile).distance_squared(*t)).min().unwrap_or(0)
    };
    if far(&sides[1]) < far(&sides[0]) { sides[1].to_array() } else { sides[0].to_array() }
}

impl GroundJobBook {
    /// Send machines to the wrecks, count the work and take away what is cleared.
    pub fn clear_wrecks(&mut self, snap: &LogisticsOrdersSnapshot, secs: f32) {
        let Self { jobs, wrecks, outbox, manual_depots, .. } = self;
        if snap.wrecks.is_empty() && wrecks.is_empty() {
            return;
        }
        for row in &snap.wrecks {
            if !wrecks.iter().any(|j| j.wreck == row.wreck.id) {
                let stand = stand_beside(row, snap);
                wrecks.push(WreckJob { wreck: row.wreck.id, owner: row.wreck.owner, stand, sent: None, done_01: 0.0, auto_send: true });
            }
        }
        wrecks.retain(|job| {
            let there = snap.wrecks.iter().any(|w| w.wreck.id == job.wreck);
            if let (false, Some(sent)) = (there, &job.sent) {
                if still_ours(sent, job.stand, snap) {
                    outbox.push(LogisticsOrderCommand::CallBackMachine { owner: job.owner, vehicle: sent.id });
                }
            }
            there
        });
        let mut taken: BTreeSet<VehicleId> =
            jobs.iter().flat_map(|j| j.sent.iter()).chain(wrecks.iter().filter_map(|j| j.sent.as_ref())).map(|s| s.id).collect();
        for job in wrecks {
            if job.sent.as_mut().is_some_and(|s| !follow_sent(s, job.stand, snap, secs)) {
                job.sent = None;
            }
            let Some(row) = snap.wrecks.iter().find(|w| w.wreck.id == job.wreck && w.cold) else { continue };
            let place = (row.wreck.place_m() / TILE_METRES_GAMEPLAY).floor().as_ivec2();
            // Any machine that stands beside it helps, also one the player sent.
            let rate: f32 = snap
                .machines
                .iter()
                .filter(|m| m.state == MachineState::OnSite && !m.held)
                .filter(|m| m.tile.is_some_and(|t| (IVec2::from_array(t) - place).abs().max_element() <= WORK_REACH_TILES))
                .filter_map(|m| clear_secs(m.kind))
                .map(|s| 1.0 / s)
                .sum();
            job.done_01 += secs * if rate > 0.0 { rate } else { 1.0 / HAND_CLEAR_S };
            if job.done_01 >= 1.0 {
                outbox.push(LogisticsOrderCommand::ClearWreck { wreck: job.wreck });
                continue;
            }
            if job.sent.is_some() || !job.auto_send || rate > 0.0 {
                continue;
            }
            let distance = |m: &MachineRow| {
                snap.site(m.home).map_or(i32::MAX, |s| IVec2::from_array(s.tile).distance_squared(IVec2::from_array(job.stand)))
            };
            let pick = snap
                .machines
                .iter()
                .filter(|m| free_to_send(m, job.owner, &taken, manual_depots) && clear_secs(m.kind).is_some())
                .min_by_key(|m| (distance(m), m.id));
            if let Some(m) = pick {
                taken.insert(m.id);
                job.sent = Some(SentMachine { id: m.id, seen: false, waited_s: 0.0 });
                outbox.push(LogisticsOrderCommand::SendMachine { owner: job.owner, vehicle: m.id, tile: job.stand });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::{CargoClassMask, VehicleMode};
    use crate::economy::logistics::orders::wrecks::VehicleWreck;

    const ME: OwnerId = OwnerId(1);

    fn machine(id: u32, kind: MachineKind) -> MachineRow {
        MachineRow { id: VehicleId(id), owner: ME, kind, home: SiteId(1), state: MachineState::InYard, tile: None, confirmed_pose_m: None, held: false }
    }

    fn snap(cold: bool, machines: Vec<MachineRow>) -> LogisticsOrdersSnapshot {
        let wreck = VehicleWreck {
            id: VehicleId(9),
            owner: ME,
            mode: VehicleMode::Road,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            at_m: [168.0, 88.0],
            heading: [1.0, 0.0],
            off_m: 2.8,
            lost_tick: 0,
        };
        LogisticsOrdersSnapshot { wrecks: vec![WreckRow { wreck, cold }], machines, ..Default::default() }
    }

    #[test]
    fn a_cold_wreck_is_dragged_off_by_a_machine_that_can_and_the_machine_goes_home() {
        let mut book = GroundJobBook::default();
        book.clear_wrecks(&snap(false, vec![machine(3, MachineKind::Loader)]), 1.0);
        assert!(book.outbox.is_empty(), "nobody is sent into the fire");
        let mut now = snap(true, vec![machine(2, MachineKind::Grader), machine(3, MachineKind::Loader)]);
        book.clear_wrecks(&now, 1.0);
        let stand = book.wrecks[0].stand;
        assert_eq!(book.outbox, [LogisticsOrderCommand::SendMachine { owner: ME, vehicle: VehicleId(3), tile: stand }]);
        book.outbox.clear();
        now.machines[1] = MachineRow { state: MachineState::OnSite, tile: Some(stand), ..now.machines[1].clone() };
        for _ in 0..70 {
            book.clear_wrecks(&now, 1.0);
        }
        assert!(book.outbox.contains(&LogisticsOrderCommand::ClearWreck { wreck: VehicleId(9) }));
        book.outbox.clear();
        now.wrecks.clear();
        book.clear_wrecks(&now, 1.0);
        assert_eq!(book.outbox, [LogisticsOrderCommand::CallBackMachine { owner: ME, vehicle: VehicleId(3) }]);
        assert!(book.wrecks.is_empty());
    }

    #[test]
    fn without_a_machine_a_crew_clears_it_slowly() {
        let mut book = GroundJobBook::default();
        let now = snap(true, Vec::new());
        let secs = (1..2000).find(|_| {
            book.clear_wrecks(&now, 1.0);
            !book.outbox.is_empty()
        });
        assert!(secs.is_some_and(|s| (895..=905).contains(&s)), "{secs:?}");
    }
}
