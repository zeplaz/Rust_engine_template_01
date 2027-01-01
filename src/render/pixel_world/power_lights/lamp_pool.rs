//! The pool of real lights behind the lamps: which lamps get one, and how it comes and goes.
//!
//! [`choose_pool_lamps`] scores the lit lamps and hands out the slots; a lamp that has a light
//! keeps it unless another is clearly better. [`drive_pool_lights`] brings each light up and down
//! gently, so none pops while the camera moves. Shadows belong to the first slots.
use std::collections::HashSet;
use std::sync::LazyLock;

use serde::Deserialize;

use super::*;

/// Real lights (pooled).
pub const LAMP_LIGHT_POOL: usize = 24;
/// The first slots also cast shadows (cube shadow maps are the costly part).
pub const LAMP_SHADOWED_LIGHTS: usize = 2;

#[derive(Deserialize)]
struct PoolRules {
    street_lamps: usize,
    aimed: usize,
    off_screen: f32,
    keep: f32,
    fade_s: f32,
    step: f32,
    choose_every: u32,
}

static RULES: LazyLock<PoolRules> = LazyLock::new(|| {
    ron::from_str(include_str!("../../../../assets/configs/lighting/lamp_pool.ron")).expect("valid lamp pool rules")
});

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerLampLightSlot(pub u8);

/// Names a lamp across rebuilds of the lamp lists, which keep its place but not its row.
type LampKey = (i32, i32, i32, u64);

fn key_of(a: &LampAnchor) -> LampKey {
    let cell = |v: f32, per: f32| (v * per).round() as i32;
    (cell(a.pos.x, 32.0), cell(a.pos.z, 32.0), cell(a.pos.y, 2.0), a.authored.map_or(0, |l| l.seed))
}

#[derive(Clone, Copy)]
struct Held {
    key: LampKey,
    lamp: LampAnchor,
    /// Brightness it stands at, 0..1 of full output.
    shown: f32,
    leaving: bool,
}

/// Slots of the pool (writers: [`choose_pool_lamps`] picks, [`drive_pool_lights`] fades).
#[derive(Resource)]
pub(crate) struct LampPool {
    slots: [Option<Held>; LAMP_LIGHT_POOL],
}

impl Default for LampPool {
    fn default() -> Self {
        Self { slots: [None; LAMP_LIGHT_POOL] }
    }
}

fn is_street(a: &LampAnchor) -> bool {
    // A road kind may aim its light; of the others only windows and wall lamps face a way.
    !a.building && !a.warning && a.authored.is_none() && (a.facing.is_none() || a.kind.is_some())
}

fn is_aimed(a: &LampAnchor) -> bool {
    a.authored.is_some_and(|light| light.aim.is_some())
}

/// Light a lamp brings to the middle of the picture. A dim lamp and one off the screen count less.
fn score(a: &LampAnchor, focus: Vec3, seen: impl Fn(Vec2) -> bool) -> f32 {
    let (lumens, _) = a.thrown();
    let shown = if seen(Vec2::new(a.pos.x, -a.pos.z)) { 1.0 } else { RULES.off_screen };
    // Inside a tile or so all lamps are equally near.
    lumens * a.level * shown / (a.pos.distance_squared(focus) + 1.0)
}

impl LampPool {
    /// Hand the slots to the best lamps. A lamp that drops out only starts to fade here.
    fn choose(&mut self, lit: &[LampAnchor], focus: Vec3, seen: impl Fn(Vec2) -> bool) {
        let holders: HashSet<LampKey> = self.slots.iter().flatten().filter(|h| !h.leaving).map(|h| h.key).collect();
        let mut rows: Vec<(f32, LampKey, LampAnchor)> = lit
            .iter()
            .filter(|a| a.size.throws_light())
            .map(|a| {
                let key = key_of(a);
                let keep = if holders.contains(&key) { RULES.keep } else { 1.0 };
                (score(a, focus, &seen) * keep, key, *a)
            })
            .collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        rows.dedup_by_key(|r| r.1);
        let mut street = rows.iter().filter(|r| is_street(&r.2)).count().min(RULES.street_lamps);
        let mut free = LAMP_LIGHT_POOL - street;
        let mut aimed = RULES.aimed;
        rows.retain(|(_, _, a)| {
            if is_street(a) && street > 0 {
                street -= 1;
                return true;
            }
            if free == 0 || is_aimed(a) && aimed == 0 {
                return false;
            }
            aimed -= usize::from(is_aimed(a));
            free -= 1;
            true
        });
        for held in self.slots.iter_mut().flatten() {
            match rows.iter().position(|r| r.1 == held.key) {
                Some(i) => {
                    held.lamp = rows.remove(i).2;
                    held.leaving = false;
                }
                None => held.leaving = true,
            }
        }
        // Street lamps first, or walls that keep changing take every slot that comes free. Then the
        // best newcomers first: a free shadow slot goes to the strongest of them.
        rows.sort_by_key(|r| !is_street(&r.2));
        let mut waiting = rows.into_iter();
        for slot in self.slots.iter_mut().filter(|s| s.is_none()) {
            let Some((_, key, lamp)) = waiting.next() else { break };
            *slot = Some(Held { key, lamp, shown: 0.0, leaving: false });
        }
    }

