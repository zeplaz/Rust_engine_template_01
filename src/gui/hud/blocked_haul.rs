//! FEAT-11 Blocked hauls: the Logistics drawer names where hauls are blocked and suggests a
//! reroute only while the logistics predicate [`reroute_recommended`] agrees.
//!
//! A brief peak never prompts: the predicate must hold for [`BLOCKED_HOLD_S`] of sim time. The
//! prompt clears only on confirmed recovery: the predicate stays false for [`BLOCKED_CLEAR_S`]
//! *and* trucks have unloaded since it went false. Loads delivered elsewhere while the block held
//! do not count. A shutdown can empty a queue without restoring service, so easing congestion
//! alone keeps the prompt as "eased, no deliveries yet".
//!
//! The predicate is fed per road, from the road that scores worst: congestion is its volume /
//! capacity from [`RoadFlowBook`] scaled so [`VC_JAMMED`] reads 1.0, damage is its surface damage
//! from [`RoadConditionBook`]. (The strategic `congestion_proxy` is a map-wide throughput mean,
//! not road load: it read 1.0 on an idle map in the 2026-12-17 dam run.)
//!
//! Sole writer of [`BlockedHaulPrompt`]: [`track_blocked_haul_system`]. Reads published logistics
//! state only (road flow, road condition, route proofs, the order snapshot, edge directory).

use bevy::prelude::*;

use crate::economy::logistics::orders::plugin::LogisticsOrdersSnapshotRes;
use crate::economy::logistics::LogisticsDiagnostics;
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::economy::logistics::road_condition::RoadConditionBook;
use crate::economy::logistics::road_flow::RoadFlowBook;
use crate::strategic::reroute_recommended;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
use crate::systems::sim_control::SimTimeMicros;
use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId};

/// Sim seconds the predicate must hold before the tray prompts (filters brief peaks).
pub const BLOCKED_HOLD_S: f64 = 30.0;
/// Sim seconds the predicate must stay false, with deliveries resumed, before the prompt clears.
pub const BLOCKED_CLEAR_S: f64 = 60.0;
/// Volume / capacity that counts as fully jammed (congestion 1.0). At 1.0 (capacity) a road
/// reads 0.5, so congestion alone never recommends a reroute; damage has to stack on it.
pub const VC_JAMMED: f32 = 2.0;

/// Where logistics reports the haul is held up.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockedSpot {
    pub edge: u64,
    /// Plan position of the edge midpoint in metres (x, z), when the edge has geometry.
    pub at_m: Option<(f32, f32)>,
    /// `true` when a route proof stopped at this edge; `false` when it is only the most saturated.
    pub proof: bool,
}

/// One frame of published logistics state, already reduced for the tracker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockedHaulSample {
    /// `false` when no logistics runtime is published (tray reports the data as unavailable).
    pub available: bool,
    pub congestion: f32,
    pub edge_damage: f32,
    pub spot: Option<BlockedSpot>,
    /// Sum of delivered units across all orders in the snapshot.
    pub delivered_total: u64,
    pub now_s: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum BlockedHaulPhase {
    #[default]
    Clear,
    /// Predicate true since `since_s`; not long enough to prompt.
    Watching { since_s: f64 },
    /// Prompt shown; the predicate still agrees.
    Prompt { since_s: f64 },
    /// Predicate false since `since_s`; waiting for deliveries and the clear window.
    Recovering { since_s: f64 },
}

/// The tray prompt state (sole writer [`track_blocked_haul_system`]).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct BlockedHaulPrompt {
    pub phase: BlockedHaulPhase,
    pub available: bool,
    pub congestion: f32,
    pub edge_damage: f32,
    pub spot: Option<BlockedSpot>,
    /// Units unloaded since the prompt first showed.
    pub delivered_since_prompt: u64,
    /// Units unloaded since the predicate last went false; confirms recovery.
    pub delivered_since_easing: u64,
    /// Times the prompt has appeared this run (watch read for the dump).
    pub prompts_shown: u32,
    last_delivered_total: Option<u64>,
}

