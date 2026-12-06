//! Which way a river crosses a structure footprint (a dam, a weir), read from the ground rather
//! than from the map axes: a dam may stand on a river running any direction.

use bevy::prelude::IVec2;

/// Mean ground difference (m) between the two sides below which the ground cannot tell. Tiles
/// are 16 m, so even a 1:10 000 river falls ~5 cm between the two sample bands.
const SIDE_DIFF_MIN_M: f32 = 0.01;
/// Distances (tiles) beyond the footprint's faces the ground is sampled at, each side.
const SAMPLE_FROM: i32 = 6;
const SAMPLE_TO: i32 = 24;
const SAMPLE_STEP: usize = 3;

/// Unit downstream direction (tile axes) across a footprint: the footprint's long axis spans the
/// valley, the river crosses along the other axis toward the lower river bed. Each side is read
/// as its thalweg: on every sample row 6..24 tiles beyond that side's face, the LOWEST ground
/// across the span (the channel), averaged over the rows. Averaging the whole span instead let
/// the abutment hills decide: DamFlood's abutments run 64 rows downstream but only 18 upstream,
/// so the span mean called the reservoir side "downhill" and the reservoir drained. Falls back to −z when the ground cannot tell
/// (flat, or no samples) — the orientation every dam had before this was read from the ground.
#[must_use]
pub fn downstream_across(tiles: &[IVec2], ground_m: impl Fn(IVec2) -> Option<f32>) -> IVec2 {
    downstream_by_ground(tiles, ground_m).unwrap_or(IVec2::NEG_Y)
}

/// The axis a river crosses a footprint along (+x or +z): across its long span.
#[must_use]
pub fn span_normal(tiles: &[IVec2]) -> Option<IVec2> {
    let (lo, hi) = extent(tiles)?;
    Some(if hi.x - lo.x >= hi.y - lo.y { IVec2::Y } else { IVec2::X })
}

fn extent(tiles: &[IVec2]) -> Option<(IVec2, IVec2)> {
    let &first = tiles.first()?;
    Some(tiles.iter().fold((first, first), |(lo, hi), t| (lo.min(*t), hi.max(*t))))
}

/// [`downstream_across`] without the fallback: `None` when the ground cannot tell, so a caller
/// with another signal (the water already flowing there) can use it.
#[must_use]
pub fn downstream_by_ground(tiles: &[IVec2], ground_m: impl Fn(IVec2) -> Option<f32>) -> Option<IVec2> {
    let (lo, hi) = extent(tiles)?;
    let normal = span_normal(tiles)?;
    let along_x = normal == IVec2::Y;
    // Positions along the span (each once).
    let mut span: Vec<i32> = tiles.iter().map(|t| if along_x { t.x } else { t.y }).collect();
    span.sort_unstable();
    span.dedup();
    let side_thalweg = |sign: i32| {
        let face = if sign > 0 { hi } else { lo };
        let (mut sum, mut n) = (0.0_f64, 0_u32);
        for k in (SAMPLE_FROM..=SAMPLE_TO).step_by(SAMPLE_STEP) {
            let lowest = span
                .iter()
                .filter_map(|&a| {
                    let at = if along_x { IVec2::new(a, face.y) } else { IVec2::new(face.x, a) };
                    ground_m(at + normal * (sign * k))
                })
                .fold(f32::INFINITY, f32::min);
            if lowest.is_finite() {
                sum += f64::from(lowest);
                n += 1;
            }
        }
        (n > 0).then(|| (sum / f64::from(n)) as f32)
    };
    match (side_thalweg(1), side_thalweg(-1)) {
        (Some(a), Some(b)) if (a - b).abs() > SIDE_DIFF_MIN_M => Some(if a < b { normal } else { -normal }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downstream_follows_the_falling_ground_on_either_axis() {
        // A dam spanning z on an east-west river.
        let ns: Vec<IVec2> = (10..=20).flat_map(|z| (30..=32).map(move |x| IVec2::new(x, z))).collect();
        assert_eq!(downstream_across(&ns, |t| Some(100.0 + t.x as f32 * 0.5)), IVec2::NEG_X);
        assert_eq!(downstream_across(&ns, |t| Some(100.0 - t.x as f32 * 0.5)), IVec2::X);
        // A dam spanning x on a north-south river.
        let ew: Vec<IVec2> = (10..=40).flat_map(|x| (5..=7).map(move |z| IVec2::new(x, z))).collect();
        assert_eq!(downstream_across(&ew, |t| Some(100.0 - t.y as f32 * 0.5)), IVec2::Y);
        assert_eq!(downstream_across(&ew, |t| Some(100.0 + t.y as f32 * 0.5)), IVec2::NEG_Y);
    }

    #[test]
    fn flat_or_unknown_ground_keeps_the_legacy_minus_z() {
        let ew: Vec<IVec2> = (10..=40).map(|x| IVec2::new(x, 5)).collect();
        assert_eq!(downstream_across(&ew, |_| Some(50.0)), IVec2::NEG_Y);
        assert_eq!(downstream_across(&ew, |_| None), IVec2::NEG_Y);
        assert_eq!(downstream_across(&[], |_| Some(1.0)), IVec2::NEG_Y);
    }

    /// Abutment hills that reach far down one side (DamFlood) do not decide: the river bed does.
    #[test]
    fn abutment_hills_do_not_outvote_the_river_bed() {
        // Dam across x 0..=24 at z 0..=1, channel at x 10..=14 falling toward -z (0.02 m/tile).
        let dam: Vec<IVec2> = (0..2).flat_map(|z| (0..=24).map(move |x| IVec2::new(x, z))).collect();
        let ground = |t: IVec2| {
            let bed = 100.0 + 0.02 * t.y as f32;
            let off = (t.x - 12).abs();
            let mut h = if off <= 2 { bed } else { bed + 6.0 };
            // Hills at the span ends: 64 rows downstream, 18 upstream.
            let reach = if t.y < 0 { 64 } else { 18 };
            if (t.x <= 1 || t.x >= 23) && t.y.abs() < reach {
                h += 90.0;
            }
            Some(h)
        };
        assert_eq!(downstream_across(&dam, ground), IVec2::NEG_Y);
    }
}
