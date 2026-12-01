//! Network junction kernel (PLAN-NETWORK-JUNCTIONS-v1 J-0) — pure join planning shared by
//! corridor commit and ghost preview. Anti-clone: one kernel, typed adapters at the call site.

use bevy::math::Vec2;
use bevy::prelude::IVec2;

use crate::strategic::BuildSiteTile;

/// How close (tiles) an endpoint must be to a span to join it.
pub const JOIN_SNAP_TILES: f32 = 0.75;

/// At-grade junction delay for non-motorway road edges (J-4), seconds per junction node on the edge.
pub const JUNCTION_DELAY_S: f32 = 6.0;

/// Join geometry class (preview markers + commit).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JoinKind {
    /// New end lands on an existing span (T).
    EndOnSpan,
    /// Existing end lands on the new polyline (T from the other side).
    SpanOnNewEnd,
    /// Proper mid-span cross of same class (X).
    SpanCrossSpan,
    /// Crossing where at least one side is limited-access → no shared node.
    GradeSeparated,
    /// Road × rail (or rail × road) — delay only, no shared node.
    LevelCrossing,
    /// Power mid-span tee (J-3).
    Tee,
    /// Endpoint meets endpoint / continue.
    EndOnEnd,
}

impl JoinKind {
    #[must_use]
    pub const fn shares_node(self) -> bool {
        matches!(
            self,
            Self::EndOnSpan | Self::SpanOnNewEnd | Self::SpanCrossSpan | Self::Tee | Self::EndOnEnd
        )
    }

    #[must_use]
    pub const fn ghost_label(self) -> &'static str {
        match self {
            Self::EndOnSpan | Self::SpanOnNewEnd | Self::SpanCrossSpan | Self::EndOnEnd => {
                "junction"
            }
            Self::GradeSeparated => "overpass",
            Self::LevelCrossing => "level crossing",
            Self::Tee => "tee",
        }
    }
}

/// One planned join between the new polyline and the existing network.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedJoin {
    pub at: BuildSiteTile,
    pub kind: JoinKind,
    /// Parameter 0..1 along the new polyline (head→tail) when applicable.
    pub on_new_t: f32,
    /// Existing segment id (caller-defined); `u32::MAX` if none.
    pub existing_seg: u32,
    /// Span index on the existing segment when known.
    pub existing_span: usize,
}

/// One existing span the kernel may join against.
#[derive(Clone, Debug)]
pub struct ExistingSpanRef {
    pub seg_id: u32,
    pub span_index: usize,
    pub a: BuildSiteTile,
    pub b: BuildSiteTile,
    pub seg_head: BuildSiteTile,
    pub seg_tail: BuildSiteTile,
    pub is_rail: bool,
    pub limited_access: bool,
}

/// Class of the line being drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewLineClass {
    pub is_rail: bool,
    pub limited_access: bool,
}

#[must_use]
pub fn centre(t: BuildSiteTile) -> Vec2 {
    Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)
}

#[must_use]
pub fn tile_at(p: Vec2) -> BuildSiteTile {
    BuildSiteTile {
        x: p.x.floor().max(0.0) as u32,
        z: p.y.floor().max(0.0) as u32,
    }
}

/// Parameter (0..1) of the closest point on `a→b` to `p`, and distance.
#[must_use]
pub fn project(p: Vec2, a: Vec2, b: Vec2) -> (f32, f32) {
    let d = b - a;
    let l2 = d.length_squared();
    if l2 < 1e-6 {
        return (0.0, p.distance(a));
    }
    let t = ((p - a).dot(d) / l2).clamp(0.0, 1.0);
    (t, p.distance(a + d * t))
}

/// Proper crossing of `a→b` and `c→d` (parameters on each), ends excluded.
#[must_use]
pub fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)> {
    let r = b - a;
    let s = d - c;
    let den = r.perp_dot(s);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = (c - a).perp_dot(s) / den;
    let u = (c - a).perp_dot(r) / den;
    let inner = |x: f32| (0.02..=0.98).contains(&x);
    (inner(t) && inner(u)).then_some((t, u))
}

