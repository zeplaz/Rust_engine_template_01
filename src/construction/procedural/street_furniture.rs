//! **FEAT-18** — street furniture derived from block footprints.
//!
//! Pure derivation on world tiles: nothing here places, commits or spawns. The same
//! footprints and seed give the same items, so nothing needs saving.

use std::collections::{BTreeSet, HashSet};

use bevy::prelude::*;

use crate::strategic::settlement::mix_u64;

/// Edges this close to a junction tile stay clear for sightlines.
const JUNCTION_CLEAR_TILES: i32 = 2;
/// Tiles between lamps along one frontage line; a tree sits halfway between two lamps.
const LAMP_SPACING_TILES: i32 = 4;

/// Which neighbour of `TileEdge::tile` lies across the edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EdgeAxis {
    X,
    Y,
}

/// One tile boundary, stored from its lower tile so both sides name the same edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileEdge {
    pub tile: IVec2,
    pub axis: EdgeAxis,
}

impl TileEdge {
    /// The edge between two cardinal neighbours, in either order.
    #[must_use]
    pub fn between(a: IVec2, b: IVec2) -> Option<Self> {
        let low = a.min(b);
        let axis = match (a.max(b) - low).to_array() {
            [1, 0] => EdgeAxis::X,
            [0, 1] => EdgeAxis::Y,
            _ => return None,
        };
        Some(Self { tile: low, axis })
    }

    #[must_use]
    pub fn other(self) -> IVec2 {
        match self.axis {
            EdgeAxis::X => self.tile + IVec2::X,
            EdgeAxis::Y => self.tile + IVec2::Y,
        }
    }

    /// Grid vertices at both ends; vertex `v` is the low corner of tile `v`.
    fn ends(self) -> [IVec2; 2] {
        let far = self.tile + IVec2::ONE;
        match self.axis {
            EdgeAxis::X => [self.tile + IVec2::X, far],
            EdgeAxis::Y => [self.tile + IVec2::Y, far],
        }
    }

    /// The neighbouring edge `steps` further along the same line.
    fn along(self, steps: i32) -> Self {
        let dir = match self.axis {
            EdgeAxis::X => IVec2::Y,
            EdgeAxis::Y => IVec2::X,
        };
        Self {
            tile: self.tile + dir * steps,
            axis: self.axis,
        }
    }

