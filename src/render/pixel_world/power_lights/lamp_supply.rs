//! LIGHT-LOAD: lamps show the state of the grid they hang on.
//!
//! The lamps that share an island, a voltage and a technology are a [`LampGroup`]. Each group has
//! its own bulb and glow mesh ([`PowerLampAnchors::feeds`]) with materials of its own, so that the
//! group dims and wavers together without a mesh being built again:
//!
//! ```text
//! GridSupplyBook + LampClock -> LampShine   (run_lamp_shine)   one brightness for each group
//! LampShine + lamp meshes    -> materials   (draw_lamp_groups), pool lights and Studio glows
//! ```
//!
//! The waver depends on the time and the island alone, and turns slowly enough to stay below three
//! flashes a second. Numbers: `assets/configs/lighting/lamp_supply.ron`.
use std::sync::LazyLock;

use serde::Deserialize;

use super::lamp_kinds::{LampRecovery, LampTechnology};
use super::*;
use crate::entities::production::power::lamp_load::StreetLampLoads;
use crate::entities::production::power::supply::{GridSupplyBook, IslandSupply, NodeSupply, RATED_VOLTS};
use crate::systems::sim_control::SIM_VISUAL_WRAP_S;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SupplyLook {
    plain_technology: LampTechnology,
    dimmest: f32,
    off_below: f32,
    full_volts: f32,
    volts_cost: f32,
    follow_s: f32,
    turns_per_s: f32,
    depth: f32,
    brownout_waver: f32,
    dip_s: f32,
    dip_to: f32,
    dip_every_s: f32,
    stutter: Vec<(f32, f32)>,
    cold: f32,
    lag_s: f32,
    warm: (f32, f32, f32),
}

static LOOK: LazyLock<SupplyLook> = LazyLock::new(|| {
    ron::from_str(include_str!("../../../../assets/configs/lighting/lamp_supply.ron")).expect("valid lamp supply look")
});

/// What decides how much power the lamps of a group get.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LampService {
    /// Lights of a building: its own state already says how bright they are.
    Building,
    /// Street lamps, the first to dim in a shortage.
    Street,
    /// Street lamps the player protects.
    Protected,
}

/// Lamps that shine alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LampGroup {
    pub node: NodeSupply,
    pub technology: LampTechnology,
    pub service: LampService,
}

impl LampGroup {
    pub(super) fn street(node: NodeSupply, kind: Option<&LampKind>, protected: bool) -> Self {
        Self {
            node,
            technology: kind.map_or(LOOK.plain_technology, |k| k.technology),
            service: if protected { LampService::Protected } else { LampService::Street },
        }
    }

    pub(super) fn building(node: NodeSupply) -> Self {
        // Its own state already says what low voltage costs it.
        let node = NodeSupply { volts: RATED_VOLTS, ..node };
        Self { node, technology: LampTechnology::Led, service: LampService::Building }
    }

    fn recovery(self) -> LampRecovery {
        let table = &lamp_table().technologies;
        match self.technology {
            LampTechnology::Led => table.led,
            LampTechnology::Discharge => table.discharge,
        }
    }

    /// Light at a steady supply, 0..1.
    fn steady(self, island: &IslandSupply) -> f32 {
        let share = match self.service {
            LampService::Building => return 1.0,
            LampService::Street => island.lamps,
            LampService::Protected => island.protected,
        };
        if share < LOOK.off_below {
            return 0.0;
        }
        let volts = f32::from(self.node.volts) / f32::from(RATED_VOLTS);
        let light = 1.0 - (LOOK.full_volts - volts).max(0.0) * LOOK.volts_cost;
        ((LOOK.dimmest + (1.0 - LOOK.dimmest) * share) * light).clamp(LOOK.dimmest, 1.0)
    }
}

/// Smooth noise of an island, 0..1: a new value at every turn, the same for the same time.
fn waver(feed: u64, seconds: f32) -> f32 {
    let turn = seconds * LOOK.turns_per_s;
    let value = |step: f32| (mix64(feed ^ (step as i64 as u64).rotate_left(32)) >> 40) as f32 / 16_777_215.0;
    let (from, part) = (turn.floor(), turn.rem_euclid(1.0));
    value(from) + (value(from + 1.0) - value(from)) * part * part * (3.0 - 2.0 * part)
}

