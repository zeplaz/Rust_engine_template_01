//! River census: does the live field hold water where the world says rivers and lakes are, and
//! does the ground around each river keep it in? Works on any world (lab, DamFlood, procedural
//! seeds), so a stamp / terrain bug that drains rivers shows as numbers, not only as a picture.

use crate::terrain::generation::water_class::{WaterClass, WorldWaterGrid};

use super::surface_water::SurfaceWaterField;
use super::water_runtime::WET_DEPTH_M;

/// Dry land this far (m) below an adjacent river bed is a moat the river drains into.
pub const MOAT_DROP_M: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RiverCensus {
    pub river_cells: u32,
    pub river_wet: u32,
    pub lake_cells: u32,
    pub lake_wet: u32,
    /// Mean depth (m) over wet river cells.
    pub river_depth_mean_m: f32,
    /// Dry-class cells next to a river whose ground lies [`MOAT_DROP_M`] or more below that bed.
    pub moat_cells: u32,
    /// Deepest such drop (m).
    pub moat_drop_max_m: f32,
    /// Wet cells that the world classes as dry land (floodplain / spill water).
    pub wet_off_channel: u32,
}

impl RiverCensus {
    #[must_use]
    pub fn river_wet_frac(&self) -> f32 {
        if self.river_cells == 0 { 0.0 } else { self.river_wet as f32 / self.river_cells as f32 }
    }

    #[must_use]
    pub fn lake_wet_frac(&self) -> f32 {
        if self.lake_cells == 0 { 0.0 } else { self.lake_wet as f32 / self.lake_cells as f32 }
    }
}

/// Census of `grid` classes against the live `field` (both world-tile indexed; the field may be
/// a window). `None` until the field is wired.
#[must_use]
pub fn river_census(field: &SurfaceWaterField, grid: &WorldWaterGrid) -> Option<RiverCensus> {
    if !field.wired || field.bed_m.len() != field.cell_count() {
        return None;
    }
    let mut c = RiverCensus::default();
    let mut depth_sum = 0.0_f64;
    let (w, h) = (field.width as i32, field.height as i32);
    for lz in 0..h {
        for lx in 0..w {
            let (wx, wz) = (lx + field.origin_x, lz + field.origin_z);
            let i = field.idx(lx as u32, lz as u32);
            let d = field.depth_m[i];
            let wet = d >= WET_DEPTH_M;
            match grid.class_at(wx, wz).unwrap_or(WaterClass::Dry) {
                WaterClass::River => {
                    c.river_cells += 1;
                    if wet {
                        c.river_wet += 1;
                        depth_sum += f64::from(d);
                    }
                    let bed = field.bed_m[i];
                    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let (nx, nz) = (lx + dx, lz + dz);
                        if nx < 0 || nz < 0 || nx >= w || nz >= h {
                            continue;
                        }
                        let open = grid
                            .class_at(nx + field.origin_x, nz + field.origin_z)
                            .is_some_and(|k| k.is_open_water());
                        if open {
                            continue;
                        }
                        let drop = bed - field.bed_m[field.idx(nx as u32, nz as u32)];
                        if drop >= MOAT_DROP_M {
                            c.moat_cells += 1;
                            c.moat_drop_max_m = c.moat_drop_max_m.max(drop);
                        }
                    }
                }
                WaterClass::Lake => {
                    c.lake_cells += 1;
                    if wet {
                        c.lake_wet += 1;
                    }
                }
                WaterClass::Dry | WaterClass::Wetland => {
                    if wet {
                        c.wet_off_channel += 1;
                    }
                }
                WaterClass::Ocean => {}
            }
        }
    }
    if c.river_wet > 0 {
        c.river_depth_mean_m = (depth_sum / f64::from(c.river_wet)) as f32;
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(classes: Vec<WaterClass>, w: u32, h: u32) -> WorldWaterGrid {
        WorldWaterGrid { width: w, height: h, classes, stamp: 1 }
    }

    #[test]
    fn counts_wet_rivers_and_finds_a_moat_beside_the_channel() {
        use WaterClass::{Dry, River};
        // Row: bank, river, river, moat (6 m below the bed), bank.
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 5, 1, vec![102.0, 100.0, 100.0, 94.0, 102.0], 0.0);
        f.depth_m = vec![0.0, 1.0, 0.0, 3.0, 0.0];
        let g = grid(vec![Dry, River, River, Dry, Dry], 5, 1);
        let c = river_census(&f, &g).unwrap();
        assert_eq!((c.river_cells, c.river_wet), (2, 1));
        assert!((c.river_wet_frac() - 0.5).abs() < 1e-6);
        assert_eq!(c.moat_cells, 1);
        assert!((c.moat_drop_max_m - 6.0).abs() < 1e-5);
        assert_eq!(c.wet_off_channel, 1, "the moat holds the river's water");
    }
}