    fn sort_key(self) -> (i32, i32, u8) {
        (self.tile.x, self.tile.y, self.axis as u8)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreetFurnitureKind {
    Fence,
    Tree,
    Lamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreetFurnitureItem {
    pub kind: StreetFurnitureKind,
    pub edge: TileEdge,
}

/// World-tile facts the caller already owns.
#[derive(Debug, Clone, Copy)]
pub struct StreetFurnitureSite<'a> {
    pub footprints: &'a [HashSet<IVec2>],
    pub streets: &'a HashSet<IVec2>,
    pub junctions: &'a HashSet<IVec2>,
    /// Door edges; each also keeps the edges touching its ends clear.
    pub entrances: &'a [TileEdge],
    /// Squares, yard ways and other deliberately open ground (ROOM-1).
    pub open_space: &'a HashSet<IVec2>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EdgeClass {
    /// Footprint facing a street.
    Frontage { street_on_far_side: bool },
    /// Line between two footprints.
    Shared,
}

impl StreetFurnitureSite<'_> {
    fn built(&self, tile: IVec2) -> bool {
        !self.streets.contains(&tile) && self.footprints.iter().any(|f| f.contains(&tile))
    }

    /// Vacant land that is not a street is never enclosed.
    fn classify(&self, edge: TileEdge) -> Option<EdgeClass> {
        let (a, b) = (edge.tile, edge.other());
        if self.open_space.contains(&a) || self.open_space.contains(&b) {
            return None;
        }
        if self.built(a) && self.streets.contains(&b) {
            return Some(EdgeClass::Frontage {
                street_on_far_side: true,
            });
        }
        if self.built(b) && self.streets.contains(&a) {
            return Some(EdgeClass::Frontage {
                street_on_far_side: false,
            });
        }
        let divided = self
            .footprints
            .iter()
            .any(|f| f.contains(&a) != f.contains(&b));
        (divided && self.built(a) && self.built(b)).then_some(EdgeClass::Shared)
    }

    fn kept_clear(&self, edge: TileEdge) -> bool {
        let ends = edge.ends();
        let at_entrance = self
            .entrances
            .iter()
            .any(|door| door.ends().iter().any(|v| ends.contains(v)));
        // Doubled coordinates put the edge midpoint on the integer grid.
        let mid = edge.tile + edge.other();
        at_entrance
            || self.junctions.iter().any(|j| {
                (mid - *j * 2).abs().max_element() <= JUNCTION_CLEAR_TILES * 2 + 1
            })
    }

    fn touches_street(&self, edge: TileEdge) -> bool {
        edge.ends().iter().any(|v| {
            [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE]
                .iter()
                .any(|d| self.streets.contains(&(*v - *d)))
        })
    }

    fn item_for(&self, edge: TileEdge, seed: u64) -> Option<StreetFurnitureKind> {
        let class = self.classify(edge)?;
        if self.kept_clear(edge) {
            return None;
        }
        match class {
            // A fence reaching the pavement would block the view out of the gap.
            EdgeClass::Shared => {
                (!self.touches_street(edge)).then_some(StreetFurnitureKind::Fence)
            }
            EdgeClass::Frontage { .. } => {
                // The ends of a straight run are corners.
                if self.classify(edge.along(-1)) != Some(class)
                    || self.classify(edge.along(1)) != Some(class)
                {
                    return None;
                }
                let (line, along) = match edge.axis {
                    EdgeAxis::X => (edge.tile.x, edge.tile.y),
                    EdgeAxis::Y => (edge.tile.y, edge.tile.x),
                };
                let phase = mix_u64(seed, "street_furniture", &format!("{:?}:{line}", edge.axis))
                    % LAMP_SPACING_TILES as u64;
                match (along - phase as i32).rem_euclid(LAMP_SPACING_TILES) {
                    0 => Some(StreetFurnitureKind::Lamp),
                    step if step == LAMP_SPACING_TILES / 2 => Some(StreetFurnitureKind::Tree),
                    _ => None,
                }
            }
        }
    }
}

/// Furniture for every eligible footprint edge: at most one item per edge, in a fixed order
/// that does not depend on the order of `footprints`.
#[must_use]
pub fn derive_street_furniture(
    site: &StreetFurnitureSite<'_>,
    seed: u64,
) -> Vec<StreetFurnitureItem> {
    let mut keys = BTreeSet::new();
    for &tile in site.footprints.iter().flatten() {
        for step in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            if let Some(edge) = TileEdge::between(tile, tile + step) {
                keys.insert(edge.sort_key());
            }
        }
    }
    keys.into_iter()
        .filter_map(|(x, y, axis)| {
            let edge = TileEdge {
                tile: IVec2::new(x, y),
                axis: if axis == EdgeAxis::X as u8 {
                    EdgeAxis::X
                } else {
                    EdgeAxis::Y
                },
            };
            site.item_for(edge, seed)
                .map(|kind| StreetFurnitureItem { kind, edge })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: i32, x1: i32, y0: i32, y1: i32) -> HashSet<IVec2> {
        (x0..=x1)
            .flat_map(|x| (y0..=y1).map(move |y| IVec2::new(x, y)))
            .collect()
    }

    fn derive(
        footprints: &[HashSet<IVec2>],
        junctions: &HashSet<IVec2>,
        entrances: &[TileEdge],
        open_space: &HashSet<IVec2>,
        seed: u64,
    ) -> Vec<StreetFurnitureItem> {
        let streets = rect(-3, 14, 0, 0);
        derive_street_furniture(
            &StreetFurnitureSite {
                footprints,
                streets: &streets,
                junctions,
                entrances,
                open_space,
            },
            seed,
        )
    }

    fn plain(footprints: &[HashSet<IVec2>], seed: u64) -> Vec<StreetFurnitureItem> {
        derive(footprints, &HashSet::new(), &[], &HashSet::new(), seed)
    }

    fn count(items: &[StreetFurnitureItem], kind: StreetFurnitureKind) -> usize {
        items.iter().filter(|i| i.kind == kind).count()
    }

    #[test]
    fn street_furniture_only_on_frontage_not_vacant_land() {
        let items = plain(&[rect(0, 9, 1, 6)], 7);
        assert_eq!(count(&items, StreetFurnitureKind::Lamp), 2);
        assert_eq!(count(&items, StreetFurnitureKind::Tree), 2);
        assert_eq!(count(&items, StreetFurnitureKind::Fence), 0);
        assert!(items
            .iter()
            .all(|i| i.edge.axis == EdgeAxis::Y && i.edge.tile.y == 0));
    }

    #[test]
    fn street_furniture_shared_edge_once_in_either_order() {
        let (a, b) = (rect(0, 3, 1, 6), rect(4, 7, 1, 6));
        let ab = plain(&[a.clone(), b.clone()], 7);
        assert_eq!(ab, plain(&[b.clone(), a.clone()], 7));
        assert_eq!(ab, plain(&[a.clone(), b, a], 7));
        let fences: Vec<_> = ab
            .iter()
            .filter(|i| i.kind == StreetFurnitureKind::Fence)
            .collect();
        // Six shared edges; the one reaching the street stays open.
        assert_eq!(fences.len(), 5);
        assert!(fences
            .iter()
            .all(|i| i.edge.axis == EdgeAxis::X && i.edge.tile.x == 3 && i.edge.tile.y >= 2));
        let edges: HashSet<TileEdge> = ab.iter().map(|i| i.edge).collect();
        assert_eq!(edges.len(), ab.len());
    }

    #[test]
    fn street_furniture_keeps_corners_clear() {
        for seed in 0..8 {
            let items = plain(&[rect(0, 9, 1, 6)], seed);
            assert!(items
                .iter()
                .all(|i| i.edge.tile.x != 0 && i.edge.tile.x != 9));
        }
    }

    #[test]
    fn street_furniture_keeps_entrances_clear() {
        let door = TileEdge::between(IVec2::new(5, 1), IVec2::new(5, 0)).expect("door");
        for seed in 0..8 {
            let items = derive(
                &[rect(0, 9, 1, 6)],
                &HashSet::new(),
                &[door],
                &HashSet::new(),
                seed,
            );
            assert!(items.iter().all(|i| !(4..=6).contains(&i.edge.tile.x)));
        }
    }

    #[test]
    fn street_furniture_keeps_junction_sightlines_clear() {
        let junctions = HashSet::from([IVec2::new(2, 0)]);
        for seed in 0..8 {
            let items = derive(&[rect(0, 9, 1, 6)], &junctions, &[], &HashSet::new(), seed);
            assert!(!items.is_empty());
            assert!(items.iter().all(|i| i.edge.tile.x >= 5));
        }
    }

    #[test]
    fn street_furniture_leaves_open_space_bare() {
        let footprints = [rect(0, 3, 1, 6), rect(4, 7, 1, 6)];
        let mut open = rect(0, 7, 0, 0);
        open.insert(IVec2::new(4, 3));
        let items = derive(&footprints, &HashSet::new(), &[], &open, 7);
        assert!(!items.is_empty());
        assert!(items
            .iter()
            .all(|i| !open.contains(&i.edge.tile) && !open.contains(&i.edge.other())));
    }

    #[test]
    fn street_furniture_same_seed_same_result() {
        let footprints = [rect(0, 9, 1, 6)];
        assert_eq!(plain(&footprints, 42), plain(&footprints, 42));
        assert!((0..16).any(|seed| plain(&footprints, seed) != plain(&footprints, 42)));
    }

    #[test]
    fn street_furniture_empty_and_single_tile_are_safe() {
        assert!(plain(&[], 1).is_empty());
        assert!(plain(&[HashSet::new()], 1).is_empty());
        assert!(plain(&[rect(0, 0, 1, 1)], 1).is_empty());
        assert!(plain(&[rect(0, 0, 5, 5)], 1).is_empty());
    }
}
