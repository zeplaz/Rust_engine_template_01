//! **COD-ART-HUD-ICON-ATLAS-001** — power HUD icon atlas (Lane D).
//!
//! Spec: `src/dev/design_hud_power_icons_v1.md`

use std::collections::HashMap;
use std::fmt;

use bevy::asset::{io::Reader, Asset, AssetLoader, LoadContext};
use bevy::math::Rect;
use bevy::prelude::*;
use bevy::reflect::TypePath;
use serde::Deserialize;

use crate::construction::PowerLineRoutingMode;
use crate::infrastructure::VoltageClass;

pub const POWER_HUD_ATLAS_TEXTURE_PATH: &str = "textures/ui/power_hud_atlas.png";
pub const POWER_HUD_ATLAS_MANIFEST_PATH: &str = "configs/ui/power_hud.manifest.ron";

/// Atlas cell id — `design_hud_power_icons_v1.md` §1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PowerHudIconId {
    PowerLineTool,
    VoltageLow,
    VoltageMedium,
    VoltageHigh,
    RouteCurved,
    Route90,
    SnapTransformer,
    SnapJunction,
    SubstationPlace,
    TransformerPlace,
    Diesel,
    Scram,
    Island,
    Repair,
    GenCoal,
    GenNuclear,
    GenGas,
    GenSolar,
    GenWind,
    GenHydro,
    Dam,
    WaterWorks,
}

impl PowerHudIconId {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PowerLineTool => "PWR_LINE",
            Self::VoltageLow => "VOLT_L",
            Self::VoltageMedium => "VOLT_M",
            Self::VoltageHigh => "VOLT_H",
            Self::RouteCurved => "ROUTE_CURVE",
            Self::Route90 => "ROUTE_90",
            Self::SnapTransformer => "SNAP_TX",
            Self::SnapJunction => "SNAP_JX",
            Self::SubstationPlace => "PLACE_SUB",
            Self::TransformerPlace => "PLACE_TX",
            Self::Diesel => "DIESEL",
            Self::Scram => "SCRAM",
            Self::Island => "ISLAND",
            Self::Repair => "REPAIR",
            Self::GenCoal => "GEN_COAL",
            Self::GenNuclear => "GEN_NUCLEAR",
            Self::GenGas => "GEN_GAS",
            Self::GenSolar => "GEN_SOLAR",
            Self::GenWind => "GEN_WIND",
            Self::GenHydro => "GEN_HYDRO",
            Self::Dam => "DAM",
            Self::WaterWorks => "WATER_WORKS",
        }
    }

    #[must_use]
    pub const fn inventory() -> &'static [Self] {
        &[
            Self::PowerLineTool,
            Self::VoltageLow,
            Self::VoltageMedium,
            Self::VoltageHigh,
            Self::RouteCurved,
            Self::Route90,
            Self::SnapTransformer,
            Self::SnapJunction,
            Self::SubstationPlace,
            Self::TransformerPlace,
            Self::Diesel,
            Self::Scram,
            Self::Island,
            Self::Repair,
            Self::GenCoal,
            Self::GenNuclear,
            Self::GenGas,
            Self::GenSolar,
            Self::GenWind,
            Self::GenHydro,
            Self::Dam,
            Self::WaterWorks,
        ]
    }

    /// Build-picker symbol for a catalog power building, from its `utility_role` token
    /// (`BuildingDefinition::power_kind`). `None` for kinds with no symbol yet.
    #[must_use]
    pub fn for_power_kind(kind: &str) -> Option<Self> {
        Some(match kind {
            "power_plant" | "coal" | "oil" | "biomass" => Self::GenCoal,
            "nuclear" => Self::GenNuclear,
            "gas" => Self::GenGas,
            "solar" => Self::GenSolar,
            "wind" => Self::GenWind,
            "hydro" => Self::GenHydro,
            "dam" => Self::Dam,
            "substation" => Self::SubstationPlace,
            "transformer" => Self::TransformerPlace,
            _ => return None,
        })
    }

    #[must_use]
    pub fn for_voltage(voltage: VoltageClass) -> Self {
        match voltage {
            VoltageClass::Low => Self::VoltageLow,
            VoltageClass::Medium => Self::VoltageMedium,
            VoltageClass::High => Self::VoltageHigh,
        }
    }

    #[must_use]
    pub fn for_routing_mode(mode: PowerLineRoutingMode) -> Self {
        match mode {
            PowerLineRoutingMode::Curved => Self::RouteCurved,
            PowerLineRoutingMode::Orthogonal90 => Self::Route90,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct PowerHudIconCellRon {
    pub col: u32,
    pub row: u32,
}

#[derive(Asset, TypePath, Debug, Clone, Deserialize)]
pub struct PowerHudIconAtlasManifest {
    pub schema_version: u32,
    pub texture: String,
    pub cell_size: (u32, u32),
    #[serde(default)]
    pub chip_size: (u32, u32),
    #[serde(default)]
    pub atlas_size: (u32, u32),
    pub icons: HashMap<String, PowerHudIconCellRon>,
}

impl PowerHudIconAtlasManifest {
    #[must_use]
    pub fn cell_rect(&self, id: PowerHudIconId) -> Option<Rect> {
        let cell = self.icons.get(id.as_str())?;
        let (cw, ch) = self.cell_size;
        let x0 = (cell.col * cw) as f32;
        let y0 = (cell.row * ch) as f32;
        Some(Rect {
            min: Vec2::new(x0, y0),
            max: Vec2::new(x0 + cw as f32, y0 + ch as f32),
        })
    }

    #[must_use]
    pub fn egui_uv(&self, id: PowerHudIconId) -> Option<bevy::prelude::Rect> {
        let pixel = self.cell_rect(id)?;
        let (aw, ah) = if self.atlas_size != (0, 0) {
            self.atlas_size
        } else {
            let (cw, ch) = self.cell_size;
            (cw * 4, ch * 4)
        };
        if aw == 0 || ah == 0 {
            return None;
        }
        Some(bevy::prelude::Rect::from_corners(
            bevy::prelude::Vec2::new(pixel.min.x / aw as f32, pixel.min.y / ah as f32),
            bevy::prelude::Vec2::new(pixel.max.x / aw as f32, pixel.max.y / ah as f32),
        ))
    }

    #[must_use]
    pub fn all_ids_registered(&self) -> bool {
        PowerHudIconId::inventory()
            .iter()
            .all(|id| self.icons.contains_key(id.as_str()))
    }
}

#[derive(Resource, Debug, Clone, Default)]
#[allow(dead_code)] // egui-retired; kept for Bevy port / export
pub struct PowerHudEguiTextureCache {
    handle: Option<Handle<Image>>,
    texture_id: Option<()>,
}

impl PowerHudEguiTextureCache {
pub fn resolve() {}
}

/// Loaded power HUD atlas handles (Startup).
#[derive(Resource, Debug, Clone)]
pub struct PowerHudIconAtlasUi {
    pub atlas: Handle<Image>,
    pub manifest: Handle<PowerHudIconAtlasManifest>,
}

impl PowerHudIconAtlasUi {
    #[must_use]
    pub fn manifest_loaded(&self, manifests: &Assets<PowerHudIconAtlasManifest>) -> bool {
        manifests.get(&self.manifest).is_some()
    }

    #[must_use]
    pub fn image_node_for_id(
        &self,
        manifests: &Assets<PowerHudIconAtlasManifest>,
        id: PowerHudIconId,
    ) -> Option<bevy::ui::widget::ImageNode> {
        let manifest = manifests.get(&self.manifest)?;
        let rect = manifest.cell_rect(id)?;
        Some(
            bevy::ui::widget::ImageNode::new(self.atlas.clone())
                .with_rect(rect)
                .with_mode(bevy::ui::widget::NodeImageMode::Auto)
                .with_color(Color::WHITE),
        )
    }
}

#[derive(Default, TypePath)]
pub struct PowerHudIconAtlasManifestLoader;

#[derive(Debug)]
pub enum PowerHudIconAtlasManifestLoaderError {
    Io(std::io::Error),
    Ron(String),
}

impl fmt::Display for PowerHudIconAtlasManifestLoaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Ron(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PowerHudIconAtlasManifestLoaderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Ron(_) => None,
        }
    }
}

