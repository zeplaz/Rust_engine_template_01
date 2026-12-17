//! Construction receives only frontage geometry. The render package and masks stay in PixelWorld.
use crate::strategic::{BuildSiteTile, FootprintTiles};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
struct Cell {
    x: u32,
    y: u32,
    entrance_face: Option<u32>,
    #[serde(default)]
    primary: bool,
}
#[derive(Deserialize)]
struct Frontage {
    width: u32,
    depth: u32,
    cells: Vec<Cell>,
    span: Option<u32>,
}

#[derive(Clone, Debug)]
pub(crate) struct DoorLayout {
    pub size: UVec2,
    // Anchor bay -> first reserved bay and contiguous width, in unrotated street coordinates.
    pub spans: Vec<(u32, u32, u32)>,
}
impl DoorLayout {
    pub fn parse(value: serde_json::Value) -> Result<Self, String> {
        let Frontage {
            width,
            depth,
            cells,
            span,
        } = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if !(2..=24).contains(&width) || !(2..=24).contains(&depth) {
            return Err("invalid frontage dimensions".into());
        }
        let mut occupied = HashSet::new();
        for c in &cells {
            if c.x >= width || c.y >= depth || !occupied.insert((c.x, c.y)) {
                return Err("invalid frontage cell".into());
            }
        }
        let mut doors: Vec<_> = cells
            .iter()
            .filter(|c| c.entrance_face == Some(1) && c.y + 1 == depth)
            .collect();
        doors.sort_by_key(|c| (!c.primary, (2 * c.x + 1).abs_diff(width), c.x));
        let anchors: HashSet<_> = doors.iter().map(|c| c.x).collect();
        let mut reserved = HashSet::new();
        let mut spans = Vec::new();
        for c in doors {
            let n = span
                .filter(|s| (1..=width).contains(s))
                .ok_or("missing or invalid door span")?;
            let first = (c.x.saturating_sub(n - 1)..=c.x.min(width - n))
                .filter(|&i| {
                    (i..i + n).all(|x| {
                        occupied.contains(&(x, depth - 1))
                            && !reserved.contains(&x)
                            && (x == c.x || !anchors.contains(&x))
                    })
                })
                .min_by_key(|i| ((2 * i + n).abs_diff(2 * c.x + 1), *i))
                .ok_or_else(|| format!("blocked or overlapping street entrance at bay {}", c.x))?;
            reserved.extend(first..first + n);
            spans.push((c.x, first, n));
        }
        Ok(Self {
            size: UVec2::new(width, depth),
            spans,
        })
    }
    pub fn placed(
        &self,
        origin: BuildSiteTile,
        fp: FootprintTiles,
        turns: u8,
        mirror: bool,
    ) -> Option<SiteEntrances> {
        let dims = (self.size + UVec2::splat(3)) / 4;
        let (w, d) = (fp.width, fp.depth);
        if dims
            != if turns % 2 == 0 {
                UVec2::new(w, d)
            } else {
                UVec2::new(d, w)
            }
            || self.spans.is_empty()
        {
            return None;
        }
        let start = Vec2::new(origin.x as f32, origin.z as f32);
        let spans = self
            .spans
            .iter()
            .map(|&(_, first, n)| {
                let edge = |i: u32| {
                    let width = self.size.x.div_ceil(4) * 4;
                    let x = if mirror { width - i } else { i };
                    let r = (width - x) as f32 / 4.;
                    let x = x as f32 / 4.;
                    start
                        + match turns % 4 {
                            0 => Vec2::new(x, d as f32),
                            1 => Vec2::new(0., x),
                            2 => Vec2::new(r, 0.),
                            _ => Vec2::new(w as f32, r),
                        }
                };
                [edge(first), edge(first + n)]
            })
            .collect();
        Some(SiteEntrances {
            spans,
            facing: [Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y, Vec2::X][turns as usize % 4],
        })
    }
}
#[derive(Component)]
pub struct SiteEntrances {
    pub spans: Vec<[Vec2; 2]>,
    pub facing: Vec2,
}
impl SiteEntrances {
    pub fn approach(&self) -> Vec2 {
        let [a, b] = self.spans[0];
        ((a + b) * 0.5 + self.facing * 0.5).floor() + Vec2::splat(0.5)
    }
}