/// Plan every join of `head→tail` against `existing` under corridor class rules.
#[must_use]
pub fn plan_joins(
    existing: &[ExistingSpanRef],
    head: BuildSiteTile,
    tail: BuildSiteTile,
    new_class: NewLineClass,
) -> Vec<PlannedJoin> {
    if head == tail {
        return Vec::new();
    }
    let (a, b) = (centre(head), centre(tail));
    let mut out = Vec::new();
    for span in existing {
        let same_mode = span.is_rail == new_class.is_rail;
        let (cp, cq) = (centre(span.a), centre(span.b));

        if same_mode {
            // New ends on this span.
            for end in [head, tail] {
                let (t_on_old, dist) = project(centre(end), cp, cq);
                if dist > JOIN_SNAP_TILES {
                    continue;
                }
                let at_old_end = end == span.seg_head || end == span.seg_tail;
                if span.limited_access && !at_old_end {
                    continue;
                }
                let on_new_t = if end == head { 0.0 } else { 1.0 };
                let kind = if at_old_end && (end == head || end == tail) {
                    // Endpoint-to-endpoint continue / L.
                    if end == span.seg_head || end == span.seg_tail {
                        JoinKind::EndOnEnd
                    } else {
                        JoinKind::EndOnSpan
                    }
                } else {
                    JoinKind::EndOnSpan
                };
                let _ = t_on_old;
                out.push(PlannedJoin {
                    at: end,
                    kind,
                    on_new_t,
                    existing_seg: span.seg_id,
                    existing_span: span.span_index,
                });
            }
            // Old ends on the new line.
            for end in [span.seg_head, span.seg_tail] {
                if end != span.a && end != span.b {
                    continue;
                }
                let (t, dist) = project(centre(end), a, b);
                let at_new_end = end == head || end == tail;
                if dist > JOIN_SNAP_TILES {
                    continue;
                }
                if new_class.limited_access && !at_new_end {
                    continue;
                }
                out.push(PlannedJoin {
                    at: end,
                    kind: if at_new_end {
                        JoinKind::EndOnEnd
                    } else {
                        JoinKind::SpanOnNewEnd
                    },
                    on_new_t: t,
                    existing_seg: span.seg_id,
                    existing_span: span.span_index,
                });
            }
            // Mid-span cross.
            if let Some((t, _u)) = crossing(a, b, cp, cq) {
                let x = tile_at(a + (b - a) * t);
                let kind = if new_class.limited_access || span.limited_access {
                    JoinKind::GradeSeparated
                } else {
                    JoinKind::SpanCrossSpan
                };
                out.push(PlannedJoin {
                    at: x,
                    kind,
                    on_new_t: t,
                    existing_seg: span.seg_id,
                    existing_span: span.span_index,
                });
            }
        } else if let Some((t, _u)) = crossing(a, b, cp, cq) {
            // Road × rail → level crossing (no shared corridor node).
            let x = tile_at(a + (b - a) * t);
            out.push(PlannedJoin {
                at: x,
                kind: JoinKind::LevelCrossing,
                on_new_t: t,
                existing_seg: span.seg_id,
                existing_span: span.span_index,
            });
        }
    }
    // Stable + de-dupe by (tile, kind, seg).
    out.sort_by(|x, y| {
        (x.at.x, x.at.z, x.kind as u8, x.existing_seg, x.existing_span).cmp(&(
            y.at.x,
            y.at.z,
            y.kind as u8,
            y.existing_seg,
            y.existing_span,
        ))
    });
    out.dedup_by(|a, b| {
        a.at == b.at && a.kind == b.kind && a.existing_seg == b.existing_seg
    });
    out
}

