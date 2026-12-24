//! Demolish tool: pick target → pending → confirm despawns overlapping sites.
//!
//! **Dual-cite (V4-PHYS08 / PHYS-08):**
//! - NEW: gea4v2 14.5.3.5 Destructible Objects — undamaged cohesive → progressive
//!   damage stages → terminal collapse (no rigid-body middleware / multi-piece island).
//! - LEGACY: `physics_integration` (gea_v2_e4 §14.5 p423) — game-driven destruction
//!   responses bookkept as stages + execute funnel, not Havok Destruction.
//!
//! Progressive damage (fire integrity, blast gate) may *stage* a site; **only**
//! [`execute_demolish_at_tile`] performs terminal collapse (despawn + occupation clear).
//! Voxel occupation clears solely here when `commit_authority_enabled` (via
//! [`VoxelOccupationBook::remove_site_commit`] + tile `replace_from_voxel`).

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::economy::activation::BuildingDefinitionRef;
use crate::gui::hud::simulation_pointer_gate::{
    simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer,
};
use crate::gui::{MapCameraDesiredRes, SimulationMapViewport};
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, ConstructionSite, FootprintTiles, LayerType,
    PlannedSite, SiteArchetype, SiteFootprint, SiteId,
};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

use super::build_tool_authority::{ActiveBuildTool, BuildTool};
use super::destruction::{DamageRecord, DestroyCause, SiteDestroyed, SiteMaterial};
use super::pending_construction::{
    PendingBuildBlueprint, PendingConstructionQueue, PendingEntryKind,
};
use super::roads::cursor_world_on_map;

/// Construction-owned destructible ladder (gea4v2 14.5.3.5).
///
/// Writers of progressive damage (fire integrity, blast threshold) map into this
/// vocabulary; terminal [`Self::Collapsed`] must route through
/// [`execute_demolish_at_tile`] — never a parallel despawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect, Default)]
#[reflect(Default)]
pub enum DestructibleDamageStage {
    /// Cohesive undamaged object.
    #[default]
    Intact,
    /// Light scarring / threatened — still structural.
    Scarred,
    /// Compromised / deteriorating — non-structural pieces failing.
    Compromised,
    /// Catastrophic collapse — execute demolish funnel only.
    Collapsed,
}

impl DestructibleDamageStage {
    /// Monotone rank for tripwires / sorting (Intact=0 … Collapsed=3).
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::Intact => 0,
            Self::Scarred => 1,
            Self::Compromised => 2,
            Self::Collapsed => 3,
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Collapsed)
    }

    /// Integrity a stage stands for when a site has no column book.
    #[must_use]
    pub const fn nominal_integrity(self) -> f32 {
        match self {
            Self::Intact => 1.0,
            Self::Scarred => 0.85,
            Self::Compromised => 0.55,
            Self::Collapsed => 0.0,
        }
    }

    /// 0..1 presentation wash (scar / compromise / collapse) for burn/damage overlays.
    #[must_use]
    pub const fn visual_wash01(self) -> f32 {
        match self {
            Self::Intact => 0.0,
            Self::Scarred => 0.22,
            Self::Compromised => 0.55,
            Self::Collapsed => 1.0,
        }
    }

    /// Keep the worse of two stages (monotone escalate only).
    #[must_use]
    pub const fn escalate(self, other: Self) -> Self {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }
}

/// Per-footprint-tile remaining structure ∈ `[0, 1]`, parallel to site footprint tiles.
///
/// Sole writer: blast carve (same path as dam column integrity). Presentation reads this for
/// broken-off building voxels instead of wiping the whole site.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SiteColumnIntegrity {
    pub columns: Vec<f32>,
}

impl SiteColumnIntegrity {
    #[must_use]
    pub fn full(n: usize) -> Self {
        Self {
            columns: vec![1.0; n],
        }
    }

    pub fn ensure_len(&mut self, n: usize) {
        if self.columns.len() < n {
            self.columns.resize(n, 1.0);
        } else if self.columns.len() > n {
            self.columns.truncate(n);
        }
    }

    #[must_use]
    pub fn mean(&self) -> f32 {
        if self.columns.is_empty() {
            1.0
        } else {
            self.columns.iter().copied().sum::<f32>() / self.columns.len() as f32
        }
    }
}

