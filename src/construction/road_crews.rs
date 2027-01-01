//! Building a road or railway in stages, along the line from where it joins an open road: the ground is
//! levelled, material is laid on it as trucks bring it, and a roller (or a track gang) finishes it.
//! Only then is it open to traffic. A grader or bulldozer levels and a roller rolls; the nearest
//! free one is sent and follows its stage along the line. Without one a crew does it by hand, slowly.

use super::*;
use crate::construction::corridor_works::yard_slots::RoadWorksRules;
use crate::construction::corridor_works::{road_repair::is_road_repair_works, CorridorWorksBook};
use crate::construction::site_staging::is_lot_works;

/// A machine works while it is this close (tiles) to where its stage has got to.
const REACH_TILES: f32 = 6.0;
/// Once its stage is this far (tiles) past the place it was sent to, it is sent on.
const HOP_TILES: f32 = 3.0;
/// The roller comes once this share of the line has material.
const ROLL_FROM: f32 = 0.1;
/// A machine whose stage has stood still this long (sim s) goes home until there is work again.
const IDLE_HOME_S: f32 = 120.0;
/// Work that brings one back: this share of the line, or its end.
const WORTH_IT: f32 = 0.05;

/// Metres of line finished per sim second.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RoadCrewSpeeds {
    pub level_by_hand: f32,
    pub level_dozer: f32,
    pub level_grader: f32,
    pub lay: f32,
    pub roll_by_hand: f32,
    pub roll_roller: f32,
    /// Lining up and tamping railway track, which needs no roller.
    pub track: f32,
}

impl RoadCrewSpeeds {
    pub const BUILT_IN: Self = Self {
        level_by_hand: 2.0,
        level_dozer: 5.0,
        level_grader: 8.0,
        lay: 8.0,
        roll_by_hand: 1.5,
        roll_roller: 6.0,
        track: 3.0,
    };
}

impl Default for RoadCrewSpeeds {
    fn default() -> Self {
        Self::BUILT_IN
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadStage {
    Levelling,
    Rolling,
}

impl RoadStage {
    const ALL: [Self; 2] = [Self::Levelling, Self::Rolling];

    #[must_use]
    pub const fn slot(self) -> usize {
        self as usize
    }
}

impl RoadCrewSpeeds {
    /// 0 for a machine that cannot do it.
    #[must_use]
    pub fn machine(&self, stage: RoadStage, kind: MachineKind) -> f32 {
        match (stage, kind) {
            (RoadStage::Levelling, MachineKind::Grader) => self.level_grader,
            (RoadStage::Levelling, MachineKind::Dozer) => self.level_dozer,
            (RoadStage::Rolling, MachineKind::Roller) => self.roll_roller,
            _ => 0.0,
        }
    }
}

/// A line under construction, as the crews see it.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadLine {
    pub id: u32,
    pub owner: OwnerId,
    pub rail: bool,
    /// Tile units.
    pub points: Vec<Vec2>,
    /// Share of its material that has come.
    pub delivered: f32,
    /// The line that leads to it is not built yet: nobody works on it.
    pub waits: bool,
    /// `points` run from the line's last point to its first: it is built from there.
    pub backwards: bool,
}

impl RoadLine {
    #[must_use]
    pub fn length_tiles(&self) -> f32 {
        self.points.windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    /// The point a share of the way along.
    #[must_use]
    pub fn at(&self, share: f32) -> Vec2 {
        let mut left = self.length_tiles() * share.clamp(0.0, 1.0);
        for w in self.points.windows(2) {
            let len = w[0].distance(w[1]);
            if left <= len && len > 0.0 {
                return w[0].lerp(w[1], left / len);
            }
            left -= len;
        }
        self.points.last().copied().unwrap_or_default()
    }
}

/// A machine sent to a line, and the place it was sent to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoadMachine {
    pub sent: SentMachine,
    pub stand: [i32; 2],
}

/// How far along its line each stage has got (shares of its length).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoadJob {
    pub line: u32,
    pub owner: OwnerId,
    pub levelled: f32,
    pub laid: f32,
    pub rolled: f32,
    /// By [`RoadStage`].
    pub sent: [Option<RoadMachine>; 2],
    /// Off once the player takes one of its machines.
    pub auto_send: bool,
    #[serde(skip)]
    pub by_hand: [bool; 2],
    /// The line that leads to it is not built yet, so nobody works on it.
    #[serde(skip)]
    pub waits: bool,
    /// Built from the line's last point.
    #[serde(default)]
    pub backwards: bool,
    /// Length of the line when last worked on (tiles); shorter now when a second depot took its half.
    #[serde(default)]
    pub tiles: f32,
    /// Tile each stage has got to.
    #[serde(skip)]
    pub front: [[i32; 2]; 2],
    #[serde(skip)]
    pub idle_s: [f32; 2],
}