    /// Move every light towards its brightness; one that has faded out frees its slot.
    fn fade(&mut self, dt: f32) -> bool {
        let step = (dt / RULES.fade_s.max(1e-3)).clamp(0.0, RULES.step);
        let mut freed = false;
        for slot in &mut self.slots {
            let Some(held) = slot else { continue };
            let goal = if held.leaving { 0.0 } else { held.lamp.level };
            held.shown += (goal - held.shown).clamp(-step, step);
            if held.leaving && held.shown <= 1e-4 {
                *slot = None;
                freed = true;
            }
        }
        freed
    }
}

/// Every few frames, and at once when a light comes free, choose which lamps shine.
pub(crate) fn choose_pool_lamps(
    cam: Res<PixelWorldCameraFrame>,
    anchors: Res<PowerLampAnchors>,
    yards: Res<YardLampAnchors>,
    time: Res<Time>,
    mut pool: ResMut<LampPool>,
    mut frames: Local<u32>,
) {
    let freed = pool.fade(time.delta_secs());
    *frames = frames.wrapping_add(1);
    if !cam.active || !(freed || frames.is_multiple_of(RULES.choose_every) || anchors.is_changed() || yards.is_changed()) {
        return;
    }
    let seen = GroundCullRect::from_camera(&cam, 1.0);
    let lit = [anchors.lit.as_slice(), &yards.0].concat();
    pool.choose(&lit, p3(cam.focus.x, cam.focus.y, cam.focus_height), |at| seen.contains_point(at));
}

