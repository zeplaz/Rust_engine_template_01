//! Finite magazine losses. Combat owns the rounds; a loss takes what is actually left, once.

use std::collections::BTreeSet;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::air_defense::SiteMagazine;
use super::fire_mission::capable::{ArtilleryMagazine, FireCapable};
use super::missile_supply::MissilePackage;
use crate::construction::{blast_radius_falloff, BlastCraterBook};
use crate::economy::resource_flow::{CompartmentId, IncidentId, ReleaseReceipt};
use crate::strategic::ConstructionSite;

/// Abstract blast damage that empties an exposed magazine.
pub const MAGAZINE_BLAST_KILL: f32 = 25.0;

/// Site magazine owner. Visual mounts and inbound resupply are not counted.
pub fn lose_site_magazine(magazine: &mut SiteMagazine, already: bool, owner: u64) -> ReleaseReceipt {
    let before = magazine.rounds;
    let taken = if already || before == 0 { 0 } else { magazine.take(before) };
    magazine_receipt(owner, before, taken, magazine.rounds)
}

/// Artillery magazine owner. Each shell kind is spent through [`ArtilleryMagazine::take_shell`].
pub fn lose_artillery_magazine(magazine: &mut ArtilleryMagazine, already: bool, owner: u64) -> ReleaseReceipt {
    let before = magazine.total();
    let mut taken = 0;
    if !already {
        while magazine.take_shell("HE") {
            taken += 1;
        }
        while magazine.take_shell("SMOKE") {
            taken += 1;
        }
        while magazine.take_shell("DPICM") {
            taken += 1;
        }
    }
    magazine_receipt(owner, before, taken, magazine.total())
}

fn magazine_receipt(owner: u64, requested: u32, accepted: u32, remaining: u32) -> ReleaseReceipt {
    ReleaseReceipt {
        incident: IncidentId { owner, instance_generation: 1, sequence: 1 },
        compartment: CompartmentId("magazine".into()),
        requested: requested as f32,
        accepted: accepted as f32,
        physical_after: remaining as f32,
        compartment_after: remaining as f32,
    }
}

#[derive(Resource, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct MagazineLossBook {
    pub spent: BTreeSet<String>,
    pub receipts: Vec<ReleaseReceipt>,
}

/// A spent magazine stays inert until its owner holds rounds again.
fn spent_blocks(book: &mut MagazineLossBook, key: &str, remaining: u32) -> bool {
    if !book.spent.contains(key) {
        return false;
    }
    if remaining > 0 {
        book.spent.remove(key);
        false
    } else {
        true
    }
}

fn site_key(site: Option<&ConstructionSite>, capable: Option<&FireCapable>, entity: Entity) -> String {
    if let Some(site) = site {
        format!("site:{}", site.site_id)
    } else if let Some(capable) = capable {
        format!("callsign:{}", capable.callsign)
    } else {
        format!("entity:{}", entity.to_bits())
    }
}

