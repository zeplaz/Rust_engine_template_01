//! Fixed-step, per-island governor. The flow pass owns the state and caps actual
//! deliveries at the ramped output. Mechanical surplus changes speed, never load.
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::{FlowSource, PlantDefinitionRegistry, PowerPlant};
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
pub(crate) struct GovernorRestore(pub Option<BTreeMap<u64, GovernorState>>);

/// Inputs published once per frame after AdvanceSimTick. No frame delta fallback.
#[derive(Resource, Default)]
pub struct GovernorInputs {
    due: u32,
    step_s: f32,
    limits: HashMap<Entity, Limits>,
    reset: bool,
    pending: BTreeMap<u64, GovernorState>,
    restored: HashMap<Entity, GovernorState>,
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
    mut inputs: ResMut<GovernorInputs>,
    restore: Option<ResMut<GovernorRestore>>,
    attach: Option<Res<crate::infrastructure::PowerAttachBook>>,
) {
    let request = restore.and_then(|mut r| r.0.take());
    inputs.reset = request.is_some();
    inputs.restored.clear();
    if let Some(rows) = request {
        inputs.pending = rows;
    }
    inputs.due = clock
        .as_ref()
        .filter(|_| control.should_tick())
        .map_or(0, |c| c.due);
    inputs.step_s = clock.as_ref().map_or(0.0, |c| c.step_secs());
    inputs.limits.clear();
    for (entity, plant, site) in &plants {
        // A site, its grid attachment and available output can arrive on different frames.
        if let Some(site) = site {
            let ready = inputs.pending.get(&site.site_id).is_some_and(|row| {
                (plant.current_output > 0.0 || row.output_mw == 0.0)
                    && attach
                        .as_ref()
                        .is_some_and(|a| a.attach.get(&entity).is_some_and(|ids| !ids.is_empty()))
            });
            if ready {
                let row = inputs.pending.remove(&site.site_id).expect("checked site");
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
    output: f32,
}

impl GovernorInputs {
    pub(super) fn advance(
        &self,
        island: u32,
        demand: f32,
        sources: &mut [(FlowSource, u64, u32)],
        previous: &HashMap<Entity, GovernorState>,
        next: &mut HashMap<Entity, GovernorState>,
    ) -> IslandFrequency {
        let nominal = TUNING.nominal_hz;
        let mut state = IslandFrequency::default();
        let mut units = Vec::new();
        let mut capacity = 0.0;
        let mut anchor = None;
        let mut weighted_error = 0.0;
        let mut weight = 0.0;
        for (source, _, id) in sources {
            if *id != island {
                continue;
            }
            let cap = source.available_mw;
            if !cap.is_finite() || cap <= 0.0 {
                source.available_mw = 0.0;
                next.insert(
                    source.entity,
                    GovernorState {
                        hz: nominal,
                        output_mw: 0.0,
                    },
                );
                continue;
            }
            let limits = self.limits.get(&source.entity).copied().unwrap_or_default();
            let old = self.restored.get(&source.entity).or_else(|| {
                if self.reset {
                    None
                } else {
                    previous.get(&source.entity)
                }
            });
            // Splits inherit speed. A merge shares kinetic energy across the running units.
            if let Some(old) = old {
                weighted_error += (old.hz - *anchor.get_or_insert(old.hz)) * limits.stored_mw_s;
                weight += limits.stored_mw_s;
            }
            let output = old.map_or_else(
                || (demand - capacity).clamp(0.0, cap),
                |s| s.output_mw.clamp(0.0, cap),
            );
            capacity += cap;
            state.stored_mw_s += limits.stored_mw_s;
            units.push(Unit {
                source,
                limits,
                output,
            });
        }
        if units.is_empty() {
            state.hz = 0.0;
            return state;
        }
        if let Some(hz) = anchor {
            state.hz = hz
                + if weight > 0.0 {
                    weighted_error / weight
                } else {
                    0.0
                };
        }
        for _ in 0..self.due {
            // An inverter-only island has no kinetic energy to replenish.
            let error = if state.stored_mw_s > 0.0 {
                (nominal - state.hz) / nominal
            } else {
                0.0
            };
            let mut target = demand * (1.0 + TUNING.response_gain * error).max(0.0);
            let mut generated = 0.0;
            for u in &mut units {
                let request = target.min(u.source.available_mw);
                let rate = if request > u.output {
                    u.limits.up_mw_s
                } else {
                    u.limits.down_mw_s
                };
                // Legacy definitions with unspecified ramps retain instantaneous response.
                let bound = if rate > 0.0 {
                    rate * self.step_s
                } else {
                    u.source.available_mw
                };
                u.output += (request - u.output).clamp(-bound, bound);
                // Later units can cover the part a slower unit cannot deliver this step.
                target = (target - u.output).max(0.0);
                generated += u.output;
            }
            state.hz = swing(state.hz, state.stored_mw_s, generated, demand, self.step_s);
        }
        for u in units {
            state.generation_mw += u.output;
            u.source.available_mw = u.output;
            next.insert(
                u.source.entity,
                GovernorState {
                    hz: state.hz,
                    output_mw: u.output,
                },
            );
        }
        state.reserve_mw = (capacity - state.generation_mw).max(0.0);
        state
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
    } else if energy > 0.0 {
        hz + nominal * generation * dt / (2.0 * energy)
    } else {
        nominal
    };
    next.clamp(0.0, TUNING.ceiling_hz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::PowerPlantType;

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
        let mut previous = HashMap::from([(
            entity,
            GovernorState {
                hz: 50.0,
                output_mw: 90.0,
            },
        )]);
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
            let f = inputs.advance(0, 100.0, &mut sources, &previous, &mut next);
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
                GovernorState {
                    hz: 50.0,
                    output_mw: 0.0,
                },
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
        let state = inputs.advance(0, 10.0, &mut sources, &previous, &mut next);
        assert_eq!(next[&slow].output_mw, 1.0);
        assert_eq!(next[&fast].output_mw, 9.0);
        assert_eq!(state.generation_mw, 10.0);
        assert_eq!(state.hz, 50.0);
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
