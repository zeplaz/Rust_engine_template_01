//! Fixed-step, per-island governor. The flow pass owns the state and caps actual
//! deliveries at the ramped output. Mechanical surplus changes speed, never load.
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::protection::{drawn_mw, CutLoad, GridAction, Island, PlantTrip, RelayState};
use super::{ElectricalComponent, FlowSource, PlantDefinitionRegistry, PowerPlant};
use crate::systems::sim_control::{SimControlState, SimStepClock};

#[derive(Deserialize)]
struct Tuning {
    nominal_hz: f32,
    warning_hz: f32,
    response_gain: f32,
    ceiling_hz: f32,
}

static TUNING: LazyLock<Tuning> = LazyLock::new(|| {
    ron::from_str(include_str!("frequency.ron")).expect("valid grid frequency tuning")
});

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IslandFrequency {
    pub hz: f32,
    /// Available headroom, excluding output already driving the machines.
    pub reserve_mw: f32,
    pub generation_mw: f32,
    pub stored_mw_s: f32,
}

impl Default for IslandFrequency {
    fn default() -> Self {
        Self {
            hz: TUNING.nominal_hz,
            reserve_mw: 0.0,
            generation_mw: 0.0,
            stored_mw_s: 0.0,
        }
    }
}

impl IslandFrequency {
    pub fn label(&self) -> &'static str {
        if self.hz <= 0.0 {
            "Off"
        } else if self.hz <= TUNING.warning_hz {
            "Low"
        } else if self.hz > 2.0 * TUNING.nominal_hz - TUNING.warning_hz {
            "High"
        } else {
            "Normal"
        }
    }
}

/// Persist alongside a plant's stable save identity. Entity and island IDs are runtime-only.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct GovernorState {
    #[serde(default = "nominal_hz")]
    pub hz: f32,
    pub output_mw: f32,
    #[serde(default)]
    pub relay: RelayState,
}

fn nominal_hz() -> f32 {
    TUNING.nominal_hz
}

#[derive(Clone, Copy, Default)]
struct Limits {
    stored_mw_s: f32,
    up_mw_s: f32,
    down_mw_s: f32,
}

/// One request per successful play load. An empty map explicitly resets an old save.
#[derive(Resource, Default)]
pub(crate) struct GovernorRestore(pub Option<GridRestore>);

/// Saved plants and the switched-off share of loads, by construction site.
#[derive(Default)]
pub(crate) struct GridRestore {
    pub plants: BTreeMap<u64, GovernorState>,
    pub cuts: BTreeMap<u64, f32>,
}

/// Inputs published once per frame after AdvanceSimTick. No frame delta fallback.
#[derive(Resource, Default)]
pub struct GovernorInputs {
    due: u32,
    step_s: f32,
    limits: HashMap<Entity, Limits>,
    reset: bool,
    pending: GridRestore,
    restored: HashMap<Entity, GovernorState>,
    restored_cuts: HashMap<Entity, f32>,
}