/// Per-site PHYS-08 damage ladder (component on the construction site entity).
///
/// Sole writers: fire integrity sync + blast scar/collapse paths + flood proxy. Terminal
/// [`DestructibleDamageStage::Collapsed`] must still despawn via [`execute_demolish_at_tile`].
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct DestructibleDamage {
    pub stage: DestructibleDamageStage,
    /// Sim time (µs) spent at `stage`, capped at [`DESTRUCTIBLE_STAGE_DWELL_MICROS`]; drives
    /// [`Self::advance_toward`] (D-8 staged collapse).
    pub held_micros: u64,
    /// Why the standing damage is there; cleared with it on repair.
    pub causes: DamageRecord,
}

impl Default for DestructibleDamage {
    fn default() -> Self {
        Self {
            stage: DestructibleDamageStage::Intact,
            // Onset of damage shows its first stage immediately; later stages wait a dwell.
            held_micros: DESTRUCTIBLE_STAGE_DWELL_MICROS,
            causes: DamageRecord::default(),
        }
    }
}

/// Sim time a site rests at one stage before the next stage of an in-progress collapse (D-8).
pub const DESTRUCTIBLE_STAGE_DWELL_MICROS: u64 = 2_000_000;

impl DestructibleDamage {
    /// Shared staged-collapse rule for causes that jump straight to a target stage (flood).
    /// Advances at most one rank per [`DESTRUCTIBLE_STAGE_DWELL_MICROS`] toward `target`, so
    /// Scarred → Compromised → Collapsed are visible before the demolish funnel runs.
    /// Gradual causes (fire integrity) already pass the stages and only `escalate`; an
    /// instantaneous blast ≥ gate stays an immediate `Collapsed` by cause.
    pub fn advance_toward(&mut self, target: DestructibleDamageStage, dt_micros: u64) {
        self.held_micros = self
            .held_micros
            .saturating_add(dt_micros)
            .min(DESTRUCTIBLE_STAGE_DWELL_MICROS);
        if target.rank() > self.stage.rank() && self.held_micros >= DESTRUCTIBLE_STAGE_DWELL_MICROS
        {
            self.stage = match self.stage {
                DestructibleDamageStage::Intact => DestructibleDamageStage::Scarred,
                DestructibleDamageStage::Scarred => DestructibleDamageStage::Compromised,
                _ => DestructibleDamageStage::Collapsed,
            };
            self.held_micros = 0;
        }
    }
}

/// Default integrity floor at which a site is treated as collapsed (matches fire collapse bar band).
pub const DESTRUCTIBLE_COLLAPSE_INTEGRITY: f32 = 0.25;

/// Map remaining integrity ∈ `[0, 1]` onto the destructible stage ladder.
///
/// `collapse_threshold` is the integrity at/below which the object catastrophically
/// collapses (clamped to `(0, 0.5]`). Intermediate bands split the remaining range.
#[must_use]
pub fn destructible_stage_from_integrity(
    integrity: f32,
    collapse_threshold: f32,
) -> DestructibleDamageStage {
    let i = integrity.clamp(0.0, 1.0);
    let bar = collapse_threshold.clamp(0.05, 0.5);
    if i <= bar {
        DestructibleDamageStage::Collapsed
    } else if i < 0.85 {
        DestructibleDamageStage::Compromised
    } else if i < 0.98 {
        DestructibleDamageStage::Scarred
    } else {
        DestructibleDamageStage::Intact
    }
}

/// True when accumulated / peak damage should advance straight to terminal collapse
/// (catastrophic path — blast peak ≥ gate, fire collapse enqueue, player demolish confirm).
#[must_use]
pub fn destructible_catastrophic_collapse(damage: f32, demolish_gate: f32) -> bool {
    damage.is_finite() && demolish_gate.is_finite() && damage >= demolish_gate
}