impl BlockedHaulPrompt {
    /// Advance one sample. Pure, so the peak / saturation / recovery cases are unit-tested.
    pub fn step(&mut self, s: &BlockedHaulSample) {
        self.available = s.available;
        self.congestion = s.congestion;
        self.edge_damage = s.edge_damage;
        // Count only increases: a shutdown that drops orders must not read as recovery.
        let gained = self
            .last_delivered_total
            .map_or(0, |prev| s.delivered_total.saturating_sub(prev));
        self.last_delivered_total = Some(s.delivered_total);

        if !s.available {
            *self = Self {
                available: false,
                prompts_shown: self.prompts_shown,
                last_delivered_total: self.last_delivered_total,
                ..Self::default()
            };
            return;
        }
        let agrees = reroute_recommended(s.congestion, s.edge_damage);
        let prompted = matches!(
            self.phase,
            BlockedHaulPhase::Prompt { .. } | BlockedHaulPhase::Recovering { .. }
        );
        let easing = matches!(self.phase, BlockedHaulPhase::Recovering { .. });
        // Once prompted, keep naming the blocked road while it eases.
        if s.spot.is_some() && (agrees || !prompted) {
            self.spot = s.spot.clone();
        }
        self.phase = match (&self.phase, agrees) {
            (BlockedHaulPhase::Clear, true) => BlockedHaulPhase::Watching { since_s: s.now_s },
            (BlockedHaulPhase::Clear, false) => BlockedHaulPhase::Clear,
            (BlockedHaulPhase::Watching { since_s }, true) => {
                if s.now_s - since_s >= BLOCKED_HOLD_S {
                    self.delivered_since_prompt = 0;
                    self.prompts_shown += 1;
                    BlockedHaulPhase::Prompt { since_s: s.now_s }
                } else {
                    BlockedHaulPhase::Watching { since_s: *since_s }
                }
            }
            (BlockedHaulPhase::Watching { .. }, false) => BlockedHaulPhase::Clear,
            (BlockedHaulPhase::Prompt { since_s }, true) => BlockedHaulPhase::Prompt { since_s: *since_s },
            (BlockedHaulPhase::Prompt { .. }, false) => BlockedHaulPhase::Recovering { since_s: s.now_s },
            (BlockedHaulPhase::Recovering { .. }, true) => {
                self.prompts_shown += 1;
                BlockedHaulPhase::Prompt { since_s: s.now_s }
            }
            (BlockedHaulPhase::Recovering { since_s }, false) => {
                let resumed = self.delivered_since_easing + gained > 0;
                if resumed && s.now_s - since_s >= BLOCKED_CLEAR_S {
                    BlockedHaulPhase::Clear
                } else {
                    BlockedHaulPhase::Recovering { since_s: *since_s }
                }
            }
        };
        match self.phase {
            BlockedHaulPhase::Prompt { .. } | BlockedHaulPhase::Recovering { .. } => {
                self.delivered_since_prompt += gained;
            }
            BlockedHaulPhase::Clear => {
                self.delivered_since_prompt = 0;
                self.spot = None;
            }
            BlockedHaulPhase::Watching { .. } => {}
        }
        self.delivered_since_easing = match self.phase {
            BlockedHaulPhase::Recovering { .. } if easing => self.delivered_since_easing + gained,
            _ => 0,
        };
    }
}

fn spot_label(spot: Option<&BlockedSpot>) -> String {
    match spot {
        Some(BlockedSpot { edge, at_m: Some((x, z)), proof }) => format!(
            "{} road {edge} at {x:.0} m, {z:.0} m",
            if *proof { "held at" } else { "worst" }
        ),
        Some(BlockedSpot { edge, at_m: None, proof }) => {
            format!("{} road {edge} (no position)", if *proof { "held at" } else { "worst" })
        }
        None => "location not reported".into(),
    }
}

/// Logistics notice for the current phase; `None` while clear or only watching.
#[must_use]
pub fn format_blocked_haul_line(p: &BlockedHaulPrompt) -> Option<String> {
    if !p.available {
        return Some("hauls · logistics data unavailable".into());
    }
    match p.phase {
        BlockedHaulPhase::Prompt { .. } => Some(format!(
            "Hauls blocked · {} · reroute recommended",
            spot_label(p.spot.as_ref())
        )),
        BlockedHaulPhase::Recovering { .. } if p.delivered_since_easing == 0 => Some(format!(
            "hauls easing · {} · no deliveries yet",
            spot_label(p.spot.as_ref())
        )),
        BlockedHaulPhase::Recovering { .. } => Some(format!(
            "hauls recovering · {} units delivered since it eased",
            p.delivered_since_easing
        )),
        BlockedHaulPhase::Clear | BlockedHaulPhase::Watching { .. } => None,
    }
}

