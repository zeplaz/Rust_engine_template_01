//! Power line path control points + segment previews (COD-POWER-LINE-DRAW-001).

use bevy::prelude::*;

use super::routing::PowerBlockRect;
use crate::infrastructure::VoltageClass;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PowerLineRoutingMode {
    #[default]
    Curved,
    Orthogonal90,
}

impl PowerLineRoutingMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Curved => "Curved",
            Self::Orthogonal90 => "90°",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Curved => Self::Orthogonal90,
            Self::Orthogonal90 => Self::Curved,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PowerLineSegmentPreview {
    pub start: Vec3,
    pub end: Vec3,
    pub valid: bool,
}

/// PG-1 sheet readout for the live path.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PowerPathSummary {
    pub from_label: String,
    pub to_label: String,
    pub poles: usize,
    pub length_m: f32,
    pub cost_steel: u32,
    pub voltage_label: &'static str,
    pub notes: String,
}

#[derive(Resource, Debug, Clone)]
pub struct ActivePowerLinePlacement {
    pub control_points: Vec<Vec3>,
    pub generated_segments: Vec<PowerLineSegmentPreview>,
    pub routing_mode: PowerLineRoutingMode,
    pub grid_snap: bool,
    pub voltage: VoltageClass,
    /// Last snap labels for the sheet (from / cursor-or-end).
    pub snap_from: String,
    pub snap_to: String,
    /// Esc-pin / double-click lock: the rubber-band tail stops following the cursor; placed
    /// control points stay so "Build line" / Enter can commit (same contract as
    /// `ActiveRoadPlacement::snake_suppressed`). A new map click resumes the tail.
    pub snake_suppressed: bool,
    /// Building footprints in the line tool's tile frame (refreshed from [`super::routing::PowerLineBlockers`]).
    pub blockers_tiles: Vec<PowerBlockRect>,
}

impl Default for ActivePowerLinePlacement {
    fn default() -> Self {
        Self {
            control_points: Vec::new(),
            generated_segments: Vec::new(),
            routing_mode: PowerLineRoutingMode::Curved,
            grid_snap: true,
            voltage: VoltageClass::Medium,
            snap_from: String::new(),
            snap_to: String::new(),
            snake_suppressed: false,
            blockers_tiles: Vec::new(),
        }
    }
}

impl ActivePowerLinePlacement {
    pub fn clear_path(&mut self) {
        self.control_points.clear();
        self.generated_segments.clear();
        self.snap_from.clear();
        self.snap_to.clear();
        self.snake_suppressed = false;
    }

    /// Copy metre blockers into the tool's tile frame.
    pub fn set_blockers_metres(&mut self, metres: &[PowerBlockRect]) {
        let t = TILE_METRES_GAMEPLAY;
        self.blockers_tiles = metres
            .iter()
            .map(|b| PowerBlockRect::from_box(b.lo / t, b.hi / t))
            .collect();
    }

    /// Segments through the placed control points only (no cursor tail) — what a commit builds.
    pub fn regenerate_placed_segments(&mut self) {
        self.generated_segments = super::routing::regenerate_power_line_segments_avoiding(
            &self.control_points,
            None,
            self.routing_mode,
            self.grid_snap,
            &self.blockers_tiles,
        );
    }

    /// Pin the rubber-band tail off; keep placed points so the path can still be built.
    pub fn suppress_snake(&mut self) {
        self.snake_suppressed = true;
        self.regenerate_placed_segments();
    }

    #[must_use]
    pub fn path_summary(&self) -> PowerPathSummary {
        let length_tiles: f32 = self
            .generated_segments
            .iter()
            .filter(|s| s.valid)
            .map(|s| (s.start - s.end).length())
            .sum();
        let length_m = length_tiles * TILE_METRES_GAMEPLAY;
        // Pole every ~4 tiles along valid cable.
        let poles = ((length_tiles / 4.0).ceil() as usize).max(if length_tiles > 0.5 {
            2
        } else {
            0
        });
        let cost_steel = (poles as u32).saturating_mul(4).saturating_add(
            (length_m / 10.0).ceil().max(0.0) as u32,
        );
        let voltage_label = match self.voltage {
            VoltageClass::Low => "LV",
            VoltageClass::Medium => "MV",
            VoltageClass::High => "HV",
        };
        let from = if self.snap_from.is_empty() {
            self.control_points
                .first()
                .map(|p| {
                    format!(
                        "({}, {})",
                        p.x.floor() as i32,
                        p.z.floor() as i32
                    )
                })
                .unwrap_or_else(|| "-".into())
        } else {
            self.snap_from.clone()
        };
        let to = if self.snap_to.is_empty() {
            self.control_points
                .last()
                .map(|p| {
                    format!(
                        "({}, {})",
                        p.x.floor() as i32,
                        p.z.floor() as i32
                    )
                })
                .unwrap_or_else(|| "-".into())
        } else {
            self.snap_to.clone()
        };
        let invalid = self
            .generated_segments
            .iter()
            .any(|s| !s.valid && self.generated_segments.len() > 1);
        let mismatch = [&from, &to].iter().any(|l| l.contains(super::snap::NEEDS_TRANSFORMER));
        let notes = if invalid {
            "blocked stretch".into()
        } else if mismatch {
            format!("{voltage_label} line joins another voltage: no power flows without a substation / transformer there")
        } else if poles == 0 {
            "click to place · Enter / double-click to finish".into()
        } else {
            format!("connects {from} → {to}")
        };
        PowerPathSummary {
            from_label: from,
            to_label: to,
            poles,
            length_m,
            cost_steel,
            voltage_label,
            notes,
        }
    }
}