/// Level of [`SupplyLook::stutter`] this long after power came back; `None` once it is over.
fn stutter(since: f32) -> Option<f32> {
    let after = LOOK.stutter.iter().position(|(at, _)| *at > since)?;
    let (to, high) = LOOK.stutter[after];
    let (from, low) = LOOK.stutter[after.checked_sub(1)?];
    Some(low + (high - low) * (since - from) / (to - from))
}

/// Movement of a group's light on top of its steady level, as a factor. One thing at a time: a
/// stutter, a dip or the waver, so their flashes never add up.
fn movement(group: LampGroup, unsteady: f32, seconds: f32, back: Option<f32>, dip: Option<f32>) -> f32 {
    let lamp = group.recovery();
    let warm = back.map_or(1.0, |s| {
        let part = if lamp.warm_up_s > 0.0 { (s / lamp.warm_up_s).clamp(0.0, 1.0) } else { 1.0 };
        LOOK.cold + (1.0 - LOOK.cold) * part
    });
    if let Some(level) = back.and_then(stutter) {
        return warm * (1.0 - lamp.flicker * (1.0 - level));
    }
    if let Some(s) = dip.filter(|s| *s < LOOK.dip_s) {
        // An LED shows half the dip at least: it is how a split is seen.
        let deep = (1.0 - LOOK.dip_to) * lamp.flicker.max(0.5);
        return warm * (1.0 - deep * (s / LOOK.dip_s * std::f32::consts::PI).sin());
    }
    warm * (1.0 - LOOK.depth * lamp.flicker * unsteady * waver(group.node.feed, seconds))
}

/// Places a lamp can have behind the others of its group.
const LAGS: usize = 4;

#[derive(Clone, Copy, Debug)]
struct Shine {
    /// Steady level, which follows the supply at the pace of `follow_s`.
    steady: f32,
    now: [f32; LAGS],
}

/// How bright each group of lamps is (sole writer: [`run_lamp_shine`]).
#[derive(Resource, Debug, Default)]
pub(crate) struct LampShine {
    groups: HashMap<LampGroup, Shine>,
    /// Seconds since the last dip of each island, and the event it was for.
    dips: HashMap<u64, (u32, f32)>,
    /// Seconds since each part of the grid came back.
    backs: HashMap<u32, f32>,
    last: Option<f32>,
}

impl LampShine {
    /// Brightness of a lamp of `group` at `at`, 0..1. Lamps of one group are a moment apart.
    pub(super) fn at(&self, group: Option<LampGroup>, at: Vec3) -> f32 {
        let Some(shine) = group.and_then(|g| self.groups.get(&g)) else { return 1.0 };
        let place = mix64(u64::from(at.x.to_bits()) ^ u64::from(at.z.to_bits()).rotate_left(32));
        shine.now[(place % LAGS as u64) as usize]
    }

