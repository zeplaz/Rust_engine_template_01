//! PG-3: pole / pylon sizing + cable sag polylines (flat map + PixelWorld).

use bevy::math::{Vec2, Vec3};

use crate::infrastructure::VoltageClass;

use super::works::PowerWorksStage;

/// Samples along a span for a readable catenary.
pub const CABLE_SAG_SAMPLES: usize = 6;

/// Top-down sag: bow the polyline sideways (tiles).
#[must_use]
pub fn sag_amount_2d(voltage: VoltageClass, destroyed: bool) -> f32 {
    let base = match voltage {
        VoltageClass::Low => 0.18,
        VoltageClass::Medium => 0.28,
        VoltageClass::High => 0.38,
    };
    if destroyed {
        base * 2.2
    } else {
        base
    }
}

/// PixelWorld vertical sag (world units).
#[must_use]
pub fn sag_amount_3d(voltage: VoltageClass, destroyed: bool) -> f32 {
    let base = match voltage {
        VoltageClass::Low => 0.35,
        VoltageClass::Medium => 0.55,
        VoltageClass::High => 0.85,
    };
    if destroyed {
        base * 2.5
    } else {
        base
    }
}

/// Pole / pylon footprint size on the flat map (tiles).
#[must_use]
pub fn pole_mark_size(voltage: VoltageClass) -> f32 {
    match voltage {
        VoltageClass::Low => 0.14,
        VoltageClass::Medium => 0.20,
        VoltageClass::High => 0.32,
    }
}

/// PixelWorld pole height (world units).
#[must_use]
pub fn pole_height_3d(voltage: VoltageClass) -> f32 {
    match voltage {
        VoltageClass::Low => 1.4,
        VoltageClass::Medium => 2.2,
        VoltageClass::High => 3.6,
    }
}

/// Spacing between intermediate poles along a long span (tiles).
#[must_use]
pub fn pole_spacing_tiles(voltage: VoltageClass) -> f32 {
    match voltage {
        VoltageClass::Low => 4.0,
        VoltageClass::Medium => 5.0,
        VoltageClass::High => 7.0,
    }
}

/// Top-down cable: points from `a`→`b` bowed perpendicular by `sag`.
#[must_use]
pub fn sag_polyline_2d(a: Vec2, b: Vec2, samples: usize, sag: f32) -> Vec<Vec2> {
    let n = samples.max(2);
    let d = b - a;
    let len = d.length();
    if len < 1e-4 {
        return vec![a];
    }
    let perp = Vec2::new(-d.y, d.x).normalize_or_zero();
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let bow = (std::f32::consts::PI * t).sin() * sag;
            a + d * t + perp * bow
        })
        .collect()
}

/// 3D cable: drop Y by sag * sin(πt); ends stay at `ya`/`yb`.
#[must_use]
pub fn sag_polyline_3d(a: Vec3, b: Vec3, samples: usize, sag: f32) -> Vec<Vec3> {
    let n = samples.max(2);
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let mut p = a.lerp(b, t);
            p.y -= (std::f32::consts::PI * t).sin() * sag;
            p
        })
        .collect()
}

/// Intermediate pole positions along a span (excludes ends).
#[must_use]
pub fn intermediate_pole_tiles(a: Vec2, b: Vec2, voltage: VoltageClass) -> Vec<Vec2> {
    let spacing = pole_spacing_tiles(voltage);
    let d = b - a;
    let len = d.length();
    if len < spacing * 1.5 {
        return Vec::new();
    }
    let count = (len / spacing).floor() as usize;
    (1..count)
        .map(|i| a + d * (i as f32 / count as f32))
        .collect()
}

/// Whether the cable ribbon should draw for this works stage.
#[must_use]
pub fn draw_cable_for_stage(stage: Option<PowerWorksStage>) -> bool {
    match stage {
        None | Some(PowerWorksStage::Cable) | Some(PowerWorksStage::Live) => true,
        Some(PowerWorksStage::Poles) => false,
    }
}

/// Whether poles should draw (works always plants poles; live fixtures too).
#[must_use]
pub fn draw_poles_for_stage(_stage: Option<PowerWorksStage>) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sag_polyline_has_midpoint_bow() {
        let pts = sag_polyline_2d(Vec2::ZERO, Vec2::new(10.0, 0.0), 5, 1.0);
        assert_eq!(pts.len(), 5);
        assert!(pts[2].y.abs() > 0.5, "mid bows: {:?}", pts[2]);
        assert!(pts[0].y.abs() < 1e-4);
        assert!(pts[4].y.abs() < 1e-4);
    }

    #[test]
    fn hv_poles_are_taller_and_farther() {
        assert!(pole_height_3d(VoltageClass::High) > pole_height_3d(VoltageClass::Low));
        assert!(pole_spacing_tiles(VoltageClass::High) > pole_spacing_tiles(VoltageClass::Low));
        assert!(pole_mark_size(VoltageClass::High) > pole_mark_size(VoltageClass::Low));
    }

    #[test]
    fn poles_stage_hides_cable() {
        assert!(!draw_cable_for_stage(Some(PowerWorksStage::Poles)));
        assert!(draw_cable_for_stage(Some(PowerWorksStage::Live)));
        assert!(draw_poles_for_stage(Some(PowerWorksStage::Poles)));
        assert!(draw_poles_for_stage(None));
    }
}
