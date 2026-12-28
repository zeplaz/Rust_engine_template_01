//! Chamfer cuts on a grammar box. A chamfer only removes volume.

use super::types::Chamfer;

pub const CHAMFER_EDGES: [&str; 12] = [
    "x+y+", "x+y-", "x-y+", "x-y-", "x+z+", "x+z-", "x-z+", "x-z-", "y+z+", "y+z-", "y-z+", "y-z-",
];

/// Why the Studio refuses this chamfer list, or `None` when every entry can be cut.
#[must_use]
pub fn chamfer_problem(chamfers: &[Chamfer], size_m: [f32; 3]) -> Option<String> {
    if chamfers.len() > 4 {
        return Some("A part can carry at most four chamfers.".into());
    }
    let mut seen = Vec::new();
    for chamfer in chamfers {
        let Some((axis_a, axis_b)) = edge_axes(&chamfer.edge) else {
            return Some(format!("Unknown chamfer edge {}.", chamfer.edge));
        };
        if seen.iter().any(|edge| edge == &chamfer.edge) {
            return Some(format!("Chamfer edge {} is listed twice.", chamfer.edge));
        }
        seen.push(chamfer.edge.clone());
        for (axis, setback) in [(axis_a, chamfer.setback_m[0]), (axis_b, chamfer.setback_m[1])] {
            if !setback.is_finite() || setback < 0.0 {
                return Some(format!("Chamfer {} needs a set-back of zero or more.", chamfer.edge));
            }
            if setback > size_m[axis] + 1e-4 {
                return Some(format!(
                    "Chamfer {} set-back {setback} m is past the {:.3} m face.",
                    chamfer.edge, size_m[axis]
                ));
            }
        }
    }
    None
}

/// True when this box-local point stays after every chamfer. `local` is metres from the box minimum.
#[must_use]
pub fn chamfer_keeps(local: [f32; 3], size_m: [f32; 3], chamfers: &[Chamfer]) -> bool {
    for chamfer in chamfers {
        let Some((axis_a, sign_a, axis_b, sign_b)) = edge_faces(&chamfer.edge) else {
            continue;
        };
        let dist = |axis: usize, positive: bool| {
            if positive {
                size_m[axis] - local[axis]
            } else {
                local[axis]
            }
        };
        let (sa, sb) = (chamfer.setback_m[0], chamfer.setback_m[1]);
        if sa <= 0.0 || sb <= 0.0 {
            continue;
        }
        if dist(axis_a, sign_a) / sa + dist(axis_b, sign_b) / sb < 1.0 {
            return false;
        }
    }
    true
}

fn edge_axes(edge: &str) -> Option<(usize, usize)> {
    edge_faces(edge).map(|(a, _, b, _)| (a, b))
}

fn edge_faces(edge: &str) -> Option<(usize, bool, usize, bool)> {
    let bytes = edge.as_bytes();
    if bytes.len() != 4 {
        return None;
    }
    let face = |axis: u8, sign: u8| -> Option<(usize, bool)> {
        let axis = match axis {
            b'x' => 0,
            b'y' => 1,
            b'z' => 2,
            _ => return None,
        };
        let positive = match sign {
            b'+' => true,
            b'-' => false,
            _ => return None,
        };
        Some((axis, positive))
    };
    let (a, sa) = face(bytes[0], bytes[1])?;
    let (b, sb) = face(bytes[2], bytes[3])?;
    (a != b).then_some((a, sa, b, sb))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(edge: &str, a: f32, b: f32) -> Chamfer {
        Chamfer { edge: edge.into(), setback_m: [a, b] }
    }

    #[test]
    fn a_full_face_setback_matches_a_wedge_plane() {
        let size = [2.0, 1.0, 1.0];
        let chamfer = [cut("x+y+", 2.0, 1.0)];
        assert!(chamfer_problem(&chamfer, size).is_none());
        // Front-top corner is cut; the opposite corner stays.
        assert!(!chamfer_keeps([1.9, 0.9, 0.5], size, &chamfer));
        assert!(chamfer_keeps([0.1, 0.1, 0.5], size, &chamfer));
    }

    #[test]
    fn studio_reasons_cover_each_refusal() {
        let size = [2.0, 1.0, 1.0];
        assert!(chamfer_problem(&[cut("nope", 0.1, 0.1)], size).unwrap().contains("Unknown"));
        assert!(chamfer_problem(&[cut("x+y+", -0.1, 0.1)], size).unwrap().contains("zero or more"));
        assert!(chamfer_problem(&[cut("x+y+", 3.0, 0.1)], size).unwrap().contains("past"));
        assert!(chamfer_problem(&[cut("x+y+", 0.1, 0.1), cut("x+y+", 0.2, 0.2)], size)
            .unwrap()
            .contains("twice"));
        let five = [
            cut("x+y+", 0.1, 0.1),
            cut("x+y-", 0.1, 0.1),
            cut("x-y+", 0.1, 0.1),
            cut("x-y-", 0.1, 0.1),
            cut("x+z+", 0.1, 0.1),
        ];
        assert!(chamfer_problem(&five, size).unwrap().contains("four"));
    }
}