/// Predicate inputs of one road: `(congestion 0..1, damage 0..1)`.
fn road_inputs(flow: &RoadFlowBook, condition: Option<&RoadConditionBook>, id: u64) -> (f32, f32) {
    let id = TransportEdgeId(id);
    (
        flow.by_edge.get(&id).map_or(0.0, |f| (f.vc() / VC_JAMMED).clamp(0.0, 1.0)),
        condition.map_or(0.0, |c| c.damage(id).clamp(0.0, 1.0)),
    )
}

/// The road that scores worst on the predicate inputs: `(edge, congestion 0..1, damage 0..1)`.
#[must_use]
pub fn worst_road(flow: &RoadFlowBook, condition: Option<&RoadConditionBook>) -> Option<(u64, f32, f32)> {
    let mut ids: Vec<u64> = flow.by_edge.keys().map(|e| e.0).collect();
    if let Some(c) = condition {
        ids.extend(c.by_edge.iter().filter(|(_, r)| r.damage > 0.0).map(|(id, _)| *id));
    }
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .map(|id| {
            let (c, d) = road_inputs(flow, condition, id);
            (id, c, d)
        })
        .filter(|(_, c, d)| c + d > 0.0)
        // Highest combined score; lowest edge id on ties so the pick is stable.
        .max_by(|a, b| (a.1 + a.2).total_cmp(&(b.1 + b.2)).then(b.0.cmp(&a.0)))
}

fn parse_tile(key: &str) -> Option<(f32, f32)> {
    let (x, z) = key.strip_prefix('t')?.split_once('_')?;
    Some((x.parse().ok()?, z.parse().ok()?))
}

/// Plan position of the edge midpoint in metres (x, z), from its end tiles.
fn edge_midpoint_m(dir: &TransportEdgeDirectory, edge: u64) -> Option<(f32, f32)> {
    let meta = dir.by_edge.get(&TransportEdgeId(edge))?;
    let (a, b) = (parse_tile(&meta.head_key)?, parse_tile(&meta.tail_key)?);
    Some(((a.0 + b.0) * 0.5 * TILE_METRES_GAMEPLAY, (a.1 + b.1) * 0.5 * TILE_METRES_GAMEPLAY))
}

/// Blocking location: the newest route proof stopped at an edge the predicate also agrees on,
/// else the worst road. The prompt never advises a reroute around a road that does not qualify.
fn blocked_spot(
    diag: Option<&LogisticsDiagnostics>,
    qualifies: impl Fn(u64) -> bool,
    worst: Option<u64>,
    dir: Option<&TransportEdgeDirectory>,
) -> Option<BlockedSpot> {
    let (edge, proof) = diag
        .and_then(|d| {
            let mut stopped = d.proofs.iter().rev().filter_map(|p| p.blocked_at);
            stopped.find(|e| qualifies(e.0)).map(|e| (e.0, true))
        })
        .or(worst.map(|e| (e, false)))?;
    Some(BlockedSpot { edge, at_m: dir.and_then(|d| edge_midpoint_m(d, edge)), proof })
}

pub fn track_blocked_haul_system(
    flow: Option<Res<RoadFlowBook>>,
    condition: Option<Res<RoadConditionBook>>,
    diagnostics: Option<Res<LogisticsDiagnostics>>,
    orders: Option<Res<LogisticsOrdersSnapshotRes>>,
    directory: Option<Res<TransportEdgeDirectory>>,
    time: Option<Res<SimTimeMicros>>,
    mut prompt: ResMut<BlockedHaulPrompt>,
) {
    let worst = flow.as_deref().and_then(|f| worst_road(f, condition.as_deref()));
    let qualifies = |id: u64| {
        flow.as_deref().is_some_and(|f| {
            let (c, d) = road_inputs(f, condition.as_deref(), id);
            reroute_recommended(c, d)
        })
    };
    let sample = BlockedHaulSample {
        available: flow.is_some(),
        congestion: worst.map_or(0.0, |w| w.1),
        edge_damage: worst.map_or(0.0, |w| w.2),
        spot: blocked_spot(diagnostics.as_deref(), qualifies, worst.map(|w| w.0), directory.as_deref()),
        delivered_total: orders
            .as_deref()
            .map_or(0, |o| o.0.orders.iter().map(|r| u64::from(r.delivered)).sum()),
        now_s: time.as_deref().map_or(0.0, |t| t.0 as f64 / 1_000_000.0),
    };
    prompt.step(&sample);
}

