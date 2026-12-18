//! MP-5 — formation member vehicle / squad proxies (presentation only).
//!
//! Reads [`Formation`] + [`FormationMember`]; never writes sim. Near zoom uses vehicle atlas
//! sheets only when the family has **own art** (no ural-as-tank stand-in); far zoom defers to
//! APP-6 symbols on the front overlay. Wrecks linger after [`FormationDestroyed`].

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::combat::{
    member_count_for_kind, Formation, FormationDestroyed, FormationMember, UnitKind,
};

/// Near-zoom gate: below this px/tile the front overlay APP-6 symbols own the read.
pub const FORMATION_VEHICLE_PX_MIN: f32 = 8.0;
use crate::gui::{MainWorldCameraOrthoTrace, WorldPresentationMode};
use crate::presentation::vehicle_atlas::{
    apply_vehicle_sprite, facing_from_dir, family_for_unit_kind, sprite_size_for_family,
    VehicleAtlasCatalog, VehicleLightingKey, VehicleLoadKey,
};
use crate::presentation::vehicle_grammar::VehicleGrammarRegistryRes;
use crate::presentation::visual_asm::{VisualActionPhase, VisualActionState};
use crate::render::pixel_world::PixelWorldCameraFrame;

const INFANTRY_SPRITE_M: Vec2 = Vec2::new(4.5, 4.5);
const FALLBACK_MEMBER_SPRITE_M: Vec2 = Vec2::new(8.0, 8.0);
/// How long wreck sprites linger after destroy (real seconds).
const WRECK_HOLD_SECS: f32 = 8.0;

/// Marks a presentation proxy for one [`FormationMember`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FormationMemberPresentation {
    pub member: Entity,
    pub formation: Entity,
}

/// Wreck left after a formation is destroyed (presentation only).
#[derive(Component, Clone, Debug)]
pub struct FormationWreck {
    pub kind: UnitKind,
    pub faction_slot: u8,
    pub age_s: f32,
}

#[derive(Resource, Default)]
pub struct FormationPresentationIndex {
    pub by_member: HashMap<Entity, Entity>,
}

/// Zoom + atlas + grammar for formation member sprites (keeps the sync system ≤8 params).
#[derive(SystemParam)]
pub(crate) struct FormationPresentCtx<'w> {
    atlas: Res<'w, VehicleAtlasCatalog>,
    grammar: Res<'w, VehicleGrammarRegistryRes>,
    day_clock: Option<Res<'w, crate::systems::sim_control::SimDayClock>>,
    mode: Option<Res<'w, WorldPresentationMode>>,
    trace: Option<Res<'w, MainWorldCameraOrthoTrace>>,
    pixel: Option<Res<'w, PixelWorldCameraFrame>>,
}

fn px_per_tile(
    mode: Option<&WorldPresentationMode>,
    trace: Option<&MainWorldCameraOrthoTrace>,
    pixel: Option<&PixelWorldCameraFrame>,
) -> f32 {
    let pixel_on = mode.is_some_and(|m| m.is_pixel_world());
    if pixel_on {
        return pixel.map_or(1.0, |f| f.px_per_tile.max(0.05));
    }
    trace.map_or(1.0, |t| {
        if t.fixed_width > 0.0 && t.view_pixels.x > 0.0 {
            t.view_pixels.x / t.fixed_width
        } else {
            1.0
        }
    })
}

fn member_facing(f: &Formation, m: &FormationMember) -> u8 {
    if let Some(t) = f.target {
        let d = (t - m.tile).as_vec2();
        if d.length_squared() > 1e-4 {
            return facing_from_dir(d);
        }
    }
    if m.slot_offset != IVec2::ZERO {
        return facing_from_dir(m.slot_offset.as_vec2());
    }
    0
}

fn phase_for(f: &Formation) -> VisualActionPhase {
    match f.posture {
        crate::combat::Posture::Move | crate::combat::Posture::Attack => VisualActionPhase::Move,
        crate::combat::Posture::Retreat => VisualActionPhase::Damaged,
        crate::combat::Posture::Hold => {
            if f.engaged {
                VisualActionPhase::Alert
            } else if f.fortify {
                VisualActionPhase::Work
            } else {
                VisualActionPhase::Idle
            }
        }
    }
}

