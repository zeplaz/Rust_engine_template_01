//! Attach FireCapable to combat platforms (typed batteries / TELs / hubs / airbases).

use bevy::prelude::*;

use super::capable::{AirbaseSite, ArtilleryMagazine, FireCapable};
use crate::combat::drone_missions::DronePackage;
use crate::combat::formation::Formation;
use crate::combat::missile_supply::MissilePackage;
use crate::strategic::{ConstructionSite, SiteArchetype};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Ensure MilitaryBase / Airbase / missile / drone formations carry FireCapable.
pub fn ensure_fire_capable_platforms_system(
    mut commands: Commands,
    sites: Query<
        (Entity, &ConstructionSite, Option<&AirbaseSite>),
        (Without<FireCapable>, With<ConstructionSite>),
    >,
    missile_forms: Query<
        Entity,
        (
            With<Formation>,
            With<MissilePackage>,
            Without<FireCapable>,
        ),
    >,
    drone_forms: Query<
        Entity,
        (With<Formation>, With<DronePackage>, Without<FireCapable>),
    >,
    arty_forms: Query<
        (Entity, &Formation),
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

    for entity in missile_forms.iter() {
        commands
            .entity(entity)
            .insert(FireCapable::missile_tel(format!(
                "TEL-{}",
                entity.to_bits() % 10_000
            )));
    }

    for entity in drone_forms.iter() {
        commands
            .entity(entity)
            .insert(FireCapable::drone_hub(format!(
                "UAV-{}",
                entity.to_bits() % 10_000
            )));
    }

    for (entity, form) in arty_forms.iter() {
        // Only true artillery formations get SPG mobility — not Armor.
        if matches!(form.kind, crate::combat::balance::UnitKind::Artillery) {
            let callsign = format!("SPG-{}", entity.to_bits() % 10_000);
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

/// Formations are tile-authoritative and often lack [`Transform`]. Dispatch / emit require
/// world XZ metres — seed once from `Formation.tile` so Fire Control can see the TEL.
pub fn ensure_fire_platform_transforms_system(
    mut commands: Commands,
    q: Query<(Entity, &Formation), (With<FireCapable>, Without<Transform>)>,
) {
    let tm = TILE_METRES_GAMEPLAY;
    for (entity, form) in q.iter() {
        let x = (form.tile.x as f32 + 0.5) * tm;
        let z = (form.tile.y as f32 + 0.5) * tm;
        commands
            .entity(entity)
            .insert(Transform::from_xyz(x, 0.0, z));
    }
}
