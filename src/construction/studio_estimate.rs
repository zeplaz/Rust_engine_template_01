//! Construction quantities derived from the occupied columns in an authored Studio plan.

use serde::Deserialize;
use serde_json::Value;

/// Whole units in the site's four supported construction cargo classes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StudioMaterials {
    pub concrete: u32,
    pub steel: u32,
    pub fuel: u32,
    pub machinery: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StudioEstimate {
    pub cost: u32,
    pub ticks: u32,
    pub materials: StudioMaterials,
    /// Work units from foundations, floor decks and exposed storey edges.
    pub labour: u32,
}

#[derive(Deserialize)]
struct Plan {
    width: usize,
    depth: usize,
    cells: Vec<Column>,
}

#[derive(Deserialize)]
struct Column {
    x: usize,
    y: usize,
    floors: u32,
}

/// `equipment` is the installed units' `(cost, labour)`; it adds to the floor-plan cost and labour.
pub(crate) fn estimate(layout: &Value, rate: u32, equipment: (u32, u32)) -> Result<StudioEstimate, String> {
    let plan = Plan::deserialize(layout).map_err(|error| format!("invalid Studio plan: {error}"))?;
    let Plan { width, depth, cells } = plan;
    if width == 0 || depth == 0 || cells.is_empty() {
        return Err("Studio estimate requires a nonempty plan".into());
    }
    // ART-TILE-LIMIT: the fixed 24x24 cap is gone; the shared total-bay budget is the only size
    // ceiling. Apply it before the heights buffer below is allocated.
    let budget = studio_package::Limits::shared().footprint.max_total_bays;
    if (width as u64).saturating_mul(depth as u64) > budget {
        return Err(format!(
            "Studio estimate plan {width}x{depth} bays exceeds the {budget}-bay budget"
        ));
    }

    // The zero border represents the open ground beyond the grid.
    let stride = width + 2;
    let mut heights = vec![0_u32; stride * (depth + 2)];
    let mut floor_bays = 0_u32;
    for column in &cells {
        let Column { x, y, floors } = *column;
        if x >= width || y >= depth || !(1..=12).contains(&floors) {
            return Err(format!("invalid Studio floor column at ({x},{y})"));
        }
        let height = &mut heights[(y + 1) * stride + x + 1];
        if *height != 0 {
            return Err(format!("duplicate Studio floor column at ({x},{y})"));
        }
        *height = floors;
        floor_bays += floors;
    }

    let mut exposed_edges = 0;
    for column in &cells {
        let i = (column.y + 1) * stride + column.x + 1;
        for neighbor in [i - 1, i + 1, i - stride, i + stride] {
            exposed_edges += column.floors.saturating_sub(heights[neighbor]);
        }
    }
    let foundations = cells.len() as u32;
    let labour = foundations + floor_bays + exposed_edges + equipment.1;
    // Four bays per side make one tile floor. Role pricing is independent of the cargo bill.
    let cost = (u64::from(rate) * u64::from(floor_bays))
        .div_ceil(16)
        .saturating_add(u64::from(equipment.0))
        .clamp(1, u64::from(u32::MAX)) as u32;
    Ok(StudioEstimate {
        cost,
        ticks: labour.max(30),
        // Cargo units are gameplay estimates. Concrete scales with foundations and decks,
        // steel with decks and exterior edges, and plant supplies with the work involved.
        materials: StudioMaterials {
            concrete: (foundations + floor_bays).div_ceil(4),
            steel: (floor_bays + exposed_edges).div_ceil(8),
            fuel: labour.div_ceil(16),
            machinery: labour.div_ceil(32),
        },
        labour,
    })
}

#[cfg(test)]
mod tests {
    use super::estimate;
    use serde_json::json;

    #[test]
    fn equipment_adds_cost_and_labour() {
        let layout = json!({"width": 1, "depth": 1, "cells": [{"x": 0, "y": 0, "floors": 1}]});
        let base = estimate(&layout, 160, (0, 0)).unwrap();
        // 1 foundation + 1 floor + 4 exposed edges = 6 labour; cost = ceil(160 * 1 / 16) = 10.
        assert_eq!((base.cost, base.labour, base.ticks), (10, 6, 30));
        let with = estimate(&layout, 160, (55, 40)).unwrap();
        assert_eq!((with.cost, with.labour, with.ticks), (65, 46, 46));
    }

    #[test]
    fn estimate_accepts_large_sparse_plans_within_the_budget() {
        // 28x12 bays (7x3 tiles): an occupied far corner and an open interior court.
        let layout = json!({
            "width": 28, "depth": 12,
            "cells": [
                {"x": 0, "y": 0, "floors": 2},
                {"x": 27, "y": 0, "floors": 3},
                {"x": 27, "y": 11, "floors": 1},
            ]
        });
        let estimate = estimate(&layout, 160, (0, 0)).unwrap();
        // 3 foundations + 6 floor bays + 24 exposed edges = 33 labour; cost = ceil(160 * 6 / 16) = 60.
        assert_eq!((estimate.cost, estimate.labour, estimate.ticks), (60, 33, 33));
        assert_eq!((estimate.materials.concrete, estimate.materials.steel), (3, 4));
    }

    #[test]
    fn estimate_rejects_over_budget_plans_before_allocation() {
        // One column of 64 bays past the shared budget, whatever the limits file sets it to.
        let budget = studio_package::Limits::shared().footprint.max_total_bays;
        let over = json!({"width": budget / 64 + 1, "depth": 64, "cells": [{"x": 0, "y": 0, "floors": 1}]});
        assert!(estimate(&over, 160, (0, 0)).is_err());
        let at = json!({"width": budget / 64, "depth": 64, "cells": [{"x": 0, "y": 0, "floors": 1}]});
        assert!(estimate(&at, 160, (0, 0)).is_ok());
    }
}
