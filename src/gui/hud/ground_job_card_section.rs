//! Way-in section of the site card (MACH-CARD): why trucks cannot reach the site, and how far the
//! ground job that opens a way has come. Reads published state only and has no buttons.

use bevy::prelude::*;

use crate::construction::way_in::ground_jobs::{GroundJobState, GroundJobStatus, GroundJobsFrame};
use crate::construction::way_in::WayInBlocked;
use crate::construction::SiteRepairBook;
use crate::economy::logistics::orders::model::{MachineKind, OwnerId};
use crate::economy::logistics::orders::plugin::{LogisticsOrderSiteId, LogisticsOrdersSnapshotRes};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::widgets::{spawn_section_header, UiKit, FONT_SMALL, GAP};

/// The focused site and what its section says. Sole writer: [`publish_ground_job_card_system`].
#[derive(Resource, Debug, Default, PartialEq)]
pub struct GroundJobCardView(pub Option<(Entity, String)>);

/// The section, for this site.
#[derive(Component)]
pub struct GroundJobCardSection(Entity);

#[derive(Component)]
pub struct GroundJobCardText;

/// "Bulldozer x2, Grader x1": the job's machines that are, or are not yet, at the work place.
fn machine_counts(job: &GroundJobState, at_work: bool) -> String {
    let parts: Vec<String> = MachineKind::ALL
        .into_iter()
        .filter_map(|kind| {
            let n = job.machines.iter().filter(|m| m.kind == kind && m.at_work == at_work).count();
            (n > 0).then(|| format!("{} x{n}", kind.label()))
        })
        .collect();
    parts.join(", ")
}

/// The lines of one ground job.
#[must_use]
pub fn ground_job_lines(job: &GroundJobState) -> String {
    let here = machine_counts(job, true);
    let coming = machine_counts(job, false);
    let mut lines = vec![job.reason.clone(), format!("Progress: {:.0}%", (job.progress_01 * 100.0).floor())];
    match job.status {
        GroundJobStatus::Working { by_hand: false } => lines.push(format!("Working: {here}")),
        GroundJobStatus::Working { by_hand: true } => {
            lines.push("Working: a hand crew, slowly".to_owned());
            if !here.is_empty() {
                lines.push(format!("Standing by, not for this work: {here}"));
            }
        }
        GroundJobStatus::Waiting(_) => {
            if !here.is_empty() {
                lines.push(format!("At the work place: {here}"));
            }
        }
    }
    if !coming.is_empty() {
        lines.push(format!("On the way: {coming}"));
    }
    lines.push(format!("Earth dug: {:.0} m3, filled: {:.0} m3", job.cut_m3, job.fill_m3));
    match job.status {
        GroundJobStatus::Waiting(why) => lines.push(format!("Stopped: {}", why.label())),
        GroundJobStatus::Working { by_hand: true } => lines.push(
            if !coming.is_empty() {
                "Waiting for: the machines on the way"
            } else if job.auto_send {
                "Waiting for: a free machine that can do this work"
            } else {
                "Waiting for: you to send a machine (none is sent by itself to this job)"
            }
            .to_owned(),
        ),
        GroundJobStatus::Working { by_hand: false } => {}
    }
    lines.join("\n")
}

/// Finds the job, or the blocked entry, of the focused site: by its own order site, or for a
/// building under repair by the name of its repair works.
pub fn publish_ground_job_card_system(
    focus: Res<HudLogisticsFocus>,
    sites: Query<&LogisticsOrderSiteId>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    frame: Option<Res<GroundJobsFrame>>,
    blocked: Option<Res<WayInBlocked>>,
    repairs: Option<Res<SiteRepairBook>>,
    mut view: ResMut<GroundJobCardView>,
) {
    let next = focus.tracked_entity.and_then(|e| {
        let site = sites
            .get(e)
            .ok()
            .and_then(|id| snapshot.as_deref()?.0.site(id.0))
            .filter(|s| s.owner == OwnerId::PLAYER);
        let repair = repairs.as_deref().and_then(|b| b.for_site(e)).filter(|r| r.owner == OwnerId::PLAYER);
        let id = site.map(|s| s.id);
        let names = [site.map(|s| s.name.as_str()), repair.map(|r| r.name.as_str())];
        let named = |name: &str| names.iter().flatten().any(|n| *n == name);
        let job = frame.as_deref().and_then(|f| {
            f.jobs.iter().find(|j| j.owner == OwnerId::PLAYER && ((id.is_some() && j.site == id) || named(&j.name)))
        });
        let body = match job {
            Some(job) => ground_job_lines(job),
            None => names.iter().flatten().find_map(|n| blocked.as_deref()?.named(n))?.line(),
        };
        Some((e, body))
    });
    if view.0 != next {
        view.0 = next;
    }
}