/// Blast near a magazine consumes its remaining rounds once.
pub fn apply_magazine_blast_losses_system(
    craters: Option<Res<BlastCraterBook>>,
    mut book: ResMut<MagazineLossBook>,
    mut sites: Query<(
        Entity,
        &Transform,
        &mut SiteMagazine,
        Option<&ConstructionSite>,
        Option<&mut MissilePackage>,
    )>,
    mut tubes: Query<(
        Entity,
        &Transform,
        &mut ArtilleryMagazine,
        Option<&FireCapable>,
        Option<&ConstructionSite>,
    )>,
    mut cursor: Local<u64>,
) {
    let Some(craters) = craters else { return };
    let from = *cursor;
    for &(seq, centre_m, radius_m, damage) in craters.recent.iter().filter(|(seq, ..)| *seq > from) {
        *cursor = (*cursor).max(seq);
        for (entity, transform, mut magazine, site, mut package) in &mut sites {
            let at = transform.translation.xz();
            if damage * blast_radius_falloff(at.distance(centre_m), radius_m) < MAGAZINE_BLAST_KILL {
                continue;
            }
            let key = site_key(site, None, entity);
            let owner = site.map(|site| site.site_id).unwrap_or(entity.to_bits());
            let already = spent_blocks(&mut book, &key, magazine.rounds);
            let receipt = lose_site_magazine(&mut magazine, already, owner);
            if receipt.accepted > 0.0 {
                if let Some(package) = package.as_mut() {
                    let _ = package.take(magazine.kind.missile_class(), receipt.accepted as u32);
                }
                book.spent.insert(key);
                book.receipts.push(receipt);
            }
        }
        for (entity, transform, mut magazine, capable, site) in &mut tubes {
            let at = transform.translation.xz();
            if damage * blast_radius_falloff(at.distance(centre_m), radius_m) < MAGAZINE_BLAST_KILL {
                continue;
            }
            let key = site_key(site, capable, entity);
            let owner = site.map(|site| site.site_id).unwrap_or(entity.to_bits());
            let already = spent_blocks(&mut book, &key, magazine.total());
            let receipt = lose_artillery_magazine(&mut magazine, already, owner);
            if receipt.accepted > 0.0 {
                book.spent.insert(key);
                book.receipts.push(receipt);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::ballistics::InterceptorKind;
    use crate::combat::capability_toe::MissileClass;

    #[test]
    fn depleted_partial_repeated_and_already_fired_magazine_losses() {
        let mut empty = SiteMagazine { kind: InterceptorKind::SamShort, rounds: 0 };
        assert_eq!(lose_site_magazine(&mut empty, false, 1).accepted, 0.0);

        let mut partial = SiteMagazine { kind: InterceptorKind::SamShort, rounds: 3 };
        let first = lose_site_magazine(&mut partial, false, 2);
        assert_eq!((first.accepted, first.physical_after, partial.rounds), (3.0, 0.0, 0));
        let again = lose_site_magazine(&mut partial, true, 2);
        assert_eq!(again.accepted, 0.0);

        let mut fired = SiteMagazine { kind: InterceptorKind::SamShort, rounds: 4 };
        assert_eq!(fired.take(1), 1);
        let rest = lose_site_magazine(&mut fired, false, 3);
        assert_eq!((rest.requested, rest.accepted, fired.rounds), (3.0, 3.0, 0));

        let mut tube = ArtilleryMagazine { he: 2, smoke: 1, dpicm: 0 };
        let lost = lose_artillery_magazine(&mut tube, false, 4);
        assert_eq!((lost.accepted, tube.total()), (3.0, 0));
        assert_eq!(lose_artillery_magazine(&mut tube, true, 4).accepted, 0.0);

        let saved = ron::to_string(&tube).unwrap();
        let mut restored: ArtilleryMagazine = ron::from_str(&saved).unwrap();
        assert_eq!(lose_artillery_magazine(&mut restored, false, 4).accepted, 0.0);

        let mut package = MissilePackage::with_count(MissileClass::SamShort, 3);
        assert_eq!(package.take(MissileClass::SamShort, 3), 3);
        assert_eq!(package.count(MissileClass::SamShort), 0);

        let mut empty_owner = SiteMagazine { kind: InterceptorKind::SamShort, rounds: 0 };
        let inbound = MissilePackage::with_count(MissileClass::SamShort, 4);
        assert_eq!(lose_site_magazine(&mut empty_owner, false, 5).accepted, 0.0);
        assert_eq!(inbound.count(MissileClass::SamShort), 4);
        assert_eq!(empty_owner.rounds, 0);
    }

    #[test]
    fn resupply_permits_a_new_magazine_loss() {
        let mut book = MagazineLossBook::default();
        let key = "site:7".to_string();
        let mut magazine = SiteMagazine { kind: InterceptorKind::SamShort, rounds: 4 };
        let remaining = magazine.rounds;
        let first = lose_site_magazine(&mut magazine, spent_blocks(&mut book, &key, remaining), 7);
        assert_eq!(first.accepted, 4.0);
        book.spent.insert(key.clone());
        let remaining = magazine.rounds;
        assert_eq!(
            lose_site_magazine(&mut magazine, spent_blocks(&mut book, &key, remaining), 7).accepted,
            0.0
        );
        magazine.rounds = 3;
        let remaining = magazine.rounds;
        let again = lose_site_magazine(&mut magazine, spent_blocks(&mut book, &key, remaining), 7);
        assert_eq!((again.accepted, magazine.rounds), (3.0, 0));
        assert!(!book.spent.contains(&key));
    }
}