/// Own pool rather than `pipelines::light::LocalLightPlugin`: that pool lives in map-plane space
/// on the default layer, scores against the top-down camera and is fed by fire; voxel-space
/// lamps would light the wrong place there.
pub(crate) fn drive_pool_lights(
    mut commands: Commands,
    cam: Res<PixelWorldCameraFrame>,
    pool: Res<LampPool>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    clock: Res<LampClock>,
    shine: Res<LampShine>,
    motion: Option<Res<ReducedMotionSettings>>,
    mut slots: Query<(Entity, &PowerLampLightSlot, Option<&mut PointLight>, Option<&mut SpotLight>, &mut Transform, &mut Visibility)>,
) {
    if slots.is_empty() {
        for i in 0..LAMP_LIGHT_POOL {
            commands.spawn((
                PowerLampLightSlot(i as u8),
                PointLight { intensity: 0.0, range: 2.5, radius: 0.05, shadow_maps_enabled: i < LAMP_SHADOWED_LIGHTS, ..default() },
                Transform::default(),
                Visibility::Hidden,
                layer(),
            ));
        }
        return;
    }
    let night_k = lamp_night_strength(night.as_deref().map_or(0.0, |n| n.night_factor));
    // By day the sun drowns the lamps: no lights, no cluster or shadow cost.
    let on = cam.active && night_k > 0.4;
    let still = motion_still(motion.as_deref());
    // A resting lamp's light rests with it.
    let turned = if still { 0.0 } else { clock.secs };
    for (entity, slot, point, spot, mut tf, mut vis) in &mut slots {
        let Some(held) = pool.slots[usize::from(slot.0)].as_ref().filter(|_| on) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let mut light = held.light(clock.secs, turned, still, night_k);
        light.intensity *= shine.at(held.lamp.group, held.lamp.pos);
        let at = Transform { translation: held.lamp.pos - Vec3::Y * 0.02, ..default() };
        let shadow_maps_enabled = usize::from(slot.0) < LAMP_SHADOWED_LIGHTS;
        let place = light.beam.map_or(at, |(direction, ..)| at.looking_to(direction, Vec3::Y));
        tf.set_if_neq(place);
        if let Some((_, inner_angle, outer_angle)) = light.beam {
            if let Some(mut lamp) = spot {
                if lamp.intensity != light.intensity || lamp.color != light.colour || lamp.range != light.range || lamp.outer_angle != outer_angle {
                    (lamp.inner_angle, lamp.outer_angle) = (inner_angle, outer_angle);
                    (lamp.intensity, lamp.color, lamp.range) = (light.intensity, light.colour, light.range);
                }
            } else {
                commands.entity(entity).remove::<PointLight>().insert(SpotLight {
                    intensity: light.intensity, color: light.colour, range: light.range, inner_angle, outer_angle, shadow_maps_enabled, ..default()
                });
            }
        } else if let Some(mut lamp) = point {
            if lamp.intensity != light.intensity || lamp.color != light.colour || lamp.range != light.range {
                (lamp.intensity, lamp.color, lamp.range) = (light.intensity, light.colour, light.range);
            }
        } else {
            commands.entity(entity).remove::<SpotLight>().insert(PointLight {
                intensity: light.intensity, color: light.colour, range: light.range, radius: 0.05, shadow_maps_enabled, ..default()
            });
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

/// What a slot throws right now.
struct Thrown {
    intensity: f32,
    colour: Color,
    range: f32,
    /// Direction, inner and outer half angle.
    beam: Option<(Vec3, f32, f32)>,
}

impl Held {
    fn light(&self, seconds: f32, turned: f32, still: bool, night_k: f32) -> Thrown {
        let a = &self.lamp;
        let (lumens, range) = a.thrown();
        let (colour, lumens, range) = match (a.authored, a.warning, a.building) {
            (Some(light), ..) => {
                let colour = if light.yard_beacon { beacon_tint(turned, still).into() } else { light.colour };
                (colour, lumens * light.level(seconds, still), range)
            }
            (None, true, _) => (Color::srgb(1.0, 0.12, 0.06), if warning_lit(seconds, still) { 2_500.0 } else { 0.0 }, 2.0),
            (None, false, true) => (Color::srgb(1.0, 0.80, 0.50), lumens, range),
            (None, false, false) => {
                (a.tint.map_or(Color::srgb(1.0, 0.82, 0.55), |c| Color::linear_rgba(c[0], c[1], c[2], 1.0)), lumens, range)
            }
        };
        let cone = a.kind.and_then(|k| k.beam).map_or((0.5, 1.3), |b| {
            let outer = b.half_angle_deg.to_radians();
            (outer * 0.5, outer)
        });
        let aim = a.authored.and_then(|light| light.aim).map(|aim| (aim.direction(turned), 0.0, std::f32::consts::FRAC_PI_4));
        Thrown {
            intensity: lumens * self.shown * night_k,
            colour,
            range,
            beam: aim.or(a.facing.map(|out| (out, cone.0, cone.1))),
        }
    }
}

/// Windows of one wall light the yard together: one light for every few tiles of wall, in their
/// middle and as strong as they are many, instead of a light for each window.
pub(super) fn one_light_per_wall(windows: Vec<LampAnchor>) -> Vec<LampAnchor> {
    const WALL_TILES: f32 = 3.0;
    /// Share of a full light that one window throws.
    const WINDOW_SHARE: f32 = 0.35;
    let mut walls: Vec<((i32, i32, i32), Vec<LampAnchor>)> = Vec::new();
    for w in windows {
        let out = w.facing.unwrap_or_default();
        let along = out.x.abs() < out.z.abs();
        let (run, depth) = if along { (w.pos.x, w.pos.z) } else { (w.pos.z, w.pos.x) };
        let side = if along { out.z.signum() as i32 } else { 2 * out.x.signum() as i32 };
        let key = (side, (run / WALL_TILES).floor() as i32, (depth * 8.0).round() as i32);
        match walls.iter_mut().find(|(k, _)| *k == key) {
            Some((_, rows)) => rows.push(w),
            None => walls.push((key, vec![w])),
        }
    }
    walls
        .into_iter()
        .map(|(_, rows)| {
            let n = rows.len() as f32;
            let middle = rows.iter().map(|w| w.pos).sum::<Vec3>() / n;
            LampAnchor { pos: middle, level: rows[0].level * (WINDOW_SHARE * n).min(1.0), ..rows[0] }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(x: f32, y: f32, building: bool) -> LampAnchor {
        LampAnchor {
            pos: p3(x, y, 0.3),
            building,
            warning: false,
            size: if building { LampSize::Large } else { LampSize::Normal },
            level: 1.0,
            facing: building.then_some(Vec3::Z),
            authored: None,
            tint: None,
            kind: None,
            group: None,
        }
    }

    fn held(pool: &LampPool) -> Vec<LampAnchor> {
        pool.slots.iter().flatten().filter(|h| !h.leaving).map(|h| h.lamp).collect()
    }

    /// A town of lit walls between streets: the camera flies over it, and streets keep their share.
    #[test]
    fn on_a_flight_over_a_town_streets_keep_their_lights_and_none_jumps() {
        let mut town = Vec::new();
        for i in 0..60 {
            for j in 0..12 {
                town.push(lamp(i as f32, j as f32 * 2.0, true));
            }
            for street in 0..4 {
                town.push(lamp(i as f32 * 2.0, street as f32 * 6.0 + 1.0, false));
            }
        }
        let mut pool = LampPool::default();
        for frame in 0..900u32 {
            let before = pool.slots;
            let freed = pool.fade(1.0 / 60.0);
            let focus = Vec2::new(5.0 + frame as f32 * 0.05, 10.0);
            if freed || frame.is_multiple_of(RULES.choose_every) {
                pool.choose(&town, p3(focus.x, focus.y, 0.0), |at| (at - focus).abs().max_element() < 12.0);
            }
            for (a, b) in before.iter().zip(&pool.slots) {
                let shown = |s: &Option<Held>| s.map_or(0.0, |h| h.shown);
                assert!((shown(a) - shown(b)).abs() <= 0.1, "frame {frame}");
                if let (Some(a), Some(b)) = (a, b) {
                    assert!(a.key == b.key || a.leaving && a.shown <= RULES.step, "a light moved while it shone");
                }
            }
            if frame > 60 {
                let street = held(&pool).iter().filter(|a| is_street(a)).count();
                // Two of them may be fading in place of one that was left behind.
                assert!(street + 2 >= RULES.street_lamps, "frame {frame}: {street}");
            }
        }
        let settled = held(&pool);
        assert!(settled.iter().filter(|a| is_street(a)).count() >= RULES.street_lamps - 1);
    }

    #[test]
    fn near_bright_and_visible_lamps_win_and_a_holder_keeps_its_light() {
        let town: Vec<_> = (0..40).map(|i| lamp(i as f32, 0.0, false)).collect();
        let mut pool = LampPool::default();
        pool.choose(&town, Vec3::ZERO, |_| true);
        let mut xs: Vec<f32> = held(&pool).iter().map(|l| l.pos.x).collect();
        assert_eq!(xs[0], 0.0, "the first shadow goes to the nearest");
        xs.sort_by(f32::total_cmp);
        assert_eq!(xs, (0..LAMP_LIGHT_POOL).map(|x| x as f32).collect::<Vec<_>>());
        // The next lamp is hardly better after a small move: nothing changes hands.
        pool.choose(&town, Vec3::X * 0.6, |_| true);
        assert_eq!(held(&pool).len(), LAMP_LIGHT_POOL);
        let score_of = |level: f32, seen: bool| score(&LampAnchor { level, ..lamp(3.0, 0.0, false) }, Vec3::ZERO, |_| seen);
        assert!(score_of(1.0, true) > score_of(0.35, true) && score_of(1.0, true) > score_of(1.0, false));
    }

    #[test]
    fn a_road_kind_keeps_the_streets_share_and_throws_its_own_beam() {
        let kind = lamp_table().kind("main_road").expect("main road lamp");
        let beam = kind.beam.expect("aimed");
        let a = LampAnchor { kind: Some(kind), size: kind.size, facing: Some(Vec3::NEG_Y), ..lamp(0.0, 0.0, false) };
        assert!(is_street(&a) && !is_street(&LampAnchor { kind: None, ..a }));
        let thrown = Held { key: key_of(&a), lamp: a, shown: 1.0, leaving: false }.light(0.0, 0.0, true, 1.0);
        assert_eq!(thrown.intensity, kind.size.measures().lumens * kind.brightness);
        assert_eq!(thrown.beam.map(|b| b.2), Some(beam.half_angle_deg.to_radians()));
    }

    #[test]
    fn a_wall_of_windows_asks_for_one_light() {
        let wall: Vec<_> = (0..8).map(|i| lamp(3.1 + i as f32 * 0.25, 4.0, true)).collect();
        let lights = one_light_per_wall(wall.clone());
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].level, 1.0);
        let one = one_light_per_wall(wall[..1].to_vec());
        assert!((one[0].level - 0.35).abs() < 1e-6 && one[0].pos == wall[0].pos);
        let mut other = wall.clone();
        other.extend(wall.iter().map(|w| LampAnchor { facing: Some(Vec3::NEG_Z), ..*w }));
        assert_eq!(one_light_per_wall(other).len(), 2, "each side of the house has its own");
    }
}
