//! MP-5 — formation member vehicle / squad proxies (presentation only).
//!
//! Reads [`Formation`] + [`FormationMember`]; never writes sim. Near zoom draws one body per
//! living member; far zoom defers to APP-6 symbols on the front overlay. Vehicle kinds without
//! **own art** stay plain tinted bodies at their grammar length (no ural-as-tank stand-in);
//! infantry is a plain figure.
//! Wrecks linger after [`FormationDestroyed`].

use std::collections::{HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::combat::{
    living_members, member_heading, Formation, FormationDestroyed, FormationMember, MemberDamage, UnitKind,
};

/// Near-zoom gate: below this px/tile the front overlay APP-6 symbols own the read.
pub const FORMATION_VEHICLE_PX_MIN: f32 = 8.0;
use crate::gui::{MainWorldCameraOrthoTrace, WorldPresentationMode};
use crate::presentation::vehicle_atlas::{
    apply_vehicle_sprite, damaged_sprite_tint, facing_from_dir, family_for_unit_kind, sprite_size_for_family,
    VehicleAtlasCatalog, VehicleLightingKey, VehicleLoadKey,
};
use crate::presentation::vehicle_grammar::VehicleGrammarRegistryRes;
use crate::presentation::vehicle_roles::{VehicleRole, VehicleRoleTable};
use crate::presentation::vehicle_voxel_mesher::DamageLook;
use crate::presentation::visual_asm::{VisualActionPhase, VisualActionState};
use crate::render::pixel_world::PixelWorldCameraFrame;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const INFANTRY_BODY_M: f32 = 4.5;
/// Smallest on-screen body, so a member stays visible where the zoom band starts.
const MIN_BODY_PX: f32 = 6.0;
/// Members stand one tile apart; a body never grows into its neighbour.
const MAX_BODY_TILES: f32 = 0.9;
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
    roles: Res<'w, VehicleRoleTable>,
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

pub(super) fn lighting_now(day_clock: Option<&crate::systems::sim_control::SimDayClock>) -> VehicleLightingKey {
    match day_clock {
        Some(t) if crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor(t) < 0.35 => VehicleLightingKey::Night,
        _ => VehicleLightingKey::Midday,
    }
}

/// What one member is doing, as far as its body shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stance {
    Holding,
    DugIn,
    Moving,
    Assaulting,
    Fighting,
    Withdrawing,
}

fn stance_for(f: &Formation) -> Stance {
    match f.posture {
        crate::combat::Posture::Retreat => Stance::Withdrawing,
        _ if f.engaged => Stance::Fighting,
        crate::combat::Posture::Attack => Stance::Assaulting,
        crate::combat::Posture::Move => Stance::Moving,
        crate::combat::Posture::Hold if f.fortify => Stance::DugIn,
        crate::combat::Posture::Hold => Stance::Holding,
    }
}

/// Faction colour shaded by stance.
fn stance_tint(slot: u8, stance: Stance) -> Color {
    let c = crate::render::faction_color(slot);
    let (toward, t, alpha) = match stance {
        Stance::Holding => ([0.0, 0.0, 0.0], 0.15, 1.0),
        Stance::DugIn => ([0.45, 0.32, 0.18], 0.55, 1.0),
        Stance::Moving => ([0.0, 0.0, 0.0], 0.0, 1.0),
        Stance::Assaulting => ([1.0, 0.2, 0.1], 0.35, 1.0),
        Stance::Fighting => ([1.0, 0.85, 0.25], 0.6, 1.0),
        Stance::Withdrawing => ([0.5, 0.5, 0.5], 0.4, 0.6),
    };
    let mix = |i: usize| c[i] + (toward[i] - c[i]) * t;
    Color::srgba(mix(0), mix(1), mix(2), alpha)
}

/// Sheets are drawn dark (olive hulls, darker still at night) and a sprite colour multiplies them,
/// so the plain faction colour came out almost black. This lifts it back. Olive paint swallows blue
/// most and green least, so each channel gets its own lift, or blue factions stay dark.
fn sheet_tint(color: Color, lighting: VehicleLightingKey) -> Color {
    let [r, g, b] = match lighting {
        VehicleLightingKey::Midday => [10.0, 8.0, 15.0],
        VehicleLightingKey::Night => [22.5, 24.0, 42.5],
    };
    let c = color.to_linear();
    Color::linear_rgba(c.red * r, c.green * g, c.blue * b, c.alpha)
}