pub(crate) fn prepare_governors(
    clock: Option<Res<SimStepClock>>,
    control: Res<SimControlState>,
    registry: Res<PlantDefinitionRegistry>,
    plants: Query<(
        Entity,
        &PowerPlant,
        Option<&crate::strategic::ConstructionSite>,
    )>,
    loads: Query<(Entity, &crate::strategic::ConstructionSite), (With<ElectricalComponent>, Without<PowerPlant>)>,
    mut inputs: ResMut<GovernorInputs>,
    restore: Option<ResMut<GovernorRestore>>,
    attach: Option<Res<crate::infrastructure::PowerAttachBook>>,
) {
    let request = restore.and_then(|mut r| r.0.take());
    inputs.reset = request.is_some();
    inputs.restored.clear();
    inputs.restored_cuts.clear();
    if let Some(rows) = request {
        inputs.pending = rows;
    }
    inputs.due = clock
        .as_ref()
        .filter(|_| control.should_tick())
        .map_or(0, |c| c.due);
    inputs.step_s = clock.as_ref().map_or(0.0, |c| c.step_secs());
    inputs.limits.clear();
    let attached = |entity: Entity| {
        attach.as_ref().is_some_and(|a| a.attach.get(&entity).is_some_and(|ids| !ids.is_empty()))
    };
    if !inputs.pending.cuts.is_empty() {
        for (entity, site) in loads.iter().filter(|(e, _)| attached(*e)) {
            if let Some(cut) = inputs.pending.cuts.remove(&site.site_id) {
                inputs.restored_cuts.insert(entity, cut);
            }
        }
    }
    for (entity, plant, site) in &plants {
        // A site, its grid attachment and available output can arrive on different frames.
        if let Some(site) = site {
            let ready = inputs.pending.plants.get(&site.site_id).is_some_and(|row| {
                (plant.current_output > 0.0 || row.output_mw == 0.0) && attached(entity)
            });
            if ready {
                let row = inputs.pending.plants.remove(&site.site_id).expect("checked site");
                inputs.restored.insert(entity, row);
            }
        }
        // Legacy map plants can lack an ID. Pick a reproducible definition of the same kind.
        let Some(def) = registry.get(&plant.definition_id).or_else(|| {
            registry
                .by_id
                .values()
                .filter(|d| d.plant_type == plant.plant_type)
                .min_by_key(|d| &d.id)
        }) else {
            continue;
        };
        let model = &def.output_model;
        inputs.limits.insert(
            entity,
            Limits {
                stored_mw_s: plant.max_output.max(0.0) * model.inertia_constant_h.max(0.0),
                up_mw_s: model.ramp_up_mw_per_minute.max(0.0) / 60.0,
                down_mw_s: model.ramp_down_mw_per_minute.max(0.0) / 60.0,
            },
        );
    }
}

struct Unit<'a> {
    source: &'a mut FlowSource,
    limits: Limits,
    capacity: f32,
    output: f32,
    relay: RelayState,
}

/// The state an island is advanced from, and what the pass writes.
pub(super) struct Pass<'a> {
    pub previous: &'a HashMap<Entity, GovernorState>,
    pub next: &'a mut HashMap<Entity, GovernorState>,
    pub actions: &'a mut Vec<GridAction>,
}

impl GovernorInputs {
    /// Share of a load that is switched off as the pass begins.
    pub(super) fn cut_before(&self, load: Entity, previous: &HashMap<Entity, f32>) -> f32 {
        self.restored_cuts
            .get(&load)
            .or_else(|| previous.get(&load).filter(|_| !self.reset))
            .copied()
            .unwrap_or(0.0)
    }

    fn state_before(&self, plant: Entity, previous: &HashMap<Entity, GovernorState>) -> Option<GovernorState> {
        self.restored
            .get(&plant)
            .or_else(|| previous.get(&plant).filter(|_| !self.reset))
            .copied()
    }

