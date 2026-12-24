//! Damageable vehicle parts of formation members (VPART-HITS, VPART-EFFECTS).
//!
//! `combat_resolve_system` stays the only writer of strength and reports each loss as a
//! [`FormationLoss`]. [`formation_parts_system`] is the only writer of [`MemberDamage`] and
//! [`FormationCondition`]: it lands the loss on parts in a seeded order, repairs them, and publishes
//! how well the formation can still move and fire. Losing a part never takes strength itself.
//! Combat never reads the vehicle drawing files; a presentation test holds the two lists together.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::balance::{FrontBalance, UnitKind};
use super::formation::{CombatClock, Formation};
use super::formation_members::{member_count_for_kind, FormationMember};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VehiclePart {
    /// Track or tyres on the left side.
    LeftSide,
    RightSide,
    Engine,
    Turret,
    Gun,
}

impl VehiclePart {
    /// Repair order: first what gets the vehicle moving, then what lets it fight.
    pub const ALL: [Self; 5] = [Self::LeftSide, Self::RightSide, Self::Engine, Self::Turret, Self::Gun];

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Parts of a vehicle that are out of action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LostParts(u8);

impl LostParts {
    #[must_use]
    pub const fn has(self, part: VehiclePart) -> bool {
        self.0 & part.bit() != 0
    }
    #[must_use]
    pub const fn any(self) -> bool {
        self.0 != 0
    }
    pub fn lose(&mut self, part: VehiclePart) {
        self.0 |= part.bit();
    }
    fn restore(&mut self, part: VehiclePart) {
        self.0 &= !part.bit();
    }
    fn first(self) -> Option<VehiclePart> {
        VehiclePart::ALL.into_iter().find(|p| self.has(*p))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunningGear {
    /// Losing either track stops the vehicle.
    Tracks,
    /// Losing one side slows it, both sides stop it.
    Wheels,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartRule {
    pub part: VehiclePart,
    /// Chance to be the part hit, relative to the others and to `hull_weight`.
    pub weight: f32,
    pub repair_s: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KindParts {
    pub kind: UnitKind,
    pub running: RunningGear,
    /// Chance that a hit breaks nothing.
    pub hull_weight: f32,
    pub parts: Vec<PartRule>,
}

/// `parts` table of `front_balance_v1.ron`. Kinds without a row have no damageable parts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartsParams {
    /// Strength lost per hit that lands on a part.
    pub hit_loss: f32,
    /// Speed left with the tyres of one side gone.
    pub one_side_speed: f32,
    /// A stopped vehicle this far (tiles) from its formation no longer fights with it.
    pub left_behind_tiles: i32,
    /// Supply a formation needs to repair.
    pub min_repair_supply: f32,
    pub kinds: Vec<KindParts>,
}

impl Default for PartsParams {
    fn default() -> Self {
        Self { hit_loss: 0.05, one_side_speed: 0.5, left_behind_tiles: 3, min_repair_supply: 0.3, kinds: Vec::new() }
    }
}

impl PartsParams {
    #[must_use]
    pub fn kind(&self, kind: UnitKind) -> Option<&KindParts> {
        self.kinds.iter().find(|k| k.kind == kind)
    }

    /// Every rule a designer edit can break.
    pub fn validate(&self, issues: &mut Vec<String>) {
        if !(self.hit_loss > 0.0 && self.hit_loss <= 1.0) {
            issues.push(format!("parts.hit_loss must be in (0, 1], got {}", self.hit_loss));
        }
        for (name, v) in [("one_side_speed", self.one_side_speed), ("min_repair_supply", self.min_repair_supply)] {
            if !(0.0..=1.0).contains(&v) {
                issues.push(format!("parts.{name} must be in 0..=1, got {v}"));
            }
        }
        if self.left_behind_tiles < 1 {
            issues.push("parts.left_behind_tiles must be >= 1".into());
        }
        for (i, k) in self.kinds.iter().enumerate() {
            if self.kinds[..i].iter().any(|o| o.kind == k.kind) {
                issues.push(format!("parts: {:?} is listed twice", k.kind));
            }
            if !(k.hull_weight >= 0.0 && k.hull_weight.is_finite()) {
                issues.push(format!("parts {:?}: hull_weight must be >= 0", k.kind));
            }
            for (j, p) in k.parts.iter().enumerate() {
                if k.parts[..j].iter().any(|o| o.part == p.part) {
                    issues.push(format!("parts {:?}: {:?} is listed twice", k.kind, p.part));
                }
                if !(p.weight > 0.0 && p.weight.is_finite() && p.repair_s > 0.0 && p.repair_s.is_finite()) {
                    issues.push(format!("parts {:?}: {:?} needs weight and repair_s > 0", k.kind, p.part));
                }
            }
        }
    }
}

/// Strength a formation lost in one combat step, blasts included. Written by `combat_resolve_system`.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct FormationLoss {
    pub formation: Entity,
    pub loss: f32,
}

/// Broken parts of one member. Only damaged vehicles carry it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct MemberDamage {
    pub lost: LostParts,
    /// Work done on the part being repaired.
    pub repair_s: f32,
    /// Heading it stopped with. It cannot turn its hull any more.
    pub stuck_heading: Option<Vec2>,
}

/// How well a formation can move and fire with the parts it has left.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct FormationCondition {
    /// Share of normal speed, set by the slowest vehicle that can still move. 0 when none can.
    pub speed: f32,
    /// Share of the formation's guns that can fire at any target.
    pub fire: f32,
    /// Guns that only fire straight ahead: a jammed turret on a vehicle that cannot turn.
    pub fixed_guns: Vec<Vec2>,
    /// Share of the formation's guns behind each entry of `fixed_guns`.
    pub gun_share: f32,
    /// Loss not yet big enough for a hit.
    carry: f32,
    hits: u64,
}

impl Default for FormationCondition {
    fn default() -> Self {
        Self { speed: 1.0, fire: 1.0, fixed_guns: Vec::new(), gun_share: 0.0, carry: 0.0, hits: 0 }
    }
}

/// [`FormationCondition`] as a save keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedCondition {
    pub speed: f32,
    pub fire: f32,
    pub fixed_guns: Vec<[f32; 2]>,
    pub gun_share: f32,
    pub carry: f32,
    pub hits: u64,
}

