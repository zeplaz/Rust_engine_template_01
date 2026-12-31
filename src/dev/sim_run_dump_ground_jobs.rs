//! `ground_jobs` dump section (debug only, counts no verdicts): every job that opened a way to a
//! site trucks could not reach, also the ones that ended, and the machines the sides own.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::construction::way_in::ground_jobs::{GroundJobState, GroundJobStatus, GroundJobsFrame};
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::logistics::orders::plugin::LogisticsOrdersSnapshotRes;
use crate::systems::sim_control::SimStepClock;

/// Jobs kept (later ones are only counted).
const JOBS_KEPT: usize = 64;

/// What was seen of one job over the run.
#[derive(Clone, Debug, PartialEq)]
struct SeenJob {
    opened_step: u64,
    last_step: u64,
    /// Steps on which a hand crew / machines were working.
    hand_steps: u64,
    machine_steps: u64,
    last: GroundJobState,
}

/// Jobs by site name and the step they opened, so a second job of the same site takes a new row.
#[derive(Default)]
pub struct GroundJobLog {
    step: Option<u64>,
    jobs: BTreeMap<(String, u64), SeenJob>,
    not_kept: usize,
}

impl GroundJobLog {
    fn sample(&mut self, step: u64, frame: &GroundJobsFrame) {
        let before = self.step.replace(step).unwrap_or(step);
        let passed = step.saturating_sub(before);
        for job in &frame.jobs {
            let running = self
                .jobs
                .iter_mut()
                .find(|((name, _), seen)| *name == job.name && seen.last_step == before)
                .map(|(_, seen)| seen);
            let Some(seen) = running else {
                if self.jobs.len() < JOBS_KEPT {
                    let seen = SeenJob { opened_step: step, last_step: step, hand_steps: 0, machine_steps: 0, last: job.clone() };
                    self.jobs.insert((job.name.clone(), step), seen);
                } else {
                    self.not_kept += 1;
                }
                continue;
            };
            match job.status {
                GroundJobStatus::Working { by_hand: true } => seen.hand_steps += passed,
                GroundJobStatus::Working { by_hand: false } => seen.machine_steps += passed,
                GroundJobStatus::Waiting(_) => {}
            }
            seen.last_step = step;
            if seen.last != *job {
                seen.last = job.clone();
            }
        }
    }

    fn rows(&self) -> Vec<Value> {
        self.jobs
            .values()
            .map(|s| {
                let j = &s.last;
                let state = match j.status {
                    GroundJobStatus::Working { by_hand: true } => "working by hand",
                    GroundJobStatus::Working { by_hand: false } => "working with machines",
                    GroundJobStatus::Waiting(why) => why.label(),
                };
                json!({
                    "name": j.name,
                    "owner": j.owner.0,
                    "reason": j.reason,
                    "opened_step": s.opened_step,
                    "last_step": s.last_step,
                    "open": self.step == Some(s.last_step),
                    "state": state,
                    "progress": j.progress_01,
                    "way_tiles": j.way.len(),
                    "stand": j.stand,
                    "hand_steps": s.hand_steps,
                    "machine_steps": s.machine_steps,
                    "machines": j.machines.iter().map(|m| json!({
                        "id": m.id.0, "kind": m.kind.label(), "at_work": m.at_work,
                    })).collect::<Vec<_>>(),
                    "cut_m3": j.cut_m3,
                    "fill_m3": j.fill_m3,
                    "spoil_m3": j.spoil_m3,
                    "borrowed_m3": j.borrowed_m3,
                })
            })
            .collect()
    }
}

/// Follows the jobs over the run and writes the `ground_jobs` section.
pub fn dump_ground_jobs_section(
    arm: Res<SimDumpArm>,
    frame: Option<Res<GroundJobsFrame>>,
    orders: Option<Res<LogisticsOrdersSnapshotRes>>,
    clock: Option<Res<SimStepClock>>,
    mut log: Local<GroundJobLog>,
    mut dump: ResMut<SimRunDump>,
) {
    let (Some(frame), Some(clock)) = (frame, clock) else {
        return;
    };
    if log.step != Some(clock.steps) {
        log.sample(clock.steps, &frame);
    }
    if !arm.due {
        return;
    }
    let machines: Vec<Value> = orders
        .iter()
        .flat_map(|o| &o.0.machines)
        .map(|m| {
            json!({
                "id": m.id.0, "owner": m.owner.0, "kind": m.kind.label(), "home": m.home.0,
                "state": format!("{:?}", m.state), "tile": m.tile, "held": m.held,
            })
        })
        .collect();
    dump.put_value(
        "ground_jobs",
        json!({
            "step": clock.steps,
            "seen": log.jobs.len() + log.not_kept,
            "open": frame.jobs.len(),
            "rows": log.rows(),
            "roads": frame.roads.values().map(|r| json!({
                "line": r.line, "owner": r.owner.0, "levelled": r.levelled, "laid": r.laid, "rolled": r.rolled,
                "by_hand": r.by_hand, "waits": r.waits, "sent": r.sent.iter().flatten().map(|m| m.sent.id.0).collect::<Vec<_>>(),
            })).collect::<Vec<Value>>(),
            "machines": machines,
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::OwnerId;

    fn job(by_hand: bool) -> GroundJobsFrame {
        GroundJobsFrame {
            jobs: vec![GroundJobState {
                site: None,
                name: "Repair works 1".into(),
                owner: OwnerId::PLAYER,
                land: None,
                reason: "rubble".into(),
                way: vec![[1, 1]],
                stand: [0, 1],
                front: Some([1, 1]),
                next_work: None,
                progress_01: 0.5,
                machines: Vec::new(),
                auto_send: true,
                status: GroundJobStatus::Working { by_hand },
                cut_m3: 0.0,
                fill_m3: 0.0,
                spoil_m3: 0.0,
                borrowed_m3: 0.0,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn an_ended_job_stays_listed_and_a_second_one_gets_its_own_row() {
        let mut log = GroundJobLog::default();
        log.sample(10, &job(true));
        log.sample(15, &job(true));
        log.sample(18, &job(false));
        log.sample(20, &GroundJobsFrame::default());
        log.sample(30, &job(true));
        let rows = log.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!((&rows[0]["hand_steps"], &rows[0]["machine_steps"]), (&json!(5), &json!(3)));
        assert_eq!((&rows[0]["open"], &rows[1]["open"]), (&json!(false), &json!(true)));
        assert_eq!(rows[1]["opened_step"], 30);
    }
}