fn load_for(f: &Formation) -> VehicleLoadKey {
    if f.engaged || matches!(f.posture, crate::combat::Posture::Attack) {
        VehicleLoadKey::Full
    } else {
        VehicleLoadKey::Empty
    }
}

fn faction_tint(slot: u8) -> Color {
    let c = crate::render::faction_color(slot);
    Color::srgba(c[0], c[1], c[2], 1.0)
}

/// How many member bodies to draw for this strength. Full strength keeps the
/// kind's 2–4 bodies; losses drop bodies, never below one while the formation lives.
#[must_use]
pub fn visible_body_count(kind: UnitKind, strength: f32) -> u8 {
    let full = member_count_for_kind(kind);
    if !strength.is_finite() || strength <= 0.0 {
        return 0;
    }
    let keep = (f32::from(full) * strength.clamp(0.0, 1.0)).ceil() as u8;
    keep.clamp(1, full)
}

fn slot_rank(seed: u64, slot_id: u8) -> u64 {
    seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(u64::from(slot_id).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        ^ seed.rotate_left(17)
}

/// Seeded losses: the same formation and strength always hide the same slots.
#[must_use]
pub fn member_body_visible(kind: UnitKind, slot_id: u8, strength: f32, seed: u64) -> bool {
    let full = member_count_for_kind(kind);
    if slot_id >= full {
        return false;
    }
    let keep = visible_body_count(kind, strength);
    if keep == 0 {
        return false;
    }
    if keep >= full {
        return true;
    }
    let mut ranked: Vec<(u64, u8)> = (0..full).map(|slot| (slot_rank(seed, slot), slot)).collect();
    ranked.sort_unstable();
    ranked.iter().take(keep as usize).any(|(_, slot)| *slot == slot_id)
}

/// Sync member vehicle/squad sprites near zoom; despawn when zoomed out or member gone.
pub fn sync_formation_presentation(
    mut commands: Commands,
    ctx: FormationPresentCtx,
    formations: Query<&Formation>,
    members: Query<(Entity, &FormationMember)>,
    mut index: ResMut<FormationPresentationIndex>,
    mut q: Query<(
        &FormationMemberPresentation,
        &mut Transform,
        &mut VisualActionState,
        &mut Sprite,
    )>,
) {
    let px = px_per_tile(ctx.mode.as_deref(), ctx.trace.as_deref(), ctx.pixel.as_deref());
    let show_vehicles = px >= FORMATION_VEHICLE_PX_MIN;
    let lighting = match ctx.day_clock.as_deref() {
        Some(t)
            if crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor(t) < 0.35 =>
        {
            VehicleLightingKey::Night
        }
        _ => VehicleLightingKey::Midday,
    };

    let live: std::collections::HashSet<Entity> = members
        .iter()
        .filter(|(_, member)| {
            formations.get(member.formation).is_ok_and(|formation| {
                member_body_visible(
                    formation.kind,
                    member.slot_id,
                    formation.strength,
                    member.formation.to_bits(),
                )
            })
        })
        .map(|(e, _)| e)
        .collect();
    let stale: Vec<Entity> = index
        .by_member
        .keys()
        .copied()
        .filter(|m| !live.contains(m) || !show_vehicles)
        .collect();
    for m in stale {
        if let Some(e) = index.by_member.remove(&m) {
            commands.entity(e).despawn();
        }
    }
    if !show_vehicles {
        return;
    }

    for (member_e, member) in &members {
        let Ok(formation) = formations.get(member.formation) else {
            continue;
        };
        if !member_body_visible(
            formation.kind,
            member.slot_id,
            formation.strength,
            member.formation.to_bits(),
        ) {
            continue;
        }
        let xz = member.tile.as_vec2() + Vec2::splat(0.5);
        let facing = member_facing(formation, member);
        let phase = phase_for(formation);
        let family = family_for_unit_kind(formation.kind, &ctx.atlas);
        let load = load_for(formation);
        let infantry = formation.kind == UnitKind::Infantry;
        let use_atlas = ctx.atlas.ready && family.is_some_and(|f| ctx.atlas.has_own_art(f));
        let size = if infantry {
            INFANTRY_SPRITE_M
        } else if let Some(f) = family {
            sprite_size_for_family(f, &ctx.grammar.registry)
        } else {
            FALLBACK_MEMBER_SPRITE_M
        };

        if let Some(&e) = index.by_member.get(&member_e) {
            if let Ok((_, mut tf, mut vis, mut sprite)) = q.get_mut(e) {
                tf.translation.x = xz.x;
                tf.translation.y = xz.y;
                tf.rotation = Quat::IDENTITY;
                vis.facing = facing;
                vis.set_phase(phase);
                if !use_atlas {
                    sprite.image = Handle::default();
                    sprite.texture_atlas = None;
                    sprite.custom_size = Some(size);
                    sprite.color = faction_tint(formation.faction_slot);
                } else if let Some(f) = family {
                    apply_vehicle_sprite(
                        &mut sprite,
                        &ctx.atlas,
                        f,
                        load,
                        lighting,
                        facing,
                        size,
                    );
                }
            }
        } else {
            let mut sprite = Sprite {
                color: faction_tint(formation.faction_slot),
                custom_size: Some(size),
                ..default()
            };
            if use_atlas {
                if let Some(f) = family {
                    apply_vehicle_sprite(
                        &mut sprite,
                        &ctx.atlas,
                        f,
                        load,
                        lighting,
                        facing,
                        size,
                    );
                }
            }
            let e = commands
                .spawn((
                    FormationMemberPresentation {
                        member: member_e,
                        formation: member.formation,
                    },
                    Transform::from_xyz(xz.x, xz.y, 2.05),
                    sprite,
                    VisualActionState {
                        phase,
                        phase_age_secs: 0.0,
                        facing,
                    },
                    Name::new(format!("formation_member:{}", member_e)),
                ))
                .id();
            index.by_member.insert(member_e, e);
        }
    }
}

/// Spawn wreck sprites when formations are destroyed (MP-5).
pub fn spawn_formation_wrecks_system(
    mut commands: Commands,
    mut destroyed: MessageReader<FormationDestroyed>,
    atlas: Res<VehicleAtlasCatalog>,
    day_clock: Option<Res<crate::systems::sim_control::SimDayClock>>,
) {
    let lighting = match day_clock.as_deref() {
        Some(t)
            if crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor(t) < 0.35 =>
        {
            VehicleLightingKey::Night
        }
        _ => VehicleLightingKey::Midday,
    };
    for ev in destroyed.read() {
        let xz = ev.tile.as_vec2() + Vec2::splat(0.5);
        let family = family_for_unit_kind(ev.kind, &atlas)
            .filter(|id| atlas.ready && atlas.has_own_art(id));
        let mut sprite = Sprite {
            color: Color::srgba(0.35, 0.32, 0.28, 0.85),
            custom_size: Some(FALLBACK_MEMBER_SPRITE_M),
            ..default()
        };
        if let Some(family) = family {
            apply_vehicle_sprite(
                &mut sprite,
                &atlas,
                family,
                VehicleLoadKey::Empty,
                lighting,
                0,
                FALLBACK_MEMBER_SPRITE_M,
            );
            sprite.color = Color::srgba(0.45, 0.4, 0.35, 0.75);
        }
        commands.spawn((
            FormationWreck {
                kind: ev.kind,
                faction_slot: ev.faction_slot,
                age_s: 0.0,
            },
            Transform::from_xyz(xz.x, xz.y, 2.04),
            sprite,
            Name::new(format!("formation_wreck:{}", ev.entity)),
        ));
    }
}

pub fn tick_formation_wrecks_system(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut FormationWreck, &mut Sprite)>,
) {
    let dt = time.delta_secs();
    for (e, mut wreck, mut sprite) in &mut q {
        wreck.age_s += dt;
        let t = (wreck.age_s / WRECK_HOLD_SECS).clamp(0.0, 1.0);
        sprite.color.set_alpha(0.85 * (1.0 - t));
        if wreck.age_s >= WRECK_HOLD_SECS {
            commands.entity(e).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::Formation;

    #[test]
    fn family_maps_armor_to_mbt_when_catalog_has_it() {
        let mut atlas = VehicleAtlasCatalog::default();
        atlas.default_family = "civ_truck_01".into();
        atlas.by_id.insert(
            "mbt_01".into(),
            crate::presentation::vehicle_atlas::VehicleFamilyAtlas {
                id: "mbt_01".into(),
                kind: "armor".into(),
                facings: 8,
                own_art: true,
                sheets: Default::default(),
            },
        );
        atlas.by_id.insert(
            "ural_01".into(),
            crate::presentation::vehicle_atlas::VehicleFamilyAtlas {
                id: "ural_01".into(),
                kind: "truck".into(),
                facings: 8,
                own_art: true,
                sheets: Default::default(),
            },
        );
        assert_eq!(family_for_unit_kind(UnitKind::Armor, &atlas), Some("mbt_01"));
        assert_eq!(family_for_unit_kind(UnitKind::Infantry, &atlas), None);
    }

    #[test]
    fn vehicle_px_gate_matches_front_overlay_constant() {
        assert!(FORMATION_VEHICLE_PX_MIN >= 4.0);
        let f = Formation::new(0, UnitKind::Armor, IVec2::ZERO);
        assert_eq!(phase_for(&f), VisualActionPhase::Idle);
    }

    #[test]
    fn full_strength_keeps_two_to_four_bodies_without_fillers() {
        assert_eq!(visible_body_count(UnitKind::Artillery, 1.0), 2);
        assert_eq!(visible_body_count(UnitKind::Armor, 1.0), 3);
        assert_eq!(visible_body_count(UnitKind::Infantry, 1.0), 4);
        for kind in [UnitKind::Artillery, UnitKind::Armor, UnitKind::Infantry] {
            let full = member_count_for_kind(kind);
            assert!((2..=4).contains(&full), "{kind:?} {full}");
            for slot in 0..full {
                assert!(member_body_visible(kind, slot, 1.0, 7));
            }
            assert!(!member_body_visible(kind, full, 1.0, 7), "no filler bodies");
        }
    }

    #[test]
    fn strength_losses_are_seeded_and_keep_one_body() {
        let seed = 0xA11C_E5u64;
        let half = visible_body_count(UnitKind::Infantry, 0.5);
        assert_eq!(half, 2);
        let first: Vec<u8> = (0..4)
            .filter(|slot| member_body_visible(UnitKind::Infantry, *slot, 0.5, seed))
            .collect();
        let again: Vec<u8> = (0..4)
            .filter(|slot| member_body_visible(UnitKind::Infantry, *slot, 0.5, seed))
            .collect();
        assert_eq!(first, again);
        assert_eq!(first.len(), 2);
        assert_eq!(visible_body_count(UnitKind::Armor, 0.1), 1);
        assert_eq!(visible_body_count(UnitKind::Infantry, 0.0), 0);
        let other: Vec<u8> = (0..4)
            .filter(|slot| member_body_visible(UnitKind::Infantry, *slot, 0.5, seed ^ 1))
            .collect();
        assert_eq!(other.len(), 2);
    }

    #[test]
    fn posture_and_engagement_change_the_member_phase() {
        let mut hold = Formation::new(0, UnitKind::Armor, IVec2::ZERO);
        assert_eq!(phase_for(&hold), VisualActionPhase::Idle);
        hold.engaged = true;
        assert_eq!(phase_for(&hold), VisualActionPhase::Alert);
        hold.posture = crate::combat::Posture::Attack;
        assert_eq!(phase_for(&hold), VisualActionPhase::Move);
        hold.posture = crate::combat::Posture::Retreat;
        assert_eq!(phase_for(&hold), VisualActionPhase::Damaged);
    }
}