    fn advance(&mut self, groups: &[LampGroup], supply: &GridSupplyBook, seconds: f32, still: bool) {
        let dt = self.last.replace(seconds).map_or(0.0, |last| (seconds - last).rem_euclid(SIM_VISUAL_WRAP_S));
        let first = self.groups.is_empty() && self.dips.is_empty();
        self.dips.retain(|feed, _| supply.islands.contains_key(feed));
        for (feed, island) in &supply.islands {
            // An island met for the first time starts calm; one that a split just made does not.
            let newest = self.dips.values().map(|d| d.0).max().unwrap_or(0);
            let calm = if first { island.event } else { island.event.min(newest) };
            let (event, since) = self.dips.entry(*feed).or_insert((calm, f32::INFINITY));
            *since += dt;
            if *event != island.event && *since >= LOOK.dip_every_s {
                (*event, *since) = (island.event, 0.0);
            }
        }
        self.backs.retain(|back, _| groups.iter().any(|g| g.node.back == *back));
        self.backs.values_mut().for_each(|since| *since += dt);
        self.groups.retain(|group, _| groups.contains(group));
        for &group in groups {
            let Some(island) = supply.islands.get(&group.node.feed) else {
                self.groups.remove(&group);
                continue;
            };
            let goal = group.steady(island);
            let back = (group.node.back != 0).then(|| *self.backs.entry(group.node.back).or_insert(if first { f32::INFINITY } else { 0.0 }));
            let dip = self.dips.get(&group.node.feed).map(|d| d.1);
            let shine = self.groups.entry(group).or_insert(Shine { steady: goal, now: [goal; LAGS] });
            let pace = dt / LOOK.follow_s.max(1e-3);
            shine.steady = if still { goal } else { shine.steady + (goal - shine.steady).clamp(-pace, pace) };
            let dimmed = if goal < 0.95 { LOOK.brownout_waver } else { 0.0 };
            for (i, now) in shine.now.iter_mut().enumerate() {
                let lag = LOOK.lag_s * i as f32 / LAGS as f32;
                let ago = |since: Option<f32>| since.map(|s| (s - lag).max(0.0));
                *now = if still {
                    goal
                } else {
                    shine.steady * movement(group, island.unsteady.max(dimmed), seconds - lag, ago(back), ago(dip))
                };
            }
        }
    }
}

pub(super) fn run_lamp_shine(
    clock: Res<LampClock>,
    motion: Option<Res<ReducedMotionSettings>>,
    supply: Option<Res<GridSupplyBook>>,
    lamps: Res<PowerLampAnchors>,
    mut shine: ResMut<LampShine>,
) {
    let Some(supply) = supply.filter(|_| !lamps.groups.is_empty()) else { return };
    shine.advance(&lamps.groups, &supply, clock.secs, motion_still(motion.as_deref()));
}

/// Bulbs and glow of one group, as the mesh pass built them.
#[derive(Clone, Debug)]
pub struct LampGroupMesh {
    pub group: LampGroup,
    pub bulbs: Handle<Mesh>,
    pub glow: Handle<Mesh>,
}

/// Lamp buffers of each group while the lamps are laid out.
#[derive(Default)]
pub(super) struct GroupBufs(HashMap<LampGroup, (MeshBuf, MeshBuf)>);

impl GroupBufs {
    /// Runs `push` with the bulbs and glow going to the group's own meshes.
    pub(super) fn with<T>(&mut self, group: Option<LampGroup>, bufs: &mut LampBufs, push: impl FnOnce(&mut LampBufs) -> T) -> T {
        let Some(group) = group else { return push(bufs) };
        let own = self.0.entry(group).or_default();
        std::mem::swap(&mut bufs.bulbs, &mut own.0);
        std::mem::swap(&mut bufs.glow, &mut own.1);
        let out = push(bufs);
        std::mem::swap(&mut bufs.bulbs, &mut own.0);
        std::mem::swap(&mut bufs.glow, &mut own.1);
        out
    }

    pub(super) fn into_meshes(self, meshes: &mut Assets<Mesh>) -> Vec<LampGroupMesh> {
        self.0
            .into_iter()
            .filter(|(_, (bulbs, glow))| !bulbs.is_empty() && !glow.is_empty())
            .map(|(group, (bulbs, glow))| LampGroupMesh {
                group,
                bulbs: meshes.add(bulbs.into_mesh()),
                glow: meshes.add(glow.into_mesh()),
            })
            .collect()
    }
}

pub(super) struct GroupRow {
    /// Bulbs, then glow.
    entities: [Entity; 2],
    materials: [Handle<StandardMaterial>; 2],
    /// Light and night strength it was last drawn at, in steps.
    drawn: Option<(u16, u8)>,
}

/// Steps of light: fine enough that none is seen, and a steady lamp is left alone.
const LIGHT_STEPS: f32 = 250.0;

/// Colour factors of a lamp at `light` of its full output: dim is warm.
fn dim_tint(light: f32) -> Vec3 {
    let (r, g, b) = LOOK.warm;
    Vec3::new(r, g, b).lerp(Vec3::ONE, light.clamp(0.0, 1.0)) * light
}

