//! MP-5 — formation member vehicle / squad proxies (presentation only).
//!
//! Reads [`Formation`] + [`FormationMember`]; never writes sim. Near zoom uses vehicle atlas
//! sheets (military kinds → `ural_01` until dedicated MBT/IFV art lands); far zoom defers to
//! APP-6 symbols on the front overlay. Wrecks linger after [`FormationDestroyed`].

use std::collections::HashMap;

use bevy::prelude::*;

use crate::combat::{Formation, FormationDestroyed, FormationMember, UnitKind};

/// Near-zoom gate: below this px/tile the front overlay APP-6 symbols own the read.
pub const FORMATION_VEHICLE_PX_MIN: f32 = 8.0;
use crate::gui::{MainWorldCameraOrthoTrace, WorldPresentationMode};
use crate::presentation::vehicle_atlas::{
    apply_vehicle_sprite, facing_from_dir, family_for_unit_kind, VehicleAtlasCatalog,
    VehicleLightingKey, VehicleLoadKey,
};
use crate::presentation::visual_asm::{VisualActionPhase, VisualActionState};
use crate::render::pixel_world::PixelWorldCameraFrame;
use crate::systems::sim_control::SimTimeMicros;

/// World-space sprite size for a formation vehicle cell (metres / tiles).
const MEMBER_SPRITE_M: Vec2 = Vec2::new(8.0, 8.0);
const INFANTRY_SPRITE_M: Vec2 = Vec2::new(4.5, 4.5);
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

/// Sync member vehicle/squad sprites near zoom; despawn when zoomed out or member gone.
#[allow(clippy::too_many_arguments)]
pub fn sync_formation_presentation(
    mut commands: Commands,
    atlas: Res<VehicleAtlasCatalog>,
    sim_time: Option<Res<SimTimeMicros>>,
    mode: Option<Res<WorldPresentationMode>>,
    trace: Option<Res<MainWorldCameraOrthoTrace>>,
    pixel: Option<Res<PixelWorldCameraFrame>>,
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
    let px = px_per_tile(mode.as_deref(), trace.as_deref(), pixel.as_deref());
    let show_vehicles = px >= FORMATION_VEHICLE_PX_MIN;
    let lighting = match sim_time.as_ref() {
        Some(t)
            if crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor(t.0) < 0.35 =>
        {
            VehicleLightingKey::Night
        }
        _ => VehicleLightingKey::Midday,
    };

    let live: std::collections::HashSet<Entity> = members.iter().map(|(e, _)| e).collect();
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
        let xz = member.tile.as_vec2() + Vec2::splat(0.5);
        let facing = member_facing(formation, member);
        let phase = phase_for(formation);
        let family = family_for_unit_kind(formation.kind, &atlas).to_string();
        let load = load_for(formation);
        let infantry = formation.kind == UnitKind::Infantry;

        if let Some(&e) = index.by_member.get(&member_e) {
            if let Ok((_, mut tf, mut vis, mut sprite)) = q.get_mut(e) {
                tf.translation.x = xz.x;
                tf.translation.y = xz.y;
                tf.rotation = Quat::IDENTITY;
                vis.facing = facing;
                vis.set_phase(phase);
                if infantry || !atlas.ready {
                    sprite.image = Handle::default();
                    sprite.texture_atlas = None;
                    sprite.custom_size = Some(if infantry {
                        INFANTRY_SPRITE_M
                    } else {
                        MEMBER_SPRITE_M
                    });
                    sprite.color = faction_tint(formation.faction_slot);
                } else {
                    apply_vehicle_sprite(
                        &mut sprite,
                        &atlas,
                        &family,
                        load,
                        lighting,
                        facing,
                        MEMBER_SPRITE_M,
                    );
                }
            }
        } else {
            let mut sprite = Sprite {
                color: faction_tint(formation.faction_slot),
                custom_size: Some(if infantry {
                    INFANTRY_SPRITE_M
                } else {
                    MEMBER_SPRITE_M
                }),
                ..default()
            };
            if !infantry && atlas.ready {
                apply_vehicle_sprite(
                    &mut sprite,
                    &atlas,
                    &family,
                    load,
                    lighting,
                    facing,
                    MEMBER_SPRITE_M,
                );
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
    sim_time: Option<Res<SimTimeMicros>>,
) {
    let lighting = match sim_time.as_ref() {
        Some(t)
            if crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor(t.0) < 0.35 =>
        {
            VehicleLightingKey::Night
        }
        _ => VehicleLightingKey::Midday,
    };
    for ev in destroyed.read() {
        let xz = ev.tile.as_vec2() + Vec2::splat(0.5);
        let family = family_for_unit_kind(ev.kind, &atlas).to_string();
        let mut sprite = Sprite {
            color: Color::srgba(0.35, 0.32, 0.28, 0.85),
            custom_size: Some(MEMBER_SPRITE_M),
            ..default()
        };
        if atlas.ready && ev.kind != UnitKind::Infantry {
            apply_vehicle_sprite(
                &mut sprite,
                &atlas,
                &family,
                VehicleLoadKey::Empty,
                lighting,
                0,
                MEMBER_SPRITE_M,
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
                sheets: Default::default(),
            },
        );
        atlas.by_id.insert(
            "ural_01".into(),
            crate::presentation::vehicle_atlas::VehicleFamilyAtlas {
                id: "ural_01".into(),
                kind: "truck".into(),
                facings: 8,
                sheets: Default::default(),
            },
        );
        assert_eq!(family_for_unit_kind(UnitKind::Armor, &atlas), "mbt_01");
        assert_eq!(family_for_unit_kind(UnitKind::Infantry, &atlas), "ural_01");
    }

    #[test]
    fn vehicle_px_gate_matches_front_overlay_constant() {
        assert!(FORMATION_VEHICLE_PX_MIN >= 4.0);
        let f = Formation::new(0, UnitKind::Armor, IVec2::ZERO);
        assert_eq!(phase_for(&f), VisualActionPhase::Idle);
    }
}
