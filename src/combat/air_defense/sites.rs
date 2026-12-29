//! AD-2 / AD-3 — radar + interceptor site components and catalog bootstrap.

use bevy::prelude::*;

use crate::combat::ballistics::InterceptorKind;
use crate::combat::missile_supply::MissilePackage;
use crate::economy::activation::BuildingDefinitionRef;
use crate::strategic::{ConstructionSite, PlannedSite, SiteArchetype, SiteFootprint};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadarKind {
    /// Long-range, coarse tracks (cue only).
    EarlyWarning,
    /// Fire-control (engagement-grade) — carried by interceptor sites.
    FireControl,
}

#[derive(Component, Clone, Debug)]
pub struct RadarSite {
    pub kind: RadarKind,
    pub faction_slot: u8,
    /// Nominal search range (m) at RCS_REF.
    pub range_m: f32,
    pub mast_height_m: f32,
    pub powered: bool,
    pub linked: bool,
    /// Tracking channels (EW soft-cap / FC hard).
    pub channels: u8,
}

impl RadarSite {
    #[must_use]
    pub fn early_warning(faction_slot: u8) -> Self {
        Self {
            kind: RadarKind::EarlyWarning,
            faction_slot,
            range_m: 120_000.0,
            mast_height_m: 40.0,
            powered: true,
            linked: true,
            channels: 16,
        }
    }

    #[must_use]
    pub fn fire_control(faction_slot: u8, kind: InterceptorKind) -> Self {
        let (range_m, mast, ch) = match kind {
            InterceptorKind::SamShort => (25_000.0, 12.0, 4),
            InterceptorKind::SamMedium => (60_000.0, 18.0, 6),
            InterceptorKind::AbmTerminal => (80_000.0, 22.0, 4),
        };
        Self {
            kind: RadarKind::FireControl,
            faction_slot,
            range_m,
            mast_height_m: mast,
            powered: true,
            linked: true,
            channels: ch,
        }
    }
}

#[derive(Component, Clone, Debug)]
pub struct SiteMagazine {
    pub kind: InterceptorKind,
    pub rounds: u32,
}

impl SiteMagazine {
    #[must_use]
    pub fn fresh(kind: InterceptorKind) -> Self {
        Self {
            kind,
            rounds: kind.magazine_default(),
        }
    }

    pub fn take(&mut self, n: u32) -> u32 {
        let got = self.rounds.min(n);
        self.rounds -= got;
        got
    }
}

#[derive(Component, Clone, Debug)]
pub struct InterceptorSite {
    pub kind: InterceptorKind,
    pub faction_slot: u8,
    pub channels_total: u8,
    pub channels_busy: u8,
    pub powered: bool,
    pub linked: bool,
    pub reaction_steps_left: u32,
    /// AD-8 — weapons hold (no new launches while set).
    pub weapons_hold: bool,
    /// Optional priority defended asset (dam / plant entity).
    pub priority_asset: Option<Entity>,
    /// World metres XZ of [`Self::priority_asset`] (stamped on set for scheduler bias).
    pub priority_pos_m: Option<Vec2>,
}

impl InterceptorSite {
    #[must_use]
    pub fn new(kind: InterceptorKind, faction_slot: u8) -> Self {
        Self {
            kind,
            faction_slot,
            channels_total: kind.channels(),
            channels_busy: 0,
            powered: true,
            linked: true,
            reaction_steps_left: 0,
            weapons_hold: false,
            priority_asset: None,
            priority_pos_m: None,
        }
    }

    #[must_use]
    pub fn free_channels(&self) -> u8 {
        self.channels_total.saturating_sub(self.channels_busy)
    }
}

/// UI → combat request queue (AD-8). Sole drain: [`drain_air_defense_site_commands_system`].
#[derive(Clone, Debug)]
pub enum AirDefenseSiteCommand {
    SetWeaponsHold { site: Entity, hold: bool },
    ToggleWeaponsHold { site: Entity },
    SetPriorityAsset { site: Entity, asset: Option<Entity> },
}

#[derive(Resource, Default, Debug)]
pub struct AirDefenseSiteCommandQueue {
    pub pending: Vec<AirDefenseSiteCommand>,
}

impl AirDefenseSiteCommandQueue {
    pub fn enqueue(&mut self, cmd: AirDefenseSiteCommand) {
        self.pending.push(cmd);
    }
}

pub fn drain_air_defense_site_commands_system(
    mut queue: ResMut<AirDefenseSiteCommandQueue>,
    mut sites: Query<&mut InterceptorSite>,
    transforms: Query<&Transform>,
) {
    if queue.pending.is_empty() {
        return;
    }
    let cmds = std::mem::take(&mut queue.pending);
    for cmd in cmds {
        match cmd {
            AirDefenseSiteCommand::SetWeaponsHold { site, hold } => {
                if let Ok(mut s) = sites.get_mut(site) {
                    s.weapons_hold = hold;
                }
            }
            AirDefenseSiteCommand::ToggleWeaponsHold { site } => {
                if let Ok(mut s) = sites.get_mut(site) {
                    s.weapons_hold = !s.weapons_hold;
                }
            }
            AirDefenseSiteCommand::SetPriorityAsset { site, asset } => {
                if let Ok(mut s) = sites.get_mut(site) {
                    s.priority_asset = asset;
                    s.priority_pos_m = asset.and_then(|e| {
                        transforms
                            .get(e)
                            .ok()
                            .map(|t| Vec2::new(t.translation.x, t.translation.z))
                    });
                }
            }
        }
    }
}