/// Puts up the meshes of each group, and moves their light through the materials.
pub(super) fn draw_lamp_groups(
    mut commands: Commands,
    lamps: Res<PowerLampAnchors>,
    shine: Res<LampShine>,
    plain: Res<PowerLampMaterials>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    mut assets: ResMut<Assets<StandardMaterial>>,
    mut rows: Local<HashMap<LampGroup, GroupRow>>,
) {
    if lamps.is_changed() {
        rows.retain(|group, row| {
            let keep = lamps.feeds.iter().any(|f| f.group == *group);
            if !keep {
                row.entities.iter().for_each(|e| commands.entity(*e).despawn());
            }
            keep
        });
        for feed in &lamps.feeds {
            if let Some(row) = rows.get(&feed.group) {
                commands.entity(row.entities[0]).try_insert(Mesh3d(feed.bulbs.clone()));
                commands.entity(row.entities[1]).try_insert(Mesh3d(feed.glow.clone()));
                continue;
            }
            let (Some(bulb), Some(glow)) = (assets.get(&plain.bulb).cloned(), assets.get(&plain.glow).cloned()) else {
                continue;
            };
            let materials = [assets.add(bulb), assets.add(glow)];
            let mut put = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>| {
                commands
                    .spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                        bevy::light::NotShadowCaster,
                        layer(),
                        Pickable::IGNORE,
                    ))
                    .id()
            };
            let entities = [put(&feed.bulbs, &materials[0]), put(&feed.glow, &materials[1])];
            rows.insert(feed.group, GroupRow { entities, materials, drawn: None });
        }
    }
    let strength = (lamp_night_strength(night.as_deref().map_or(0.0, |n| n.night_factor)) * 20.0).round() as u8;
    for (group, row) in rows.iter_mut() {
        let light = shine.groups.get(group).map_or(1.0, |s| s.now[0]);
        let now = ((light * LIGHT_STEPS).round() as u16, strength);
        if row.drawn == Some(now) {
            continue;
        }
        row.drawn = Some(now);
        let tint = dim_tint(light);
        if let Some(mut m) = assets.get_mut(&row.materials[0]) {
            // The glass of a dark lamp still shows.
            let c = tint.max(Vec3::splat(0.15));
            m.base_color = Color::linear_rgba(c.x, c.y, c.z, 1.0);
        }
        if let Some(mut m) = assets.get_mut(&row.materials[1]) {
            let c = tint * f32::from(strength) / 20.0;
            m.base_color = Color::linear_rgba(c.x, c.y, c.z, 1.0);
        }
    }
}

/// What the road card reads about the lamps of a stretch: as drawn, their load and their supply.
#[derive(SystemParam)]
pub struct StreetLampReads<'w> {
    lights: Option<Res<'w, StreetPowerLights>>,
    loads: Option<Res<'w, StreetLampLoads>>,
    supply: Option<Res<'w, GridSupplyBook>>,
}

impl StreetLampReads<'_> {
    /// Lamps of the roads in view.
    #[must_use]
    pub fn lights(&self) -> &[StreetPowerLight] {
        self.lights.as_deref().map_or(&[], |l| &l.lights)
    }

    /// The card's lines on power for `here`, the lamps of stretch `edge`. `cause` is what is known
    /// without the supply.
    #[must_use]
    pub fn supply_text(&self, edge: u64, here: &[&StreetPowerLight], cause: String) -> String {
        let trouble = self.supply.as_deref().and_then(|supply| {
            let of = |l: &&StreetPowerLight| {
                let group = l.group?;
                Some((group, *supply.islands.get(&group.node.feed)?))
            };
            here.iter().filter_map(of).filter_map(|(group, island)| supply_trouble(group, &island)).min()
        });
        let mut text = match trouble {
            Some(trouble) => cause.replacen("Power: on", trouble.text(), 1),
            None => cause,
        };
        let kw = self.loads.as_deref().map_or(0.0, |l| l.stretch_kw(edge));
        if kw > 0.0 {
            text.push_str(&format!("\nLoad: {kw:.1} kW while lit"));
        }
        text
    }
}

