// DBG-TOUR: temporary. Places a dam through the player's own path and takes pictures. Remove after the look.
use super::*;
use crate::construction::BuildingArchetypeId;
use crate::strategic::{BuildSiteTile, ConstructionSite, SiteConstructionPhase};
use bevy::render::view::screenshot::{save_to_disk, Screenshot};

#[derive(Default)]
struct Tour {
    frame: u32,
    step: u32,
    since: u32,
    at: usize,
    found: Vec<(u32, u32, u8)>,
    forced: bool,
}

/// `x,z,quarter turns; ...` = places to try, from `DAM_TOUR`.
fn places() -> Vec<(u32, u32, u8)> {
    let raw = std::env::var("DAM_TOUR").unwrap_or_default();
    if raw == "find" {
        return Vec::new();
    }
    raw.split(';')
        .filter_map(|p| {
            let v: Vec<u32> = p.split(',').filter_map(|n| n.trim().parse().ok()).collect();
            (v.len() == 3).then(|| (v[0], v[1], v[2] as u8))
        })
        .collect()
}

/// River tiles in a mixed but steady order, each with a dam across it both ways.
fn river_places(world: &World) -> Vec<(u32, u32, u8)> {
    use crate::terrain::generation::water_class::{WaterClass, WorldWaterGrid};
    let Some(grid) = world.get_resource::<WorldWaterGrid>() else { return Vec::new() };
    let Some(net) = world.get_resource::<crate::construction::CorridorNetwork>() else { return Vec::new() };
    let roads: Vec<(u32, u32)> = net
        .segments
        .iter()
        .filter(|s| !s.kind.is_rail())
        .flat_map(|s| s.nodes.iter().map(|n| (n.x, n.z)))
        .collect();
    println!("TOUR {} road nodes", roads.len());
    let w = grid.width;
    let mut river: Vec<u32> = (0..grid.classes.len() as u32)
        .filter(|&i| grid.classes[i as usize] == WaterClass::River)
        .filter(|&i| (i % w).min(i / w).min(w - 1 - i % w).min(grid.height - 1 - i / w) > 24)
        .filter(|&i| roads.iter().any(|r| r.0.abs_diff(i % w).max(r.1.abs_diff(i / w)) <= 14))
        .collect();
    river.sort_by_key(|&i| (u64::from(i) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23));
    river.iter().take(60).flat_map(|&i| [(i % w - 6, i / w, 0), (i % w, i / w - 6, 1)]).collect()
}

fn aim(world: &mut World, x: f32, y: f32, zoom: f32) {
    use crate::render::view_runtime::{ViewProjectionAuthority, ViewRuntimeTrace};
    world.resource_scope(|world, mut trace: Mut<ViewRuntimeTrace>| {
        let mut authority = world.resource_mut::<ViewProjectionAuthority>();
        let mut pose = crate::gui::map_camera_desired_from_view_authority(&authority);
        pose.translation.x = x;
        pose.translation.y = y;
        pose.scale = Vec3::splat(zoom);
        crate::gui::commit_map_camera_pose_to_view_authority(&mut authority, &mut trace, &pose);
    });
}

fn shot(world: &mut World, name: &str) {
    let _ = std::fs::create_dir_all("debug_runs/tour");
    world.spawn(Screenshot::primary_window()).observe(save_to_disk(format!("debug_runs/tour/{name}.png")));
    println!("TOUR shot {name}");
}