impl FormationCondition {
    #[must_use]
    pub fn to_saved(&self) -> SavedCondition {
        SavedCondition {
            speed: self.speed,
            fire: self.fire,
            fixed_guns: self.fixed_guns.iter().map(|g| g.to_array()).collect(),
            gun_share: self.gun_share,
            carry: self.carry,
            hits: self.hits,
        }
    }

    #[must_use]
    pub fn from_saved(s: &SavedCondition) -> Self {
        Self {
            speed: s.speed,
            fire: s.fire,
            fixed_guns: s.fixed_guns.iter().map(|g| Vec2::from_array(*g)).collect(),
            gun_share: s.gun_share,
            carry: s.carry,
            hits: s.hits,
        }
    }
}

/// How many member bodies stand for this strength. Full strength keeps the kind's 2–4 bodies;
/// losses drop bodies, never below one while the formation lives.
#[must_use]
pub fn visible_body_count(kind: UnitKind, strength: f32) -> u8 {
    let full = member_count_for_kind(kind);
    if !strength.is_finite() || strength <= 0.0 {
        return 0;
    }
    let keep = (f32::from(full) * strength.clamp(0.0, 1.0)).ceil() as u8;
    keep.clamp(1, full)
}

/// Fixed order for one member: depends only on the formation seed and the member.
fn seeded(seed: u64, n: u64) -> u64 {
    let mut x = seed ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Members still alive at this strength, out of those that exist. Ranking by member identity
/// (not slot, which steering reassigns) keeps the same bodies lost as strength falls.
#[must_use]
pub fn living_members(kind: UnitKind, strength: f32, seed: u64, members: &[u64]) -> Vec<u64> {
    let mut ranked = members.to_vec();
    ranked.sort_unstable_by_key(|m| (seeded(seed, *m), *m));
    ranked.truncate(usize::from(visible_body_count(kind, strength)));
    ranked
}

/// Which member (index) and part hit number `n` lands on. `None` is a hit that breaks nothing.
fn pick_hit(rules: &KindParts, seed: u64, n: u64, members: usize) -> Option<(usize, VehiclePart)> {
    if members == 0 {
        return None;
    }
    let roll = seeded(seed ^ 0x5041_5254, n);
    let member = (roll >> 32) as usize % members;
    let total = rules.hull_weight + rules.parts.iter().map(|p| p.weight).sum::<f32>();
    let mut at = (roll as u32) as f32 / u32::MAX as f32 * total - rules.hull_weight;
    for p in &rules.parts {
        if at < 0.0 {
            return None;
        }
        at -= p.weight;
        if at < 0.0 {
            return Some((member, p.part));
        }
    }
    None
}

/// Speed left to one vehicle, 0 when it cannot move.
fn member_speed(rules: &KindParts, one_side_speed: f32, lost: LostParts) -> f32 {
    let sides = u8::from(lost.has(VehiclePart::LeftSide)) + u8::from(lost.has(VehiclePart::RightSide));
    match (lost.has(VehiclePart::Engine), sides, rules.running) {
        (true, ..) | (_, 2, _) | (_, 1, RunningGear::Tracks) => 0.0,
        (_, 1, RunningGear::Wheels) => one_side_speed,
        _ => 1.0,
    }
}

/// Where a member points its hull: toward the formation's goal, else out from its slot.
#[must_use]
pub fn member_heading(f: &Formation, m: &FormationMember, damage: Option<&MemberDamage>) -> Vec2 {
    if let Some(stuck) = damage.and_then(|d| d.stuck_heading) {
        return stuck;
    }
    // With its turret jammed and nowhere to go, a vehicle turns its hull to the enemy.
    let jammed = damage.is_some_and(|d| d.lost.has(VehiclePart::Turret));
    f.target
        .or(f.aim.filter(|_| jammed))
        .map(|t| t - m.tile)
        .filter(|d| *d != IVec2::ZERO)
        .or_else(|| (m.slot_offset != IVec2::ZERO).then_some(m.slot_offset))
        .map_or(Vec2::Y, |d| d.as_vec2().normalize_or(Vec2::Y))
}

/// Publish what the living members can still do.
fn condition_of(
    f: &Formation,
    rules: &KindParts,
    p: &PartsParams,
    living: &[(&FormationMember, MemberDamage)],
) -> (f32, f32, Vec<Vec2>, f32) {
    let share = 1.0 / living.len().max(1) as f32;
    let (mut speed, mut guns, mut fixed) = (None::<f32>, 0u32, Vec::new());
    for (m, d) in living {
        let own = member_speed(rules, p.one_side_speed, d.lost);
        if own > 0.0 {
            speed = Some(speed.map_or(own, |s| s.min(own)));
        }
        let away = (m.tile - f.tile).abs().max_element();
        if d.lost.has(VehiclePart::Gun) || (own <= 0.0 && away > p.left_behind_tiles) {
            continue;
        }
        if !d.lost.has(VehiclePart::Turret) {
            guns += 1;
        } else if own <= 0.0 {
            fixed.push(d.stuck_heading.unwrap_or(Vec2::Y));
        } else if f.target.is_none() {
            guns += 1; // It turns its whole hull toward the enemy.
        }
    }
    let fire = if guns as usize == living.len() { 1.0 } else { guns as f32 * share };
    (speed.unwrap_or(0.0), fire, fixed, share)
}

/// Land losses on parts, repair out of contact, and publish each formation's condition.
pub fn formation_parts_system(
    mut commands: Commands,
    clock: Res<CombatClock>,
    balance: Res<FrontBalance>,
    mut losses: MessageReader<FormationLoss>,
    mut formations: Query<(Entity, &Formation, &mut FormationCondition)>,
    mut members: Query<(Entity, &FormationMember, Option<&mut MemberDamage>)>,
) {
    let mut lost_by: BTreeMap<Entity, f32> = BTreeMap::new();
    for l in losses.read() {
        *lost_by.entry(l.formation).or_default() += l.loss;
    }
    if clock.dt_s <= 0.0 && lost_by.is_empty() {
        return;
    }
    let p = &balance.parts;
    let mut roster: BTreeMap<Entity, Vec<u64>> = BTreeMap::new();
    for (e, m, _) in &members {
        roster.entry(m.formation).or_default().push(e.to_bits());
    }
    let mut next: Vec<(Entity, MemberDamage)> = Vec::new();
    for (e, f, mut condition) in &mut formations {
        let (Some(rules), Some(all)) = (p.kind(f.kind), roster.get(&e)) else {
            continue;
        };
        let seed = e.to_bits();
        let mut living = living_members(f.kind, f.strength, seed, all);
        living.sort_unstable();
        let mut damage: Vec<MemberDamage> = living
            .iter()
            .map(|m| members.get(Entity::from_bits(*m)).ok().and_then(|(_, _, d)| d.copied()).unwrap_or_default())
            .collect();

        let mut carry = condition.carry + lost_by.get(&e).copied().unwrap_or(0.0);
        let mut hits = condition.hits;
        while carry >= p.hit_loss {
            carry -= p.hit_loss;
            hits += 1;
            if let Some((member, part)) = pick_hit(rules, seed, hits, damage.len()) {
                damage[member].lost.lose(part);
            }
        }

        let repairing = !f.engaged && f.supply >= p.min_repair_supply;
        for (bits, d) in living.iter().zip(&mut damage) {
            if let Some(part) = d.lost.first().filter(|_| repairing) {
                d.repair_s += clock.dt_s;
                if d.repair_s >= rules.parts.iter().find(|r| r.part == part).map_or(0.0, |r| r.repair_s) {
                    d.lost.restore(part);
                    d.repair_s = 0.0;
                }
            }
            let Ok((_, m, _)) = members.get(Entity::from_bits(*bits)) else { continue };
            d.stuck_heading = (member_speed(rules, p.one_side_speed, d.lost) <= 0.0)
                .then(|| d.stuck_heading.unwrap_or_else(|| member_heading(f, m, None)));
        }

        let rows: Vec<(&FormationMember, MemberDamage)> = living
            .iter()
            .zip(&damage)
            .filter_map(|(m, d)| members.get(Entity::from_bits(*m)).ok().map(|(_, m, _)| (m, *d)))
            .collect();
        let (speed, fire, fixed_guns, gun_share) = condition_of(f, rules, p, &rows);
        condition.set_if_neq(FormationCondition { speed, fire, fixed_guns, gun_share, carry, hits });
        // A body lost and later replaced comes back whole.
        next.extend(all.iter().map(|m| {
            let at = living.iter().position(|l| l == m);
            (Entity::from_bits(*m), at.map_or_else(MemberDamage::default, |i| damage[i]))
        }));
    }
    for (e, want) in next {
        let Ok((_, _, have)) = members.get_mut(e) else { continue };
        match (have, want.lost.any()) {
            (Some(mut d), true) => {
                d.set_if_neq(want);
            }
            (Some(_), false) => {
                commands.entity(e).try_remove::<MemberDamage>();
            }
            (None, true) => {
                commands.entity(e).try_insert(want);
            }
            (None, false) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{
        advance_formations_system, slot_offset_for, spawn_formation, steer_members_to_slots_system, OverwatchRole,
    };

    const TANK_PARTS: [VehiclePart; 5] = VehiclePart::ALL;

    fn lost(parts: &[VehiclePart]) -> LostParts {
        let mut l = LostParts::default();
        for p in parts {
            l.lose(*p);
        }
        l
    }

    fn app(kind: UnitKind) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<CombatClock>()
            .insert_resource(FrontBalance::default())
            .add_message::<FormationLoss>()
            .add_systems(
                Update,
                (formation_parts_system, advance_formations_system, steer_members_to_slots_system).chain(),
            );
        let balance = FrontBalance::default();
        let e = spawn_formation(&mut app.world_mut().commands(), Formation::new(0, kind, IVec2::new(20, 20)), &balance);
        app.world_mut().flush();
        (app, e)
    }

    fn members(app: &mut App, f: Entity) -> Vec<(Entity, IVec2, Option<MemberDamage>)> {
        let mut q = app.world_mut().query::<(Entity, &FormationMember, Option<&MemberDamage>)>();
        let mut rows: Vec<_> =
            q.iter(app.world()).filter(|(_, m, _)| m.formation == f).map(|(e, m, d)| (e, m.tile, d.copied())).collect();
        rows.sort_by_key(|r| r.0);
        rows
    }

    fn tick(app: &mut App, dt: f32) {
        app.world_mut().resource_mut::<CombatClock>().dt_s = dt;
        app.update();
    }

    fn damage(app: &mut App, f: Entity, loss: f32) {
        app.world_mut().get_mut::<Formation>(f).unwrap().strength -= loss;
        app.world_mut().write_message(FormationLoss { formation: f, loss });
        tick(app, 0.0);
    }

    #[test]
    fn the_same_losses_break_the_same_parts() {
        let run = || {
            let (mut app, f) = app(UnitKind::Armor);
            app.world_mut().get_mut::<Formation>(f).unwrap().engaged = true;
            for _ in 0..12 {
                damage(&mut app, f, 0.025);
            }
            let strength = app.world().get::<Formation>(f).unwrap().strength;
            (members(&mut app, f), app.world().get::<FormationCondition>(f).unwrap().clone(), strength)
        };
        let (a, b) = (run(), run());
        assert_eq!(a, b);
        assert!(a.0.iter().any(|(_, _, d)| d.is_some()), "0.3 strength lost breaks something");
        assert!((a.2 - 0.7).abs() < 1e-5, "broken parts take no strength themselves");
        assert_eq!(a.1.hits, 6, "small losses add up to whole hits");
    }

    #[test]
    fn every_part_can_be_hit_and_the_hull_takes_its_share() {
        let b = FrontBalance::default();
        let rules = b.parts.kind(UnitKind::Armor).unwrap();
        let rolls: Vec<_> = (0..4000).map(|n| pick_hit(rules, 7, n, 3)).collect();
        let hull = rolls.iter().filter(|r| r.is_none()).count() as f32 / rolls.len() as f32;
        let total = rules.hull_weight + rules.parts.iter().map(|p| p.weight).sum::<f32>();
        assert!((hull - rules.hull_weight / total).abs() < 0.04, "{hull}");
        for part in TANK_PARTS {
            for member in 0..3 {
                assert!(rolls.contains(&Some((member, part))), "{member} {part:?}");
            }
        }
        assert_eq!(pick_hit(rules, 7, 1, 0), None);
    }

    #[test]
    fn infantry_has_no_parts_and_keeps_full_condition() {
        let (mut app, f) = app(UnitKind::Infantry);
        damage(&mut app, f, 0.6);
        assert!(members(&mut app, f).iter().all(|m| m.2.is_none()));
        assert_eq!(*app.world().get::<FormationCondition>(f).unwrap(), FormationCondition::default());
    }

    #[test]
    fn tracks_stop_a_tank_and_one_flat_side_slows_a_truck() {
        let b = FrontBalance::default();
        let speed = |kind, parts: &[VehiclePart]| {
            member_speed(b.parts.kind(kind).unwrap(), b.parts.one_side_speed, lost(parts))
        };
        use VehiclePart::{Engine, Gun, LeftSide, RightSide, Turret};
        assert_eq!(speed(UnitKind::Armor, &[LeftSide]), 0.0);
        assert_eq!(speed(UnitKind::Recon, &[LeftSide]), b.parts.one_side_speed);
        assert_eq!(speed(UnitKind::Recon, &[LeftSide, RightSide]), 0.0);
        assert_eq!(speed(UnitKind::Recon, &[Engine]), 0.0);
        assert_eq!(speed(UnitKind::Armor, &[Turret, Gun]), 1.0);
    }

    #[test]
    fn lost_guns_and_turrets_cut_only_their_own_fire() {
        let b = FrontBalance::default();
        let rules = b.parts.kind(UnitKind::Armor).unwrap();
        let mut f = Formation::new(0, UnitKind::Armor, IVec2::ZERO);
        let member = |slot: u8, tile: IVec2| FormationMember {
            formation: Entity::PLACEHOLDER,
            slot_id: slot,
            slot_offset: slot_offset_for(slot),
            tile,
            overwatch: OverwatchRole::Cover,
        };
        let (a, c, far) = (member(0, IVec2::Y), member(1, IVec2::X), member(1, IVec2::new(9, 0)));
        let with = |parts: &[VehiclePart]| MemberDamage {
            lost: lost(parts),
            stuck_heading: (member_speed(rules, 0.5, lost(parts)) <= 0.0).then_some(Vec2::X),
            ..default()
        };
        let whole = MemberDamage::default();
        use VehiclePart::{Engine, Gun, Turret};
        let run = |f: &Formation, m: &FormationMember, parts: &[VehiclePart]| {
            condition_of(f, rules, &b.parts, &[(&a, whole), (m, with(parts))])
        };
        assert_eq!(run(&f, &c, &[]), (1.0, 1.0, vec![], 0.5));
        assert_eq!(run(&f, &c, &[Gun]).1, 0.5);
        assert_eq!(run(&f, &c, &[Turret]).1, 1.0, "standing still it turns its hull");
        assert_eq!(run(&f, &c, &[Engine]), (1.0, 1.0, vec![], 0.5), "a stopped tank still fires");
        assert_eq!(run(&f, &far, &[Engine]).1, 0.5, "unless it was left behind");
        assert_eq!(run(&f, &c, &[Engine, Turret]), (1.0, 0.5, vec![Vec2::X], 0.5));
        f.target = Some(IVec2::new(30, 0));
        assert_eq!(run(&f, &c, &[Turret]).1, 0.5, "no aimed fire on the move");
    }

    /// Play check: one tank breaks a track, the others go on, it rejoins once repaired.
    #[test]
    fn a_stopped_tank_is_left_behind_then_rejoins_after_repair() {
        let (mut app, f) = app(UnitKind::Armor);
        let (broken, start, _) = members(&mut app, f)[0];
        app.world_mut().entity_mut(broken).insert(MemberDamage { lost: lost(&[VehiclePart::LeftSide]), ..default() });
        {
            let mut formation = app.world_mut().get_mut::<Formation>(f).unwrap();
            formation.target = Some(IVec2::new(40, 20));
            formation.supply = 0.0;
        }
        for _ in 0..80 {
            tick(&mut app, 1.0);
        }
        assert_eq!(app.world().get::<Formation>(f).unwrap().tile, IVec2::new(40, 20));
        assert_eq!(members(&mut app, f)[0].1, start, "it stays where it broke down");
        let condition = app.world().get::<FormationCondition>(f).unwrap().clone();
        assert_eq!(condition.speed, 1.0, "the others keep their pace");
        assert!((condition.fire - 2.0 / 3.0).abs() < 1e-5);

        app.world_mut().get_mut::<Formation>(f).unwrap().engaged = true;
        app.world_mut().get_mut::<Formation>(f).unwrap().supply = 1.0;
        tick(&mut app, 1.0);
        assert_eq!(members(&mut app, f)[0].2.unwrap().repair_s, 0.0, "no repairs under fire");
        app.world_mut().get_mut::<Formation>(f).unwrap().engaged = false;
        for _ in 0..400 {
            tick(&mut app, 1.0);
        }
        let (_, at, left) = members(&mut app, f)[0];
        assert!(left.is_none(), "{left:?}");
        assert!((at - IVec2::new(40, 20)).abs().max_element() <= 1, "back in its slot, not {at}");
        assert_eq!(app.world().get::<FormationCondition>(f).unwrap().fire, 1.0);
    }

    #[test]
    fn a_formation_with_no_vehicle_able_to_move_stops() {
        let (mut app, f) = app(UnitKind::Armor);
        for (m, ..) in members(&mut app, f) {
            app.world_mut().entity_mut(m).insert(MemberDamage { lost: lost(&[VehiclePart::Engine]), ..default() });
        }
        let mut formation = app.world_mut().get_mut::<Formation>(f).unwrap();
        formation.target = Some(IVec2::new(40, 20));
        formation.supply = 0.0;
        for _ in 0..30 {
            tick(&mut app, 1.0);
        }
        assert_eq!(app.world().get::<Formation>(f).unwrap().tile, IVec2::new(20, 20));
    }

    #[test]
    fn a_replaced_vehicle_comes_back_whole() {
        let (mut app, f) = app(UnitKind::Armor);
        let all: Vec<u64> = members(&mut app, f).iter().map(|m| m.0.to_bits()).collect();
        for m in &all {
            app.world_mut()
                .entity_mut(Entity::from_bits(*m))
                .insert(MemberDamage { lost: lost(&[VehiclePart::Gun]), ..default() });
        }
        app.world_mut().get_mut::<Formation>(f).unwrap().supply = 0.0;
        app.world_mut().get_mut::<Formation>(f).unwrap().strength = 0.3;
        tick(&mut app, 1.0);
        app.world_mut().get_mut::<Formation>(f).unwrap().strength = 1.0;
        tick(&mut app, 1.0);
        assert_eq!(members(&mut app, f).iter().filter(|m| m.2.is_some()).count(), 1);
    }

    #[test]
    fn a_broken_table_is_refused() {
        let mut b = FrontBalance::default();
        assert!(b.validate().is_empty(), "{:?}", b.validate());
        b.parts.hit_loss = 0.0;
        let twice = b.parts.kinds[0].clone();
        b.parts.kinds.push(twice);
        b.parts.kinds[1].parts[0].repair_s = 0.0;
        assert_eq!(b.validate().len(), 3, "{:?}", b.validate());
    }
}