pub fn demolish_pick_queue_system(
    buttons: Res<ButtonInput<MouseButton>>,
    tool: Res<ActiveBuildTool>,
    win: Query<&Window, With<PrimaryWindow>>,
    authority: Option<Res<crate::render::view_runtime::ViewProjectionAuthority>>,
    desired: Res<MapCameraDesiredRes>,
    map_vp: Res<SimulationMapViewport>,
    params: Res<WorldGenParams>,
    mut pending: ResMut<PendingConstructionQueue>,
    pointer_gate: Option<Res<SimulationMapPointerGate>>,
) {
    if tool.tool != BuildTool::Demolish {
        return;
    }
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    if simulation_tool_pointer(pointer_gate.as_deref()) != SimulationToolPointer::Free {
        return;
    }
    let Ok(window) = win.single() else {
        return;
    };
    let Some(world) = cursor_world_on_map(
        window,
        pointer_gate.as_deref(),
        authority.as_deref(),
        desired.as_ref(),
        map_vp.as_ref(),
        params.as_ref(),
    ) else {
        return;
    };
    let origin = BuildSiteTile {
        x: world.x.floor().max(0.0) as u32,
        z: world.z.floor().max(0.0) as u32,
    };
    pending.push(PendingBuildBlueprint {
        kind: PendingEntryKind::Demolish,
        label: format!("demolish:{},{}", origin.x, origin.z),
        archetype: SiteArchetype::MilitaryBase,
        origin,
        footprint: FootprintTiles { width: 1, depth: 1 },
        layer: LayerType::Surface,
        rotation_quarter_turns: 0,
        mirror_x: false,
        approved: false,
        catalog_id: None,
    });
}

/// VD-0: when a site is committed (or rebuilt) on formerly destroyed ground, clear the mask so
/// PixelWorld draws columns again and the ground skirt lifts.
pub fn clear_destruction_mask_on_site_commit_system(
    added: Query<&SiteFootprint, Added<ConstructionSite>>,
    mut destruction_mask: Option<ResMut<crate::render::pixel_world::DestructionMaskBook>>,
) {
    let Some(mask) = destruction_mask.as_mut() else {
        return;
    };
    for fp in &added {
        if fp.tiles.is_empty() {
            continue;
        }
        mask.clear_tiles(fp.tiles.iter().copied());
    }
}

/// Despawn construction sites whose footprint covers `tile`. Returns commit events for undo restore.
///
/// X2-P2: when `commit_authority_enabled`, voxel book is sole occupation writer; tile is
/// refreshed as a derived cache. When false, preserves tile-only `remove_site` behavior.
///
/// PHYS-08: this is the **sole** terminal collapse for destructible stages — blast, fire
/// collapse queue, player confirm, and undo-redo all call here; no parallel despawn path.
pub fn execute_demolish_at_tile(
    commands: &mut Commands,
    tile: BuildSiteTile,
    sites: &Query<(
        Entity,
        &ConstructionSite,
        &PlannedSite,
        &SiteFootprint,
        Option<&BuildingDefinitionRef>,
    )>,
    mut occupation: Option<&mut crate::strategic::TileOccupationBook>,
    mut voxel_occupation: Option<&mut crate::strategic::VoxelOccupationBook>,
    commit_authority_enabled: bool,
    mut destruction_mask: Option<&mut crate::render::pixel_world::DestructionMaskBook>,
    // Why the site goes: published as a [`SiteDestroyed`] message that rubble, dust and burning
    // rubble consume (a `Cancelled` cause leaves no wreckage).
    cause: DestroyCause,
) -> (u32, Vec<CommitConstructionSiteEvent>) {
    let target = IVec2::new(tile.x as i32, tile.z as i32);
    let mut n = 0u32;
    let mut restored = Vec::new();
    for (entity, site, planned, footprint, catalog) in sites.iter() {
        if !footprint.tiles.contains(&target) {
            continue;
        }
        restored.push(CommitConstructionSiteEvent {
            site_id: SiteId(site.site_id),
            owner: site.owner,
            archetype: planned.archetype,
            origin: planned.origin,
            footprint: planned.footprint,
            layer: planned.layer,
            catalog_id: catalog.map(|c| c.catalog_id.clone()),
            placement: planned.placement.clone(),
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        });
        // DESTROY-T2: mark footprint destroyed before despawn (same-frame GPU collapse).
        // VD-0: cancel / undo of an unbuilt site must not stamp DESTROYED (no wreckage).
        if cause.leaves_wreckage(site.phase) {
            if let Some(mask) = destruction_mask.as_mut() {
                mask.mark_destroyed_tiles(footprint.tiles.iter().copied());
            }
        }
        if planned.placement.is_some() {
            let sid = SiteId(site.site_id);
            if commit_authority_enabled {
                if let Some(voxel) = voxel_occupation.as_mut() {
                    voxel.remove_site_commit(sid);
                    if let Some(book) = occupation.as_mut() {
                        book.replace_from_voxel(voxel);
                    }
                }
            } else if let Some(book) = occupation.as_mut() {
                book.remove_site(sid);
            }
        }
        let announced = SiteDestroyed {
            entity,
            origin: planned.origin,
            tiles: footprint.tiles.clone(),
            height_m: super::water_obstacles::water_obstacle_height_m(
                site.archetype,
                site.phase,
                footprint.tiles.len(),
            )
            .unwrap_or(0.0),
            material: SiteMaterial::of_archetype(site.archetype),
            cause,
            phase: site.phase,
        };
        // Worlds without the construction plugin have no listeners and no message store.
        commands.queue(move |world: &mut World| {
            if let Some(mut store) = world.get_resource_mut::<Messages<SiteDestroyed>>() {
                store.write(announced);
            }
        });
        let approach_site = site.site_id;
        commands.queue(move |world: &mut World| {
            if let Some(mut book) =
                world.get_resource_mut::<crate::construction::studio_entrance::DoorApproachBook>()
            {
                book.release(approach_site);
            }
            // Undo restores the same ID, and the commit funnel refuses an ID that is still booked.
            if let Some(mut book) = world.get_resource_mut::<crate::strategic::SiteConstructionBook>() {
                book.by_site.remove(&SiteId(approach_site));
            }
        });
        commands.entity(entity).despawn();
        n += 1;
    }
    (n, restored)
}

