//! Turrets of formation members on the 2D map (VPART-2D). Display only.
//!
//! [`Formation::aim`] says what a formation fires at. Each body whose family has turret sheets gets
//! one turret sprite as a child, so it moves and disappears with the body.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use crate::combat::{CombatClock, Formation, FormationMember, MemberDamage, VehiclePart};
use crate::presentation::formation_view::{art_family, lighting_now, FormationMemberPresentation};
use crate::presentation::vehicle_atlas::{VehicleAtlasCatalog, VehicleTurretAtlas};
use crate::presentation::vehicle_roles::VehicleRoleTable;
use crate::presentation::visual_asm::VisualActionState;

/// Turret speed in sim time, so pause stops it and faster time speeds it up.
pub(crate) const TURN_RAD_PER_S: f32 = 40.0 * PI / 180.0;
/// The sheets look down at 30 degrees, which halves distances up and down the map.
const GROUND_SQUASH: f32 = 0.5;

/// Turret sprite of one member body.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MemberTurret {
    /// Compass bearing of the gun in radians: 0 up the map, clockwise.
    pub bearing: f32,
}

pub(crate) fn bearing_of(d: Vec2) -> Option<f32> {
    (d.length_squared() > 1e-4).then(|| d.x.atan2(d.y))
}

/// Turn the short way round, at most `step` radians.
pub(crate) fn turn_toward(from: f32, to: f32, step: f32) -> f32 {
    let gap = (to - from + PI).rem_euclid(TAU) - PI;
    (from + gap.clamp(-step, step)).rem_euclid(TAU)
}

/// Where a turret wants to point: the tile fired at, else ahead. A jammed one points ahead.
pub(crate) fn wanted_bearing(f: &Formation, m: &FormationMember, damage: Option<&MemberDamage>, hull: f32) -> f32 {
    f.aim
        .filter(|_| !damage.is_some_and(|d| d.lost.has(VehiclePart::Turret)))
        .and_then(|tile| bearing_of((tile - m.tile).as_vec2()))
        .unwrap_or(hull)
}

fn aim_cell(bearing: f32, aims: u8) -> usize {
    let n = i32::from(aims.max(1));
    ((bearing / TAU * n as f32).round() as i32).rem_euclid(n) as usize
}

/// Where the pivot sits on a body of this edge length facing `hull`.
fn pivot_offset(turret: &VehicleTurretAtlas, hull: f32, edge: f32) -> Vec3 {
    let ahead = turret.forward * edge;
    Vec3::new(hull.sin() * ahead, hull.cos() * ahead * GROUND_SQUASH, 0.01)
}

/// Which sheets a body's turret comes from (vehicle art, read only).
#[derive(bevy::ecs::system::SystemParam)]
pub struct TurretArt<'w> {
    atlas: Res<'w, VehicleAtlasCatalog>,
    roles: Res<'w, VehicleRoleTable>,
}