/// Why lamps with a live feed are not steady and bright, the gravest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SupplyTrouble {
    Off,
    Short,
    LowVoltage,
    Unsteady,
}

impl SupplyTrouble {
    fn text(self) -> &'static str {
        match self {
            Self::Off => "Off: the grid is short of supply, and street lamps go off first",
            Self::Short => "Dim: the grid is short of supply",
            Self::LowVoltage => "Dim: low voltage, the line here is long or heavily loaded",
            Self::Unsteady => "Flickering: this grid is unsteady. It needs reserve, or a stronger line",
        }
    }
}

fn supply_trouble(group: LampGroup, island: &IslandSupply) -> Option<SupplyTrouble> {
    let share = if group.service == LampService::Protected { island.protected } else { island.lamps };
    if share < LOOK.off_below {
        Some(SupplyTrouble::Off)
    } else if share < SHORT_SUPPLY_RATIO {
        Some(SupplyTrouble::Short)
    } else if f32::from(group.node.volts) < LOOK.full_volts * f32::from(RATED_VOLTS) {
        Some(SupplyTrouble::LowVoltage)
    } else {
        (island.unsteady > 0.25).then_some(SupplyTrouble::Unsteady)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(technology: LampTechnology, back: u32) -> LampGroup {
        LampGroup { node: NodeSupply { feed: 41, volts: RATED_VOLTS, back }, technology, service: LampService::Street }
    }

    fn supply(lamps: f32, unsteady: f32, event: u32) -> GridSupplyBook {
        let mut book = GridSupplyBook::default();
        book.islands.insert(41, IslandSupply { lamps, protected: 1.0, unsteady, event, ..default() });
        book
    }

    /// Light at 60 pictures a second for `secs`, from a calm start.
    fn run(group: LampGroup, book: &GridSupplyBook, secs: f32, still: bool) -> Vec<f32> {
        let mut shine = LampShine::default();
        shine.advance(&[LampGroup { node: NodeSupply { back: 0, ..group.node }, ..group }], &supply(1.0, 0.0, 0), 0.0, still);
        (1..(secs * 60.0) as u32)
            .map(|i| {
                shine.advance(&[group], book, i as f32 / 60.0, still);
                shine.groups[&group].now[0]
            })
            .collect()
    }

    /// Most flashes in any second: a flash is a fall and a rise of a tenth or more.
    fn flashes(light: &[f32]) -> usize {
        let mut turns: Vec<(usize, bool)> = Vec::new();
        let mut from = light[0];
        for (i, l) in light.iter().enumerate() {
            let falls = turns.last().map(|t| t.1);
            if falls == Some(true) && *l < from || falls == Some(false) && *l > from {
                from = *l;
            } else if (l - from).abs() >= 0.1 {
                turns.push((i, *l < from));
                from = *l;
            }
        }
        turns.iter().map(|(i, _)| turns.iter().filter(|(j, _)| (*i..i + 60).contains(j)).count().div_ceil(2)).max().unwrap_or(0)
    }

    #[test]
    fn no_grid_makes_a_lamp_flash_more_than_three_times_a_second() {
        for technology in [LampTechnology::Led, LampTechnology::Discharge] {
            for unsteady in [0.0, 0.4, 1.0] {
                for (back, event) in [(0, 0), (0, 3), (5, 0), (5, 3)] {
                    let light = run(group(technology, back), &supply(0.7, unsteady, event), 60.0, false);
                    assert!(flashes(&light) <= 3, "{technology:?} {unsteady} {back} {event}: {}", flashes(&light));
                    assert!(light.iter().all(|l| (0.0..=1.0).contains(l)));
                }
            }
        }
        // Islands that split and merge without end.
        let mut shine = LampShine::default();
        let g = group(LampTechnology::Discharge, 0);
        let light: Vec<f32> = (0..1200)
            .map(|i| {
                shine.advance(&[g], &supply(1.0, 1.0, i / 4), i as f32 / 60.0, false);
                shine.groups[&g].now[0]
            })
            .collect();
        assert!(flashes(&light) <= 3, "{}", flashes(&light));
    }

    #[test]
    fn reduced_motion_holds_the_dimmed_level() {
        let light = run(group(LampTechnology::Discharge, 5), &supply(0.5, 1.0, 3), 20.0, true);
        assert!(light.iter().all(|l| *l == light[0]), "{light:?}");
        assert!((0.6..0.7).contains(&light[0]), "{}", light[0]);
    }

    #[test]
    fn the_same_grid_and_time_give_the_same_light() {
        let (g, book) = (group(LampTechnology::Discharge, 0), supply(1.0, 1.0, 0));
        let light = run(g, &book, 10.0, false);
        assert_eq!(light, run(g, &book, 10.0, false));
        assert!(light.iter().any(|l| *l < 0.8), "it wavers");
        // Lamps of one group stay close to each other, and another island has its own waver.
        let near = |t: f32| (movement(g, 1.0, t, None, None) - movement(g, 1.0, t - LOOK.lag_s, None, None)).abs();
        assert!((0..600).all(|i| near(i as f32 / 60.0) < 0.35));
        let other = LampGroup { node: NodeSupply { feed: 42, ..g.node }, ..g };
        assert!((0..600).any(|i| (movement(other, 1.0, i as f32 / 60.0, None, None) - light[i.min(500)]).abs() > 0.1));
    }

    #[test]
    fn a_steady_grid_is_steady_and_a_shortage_dims_then_darkens() {
        let g = group(LampTechnology::Discharge, 0);
        assert!(run(g, &supply(1.0, 0.0, 0), 10.0, false).iter().all(|l| *l == 1.0));
        let level = |lamps: f32| g.steady(&supply(lamps, 0.0, 0).islands[&41]);
        assert!(level(1.0) > level(0.5) && level(0.5) > level(0.1) && level(0.1) >= LOOK.dimmest);
        assert_eq!(level(0.0), 0.0);
        let low = LampGroup { node: NodeSupply { volts: 16, ..g.node }, ..g };
        let full = supply(1.0, 0.0, 0);
        assert!((low.steady(&full.islands[&41]) - 0.55).abs() < 1e-3);
        let protected = LampGroup { service: LampService::Protected, ..g };
        assert_eq!(protected.steady(&supply(0.0, 0.0, 0).islands[&41]), 1.0);
    }

    #[test]
    fn an_led_is_back_at_once_and_a_discharge_lamp_warms_up() {
        let after = |technology, secs: f32| {
            let light = run(group(technology, 5), &supply(1.0, 0.0, 0), 20.0, false);
            light[(secs * 60.0) as usize]
        };
        assert!(after(LampTechnology::Led, 0.1) > 0.7);
        assert!(after(LampTechnology::Discharge, 0.1) < 0.4);
        assert!(after(LampTechnology::Discharge, 2.0) < 0.8);
        assert_eq!((after(LampTechnology::Led, 7.0), after(LampTechnology::Discharge, 7.0)), (1.0, 1.0));
    }

    #[test]
    fn a_split_is_one_dip() {
        let light = run(group(LampTechnology::Led, 0), &supply(1.0, 0.0, 9), 10.0, false);
        assert_eq!(flashes(&light), 1);
        assert_eq!(light.last(), Some(&1.0));
    }

    #[test]
    fn the_card_names_the_gravest_trouble() {
        let g = group(LampTechnology::Led, 0);
        let of = |lamps, unsteady| supply_trouble(g, &supply(lamps, unsteady, 0).islands[&41]);
        assert_eq!(of(1.0, 0.0), None);
        assert_eq!(of(1.0, 0.8), Some(SupplyTrouble::Unsteady));
        assert_eq!(of(0.6, 0.8), Some(SupplyTrouble::Short));
        assert_eq!(of(0.0, 0.8), Some(SupplyTrouble::Off));
        let low = LampGroup { node: NodeSupply { volts: 17, ..g.node }, ..g };
        assert_eq!(supply_trouble(low, &supply(1.0, 0.0, 0).islands[&41]), Some(SupplyTrouble::LowVoltage));
    }
}