fn kind_from_catalog(id: &str) -> Option<(Option<RadarKind>, Option<InterceptorKind>)> {
    match id {
        "radar_early_warning_v1" => Some((Some(RadarKind::EarlyWarning), None)),
        "shorad_site_v1" => Some((Some(RadarKind::FireControl), Some(InterceptorKind::SamShort))),
        "sam_site_medium_v1" => Some((Some(RadarKind::FireControl), Some(InterceptorKind::SamMedium))),
        "abm_site_v1" => Some((Some(RadarKind::FireControl), Some(InterceptorKind::AbmTerminal))),
        _ => None,
    }
}

/// Attach AD site components when catalog buildings become sites.
pub fn ensure_air_defense_sites_system(
    mut commands: Commands,
    losses: Option<Res<crate::combat::magazine_loss::MagazineLossBook>>,
    q: Query<
        (
            Entity,
            &ConstructionSite,
            Option<&BuildingDefinitionRef>,
            Option<&PlannedSite>,
            Option<&SiteFootprint>,
            Option<&Transform>,
            Option<&RadarSite>,
            Option<&InterceptorSite>,
        ),
        With<ConstructionSite>,
    >,
) {
    let tm = TILE_METRES_GAMEPLAY;
    for (entity, site, def, planned, footprint, xf, has_radar, has_ix) in q.iter() {
        let Some(cid) = def.map(|d| d.catalog_id.as_str()).or_else(|| {
            if site.archetype == SiteArchetype::RadarSite {
                Some("radar_early_warning_v1")
            } else {
                None
            }
        }) else {
            continue;
        };
        let Some((radar, ix)) = kind_from_catalog(cid) else {
            continue;
        };
        if has_radar.is_none() {
            match (radar, ix) {
                (Some(RadarKind::EarlyWarning), _) => {
                    commands
                        .entity(entity)
                        .insert(RadarSite::early_warning(0));
                }
                (Some(RadarKind::FireControl), Some(k)) => {
                    commands
                        .entity(entity)
                        .insert(RadarSite::fire_control(0, k));
                }
                _ => {}
            }
        }
        if has_ix.is_none() {
            if let Some(k) = ix {
                let spent = losses.as_ref().is_some_and(|book| book.spent.contains(&format!("site:{}", site.site_id)));
                let mag = if spent {
                    SiteMagazine { kind: k, rounds: 0 }
                } else {
                    SiteMagazine::fresh(k)
                };
                let mut pkg = MissilePackage::default();
                pkg.counts[k.missile_class().index()] = mag.rounds;
                commands
                    .entity(entity)
                    .insert((InterceptorSite::new(k, 0), mag, pkg));
            }
        }
        if xf.is_none() {
            if let Some(origin) = site_origin_m(planned, footprint, tm) {
                commands
                    .entity(entity)
                    .insert(Transform::from_xyz(origin.x, 0.0, origin.y));
            }
        }
    }
}

/// Mirror saved mobile stock before engagement. Never issue rounds here.
pub(super) fn sync_mobile_air_defense(
    mut commands: Commands,
    mut units: Query<(Entity, &crate::combat::Formation, &MissilePackage,
        Option<(&mut Transform, &mut InterceptorSite, &mut SiteMagazine, &mut RadarSite)>)>,
) {
    let kind = InterceptorKind::SamShort;
    for (id, f, package, existing) in &mut units {
        if !package.mobile_aa || f.kind != crate::combat::UnitKind::AirDefense { continue; }
        let pos = (f.tile.as_vec2() + Vec2::splat(0.5)) * TILE_METRES_GAMEPLAY;
        let origin = Vec3::new(pos.x, 0.0, pos.y);
        let rounds = package.count(kind.missile_class());
        let active = f.strength > 0.0;
        if let Some((mut xf, mut site, mut mag, mut radar)) = existing {
            xf.translation = origin;
            mag.rounds = rounds;
            site.powered = active;
            radar.powered = active;
            site.faction_slot = f.faction_slot;
            radar.faction_slot = f.faction_slot;
        } else if active {
            commands.entity(id).insert((
                Transform::from_translation(origin),
                InterceptorSite::new(kind, f.faction_slot),
                SiteMagazine { kind, rounds },
                RadarSite::fire_control(f.faction_slot, kind),
            ));
        }
    }
}

fn site_origin_m(
    planned: Option<&PlannedSite>,
    footprint: Option<&SiteFootprint>,
    tm: f32,
) -> Option<Vec2> {
    if let Some(fp) = footprint {
        if !fp.tiles.is_empty() {
            let mut sx = 0i64;
            let mut sy = 0i64;
            for t in &fp.tiles {
                sx += t.x as i64;
                sy += t.y as i64;
            }
            let n = fp.tiles.len() as f32;
            return Some(Vec2::new(
                (sx as f32 / n + 0.5) * tm,
                (sy as f32 / n + 0.5) * tm,
            ));
        }
    }
    planned.map(|p| {
        Vec2::new(
            (p.origin.x as f32 + 0.5) * tm,
            (p.origin.z as f32 + 0.5) * tm,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magazine_take_and_envelope() {
        let mut m = SiteMagazine::fresh(InterceptorKind::SamMedium);
        assert_eq!(m.rounds, 12);
        assert_eq!(m.take(3), 3);
        assert_eq!(m.rounds, 9);
        assert!(InterceptorKind::SamShort.max_range_m() < InterceptorKind::SamMedium.max_range_m());
    }

    #[test]
    fn catalog_ids_resolve() {
        assert!(kind_from_catalog("radar_early_warning_v1").is_some());
        assert!(kind_from_catalog("sam_site_medium_v1")
            .unwrap()
            .1
            .is_some());
        assert!(kind_from_catalog("factory_light_v1").is_none());
    }
}