pub struct BlockedHaulPlugin;

impl Plugin for BlockedHaulPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BlockedHaulPrompt>().add_systems(
            Update,
            track_blocked_haul_system.run_if(in_simulation_or_editor),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(now_s: f64, congestion: f32, damage: f32, delivered_total: u64) -> BlockedHaulSample {
        BlockedHaulSample {
            available: true,
            congestion,
            edge_damage: damage,
            spot: Some(BlockedSpot { edge: 7, at_m: Some((120.0, 340.0)), proof: true }),
            delivered_total,
            now_s,
        }
    }

    fn run(samples: &[BlockedHaulSample]) -> BlockedHaulPrompt {
        let mut p = BlockedHaulPrompt::default();
        for s in samples {
            p.step(s);
        }
        p
    }

    #[test]
    fn brief_peak_never_prompts() {
        let p = run(&[at(0.0, 0.7, 0.6, 10), at(20.0, 0.7, 0.6, 10), at(25.0, 0.2, 0.1, 10)]);
        assert_eq!(p.phase, BlockedHaulPhase::Clear);
        assert_eq!(format_blocked_haul_line(&p), None);
    }

    #[test]
    fn persistent_saturation_prompts_with_the_location() {
        let p = run(&[at(0.0, 0.7, 0.6, 10), at(31.0, 0.7, 0.6, 10)]);
        assert!(matches!(p.phase, BlockedHaulPhase::Prompt { .. }));
        let line = format_blocked_haul_line(&p).unwrap();
        assert!(line.contains("held at road 7 at 120 m, 340 m"), "{line}");
        assert!(line.contains("reroute recommended"));
    }

    #[test]
    fn prompt_only_when_the_predicate_agrees() {
        // Congestion alone (0.9 + 0.0) does not exceed 1.0, so no prompt however long it lasts.
        let p = run(&[at(0.0, 0.9, 0.0, 0), at(600.0, 0.9, 0.0, 0)]);
        assert_eq!(p.phase, BlockedHaulPhase::Clear);
    }

    #[test]
    fn shutdown_that_empties_the_queue_is_not_recovery() {
        // Orders cancelled: congestion drops and the delivered total falls, but nothing unloads.
        let p = run(&[
            at(0.0, 0.7, 0.6, 40),
            at(31.0, 0.7, 0.6, 40),
            at(40.0, 0.1, 0.1, 0),
            at(200.0, 0.1, 0.1, 0),
        ]);
        assert!(matches!(p.phase, BlockedHaulPhase::Recovering { .. }));
        assert!(format_blocked_haul_line(&p).unwrap().contains("no deliveries yet"));
    }

    #[test]
    fn confirmed_recovery_clears_after_the_window() {
        let base = [at(0.0, 0.7, 0.6, 40), at(31.0, 0.7, 0.6, 40), at(40.0, 0.1, 0.1, 40)];
        let mut p = run(&base);
        p.step(&at(70.0, 0.1, 0.1, 46));
        assert!(matches!(p.phase, BlockedHaulPhase::Recovering { .. }), "window not over yet");
        assert!(format_blocked_haul_line(&p).unwrap().contains("6 units delivered"));
        p.step(&at(101.0, 0.1, 0.1, 50));
        assert_eq!(p.phase, BlockedHaulPhase::Clear);
        assert_eq!(p.spot, None);
    }

    #[test]
    fn loads_delivered_during_the_block_do_not_confirm_recovery() {
        let mut p = run(&[at(0.0, 0.7, 0.6, 0), at(31.0, 0.7, 0.6, 0), at(35.0, 0.7, 0.6, 30)]);
        p.step(&at(40.0, 0.1, 0.1, 30));
        p.step(&at(200.0, 0.1, 0.1, 30));
        assert!(matches!(p.phase, BlockedHaulPhase::Recovering { .. }));
        assert!(format_blocked_haul_line(&p).unwrap().contains("no deliveries yet"));
    }

    #[test]
    fn easing_keeps_naming_the_blocked_road() {
        let mut p = run(&[at(0.0, 0.7, 0.6, 0), at(31.0, 0.7, 0.6, 0)]);
        let mut eased = at(40.0, 0.4, 0.0, 0);
        eased.spot = Some(BlockedSpot { edge: 9, at_m: None, proof: false });
        p.step(&eased);
        assert_eq!(p.spot.as_ref().map(|s| s.edge), Some(7));
    }

    #[test]
    fn a_stopped_route_names_the_road_only_when_the_predicate_agrees_there() {
        let mut diag = LogisticsDiagnostics::default();
        diag.proofs.push(crate::economy::logistics::types::RouteProof {
            blocked_at: Some(TransportEdgeId(4)),
            ..Default::default()
        });
        let other = blocked_spot(Some(&diag), |_| false, Some(8), None).unwrap();
        assert_eq!((other.edge, other.proof), (8, false));
        let same = blocked_spot(Some(&diag), |id| id == 4, Some(8), None).unwrap();
        assert_eq!((same.edge, same.proof), (4, true));
    }

    #[test]
    fn relapse_during_recovery_prompts_again() {
        let p = run(&[
            at(0.0, 0.7, 0.6, 0),
            at(31.0, 0.7, 0.6, 0),
            at(40.0, 0.1, 0.1, 0),
            at(50.0, 0.8, 0.5, 0),
        ]);
        assert!(matches!(p.phase, BlockedHaulPhase::Prompt { .. }));
    }

    #[test]
    fn missing_road_flow_reports_unavailable() {
        let p = run(&[BlockedHaulSample::default()]);
        assert_eq!(format_blocked_haul_line(&p).as_deref(), Some("hauls · logistics data unavailable"));
    }

    fn flow_with(edges: &[(u64, f32, f32)]) -> RoadFlowBook {
        let mut flow = RoadFlowBook::default();
        for &(id, veh_h, cap) in edges {
            flow.by_edge.insert(
                TransportEdgeId(id),
                crate::economy::logistics::road_flow::EdgeFlow { veh_h, cap_veh_h: cap },
            );
        }
        flow
    }

    #[test]
    fn worst_road_scales_load_so_a_jam_alone_never_recommends() {
        // 9.6x capacity (the 2026-12-17 dam run) reads fully jammed but undamaged.
        let flow = flow_with(&[(3, 960.0, 100.0), (4, 50.0, 100.0)]);
        let (edge, c, d) = worst_road(&flow, None).unwrap();
        assert_eq!((edge, c, d), (3, 1.0, 0.0));
        assert!(!reroute_recommended(c, d));
        // At capacity a road reads half jammed.
        let (_, c, _) = worst_road(&flow_with(&[(5, 100.0, 100.0)]), None).unwrap();
        assert!((c - 0.5).abs() < 1e-6);
    }

    #[test]
    fn damage_on_a_busy_road_tips_the_predicate() {
        let flow = flow_with(&[(3, 300.0, 100.0), (8, 120.0, 100.0)]);
        let mut cond = RoadConditionBook::default();
        cond.by_edge.insert(
            8,
            crate::economy::logistics::road_condition::RoadCondition { damage: 0.6, ..Default::default() },
        );
        // Edge 8: 0.6 + 0.6 beats edge 3: 1.0 + 0.0.
        let (edge, c, d) = worst_road(&flow, Some(&cond)).unwrap();
        assert_eq!(edge, 8);
        assert!(reroute_recommended(c, d));
    }

    #[test]
    fn spot_position_comes_from_the_edge_end_tiles() {
        let mut dir = TransportEdgeDirectory::default();
        dir.by_edge.insert(
            TransportEdgeId(8),
            crate::systems::transport::TransportEdgeMeta {
                head_key: "t10_20".into(),
                tail_key: "t14_20".into(),
                ..Default::default()
            },
        );
        let spot = blocked_spot(None, |_| false, Some(8), Some(&dir)).unwrap();
        let (x, z) = spot.at_m.unwrap();
        assert!((x - 12.0 * TILE_METRES_GAMEPLAY).abs() < 1e-3 && (z - 20.0 * TILE_METRES_GAMEPLAY).abs() < 1e-3);
        assert!(!spot.proof);
    }


}
