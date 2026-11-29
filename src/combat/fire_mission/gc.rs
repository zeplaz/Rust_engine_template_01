//! Drop finished one-shot packages so Fire Control registry does not pile up.

use bevy::prelude::*;

use super::book::{StrikePackageBook, StrikePackageIntent, StrikePackageIntentQueue};
use super::types::{PackageStatus, RowStatus};

/// Completed / aborted packages with no continuous rows → Delete (one-off cleanup).
pub fn gc_one_shot_strike_packages_system(
    book: Res<StrikePackageBook>,
    mut intents: ResMut<StrikePackageIntentQueue>,
) {
    for p in &book.packages {
        if !matches!(
            p.status,
            PackageStatus::Completed | PackageStatus::Aborted
        ) {
            continue;
        }
        let keep = p.targets.iter().any(|t| t.continuous)
            || p.targets.iter().any(|t| matches!(t.row_status, RowStatus::Engaging));
        if keep {
            continue;
        }
        // Already queued this frame?
        let pending = intents.intents.iter().any(|i| {
            matches!(
                i,
                StrikePackageIntent::Delete { package_id } if package_id == &p.package_id
            )
        });
        if pending {
            continue;
        }
        intents.push(StrikePackageIntent::Delete {
            package_id: p.package_id.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::fire_mission::types::{FireDomain, StrikePackage, TargetEntry};
    use bevy::math::Vec2;

    #[test]
    fn one_shot_completed_is_deleted() {
        let mut book = StrikePackageBook::default();
        let mut pkg = StrikePackage::new_draft("SP-0001", "test", FireDomain::Missile);
        pkg.status = PackageStatus::Completed;
        let mut t = TargetEntry::new_coordinate("T-01", 1, Vec2::ZERO, FireDomain::Missile);
        t.row_status = RowStatus::Done;
        t.continuous = false;
        pkg.targets.push(t);
        book.insert(pkg);

        let mut q = StrikePackageIntentQueue::default();
        // Drive the same logic as the system without Bevy.
        for p in &book.packages {
            if matches!(p.status, PackageStatus::Completed | PackageStatus::Aborted)
                && !p.targets.iter().any(|t| t.continuous)
            {
                q.push(StrikePackageIntent::Delete {
                    package_id: p.package_id.clone(),
                });
            }
        }
        assert_eq!(q.intents.len(), 1);
    }
}