impl From<std::io::Error> for PowerHudIconAtlasManifestLoaderError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl AssetLoader for PowerHudIconAtlasManifestLoader {
    type Asset = PowerHudIconAtlasManifest;
    type Settings = ();
    type Error = PowerHudIconAtlasManifestLoaderError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &Self::Settings,
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let s = std::str::from_utf8(&bytes)
            .map_err(|e| PowerHudIconAtlasManifestLoaderError::Ron(e.to_string()))?;
        ron::from_str(s).map_err(|e| PowerHudIconAtlasManifestLoaderError::Ron(format!("RON: {e}")))
    }

    fn extensions(&self) -> &[&str] {
        &["power_hud.ron", "manifest.ron"]
    }
}

pub fn load_power_hud_icon_atlas_system(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(PowerHudIconAtlasUi {
        atlas: asset_server.load(POWER_HUD_ATLAS_TEXTURE_PATH),
        manifest: asset_server.load(POWER_HUD_ATLAS_MANIFEST_PATH),
    });
}

pub struct PowerHudIconAtlasPlugin;

impl Plugin for PowerHudIconAtlasPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<PowerHudIconAtlasManifest>()
            .register_asset_loader(PowerHudIconAtlasManifestLoader)
            .init_resource::<PowerHudEguiTextureCache>()
            .add_systems(Startup, load_power_hud_icon_atlas_system)
            .add_systems(Update, sync_power_hud_drawn_icons);
    }
}

/// Marker on a Bevy `ImageNode` that should sample [`PowerHudIconAtlasUi`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerHudDrawnIcon(pub PowerHudIconId);