#[derive(Resource, Default)]
pub struct StudioEntrances(pub(crate) HashMap<String, DoorLayout>);
impl StudioEntrances {
    pub fn load(ids: impl Iterator<Item = String>) -> Self {
        let mut layouts = HashMap::new();
        for id in ids {
            if !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            {
                continue;
            }
            let path = std::path::Path::new("assets/buildings/studio")
                .join(&id)
                .join("frontage.json");
            if !path.is_file() {
                continue;
            }
            match std::fs::read(path)
                .map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_slice(&s).map_err(|e| e.to_string()))
                .and_then(DoorLayout::parse)
            {
                Ok(layout) => {
                    layouts.insert(id, layout);
                }
                Err(e) => warn!("Studio frontage {id}: {e}"),
            }
        }
        Self(layouts)
    }
}

/// Frontage as `studio_promote.write_frontage` emits it for a refinery: 16 x 12 bays (4 x 3
/// tiles), a full street row, doors at bays 5 and 11, span 2. Promotion writes no `primary`
/// flag, so the door nearest the facade centre (bay 5) leads.
#[cfg(test)]
pub(crate) fn promoted_refinery_frontage() -> serde_json::Value {
    let mut cells: Vec<_> = (0..16u32)
        .map(|x| {
            let face = (x == 5 || x == 11).then_some(1u32);
            serde_json::json!({"x": x, "y": 11, "entrance_face": face})
        })
        .collect();
    cells.extend((0..16u32).map(|x| serde_json::json!({"x": x, "y": 0, "entrance_face": null})));
    serde_json::json!({"width": 16, "depth": 12, "span": 2, "cells": cells})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_promoted_refinery_leads_with_the_central_door_unless_flagged_primary() {
        let doors = DoorLayout::parse(promoted_refinery_frontage()).unwrap();
        assert_eq!(doors.size, UVec2::new(16, 12));
        assert_eq!(doors.spans, vec![(5, 4, 2), (11, 10, 2)]);
        let mut flagged = promoted_refinery_frontage();
        flagged["cells"][11]["primary"] = serde_json::json!(true);
        assert_eq!(DoorLayout::parse(flagged).unwrap().spans[0], (11, 10, 2));
    }
    fn layout(span: u32) -> serde_json::Value {
        serde_json::json!({"width":8,"depth":4,"span":span,"cells":[{"x":2,"y":3},{"x":3,"y":3,"entrance_face":1},{"x":4,"y":3},{"x":5,"y":3,"entrance_face":1}]})
    }
    #[test]
    fn studio_doors_reserve_whole_spans_and_follow_rotation() {
        let doors = DoorLayout::parse(layout(2)).unwrap();
        assert_eq!(doors.spans, vec![(3, 2, 2), (5, 4, 2)]);
        for turns in 0..4 {
            let (width, depth) = if turns % 2 == 0 { (2, 1) } else { (1, 2) };
            let site = doors
                .placed(
                    BuildSiteTile { x: 5, z: 6 },
                    FootprintTiles { width, depth },
                    turns,
                    false,
                )
                .unwrap();
            assert_eq!(site.spans[0][0].distance(site.spans[0][1]), 0.5);
            assert_eq!(
                site.approach(),
                [
                    Vec2::new(5.5, 7.5),
                    Vec2::new(4.5, 6.5),
                    Vec2::new(6.5, 5.5),
                    Vec2::new(6.5, 7.5)
                ][turns as usize]
            );
        }
        assert!(DoorLayout::parse(layout(3)).is_err());
    }
}