impl RoadJob {
    fn new(line: &RoadLine) -> Self {
        Self {
            line: line.id,
            owner: line.owner,
            auto_send: true,
            ..Self::default()
        }
    }

    /// What is done stays where it is on the ground when the line is cut shorter.
    fn fit_to(&mut self, tiles: f32) {
        if self.tiles > tiles && tiles > 0.0 {
            let longer = self.tiles / tiles;
            for share in [&mut self.levelled, &mut self.laid, &mut self.rolled] {
                *share = (*share * longer).min(1.0);
            }
        }
        self.tiles = tiles;
    }

    #[must_use]
    pub fn done(&self) -> bool {
        self.rolled >= 1.0 - 1e-4
    }

    /// How far a stage is, and how far it may go now.
    fn reach(&self, stage: RoadStage) -> (f32, f32) {
        match stage {
            RoadStage::Levelling => (self.levelled, 1.0),
            RoadStage::Rolling => (self.rolled, self.laid),
        }
    }

    /// The stage that needs a machine most: by hand now, with more than a little of the line to go.
    #[must_use]
    pub fn wants_machine(&self) -> Option<RoadStage> {
        RoadStage::ALL.into_iter().find(|s| {
            let k = s.slot();
            self.auto_send && self.by_hand[k] && self.sent[k].is_none() && self.reach(*s).0 < 0.7
        })
    }

    /// One line for a card.
    #[must_use]
    pub fn label(&self) -> String {
        if self.waits {
            return "waits for the road that leads to it".to_owned();
        }
        let pc = |v: f32| (v * 100.0).floor();
        let hand = |stage: RoadStage| if self.by_hand[stage.slot()] { " by hand" } else { "" };
        format!(
            "levelled {:.0}%{}, laid {:.0}%, rolled {:.0}%{}",
            pc(self.levelled),
            hand(RoadStage::Levelling),
            pc(self.laid),
            pc(self.rolled),
            hand(RoadStage::Rolling),
        )
    }
}

fn send_home(row: &mut Option<RoadMachine>, owner: OwnerId, snap: &LogisticsOrdersSnapshot, outbox: &mut Vec<LogisticsOrderCommand>) {
    if let Some(m) = row.take().filter(|m| still_ours(&m.sent, m.stand, snap)) {
        outbox.push(LogisticsOrderCommand::CallBackMachine { owner, vehicle: m.sent.id });
    }
}

impl GroundJobBook {
    /// Share of a line that is finished; 0 while no crew has started.
    #[must_use]
    pub fn road_finished(&self, line: u32) -> f32 {
        self.roads.iter().find(|j| j.line == line).map_or(0.0, |j| if j.done() { 1.0 } else { j.rolled })
    }