    /// `loads` stand in cutting order; their cuts are updated in place.
    pub(super) fn advance(
        &self,
        island: u32,
        loads: &mut [CutLoad],
        sources: &mut [(FlowSource, u64, u32)],
        pass: Pass,
    ) -> IslandFrequency {
        let nominal = TUNING.nominal_hz;
        let mut state = IslandFrequency::default();
        let mut relay: Option<RelayState> = None;
        let mut units = Vec::new();
        let mut capacity = 0.0;
        let mut anchor = None;
        let mut weighted_error = 0.0;
        let mut weight = 0.0;
        let demand = drawn_mw(loads);
        for (source, _, _) in sources.iter_mut().filter(|(_, _, id)| *id == island) {
            let cap = source.available_mw;
            let old = self.state_before(source.entity, pass.previous);
            if !cap.is_finite() || cap <= 0.0 {
                source.available_mw = 0.0;
                let wait_s = old.map_or(0.0, |o| o.relay.wait_s - self.due as f32 * self.step_s).max(0.0);
                let relay = RelayState { wait_s, ..Default::default() };
                pass.next.insert(source.entity, GovernorState { hz: nominal, output_mw: 0.0, relay });
                continue;
            }
            let limits = self.limits.get(&source.entity).copied().unwrap_or_default();
            let waiting = old.is_some_and(|o| o.relay.wait_s > 0.0);
            // Splits inherit speed. A merge shares kinetic energy across the running units.
            if let Some(old) = old.filter(|_| !waiting) {
                weighted_error += (old.hz - *anchor.get_or_insert(old.hz)) * limits.stored_mw_s;
                weight += limits.stored_mw_s;
                relay = Some(relay.map_or(old.relay, |r| r.merge(old.relay)));
            }
            let output = match old {
                _ if waiting => 0.0,
                Some(s) => s.output_mw.clamp(0.0, cap),
                None => (demand - capacity).clamp(0.0, cap),
            };
            capacity += if waiting { 0.0 } else { cap };
            units.push(Unit { source, limits, capacity: cap, output, relay: old.map_or_else(Default::default, |o| o.relay) });
        }
        if let Some(hz) = anchor {
            state.hz = hz + if weight > 0.0 { weighted_error / weight } else { 0.0 };
        }
        let mut relay = relay.unwrap_or_default();
        if units.iter().all(|u| u.relay.wait_s > 0.0) {
            state.hz = 0.0;
        }
        for _ in 0..self.due {
            self.advance_step(island, loads, &mut units, &mut state, &mut relay, pass.actions);
        }
        capacity = 0.0;
        for u in units {
            let running = u.relay.wait_s <= 0.0;
            if running {
                capacity += u.capacity;
                state.stored_mw_s += u.limits.stored_mw_s;
                state.generation_mw += u.output;
            }
            u.source.available_mw = u.output;
            let relay = if running { relay } else { u.relay };
            pass.next.insert(u.source.entity, GovernorState { hz: state.hz, output_mw: u.output, relay });
        }
        state.reserve_mw = (capacity - state.generation_mw).max(0.0);
        state
    }

    fn advance_step(
        &self,
        island: u32,
        loads: &mut [CutLoad],
        units: &mut [Unit],
        state: &mut IslandFrequency,
        relay: &mut RelayState,
        actions: &mut Vec<GridAction>,
    ) {
        let nominal = TUNING.nominal_hz;
        let rules = &*super::protection::TUNING;
        for u in units.iter_mut().filter(|u| u.relay.wait_s > 0.0) {
            u.relay.wait_s -= self.step_s;
            if u.relay.wait_s <= 1e-3 {
                u.relay.wait_s = 0.0;
                if state.hz <= 0.0 {
                    // The first plant back starts an empty grid.
                    state.hz = nominal;
                    *relay = RelayState::default();
                }
                actions.push(GridAction::PlantBack { plant: u.source.entity });
            }
        }
        let mut now = Island { id: island, hz: state.hz, generation: 0.0, capacity: 0.0, stored_mw_s: 0.0, ramp_mw_s: 0.0 };
        for u in units.iter().filter(|u| u.relay.wait_s <= 0.0) {
            now.capacity += u.capacity;
            now.stored_mw_s += u.limits.stored_mw_s;
            now.ramp_mw_s += if u.limits.up_mw_s > 0.0 { u.limits.up_mw_s } else { f32::INFINITY };
        }
        if now.capacity <= 0.0 {
            state.hz = 0.0;
            loads.iter_mut().for_each(|l| l.cut = 1.0);
            return;
        }
        let demand = drawn_mw(loads);
        // An inverter-only island has no kinetic energy to replenish.
        let error = if now.stored_mw_s > 0.0 { (nominal - state.hz) / nominal } else { 0.0 };
        let mut target = demand * (1.0 + TUNING.response_gain * error).max(0.0);
        for u in units.iter_mut().filter(|u| u.relay.wait_s <= 0.0) {
            let request = target.min(u.capacity);
            let (rate, bypass) = if request > u.output {
                (u.limits.up_mw_s, 0.0)
            } else if state.hz > rules.bypass_hz {
                (u.limits.down_mw_s, rules.bypass_rate * u.capacity)
            } else {
                (u.limits.down_mw_s, 0.0)
            };
            // Legacy definitions with unspecified ramps retain instantaneous response. A plant
            // without any load idles: nothing is left to push against.
            let bound = if rate > 0.0 && demand > f32::EPSILON {
                rate.max(bypass) * self.step_s
            } else {
                u.capacity
            };
            u.output += (request - u.output).clamp(-bound, bound);
            // Later units can cover the part a slower unit cannot deliver this step.
            target = (target - u.output).max(0.0);
            now.generation += u.output;
        }
        state.hz = swing(state.hz, now.stored_mw_s, now.generation, demand, self.step_s);
        now.hz = state.hz;
        let off = |u: &mut Unit, actions: &mut Vec<GridAction>| {
            u.relay = RelayState { wait_s: rules.plant_wait_s, ..Default::default() };
            u.output = 0.0;
            actions.push(GridAction::PlantOff { plant: u.source.entity, hz: now.hz });
        };
        let running = units.iter_mut().filter(|u| u.relay.wait_s <= 0.0);
        match super::protection::step(relay, now, loads, self.step_s, actions) {
            PlantTrip::None => return,
            PlantTrip::All => running.for_each(|u| off(u, actions)),
            PlantTrip::Last => {
                if let Some(u) = running.filter(|u| u.output > 0.0).last() {
                    off(u, actions);
                }
            }
        }
        if units.iter().all(|u| u.relay.wait_s > 0.0) {
            state.hz = 0.0;
            loads.iter_mut().for_each(|l| l.cut = 1.0);
            actions.push(GridAction::Black { island });
        }
    }
}

