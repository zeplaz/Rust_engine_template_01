//! Terrain brush shape / Bresenham / tool kinds (M3).

use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

use crate::engine::InGameEditorState;
use crate::gui::editor::editor_world_commit_bridge::{
    EditorTileEditCommitted, EditorTileEditKind,
};
use crate::gui::DeprecatedInteraction;
use crate::terrain::family::{TerrainFamilyId, DEFAULT_TERRAIN_FAMILY_ID};
use crate::terrain::generation::brush_tile_inclusive_bounds;
use crate::terrain::generation::world_generator_enhanced::{
    Height, TerrainType, TileMarker, WorldGenParams,
};

use super::{MapEditorHover, MapEditorMinimapImage, HEIGHT_WORLD_SCALE};

/// Terrain brush footprint in the XZ tile plane (column = x, row = z).
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum MapEditorBrushShape {
    #[default]
    Disk,
    Square,
    Diamond,
}

impl MapEditorBrushShape {
    pub(crate) const ALL: [Self; 3] = [Self::Disk, Self::Square, Self::Diamond];

    pub(crate) fn next(self) -> Self {
        let i = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Disk => "Disk",
            Self::Square => "Square",
            Self::Diamond => "Diamond",
        }
    }
}

#[inline]
pub(crate) fn tile_in_brush(
    shape: MapEditorBrushShape,
    cx: f32,
    cy: f32,
    tx: f32,
    tz: f32,
    r: f32,
) -> bool {
    let dx = tx - cx;
    let dz = tz - cy;
    match shape {
        MapEditorBrushShape::Disk => dx * dx + dz * dz <= r * r,
        MapEditorBrushShape::Square => dx.abs() <= r && dz.abs() <= r,
        MapEditorBrushShape::Diamond => dx.abs() + dz.abs() <= r,
    }
}

/// Raster-ordered grid cells from `(x0,y0)` to `(x1,y1)` inclusive (tile column, tile row).
pub(crate) fn bresenham_tile_line(x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let xa = x0 as i32;
    let ya = y0 as i32;
    let xb = x1 as i32;
    let yb = y1 as i32;
    let dx = (xb - xa).abs();
    let dy = -(yb - ya).abs();
    let sx = if xa < xb { 1 } else { -1 };
    let sy = if ya < yb { 1 } else { -1 };
    let mut err = dx + dy;
    let mut x = xa;
    let mut y = ya;
    loop {
        if x >= 0 && y >= 0 {
            out.push((x as u32, y as u32));
        }
        if x == xb && y == yb {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    out
}

/// Terrain tool sub-mode: height sculpt vs biome repaint.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum MapEditorTerrainPaint {
    #[default]
    Height,
    Biome,
}

/// Brush / tool kind for palettes; kept in sync with [`InGameEditorState`].
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum MapEditorToolKind {
    #[default]
    Select,
    Terrain,
    Road,
    /// Footprint placement — not yet implemented (see palette copy).
    Building,
    /// Curves / tiles distinct from roads — not yet implemented.
    Rail,
}

impl MapEditorToolKind {
    pub(crate) fn to_in_game(self) -> InGameEditorState {
        match self {
            MapEditorToolKind::Select => InGameEditorState::Select,
            MapEditorToolKind::Terrain => InGameEditorState::Terrain,
            MapEditorToolKind::Road => InGameEditorState::Road,
            MapEditorToolKind::Building => InGameEditorState::Create,
            MapEditorToolKind::Rail => InGameEditorState::Rail,
        }
    }

    pub(crate) const ALL: [Self; 5] = [
        Self::Select,
        Self::Terrain,
        Self::Road,
        Self::Building,
        Self::Rail,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            MapEditorToolKind::Select => "Select",
            MapEditorToolKind::Terrain => "Terrain",
            MapEditorToolKind::Road => "Road",
            MapEditorToolKind::Building => "Building (stub)",
            MapEditorToolKind::Rail => "Rail (stub)",
        }
    }
}

#[derive(Resource, Clone)]
pub struct MapEditorTool {
    pub kind: MapEditorToolKind,
    pub brush_radius: f32,
    pub brush_shape: MapEditorBrushShape,
    pub terrain_paint: MapEditorTerrainPaint,
    /// Biome family (manual override only) — dense id into [`TerrainFamilyRegistry`].
    pub paint_biome: TerrainFamilyId,
}