    /// `secs` of work on every line, and machines sent to where they are needed.
    pub fn build_roads(&mut self, lines: &[RoadLine], snap: &LogisticsOrdersSnapshot, rules: &RoadWorksRules, secs: f32) {
        let speeds = &rules.crews;
        let mut taken = self.machines_in_use();
        let Self { roads, outbox, manual_depots, .. } = self;
        roads.retain_mut(|job| {
            let open = lines.iter().any(|l| l.id == job.line);
            if !open {
                job.sent.iter_mut().for_each(|m| send_home(m, job.owner, snap, outbox));
            }
            open
        });
        for line in lines {
            let k = roads.iter().position(|j| j.line == line.id).unwrap_or_else(|| {
                roads.push(RoadJob::new(line));
                roads.len() - 1
            });
            let job = &mut roads[k];
            (job.waits, job.backwards) = (line.waits, line.backwards);
            job.fit_to(line.length_tiles());
            if line.waits {
                job.sent.iter_mut().for_each(|m| send_home(m, job.owner, snap, outbox));
                job.by_hand = [false; 2];
                continue;
            }
            let length_m = line.length_tiles() * TILE_METRES_GAMEPLAY;
            let share = secs / length_m.max(1.0);
            for stage in RoadStage::ALL {
                if stage == RoadStage::Rolling {
                    let goal = (job.laid + speeds.lay * share).min(job.levelled).min(line.delivered);
                    job.laid = job.laid.max(goal);
                }
                run_stage(job, stage, line, snap, speeds, (secs, share), outbox);
                let (now, limit) = job.reach(stage);
                let worth = limit - now > WORTH_IT || (limit >= 1.0 - 1e-4 && now < limit);
                let started = stage == RoadStage::Levelling || (!line.rail && job.laid >= ROLL_FROM);
                let k = stage.slot();
                if now >= 1.0 - 1e-4 || (!worth && job.idle_s[k] >= IDLE_HOME_S) {
                    send_home(&mut job.sent[k], job.owner, snap, outbox);
                    continue;
                }
                if job.sent[k].is_some() || !job.auto_send || !worth || !started {
                    continue;
                }
                let stand = stand_ahead(line, now);
                let distance = |m: &MachineRow| {
                    snap.site(m.home).map_or(i32::MAX, |s| IVec2::from_array(s.tile).distance_squared(IVec2::from_array(stand)))
                };
                let pick = snap
                    .machines
                    .iter()
                    .filter(|m| free_to_send(m, job.owner, &taken, manual_depots) && speeds.machine(stage, m.kind) > 0.0)
                    .min_by(|a, b| {
                        speeds
                            .machine(stage, b.kind)
                            .total_cmp(&speeds.machine(stage, a.kind))
                            .then(distance(a).cmp(&distance(b)))
                            .then(a.id.cmp(&b.id))
                    });
                if let Some(m) = pick {
                    taken.insert(m.id);
                    job.sent[k] = Some(RoadMachine { sent: SentMachine { id: m.id, seen: false, waited_s: 0.0 }, stand });
                    outbox.push(LogisticsOrderCommand::SendMachine { owner: job.owner, vehicle: m.id, tile: stand });
                }
            }
        }
    }
}

/// The road tile a machine is sent to: a little past where its stage has got to.
fn stand_ahead(line: &RoadLine, now: f32) -> [i32; 2] {
    line.at(now + HOP_TILES / line.length_tiles().max(1.0)).floor().as_ivec2().to_array()
}

/// Moves one stage on, at the speed of the machine there or by hand, and its machine after it.
fn run_stage(
    job: &mut RoadJob,
    stage: RoadStage,
    line: &RoadLine,
    snap: &LogisticsOrdersSnapshot,
    speeds: &RoadCrewSpeeds,
    (secs, share): (f32, f32),
    outbox: &mut Vec<LogisticsOrderCommand>,
) {
    let k = stage.slot();
    if job.sent[k].as_mut().is_some_and(|m| !follow_sent(&mut m.sent, m.stand, snap, secs)) {
        job.sent[k] = None;
    }
    let (now, limit) = job.reach(stage);
    let front = line.at(now);
    let ours = job.sent[k].map(|m| m.sent.id);
    let near = |m: &&MachineRow| {
        let at = match m.state {
            MachineState::OnSite => m.tile.map(|t| IVec2::from_array(t).as_vec2() + 0.5),
            // On its way to the next place along the road it goes on working.
            MachineState::Outbound if Some(m.id) == ours => m.confirmed_pose_m.map(|p| Vec2::from(p) / TILE_METRES_GAMEPLAY),
            _ => None,
        };
        at.is_some_and(|p| p.distance(front) <= REACH_TILES)
    };
    let machine = snap
        .machines
        .iter()
        .filter(|m| m.owner == job.owner && !m.held)
        .filter(near)
        .map(|m| speeds.machine(stage, m.kind))
        .fold(0.0, f32::max);
    let hand = match stage {
        RoadStage::Levelling => speeds.level_by_hand,
        RoadStage::Rolling if line.rail => speeds.track,
        RoadStage::Rolling => speeds.roll_by_hand,
    };
    let next = (now + if machine > 0.0 { machine } else { hand } * share).min(limit).max(now);
    job.by_hand[k] = next > now && machine <= 0.0 && !(line.rail && stage == RoadStage::Rolling);
    job.idle_s[k] = if next > now { 0.0 } else { job.idle_s[k] + secs };
    match stage {
        RoadStage::Levelling => job.levelled = next,
        RoadStage::Rolling => job.rolled = next,
    }
    job.front[k] = line.at(next).floor().as_ivec2().to_array();
    let Some(m) = job.sent[k].as_mut() else { return };
    let there = snap.machines.iter().any(|r| r.id == m.sent.id && r.state == MachineState::OnSite && r.tile == Some(m.stand));
    let stand = stand_ahead(line, next);
    let past = (line.at(next) - (IVec2::from_array(m.stand).as_vec2() + 0.5)).length();
    if there && stand != m.stand && past >= HOP_TILES {
        (m.stand, m.sent.seen, m.sent.waited_s) = (stand, false, 0.0);
        outbox.push(LogisticsOrderCommand::SendMachine { owner: job.owner, vehicle: m.sent.id, tile: stand });
    }
}