/// Exact integration for constant generation and D(f) = demand * f / nominal.
/// With no rotating mass the balance is algebraic, avoiding division by zero.
fn swing(hz: f32, energy: f32, generation: f32, demand: f32, dt: f32) -> f32 {
    let nominal = TUNING.nominal_hz;
    let next = if dt <= 0.0 {
        hz
    } else if demand > f32::EPSILON {
        let equilibrium = nominal * generation / demand;
        let response = if energy > 0.0 {
            -(-demand * dt / (2.0 * energy)).exp_m1()
        } else {
            1.0
        };
        hz + (equilibrium - hz) * response
    } else {
        // Without a load the plants idle at their rated speed.
        nominal
    };
    next.clamp(0.0, TUNING.ceiling_hz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::PowerPlantType;

    fn at(hz: f32, output_mw: f32) -> GovernorState {
        GovernorState { hz, output_mw, relay: RelayState::default() }
    }

    fn loss_curve(energy: f32, batch: u32) -> Vec<GovernorState> {
        // 10 MW disappears from a 100 MW load. Remaining machine ramps 2 MW/s.
        let entity = Entity::from_bits(10);
        let limits = Limits {
            stored_mw_s: energy,
            up_mw_s: 2.0,
            down_mw_s: 1.0,
        };
        let inputs = GovernorInputs {
            due: batch,
            step_s: 0.2,
            limits: HashMap::from([(entity, limits)]),
            ..Default::default()
        };
        let mut previous = HashMap::from([(entity, at(50.0, 90.0))]);
        let mut loads = [CutLoad { entity: Entity::from_bits(99), demand: 100.0, ranked: false, cut: 0.0 }];
        let mut curve = Vec::new();
        for _ in 0..(800 / batch) {
            let mut sources = [(
                FlowSource {
                    entity,
                    kind: PowerPlantType::Gas,
                    available_mw: 150.0,
                },
                1,
                0,
            )];
            let mut next = HashMap::new();
            let pass = Pass { previous: &previous, next: &mut next, actions: &mut Vec::new() };
            let f = inputs.advance(0, &mut loads, &mut sources, pass);
            assert!((f.reserve_mw + f.generation_mw - 150.0).abs() < 1e-4);
            assert_eq!(sources[0].0.available_mw, next[&entity].output_mw);
            curve.push(next[&entity]);
            previous = next;
        }
        curve
    }

    #[test]
    fn same_loss_dips_large_grid_and_drops_small_island_at_both_speeds() {
        let large = loss_curve(2000.0, 1);
        let small = loss_curve(100.0, 1);
        let minimum = |curve: &[GovernorState]| curve.iter().map(|s| s.hz).fold(50.0_f32, f32::min);
        assert!(minimum(&large) < 50.0 && minimum(&large) > 49.5);
        assert!(minimum(&small) < 49.0);
        assert!((large.last().unwrap().hz - 50.0).abs() < 0.01);
        assert_eq!(large[0].output_mw, 90.4);
        for (energy, curve) in [(2000.0, large), (100.0, small), (0.0, loss_curve(0.0, 1))] {
            assert_eq!(
                curve.into_iter().skip(7).step_by(8).collect::<Vec<_>>(),
                loss_curve(energy, 8)
            );
        }
    }

    #[test]
    fn inactive_clock_holds_and_inverter_only_balance_stays_finite() {
        assert_eq!(swing(49.8, 0.0, 40.0, 100.0, 0.0), 49.8);
        assert_eq!(swing(50.0, 0.0, 90.0, 100.0, 0.2), 45.0);
        assert_eq!(swing(48.0, 0.0, 0.0, 0.0, 0.2), 50.0);
        let defs = PlantDefinitionRegistry::default();
        for kind in [PowerPlantType::Solar, PowerPlantType::Wind] {
            let def = defs.by_id.values().find(|d| d.plant_type == kind).unwrap();
            assert_eq!(def.output_model.inertia_constant_h, 0.0);
        }
    }

    #[test]
    fn fast_reserve_covers_a_slow_units_ramp_without_double_dispatch() {
        let slow = Entity::from_bits(11);
        let fast = Entity::from_bits(12);
        let mut inputs = GovernorInputs {
            due: 1,
            step_s: 1.0,
            ..Default::default()
        };
        let mut previous = HashMap::new();
        for (entity, rate) in [(slow, 1.0), (fast, 10.0)] {
            inputs.limits.insert(
                entity,
                Limits {
                    stored_mw_s: 100.0,
                    up_mw_s: rate,
                    down_mw_s: rate,
                },
            );
            previous.insert(
                entity,
                at(50.0, 0.0),
            );
        }
        let mut sources = [slow, fast].map(|entity| {
            (
                FlowSource {
                    entity,
                    kind: PowerPlantType::Gas,
                    available_mw: 20.0,
                },
                1,
                0,
            )
        });
        let mut next = HashMap::new();
        let mut loads = [CutLoad { entity: Entity::from_bits(99), demand: 10.0, ranked: false, cut: 0.0 }];
        let pass = Pass { previous: &previous, next: &mut next, actions: &mut Vec::new() };
        let state = inputs.advance(0, &mut loads, &mut sources, pass);
        assert_eq!(next[&slow].output_mw, 1.0);
        assert_eq!(next[&fast].output_mw, 9.0);
        assert_eq!(state.generation_mw, 10.0);
        assert_eq!(state.hz, 50.0);
    }

    /// A plant at `rating`, its inertia constant 4 s, feeding ten ranked loads and a town that
    /// together ask for `demand`. Ran at full output before the line was cut.
    fn cut_line(rating: f32, demand: f32, batch: u32, steps: u32) -> (Vec<(f32, f32)>, Vec<GridAction>) {
        let plant = Entity::from_bits(10);
        let limits = Limits { stored_mw_s: 4.0 * rating, up_mw_s: 0.02 * rating, down_mw_s: 0.02 * rating };
        let inputs = GovernorInputs { due: batch, step_s: 0.2, limits: HashMap::from([(plant, limits)]), ..Default::default() };
        let mut loads: Vec<CutLoad> = (0..10)
            .map(|i| CutLoad { entity: Entity::from_bits(20 + i), demand: 0.05 * demand, ranked: true, cut: 0.0 })
            .chain([CutLoad { entity: Entity::from_bits(40), demand: 0.5 * demand, ranked: false, cut: 0.0 }])
            .collect();
        let mut previous = HashMap::from([(plant, at(50.0, rating))]);
        let (mut rows, mut actions) = (Vec::new(), Vec::new());
        for _ in 0..steps / batch {
            let mut next = HashMap::new();
            let mut sources = [(FlowSource { entity: plant, kind: PowerPlantType::Gas, available_mw: rating }, 1, 0)];
            let pass = Pass { previous: &previous, next: &mut next, actions: &mut actions };
            let f = inputs.advance(0, &mut loads, &mut sources, pass);
            rows.push((f.hz, drawn_mw(&loads)));
            previous = next;
        }
        (rows, actions)
    }

    #[test]
    fn an_island_a_fifth_short_cuts_a_few_loads_and_one_four_fifths_short_goes_black() {
        let (rows, actions) = cut_line(80.0, 100.0, 1, 1500);
        assert!(!actions.iter().any(|a| matches!(a, GridAction::PlantOff { .. })), "{actions:?}");
        let (hz, served) = *rows.last().unwrap();
        assert!((hz - 50.0).abs() < 0.3, "{hz}");
        assert!((74.0..=80.0).contains(&served), "{served}");
        let lowest = rows.iter().map(|r| r.0).fold(50.0_f32, f32::min);
        assert!((47.5..49.0).contains(&lowest), "{lowest}");

        let (rows, actions) = cut_line(20.0, 100.0, 1, 50);
        assert!(actions.iter().any(|a| matches!(a, GridAction::Black { .. })), "{actions:?}");
        assert_eq!(*rows.last().unwrap(), (0.0, 0.0));
    }

    #[test]
    fn a_black_island_comes_back_in_steps_and_every_speed_agrees() {
        let (rows, actions) = cut_line(20.0, 100.0, 1, 2400);
        let off = actions.iter().filter(|a| matches!(a, GridAction::PlantOff { .. })).count();
        assert_eq!(off, 1, "it does not collapse again: {actions:?}");
        let (hz, served) = *rows.last().unwrap();
        assert!((hz - 50.0).abs() < 0.3 && (17.0..=20.0).contains(&served), "{hz} {served}");
        let fast = cut_line(20.0, 100.0, 8, 2400).0;
        assert_eq!(rows.into_iter().skip(7).step_by(8).collect::<Vec<_>>(), fast);
    }

    #[test]
    fn losing_a_fifth_of_the_load_does_not_throw_the_plant_off() {
        let (_, actions) = {
            let plant = Entity::from_bits(10);
            let limits = Limits { stored_mw_s: 400.0, up_mw_s: 1.0, down_mw_s: 1.0 };
            let inputs = GovernorInputs { due: 300, step_s: 0.2, limits: HashMap::from([(plant, limits)]), ..Default::default() };
            let mut loads = [CutLoad { entity: Entity::from_bits(20), demand: 80.0, ranked: false, cut: 0.0 }];
            let mut sources = [(FlowSource { entity: plant, kind: PowerPlantType::Coal, available_mw: 100.0 }, 1, 0)];
            let previous = HashMap::from([(plant, at(50.0, 100.0))]);
            let (mut next, mut actions) = (HashMap::new(), Vec::new());
            let f = inputs.advance(0, &mut loads, &mut sources, Pass { previous: &previous, next: &mut next, actions: &mut actions });
            assert!((f.hz - 50.0).abs() < 0.5, "{}", f.hz);
            (f, actions)
        };
        assert!(actions.is_empty(), "{actions:?}");
    }

    #[test]
    fn governor_save_round_trip_and_legacy_default() {
        let old: GovernorState = ron::from_str("(output_mw:12.0)").unwrap();
        assert_eq!(old.hz, 50.0);
        let state = GovernorState { hz: 49.25, ..old };
        let saved = ron::to_string(&state).unwrap();
        assert_eq!(ron::from_str::<GovernorState>(&saved).unwrap(), state);
    }
}