impl Default for MapEditorTool {
    fn default() -> Self {
        Self {
            kind: MapEditorToolKind::default(),
            brush_radius: 3.0,
            brush_shape: MapEditorBrushShape::default(),
            terrain_paint: MapEditorTerrainPaint::default(),
            paint_biome: DEFAULT_TERRAIN_FAMILY_ID,
        }
    }
}

pub(crate) fn sync_tool_to_substate(tool: &MapEditorTool, next_sub: &mut NextState<InGameEditorState>) {
    NextState::set_if_different(next_sub, tool.kind.to_in_game());
}

#[inline]
pub(crate) fn emit_editor_tile_commit_for_brush(
    edit_commits: &mut MessageWriter<EditorTileEditCommitted>,
    params: &WorldGenParams,
    cx: u32,
    cy: u32,
    radius: f32,
    kind: EditorTileEditKind,
) {
    if params.width == 0 || params.height == 0 {
        return;
    }
    let (mut min, mut max) = brush_tile_inclusive_bounds(cx, cy, radius);
    let mx = params.width - 1;
    let mz = params.height - 1;
    min.x = min.x.min(mx);
    min.y = min.y.min(mz);
    max.x = max.x.min(mx);
    max.y = max.y.min(mz);
    edit_commits.write(EditorTileEditCommitted {
        min_tile: min,
        max_tile: max,
        kind,
    });
}

/// Normalised height change per brush dab ([`Height`] is 0…1; ×[`HEIGHT_WORLD_SCALE`] in world units).
pub const BRUSH_HEIGHT_STEP: f32 = 0.01;

/// What one brush dab does to the tiles under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapEditorBrushEffect {
    Raise,
    Lower,
    Biome(TerrainFamilyId),
}

impl MapEditorBrushEffect {
    fn commit_kind(self) -> EditorTileEditKind {
        match self {
            Self::Raise | Self::Lower => EditorTileEditKind::TerrainHeight,
            Self::Biome(_) => EditorTileEditKind::TerrainBiome,
        }
    }
}

/// Request: one brush dab centred on a tile. Sent by minimap input, applied by
/// [`map_editor_apply_brush_strokes`] (the only writer of editor tiles for brushes).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct MapEditorBrushStroke {
    pub center: (u32, u32),
    pub radius: f32,
    pub shape: MapEditorBrushShape,
    pub effect: MapEditorBrushEffect,
}

/// Minimap cursor (`RelativeCursorPosition::normalized`, −0.5…0.5) → tile (column, row).
pub(crate) fn minimap_cursor_to_tile(normalized: Vec2, width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let u = normalized.x + 0.5;
    let v = normalized.y + 0.5;
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return None;
    }
    let x = ((u * width as f32) as u32).min(width - 1);
    let z = ((v * height as f32) as u32).min(height - 1);
    Some((x, z))
}

/// Dab centres for a drag: first press dabs `now`; moving dabs every tile on the line after `last`.
pub(crate) fn brush_drag_centers(last: Option<(u32, u32)>, now: (u32, u32)) -> Vec<(u32, u32)> {
    match last {
        None => vec![now],
        Some(prev) if prev == now => Vec::new(),
        Some(prev) => bresenham_tile_line(prev.0, prev.1, now.0, now.1)
            .into_iter()
            .skip(1)
            .collect(),
    }
}

fn brush_effect_for(tool: &MapEditorTool, lower: bool) -> MapEditorBrushEffect {
    match tool.terrain_paint {
        MapEditorTerrainPaint::Biome => MapEditorBrushEffect::Biome(tool.paint_biome),
        MapEditorTerrainPaint::Height if lower => MapEditorBrushEffect::Lower,
        MapEditorTerrainPaint::Height => MapEditorBrushEffect::Raise,
    }
}