fn tour_system(world: &mut World, mut tour: Local<Tour>) {
    tour.frame += 1;
    tour.since += 1;
    if tour.frame == 600 {
        tour.found = river_places(world);
        println!("TOUR {} river places", tour.found.len());
    }
    let mut list = places();
    list.extend(tour.found.iter().copied());
    let Some(&(x, z, turn)) = list.get(tour.at) else {
        if tour.frame > 700 {
            println!("TOUR end: no place left");
            world.write_message(AppExit::Success);
        }
        return;
    };
    let zoom = std::env::var("DAM_TOUR_ZOOM").ok().and_then(|v| v.parse().ok()).unwrap_or(10.0);
    let next = |tour: &mut Tour| {
        tour.step += 1;
        tour.since = 0;
    };
    for key in [KeyCode::PageUp, KeyCode::Enter] {
        world.resource_mut::<ButtonInput<KeyCode>>().release(key);
    }
    if tour.step < 7 && tour.step > 0 {
        let mut ghost = world.resource_mut::<BuildGhostState>();
        ghost.origin = Some(BuildSiteTile { x, z });
        ghost.rotation_quarter_turns = turn;
        ghost.placement_mode = crate::construction::build_state::BuildPlacementMode::Adjust;
        let (cx, cz) = if turn == 0 { (6.0, 0.0) } else { (0.0, 6.0) };
        aim(world, x as f32 + cx, z as f32 + cz, zoom);
    }
    let settled = world.resource::<DamPlanView>().current().cloned();
    match tour.step {
        0 if tour.frame > 600 => {
            let intent = world.resource::<BuildingDefinitionRegistry>().intent_preview("dam_gravity_v1");
            println!("TOUR arm {}", intent.is_some());
            let mut tool = world.resource_mut::<ActiveBuildTool>();
            tool.tool = crate::construction::BuildTool::Building(BuildingArchetypeId::Dam);
            tool.building_intent = intent;
            let context = tool.tool.to_tool_context();
            world.resource_mut::<crate::construction::BuildStripState>().active = context;
            next(&mut tour);
        }
        1 if tour.since > 60 => match settled {
            // A roomy reservoir shows best.
            Some(Ok(plan))
                if plan.flooded.len() < 60 || !world.resource::<BuildPlacementPreview>().report.allows_commit =>
            {
                let errors = &world.resource::<BuildPlacementPreview>().report.errors;
                println!("TOUR place {x},{z},{turn}: {} tiles, {errors:?}", plan.flooded.len());
                tour.at += 1;
                tour.since = 0;
            }
            Some(Ok(plan)) => {
                println!("TOUR place {x},{z},{turn}: {}", plan_text(&plan));
                next(&mut tour);
            }
            Some(Err(e)) => {
                println!("TOUR place {x},{z},{turn}: {e:?}");
                tour.at += 1;
                tour.since = 0;
            }
            None if tour.since > 900 => {
                println!("TOUR no plan after 900 frames; question {}", world.resource::<DamPlanView>().question.is_some());
                tour.at += 1;
                tour.since = 0;
            }
            None => {}
        },
        2 if tour.since > 150 => {
            shot(world, "1_preview");
            next(&mut tour);
        }
        3 if tour.since > 30 => {
            if tour.since % 40 == 0 && settled.is_some() {
                world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::PageUp);
            }
            if tour.since > 130 && settled.is_some() && tour.since % 40 == 20 {
                next(&mut tour);
            }
        }
        4 if tour.since > 60 => {
            if let Some(Ok(plan)) = &settled {
                println!("TOUR higher: {}", plan_text(plan));
            }
            shot(world, "2_higher");
            next(&mut tour);
        }
        5 if tour.since > 30 => {
            let report = world.resource::<BuildPlacementPreview>().report.clone();
            println!("TOUR report allows {} errors {:?} warnings {:?}", report.allows_commit, report.errors, report.warnings);
            world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
            next(&mut tour);
        }
        6 if tour.since > 5 => {
            let mut tool = world.resource_mut::<ActiveBuildTool>();
            tool.tool = crate::construction::BuildTool::None;
            tool.building_intent = None;
            world.resource_mut::<crate::construction::BuildStripState>().active = crate::construction::ToolContext::None;
            world.resource_mut::<crate::systems::sim_control::SimControlState>().speed = 5.0;
            next(&mut tour);
        }
        7 => {
            if tour.since % 200 != 0 {
                return;
            }
            if tour.since > 7000 {
                println!("TOUR end");
                world.write_message(AppExit::Success);
                return;
            }
            let probe = IVec2::new(x as i32, z as i32);
            let mut rows = Vec::new();
            let mut q = world.query::<(Entity, &ConstructionSite, &SiteFootprint, Option<&DamWorks>, Option<&DamBody>)>();
            for (e, site, fp, works, body) in q.iter(world) {
                if fp.tiles.contains(&probe) {
                    rows.push((
                        e,
                        site.phase,
                        works.map(|w| (w.progress_01(), w.total_m3, w.crest_m, w.done())),
                        body.map(|b| (b.barrier_installed, b.crest_m, b.downstream)),
                    ));
                }
            }
            println!("TOUR {}: {rows:?}", tour.since);
            if let Some(&(e, phase, works, body)) = rows.first() {
                if let Some(s) = world.get::<crate::strategic::SiteMaterialStarved>(e) {
                    println!("TOUR waits for material: {:.2} delivered, missing {:?}", s.delivered_ratio, s.missing);
                }
                if tour.since > 2400 && !tour.forced && phase != SiteConstructionPhase::Operational {
                    println!("TOUR finishing the building by hand (it was {phase:?})");
                    world.get_mut::<ConstructionSite>(e).unwrap().phase = SiteConstructionPhase::Operational;
                    tour.forced = true;
                }
                if works.is_some_and(|w| w.0 > 0.4 && !w.3) {
                    shot(world, "3_works");
                }
                if body.is_some_and(|b| b.0) {
                    let field = world.resource::<crate::systems::water::SurfaceWaterField>();
                    let w = field.width as i32;
                    let up = body.map_or(IVec2::ZERO, |b| -b.2);
                    let row: Vec<String> = (-4..14)
                        .map(|k| {
                            let t = probe + if up.x == 0 { IVec2::X } else { IVec2::Y } * 6 + up * k;
                            let i = (t.y * w + t.x) as usize;
                            format!("{:.0}+{:.1}", field.bed_m[i], field.depth_m[i])
                        })
                        .collect();
                    println!("TOUR water up from the dam {row:?}");
                    if tour.since % 1000 == 0 {
                        shot(world, &format!("4_filling_{}", tour.since));
                    }
                }
            }
        }
        _ => {}
    }
}

pub(super) fn add(app: &mut App) {
    if std::env::var("DAM_TOUR").is_ok() {
        app.add_systems(
            PreUpdate,
            tour_system.after(bevy::input::InputSystems).run_if(in_state(crate::engine::states::BaseState::Simulation)),
        );
    }
}