/// Family each kind's member bodies stand for; `None` is a soldier figure (no vehicle).
pub(crate) fn body_family(kind: UnitKind, roles: &VehicleRoleTable) -> Option<&str> {
    VehicleRole::for_unit(kind).map(|role| roles.family(role))
}

/// Sheets to draw a vehicle member with, only when the family has its own.
pub(super) fn art_family<'a>(
    kind: UnitKind,
    atlas: &'a VehicleAtlasCatalog,
    roles: &'a VehicleRoleTable,
) -> Option<&'a str> {
    family_for_unit_kind(kind, atlas, roles)
}

/// Body edge in tiles for a length in metres at this zoom.
pub(crate) fn body_edge_tiles(metres: f32, px: f32) -> f32 {
    (metres / TILE_METRES_GAMEPLAY)
        .max(MIN_BODY_PX / px.max(0.05))
        .min(MAX_BODY_TILES)
}

/// World size of one member body. A soldier is upright, and lies flat when dug in.
fn body_size(kind: UnitKind, stance: Stance, family_m: f32, px: f32) -> Vec2 {
    if VehicleRole::for_unit(kind).is_none() {
        let edge = body_edge_tiles(INFANTRY_BODY_M, px);
        return match stance {
            Stance::DugIn => Vec2::new(edge, edge * 0.5),
            Stance::Fighting => Vec2::splat(edge * 0.75),
            _ => Vec2::new(edge * 0.6, edge),
        };
    }
    let edge = body_edge_tiles(family_m, px);
    Vec2::splat(if stance == Stance::DugIn { edge * 0.75 } else { edge })
}

/// Which read owns a formation at this zoom. The front overlay draws its symbol on the same gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormationRead {
    Symbol,
    Bodies,
}

fn read_at_zoom(px: f32) -> FormationRead {
    if px >= FORMATION_VEHICLE_PX_MIN {
        FormationRead::Bodies
    } else {
        FormationRead::Symbol
    }
}

/// Members with a body to draw, the same ones on the 2D map and in the 3D view.
pub(crate) fn living_member_set(
    formations: &Query<&Formation>,
    members: &Query<(Entity, &FormationMember, Option<&MemberDamage>)>,
) -> HashSet<u64> {
    let mut roster: HashMap<Entity, Vec<u64>> = HashMap::new();
    for (e, member, _) in members {
        roster.entry(member.formation).or_default().push(e.to_bits());
    }
    let mut live = HashSet::new();
    for (formation_e, rows) in &roster {
        if let Ok(f) = formations.get(*formation_e) {
            live.extend(living_members(f.kind, f.strength, formation_e.to_bits(), rows));
        }
    }
    live
}

