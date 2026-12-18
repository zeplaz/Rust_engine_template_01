//! StrikePackageBook + intent queue (sole writer: fire-control step).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::types::{
    DistributionMode, DomainParams, ExecutionMode, FireDomain, PackageStatus, StrikePackage,
    TargetEntry,
};

#[derive(Resource, Debug, Clone, Default, Serialize, Deserialize)]
pub struct StrikePackageBook {
    pub packages: Vec<StrikePackage>,
    pub next_package_seq: u64,
    pub next_target_seq: u64,
    pub selected_package_id: Option<String>,
}

impl StrikePackageBook {
    pub fn allocate_package_id(&mut self) -> String {
        self.next_package_seq = self.next_package_seq.saturating_add(1);
        format!("SP-{:04}", self.next_package_seq)
    }

    pub fn allocate_target_id(&mut self) -> String {
        self.next_target_seq = self.next_target_seq.saturating_add(1);
        format!("T-{:02}", self.next_target_seq)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut StrikePackage> {
        self.packages.iter_mut().find(|p| p.package_id == id)
    }

    pub fn get(&self, id: &str) -> Option<&StrikePackage> {
        self.packages.iter().find(|p| p.package_id == id)
    }

    pub fn insert(&mut self, package: StrikePackage) {
        self.selected_package_id = Some(package.package_id.clone());
        self.packages.push(package);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum StrikePackageIntent {
    Create {
        name: String,
        domain: FireDomain,
    },
    Rename {
        package_id: String,
        name: String,
    },
    SetDistribution {
        package_id: String,
        mode: DistributionMode,
    },
    SetExecution {
        package_id: String,
        mode: ExecutionMode,
    },
    AssignAsset {
        package_id: String,
        asset: u64,
        assigned: bool,
    },
    AddTarget {
        package_id: String,
        position: [f32; 2],
        area_radius: f32,
    },
    /// `AddTarget` snapped onto one equipment unit (position is the unit rect centre).
    AddTargetAimed {
        package_id: String,
        position: [f32; 2],
        aim: super::types::AimedUnit,
    },
    /// Set or clear (`None`) the equipment unit aim on an existing, unlocked row.
    SetTargetAim {
        package_id: String,
        target_id: String,
        aim: Option<super::types::AimedUnit>,
    },
    UpdateTarget {
        package_id: String,
        target_id: String,
        volley_size: Option<u32>,
        continuous: Option<bool>,
        area_radius: Option<f32>,
    },
    RemoveTarget {
        package_id: String,
        target_id: String,
    },
    ReorderTarget {
        package_id: String,
        target_id: String,
        new_index: u32,
    },
    Select {
        package_id: Option<String>,
    },
    Stage {
        package_id: String,
    },
    Execute {
        package_id: String,
    },
    Pause {
        package_id: String,
    },
    Resume {
        package_id: String,
    },
    Abort {
        package_id: String,
    },
    CloneCompleted {
        package_id: String,
    },
    Delete {
        package_id: String,
    },
    /// Player force-fire despite weather hold (consequences apply while enabled).
    OverrideWeatherHold {
        package_id: String,
        enabled: bool,
    },
    /// Set warhead id on a missile target row (scenario / panel munition pick).
    SetTargetWarhead {
        package_id: String,
        target_id: String,
        warhead_id: String,
    },
}

#[derive(Resource, Debug, Default)]
pub struct StrikePackageIntentQueue {
    pub intents: Vec<StrikePackageIntent>,
}

impl StrikePackageIntentQueue {
    pub fn push(&mut self, intent: StrikePackageIntent) {
        self.intents.push(intent);
    }
}

/// Apply UI/AI intents into the book. Does not mutate mid-flight ECS task state machines.
pub fn apply_strike_package_intents(book: &mut StrikePackageBook, queue: &mut StrikePackageIntentQueue) {
    let intents = std::mem::take(&mut queue.intents);
    for intent in intents {
        apply_one(book, intent);
    }
}

fn apply_one(book: &mut StrikePackageBook, intent: StrikePackageIntent) {
    match intent {
        StrikePackageIntent::Create { name, domain } => {
            let id = book.allocate_package_id();
            book.insert(StrikePackage::new_draft(id, name, domain));
        }
        StrikePackageIntent::Rename { package_id, name } => {
            if let Some(p) = book.get_mut(&package_id) {
                if matches!(p.status, PackageStatus::Draft | PackageStatus::Paused) {
                    p.name = name;
                }
            }
        }
        StrikePackageIntent::SetDistribution { package_id, mode } => {
            if let Some(p) = book.get_mut(&package_id) {
                if !matches!(
                    p.status,
                    PackageStatus::Completed | PackageStatus::Aborted | PackageStatus::Active
                ) {
                    p.distribution_mode = mode;
                }
            }
        }
        StrikePackageIntent::SetExecution { package_id, mode } => {
            if let Some(p) = book.get_mut(&package_id) {
                if matches!(p.status, PackageStatus::Draft | PackageStatus::Pending) {
                    p.execution_mode = mode;
                }
            }
        }
        StrikePackageIntent::AssignAsset {
            package_id,
            asset,
            assigned,
        } => {
            if let Some(p) = book.get_mut(&package_id) {
                if matches!(
                    p.status,
                    PackageStatus::Draft | PackageStatus::Pending | PackageStatus::Queued
                ) {
                    if assigned {
                        if !p.assigned_assets.contains(&asset) {
                            p.assigned_assets.push(asset);
                        }
                    } else {
                        p.assigned_assets.retain(|a| *a != asset);
                    }
                }
            }
        }
        StrikePackageIntent::AddTarget {
            package_id,
            position,
            area_radius,
        } => {
            let allowed = book.get(&package_id).is_some_and(|p| {
                matches!(
                    p.status,
                    PackageStatus::Draft | PackageStatus::Pending | PackageStatus::Paused
                )
            });
            if !allowed {
                return;
            }
            let tid = book.allocate_target_id();
            if let Some(p) = book.get_mut(&package_id) {
                let domain = p.domain_type;
                let index = (p.targets.len() as u32).saturating_add(1);
                let mut entry = TargetEntry::new_coordinate(
                    tid,
                    index,
                    bevy::math::Vec2::new(position[0], position[1]),
                    domain,
                );
                if area_radius > 0.0 {
                    entry.area_radius = area_radius;
                    entry.target_mode = super::types::TargetMode::Zone;
                }
                p.targets.push(entry);
            }
        }
        StrikePackageIntent::AddTargetAimed {
            package_id,
            position,
            aim,
        } => {
            let before = book.get(&package_id).map_or(0, |p| p.targets.len());
            apply_one(
                book,
                StrikePackageIntent::AddTarget {
                    package_id: package_id.clone(),
                    position,
                    area_radius: 0.0,
                },
            );
            if let Some(p) = book.get_mut(&package_id) {
                if p.targets.len() > before {
                    if let Some(t) = p.targets.last_mut() {
                        t.target_instance = Some(aim);
                    }
                }
            }
        }
        StrikePackageIntent::SetTargetAim {
            package_id,
            target_id,
            aim,
        } => {
            if let Some(p) = book.get_mut(&package_id) {
                if let Some(t) = p.targets.iter_mut().find(|t| t.target_id == target_id) {
                    if !t.row_status.is_locked() {
                        t.target_instance = aim;
                    }
                }
            }
        }
        StrikePackageIntent::UpdateTarget {
            package_id,
            target_id,
            volley_size,
            continuous,
            area_radius,
        } => {
            if let Some(p) = book.get_mut(&package_id) {
                if let Some(t) = p.targets.iter_mut().find(|t| t.target_id == target_id) {
                    if t.row_status.is_locked() {
                        return;
                    }
                    if let Some(v) = volley_size {
                        t.volley_size = v.max(1);
                    }
                    if let Some(c) = continuous {
                        t.continuous = c;
                    }
                    if let Some(r) = area_radius {
                        t.area_radius = r.max(0.0);
                    }
                }
            }
        }
        StrikePackageIntent::RemoveTarget {
            package_id,
            target_id,
        } => {
            if let Some(p) = book.get_mut(&package_id) {
                p.targets.retain(|t| {
                    !(t.target_id == target_id && !t.row_status.is_locked())
                });
                for (i, t) in p.targets.iter_mut().enumerate() {
                    t.priority_index = (i as u32).saturating_add(1);
                }
            }
        }
        StrikePackageIntent::ReorderTarget {
            package_id,
            target_id,
            new_index,
        } => {
            if let Some(p) = book.get_mut(&package_id) {
                if let Some(from) = p.targets.iter().position(|t| t.target_id == target_id) {
                    if p.targets[from].row_status.is_locked() {
                        return;
                    }
                    let entry = p.targets.remove(from);
                    let to = (new_index as usize).min(p.targets.len());
                    p.targets.insert(to, entry);
                    for (i, t) in p.targets.iter_mut().enumerate() {
                        t.priority_index = (i as u32).saturating_add(1);
                    }
                }
            }
        }
        StrikePackageIntent::Select { package_id } => {
            book.selected_package_id = package_id;
        }
        StrikePackageIntent::Stage { package_id } => {
            if let Some(p) = book.get_mut(&package_id) {
                if matches!(p.status, PackageStatus::Draft) && !p.targets.is_empty() {
                    p.status = PackageStatus::Pending;
                }
            }
        }
        StrikePackageIntent::Execute { package_id } => {
            if let Some(p) = book.get_mut(&package_id) {
                if matches!(
                    p.status,
                    PackageStatus::Draft | PackageStatus::Pending | PackageStatus::Queued
                ) && !p.targets.is_empty()
                    && !p.assigned_assets.is_empty()
                {
                    p.status = PackageStatus::Active;
                }
            }
        }
        StrikePackageIntent::Pause { package_id } => {
            if let Some(p) = book.get_mut(&package_id) {
                if matches!(p.status, PackageStatus::Active | PackageStatus::Pending) {
                    p.status = PackageStatus::Paused;
                }
            }
        }
        StrikePackageIntent::Resume { package_id } => {
            if let Some(p) = book.get_mut(&package_id) {
                if matches!(p.status, PackageStatus::Paused) {
                    p.status = PackageStatus::Active;
                }
            }
        }
        StrikePackageIntent::Abort { package_id } => {
            if let Some(p) = book.get_mut(&package_id) {
                if !matches!(p.status, PackageStatus::Completed | PackageStatus::Aborted) {
                    p.status = PackageStatus::Aborted;
                    for t in &mut p.targets {
                        if matches!(t.row_status, super::types::RowStatus::Engaging) {
                            t.row_status = super::types::RowStatus::Done;
                        }
                    }
                }
            }
        }
        StrikePackageIntent::CloneCompleted { package_id } => {
            let Some(src) = book.get(&package_id).cloned() else {
                return;
            };
            if !matches!(
                src.status,
                PackageStatus::Completed | PackageStatus::Aborted
            ) {
                return;
            }
            let id = book.allocate_package_id();
            book.insert(src.clone_as_draft(id));
        }
        StrikePackageIntent::Delete { package_id } => {
            book.packages.retain(|p| {
                !(p.package_id == package_id
                    && matches!(
                        p.status,
                        PackageStatus::Draft
                            | PackageStatus::Completed
                            | PackageStatus::Aborted
                    ))
            });
            if book.selected_package_id.as_deref() == Some(package_id.as_str()) {
                book.selected_package_id = book.packages.first().map(|p| p.package_id.clone());
            }
        }
        StrikePackageIntent::OverrideWeatherHold {
            package_id,
            enabled,
        } => {
            if let Some(p) = book.get_mut(&package_id) {
                if matches!(
                    p.status,
                    PackageStatus::Active
                        | PackageStatus::Pending
                        | PackageStatus::Queued
                        | PackageStatus::Paused
                ) {
                    p.weather_override = enabled;
                }
            }
        }
        StrikePackageIntent::SetTargetWarhead {
            package_id,
            target_id,
            warhead_id,
        } => {
            if let Some(p) = book.get_mut(&package_id) {
                if let Some(t) = p.targets.iter_mut().find(|t| t.target_id == target_id) {
                    if t.row_status.is_locked() {
                        return;
                    }
                    if let DomainParams::Missile {
                        warhead_id: slot, ..
                    } = &mut t.domain_params
                    {
                        *slot = warhead_id;
                    }
                }
            }
        }
    }
}

pub fn apply_strike_package_intents_system(
    mut book: ResMut<StrikePackageBook>,
    mut queue: ResMut<StrikePackageIntentQueue>,
) {
    apply_strike_package_intents(&mut book, &mut queue);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::fire_mission::types::FireDomain;

    #[test]
    fn create_stage_execute_lifecycle() {
        let mut book = StrikePackageBook::default();
        let mut q = StrikePackageIntentQueue::default();
        q.push(StrikePackageIntent::Create {
            name: "Alpha".into(),
            domain: FireDomain::Missile,
        });
        apply_strike_package_intents(&mut book, &mut q);
        let id = book.packages[0].package_id.clone();
        q.push(StrikePackageIntent::AddTarget {
            package_id: id.clone(),
            position: [100.0, 200.0],
            area_radius: 0.0,
        });
        q.push(StrikePackageIntent::AssignAsset {
            package_id: id.clone(),
            asset: 1,
            assigned: true,
        });
        q.push(StrikePackageIntent::Stage {
            package_id: id.clone(),
        });
        apply_strike_package_intents(&mut book, &mut q);
        assert_eq!(book.packages[0].status, PackageStatus::Pending);
        q.push(StrikePackageIntent::Execute {
            package_id: id.clone(),
        });
        apply_strike_package_intents(&mut book, &mut q);
        assert_eq!(book.packages[0].status, PackageStatus::Active);
    }

    #[test]
    fn engaging_row_rejects_remove() {
        let mut book = StrikePackageBook::default();
        let mut p = StrikePackage::new_draft("SP-1", "t", FireDomain::Artillery);
        let mut t = TargetEntry::new_coordinate("T-01", 1, bevy::math::Vec2::ZERO, FireDomain::Artillery);
        t.row_status = super::super::types::RowStatus::Engaging;
        p.targets.push(t);
        book.insert(p);
        let mut q = StrikePackageIntentQueue::default();
        q.push(StrikePackageIntent::RemoveTarget {
            package_id: "SP-1".into(),
            target_id: "T-01".into(),
        });
        apply_strike_package_intents(&mut book, &mut q);
        assert_eq!(book.packages[0].targets.len(), 1);
    }
}