/// Turn every turret toward its formation's target, or back to the front when there is none.
pub fn turn_member_turrets(
    mut commands: Commands,
    art: TurretArt,
    day_clock: Option<Res<crate::systems::sim_control::SimDayClock>>,
    clock: Option<Res<CombatClock>>,
    formations: Query<&Formation>,
    members: Query<(&FormationMember, Option<&MemberDamage>)>,
    bodies: Query<
        (Entity, &FormationMemberPresentation, &VisualActionState, &Sprite, Option<&Children>),
        Without<MemberTurret>,
    >,
    mut turrets: Query<(&mut MemberTurret, &mut Transform, &mut Sprite)>,
) {
    let TurretArt { atlas, roles } = art;
    if !atlas.ready {
        return;
    }
    let step = TURN_RAD_PER_S * clock.map_or(0.0, |c| c.dt_s);
    let lighting = lighting_now(day_clock.as_deref());
    for (body, shown, action, hull_sprite, children) in &bodies {
        let (Ok(formation), Ok((member, damage))) = (formations.get(shown.formation), members.get(shown.member)) else {
            continue;
        };
        let Some(turret) = art_family(formation.kind, &atlas, &roles)
            .and_then(|id| atlas.by_id.get(id))
            .and_then(|family| family.turret.as_ref())
        else {
            continue;
        };
        let Some(sheet) = turret.sheets.get(&lighting).or_else(|| turret.sheets.values().next()) else {
            continue;
        };
        let hull = f32::from(action.facing) * TAU / 8.0;
        let want = wanted_bearing(formation, member, damage, hull);
        let jammed = damage.is_some_and(|d| d.lost.has(VehiclePart::Turret));
        let edge = hull_sprite.custom_size.map_or(1.0, |s| s.x);
        let sprite = |bearing: f32| Sprite {
            image: sheet.image.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: sheet.layout.clone(),
                index: aim_cell(bearing, turret.aims),
            }),
            color: hull_sprite.color,
            custom_size: hull_sprite.custom_size,
            ..default()
        };
        let own = children.and_then(|c| c.iter().find(|child| turrets.contains(*child)));
        if let Some((mut state, mut at, mut drawn)) = own.and_then(|child| turrets.get_mut(child).ok()) {
            state.bearing = if jammed { hull } else { turn_toward(state.bearing, want, step) };
            at.translation = pivot_offset(turret, hull, edge);
            *drawn = sprite(state.bearing);
        } else {
            // A body that comes into view in mid-fight already points at its enemy.
            commands.entity(body).with_child((
                MemberTurret { bearing: want.rem_euclid(TAU) },
                Transform::from_translation(pivot_offset(turret, hull, edge)),
                sprite(want),
                Name::new("formation_member_turret"),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{OverwatchRole, UnitKind};
    use crate::presentation::vehicle_atlas::{VehicleFamilyAtlas, VehicleLightingKey, VehicleSheetHandles};
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn turrets_turn_the_short_way_and_stop_on_target() {
        let deg = |d: f32| d.to_radians();
        assert!((turn_toward(deg(350.0), deg(20.0), deg(10.0)) - 0.0).abs() < 1e-3
            || (turn_toward(deg(350.0), deg(20.0), deg(10.0)) - TAU).abs() < 1e-3);
        assert!((turn_toward(deg(20.0), deg(350.0), deg(10.0)) - deg(10.0)).abs() < 1e-3);
        assert!((turn_toward(deg(88.0), deg(90.0), deg(10.0)) - deg(90.0)).abs() < 1e-3);
        assert_eq!(turn_toward(1.0, 2.0, 0.0), 1.0, "pause holds the turret");
    }

    /// Sheet order: up, then clockwise in even steps, like the hull cells.
    #[test]
    fn aim_cells_run_clockwise_from_up() {
        for (d, cell) in [((0.0, 1.0), 0), ((1.0, 1.0), 2), ((1.0, 0.0), 4), ((0.0, -1.0), 8), ((-1.0, 0.0), 12)] {
            assert_eq!(aim_cell(bearing_of(Vec2::from(d)).unwrap(), 16), cell, "{d:?}");
        }
        assert_eq!(aim_cell(TAU - 0.01, 16), 0);
    }

    fn world(aim: Option<IVec2>, own_turret: bool) -> (World, Entity, Entity) {
        let handles = || VehicleSheetHandles { image: Handle::default(), layout: Handle::default() };
        let turret = VehicleTurretAtlas {
            aims: 16,
            forward: 0.1,
            sheets: [(VehicleLightingKey::Midday, handles())].into(),
        };
        let mut atlas = VehicleAtlasCatalog { ready: true, ..default() };
        atlas.by_id.insert("mbt_01".into(), VehicleFamilyAtlas {
            id: "mbt_01".into(),
            kind: String::new(),
            facings: 8,
            own_art: true,
            sheets: Default::default(),
            turret: own_turret.then_some(turret),
        });
        let mut world = World::new();
        world.insert_resource(atlas);
        world.insert_resource(VehicleRoleTable::default());
        world.insert_resource(CombatClock::default());
        let mut f = Formation::new(0, UnitKind::Armor, IVec2::ZERO);
        f.aim = aim;
        let formation = world.spawn(f).id();
        let member = world.spawn(FormationMember {
            formation,
            slot_id: 0,
            slot_offset: IVec2::ZERO,
            tile: IVec2::ZERO,
            overwatch: OverwatchRole::Cover,
        }).id();
        // The hull faces right (cell 2).
        let body = world.spawn((
            FormationMemberPresentation { member, formation },
            VisualActionState { facing: 2, ..default() },
            Transform::default(),
            Sprite { custom_size: Some(Vec2::splat(0.8)), color: Color::srgb(0.2, 0.4, 0.6), ..default() },
        )).id();
        (world, formation, body)
    }

    fn turret(world: &mut World) -> Option<(f32, usize, Vec3, Color)> {
        let mut q = world.query::<(&MemberTurret, &Transform, &Sprite)>();
        let mut rows = q.iter(world);
        let row = rows.next().map(|(m, t, s)| {
            (m.bearing.to_degrees(), s.texture_atlas.as_ref().unwrap().index, t.translation, s.color)
        });
        assert!(rows.next().is_none(), "one turret per body");
        row
    }

    #[test]
    fn a_turret_follows_the_enemy_then_returns_to_the_front() {
        let (mut world, formation, body) = world(None, true);
        let tick = |world: &mut World, dt: f32| {
            world.resource_mut::<CombatClock>().dt_s = dt;
            world.run_system_once(turn_member_turrets).unwrap();
        };
        tick(&mut world, 0.0);
        let (bearing, cell, at, color) = turret(&mut world).expect("turret");
        assert!((bearing - 90.0).abs() < 1e-2 && cell == 4, "starts ahead: {bearing}");
        assert!((at - Vec3::new(0.08, 0.0, 0.01)).length() < 1e-4, "{at}");
        assert_eq!(color, Color::srgb(0.2, 0.4, 0.6));

        // An enemy behind: the turret swings at 40 degrees a second and the hull stays put.
        world.get_mut::<Formation>(formation).unwrap().aim = Some(IVec2::new(-5, -5));
        tick(&mut world, 0.0);
        assert!((turret(&mut world).unwrap().0 - 90.0).abs() < 1e-2, "paused");
        tick(&mut world, 1.0);
        assert!((turret(&mut world).unwrap().0 - 130.0).abs() < 1e-2);
        for _ in 0..5 {
            tick(&mut world, 1.0);
        }
        let (bearing, cell, ..) = turret(&mut world).unwrap();
        assert!((bearing - 225.0).abs() < 1e-2 && cell == 10, "{bearing}");
        assert_eq!(world.get::<VisualActionState>(body).unwrap().facing, 2);

        world.get_mut::<Formation>(formation).unwrap().aim = None;
        for _ in 0..5 {
            tick(&mut world, 1.0);
        }
        assert!((turret(&mut world).unwrap().0 - 90.0).abs() < 1e-2, "back to the front");

        world.despawn(body);
        assert!(turret(&mut world).is_none(), "gone with its body");
    }

    #[test]
    fn a_body_seen_in_mid_fight_already_points_at_its_enemy() {
        let (mut world, ..) = world(Some(IVec2::new(0, 9)), true);
        world.run_system_once(turn_member_turrets).unwrap();
        assert_eq!(turret(&mut world).unwrap().1, 0);
    }

    #[test]
    fn one_piece_sheets_get_no_turret() {
        let (mut world, ..) = world(Some(IVec2::new(0, 9)), false);
        world.run_system_once(turn_member_turrets).unwrap();
        assert!(turret(&mut world).is_none());
    }
}
