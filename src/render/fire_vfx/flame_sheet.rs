//! Sprite sheet of the voxel view's fire: one round glow and four tongues of flame, side by side.
//! Made from fixed noise at start, so every run draws the same shapes.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::systems::fire::ember_physics::hash01;

const CELL_PX: u32 = 64;
const TONGUES: u32 = 4;
const CELLS: u32 = TONGUES + 1;

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let f = ((x - from) / (to - from)).clamp(0.0, 1.0);
    f * f * (3.0 - 2.0 * f)
}

fn noise(p: Vec2, seed: u32) -> f32 {
    let base = p.floor();
    let f = p - base;
    let f = f * f * (3.0 - 2.0 * f);
    let at = |dx: i32, dy: i32| {
        let (x, y) = (base.x as i32 + dx, base.y as i32 + dy);
        hash01(seed ^ (x as u32).wrapping_mul(73_856_093), y as u32)
    };
    let low = at(0, 0) + (at(1, 0) - at(0, 0)) * f.x;
    let high = at(0, 1) + (at(1, 1) - at(0, 1)) * f.x;
    low + (high - low) * f.y
}

/// Cover of a round glow; `p` runs -1..1.
fn glow(p: Vec2) -> f32 {
    let fall = 1.0 - smooth(0.0, 1.0, p.length());
    fall * fall
}

/// Cover of one tongue: broad and soft at its foot (`up` 0), wandering and torn at its tip (`up` 1).
fn tongue(side: f32, up: f32, seed: u32) -> f32 {
    let sway = 0.30 * up * (up * 5.0 + 6.3 * hash01(seed, 1)).sin();
    let wide = 0.78 * (up + 0.10).powf(0.35) * (1.0 - up).max(0.0).powf(0.7);
    let torn = noise(Vec2::new(side * 2.6 + 9.0, up * 3.4), seed) - 0.5;
    let from_middle = (side - sway).abs() / wide.max(0.02) + torn * 0.9 * up;
    // Gone before the cell ends, or a wide tongue shows a straight cut.
    let rim = (1.0 - smooth(0.6, 0.98, side.abs())) * (1.0 - smooth(0.82, 0.99, up));
    (1.0 - smooth(0.15, 1.0, from_middle)) * smooth(0.0, 0.22, up) * (1.0 - 0.55 * up) * rim
}

/// Texture corners (left foot, right foot, right tip, left tip) of tongue `which`, or of the glow.
#[must_use]
pub fn flame_cell_uv(which: Option<u32>) -> [Vec2; 4] {
    let cell = which.map_or(0, |k| 1 + k % TONGUES) as f32;
    // Half a pixel in, so a neighbour never bleeds over.
    let inset = 0.5 / CELL_PX as f32;
    let (l, r) = ((cell + inset) / CELLS as f32, (cell + 1.0 - inset) / CELLS as f32);
    [Vec2::new(l, 1.0), Vec2::new(r, 1.0), Vec2::new(r, 0.0), Vec2::new(l, 0.0)]
}

pub(crate) fn flame_sheet_image() -> Image {
    let (w, h) = (CELL_PX * CELLS, CELL_PX);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (cell, px) = (x / CELL_PX, x % CELL_PX);
            let p = (Vec2::new(px as f32, y as f32) + 0.5) / CELL_PX as f32 * 2.0 - 1.0;
            let cover = if cell == 0 { glow(p) } else { tongue(p.x, (1.0 - p.y) * 0.5, 40 + cell) };
            data.extend([255, 255, 255, (cover.clamp(0.0, 1.0) * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cell_is_clear_at_its_rim_and_the_tongues_differ() {
        let image = flame_sheet_image();
        let data = image.data.as_ref().expect("made on the CPU");
        let cover = |x: u32, y: u32| data[((y * CELL_PX * CELLS + x) * 4 + 3) as usize];
        for cell in 0..CELLS {
            for k in 0..CELL_PX {
                let left = cell * CELL_PX;
                for (x, y) in [(left, k), (left + CELL_PX - 1, k), (left + k, 0), (left + k, CELL_PX - 1)] {
                    assert!(cover(x, y) < 40, "cell {cell} at {x},{y}: {}", cover(x, y));
                }
            }
        }
        let column = |cell: u32| (0..CELL_PX * CELL_PX).map(|i| cover(cell * CELL_PX + i % CELL_PX, i / CELL_PX)).collect::<Vec<_>>();
        assert_ne!(column(1), column(2));
    }
}