/// ART-PLACE (G2): copy each demolished site's [`crate::strategic::SitePackagePin`] into its
/// restore event, so undo re-commits the pinned package revision instead of the `0` "new
/// placement" sentinel (which would re-resolve to the live revision). Callers that record undo
/// pass a narrow `(site id, pin)` lookup; the funnel's shared query stays unchanged.
pub fn pin_restored_revisions<'a>(
    restored: &mut [CommitConstructionSiteEvent],
    pins: impl IntoIterator<Item = (u64, &'a crate::strategic::SitePackagePin)>,
) {
    if restored.is_empty() {
        return;
    }
    let pins: std::collections::HashMap<u64, &crate::strategic::SitePackagePin> =
        pins.into_iter().collect();
    for ev in restored.iter_mut() {
        if let Some(pin) = pins.get(&ev.site_id.0) {
            ev.package_revision = pin.package_revision.max(1);
            ev.recall_from = pin.recall_from;
            ev.recall_reason = pin.recall_reason.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::{
        CommittedPlacementSnapshot, SiteConstructionPhase, SiteId, TileOccupationBook,
        VoxelOccupationBook,
    };

    fn spawn_site_with_placement(
        world: &mut World,
        tile: IVec2,
        site_id: u64,
        with_placement: bool,
    ) -> Entity {
        let origin = BuildSiteTile {
            x: tile.x.max(0) as u32,
            z: tile.y.max(0) as u32,
        };
        let placement = with_placement.then(|| CommittedPlacementSnapshot {
            origin,
            scale_factor: 1.0,
            effective_scale: 1.0,
            rotation_quarter_turns: 0,
            mirror_x: false,
            weights: vec![(tile, 1.0)],
        });
        world.spawn((
            ConstructionSite {
                site_id,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::Operational,
                operational_readiness: 1.0,
            },
            PlannedSite {
                site_id: SiteId(site_id),
                origin,
                footprint: FootprintTiles { width: 1, depth: 1 },
                archetype: SiteArchetype::Factory,
                layer: LayerType::Surface,
                catalog_id: None,
                placement,
            },
            SiteFootprint {
                tiles: vec![tile],
                layer: LayerType::Surface,
            },
        ))
        .id()
    }

    #[test]
    fn phys08_damage_stages_monotone_ladder() {
        assert_eq!(
            destructible_stage_from_integrity(1.0, DESTRUCTIBLE_COLLAPSE_INTEGRITY),
            DestructibleDamageStage::Intact
        );
        assert_eq!(
            destructible_stage_from_integrity(0.90, DESTRUCTIBLE_COLLAPSE_INTEGRITY),
            DestructibleDamageStage::Scarred
        );
        assert_eq!(
            destructible_stage_from_integrity(0.50, DESTRUCTIBLE_COLLAPSE_INTEGRITY),
            DestructibleDamageStage::Compromised
        );
        assert_eq!(
            destructible_stage_from_integrity(0.20, DESTRUCTIBLE_COLLAPSE_INTEGRITY),
            DestructibleDamageStage::Collapsed
        );
        let ranks = [
            DestructibleDamageStage::Intact.rank(),
            DestructibleDamageStage::Scarred.rank(),
            DestructibleDamageStage::Compromised.rank(),
            DestructibleDamageStage::Collapsed.rank(),
        ];
        assert!(ranks.windows(2).all(|w| w[0] < w[1]));
        assert!(DestructibleDamageStage::Collapsed.is_terminal());
        assert!(!DestructibleDamageStage::Compromised.is_terminal());
    }

    #[test]
    fn phys08_catastrophic_gate_matches_blast_demolish_threshold() {
        let gate = super::super::blast::BLAST_DEMOLISH_DAMAGE;
        assert!(!destructible_catastrophic_collapse(gate - 1.0, gate));
        assert!(destructible_catastrophic_collapse(gate, gate));
        assert!(destructible_catastrophic_collapse(gate + 50.0, gate));
    }

    #[test]
    fn destroy_t2_demolish_marks_footprint_destroyed() {
        use bevy::ecs::system::SystemState;
        use crate::render::pixel_world::{DestructionMaskBook, MASK_DESTROYED, MASK_INTACT};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<DestructionMaskBook>();
        {
            let mut book = app.world_mut().resource_mut::<DestructionMaskBook>();
            book.ensure_size(16, 16);
        }
        let tile = IVec2::new(5, 7);
        spawn_site_with_placement(app.world_mut(), tile, 91, false);
        {
            let mut state: SystemState<(
                Commands,
                Query<(
                    Entity,
                    &ConstructionSite,
                    &PlannedSite,
                    &SiteFootprint,
                    Option<&BuildingDefinitionRef>,
                )>,
                ResMut<DestructionMaskBook>,
            )> = SystemState::new(app.world_mut());
            let (mut commands, sites, mut mask) = state
                .get_mut(app.world_mut())
                .expect("destroy_t2 demolish SystemState");
            let (n, _) = execute_demolish_at_tile(
                &mut commands,
                BuildSiteTile {
                    x: tile.x as u32,
                    z: tile.y as u32,
                },
                &sites,
                None,
                None,
                false,
                Some(&mut *mask),
                DestroyCause::PlayerDemolish,
            );
            assert_eq!(n, 1);
            assert_eq!(mask.cell(tile.x, tile.y), MASK_DESTROYED);
            assert_eq!(mask.cell(0, 0), MASK_INTACT);
            state.apply(app.world_mut());
        }
    }

    #[test]
    fn vd0_cancel_unbuilt_does_not_mark_destroyed() {
        use bevy::ecs::system::SystemState;
        use crate::render::pixel_world::{DestructionMaskBook, MASK_DESTROYED, MASK_INTACT};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<DestructionMaskBook>();
        {
            let mut book = app.world_mut().resource_mut::<DestructionMaskBook>();
            book.ensure_size(16, 16);
        }
        let tile = IVec2::new(3, 3);
        let e = spawn_site_with_placement(app.world_mut(), tile, 44, false);
        app.world_mut()
            .entity_mut(e)
            .get_mut::<ConstructionSite>()
            .unwrap()
            .phase = SiteConstructionPhase::UnderConstruction;
        {
            let mut state: SystemState<(
                Commands,
                Query<(
                    Entity,
                    &ConstructionSite,
                    &PlannedSite,
                    &SiteFootprint,
                    Option<&BuildingDefinitionRef>,
                )>,
                ResMut<DestructionMaskBook>,
            )> = SystemState::new(app.world_mut());
            let (mut commands, sites, mut mask) = state
                .get_mut(app.world_mut())
                .expect("vd0 cancel SystemState");
            let (n, _) = execute_demolish_at_tile(
                &mut commands,
                BuildSiteTile {
                    x: tile.x as u32,
                    z: tile.y as u32,
                },
                &sites,
                None,
                None,
                false,
                Some(&mut *mask),
                DestroyCause::PlayerDemolish,
            );
            assert_eq!(n, 1);
            assert_eq!(mask.cell(tile.x, tile.y), MASK_INTACT);
            assert_ne!(mask.cell(tile.x, tile.y), MASK_DESTROYED);
            state.apply(app.world_mut());
        }
    }

    #[test]
    fn vd0_rebuild_clears_destroyed_mask() {
        use crate::render::pixel_world::{DestructionMaskBook, MASK_DESTROYED, MASK_INTACT};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<DestructionMaskBook>()
            .add_systems(Update, clear_destruction_mask_on_site_commit_system);
        {
            let mut book = app.world_mut().resource_mut::<DestructionMaskBook>();
            book.ensure_size(16, 16);
            book.mark_destroyed_tiles([IVec2::new(2, 2)]);
            assert_eq!(book.cell(2, 2), MASK_DESTROYED);
        }
        spawn_site_with_placement(app.world_mut(), IVec2::new(2, 2), 55, false);
        app.update();
        let book = app.world().resource::<DestructionMaskBook>();
        assert_eq!(book.cell(2, 2), MASK_INTACT);
    }

    #[test]
    fn phys08_execute_demolish_despawns_overlapping_site() {
        use bevy::ecs::system::SystemState;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let tile = IVec2::new(4, 6);
        spawn_site_with_placement(app.world_mut(), tile, 42, false);
        assert_eq!(
            app.world_mut()
                .query::<&ConstructionSite>()
                .iter(app.world())
                .count(),
            1
        );

        {
            let mut state: SystemState<(
                Commands,
                Query<(
                    Entity,
                    &ConstructionSite,
                    &PlannedSite,
                    &SiteFootprint,
                    Option<&BuildingDefinitionRef>,
                )>,
            )> = SystemState::new(app.world_mut());
            let (mut commands, sites) = state
                .get_mut(app.world_mut())
                .expect("demolish SystemState params");
            let (n, events) = execute_demolish_at_tile(
                &mut commands,
                BuildSiteTile {
                    x: tile.x as u32,
                    z: tile.y as u32,
                },
                &sites,
                None,
                None,
                false,
                None,
                DestroyCause::PlayerDemolish,
            );
            assert_eq!(n, 1);
            assert_eq!(events.len(), 1);
            state.apply(app.world_mut());
        }
        assert_eq!(
            app.world_mut()
                .query::<&ConstructionSite>()
                .iter(app.world())
                .count(),
            0,
            "terminal collapse must despawn via execute_demolish_at_tile"
        );
    }

    #[test]
    fn phys08_voxel_occupation_clears_only_via_execute_funnel() {
        use bevy::ecs::system::SystemState;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<TileOccupationBook>()
            .init_resource::<VoxelOccupationBook>();
        let tile = IVec2::new(8, 3);
        let site_id = 77u64;
        spawn_site_with_placement(app.world_mut(), tile, site_id, true);
        {
            let mut voxel = app.world_mut().resource_mut::<VoxelOccupationBook>();
            voxel.apply_site_commit(SiteId(site_id), &[(tile, 1.0)]);
            assert!(voxel.weight_at(tile) > 0.0);
        }
        {
            let mut state: SystemState<(
                Commands,
                Query<(
                    Entity,
                    &ConstructionSite,
                    &PlannedSite,
                    &SiteFootprint,
                    Option<&BuildingDefinitionRef>,
                )>,
                ResMut<TileOccupationBook>,
                ResMut<VoxelOccupationBook>,
            )> = SystemState::new(app.world_mut());
            let (mut commands, sites, mut tile_book, mut voxel) = state
                .get_mut(app.world_mut())
                .expect("demolish voxel SystemState params");
            let (n, _) = execute_demolish_at_tile(
                &mut commands,
                BuildSiteTile {
                    x: tile.x as u32,
                    z: tile.y as u32,
                },
                &sites,
                Some(&mut *tile_book),
                Some(&mut *voxel),
                true, // commit authority on → voxel sole writer
                None,
                DestroyCause::PlayerDemolish,
            );
            assert_eq!(n, 1);
            assert!(
                voxel.weight_at(tile) < 1e-5,
                "voxel cells must clear inside demolish funnel"
            );
            state.apply(app.world_mut());
        }
    }

    #[test]
    fn phys08_ingress_routes_collapse_through_demolish_funnel() {
        // Blast / fire may stage damage; terminal collapse must call execute_demolish_at_tile.
        // Read-only tripwires — do not edit those modules in this slice.
        let blast = include_str!("blast.rs");
        let blast_prod = blast.split_once("#[cfg(test)]").map_or(blast, |(p, _)| p);
        assert!(
            blast_prod.contains("execute_demolish_at_tile"),
            "blast terminal path must use demolish funnel"
        );
        assert!(
            !blast_prod.contains("remove_site_commit"),
            "blast must not write voxel book outside demolish"
        );

        let fire = include_str!("../systems/fire/entity_exposure.rs");
        let fire_prod = fire.split_once("#[cfg(test)]").map_or(fire, |(p, _)| p);
        assert!(
            fire_prod.contains("execute_demolish_at_tile"),
            "fire collapse must use demolish funnel"
        );
        assert!(
            fire_prod.contains("FireCollapseQueue") || fire_prod.contains("apply_fire_collapse"),
            "fire must stage collapse before demolish execute"
        );
        assert!(
            !fire_prod.contains("remove_site_commit"),
            "fire must not write voxel book outside demolish"
        );

        // build_interaction.rs has a test module mid-file, so match the production arm itself
        // (`PendingEntryKind::Demolish =>`) and the funnel call instead of splitting at the first
        // `#[cfg(test)]`.
        let pending_prod = include_str!("build_interaction.rs");
        assert!(
            pending_prod.contains("PendingEntryKind::Demolish =>")
                && pending_prod.contains("execute_demolish_at_tile("),
            "player demolish confirm must use execute funnel"
        );
    }

    #[test]
    fn phys08_collapsed_stage_is_execute_only() {
        let prod = include_str!("demolish.rs")
            .split_once("#[cfg(test)]")
            .map(|(p, _)| p)
            .unwrap_or(include_str!("demolish.rs"));
        assert!(prod.contains("DestructibleDamageStage"));
        assert!(prod.contains("execute_demolish_at_tile"));
        // No second despawn helper in production body.
        let despawn_hits = prod.matches(".despawn(").count();
        assert_eq!(
            despawn_hits, 1,
            "sole .despawn( must live inside execute_demolish_at_tile"
        );
    }

    /// G2: demolish -> undo restores the pinned package revision (and recall note), not `0`.
    #[test]
    fn undo_restore_carries_the_pinned_package_revision() {
        use bevy::ecs::system::SystemState;
        use crate::strategic::SitePackagePin;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let tile = IVec2::new(3, 3);
        let pinned = spawn_site_with_placement(app.world_mut(), tile, 9, true);
        spawn_site_with_placement(app.world_mut(), IVec2::new(20, 20), 10, true);
        app.world_mut().entity_mut(pinned).insert(SitePackagePin {
            package_revision: 4,
            recall_from: Some(2),
            recall_reason: Some("door moved".into()),
        });
        let mut state: SystemState<(
            Commands,
            Query<(
                Entity,
                &ConstructionSite,
                &PlannedSite,
                &SiteFootprint,
                Option<&BuildingDefinitionRef>,
            )>,
            Query<(&ConstructionSite, &SitePackagePin)>,
        )> = SystemState::new(app.world_mut());
        let (mut commands, sites, pins) = state.get_mut(app.world_mut()).expect("params");
        let (n, mut events) = execute_demolish_at_tile(
            &mut commands,
            BuildSiteTile { x: 3, z: 3 },
            &sites,
            None,
            None,
            false,
            None,
            DestroyCause::PlayerDemolish,
        );
        assert_eq!(n, 1);
        assert_eq!(events[0].package_revision, 0, "the funnel itself keeps the sentinel");
        pin_restored_revisions(&mut events, pins.iter().map(|(s, p)| (s.site_id, p)));
        assert_eq!(events[0].package_revision, 4);
        assert_eq!(events[0].recall_from, Some(2));
        assert_eq!(events[0].recall_reason.as_deref(), Some("door moved"));

        // A site without a pin keeps the sentinel (resolved to live at re-commit).
        let mut unpinned = events.clone();
        unpinned[0].site_id = SiteId(10);
        unpinned[0].package_revision = 0;
        pin_restored_revisions(&mut unpinned, pins.iter().map(|(s, p)| (s.site_id, p)));
        assert_eq!(unpinned[0].package_revision, 0);
        state.apply(app.world_mut());
    }
}