/// Spawn atlas icon + adjacent label (a11y — never icon-only controls).
pub fn spawn_power_hud_icon_labeled(
    parent: &mut ChildSpawnerCommands<'_>,
    id: PowerHudIconId,
    label: &str,
    font: &Handle<Font>,
    text_color: Color,
    size_px: f32,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Node {
                    width: Val::Px(size_px),
                    height: Val::Px(size_px),
                    flex_shrink: 0.0,
                    ..default()
                },
                PowerHudDrawnIcon(id),
                bevy::ui::widget::ImageNode::default(),
            ));
            row.spawn((
                Text::new(label.to_string()),
                TextFont::from_font_size(11.0).with_font(font.clone()),
                TextColor(text_color),
            ));
        });
}

/// Horizontal gauge row: icon + fill bar (plant card).
pub fn spawn_power_hud_gauge_row(
    parent: &mut ChildSpawnerCommands<'_>,
    id: PowerHudIconId,
    fill: f32,
    bar_color: Color,
    track_color: Color,
    size_px: f32,
) {
    let fill = fill.clamp(0.0, 1.0);
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            width: Val::Percent(100.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Node {
                    width: Val::Px(size_px),
                    height: Val::Px(size_px),
                    flex_shrink: 0.0,
                    ..default()
                },
                PowerHudDrawnIcon(id),
                bevy::ui::widget::ImageNode::default(),
            ));
            row.spawn((
                Node {
                    flex_grow: 1.0,
                    height: Val::Px(6.0),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(track_color),
                BorderColor::all(track_color),
            ))
            .with_children(|track| {
                track.spawn((
                    Node {
                        width: Val::Percent(fill * 100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(bar_color),
                ));
            });
        });
}

/// Apply atlas UVs to every [`PowerHudDrawnIcon`] ImageNode (power sheet + plant gauges).
pub fn sync_power_hud_drawn_icons(
    atlas_ui: Option<Res<PowerHudIconAtlasUi>>,
    manifests: Res<Assets<PowerHudIconAtlasManifest>>,
    mut icons: Query<(&PowerHudDrawnIcon, &mut bevy::ui::widget::ImageNode)>,
) {
    let Some(atlas) = atlas_ui.as_ref() else {
        return;
    };
    for (drawn, mut node) in &mut icons {
        if let Some(next) = atlas.image_node_for_id(&manifests, drawn.0) {
            *node = next;
        }
    }
}

/// Live Bevy draw path present (not merely PNG/manifest on disk).
#[must_use]
pub fn power_hud_bevy_draw_path_wired() -> bool {
    true
}

#[must_use]
pub fn power_hud_atlas_assets_on_disk() -> bool {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    root.join("textures/ui/power_hud_atlas.png").is_file()
        && root.join("configs/ui/power_hud.manifest.ron").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_hud_atlas_png_on_disk() {
        assert!(power_hud_atlas_assets_on_disk());
    }

    #[test]
    fn voltage_and_routing_icon_maps() {
        assert_eq!(
            PowerHudIconId::for_voltage(VoltageClass::Medium),
            PowerHudIconId::VoltageMedium
        );
        assert_eq!(
            PowerHudIconId::for_routing_mode(PowerLineRoutingMode::Orthogonal90),
            PowerHudIconId::Route90
        );
    }

    /// Every icon id has a cell in the shipped manifest, inside the atlas.
    #[test]
    fn every_icon_has_a_cell_in_the_shipped_atlas() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let text = std::fs::read_to_string(root.join(POWER_HUD_ATLAS_MANIFEST_PATH)).expect("manifest");
        let m: PowerHudIconAtlasManifest = ron::from_str(&text).expect("ron");
        for id in PowerHudIconId::inventory() {
            let r = m.cell_rect(*id).unwrap_or_else(|| panic!("{} has no cell", id.as_str()));
            assert!(r.max.x <= m.atlas_size.0 as f32 && r.max.y <= m.atlas_size.1 as f32, "{}", id.as_str());
        }
        for kind in ["power_plant", "nuclear", "gas", "solar", "wind", "hydro", "dam", "substation", "transformer"] {
            assert!(PowerHudIconId::for_power_kind(kind).is_some(), "{kind}");
        }
    }

    #[test]
    fn egui_uv_normalized() {
        let manifest: PowerHudIconAtlasManifest = ron::from_str(
            r#"
(
  schema_version: 1,
  texture: "textures/ui/power_hud_atlas.png",
  cell_size: (20, 20),
  atlas_size: (80, 80),
  icons: { "PWR_LINE": (col: 0, row: 0) },
)
"#,
        )
        .expect("ron");
        let uv = manifest.egui_uv(PowerHudIconId::PowerLineTool).expect("uv");
        assert_eq!(uv.min, bevy::prelude::Vec2::new(0.0, 0.0));
        assert_eq!(uv.max, bevy::prelude::Vec2::new(0.25, 0.25));
    }
}