/// Spawn / remove / refresh the section inside the site card.
pub fn sync_ground_job_card_section_system(
    mut commands: Commands,
    view: Res<GroundJobCardView>,
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    sections: Query<(Entity, &GroundJobCardSection)>,
    mut texts: Query<&mut Text, With<GroundJobCardText>>,
    palette: Option<Res<crate::gui::style::UiPalette>>,
    mono: Option<Res<crate::gui::style::CmdUiMonoFont>>,
) {
    let mut kept = false;
    for (e, section) in &sections {
        if !kept && view.0.as_ref().is_some_and(|v| v.0 == section.0) {
            kept = true;
        } else {
            commands.entity(e).despawn();
        }
    }
    let Some((site, body)) = &view.0 else { return };
    if kept {
        for mut text in &mut texts {
            if text.0 != *body {
                text.0.clone_from(body);
            }
        }
        return;
    }
    let (Ok(card), Some(palette), Some(mono)) = (card.single(), palette, mono) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    commands.entity(card).with_children(|root| {
        root.spawn((
            GroundJobCardSection(*site),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(GAP),
                margin: UiRect::top(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|sec| {
            spawn_section_header(sec, &kit, "WAY IN");
            sec.spawn((GroundJobCardText, Text::new(body.clone()), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::way_in::ground_jobs::{GroundJobMachine, GroundJobWait};
    use crate::economy::logistics::orders::model::{SiteId, VehicleId};
    use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole, SiteRow};

    fn job(status: GroundJobStatus, machines: &[(MachineKind, bool)]) -> GroundJobState {
        GroundJobState {
            site: Some(SiteId(9)),
            name: "Repair works 1".into(),
            owner: OwnerId::PLAYER,
            land: None,
            reason: "No way in: rubble at 12, 10 · 2 tiles to grade".into(),
            way: vec![[12, 10]],
            stand: [11, 10],
            front: Some([12, 10]),
            next_work: None,
            progress_01: 0.456,
            machines: machines
                .iter()
                .enumerate()
                .map(|(i, &(kind, at_work))| GroundJobMachine { id: VehicleId(i as u32), kind, at_work })
                .collect(),
            auto_send: true,
            status,
            cut_m3: 80.2,
            fill_m3: 40.0,
            spoil_m3: 40.2,
            borrowed_m3: 0.0,
        }
    }

    #[test]
    fn a_job_with_machines_says_who_works_and_how_far() {
        let text = ground_job_lines(&job(
            GroundJobStatus::Working { by_hand: false },
            &[(MachineKind::Dozer, true), (MachineKind::Dozer, true), (MachineKind::Loader, false)],
        ));
        assert!(text.starts_with("No way in: rubble at 12, 10"), "{text}");
        assert!(text.contains("Progress: 45%") && text.contains("Working: Bulldozer x2"), "{text}");
        assert!(text.contains("On the way: Front end loader x1") && text.contains("Earth dug: 80 m3, filled: 40 m3"), "{text}");
        assert!(!text.contains("Waiting for"), "{text}");
    }

    #[test]
    fn a_hand_crew_says_what_it_waits_for() {
        let by_hand = GroundJobStatus::Working { by_hand: true };
        let free = ground_job_lines(&job(by_hand, &[]));
        assert!(free.contains("Working: a hand crew") && free.contains("Waiting for: a free machine"), "{free}");
        let coming = ground_job_lines(&job(by_hand, &[(MachineKind::Dozer, false)]));
        assert!(coming.contains("Waiting for: the machines on the way"), "{coming}");
        let off = ground_job_lines(&GroundJobState { auto_send: false, ..job(by_hand, &[]) });
        assert!(off.contains("Waiting for: you to send a machine"), "{off}");
        let unable = ground_job_lines(&job(by_hand, &[(MachineKind::Grader, true)]));
        assert!(unable.contains("Standing by, not for this work: Grader x1"), "{unable}");
    }

    #[test]
    fn a_stopped_job_says_why() {
        for why in [GroundJobWait::Paused, GroundJobWait::NoGround, GroundJobWait::StillBlocked] {
            let text = ground_job_lines(&job(GroundJobStatus::Waiting(why), &[]));
            assert!(text.ends_with(&format!("Stopped: {}", why.label())), "{text}");
        }
    }

    #[test]
    fn the_focused_site_gets_its_job_and_another_site_none() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let row = |id, name: &str| SiteRow {
            id: SiteId(id),
            name: name.into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Construction,
            world_xz: [0.0; 2],
            tile: [14, 10],
            stock: Vec::new(),
            priority: 8,
        };
        let sites = vec![row(9, "Repair works 1"), row(2, "Repair works 2")];
        world.insert_resource(LogisticsOrdersSnapshotRes(LogisticsOrdersSnapshot { sites, ..Default::default() }));
        world.insert_resource(GroundJobsFrame {
            jobs: vec![job(GroundJobStatus::Working { by_hand: true }, &[])],
            ..Default::default()
        });
        world.init_resource::<GroundJobCardView>();
        let blocked_site = world.spawn(LogisticsOrderSiteId(SiteId(9))).id();
        let other = world.spawn(LogisticsOrderSiteId(SiteId(2))).id();
        let shown = |world: &mut World, e| {
            world.insert_resource(HudLogisticsFocus { tracked_entity: Some(e) });
            world.run_system_once(publish_ground_job_card_system).expect("publish");
            world.resource::<GroundJobCardView>().0.clone()
        };
        assert!(shown(&mut world, blocked_site).is_some_and(|v| v.1.contains("Progress: 45%")));
        assert_eq!(shown(&mut world, other), None);
    }

    #[test]
    fn section_systems_have_disjoint_queries() {
        use crate::gui::style::widgets::test_support::init_ok;
        init_ok(publish_ground_job_card_system);
        init_ok(sync_ground_job_card_section_system);
    }
}