/// Minimap hover + Terrain-tool drag → [`MapEditorBrushStroke`] requests (Shift lowers). Writes no tiles.
pub(crate) fn map_editor_minimap_brush_input(
    minimap: Query<(&DeprecatedInteraction, &RelativeCursorPosition), With<MapEditorMinimapImage>>,
    keys: Res<ButtonInput<KeyCode>>,
    tool: Res<MapEditorTool>,
    params: Res<WorldGenParams>,
    mut hover: ResMut<MapEditorHover>,
    mut strokes: MessageWriter<MapEditorBrushStroke>,
    mut last_dab: Local<Option<(u32, u32)>>,
) {
    let Some((interaction, cursor)) = minimap.iter().next() else {
        if hover.tile.is_some() {
            hover.tile = None;
        }
        *last_dab = None;
        return;
    };
    let tile = cursor
        .normalized
        .filter(|_| cursor.cursor_over())
        .and_then(|n| minimap_cursor_to_tile(n, params.width, params.height));
    if hover.tile != tile {
        hover.tile = tile;
    }
    let painting =
        tool.kind == MapEditorToolKind::Terrain && *interaction == DeprecatedInteraction::Pressed;
    let Some(now) = tile.filter(|_| painting) else {
        *last_dab = None;
        return;
    };
    let lower = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let effect = brush_effect_for(&tool, lower);
    for center in brush_drag_centers(*last_dab, now) {
        strokes.write(MapEditorBrushStroke {
            center,
            radius: tool.brush_radius,
            shape: tool.brush_shape,
            effect,
        });
    }
    *last_dab = Some(now);
}

/// Apply one dab to a tile's authoring values; `None` when the tile is outside the brush.
pub(crate) fn brush_dab_on_tile(
    stroke: &MapEditorBrushStroke,
    tile: (u32, u32),
    height: f32,
    family: TerrainFamilyId,
) -> Option<(f32, TerrainFamilyId)> {
    let (cx, cz) = stroke.center;
    if !tile_in_brush(
        stroke.shape,
        cx as f32,
        cz as f32,
        tile.0 as f32,
        tile.1 as f32,
        stroke.radius,
    ) {
        return None;
    }
    Some(match stroke.effect {
        MapEditorBrushEffect::Raise => ((height + BRUSH_HEIGHT_STEP).min(1.0), family),
        MapEditorBrushEffect::Lower => ((height - BRUSH_HEIGHT_STEP).max(0.0), family),
        MapEditorBrushEffect::Biome(id) => (height, id),
    })
}

