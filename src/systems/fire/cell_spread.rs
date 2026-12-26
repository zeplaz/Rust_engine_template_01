//! Per-cell fuel, ignition admission, neighbor spread, and a fixed burned-tick hold.
//!
//! Sole callers: [`super::chunk_fire_overlay::chunk_fire_overlay_tick`] writes the overlay.
//! Deterministic: no RNG. Rain does not refill fuel.
//!
//! W2: heat deposits are **anisotropic** — continuous wind (`Vec2` m/s) and slope weight an
//! 8-neighbour stencil. Wind is not quantized to 8 headings; neighbours are only the lattice
//! deposit targets (see `plan_weather_wind_v1.md` §4a / post-W2 fidelity).
//!
//! CONC-08 (gea4v1 4.10.6–7 generalized vectorization / predication; LEGACY `simd` gea_v1_e4 p324):
//! the per-cell deposit gate is a single predicate mask ([`spread_deposit_mask`]) with select-style
//! writes, locked against the scalar early-return form by `conc08_predicated_spread_matches_scalar_on_gate_lattice`.

use bevy::math::Vec2;

use super::combustion::{fuel_ignition_gate, MIN_CELL_FUEL_FOR_SPREAD};

/// Ticks a just-depleted cell stays at residual heat.
pub const BURNED_HOLD_TICKS: u16 = 6;

/// Heat floor while [`BURNED_HOLD_TICKS`] remains. Below the neighbor-spread source gate.
pub const BURNED_RESIDUAL_HEAT: f32 = 0.05;

/// Source heat required before cardinal spread.
pub const SPREAD_HEAT_MIN: f32 = 0.08;

/// Heat added to an eligible neighbor (one cardinal step, snapshot order).
pub const NEIGHBOR_HEAT_GAIN: f32 = 0.04;

/// Fuel drawn from that neighbor. Does not refill the source.
pub const NEIGHBOR_FUEL_DRAW: f32 = 0.02;

/// Snow at or above this blocks spread and clears a burned hold.
pub const SNOW_BLOCKS_SPREAD: f32 = 0.35;

/// Cell moisture at or above this refuses a neighbor deposit (standing wet / drowned).
/// Soft slowdown below this uses [`moisture_spread_mul`].
///
/// **Production dial (not scenario-only):** DamFlood's three woodland plots (dry / moderate /
/// moist, same Forest density) are the live eye harness. After unit tests + a dam play/session,
/// retune these refs so fronts slow naturally in humid fuel — wildfires rarely run forever
/// without suppression. Scenario missiles only light the plots; this mul runs on every world.
pub const MOISTURE_BLOCKS_SPREAD: f32 = 0.68;

/// Moisture at or below this keeps full neighbor heat gain (drought / cured fine fuel).
/// Pair with DamFlood dry plot (~0.14). Raise to make "typical" stands slower.
pub const MOISTURE_DRY_REF: f32 = 0.12;

/// Chunk rain at or above this stops neighbor deposits. It does not refill fuel.
/// Legacy 0..1 intensity; prefer [`rain_mm_h_blocks_neighbor_spread`] when mm/h is available.
#[cfg(test)] // only tests use it today
pub const RAIN_BLOCKS_SPREAD: f32 = 0.85;

/// Rain rate (mm/h) that puts a fire out: at or above it nothing spreads and lit cells cool below the
/// spread threshold. Lighter rain weakens the fire in proportion ([`fire_strength_in_rain`]).
pub const RAIN_BLOCKS_SPREAD_MM_H: f32 = 5.0;