/// The lines that are being built: placed to order, with material to bring, not open yet.
pub fn build_roads_system(
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    works: Option<Res<CorridorWorksBook>>,
    network: Option<Res<CorridorNetwork>>,
    rules: Option<Res<RoadWorksRules>>,
    clock: Option<Res<SimStepClock>>,
    mut book: ResMut<GroundJobBook>,
) {
    let (Some(works), Some(network)) = (works, network) else { return };
    let secs = due_secs(clock.as_deref());
    if secs <= 0.0 {
        return;
    }
    let mut in_order: Vec<_> = works.works.values().collect();
    in_order.sort_by_key(|w| (w.slot.turn, w.segment_id));
    let lines: Vec<RoadLine> = in_order
        .into_iter()
        .filter(|w| !is_lot_works(w.segment_id) && !is_road_repair_works(w.segment_id) && w.has_bill())
        .filter(|w| network.awaits_works(w.segment_id))
        .filter_map(|w| {
            let seg = network.segment(w.segment_id)?;
            let mut points: Vec<Vec2> = seg.nodes.iter().map(|n| Vec2::new(n.x as f32 + 0.5, n.z as f32 + 0.5)).collect();
            if w.slot.backwards {
                points.reverse();
            }
            Some(RoadLine {
                id: seg.id,
                owner: w.owner,
                rail: seg.kind.is_rail(),
                points,
                delivered: if w.supplied() { 1.0 } else { w.delivered_ratio() },
                waits: (w.slot.waits || w.slot.held()) && !w.closed,
                backwards: w.slot.backwards,
            })
        })
        .collect();
    if lines.is_empty() && book.roads.is_empty() {
        return;
    }
    let rules = rules.map_or_else(RoadWorksRules::default, |r| *r);
    book.build_roads(&lines, &snapshot.0, &rules, secs);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: OwnerId = OwnerId(1);

    /// 640 m of road, straight along x.
    fn line(delivered: f32) -> RoadLine {
        RoadLine { id: 7, owner: ME, rail: false, points: vec![Vec2::new(10.5, 5.5), Vec2::new(50.5, 5.5)], delivered, waits: false, backwards: false }
    }

    fn machine(id: u32, kind: MachineKind, tile: Option<[i32; 2]>) -> MachineRow {
        let state = if tile.is_some() { MachineState::OnSite } else { MachineState::InYard };
        MachineRow { id: VehicleId(id), owner: ME, kind, home: SiteId(1), state, tile, confirmed_pose_m: None, held: false }
    }

    /// Runs `secs` steps of a second; machines arrive as soon as they are sent. Returns the book and
    /// the seconds until the road was done.
    fn build(line: &RoadLine, mut snap: LogisticsOrdersSnapshot, secs: u32) -> (GroundJobBook, Option<u32>, LogisticsOrdersSnapshot) {
        let mut book = GroundJobBook::default();
        for s in 0..secs {
            book.build_roads(std::slice::from_ref(line), &snap, &RoadWorksRules::default(), 1.0);
            for order in std::mem::take(&mut book.outbox) {
                match order {
                    LogisticsOrderCommand::SendMachine { vehicle, tile, .. } => {
                        let m = snap.machines.iter_mut().find(|m| m.id == vehicle).expect("known");
                        (m.state, m.tile) = (MachineState::OnSite, Some(tile));
                    }
                    LogisticsOrderCommand::CallBackMachine { vehicle, .. } => {
                        let m = snap.machines.iter_mut().find(|m| m.id == vehicle).expect("known");
                        (m.state, m.tile) = (MachineState::InYard, None);
                    }
                    other => panic!("{other:?}"),
                }
            }
            if book.roads[0].done() {
                return (book, Some(s), snap);
            }
        }
        (book, None, snap)
    }

    #[test]
    fn the_stages_follow_each_other_and_wait_for_material() {
        let (book, done, _) = build(&line(0.4), LogisticsOrdersSnapshot::default(), 1000);
        let job = &book.roads[0];
        assert_eq!((done, job.levelled), (None, 1.0));
        assert!((job.laid - 0.4).abs() < 1e-5 && (job.rolled - 0.4).abs() < 1e-5, "{job:?}");
        let (book, ..) = build(&line(1.0), LogisticsOrdersSnapshot::default(), 60);
        let job = &book.roads[0];
        assert!(job.levelled >= job.laid && job.laid >= job.rolled && job.rolled > 0.0, "{job:?}");
    }

    #[test]
    fn a_grader_and_a_roller_follow_the_road_and_are_much_faster_than_a_crew() {
        let by_hand = build(&line(1.0), LogisticsOrdersSnapshot::default(), 2000).1.expect("a crew gets there");
        let yard = LogisticsOrdersSnapshot {
            machines: vec![machine(1, MachineKind::Dozer, None), machine(2, MachineKind::Grader, None), machine(3, MachineKind::Roller, None)],
            ..Default::default()
        };
        let (_, machines, home) = build(&line(1.0), yard.clone(), 2000);
        let machines = machines.expect("done");
        assert!(machines * 3 < by_hand, "{machines} s against {by_hand} s");
        assert!(home.machines.iter().all(|m| m.tile.is_none()), "all go home: {:?}", home.machines);
        let (.., late) = build(&line(1.0), yard, machines - 10);
        assert_eq!(late.machines[0].tile, None, "the grader is the better one");
        assert!(late.machines[2].tile.is_some_and(|t| t[0] > 35), "the roller goes along: {:?}", late.machines[2]);
    }

    #[test]
    fn machines_go_home_when_material_stays_away_and_when_the_line_is_gone() {
        let yard = LogisticsOrdersSnapshot { machines: vec![machine(3, MachineKind::Roller, None)], ..Default::default() };
        let (mut book, _, mut snap) = build(&line(0.5), yard, 700);
        assert_eq!(snap.machines[0].tile, None, "nothing to roll");
        book.build_roads(&[line(1.0)], &snap, &RoadWorksRules::default(), 1.0);
        for _ in 0..40 {
            book.build_roads(&[line(1.0)], &snap, &RoadWorksRules::default(), 1.0);
        }
        let sent = book.roads[0].sent[RoadStage::Rolling.slot()].or_else(|| {
            book.outbox.iter().rev().find_map(|o| match o {
                LogisticsOrderCommand::SendMachine { vehicle, tile, .. } => {
                    Some(RoadMachine { sent: SentMachine { id: *vehicle, seen: false, waited_s: 0.0 }, stand: *tile })
                }
                _ => None,
            })
        });
        let sent = sent.expect("sent again");
        (snap.machines[0].state, snap.machines[0].tile) = (MachineState::OnSite, Some(sent.stand));
        book.roads[0].sent[1] = Some(sent);
        book.outbox.clear();
        book.build_roads(&[], &snap, &RoadWorksRules::default(), 1.0);
        assert_eq!(book.outbox, [LogisticsOrderCommand::CallBackMachine { owner: ME, vehicle: VehicleId(3) }]);
        assert!(book.roads.is_empty());
    }

    #[test]
    fn nobody_works_on_a_line_no_road_leads_to_yet() {
        let (book, ..) = build(&RoadLine { waits: true, ..line(1.0) }, LogisticsOrdersSnapshot::default(), 100);
        assert_eq!(book.roads[0].levelled, 0.0);
    }
}
