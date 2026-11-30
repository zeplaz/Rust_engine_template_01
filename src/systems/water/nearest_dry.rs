//! Nearest dry-tile helpers — spawning, AI, and placement share these.

use bevy::math::IVec2;

use crate::terrain::generation::water_class::{WaterClass, WorldWaterGrid};

use super::static_depth::WorldStaticWaterDepth;

/// Nearest dry tile: prefer static depth thresholds; fall back to look class.
#[must_use]
pub fn nearest_dry_tile(grid: &WorldWaterGrid, origin: IVec2, max_r: i32) -> IVec2 {
    nearest_dry_tile_depth(grid, None, origin, max_r)
}

#[must_use]
pub fn nearest_dry_tile_depth(
    grid: &WorldWaterGrid,
    static_depth: Option<&WorldStaticWaterDepth>,
    origin: IVec2,
    max_r: i32,
) -> IVec2 {
    let is_wet = |p: IVec2| -> bool {
        if let Some(st) = static_depth {
            if let Some(wet) = st.is_wet_world(p.x, p.y) {
                return wet;
            }
        }
        grid.class_at(p.x, p.y)
            .is_some_and(WaterClass::is_open_water)
    };
    if !is_wet(origin) {
        return origin;
    }
    for r in 1..=max_r {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                let p = IVec2::new(origin.x + dx, origin.y + dy);
                if !is_wet(p) {
                    return p;
                }
            }
        }
    }
    for dy in -max_r..=max_r {
        for dx in -max_r..=max_r {
            let p = IVec2::new(origin.x + dx, origin.y + dy);
            if !is_wet(p) {
                return p;
            }
        }
    }
    origin
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::generation::water_class::WaterClass;

    #[test]
    fn dry_origin_stays_put() {
        let grid = WorldWaterGrid {
            width: 3,
            height: 3,
            classes: vec![WaterClass::Dry; 9],
            stamp: 0,
        };
        assert_eq!(nearest_dry_tile(&grid, IVec2::new(1, 1), 2), IVec2::new(1, 1));
    }

    #[test]
    fn wet_origin_steps_to_ring() {
        let mut classes = vec![WaterClass::Dry; 9];
        classes[4] = WaterClass::River; // (1,1)
        let grid = WorldWaterGrid {
            width: 3,
            height: 3,
            classes,
            stamp: 0,
        };
        let p = nearest_dry_tile(&grid, IVec2::new(1, 1), 2);
        assert_ne!(p, IVec2::new(1, 1));
        assert!(!grid
            .class_at(p.x, p.y)
            .is_some_and(WaterClass::is_open_water));
    }
}