/// Downwind boost scale: `1 + K_WIND * max(0, d̂·ŵ) * |w| / 10`.
/// Tuned so head:back is strong enough for teardrop fronts (~3:1 L:B near 8 m/s with deposits).
pub const K_WIND_DOWNWIND: f32 = 1.85;
/// Upwind attenuation: multiply by `1 - U_WIND * max(0, -d̂·ŵ)` (clamped ≥ 0.05).
pub const U_WIND_UPWIND: f32 = 0.88;
/// Slope: ROS roughly doubles every this many degrees of upslope.
pub const SLOPE_DOUBLE_DEG: f32 = 10.0;
/// Cap on the upslope multiplier.
pub const SLOPE_GAIN_MAX: f32 = 4.0;
/// Cap on the downslope attenuation (still allows some downhill creep).
pub const SLOPE_GAIN_MIN: f32 = 0.25;
/// Eight lattice offsets (dx, dy) including diagonals. Wind is continuous; these are deposit targets only.
pub const NEIGHBOR8: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireCell {
    pub heat: f32,
    pub fuel: f32,
    pub burned_hold: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FuelStep {
    pub fuel: f32,
    /// Fuel crossed from spread-capable to below [`MIN_CELL_FUEL_FOR_SPREAD`].
    pub crossed_below_spread: bool,
    /// Crossed while hot enough to arm the burned window.
    pub arm_hold: bool,
}

/// Ambient spark is zero when wildland mass is under the gate or the cell cannot spread.
#[must_use]
pub fn admit_spark(wildland_mass: f32, cell_fuel: f32, raw_spark: f32) -> f32 {
    if fuel_ignition_gate(wildland_mass) <= 0.0 || cell_fuel < MIN_CELL_FUEL_FOR_SPREAD {
        0.0
    } else {
        raw_spark.max(0.0)
    }
}

/// Consume fuel with heat. `rain_intensity` is ignored — rain never refills the reservoir.
#[must_use]
pub fn step_cell_fuel(fuel: f32, heat: f32, dt: f32, rain_intensity: f32) -> FuelStep {
    if dt <= 0.0 {
        return FuelStep {
            fuel: fuel.max(0.0),
            crossed_below_spread: false,
            arm_hold: false,
        };
    }
    let _rain = rain_intensity;
    let burn = heat.max(0.0) * 0.012 * dt.max(0.0);
    let next = (fuel - burn).max(0.0);
    let crossed = fuel >= MIN_CELL_FUEL_FOR_SPREAD && next < MIN_CELL_FUEL_FOR_SPREAD;
    FuelStep {
        fuel: next,
        crossed_below_spread: crossed,
        arm_hold: crossed && heat >= SPREAD_HEAT_MIN,
    }
}

/// Extra fuel wind removes after the still-air step. Still air (`wind_speed` ≤ 0) adds none.
#[must_use]
pub fn wind_fuel_delta(heat: f32, dt: f32, wind_speed: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    heat.max(0.0) * 0.012 * dt * wind_speed.clamp(0.0, 1.0) * 0.5
}

/// Wind speeds fuel use. Still air matches [`step_cell_fuel`]. Rain still does not refill.
#[must_use]
#[cfg_attr(not(test), allow(dead_code))] // tuning helper kept for the fold/burn unit tests
pub fn fuel_step_in_wind(
    fuel: f32,
    heat: f32,
    dt: f32,
    rain_intensity: f32,
    wind_speed: f32,
) -> FuelStep {
    let still = step_cell_fuel(fuel, heat, dt, rain_intensity);
    let extra = wind_fuel_delta(heat, dt, wind_speed);
    if extra <= 0.0 {
        return still;
    }
    let next = (still.fuel - extra).max(0.0);
    let crossed = fuel >= MIN_CELL_FUEL_FOR_SPREAD && next < MIN_CELL_FUEL_FOR_SPREAD;
    FuelStep {
        fuel: next,
        crossed_below_spread: crossed,
        arm_hold: crossed && heat >= SPREAD_HEAT_MIN,
    }
}

/// Fuel consumption of one cell for a stand with its own burn character.
///
/// `rate` scales the consumption (grass burns out fast, timber slow). `floor` is fuel a ground fire
/// leaves standing: the cell does not drop below it (a crown fire passes `0.0`). Rain still does not
/// refill, and a cell already under the floor is left as it is.
#[must_use]
pub fn burn_fuel_step(
    fuel: f32,
    heat: f32,
    dt: f32,
    rain_intensity: f32,
    wind_speed: f32,
    rate: f32,
    floor: f32,
) -> FuelStep {
    let still = step_cell_fuel(fuel, heat, dt, rain_intensity);
    let extra = wind_fuel_delta(heat, dt, wind_speed);
    let burnt = (fuel - still.fuel + extra) * rate.max(0.0);
    let spared = floor.max(0.0).min(fuel);
    let next = (fuel - burnt).max(spared).max(0.0);
    let crossed = fuel >= MIN_CELL_FUEL_FOR_SPREAD && next < MIN_CELL_FUEL_FOR_SPREAD;
    FuelStep {
        fuel: next,
        crossed_below_spread: crossed,
        arm_hold: crossed && heat >= SPREAD_HEAT_MIN,
    }
}

/// One tick of the burned window. Forces residual heat and decrements. Does not restore fuel.
pub fn step_burn_hold(cell: &mut FireCell) {
    if cell.burned_hold == 0 {
        return;
    }
    cell.heat = cell.heat.max(BURNED_RESIDUAL_HEAT).min(1.0);
    cell.fuel = cell.fuel.max(0.0);
    cell.burned_hold -= 1;
}

/// Deposit heat on a fueled neighbor and draw its fuel.
/// A source that is only residual-burn (empty fuel or still inside the hold) does not spread.
/// A neighbor already inside its burned window does not accept the deposit.
#[cfg(test)]
#[must_use]
pub fn spread_onto_neighbor(src: &FireCell, dst: &mut FireCell) -> bool {
    if src.burned_hold > 0 || src.fuel < MIN_CELL_FUEL_FOR_SPREAD || src.heat < SPREAD_HEAT_MIN {
        return false;
    }
    if dst.burned_hold > 0 || dst.fuel < MIN_CELL_FUEL_FOR_SPREAD {
        return false;
    }
    spread_with_gain(src, dst, NEIGHBOR_HEAT_GAIN)
}

/// Heat deposited on a neighbor. Fog at 1.0 cuts the gain in half. Fuel draw is unchanged.
#[must_use]
pub fn scaled_neighbor_heat_gain(fog_density: f32) -> f32 {
    NEIGHBOR_HEAT_GAIN * (1.0 - fog_density.clamp(0.0, 1.0) * 0.5)
}

/// Lattice step length: 1 for cardinal, √2 for diagonal (then inverted as a gain scale).
#[inline]
#[must_use]
pub fn neighbor_step_dist(dx: i32, dy: i32) -> f32 {
    if dx != 0 && dy != 0 {
        std::f32::consts::SQRT_2
    } else {
        1.0
    }
}

/// Slope rise from source to neighbour: Δelevation / horizontal metres (positive = uphill).
#[inline]
#[must_use]
pub fn slope_rise(elev_src: f32, elev_dst: f32, step_m: f32) -> f32 {
    let horiz = step_m.max(1e-3);
    (elev_dst - elev_src) / horiz
}

/// Multiplier from slope angle: ~2× per [`SLOPE_DOUBLE_DEG`] of upslope; downhill attenuated.
#[must_use]
pub fn slope_spread_factor(rise: f32) -> f32 {
    let deg = rise.atan().to_degrees();
    let factor = 2f32.powf(deg / SLOPE_DOUBLE_DEG);
    factor.clamp(SLOPE_GAIN_MIN, SLOPE_GAIN_MAX)
}

/// Anisotropic heat gain toward neighbour offset `(dx, dy)`.
///
/// `wind_mps` is continuous map-plane wind (not an 8-way heading). `gust_mps` scales intensity
/// when above the mean speed. `slope_rise` is Δh/horizontal_m toward the neighbour.
#[must_use]
pub fn directional_heat_gain(
    base: f32,
    dx: i32,
    dy: i32,
    wind_mps: Vec2,
    gust_mps: f32,
    slope_rise: f32,
) -> f32 {
    if base <= 0.0 {
        return 0.0;
    }
    let dist = neighbor_step_dist(dx, dy);
    let dir = Vec2::new(dx as f32, dy as f32) / dist;
    let speed = wind_mps.length();
    let align = if speed > 1e-4 {
        dir.dot(wind_mps / speed)
    } else {
        0.0
    };
    let down = 1.0 + K_WIND_DOWNWIND * align.max(0.0) * (speed / 10.0);
    let up = (1.0 - U_WIND_UPWIND * (-align).max(0.0)).max(0.05);
    let gust = if speed > 1e-4 {
        (1.0 + (gust_mps.max(speed) / speed - 1.0).clamp(0.0, 1.5) * 0.35).max(1.0)
    } else {
        1.0
    };
    let slope = slope_spread_factor(slope_rise);
    base * down * up * slope * gust / dist
}

/// Deposit admission as one **predicate mask** (CONC-08 · gea4v1 4.10.7 vector predication;
/// LEGACY `simd` gea_v1_e4 p324).
///
/// Mask contract: every gate is evaluated (non-short-circuit `&`) and combined into one lane
/// mask, so a lane batch can compute all gates unconditionally and select on the result. A
/// masked-off lane must leave `dst` bit-for-bit unchanged. Gates are written as the negation of
/// the rejecting compare (`!(x < min)`), so a NaN input is **admitted** exactly as the original
/// early-return form did; do not rewrite them as `x >= min`.
#[inline]
#[must_use]
pub fn spread_deposit_mask(src: &FireCell, dst: &FireCell, heat_gain: f32) -> bool {
    !(heat_gain <= 0.0)
        & (src.burned_hold == 0)
        & !(src.fuel < MIN_CELL_FUEL_FOR_SPREAD)
        & !(src.heat < SPREAD_HEAT_MIN)
        & (dst.burned_hold == 0)
        & !(dst.fuel < MIN_CELL_FUEL_FOR_SPREAD)
        & !(dst.heat >= 1.0)
}

/// Same gates as [`spread_onto_neighbor`], with an explicit heat gain.
///
/// Predicated (CONC-08): the deposit is computed unconditionally and selected by
/// [`spread_deposit_mask`]; no early return.
#[must_use]
pub fn spread_with_gain(src: &FireCell, dst: &mut FireCell, heat_gain: f32) -> bool {
    let admit = spread_deposit_mask(src, dst, heat_gain);
    let heat = (dst.heat + heat_gain).min(1.0);
    let fuel = (dst.fuel - NEIGHBOR_FUEL_DRAW).max(0.0);
    dst.heat = if admit { heat } else { dst.heat };
    dst.fuel = if admit { fuel } else { dst.fuel };
    admit
}

/// Lightning is an extra spark only when the wildland gate and the cell fuel floor already allow it.
#[must_use]
pub fn lightning_spark(wildland_mass: f32, cell_fuel: f32, lightning_risk: f32) -> f32 {
    let risk = lightning_risk.clamp(0.0, 1.0);
    if risk <= 0.0 {
        return 0.0;
    }
    admit_spark(wildland_mass, cell_fuel, risk * 0.05)
}

/// A hold arms only when fuel just crossed down and snow is not already extinguishing the cell.
#[must_use]
pub fn should_arm_burn_hold(arm_hold: bool, snow_depth: f32) -> bool {
    arm_hold && snow_depth < SNOW_BLOCKS_SPREAD
}

/// Snow cover or a wet destination cell blocks the cardinal deposit.
#[must_use]
pub fn spread_allowed(snow_depth: f32, dest_moisture: f32) -> bool {
    snow_depth < SNOW_BLOCKS_SPREAD && dest_moisture < MOISTURE_BLOCKS_SPREAD
}

/// Soft attenuation of neighbor heat gain by destination fuel moisture (production path).
///
/// Eye bands on DamFlood SW plateau (same Forest density, one strike each):
/// - dry ~0.14 → ≈1.0 (can still run)
/// - moderate ~0.38 → ≈0.29 (should advance then starve / crawl)
/// - moist ~0.55 → ≈0.05 (should gutter without clearing the plot)
///
/// Quadratic fade: mid-moisture slows before the hard cliff at [`MOISTURE_BLOCKS_SPREAD`].
/// Change **this curve / the two refs**, not scenario RON, when adjusting realistic spread.
#[must_use]
pub fn moisture_spread_mul(dest_moisture: f32) -> f32 {
    let m = dest_moisture.clamp(0.0, 1.0);
    if m <= MOISTURE_DRY_REF {
        return 1.0;
    }
    if m >= MOISTURE_BLOCKS_SPREAD {
        return 0.0;
    }
    let t = (m - MOISTURE_DRY_REF) / (MOISTURE_BLOCKS_SPREAD - MOISTURE_DRY_REF);
    (1.0 - t).powi(2).clamp(0.0, 1.0)
}

/// Heavy rain stops neighbor spread (legacy 0..1 intensity). Light rain does not. Fuel is untouched.
#[must_use]
#[cfg(test)] // only tests use it today
pub fn rain_blocks_neighbor_spread(rain_intensity: f32) -> bool {
    rain_intensity >= RAIN_BLOCKS_SPREAD
}

/// Heavy rain in mm/h stops neighbor spread. Prefer this when the weather projection carries rates.
#[must_use]
pub fn rain_mm_h_blocks_neighbor_spread(rain_mm_h: f32) -> bool {
    rain_mm_h >= RAIN_BLOCKS_SPREAD_MM_H
}

/// Share of its dry strength a fire keeps in this rain: 1 when dry, falling evenly to 0 at
/// [`RAIN_BLOCKS_SPREAD_MM_H`].
#[must_use]
pub fn fire_strength_in_rain(rain_mm_h: f32) -> f32 {
    (1.0 - rain_mm_h / RAIN_BLOCKS_SPREAD_MM_H).clamp(0.0, 1.0)
}

/// Deterministic ignition / perimeter jitter in `[0, 1)` from cell identity and a time bucket.
#[inline]
#[must_use]
pub fn fire_cell_hash01(chunk_bits: u64, cell: u32, bucket: u64) -> f32 {
    let mut x = chunk_bits
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (cell as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ bucket.wrapping_mul(0x94D0_49BB_1331_11EB);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

#[inline]
fn fire_lattice01(ix: i32, iy: i32, salt: u32) -> f32 {
    let mut n = (ix as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u32).wrapping_mul(668_265_263))
        .wrapping_add(salt);
    n = n.wrapping_mul(0x9E37_79B9);
    n ^= n >> 16;
    (n >> 8) as f32 / (1u32 << 24) as f32
}

/// Spatial value noise in `[0, 1)` for fire-front fingering (chunk-local cell coords).
#[inline]
#[must_use]
pub fn fire_front_noise01(x: f32, y: f32, salt: u32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let n00 = fire_lattice01(x0, y0, salt);
    let n10 = fire_lattice01(x0 + 1, y0, salt);
    let n01 = fire_lattice01(x0, y0 + 1, salt);
    let n11 = fire_lattice01(x0 + 1, y0 + 1, salt);
    let a = n00 + (n10 - n00) * sx;
    let b = n01 + (n11 - n01) * sx;
    a + (b - a) * sy
}

/// Deposit gain multiplier + skip probability from destination-cell front noise.
///
/// Returns `(gain_mul, skip_p)` — higher `skip_p` on flanks/back and in low-noise pockets
/// so the perimeter fingers instead of a smooth ellipse. Caller rolls `fire_cell_hash01` vs `skip_p`.
#[must_use]
pub fn fire_front_deposit_jitter(
    chunk_bits: u64,
    grid_w: u32,
    dst_cell: u32,
    bucket: u64,
    wind_align: f32,
) -> (f32, f32) {
    let w = grid_w.max(1);
    let cx = (dst_cell % w) as f32;
    let cy = (dst_cell / w) as f32;
    let salt = (chunk_bits as u32)
        .wrapping_mul(0xA24B_AED5)
        .wrapping_add((bucket as u32).wrapping_mul(0x9E37_79B9));
    let patch = fire_front_noise01(cx * 0.22 + 0.4, cy * 0.22 + 0.15, salt);
    let fine = fire_front_noise01(cx * 0.7 + 2.1, cy * 0.7 + 1.3, salt ^ 0x51DE_F1A6);
    let n = (patch * 0.55 + fine * 0.45).clamp(0.0, 1.0);
    // Gain 0.45..1.55 — fingers push hard, pockets lag.
    let gain_mul = 0.45 + n * 1.1;
    // Skip rises on flanks/back; noise opens unburnt islands inside the front.
    let align = wind_align.clamp(-1.0, 1.0);
    let skip_p = (0.38 - align * 0.30 + (1.0 - n) * 0.28).clamp(0.06, 0.62);
    (gain_mul, skip_p)
}

/// Spark below this does not ignite a cell sitting on the fuel floor.
pub const EMBER_FLOOR_SPARK_MIN: f32 = 0.03;

/// An ember may heat a cell only while that cell still has spread fuel.
/// A weak spark does not ignite a cell that is exactly on the floor.
#[must_use]
pub fn ember_heat_deposit(cell_fuel: f32, spark: f32) -> f32 {
    if cell_fuel < MIN_CELL_FUEL_FOR_SPREAD || spark <= 0.0 {
        0.0
    } else if cell_fuel <= MIN_CELL_FUEL_FOR_SPREAD + 1e-6 && spark < EMBER_FLOOR_SPARK_MIN {
        0.0
    } else {
        spark
    }
}

/// One neighbor accepts one cardinal deposit per tick. A second neighbor does not stack.
#[must_use]
pub fn take_neighbor_deposit(
    already_taken: bool,
    src: &FireCell,
    dst: &mut FireCell,
    heat_gain: f32,
) -> bool {
    if already_taken {
        return false;
    }
    spread_with_gain(src, dst, heat_gain)
}

/// Deep snow ends the burned window and drops residual heat on an empty cell.
pub fn apply_snow_to_hold(cell: &mut FireCell, snow_depth: f32) {
    if snow_depth < SNOW_BLOCKS_SPREAD {
        return;
    }
    cell.burned_hold = 0;
    if cell.fuel < MIN_CELL_FUEL_FOR_SPREAD {
        cell.heat = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::fire::combustion::MIN_WILDLAND_FUEL_MASS;
    use crate::systems::fire::ember_physics::FIRE_TILE_METERS;
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

    /// PH-8a: neighbor spread slope / step distances are per 16 m gameplay cell.
    #[test]
    fn spread_rates_are_per_gameplay_tile_metres_cell() {
        assert!((FIRE_TILE_METERS - TILE_METRES_GAMEPLAY).abs() < 1e-6);
        let cell_m = TILE_METRES_GAMEPLAY;
        // Cardinal neighbour: one cell = 16 m horizontal.
        let step_card = cell_m * neighbor_step_dist(1, 0);
        assert!((step_card - 16.0).abs() < 1e-5);
        // Diagonal neighbour: √2 × 16 m.
        let step_diag = cell_m * neighbor_step_dist(1, 1);
        assert!((step_diag - 16.0 * std::f32::consts::SQRT_2).abs() < 1e-4);
        // Rise of 8 m over one cardinal cell → slope 0.5; factor must use that metre step.
        let rise = slope_rise(0.0, 8.0, step_card);
        assert!((rise - 0.5).abs() < 1e-5);
        let gain_flat = directional_heat_gain(NEIGHBOR_HEAT_GAIN, 1, 0, Vec2::ZERO, 0.0, 0.0);
        let gain_up = directional_heat_gain(NEIGHBOR_HEAT_GAIN, 1, 0, Vec2::ZERO, 0.0, rise);
        assert!(gain_up > gain_flat, "upslope accelerates spread on the 16 m cell");
    }

    #[test]
    fn sweep_spark_below_wildland_mass_is_zero() {
        let below = MIN_WILDLAND_FUEL_MASS - 0.01;
        assert_eq!(admit_spark(below, 0.4, 0.05), 0.0);
        assert_eq!(fuel_ignition_gate(below), 0.0);
        let above = MIN_WILDLAND_FUEL_MASS + 0.2;
        assert!(admit_spark(above, 0.4, 0.05) > 0.0);
    }

    #[test]
    fn sweep_spark_below_cell_fuel_is_zero() {
        let mass = MIN_WILDLAND_FUEL_MASS + 0.4;
        assert_eq!(
            admit_spark(mass, MIN_CELL_FUEL_FOR_SPREAD - 0.01, 0.07),
            0.0
        );
        assert!(admit_spark(mass, MIN_CELL_FUEL_FOR_SPREAD, 0.07) > 0.0);
    }

    #[test]
    fn sweep_spread_deposits_heat_and_draws_neighbor_fuel() {
        let src = FireCell {
            heat: 0.4,
            fuel: 0.3,
            burned_hold: 0,
        };
        let mut dst = FireCell {
            heat: 0.0,
            fuel: 0.2,
            burned_hold: 0,
        };
        assert!(spread_onto_neighbor(&src, &mut dst));
        assert!((dst.heat - NEIGHBOR_HEAT_GAIN).abs() < 1e-6);
        assert!((dst.fuel - (0.2 - NEIGHBOR_FUEL_DRAW)).abs() < 1e-6);
        assert!((src.fuel - 0.3).abs() < 1e-6);
    }

    #[test]
    fn sweep_burned_cell_holds_residual_for_fixed_tick_window() {
        let mut cell = FireCell {
            heat: 0.4,
            fuel: MIN_CELL_FUEL_FOR_SPREAD,
            burned_hold: 0,
        };
        let stepped = step_cell_fuel(cell.fuel, cell.heat, 10.0, 0.9);
        cell.fuel = stepped.fuel;
        assert!(stepped.arm_hold);
        assert!(cell.fuel < MIN_CELL_FUEL_FOR_SPREAD);
        cell.burned_hold = BURNED_HOLD_TICKS;
        for tick in 0..BURNED_HOLD_TICKS {
            cell.heat = 0.0;
            let fuel_before = cell.fuel;
            step_burn_hold(&mut cell);
            assert!(
                cell.heat + 1e-6 >= BURNED_RESIDUAL_HEAT,
                "tick {tick} dropped residual"
            );
            assert!((cell.fuel - fuel_before).abs() < 1e-6);
        }
        assert_eq!(cell.burned_hold, 0);
        cell.heat = 0.0;
        step_burn_hold(&mut cell);
        assert_eq!(cell.heat, 0.0);
        assert!(cell.fuel < MIN_CELL_FUEL_FOR_SPREAD);
    }

    #[test]
    fn burn_rate_sets_how_fast_a_stand_burns_and_the_floor_spares_the_crown() {
        let grass = burn_fuel_step(0.5, 0.8, 1.0, 0.0, 0.0, 2.9, 0.0);
        let timber = burn_fuel_step(0.5, 0.8, 1.0, 0.0, 0.0, 0.29, 0.0);
        assert!(grass.fuel < timber.fuel, "grass {} timber {}", grass.fuel, timber.fuel);
        let unit = burn_fuel_step(0.5, 0.8, 1.0, 0.0, 0.0, 1.0, 0.0);
        assert!((unit.fuel - fuel_step_in_wind(0.5, 0.8, 1.0, 0.0, 0.0).fuel).abs() < 1e-6);
        // Ground fire: surface burns down to the crown share and stops there.
        let mut f = 0.5;
        for _ in 0..2000 {
            f = burn_fuel_step(f, 0.4, 1.0, 0.0, 0.0, 1.0, 0.25).fuel;
        }
        assert!((f - 0.25).abs() < 1e-6, "{f}");
        // Crown fire takes the rest.
        for _ in 0..2000 {
            f = burn_fuel_step(f, 0.9, 1.0, 0.0, 0.0, 1.0, 0.0).fuel;
        }
        assert_eq!(f, 0.0);
    }

    #[test]
    fn sweep_rain_does_not_restore_consumed_fuel() {
        let dry = step_cell_fuel(0.2, 0.5, 1.0, 0.0);
        let soaked = step_cell_fuel(0.2, 0.5, 1.0, 1.0);
        assert_eq!(dry, soaked);
        assert!(soaked.fuel < 0.2);
    }

    #[test]
    fn sweep_spread_does_not_land_on_a_held_burn_cell() {
        let src = FireCell {
            heat: 0.5,
            fuel: 0.4,
            burned_hold: 0,
        };
        let mut held = FireCell {
            heat: BURNED_RESIDUAL_HEAT,
            fuel: 0.0,
            burned_hold: 3,
        };
        assert!(!spread_onto_neighbor(&src, &mut held));
        assert_eq!(held.burned_hold, 3);
        assert!((held.fuel).abs() < 1e-6);

        let mut charred_src = src;
        charred_src.fuel = 0.0;
        charred_src.burned_hold = 2;
        let mut open = FireCell {
            heat: 0.0,
            fuel: 0.3,
            burned_hold: 0,
        };
        assert!(!spread_onto_neighbor(&charred_src, &mut open));
        assert!((open.heat).abs() < 1e-6);
        assert!((open.fuel - 0.3).abs() < 1e-6);
    }

    #[test]
    fn drain_snow_blocks_neighbor_spread() {
        assert!(!spread_allowed(SNOW_BLOCKS_SPREAD, 0.1));
        assert!(spread_allowed(0.0, 0.1));
        let src = FireCell {
            heat: 0.5,
            fuel: 0.4,
            burned_hold: 0,
        };
        let mut dst = FireCell {
            heat: 0.0,
            fuel: 0.3,
            burned_hold: 0,
        };
        let before = dst;
        if spread_allowed(SNOW_BLOCKS_SPREAD, 0.1) {
            let _ = take_neighbor_deposit(false, &src, &mut dst, NEIGHBOR_HEAT_GAIN);
        }
        assert_eq!(dst, before);
    }

    #[test]
    fn drain_wet_neighbor_refuses_spread() {
        assert!(!spread_allowed(0.0, MOISTURE_BLOCKS_SPREAD));
        let src = FireCell {
            heat: 0.5,
            fuel: 0.4,
            burned_hold: 0,
        };
        let mut dst = FireCell {
            heat: 0.02,
            fuel: 0.25,
            burned_hold: 0,
        };
        let before = dst;
        if spread_allowed(0.0, MOISTURE_BLOCKS_SPREAD) {
            let _ = take_neighbor_deposit(false, &src, &mut dst, NEIGHBOR_HEAT_GAIN);
        }
        assert_eq!(dst, before);
    }

    #[test]
    fn moisture_spread_mul_ranks_dam_flood_harness_bands() {
        let dry = moisture_spread_mul(0.14);
        let moderate = moisture_spread_mul(0.38);
        let moist = moisture_spread_mul(0.55);
        assert!(dry > 0.90, "dry band should keep near-full gain, got {dry}");
        assert!(
            moderate > 0.25 && moderate < 0.45,
            "moderate band should slow without stalling, got {moderate}"
        );
        assert!(
            moist > 0.04 && moist < 0.15,
            "moist band should creep slowly, got {moist}"
        );
        assert!(dry > moderate && moderate > moist);
        assert_eq!(moisture_spread_mul(MOISTURE_BLOCKS_SPREAD), 0.0);
        assert_eq!(moisture_spread_mul(MOISTURE_DRY_REF), 1.0);
    }

    #[test]
    fn drain_snow_clears_the_burn_hold() {
        let mut cell = FireCell {
            heat: BURNED_RESIDUAL_HEAT,
            fuel: 0.0,
            burned_hold: BURNED_HOLD_TICKS,
        };
        apply_snow_to_hold(&mut cell, SNOW_BLOCKS_SPREAD);
        assert_eq!(cell.burned_hold, 0);
        assert_eq!(cell.heat, 0.0);
        let mut dry = cell;
        dry.burned_hold = 3;
        dry.heat = BURNED_RESIDUAL_HEAT;
        apply_snow_to_hold(&mut dry, 0.1);
        assert_eq!(dry.burned_hold, 3);
        assert!((dry.heat - BURNED_RESIDUAL_HEAT).abs() < 1e-6);
    }

    #[test]
    fn live_lightning_spark_respects_the_fuel_gate() {
        let mass = MIN_WILDLAND_FUEL_MASS + 0.4;
        assert_eq!(lightning_spark(mass, 0.4, 0.0), 0.0);
        assert!(lightning_spark(mass, 0.4, 1.0) > 0.0);
        assert_eq!(
            lightning_spark(MIN_WILDLAND_FUEL_MASS - 0.05, 0.4, 1.0),
            0.0
        );
        assert_eq!(
            lightning_spark(mass, MIN_CELL_FUEL_FOR_SPREAD - 0.01, 1.0),
            0.0
        );
    }

    #[test]
    fn live_fog_halves_neighbor_heat_gain() {
        let clear = scaled_neighbor_heat_gain(0.0);
        let fogged = scaled_neighbor_heat_gain(1.0);
        assert!((clear - NEIGHBOR_HEAT_GAIN).abs() < 1e-6);
        assert!((fogged - NEIGHBOR_HEAT_GAIN * 0.5).abs() < 1e-6);
        let src = FireCell {
            heat: 0.4,
            fuel: 0.3,
            burned_hold: 0,
        };
        let mut dst = FireCell {
            heat: 0.0,
            fuel: 0.2,
            burned_hold: 0,
        };
        assert!(spread_with_gain(&src, &mut dst, fogged));
        assert!((dst.heat - fogged).abs() < 1e-6);
        assert!((dst.fuel - (0.2 - NEIGHBOR_FUEL_DRAW)).abs() < 1e-6);
    }

    #[test]
    fn live_snow_does_not_arm_a_burn_hold() {
        assert!(!should_arm_burn_hold(true, SNOW_BLOCKS_SPREAD));
        assert!(should_arm_burn_hold(true, 0.0));
        assert!(!should_arm_burn_hold(false, 0.0));
    }

    #[test]
    fn push_heavy_rain_blocks_neighbor_spread() {
        assert!(!rain_blocks_neighbor_spread(0.0));
        assert!(!rain_blocks_neighbor_spread(0.4));
        assert!(rain_blocks_neighbor_spread(RAIN_BLOCKS_SPREAD));
        let src = FireCell {
            heat: 0.4,
            fuel: 0.3,
            burned_hold: 0,
        };
        let mut dst = FireCell {
            heat: 0.0,
            fuel: 0.2,
            burned_hold: 0,
        };
        let before = dst;
        if !rain_blocks_neighbor_spread(RAIN_BLOCKS_SPREAD) {
            let _ = take_neighbor_deposit(false, &src, &mut dst, NEIGHBOR_HEAT_GAIN);
        }
        assert_eq!(dst, before);
    }

    #[test]
    fn push_ember_skips_an_empty_cell() {
        assert_eq!(ember_heat_deposit(MIN_CELL_FUEL_FOR_SPREAD - 0.01, 0.2), 0.0);
        assert!((ember_heat_deposit(0.4, 0.2) - 0.2).abs() < 1e-6);
        assert_eq!(ember_heat_deposit(0.4, 0.0), 0.0);
    }

    #[test]
    fn push_second_neighbor_does_not_stack_heat() {
        let src = FireCell {
            heat: 0.5,
            fuel: 0.4,
            burned_hold: 0,
        };
        let mut dst = FireCell {
            heat: 0.1,
            fuel: 0.3,
            burned_hold: 0,
        };
        assert!(take_neighbor_deposit(false, &src, &mut dst, 0.04));
        let once = dst.heat;
        assert!(!take_neighbor_deposit(true, &src, &mut dst, 0.04));
        assert!((dst.heat - once).abs() < 1e-6);
    }

    #[test]
    fn next_wind_burns_fuel_faster_than_still_air() {
        let still = step_cell_fuel(0.4, 0.6, 1.0, 0.0);
        let calm = fuel_step_in_wind(0.4, 0.6, 1.0, 1.0, 0.0);
        let blown = fuel_step_in_wind(0.4, 0.6, 1.0, 1.0, 1.0);
        assert_eq!(calm, still);
        assert!(blown.fuel < still.fuel);
        assert!(blown.fuel <= 0.4);
    }

    #[test]
    fn next_zero_timestep_does_not_consume_fuel() {
        let held = step_cell_fuel(0.2, 0.8, 0.0, 0.4);
        assert!((held.fuel - 0.2).abs() < 1e-6);
        assert!(!held.crossed_below_spread);
        assert!(!held.arm_hold);
        let negative = step_cell_fuel(0.2, 0.8, -1.0, 0.0);
        assert!((negative.fuel - 0.2).abs() < 1e-6);
    }

    #[test]
    fn cont_saturated_neighbor_keeps_its_fuel() {
        let src = FireCell {
            heat: 0.5,
            fuel: 0.4,
            burned_hold: 0,
        };
        let mut full = FireCell {
            heat: 1.0,
            fuel: 0.3,
            burned_hold: 0,
        };
        assert!(!spread_with_gain(&src, &mut full, NEIGHBOR_HEAT_GAIN));
        assert!((full.heat - 1.0).abs() < 1e-6);
        assert!((full.fuel - 0.3).abs() < 1e-6);
    }

    #[test]
    fn cont_zero_heat_gain_does_not_draw_fuel() {
        let src = FireCell {
            heat: 0.5,
            fuel: 0.4,
            burned_hold: 0,
        };
        let mut dst = FireCell {
            heat: 0.1,
            fuel: 0.3,
            burned_hold: 0,
        };
        assert!(!spread_with_gain(&src, &mut dst, 0.0));
        assert!(!spread_with_gain(&src, &mut dst, -0.04));
        assert!((dst.heat - 0.1).abs() < 1e-6);
        assert!((dst.fuel - 0.3).abs() < 1e-6);
    }

    #[test]
    fn fold_fuel_cannot_go_negative() {
        let burned = step_cell_fuel(0.001, 80.0, 40.0, 0.0);
        assert_eq!(burned.fuel, 0.0);
        let blown = fuel_step_in_wind(-0.4, 20.0, 5.0, 1.0, 1.0);
        assert_eq!(blown.fuel, 0.0);
        let idle = step_cell_fuel(-2.0, 1.0, 0.0, 0.0);
        assert_eq!(idle.fuel, 0.0);
    }

    #[test]
    fn fold_weak_ember_at_fuel_floor_is_zero() {
        let floor = MIN_CELL_FUEL_FOR_SPREAD;
        let weak = EMBER_FLOOR_SPARK_MIN * 0.5;
        assert_eq!(ember_heat_deposit(floor, weak), 0.0);
        assert!((ember_heat_deposit(floor, EMBER_FLOOR_SPARK_MIN) - EMBER_FLOOR_SPARK_MIN).abs() < 1e-6);
        assert!((ember_heat_deposit(floor + 0.02, weak) - weak).abs() < 1e-6);
    }

    #[test]
    fn fold_still_air_wind_delta_is_fixed() {
        let still = step_cell_fuel(0.5, 0.6, 2.0, 0.2);
        let blown = fuel_step_in_wind(0.5, 0.6, 2.0, 0.2, 0.5);
        let again = fuel_step_in_wind(0.5, 0.6, 2.0, 0.2, 0.5);
        let delta = wind_fuel_delta(0.6, 2.0, 0.5);
        assert_eq!(blown, again);
        assert!((still.fuel - blown.fuel - delta).abs() < 1e-5);
        assert!(delta > 0.0);
        assert_eq!(wind_fuel_delta(0.6, 2.0, 0.0), 0.0);
        assert!(blown.fuel >= 0.0);
    }

    #[test]
    fn w2_head_outpaces_flank_and_back_at_fixed_wind() {
        let base = NEIGHBOR_HEAT_GAIN;
        let wind = Vec2::new(8.0, 0.0);
        let head = directional_heat_gain(base, 1, 0, wind, 8.0, 0.0);
        let flank = directional_heat_gain(base, 0, 1, wind, 8.0, 0.0);
        let back = directional_heat_gain(base, -1, 0, wind, 8.0, 0.0);
        let diag = directional_heat_gain(base, 1, 1, wind, 8.0, 0.0);
        assert!(head > flank * 1.5, "head {head} flank {flank}");
        assert!(flank > back, "flank {flank} back {back}");
        assert!(head > diag, "cardinal head should beat diagonal at same wind");
        assert!(diag > back);
    }

    #[test]
    fn w2_front_noise_varies_gain_across_cells() {
        let mut gains = Vec::new();
        for cell in 0..64u32 {
            let (g, skip) = fire_front_deposit_jitter(0xABCDu64, 8, cell, 10, 0.0);
            assert!((0.4..=1.6).contains(&g), "gain {g}");
            assert!((0.05..=0.65).contains(&skip), "skip {skip}");
            gains.push(g);
        }
        let min_g = gains.iter().copied().fold(f32::INFINITY, f32::min);
        let max_g = gains.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(max_g - min_g > 0.15, "front noise too flat ({min_g}..{max_g})");
    }

    #[test]
    fn w2_upslope_beats_downslope() {
        let base = NEIGHBOR_HEAT_GAIN;
        let calm = Vec2::ZERO;
        let up = directional_heat_gain(base, 0, 1, calm, 0.0, 0.2); // ~11°
        let flat = directional_heat_gain(base, 0, 1, calm, 0.0, 0.0);
        let down = directional_heat_gain(base, 0, 1, calm, 0.0, -0.2);
        assert!(up > flat * 1.5, "up {up} flat {flat}");
        assert!(flat > down, "flat {flat} down {down}");
    }

    /// Pre-CONC-08 early-return form; the predicated path must match it bit-for-bit.
    fn spread_with_gain_scalar(src: &FireCell, dst: &mut FireCell, heat_gain: f32) -> bool {
        if heat_gain <= 0.0 {
            return false;
        }
        if src.burned_hold > 0 || src.fuel < MIN_CELL_FUEL_FOR_SPREAD || src.heat < SPREAD_HEAT_MIN {
            return false;
        }
        if dst.burned_hold > 0 || dst.fuel < MIN_CELL_FUEL_FOR_SPREAD || dst.heat >= 1.0 {
            return false;
        }
        dst.heat = (dst.heat + heat_gain).min(1.0);
        dst.fuel = (dst.fuel - NEIGHBOR_FUEL_DRAW).max(0.0);
        true
    }

    fn bits(c: &FireCell) -> (u32, u32, u16) {
        (c.heat.to_bits(), c.fuel.to_bits(), c.burned_hold)
    }

    /// CONC-08 tripwire: predicated deposit == scalar early-return over a boundary lattice
    /// (both sides of every gate, NaN, negatives); masked-off lanes leave `dst` untouched.
    #[test]
    fn conc08_predicated_spread_matches_scalar_on_gate_lattice() {
        let heats = [
            f32::NAN,
            -0.5,
            0.0,
            SPREAD_HEAT_MIN - 1e-4,
            SPREAD_HEAT_MIN,
            0.5,
            0.999,
            1.0,
            1.5,
        ];
        let fuels = [
            f32::NAN,
            -0.1,
            0.0,
            MIN_CELL_FUEL_FOR_SPREAD - 1e-4,
            MIN_CELL_FUEL_FOR_SPREAD,
            NEIGHBOR_FUEL_DRAW * 0.5,
            0.4,
        ];
        let holds = [0u16, 1, BURNED_HOLD_TICKS];
        let gains = [f32::NAN, -0.04, 0.0, NEIGHBOR_HEAT_GAIN, 0.5];
        let mut admitted = 0usize;
        let mut rejected = 0usize;
        for &sh in &heats {
            for &sf in &fuels {
                for &sb in &holds {
                    for &dh in &heats {
                        for &df in &fuels {
                            for &db in &holds {
                                for &g in &gains {
                                    let src = FireCell { heat: sh, fuel: sf, burned_hold: sb };
                                    let d0 = FireCell { heat: dh, fuel: df, burned_hold: db };
                                    let (mut a, mut b) = (d0, d0);
                                    let ra = spread_with_gain(&src, &mut a, g);
                                    let rb = spread_with_gain_scalar(&src, &mut b, g);
                                    assert_eq!(ra, rb, "mask {src:?} {d0:?} g={g}");
                                    assert_eq!(bits(&a), bits(&b), "state {src:?} {d0:?} g={g}");
                                    assert_eq!(ra, spread_deposit_mask(&src, &d0, g));
                                    if ra {
                                        admitted += 1;
                                    } else {
                                        rejected += 1;
                                        assert_eq!(bits(&a), bits(&d0), "masked-off lane mutated dst");
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(admitted > 0 && rejected > 0, "lattice must cover both mask outcomes");
    }

    #[test]
    fn w2_rain_mm_h_gate() {
        assert!(!rain_mm_h_blocks_neighbor_spread(0.0));
        assert!(!rain_mm_h_blocks_neighbor_spread(4.0));
        assert!(rain_mm_h_blocks_neighbor_spread(RAIN_BLOCKS_SPREAD_MM_H));
        assert_eq!(fire_strength_in_rain(0.0), 1.0);
        assert!(fire_strength_in_rain(1.0) > fire_strength_in_rain(3.0));
        assert_eq!(fire_strength_in_rain(RAIN_BLOCKS_SPREAD_MM_H), 0.0);
        assert_eq!(fire_strength_in_rain(40.0), 0.0);
    }

    /// Burns one equal-density plot through the production overlay tick (1 s sim steps, still dry
    /// weather, flat ground) from a lit 3x3 centre, and counts the other cells that ever caught.
    fn cells_caught_in_plot(moisture: f32, steps: usize) -> (usize, usize) {
        use crate::systems::chunk_environment_persist::{
            ChunkEnvironmentDirty, ChunkEnvironmentPersistHooks,
        };
        use crate::systems::fire::{
            chunk_fire_overlay_tick, ChunkFireOverlay, ChunkSurfaceFire, FireEcologyStats,
        };
        use crate::systems::sim_control::SimStepClock;
        use crate::systems::weather::ChunkWeather;
        use crate::terrain::generation::{Chunk, ChunkCellMatrix};
        use bevy::prelude::*;

        const SIDE: usize = 17;
        let mut matrix = ChunkCellMatrix::new(UVec2::splat(SIDE as u32));
        matrix.elevation.fill(1.0);
        matrix.moisture.fill(moisture);
        let n = SIDE * SIDE;
        let seeded: Vec<bool> = (0..n)
            .map(|i| (i % SIDE).abs_diff(SIDE / 2) <= 1 && (i / SIDE).abs_diff(SIDE / 2) <= 1)
            .collect();
        let overlay = ChunkFireOverlay {
            heat: seeded.iter().map(|&s| if s { 0.8 } else { 0.0 }).collect(),
            fuel: vec![0.6; n],
            smoke: vec![0.0; n],
            toxic: vec![0.0; n],
            burn_hold: vec![0; n],
        };
        let weather = ChunkWeather {
            rain_intensity: 0.0,
            rain_mm_h: 0.0,
            fog_density: 0.0,
            snow_depth: 0.0,
            wind_speed: 0.0,
            wind_mps: Vec2::ZERO,
            gust_mps: 0.0,
            lightning_risk: 0.0,
            ..Default::default()
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(SimStepClock {
                due: 1,
                ..Default::default()
            })
            .init_resource::<ChunkEnvironmentPersistHooks>()
            .init_resource::<FireEcologyStats>()
            .add_systems(Update, chunk_fire_overlay_tick);
        let plot = app
            .world_mut()
            .spawn((
                Chunk::default(),
                matrix,
                weather,
                overlay,
                ChunkSurfaceFire::default(),
                ChunkEnvironmentDirty::default(),
            ))
            .id();

        let mut caught = vec![false; n];
        for _ in 0..steps {
            app.world_mut().resource_mut::<SimStepClock>().steps += 1;
            app.update();
            let heat = &app.world().get::<ChunkFireOverlay>(plot).expect("overlay").heat;
            for (c, &h) in caught.iter_mut().zip(heat) {
                *c |= h >= SPREAD_HEAT_MIN;
            }
        }
        let spread = caught.iter().zip(&seeded).filter(|&(&c, &s)| c && !s).count();
        let remaining = app.world().get::<ChunkFireOverlay>(plot).expect("overlay")
            .heat.iter().filter(|&&h| h >= SPREAD_HEAT_MIN).count();
        (spread, remaining)
    }

    #[test]
    fn woodland_plots_spread_when_dry_crawl_when_moderate_and_die_when_moist() {
        use crate::scenario::dam_flood::{DamValleyFixture, DAM_VALLEY_FIXTURE_REL};

        let text = std::fs::read_to_string(DAM_VALLEY_FIXTURE_REL).expect("authored dam valley");
        let fixture: DamValleyFixture = ron::from_str(&text).expect("valid dam valley");
        let moisture = |id: &str| {
            let mut plots = fixture.woodland_fire_plots.iter().filter(|p| p.id == id);
            let plot = plots.next().unwrap_or_else(|| panic!("missing {id} plot"));
            assert!(plots.next().is_none(), "duplicate {id} plot");
            plot.moisture
        };
        let (dry, _) = cells_caught_in_plot(moisture("dry"), 30);
        let (moderate, _) = cells_caught_in_plot(moisture("moderate"), 30);
        let (moist, _) = cells_caught_in_plot(moisture("moist"), 30);
        // No spread at 30 s alone cannot distinguish a dying fire from a sustained ignition.
        let (late_spread, active) = cells_caught_in_plot(moisture("moist"), 360);
        println!("New cells at 30 s: dry={dry}, moderate={moderate}, moist={moist}. Moist at 360 s: new={late_spread}, active={active}");
        assert!(dry > 200, "dry plot should run, caught {dry}");
        assert!(
            moderate > 0 && moderate < dry / 4,
            "moderate plot should advance slowly, caught {moderate} (dry {dry})"
        );
        assert_eq!(moist, 0, "moist plot should not spread");
        assert_eq!(late_spread, 0, "moist plot should not spread after the initial window");
        assert_eq!(active, 0, "the lit centre of the moist plot should die out");
    }
}
