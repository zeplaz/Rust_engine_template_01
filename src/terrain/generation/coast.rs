//! How much of a generated map is sea, and where its beaches are.

/// Largest share of the map under the sea: on a map of up to [`SMALL_TILES`] a side, and from
/// [`LARGE_TILES`] on.
const SMALL_SHARE: f32 = 0.25;
const LARGE_SHARE: f32 = 0.45;
const SMALL_TILES: f32 = 320.0;
const LARGE_TILES: f32 = 640.0;
/// A beach reaches this far inland (tiles).
const BEACH_TILES: usize = 4;

/// A small map needs its land to play on; a large one has room for a sea.
pub(super) fn max_sea_share(width: usize, height: usize) -> f32 {
    let side = ((width * height) as f32).sqrt();
    let t = ((side - SMALL_TILES) / (LARGE_TILES - SMALL_TILES)).clamp(0.0, 1.0);
    SMALL_SHARE + (LARGE_SHARE - SMALL_SHARE) * t
}

/// Raise the land until at most `max_share` of it lies at or under `water_line`. Higher ground stays
/// higher, so hills, valleys and coasts keep their shape, and the highest peak keeps its height.
pub(super) fn limit_sea(heights: &mut [f32], water_line: f32, max_share: f32) {
    let allowed = (heights.len() as f32 * max_share) as usize;
    if heights.iter().filter(|h| **h <= water_line).count() <= allowed {
        return;
    }
    let mut sorted = heights.to_vec();
    // The tile that is to become the lowest shore.
    let shore = *sorted.select_nth_unstable_by(allowed, f32::total_cmp).1;
    if shore <= 0.0 || shore >= 1.0 {
        return;
    }
    for h in heights.iter_mut() {
        *h = if *h < shore {
            *h * water_line / shore
        } else {
            // Just above the line: a tile on it counts as sea.
            (water_line + (*h - shore) * (1.0 - water_line) / (1.0 - shore)).max(water_line + 1e-5)
        };
    }
}

/// Which tiles lie within a beach's width of the sea.
pub(super) fn near_sea(heights: &[f32], w: usize, water_line: f32) -> Vec<bool> {
    let n = heights.len();
    let mut near: Vec<bool> = heights.iter().map(|h| *h <= water_line).collect();
    let mut edge: Vec<usize> = (0..n).filter(|&i| near[i]).collect();
    for _ in 0..BEACH_TILES {
        let mut next = Vec::new();
        for i in edge {
            let x = i % w;
            let sides = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                i.checked_sub(w),
                Some(i + w).filter(|&j| j < n),
            ];
            for j in sides.into_iter().flatten() {
                if !near[j] {
                    near[j] = true;
                    next.push(j);
                }
            }
        }
        edge = next;
    }
    near
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_map_keeps_most_of_its_land() {
        assert_eq!(max_sea_share(192, 192), SMALL_SHARE);
        assert_eq!(max_sea_share(320, 320), SMALL_SHARE);
        assert!(max_sea_share(512, 512) > SMALL_SHARE);
        assert_eq!(max_sea_share(1024, 1024), LARGE_SHARE);
    }

    #[test]
    fn a_flooded_map_is_raised_and_keeps_its_shape() {
        let before: Vec<f32> = (0..1000).map(|i| (i * 7 % 1000) as f32 / 1000.0 * 0.6).collect();
        let mut after = before.clone();
        limit_sea(&mut after, 0.35, 0.25);
        assert_eq!(after.iter().filter(|h| **h <= 0.35).count(), 250);
        for i in 1..1000 {
            assert_eq!(before[i] > before[i - 1], after[i] > after[i - 1], "tile {i}");
        }
        assert!(after.iter().all(|h| (0.0..=1.0).contains(h)));
    }

    #[test]
    fn a_dry_map_is_left_alone() {
        let before: Vec<f32> = (0..100).map(|i| 0.3 + i as f32 * 0.005).collect();
        let mut after = before.clone();
        limit_sea(&mut after, 0.35, 0.25);
        assert_eq!(before, after);
    }

    #[test]
    fn beaches_lie_beside_the_sea_only() {
        let mut heights = vec![0.36; 400];
        heights[0] = 0.1;
        let near = near_sea(&heights, 20, 0.35);
        assert!(near[BEACH_TILES] && !near[BEACH_TILES + 1] && !near[399]);
    }
}
