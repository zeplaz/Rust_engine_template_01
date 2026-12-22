//! PLAN-3D-UNITS-v1 **U-1** — in-engine voxel mesher from `vehicle_grammar_v1`.
//!
//! Builds one deterministic mesh per family × [`VehicleMeshState`] at load.
//! Presentation-only: never writes sim. U-2 will instance these meshes.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};

use crate::presentation::vehicle_grammar::{
    BoxPart, ColorSlot, PartId, SocketName, StatePalette, VehicleGrammar, VehicleGrammarRegistry,
    VehicleGrammarRegistryRes, VehicleMeshState,
};

/// CPU mesh produced by the grammar mesher (instancing-ready in U-2).
#[derive(Clone, Debug)]
pub struct VehicleVoxelMesh {
    pub family_id: String,
    pub state: VehicleMeshState,
    pub seed: u64,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// Sockets active for this state (subset + grammar transforms).
    pub sockets: Vec<(SocketName, [f32; 3])>,
    pub ground_contact_y: f32,
    /// Stable hash of geometry + seed (same seed ⇒ same hash across runs).
    pub mesh_hash: u64,
}

impl VehicleVoxelMesh {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    #[must_use]
    pub fn into_bevy_mesh(self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// All family × state meshes baked once at Startup.
#[derive(Resource, Debug, Default)]
pub struct VehicleVoxelMeshCatalog {
    pub by_key: HashMap<(String, VehicleMeshState), VehicleVoxelMesh>,
    pub bake_errors: Vec<String>,
}

impl VehicleVoxelMeshCatalog {
    #[must_use]
    pub fn get(&self, family: &str, state: VehicleMeshState) -> Option<&VehicleVoxelMesh> {
        self.by_key.get(&(family.to_string(), state))
    }
}

#[derive(Default)]
struct MeshAccum {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl MeshAccum {
    fn solid_box(&mut self, center: Vec3, size: Vec3, color: [f32; 4], bend: f32) {
        let half = size * 0.5;
        let mut lo = center - half;
        let mut hi = center + half;
        // Deterministic scorch bend: nudge max corner slightly.
        if bend > 0.0 {
            hi.y *= 1.0 - bend * 0.15;
            lo.x += bend * 0.05 * size.x;
        }
        let uv_n = |n: Vec3| n;
        let corners = |y0: f32, y1: f32| {
            [
                Vec3::new(lo.x, y1, lo.z),
                Vec3::new(hi.x, y1, lo.z),
                Vec3::new(hi.x, y1, hi.z),
                Vec3::new(lo.x, y1, hi.z),
                Vec3::new(lo.x, y0, lo.z),
                Vec3::new(hi.x, y0, lo.z),
                Vec3::new(hi.x, y0, hi.z),
                Vec3::new(lo.x, y0, hi.z),
            ]
        };
        let c = corners(lo.y, hi.y);
        // top, bottom, +z, -z, +x, -x
        self.quad([c[0], c[1], c[2], c[3]], uv_n(Vec3::Y), color);
        self.quad([c[7], c[6], c[5], c[4]], uv_n(Vec3::NEG_Y), color);
        self.quad([c[3], c[2], c[6], c[7]], uv_n(Vec3::Z), color);
        self.quad([c[1], c[0], c[4], c[5]], uv_n(Vec3::NEG_Z), color);
        self.quad([c[1], c[5], c[6], c[2]], uv_n(Vec3::X), color);
        self.quad([c[0], c[3], c[7], c[4]], uv_n(Vec3::NEG_X), color);
    }

    fn quad(&mut self, p: [Vec3; 4], n: Vec3, c: [f32; 4]) {
        let base = self.positions.len() as u32;
        let face = (p[1] - p[0]).cross(p[2] - p[0]);
        let order: [usize; 4] = if face.dot(n) >= 0.0 {
            [0, 1, 2, 3]
        } else {
            [0, 3, 2, 1]
        };
        for k in order {
            self.positions.push(p[k].to_array());
            self.normals.push(n.to_array());
            self.colors.push(c);
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

fn snap(v: f32, res: f32) -> f32 {
    if res <= 0.0 {
        return v;
    }
    (v / res).round() * res
}

fn snap3(v: Vec3, res: f32) -> Vec3 {
    Vec3::new(snap(v.x, res), snap(v.y, res), snap(v.z, res))
}

fn slot_color(grammar: &VehicleGrammar, slot: ColorSlot, palette: StatePalette) -> [f32; 4] {
    if matches!(palette, StatePalette::Charred | StatePalette::Scorch) {
        let c = grammar.livery.charred;
        return if matches!(palette, StatePalette::Scorch) {
            [
                (c[0] * 0.7 + 0.15).min(1.0),
                (c[1] * 0.5).min(1.0),
                (c[2] * 0.4).min(1.0),
                c[3],
            ]
        } else {
            c
        };
    }
    match slot {
        ColorSlot::Body | ColorSlot::Faction => grammar.livery.body,
        ColorSlot::Trim => grammar.livery.trim,
        ColorSlot::Glass => grammar.livery.glass,
        ColorSlot::Cargo => {
            if grammar.livery.cargo != [0.0; 4] {
                grammar.livery.cargo
            } else {
                grammar.livery.trim
            }
        }
        ColorSlot::Charred => {
            if grammar.livery.charred != [0.0; 4] {
                grammar.livery.charred
            } else {
                [0.1, 0.09, 0.08, 1.0]
            }
        }
    }
}

fn part_color(grammar: &VehicleGrammar, slot: ColorSlot, palette: StatePalette) -> [f32; 4] {
    slot_color(grammar, slot, palette)
}

fn emit_box_part(
    accum: &mut MeshAccum,
    grammar: &VehicleGrammar,
    part: &BoxPart,
    res: f32,
    bend: f32,
    palette: StatePalette,
) {
    let center = snap3(Vec3::from_array(part.center_m), res);
    let size = snap3(Vec3::from_array(part.size_m).max(Vec3::splat(res)), res);
    let color = part_color(grammar, part.color_slot, palette);
    accum.solid_box(center, size, color, bend);
}

fn emit_wheels(
    accum: &mut MeshAccum,
    grammar: &VehicleGrammar,
    res: f32,
    bend: f32,
    palette: StatePalette,
) {
    let Some(w) = &grammar.wheels else {
        return;
    };
    let color = part_color(grammar, w.color_slot, palette);
    let radius = w.diameter_m * 0.5;
    let y = grammar.ground_contact_y + radius;
    let axles = (w.count / 2).max(1);
    let span = w.axle_spacing_m * (axles.saturating_sub(1) as f32).max(0.0);
    let start_x = -span * 0.5;
    for i in 0..axles {
        let x = start_x + w.axle_spacing_m * i as f32;
        for side in [-1.0_f32, 1.0] {
            let center = snap3(Vec3::new(x, y, side * w.track_width_m), res);
            let size = snap3(Vec3::new(radius * 1.4, w.diameter_m, radius * 0.7), res);
            accum.solid_box(center, size, color, bend * 0.5);
        }
    }
}

fn emit_tracks(
    accum: &mut MeshAccum,
    grammar: &VehicleGrammar,
    res: f32,
    bend: f32,
    palette: StatePalette,
) {
    let Some(t) = &grammar.tracks else {
        return;
    };
    let color = part_color(grammar, t.color_slot, palette);
    let y = grammar.ground_contact_y + t.height_m * 0.5;
    for side in [-1.0_f32, 1.0] {
        let center = snap3(Vec3::new(0.0, y, side * t.track_width_m), res);
        let size = snap3(Vec3::new(t.run_length_m, t.height_m, res.max(0.2)), res);
        accum.solid_box(center, size, color, bend * 0.4);
        let wheels = t.road_wheels.max(1);
        let span = t.run_length_m * 0.8;
        let start = -span * 0.5;
        let step = if wheels > 1 {
            span / (wheels - 1) as f32
        } else {
            0.0
        };
        for i in 0..wheels {
            let x = start + step * i as f32;
            let wc = snap3(
                Vec3::new(x, grammar.ground_contact_y + t.height_m * 0.35, side * t.track_width_m),
                res,
            );
            let ws = snap3(Vec3::splat(t.height_m * 0.55), res);
            accum.solid_box(wc, ws, color, 0.0);
        }
    }
}

fn emit_cargo(accum: &mut MeshAccum, grammar: &VehicleGrammar, res: f32, palette: StatePalette) {
    let Some(bed) = grammar.socket(SocketName::CargoBed) else {
        return;
    };
    let color = slot_color(grammar, ColorSlot::Cargo, palette);
    let center = snap3(
        Vec3::from_array(bed.translation_m) + Vec3::new(0.0, 0.35, 0.0),
        res,
    );
    let size = snap3(
        Vec3::new(
            grammar.proportions.length_m * 0.35,
            0.7,
            grammar.proportions.width_m * 0.7,
        ),
        res,
    );
    accum.solid_box(center, size, color, 0.0);
}

/// A pair of lamps at each lit headlight or taillight socket (U-4). They start inside the outermost
/// hull face and reach at least to the socket, so no hull hides them and none floats.
fn emit_lamps(accum: &mut MeshAccum, grammar: &VehicleGrammar, res: f32, lit: &[SocketName]) {
    for name in lit {
        let color = match name {
            SocketName::Headlights => [1.0, 0.93, 0.7, 1.0],
            SocketName::Taillights => [0.95, 0.08, 0.05, 1.0],
            _ => continue,
        };
        let Some(socket) = grammar.socket(*name) else {
            continue;
        };
        let [x, y, z] = socket.translation_m;
        let side = if x < 0.0 { -1.0_f32 } else { 1.0 };
        let hull = [Some(&grammar.chassis), grammar.cab.as_ref(), grammar.bed_or_hull.as_ref()]
            .into_iter()
            .flatten()
            .map(|p| side * snap(p.center_m[0], res) + snap(p.size_m[0].max(res), res) * 0.5)
            .fold(0.0_f32, f32::max);
        let (inner, outer) = (hull - 0.1, (hull + 0.15).max(side * x));
        for lamp in [-1.0_f32, 1.0] {
            accum.solid_box(
                Vec3::new(side * (inner + outer) * 0.5, y, z + lamp * grammar.proportions.width_m * 0.34),
                Vec3::new(outer - inner, 0.4, 0.5),
                color,
                0.0,
            );
        }
    }
}

/// Mesh one family × state. Pure / deterministic for a fixed grammar + seed.
#[must_use]
pub fn mesh_vehicle_state(grammar: &VehicleGrammar, state: VehicleMeshState) -> VehicleVoxelMesh {
    let rule = grammar.state_rules.for_state(state);
    let res = grammar.voxel_resolution_m.max(0.05);
    let bend = rule.bend_factor.clamp(0.0, 1.0);
    let palette = rule.palette.unwrap_or(StatePalette::Default);
    let mut drop: Vec<PartId> = rule.drop_parts.clone();
    if matches!(state, VehicleMeshState::Wreck) {
        // Wreck collapses toward wreck_pivot — drop tall parts.
        if !drop.contains(&PartId::Turret) {
            drop.push(PartId::Turret);
        }
        if !drop.contains(&PartId::Barrel) {
            drop.push(PartId::Barrel);
        }
        if !drop.contains(&PartId::Cab) {
            drop.push(PartId::Cab);
        }
    }

    let loaded: &[PartId] = if matches!(state, VehicleMeshState::NightFull) {
        &grammar.state_rules.full.parts
    } else {
        &[]
    };
    let added = loaded.iter().filter(|part| !rule.parts.contains(part));

    let mut accum = MeshAccum::default();
    for part in rule.parts.iter().chain(added) {
        if drop.contains(part) {
            continue;
        }
        match part {
            PartId::Chassis => {
                emit_box_part(&mut accum, grammar, &grammar.chassis, res, bend, palette);
            }
            PartId::Cab => {
                if let Some(cab) = &grammar.cab {
                    emit_box_part(&mut accum, grammar, cab, res, bend, palette);
                }
            }
            PartId::BedOrHull => {
                if let Some(bed) = &grammar.bed_or_hull {
                    emit_box_part(&mut accum, grammar, bed, res, bend, palette);
                }
            }
            PartId::Turret => {
                if let Some(t) = &grammar.turret {
                    let center = snap3(Vec3::from_array(t.center_m), res);
                    let size = snap3(Vec3::from_array(t.size_m).max(Vec3::splat(res)), res);
                    let color = part_color(grammar, t.color_slot, palette);
                    let wreck_bend = if matches!(state, VehicleMeshState::Wreck) {
                        0.45
                    } else {
                        bend
                    };
                    accum.solid_box(center, size, color, wreck_bend);
                }
            }
            PartId::Barrel => {
                if let Some(b) = &grammar.barrel {
                    let center = snap3(Vec3::from_array(b.center_m), res);
                    let size = snap3(Vec3::from_array(b.size_m).max(Vec3::splat(res * 0.5)), res);
                    let color = part_color(grammar, b.color_slot, palette);
                    accum.solid_box(center, size, color, bend * 0.3);
                }
            }
            PartId::Wheels => emit_wheels(&mut accum, grammar, res, bend, palette),
            PartId::Tracks => emit_tracks(&mut accum, grammar, res, bend, palette),
            PartId::Cargo => emit_cargo(&mut accum, grammar, res, palette),
        }
    }

    emit_lamps(&mut accum, grammar, res, &rule.lit_sockets);

    // Wreck: shift body toward collapse socket.
    if matches!(state, VehicleMeshState::Wreck) {
        if let Some(pivot) = grammar.socket(SocketName::WreckPivot) {
            let p = Vec3::from_array(pivot.translation_m);
            for pos in &mut accum.positions {
                pos[1] = grammar.ground_contact_y
                    + (pos[1] - grammar.ground_contact_y) * 0.45
                    + (p.y - grammar.ground_contact_y) * 0.1;
                pos[0] += (p.x - pos[0]) * 0.08;
            }
        }
    }

    let mut sockets: Vec<(SocketName, [f32; 3])> = grammar
        .sockets
        .iter()
        .map(|s| (s.name, s.translation_m))
        .collect();
    // State-enabled sockets first for consumers.
    for name in rule
        .enable_sockets
        .iter()
        .chain(rule.lit_sockets.iter())
        .chain(rule.attach_sockets.iter())
    {
        if !sockets.iter().any(|(n, _)| n == name) {
            if let Some(s) = grammar.socket(*name) {
                sockets.push((*name, s.translation_m));
            }
        }
    }

    let mesh_hash = hash_mesh(
        grammar.seed,
        state,
        &accum.positions,
        &accum.indices,
        &accum.colors,
    );

    VehicleVoxelMesh {
        family_id: grammar.family_id.clone(),
        state,
        seed: grammar.seed,
        positions: accum.positions,
        normals: accum.normals,
        colors: accum.colors,
        indices: accum.indices,
        sockets,
        ground_contact_y: grammar.ground_contact_y,
        mesh_hash,
    }
}

fn hash_mesh(
    seed: u64,
    state: VehicleMeshState,
    positions: &[[f32; 3]],
    indices: &[u32],
    colors: &[[f32; 4]],
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    seed.hash(&mut h);
    state.as_str().hash(&mut h);
    positions.len().hash(&mut h);
    indices.len().hash(&mut h);
    for p in positions {
        for c in p {
            c.to_bits().hash(&mut h);
        }
    }
    for i in indices {
        i.hash(&mut h);
    }
    for c in colors {
        for ch in c {
            ch.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// Bake every loaded family × state into [`VehicleVoxelMeshCatalog`].
pub fn bake_vehicle_voxel_meshes(registry: &VehicleGrammarRegistry) -> VehicleVoxelMeshCatalog {
    let mut catalog = VehicleVoxelMeshCatalog::default();
    for (family_id, grammar) in &registry.by_family {
        for state in VehicleMeshState::ALL {
            let mesh = mesh_vehicle_state(grammar, state);
            if mesh.is_empty() {
                catalog.bake_errors.push(format!(
                    "{family_id}/{} produced empty mesh",
                    state.as_str()
                ));
                continue;
            }
            catalog
                .by_key
                .insert((family_id.clone(), state), mesh);
        }
    }
    catalog
}

pub fn bake_vehicle_voxel_meshes_system(
    grammar: Res<VehicleGrammarRegistryRes>,
    mut catalog: ResMut<VehicleVoxelMeshCatalog>,
) {
    *catalog = bake_vehicle_voxel_meshes(&grammar.registry);
    if !catalog.bake_errors.is_empty() {
        bevy::log::warn!("vehicle voxel bake errors: {:?}", catalog.bake_errors);
    }
}

/// Lowest Y among mesh positions — used for ground-contact tests.
#[must_use]
pub fn mesh_min_y(mesh: &VehicleVoxelMesh) -> f32 {
    mesh.positions
        .iter()
        .map(|p| p[1])
        .fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::vehicle_grammar::{
        load_vehicle_grammar_registry, REQUIRED_FAMILIES, SocketName,
    };

    #[test]
    fn all_families_mesh_all_states() {
        let registry = load_vehicle_grammar_registry();
        assert!(registry.load_errors.is_empty(), "{:?}", registry.load_errors);
        let catalog = bake_vehicle_voxel_meshes(&registry);
        assert!(catalog.bake_errors.is_empty(), "{:?}", catalog.bake_errors);
        for id in REQUIRED_FAMILIES {
            for state in VehicleMeshState::ALL {
                let mesh = catalog
                    .get(id, state)
                    .unwrap_or_else(|| panic!("missing mesh {id}/{}", state.as_str()));
                assert!(!mesh.is_empty(), "{id}/{} empty", state.as_str());
                assert!(mesh.mesh_hash != 0 || mesh.positions.len() < 4);
            }
        }
    }

    /// Artist Studio previews vehicles with its own copy of this mesher (`vehicle_document.py`).
    /// `test_vehicle_document.py` holds that copy to the same file.
    #[test]
    fn studio_vehicles_mesh_like_the_studio_preview() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tools/mcp/python/tests/fixtures/vehicle_mesh_v1.json");
        let text = std::fs::read_to_string(path).expect("fixture");
        let fixture: serde_json::Value = serde_json::from_str(&text).expect("fixture json");
        let close = |got: [f32; 3], want: &serde_json::Value, what: &str| {
            for (axis, value) in got.iter().enumerate() {
                let want = want[axis].as_f64().expect("number") as f32;
                assert!((value - want).abs() < 2e-3, "{what}[{axis}]: {value} is not {want}");
            }
        };
        for row in fixture["vehicles"].as_array().expect("vehicles") {
            let g: VehicleGrammar = ron::from_str(row["ron"].as_str().expect("ron")).expect("loads");
            crate::presentation::vehicle_grammar::validate_vehicle_grammar(&g).expect("valid");
            for state in VehicleMeshState::ALL {
                let what = format!("{} {}", g.family_id, state.as_str());
                let want = &row["states"][state.as_str()];
                let mesh = mesh_vehicle_state(&g, state);
                assert_eq!(mesh.positions.len() as u64, want["quads"].as_u64().expect("quads") * 4, "{what}");
                let n = mesh.positions.len() as f32;
                let fold = |start: f32, f: fn(f32, f32) -> f32| {
                    [0, 1, 2].map(|a| mesh.positions.iter().map(|p| p[a]).fold(start, f))
                };
                close(fold(f32::MAX, f32::min), &want["low"], &format!("{what} low"));
                close(fold(f32::MIN, f32::max), &want["high"], &format!("{what} high"));
                close(fold(0.0, |a, b| a + b).map(|v| v / n), &want["mean"], &format!("{what} mean"));
                let colour = [0, 1, 2].map(|a| mesh.colors.iter().map(|c| c[a]).sum::<f32>() / n);
                close(colour, &want["colour"], &format!("{what} colour"));
            }
        }
    }

    #[test]
    fn night_keeps_the_load_of_a_full_vehicle() {
        let registry = load_vehicle_grammar_registry();
        for id in ["civ_truck_01", "ural_01", "bus_01", "train_wagon_01"] {
            let g = registry.get(id).expect(id);
            let count = |state| mesh_vehicle_state(g, state).positions.len();
            let lamps = count(VehicleMeshState::Night) - count(VehicleMeshState::Empty);
            assert!(count(VehicleMeshState::NightFull) > count(VehicleMeshState::Night), "{id}");
            assert_eq!(count(VehicleMeshState::NightFull), count(VehicleMeshState::Full) + lamps, "{id}");
        }
    }

    /// Night adds white lamps beyond the front hull face and red ones behind the back, by day none.
    #[test]
    fn night_lamps_show_outside_the_hull_of_every_powered_vehicle() {
        let registry = load_vehicle_grammar_registry();
        for id in REQUIRED_FAMILIES {
            let g = registry.get(id).expect(id);
            let day = mesh_vehicle_state(g, VehicleMeshState::Empty);
            let night = mesh_vehicle_state(g, VehicleMeshState::Night);
            let lamps = &night.positions[day.positions.len()..];
            assert_eq!(night.positions[..day.positions.len()], day.positions[..], "{id}");
            if *id == "train_wagon_01" {
                assert!(lamps.is_empty(), "a train is lit at its engine");
                continue;
            }
            assert_eq!(lamps.len(), 4 * 24, "{id}");
            // Barrels reach further than the lamps, so compare with the hull boxes only.
            let hull = [Some(&g.chassis), g.cab.as_ref(), g.bed_or_hull.as_ref()];
            let reach = |s: f32| {
                hull.iter().flatten().map(|p| s * p.center_m[0] + p.size_m[0] * 0.5).fold(0.0_f32, f32::max)
            };
            let colors = &night.colors[day.positions.len()..];
            for (s, red) in [(1.0_f32, false), (-1.0, true)] {
                let own = || lamps.iter().zip(colors).filter(|(_, c)| (c[1] < 0.5) == red);
                assert_eq!(own().count(), 48, "{id}");
                assert!(own().all(|(p, _)| s * p[0] > 0.0), "{id}");
                let tip = own().map(|(p, _)| s * p[0]).fold(0.0_f32, f32::max);
                assert!(tip > reach(s), "{id}: {tip} is hidden behind {}", reach(s));
            }
        }
    }

    #[test]
    fn ground_contact_near_plane() {
        let registry = load_vehicle_grammar_registry();
        let catalog = bake_vehicle_voxel_meshes(&registry);
        for id in REQUIRED_FAMILIES {
            let mesh = catalog.get(id, VehicleMeshState::Empty).expect(id);
            let min_y = mesh_min_y(mesh);
            // Wheel/track bottoms should sit on (or within one voxel of) the contact plane.
            let tol = registry
                .get(id)
                .map(|g| g.voxel_resolution_m * 1.5)
                .unwrap_or(0.4);
            assert!(
                (min_y - mesh.ground_contact_y).abs() <= tol,
                "{id}: min_y={min_y} contact={} tol={tol}",
                mesh.ground_contact_y
            );
        }
    }

    #[test]
    fn same_seed_same_mesh_hash() {
        let registry = load_vehicle_grammar_registry();
        let g = registry.get("civ_truck_01").expect("civ_truck_01");
        let a = mesh_vehicle_state(g, VehicleMeshState::Empty);
        let b = mesh_vehicle_state(g, VehicleMeshState::Empty);
        assert_eq!(a.mesh_hash, b.mesh_hash);
        assert_eq!(a.positions, b.positions);
        assert_eq!(a.indices, b.indices);

        let catalog1 = bake_vehicle_voxel_meshes(&registry);
        let catalog2 = bake_vehicle_voxel_meshes(&registry);
        for id in REQUIRED_FAMILIES {
            for state in VehicleMeshState::ALL {
                let h1 = catalog1.get(id, state).unwrap().mesh_hash;
                let h2 = catalog2.get(id, state).unwrap().mesh_hash;
                assert_eq!(h1, h2, "{id}/{}", state.as_str());
            }
        }
    }

    #[test]
    fn sockets_survive_meshing() {
        let registry = load_vehicle_grammar_registry();
        let catalog = bake_vehicle_voxel_meshes(&registry);
        let truck = catalog
            .get("civ_truck_01", VehicleMeshState::Full)
            .expect("truck full");
        assert!(
            truck
                .sockets
                .iter()
                .any(|(n, _)| *n == SocketName::CargoBed),
            "cargo_bed socket"
        );
        let mbt = catalog
            .get("mbt_01", VehicleMeshState::Empty)
            .expect("mbt");
        assert!(mbt.sockets.iter().any(|(n, _)| *n == SocketName::Muzzle));
    }
}