/// Drain brush requests: edit the editor tile grid, then commit each dab through
/// [`emit_editor_tile_commit_for_brush`] → `editor_world_commit_to_simulation_system`
/// (chunk matrices, save queue, preview epoch). Nothing here writes chunks or terrain stores.
pub(crate) fn map_editor_apply_brush_strokes(
    mut strokes: MessageReader<MapEditorBrushStroke>,
    params: Res<WorldGenParams>,
    mut tiles: Query<(&mut Transform, &mut Height, &mut TerrainType), With<TileMarker>>,
    mut edit_commits: MessageWriter<EditorTileEditCommitted>,
) {
    let batch: Vec<MapEditorBrushStroke> = strokes.read().copied().collect();
    if batch.is_empty() || params.width == 0 || params.height == 0 {
        return;
    }
    for (mut tf, mut height, mut terrain) in &mut tiles {
        let (x, z) = (tf.translation.x.round(), tf.translation.z.round());
        if x < 0.0 || z < 0.0 {
            continue;
        }
        let tile = (x as u32, z as u32);
        let (mut h, mut fam) = (height.0, terrain.0);
        for stroke in &batch {
            if let Some((nh, nf)) = brush_dab_on_tile(stroke, tile, h, fam) {
                (h, fam) = (nh, nf);
            }
        }
        if h != height.0 {
            height.0 = h;
            tf.translation.y = h * HEIGHT_WORLD_SCALE;
        }
        if fam != terrain.0 {
            terrain.0 = fam;
        }
    }
    for stroke in &batch {
        emit_editor_tile_commit_for_brush(
            &mut edit_commits,
            &params,
            stroke.center.0,
            stroke.center.1,
            stroke.radius,
            stroke.effect.commit_kind(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(effect: MapEditorBrushEffect) -> MapEditorBrushStroke {
        MapEditorBrushStroke {
            center: (4, 4),
            radius: 1.0,
            shape: MapEditorBrushShape::Square,
            effect,
        }
    }

    #[test]
    fn minimap_cursor_maps_corners_and_rejects_off_map() {
        assert_eq!(minimap_cursor_to_tile(Vec2::new(-0.5, -0.5), 8, 4), Some((0, 0)));
        assert_eq!(minimap_cursor_to_tile(Vec2::new(0.5, 0.5), 8, 4), Some((7, 3)));
        assert_eq!(minimap_cursor_to_tile(Vec2::ZERO, 8, 4), Some((4, 2)));
        assert_eq!(minimap_cursor_to_tile(Vec2::new(0.6, 0.0), 8, 4), None);
        assert_eq!(minimap_cursor_to_tile(Vec2::ZERO, 0, 4), None);
    }

    #[test]
    fn drag_dabs_every_tile_once() {
        assert_eq!(brush_drag_centers(None, (2, 2)), vec![(2, 2)]);
        assert!(brush_drag_centers(Some((2, 2)), (2, 2)).is_empty());
        assert_eq!(
            brush_drag_centers(Some((2, 2)), (5, 2)),
            vec![(3, 2), (4, 2), (5, 2)]
        );
    }

    fn brush_app(tiles: &[(u32, u32)]) -> App {
        let mut app = App::new();
        app.add_message::<MapEditorBrushStroke>()
            .add_message::<EditorTileEditCommitted>()
            .insert_resource(WorldGenParams {
                width: 8,
                height: 8,
                ..default()
            })
            .add_systems(Update, map_editor_apply_brush_strokes);
        for &(x, z) in tiles {
            app.world_mut().spawn((
                TileMarker,
                Transform::from_xyz(x as f32, 0.5 * HEIGHT_WORLD_SCALE, z as f32),
                Height(0.5),
                TerrainType(DEFAULT_TERRAIN_FAMILY_ID),
            ));
        }
        app
    }

    fn tile_state(app: &mut App, at: (u32, u32)) -> (f32, f32, TerrainFamilyId) {
        let mut q = app
            .world_mut()
            .query_filtered::<(&Transform, &Height, &TerrainType), With<TileMarker>>();
        q.iter(app.world())
            .find(|(tf, _, _)| (tf.translation.x as u32, tf.translation.z as u32) == at)
            .map(|(tf, h, t)| (h.0, tf.translation.y, t.0))
            .unwrap()
    }

    fn drain_commits(app: &mut App) -> Vec<EditorTileEditCommitted> {
        app.world_mut()
            .resource_mut::<Messages<EditorTileEditCommitted>>()
            .drain()
            .collect()
    }

    #[test]
    fn raise_stroke_edits_tiles_in_brush_and_commits_bounds() {
        let mut app = brush_app(&[(4, 4), (5, 5), (7, 7)]);
        app.world_mut().write_message(stroke(MapEditorBrushEffect::Raise));
        app.update();

        let (h, y, _) = tile_state(&mut app, (5, 5));
        assert!((h - (0.5 + BRUSH_HEIGHT_STEP)).abs() < 1e-6);
        assert!((y - h * HEIGHT_WORLD_SCALE).abs() < 1e-4);
        assert_eq!(tile_state(&mut app, (7, 7)).0, 0.5, "outside the brush stays put");

        let commits = drain_commits(&mut app);
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].kind, EditorTileEditKind::TerrainHeight);
        assert_eq!(commits[0].min_tile, UVec2::new(3, 3));
        assert_eq!(commits[0].max_tile, UVec2::new(5, 5));
    }

    #[test]
    fn lower_stroke_clamps_at_zero() {
        let s = stroke(MapEditorBrushEffect::Lower);
        assert_eq!(brush_dab_on_tile(&s, (4, 4), 0.0, DEFAULT_TERRAIN_FAMILY_ID).unwrap().0, 0.0);
        assert!(brush_dab_on_tile(&s, (7, 7), 0.5, DEFAULT_TERRAIN_FAMILY_ID).is_none());
    }

    #[test]
    fn biome_stroke_repaints_family_and_commits_biome_kind() {
        let mut app = brush_app(&[(4, 4)]);
        let paint = TerrainFamilyId(1);
        app.world_mut()
            .write_message(stroke(MapEditorBrushEffect::Biome(paint)));
        app.update();

        let (h, _, fam) = tile_state(&mut app, (4, 4));
        assert_eq!(fam, paint);
        assert_eq!(h, 0.5);
        let commits = drain_commits(&mut app);
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].kind, EditorTileEditKind::TerrainBiome);
    }

    #[test]
    fn no_stroke_no_commit() {
        let mut app = brush_app(&[(4, 4)]);
        app.update();
        assert!(drain_commits(&mut app).is_empty());
    }
}
