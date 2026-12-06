//! Grid-aligned tile queries backing road / field navigation.

use bevy::prelude::*;

use crate::terrain::Tile;

use super::mover_grid::NavTileIndex;

/// Discrete grid lookup (PH-2): the tile whose `grid_x` / `grid_y` match the rounded world
/// coordinates, read straight from the [`NavTileIndex`] field (no scan over tile entities).
#[inline]
#[must_use]
pub fn find_tile_at_position(position: Vec2, index: &NavTileIndex) -> Option<&Tile> {
    index.get(position.x.round() as i32, position.y.round() as i32)
}