/// Joins that insert a shared node on the new polyline (for subdividing the new segment).
#[must_use]
pub fn joins_on_new_polyline(joins: &[PlannedJoin]) -> Vec<(f32, BuildSiteTile)> {
    let mut pts: Vec<(f32, BuildSiteTile)> = joins
        .iter()
        .filter(|j| j.kind.shares_node())
        .filter(|j| matches!(
            j.kind,
            JoinKind::SpanOnNewEnd | JoinKind::SpanCrossSpan | JoinKind::Tee | JoinKind::EndOnEnd
        ))
        .map(|j| (j.on_new_t, j.at))
        .collect();
    // EndOnSpan uses the new line's own endpoint — already present as head/tail.
    pts.sort_by(|x, y| x.0.total_cmp(&y.0));
    pts.dedup_by(|x, y| x.1 == y.1);
    pts
}

/// Joins that insert a node onto an existing segment span.
#[must_use]
pub fn joins_on_existing(joins: &[PlannedJoin]) -> impl Iterator<Item = &PlannedJoin> {
    joins.iter().filter(|j| {
        j.kind.shares_node()
            && matches!(
                j.kind,
                JoinKind::EndOnSpan | JoinKind::SpanCrossSpan | JoinKind::EndOnEnd
            )
    })
}

/// IVec2 helper for ghost marker world placement (tile centre xz).
#[must_use]
pub fn join_marker_tile(join: &PlannedJoin) -> IVec2 {
    IVec2::new(join.at.x as i32, join.at.z as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(x: u32, z: u32) -> BuildSiteTile {
        BuildSiteTile { x, z }
    }

    fn span(
        id: u32,
        a: BuildSiteTile,
        b: BuildSiteTile,
        rail: bool,
        limited: bool,
    ) -> ExistingSpanRef {
        ExistingSpanRef {
            seg_id: id,
            span_index: 0,
            a,
            b,
            seg_head: a,
            seg_tail: b,
            is_rail: rail,
            limited_access: limited,
        }
    }

    #[test]
    fn t_junction_end_on_span() {
        let existing = [span(1, t(0, 10), t(40, 10), false, false)];
        let joins = plan_joins(
            &existing,
            t(20, 30),
            t(20, 10),
            NewLineClass {
                is_rail: false,
                limited_access: false,
            },
        );
        assert!(
            joins.iter().any(|j| j.kind == JoinKind::EndOnSpan && j.at == t(20, 10)),
            "{joins:?}"
        );
    }

    #[test]
    fn x_crossing_roads_share_node() {
        let existing = [span(1, t(0, 20), t(40, 20), false, false)];
        let joins = plan_joins(
            &existing,
            t(20, 0),
            t(20, 40),
            NewLineClass {
                is_rail: false,
                limited_access: false,
            },
        );
        assert!(
            joins.iter().any(|j| j.kind == JoinKind::SpanCrossSpan),
            "{joins:?}"
        );
    }

    #[test]
    fn motorway_crossing_is_grade_separated() {
        let existing = [span(1, t(0, 20), t(40, 20), false, true)];
        let joins = plan_joins(
            &existing,
            t(20, 0),
            t(20, 40),
            NewLineClass {
                is_rail: false,
                limited_access: false,
            },
        );
        assert!(
            joins.iter().any(|j| j.kind == JoinKind::GradeSeparated),
            "{joins:?}"
        );
        assert!(!joins.iter().any(|j| j.kind.shares_node() && j.kind == JoinKind::SpanCrossSpan));
    }

    #[test]
    fn road_rail_crossing_is_level_crossing() {
        let existing = [span(1, t(0, 20), t(40, 20), false, false)];
        let joins = plan_joins(
            &existing,
            t(20, 0),
            t(20, 40),
            NewLineClass {
                is_rail: true,
                limited_access: false,
            },
        );
        assert!(
            joins.iter().any(|j| j.kind == JoinKind::LevelCrossing),
            "{joins:?}"
        );
        assert!(!joins.iter().any(|j| j.kind.shares_node()));
    }
}