/// Sync member vehicle/squad sprites near zoom; despawn when zoomed out or member gone.
pub(crate) fn sync_formation_presentation(
    mut commands: Commands,
    ctx: FormationPresentCtx,
    formations: Query<&Formation>,
    members: Query<(Entity, &FormationMember, Option<&MemberDamage>)>,
    mut index: ResMut<FormationPresentationIndex>,
    mut q: Query<(
        &FormationMemberPresentation,
        &mut Transform,
        &mut VisualActionState,
        &mut Sprite,
    )>,
) {
    let px = px_per_tile(ctx.mode.as_deref(), ctx.trace.as_deref(), ctx.pixel.as_deref());
    let show_bodies = read_at_zoom(px) == FormationRead::Bodies;
    let lighting = lighting_now(ctx.day_clock.as_deref());

    let live = if show_bodies { living_member_set(&formations, &members) } else { HashSet::new() };
    let stale: Vec<Entity> = index
        .by_member
        .keys()
        .copied()
        .filter(|m| !live.contains(&m.to_bits()))
        .collect();
    for m in stale {
        if let Some(e) = index.by_member.remove(&m) {
            commands.entity(e).despawn();
        }
    }
    if !show_bodies {
        return;
    }

    for (member_e, member, damage) in &members {
        if !live.contains(&member_e.to_bits()) {
            continue;
        }
        let Ok(formation) = formations.get(member.formation) else {
            continue;
        };
        let xz = member.tile.as_vec2() + Vec2::splat(0.5);
        let facing = facing_from_dir(member_heading(formation, member, damage));
        let phase = phase_for(formation);
        let stance = stance_for(formation);
        let load = load_for(formation);
        let art = art_family(formation.kind, &ctx.atlas, &ctx.roles).filter(|_| ctx.atlas.ready);
        let family_m = body_family(formation.kind, &ctx.roles)
            .map_or(INFANTRY_BODY_M, |f| sprite_size_for_family(f, &ctx.grammar.registry).x);
        let size = body_size(formation.kind, stance, family_m, px);
        let mut fresh = Sprite {
            color: stance_tint(formation.faction_slot, stance),
            custom_size: Some(size),
            ..default()
        };
        if let Some(f) = art {
            apply_vehicle_sprite(&mut fresh, &ctx.atlas, f, load, lighting, facing, size);
            fresh.color = sheet_tint(fresh.color, lighting);
        }
        let damaged = damage.is_some_and(|d| DamageLook::from(d.lost).any());
        fresh.color = damaged_sprite_tint(fresh.color, damaged);

        if let Some(&e) = index.by_member.get(&member_e) {
            if let Ok((_, mut tf, mut vis, mut sprite)) = q.get_mut(e) {
                tf.translation.x = xz.x;
                tf.translation.y = xz.y;
                tf.rotation = Quat::IDENTITY;
                vis.facing = facing;
                vis.set_phase(phase);
                *sprite = fresh;
            }
        } else {
            let e = commands
                .spawn((
                    FormationMemberPresentation {
                        member: member_e,
                        formation: member.formation,
                    },
                    Transform::from_xyz(xz.x, xz.y, 2.05),
                    fresh,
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
    grammar: Res<VehicleGrammarRegistryRes>,
    roles: Res<VehicleRoleTable>,
    day_clock: Option<Res<crate::systems::sim_control::SimDayClock>>,
) {
    let lighting = lighting_now(day_clock.as_deref());
    for ev in destroyed.read() {
        let xz = ev.tile.as_vec2() + Vec2::splat(0.5);
        let family_m = body_family(ev.kind, &roles)
            .map_or(INFANTRY_BODY_M, |f| sprite_size_for_family(f, &grammar.registry).x);
        let size = body_size(ev.kind, Stance::Holding, family_m, FORMATION_VEHICLE_PX_MIN);
        let mut sprite = Sprite {
            color: Color::srgba(0.35, 0.32, 0.28, 0.85),
            custom_size: Some(size),
            ..default()
        };
        if let Some(family) = art_family(ev.kind, &atlas, &roles).filter(|_| atlas.ready) {
            apply_vehicle_sprite(
                &mut sprite,
                &atlas,
                family,
                VehicleLoadKey::Empty,
                lighting,
                0,
                size,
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
    use crate::combat::{member_count_for_kind, visible_body_count, Formation, Posture};
    use crate::presentation::vehicle_atlas::VehicleFamilyAtlas;

    const KINDS: [UnitKind; 7] = [
        UnitKind::Infantry,
        UnitKind::Mechanized,
        UnitKind::Armor,
        UnitKind::Artillery,
        UnitKind::Recon,
        UnitKind::Engineer,
        UnitKind::AirDefense,
    ];

    fn atlas_with(families: &[(&str, bool)]) -> VehicleAtlasCatalog {
        let mut atlas = VehicleAtlasCatalog::default();
        atlas.default_family = "civ_truck_01".into();
        for &(id, own_art) in families {
            atlas.by_id.insert(
                id.into(),
                VehicleFamilyAtlas {
                    id: id.into(),
                    kind: String::new(),
                    facings: 8,
                    own_art,
                    sheets: Default::default(),
                    turret: None,
                },
            );
        }
        atlas
    }

    #[test]
    fn a_lost_part_scorches_the_flat_sprite_and_repair_restores_it() {
        let base = stance_tint(0, Stance::Moving);
        let hit = damaged_sprite_tint(base, true).to_linear();
        let whole = base.to_linear();
        assert!(hit.red < whole.red || hit.green < whole.green);
        assert!(hit.green <= whole.green && hit.blue <= whole.blue);
        assert_eq!(hit.alpha, whole.alpha);
        assert_eq!(damaged_sprite_tint(base, false), base);
    }

    #[test]
    fn every_member_kind_maps_to_a_body() {
        let borrowed = atlas_with(&[("ural_01", true), ("mbt_01", false)]);
        let roles = VehicleRoleTable::default();
        for kind in KINDS {
            if kind == UnitKind::Infantry {
                assert_eq!(body_family(kind, &roles), None);
                assert_eq!(art_family(kind, &borrowed, &roles), None, "no truck for a soldier");
            } else {
                assert!(body_family(kind, &roles).is_some(), "{kind:?}");
                let truck = (kind == UnitKind::Engineer).then_some("ural_01");
                assert_eq!(art_family(kind, &borrowed, &roles), truck, "{kind:?} must not pose as a truck");
            }
        }
        let own = atlas_with(&[("ural_01", true), ("mbt_01", true)]);
        assert_eq!(art_family(UnitKind::Armor, &own, &roles), Some("mbt_01"));
    }

    #[test]
    fn the_shipped_role_file_gives_every_unit_the_old_body() {
        let registry = crate::presentation::vehicle_grammar::load_vehicle_grammar_registry();
        let path = crate::presentation::vehicle_roles::vehicle_roles_path();
        let (roles, _) = crate::presentation::vehicle_roles::load_vehicle_role_table(&path, &registry);
        let old = [
            None,
            Some("ifv_01"),
            Some("mbt_01"),
            Some("spg_01"),
            Some("recon_01"),
            Some("ural_01"),
            Some("aa_01"),
        ];
        for (kind, want) in KINDS.into_iter().zip(old) {
            assert_eq!(body_family(kind, &roles), want, "{kind:?}");
        }
    }

    /// Every faction must be readable on the shipped sheets, day and night.
    #[test]
    fn faction_colour_survives_on_the_shipped_sheets() {
        for id in ["mbt_01", "ifv_01", "spg_01", "aa_01", "recon_01"] {
            for (name, lighting, floor) in [
                ("hull_midday", VehicleLightingKey::Midday, 0.35),
                ("turret_midday", VehicleLightingKey::Midday, 0.35),
                ("hull_night", VehicleLightingKey::Night, 0.2),
                ("turret_night", VehicleLightingKey::Night, 0.2),
            ] {
                let path = format!("assets/textures/vehicles/{id}/tile_map_{id}_{name}.png");
                let sheet = image::open(&path).unwrap_or_else(|e| panic!("{path}: {e}")).to_rgba8();
                let (mut sum, mut n) = (Vec3::ZERO, 0.0_f32);
                for p in sheet.pixels().step_by(7).filter(|p| p[3] > 200) {
                    let c = Color::srgb_u8(p[0], p[1], p[2]).to_linear();
                    sum += Vec3::new(c.red, c.green, c.blue);
                    n += 1.0;
                }
                let mean = sum / n;
                for slot in 0..16 {
                    let flat = stance_tint(slot, Stance::Moving);
                    let (tint, want) = (sheet_tint(flat, lighting).to_linear(), flat.to_linear());
                    let drawn = (mean * Vec3::new(tint.red, tint.green, tint.blue)).max_element();
                    let plain = want.red.max(want.green).max(want.blue);
                    assert!(drawn >= plain * floor, "{id} {name} faction {slot}: {drawn:.3} of {plain:.3}");
                    assert_eq!(tint.alpha, want.alpha);
                }
            }
        }
    }

    /// Combat keeps its own list of parts. It must name what the vehicle files really have.
    #[test]
    fn combat_parts_match_the_vehicle_files() {
        use crate::combat::{FrontBalance, RunningGear, VehiclePart};
        let registry = crate::presentation::vehicle_grammar::load_vehicle_grammar_registry();
        let balance = FrontBalance::default();
        let roles = VehicleRoleTable::default();
        for kind in KINDS {
            let rules = balance.parts.kind(kind);
            assert_eq!(rules.is_some(), body_family(kind, &roles).is_some(), "{kind:?}");
            let (Some(rules), Some(family)) = (rules, body_family(kind, &roles)) else { continue };
            let g = registry.get(family).expect(family);
            let has = |part| rules.parts.iter().any(|p| p.part == part);
            assert_eq!(has(VehiclePart::Turret), g.turret.is_some(), "{family}");
            assert_eq!(has(VehiclePart::Gun), g.barrel.is_some(), "{family}");
            assert_eq!(rules.running == RunningGear::Tracks, g.tracks.is_some(), "{family}");
            assert!(has(VehiclePart::LeftSide) && has(VehiclePart::RightSide) && has(VehiclePart::Engine), "{family}");
        }
    }

    #[test]
    fn bodies_equal_living_members_without_fillers() {
        for kind in KINDS {
            let full = member_count_for_kind(kind);
            assert!((2..=4).contains(&full), "{kind:?} {full}");
            let members: Vec<u64> = (0..u64::from(full)).map(|i| 100 + i).collect();
            let mut drawn = living_members(kind, 1.0, 7, &members);
            drawn.sort_unstable();
            assert_eq!(drawn, members, "{kind:?}");
            assert_eq!(living_members(kind, 1.0, 7, &members[..1]), members[..1]);
            assert!(living_members(kind, 1.0, 7, &[]).is_empty());
            assert!(living_members(kind, 0.0, 7, &members).is_empty());
        }
    }

    #[test]
    fn losses_are_stable_for_a_seed_and_monotonic() {
        let members = [11u64, 12, 13, 14];
        let shuffled = [13u64, 11, 14, 12];
        let mut before = living_members(UnitKind::Infantry, 1.0, 0xA11CE5, &members);
        for step in (0..=20).rev() {
            let strength = step as f32 / 20.0;
            let now = living_members(UnitKind::Infantry, strength, 0xA11CE5, &members);
            assert_eq!(
                now,
                living_members(UnitKind::Infantry, strength, 0xA11CE5, &shuffled)
            );
            assert_eq!(
                now.len(),
                usize::from(visible_body_count(UnitKind::Infantry, strength))
            );
            assert!(now.iter().all(|m| before.contains(m)), "a lost body came back");
            before = now;
        }
    }

    #[test]
    fn posture_and_engagement_change_the_look() {
        let mut f = Formation::new(0, UnitKind::Infantry, IVec2::ZERO);
        let mut looks = Vec::new();
        let mut push = |f: &Formation| {
            let stance = stance_for(f);
            looks.push((
                stance_tint(f.faction_slot, stance).to_srgba().to_f32_array(),
                body_size(f.kind, stance, INFANTRY_BODY_M, 16.0),
            ));
        };
        push(&f);
        f.fortify = true;
        push(&f);
        f.fortify = false;
        f.posture = Posture::Move;
        push(&f);
        f.posture = Posture::Attack;
        push(&f);
        f.engaged = true;
        push(&f);
        f.posture = Posture::Retreat;
        push(&f);
        for (i, a) in looks.iter().enumerate() {
            for b in &looks[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(phase_for(&f), VisualActionPhase::Damaged);
    }

    #[test]
    fn distant_view_selects_the_symbol_and_not_the_bodies() {
        assert_eq!(read_at_zoom(FORMATION_VEHICLE_PX_MIN - 0.01), FormationRead::Symbol);
        assert_eq!(read_at_zoom(FORMATION_VEHICLE_PX_MIN), FormationRead::Bodies);
    }

    #[test]
    fn bodies_stay_inside_their_tile() {
        for px in [FORMATION_VEHICLE_PX_MIN, 16.0, 64.0] {
            for kind in KINDS {
                let size = body_size(kind, Stance::Holding, 11.4, px);
                assert!(size.max_element() <= MAX_BODY_TILES, "{kind:?} {px} {size}");
                assert!(size.min_element() > 0.0);
            }
        }
    }
}
