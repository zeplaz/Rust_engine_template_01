//! Attach FireCapable to combat platforms (typed batteries / TELs / hubs / airbases).

use bevy::prelude::*;

use super::capable::{AirbaseSite, ArtilleryMagazine, FireCapable};
use crate::combat::drone_missions::DronePackage;
use crate::combat::formation::{Formation, FormationId};
use crate::combat::missile_supply::MissilePackage;
use crate::strategic::{ConstructionSite, SiteArchetype};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Callsign prefixes of formation platforms. Sites use `BTY-` and `AB-` with their site id.
const FORMATION_CALLSIGNS: [&str; 3] = ["TEL-", "UAV-", "SPG-"];

/// Named by [`FormationId`], so a unit keeps its callsign over a load.
fn formation_callsign(prefix: &str, entity: Entity, id: Option<&FormationId>) -> String {
    format!("{prefix}{}", id.map_or(entity.to_bits() % 10_000, |id| id.0))
}

#[must_use]
pub(super) fn is_formation_callsign(callsign: &str) -> bool {
    FORMATION_CALLSIGNS.iter().any(|p| callsign.starts_with(p))
}

/// Ensure MilitaryBase / Airbase / missile / drone formations carry FireCapable.
pub fn ensure_fire_capable_platforms_system(
    mut commands: Commands,
    sites: Query<
        (Entity, &ConstructionSite, Option<&AirbaseSite>),
        (Without<FireCapable>, With<ConstructionSite>),
    >,
    missile_forms: Query<
        (Entity, Option<&FormationId>, &MissilePackage),
        (
            With<Formation>,
            With<MissilePackage>,
            Without<FireCapable>,
        ),
    >,
    drone_forms: Query<
        (Entity, Option<&FormationId>),
        (With<Formation>, With<DronePackage>, Without<FireCapable>),
    >,
    arty_forms: Query<
        (Entity, &Formation, Option<&FormationId>),
        (
            Without<FireCapable>,
            Without<MissilePackage>,
            Without<DronePackage>,
        ),
    >,
) {
    for (entity, site, airbase) in sites.iter() {
        if airbase.is_some() || site.archetype == SiteArchetype::Airbase {
            commands.entity(entity).insert((
                AirbaseSite,
                FireCapable::airbase(format!("AB-{}", site.site_id)),
            ));
            continue;
        }
        if site.archetype == SiteArchetype::MilitaryBase {
            // Retire MilitaryBase-as-launcher cheat: default to fixed tube battery,
            // not an implicit strategic missile pad.
            commands.entity(entity).insert((
                FireCapable::artillery_fixed(format!("BTY-{}", site.site_id)),
                ArtilleryMagazine {
                    he: 40,
                    smoke: 10,
                    dpicm: 8,
                },
            ));
        }
    }

    for (entity, id, package) in missile_forms.iter() {
        if package.mobile_aa { continue; }
        commands
            .entity(entity)
            .insert(FireCapable::missile_tel(formation_callsign("TEL-", entity, id)));
    }

    for (entity, id) in drone_forms.iter() {
        commands
            .entity(entity)
            .insert(FireCapable::drone_hub(formation_callsign("UAV-", entity, id)));
    }

    for (entity, form, id) in arty_forms.iter() {
        // Only true artillery formations get SPG mobility — not Armor.
        if matches!(form.kind, crate::combat::balance::UnitKind::Artillery) {
            let callsign = formation_callsign("SPG-", entity, id);
            commands.entity(entity).insert((
                FireCapable::artillery_spg(callsign),
                ArtilleryMagazine {
                    he: 24,
                    smoke: 6,
                    dpicm: 4,
                },
            ));
        }
    }
}

/// The tile a platform and its world position last agreed on.
#[derive(Component, Clone, Copy, Debug)]
pub struct FirePlatformStand(IVec2);

/// Keep a formation platform in one place. Formations are tile-authoritative and fire control
/// works in world XZ metres ([`Transform`]): a march moves the position to the new tile, and a
/// fire-control move (to range, shoot-and-scoot) moves the formation, so supply and launches are
/// served where the unit stands.
pub fn ensure_fire_platform_transforms_system(
    mut commands: Commands,
    mut q: Query<
        (Entity, &mut Formation, Option<&mut Transform>, Option<&mut FirePlatformStand>),
        With<FireCapable>,
    >,
) {
    let tm = TILE_METRES_GAMEPLAY;
    let centre = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * tm;
    for (entity, mut form, xf, stand) in &mut q {
        let (Some(mut xf), Some(mut stand)) = (xf, stand) else {
            let c = centre(form.tile);
            commands
                .entity(entity)
                .insert((Transform::from_xyz(c.x, 0.0, c.y), FirePlatformStand(form.tile)));
            continue;
        };
        if form.tile != stand.0 {
            let c = centre(form.tile);
            xf.translation.x = c.x;
            xf.translation.z = c.y;
            stand.0 = form.tile;
            continue;
        }
        let at = (Vec2::new(xf.translation.x, xf.translation.z) / tm).floor().as_ivec2();
        if at != stand.0 {
            form.tile = at;
            form.dug_in = 0.0;
            stand.0 = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::balance::UnitKind;

    #[test]
    fn a_battery_is_served_where_it_stands() {
        let mut app = App::new();
        app.add_systems(Update, ensure_fire_platform_transforms_system);
        let gun = app
            .world_mut()
            .spawn((
                Formation::new(0, UnitKind::Artillery, IVec2::new(10, 10)),
                FireCapable::artillery_spg("SPG-1"),
            ))
            .id();
        app.update();

        // It marches: fire control launches from the new tile.
        app.world_mut().get_mut::<Formation>(gun).expect("formation").tile = IVec2::new(40, 10);
        app.update();
        let xf = app.world().get::<Transform>(gun).expect("position");
        assert_eq!(xf.translation.x, 40.5 * TILE_METRES_GAMEPLAY);

        // It scoots: the formation is there too.
        app.world_mut().get_mut::<Transform>(gun).expect("position").translation.x += 220.0;
        app.update();
        let tile = app.world().get::<Formation>(gun).expect("formation").tile;
        assert_eq!(tile, IVec2::new(54, 10));
    }
}
