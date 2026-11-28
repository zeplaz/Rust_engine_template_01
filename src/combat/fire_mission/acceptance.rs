//! Phase 6 acceptance: all domains + mid-mission RON resume (headless).

#[cfg(test)]
mod tests {
    use crate::combat::fire_mission::book::{
        apply_strike_package_intents, StrikePackageBook, StrikePackageIntent,
        StrikePackageIntentQueue,
    };
    use crate::combat::fire_mission::persistence::{
        read_strike_package_overlay, write_strike_package_overlay,
    };
    use crate::combat::fire_mission::types::{FireDomain, PackageStatus, RowStatus};
    use crate::combat::warheads::{apply_cep_offset, StrikeOrder, StrikeOrderQueue, WarheadCatalog};
    use bevy::math::Vec2;

    #[test]
    fn all_domains_create_and_stage() {
        let mut book = StrikePackageBook::default();
        let mut q = StrikePackageIntentQueue::default();
        for (name, domain) in [
            ("Arty", FireDomain::Artillery),
            ("Msle", FireDomain::Missile),
            ("Drone", FireDomain::Drone),
            ("Air", FireDomain::Air),
        ] {
            q.push(StrikePackageIntent::Create {
                name: name.into(),
                domain,
            });
        }
        apply_strike_package_intents(&mut book, &mut q);
        assert_eq!(book.packages.len(), 4);
        for p in book.packages.clone() {
            q.push(StrikePackageIntent::AddTarget {
                package_id: p.package_id.clone(),
                position: [1_000.0, 2_000.0],
                area_radius: if p.domain_type == FireDomain::Drone {
                    120.0
                } else {
                    0.0
                },
            });
            q.push(StrikePackageIntent::AssignAsset {
                package_id: p.package_id.clone(),
                asset: 99,
                assigned: true,
            });
            q.push(StrikePackageIntent::Stage {
                package_id: p.package_id.clone(),
            });
        }
        apply_strike_package_intents(&mut book, &mut q);
        assert!(book
            .packages
            .iter()
            .all(|p| matches!(p.status, PackageStatus::Pending)));
    }

    #[test]
    fn mid_mission_ron_resume_keeps_engaging_row() {
        let mut book = StrikePackageBook::default();
        let mut q = StrikePackageIntentQueue::default();
        q.push(StrikePackageIntent::Create {
            name: "Resume".into(),
            domain: FireDomain::Missile,
        });
        apply_strike_package_intents(&mut book, &mut q);
        let id = book.packages[0].package_id.clone();
        q.push(StrikePackageIntent::AddTarget {
            package_id: id.clone(),
            position: [500.0, 500.0],
            area_radius: 0.0,
        });
        q.push(StrikePackageIntent::AssignAsset {
            package_id: id.clone(),
            asset: 7,
            assigned: true,
        });
        q.push(StrikePackageIntent::Execute {
            package_id: id.clone(),
        });
        apply_strike_package_intents(&mut book, &mut q);
        book.packages[0].status = PackageStatus::Active;
        book.packages[0].targets[0].row_status = RowStatus::Engaging;
        book.packages[0].salvo_cursor = 1;

        let dir = std::env::temp_dir().join("strike_pkg_mid_mission");
        let _ = std::fs::remove_dir_all(&dir);
        write_strike_package_overlay(&dir, &book, &[]).expect("write");
        let loaded = read_strike_package_overlay(&dir).expect("read");
        assert_eq!(loaded.book.packages[0].status, PackageStatus::Active);
        assert_eq!(
            loaded.book.packages[0].targets[0].row_status,
            RowStatus::Engaging
        );
        assert_eq!(loaded.book.packages[0].salvo_cursor, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shared_strike_order_path_applies_cep() {
        let catalog = WarheadCatalog::default();
        let mut q = StrikeOrderQueue::default();
        q.enqueue(StrikeOrder {
            origin_xz_m: Vec2::ZERO,
            target_xz_m: Vec2::new(1_000.0, 0.0),
            warhead_id: "medium".into(),
        });
        let order = q.pending.pop().unwrap();
        let wh = catalog.get(&order.warhead_id).unwrap();
        let aim = apply_cep_offset(order.target_xz_m, wh.cep_m, 12345);
        assert!(aim.distance(order.target_xz_m) <= wh.cep_m + 1e-3);
        // DamFlood / scenario StrikeOrder still uses the same queue + CEP helper.
        assert_eq!(wh.id, "medium");
    }

    #[test]
    fn storm_hold_override_and_ron_resume() {
        use crate::combat::fire_mission::weather::{
            launch_consequence, package_may_launch, WeatherConsequence,
        };
        use crate::combat::fire_mission::types::StrikePackage;

        for domain in [
            FireDomain::Artillery,
            FireDomain::Missile,
            FireDomain::Drone,
            FireDomain::Air,
        ] {
            let mut p = StrikePackage::new_draft("SP", "storm", domain);
            p.status = PackageStatus::Active;
            p.weather_hold = matches!(
                domain,
                FireDomain::Missile | FireDomain::Drone | FireDomain::Air
            );
            p.weather_severity = 0.9;
            if p.weather_hold {
                assert!(!package_may_launch(&p));
                p.weather_override = true;
                assert!(package_may_launch(&p));
                let c = launch_consequence(&p, p.weather_severity);
                assert!(c.cep_mul > 1.0);
            } else {
                // Artillery degrades without hard hold.
                let c = WeatherConsequence::from_severity(domain, 0.9);
                assert!(c.cep_mul > 1.0);
                assert!(package_may_launch(&p));
            }
        }

        let mut book = StrikePackageBook::default();
        let mut q = StrikePackageIntentQueue::default();
        q.push(StrikePackageIntent::Create {
            name: "StormSave".into(),
            domain: FireDomain::Drone,
        });
        apply_strike_package_intents(&mut book, &mut q);
        book.packages[0].status = PackageStatus::Active;
        book.packages[0].weather_hold = true;
        book.packages[0].weather_override = true;
        book.packages[0].weather_severity = 0.77;
        let dir = std::env::temp_dir().join("strike_pkg_storm_acc");
        let _ = std::fs::remove_dir_all(&dir);
        write_strike_package_overlay(&dir, &book, &[]).expect("write");
        let loaded = read_strike_package_overlay(&dir).expect("read");
        assert!(loaded.book.packages[0].weather_hold);
        assert!(loaded.book.packages[0].weather_override);
        assert!((loaded.book.packages[0].weather_severity - 0.77).abs() < 1e-4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
