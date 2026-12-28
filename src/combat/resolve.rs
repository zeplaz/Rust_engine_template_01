//! **Combat resolution** (PLAN-FRONT-COMBAT-v1 FC-5). Expected-value Lanchester exchange between hostile
//! formations, no RNG: the same inputs always give the same outcome.
//!
//! ```text
//! loss_B = k_attrition · strength_A · firepower_A · eff[A.kind][B.kind] · posture_mult(A)
//!          · supply_factor(A) · morale_factor(A) · (1 − cover_B) · dt
//! ```
//!
//! Each formation fires at the nearest hostile formation inside its range (ties: lowest key). All
//! exchanges in a step use the state at the start of the step. Morale falls with losses (and with
//! missing supply while in contact), recovers out of contact; below `break_threshold` a formation
//! breaks and retreats, and rallies at `rally_threshold`.
//!
//! The pure core is [`resolve_step`]; [`combat_resolve_system`] is the only writer of strength / morale
//! and of the break / rally postures. Blast casualties arrive on the combat-owned
//! [`super::blast_casualties::BlastCasualtyQueue`] and are applied to the combatants here, before the
//! exchange.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::balance::{FortificationProfile, FrontBalance, UnitKind};
use super::formation_parts::{FormationCondition, FormationLoss};
use super::blast_casualties::{apply_blast_strikes, BlastCasualtyQueue};
use super::drone_missions::{DroneCombatModifiers, DronePackage, DroneRole};
use super::events::{write_combat_event_stream, CombatEvent, FormationDestroyed};
use super::formation::{CombatClock, Formation, Posture};
use super::fortification::FortificationIndex;
use super::front::Hostility;
use crate::strategic::relations::{hostility_from_relations, FactionRelationBook};
use super::personnel_supply::{
    formation_personnel_deficit, strength_from_replacements, take_personnel_credit,
    PersonnelRestockBook,
};
use super::weather::engagement_visibility_scale;
use crate::ai::faction::log::TacticalFragMap;
use crate::systems::weather::WeatherPollingStations;

#[derive(Clone, Debug, PartialEq)]
pub struct Combatant {
    /// Stable ordering key (ties and determinism).
    pub key: u64,
    pub slot: u8,
    pub kind: UnitKind,
    pub tile: IVec2,
    pub strength: f32,
    pub morale: f32,
    pub supply: f32,
    pub posture: Posture,
    /// Field works finished (0..1), from a Fortify order.
    pub dug_in: f32,
    /// W4: local engagement visibility scale (0.35..1.0). Default 1.0 = clear.
    pub visibility_scale: f32,
    /// D1: firepower scale from drone mission mods / FPV package (default 1.0).
    pub firepower_mul: f32,
    pub refitted: bool,
    /// FIRE-ENTITY-1: heat × unit susceptibility (0 = none). Applied as env attrition in resolve.
    pub fire_exposure: f32,
    /// Share of its guns that can fire at any target, from lost vehicle parts (1.0 = all).
    pub fire_share: f32,
    /// Headings of guns that only fire straight ahead, each worth `gun_share`.
    pub fixed_guns: Vec<Vec2>,
    pub gun_share: f32,
}

impl Combatant {
    /// Share of its guns that bear on a target in direction `to`.
    fn guns_on(&self, to: IVec2) -> f32 {
        let to = to.as_vec2().normalize_or_zero();
        let ahead = self.fixed_guns.iter().filter(|g| to == Vec2::ZERO || g.dot(to) >= FIXED_GUN_COS).count();
        (self.fire_share + ahead as f32 * self.gun_share).min(1.0)
    }
}

/// A gun that cannot be turned covers 22.5 degrees to either side.
const FIXED_GUN_COS: f32 = 0.923_88;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Index of the unit this one fired at.
    pub fired_at: Option<usize>,
    /// Tile of the nearest enemy that fired at this unit.
    pub hit_from: Option<IVec2>,
    pub broke: bool,
    pub rallied: bool,
    pub destroyed: bool,
}

impl Outcome {
    #[must_use]
    pub fn engaged(&self) -> bool {
        self.fired_at.is_some() || self.hit_from.is_some()
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// Fraction of incoming fire the target's tile absorbs from this attacker: the better of the
/// fortification it holds and its own field works (a trench scaled by how far it dug in).
fn cover_against(
    target: &Combatant,
    attacker: UnitKind,
    fort: Option<&FortificationProfile>,
    trench: Option<&FortificationProfile>,
    b: &FrontBalance,
) -> f32 {
    let one = |f: &FortificationProfile, k: f32| (f.cover * k) + if attacker.is_armored() { f.anti_armor * k } else { 0.0 };
    let mut cover = fort.map_or(0.0, |f| one(f, 1.0));
    if target.dug_in > 0.0 {
        cover = cover.max(trench.map_or(0.0, |t| one(t, target.dug_in)));
    }
    if target.posture == Posture::Attack {
        // An attacker is out of its works.
        cover *= b.combat.attacker_cover_scale;
    }
    cover.clamp(0.0, 0.95)
}

/// One exchange of `dt` sim seconds. `fort(tile, slot)` is the fortification profile `slot` holds there.
pub fn resolve_step(
    units: &mut [Combatant],
    hostility: &Hostility,
    b: &FrontBalance,
    fort: &dyn Fn(IVec2, u8) -> Option<FortificationProfile>,
    dt: f32,
) -> Vec<Outcome> {
    let n = units.len();
    let mut out = vec![Outcome::default(); n];
    let mut loss = vec![0.0f32; n];
    let c = &b.combat;
    let mut hit_dist: Vec<f32> = vec![f32::INFINITY; n];
    for i in 0..n {
        let a = &units[i];
        if a.strength <= 0.0 {
            continue;
        }
        let vis_add = if a.refitted { b.vehicle_refit.sensor.visibility_add } else { 0.0 };
        let range_m = b.unit(a.kind).range_m * (a.visibility_scale + vis_add).clamp(0.35, 1.0);
        let mut best: Option<(usize, f32)> = None;
        for (j, t) in units.iter().enumerate() {
            if j == i || t.strength <= 0.0 || !hostility.hostile(a.slot, t.slot) {
                continue;
            }
            let d = (a.tile - t.tile).as_vec2().length() * b.tile_size_m();
            if d > range_m {
                continue;
            }
            if best.is_none_or(|(bj, bd)| d < bd || (d == bd && t.key < units[bj].key)) {
                best = Some((j, d));
            }
        }
        let Some((j, d)) = best else { continue };
        let t = &units[j];
        let guns = a.guns_on(t.tile - a.tile);
        if guns <= 0.0 {
            continue;
        }
        out[i].fired_at = Some(j);
        let posture_mult = match a.posture {
            Posture::Attack => c.attack_mult,
            Posture::Retreat => c.retreat_mult,
            Posture::Hold | Posture::Move => c.defend_mult,
        };
        let fort_here = fort(t.tile, t.slot);
        let cover = cover_against(t, a.kind, fort_here.as_ref(), b.fortification(super::balance::FortKind::Trench), b);
        let l = c.k_attrition
            * a.strength
            * guns
            * b.unit(a.kind).firepower
            * a.firepower_mul.clamp(0.5, 2.0)
            * b.effectiveness(a.kind, t.kind)
            * posture_mult
            * lerp(c.min_supply_factor, 1.0, a.supply)
            * lerp(c.min_morale_factor, 1.0, a.morale)
            * (1.0 - cover)
            * dt;
        loss[j] += l * if t.refitted { b.vehicle_refit.armour.loss_mul } else { 1.0 };
        if d < hit_dist[j] {
            hit_dist[j] = d;
            out[j].hit_from = Some(a.tile);
        }
    }
    for i in 0..n {
        let u = &mut units[i];
        let taken = loss[i].min(u.strength);
        u.strength -= taken;
        let engaged = out[i].engaged();
        if engaged {
            u.morale -= c.morale_loss_per_strength * taken
                + c.morale_loss_unsupplied_per_s * (1.0 - u.supply.clamp(0.0, 1.0)) * dt;
        } else {
            u.morale += c.morale_recovery_per_s * dt;
        }
        // FIRE-ENTITY-1: environmental fire attrition / morale shock (sole strength writer).
        if u.fire_exposure > 0.05 {
            let burn = u.fire_exposure * 0.045 * dt;
            let shock = u.fire_exposure * 0.035 * dt;
            u.strength = (u.strength - burn).max(0.0);
            u.morale = (u.morale - shock).clamp(0.0, 1.0);
        }
        u.morale = u.morale.clamp(0.0, 1.0);
        if u.strength <= c.destroyed_strength {
            out[i].destroyed = true;
        } else if u.posture != Posture::Retreat && u.morale < c.break_threshold {
            u.posture = Posture::Retreat;
            out[i].broke = true;
        } else if u.posture == Posture::Retreat && !engaged && u.morale >= c.rally_threshold {
            u.posture = Posture::Hold;
            out[i].rallied = true;
        }
    }
    out
}

/// Where unit `i` points its guns after a step: at the enemy it fired on, unless that enemy is gone.
fn aim_tile(i: usize, units: &[Combatant], outcomes: &[Outcome]) -> Option<IVec2> {
    let j = outcomes[i].fired_at?;
    (!outcomes[j].destroyed).then(|| units[j].tile)
}

/// Direction a broken formation falls back: away from the enemy that hit it.
fn retreat_target(from: IVec2, threat: Option<IVec2>, slot: u8, tiles: f32) -> IVec2 {
    let d = threat.map_or(IVec2::new(if slot.is_multiple_of(2) { -1 } else { 1 }, 0), |t| from - t);
    let step = if d == IVec2::ZERO {
        IVec2::new(-1, 0)
    } else if d.x.abs() >= d.y.abs() {
        IVec2::new(d.x.signum(), 0)
    } else {
        IVec2::new(0, d.y.signum())
    };
    from + step * tiles.round().max(1.0) as i32
}

fn visibility_scale_at_tile(tile: IVec2, stations: &WeatherPollingStations) -> f32 {
    if !stations.ready {
        return 1.0;
    }
    let s = stations.sample_at_tile(tile);
    engagement_visibility_scale((s.visibility_m / 10_000.0).clamp(0.05, 1.0), s.fog)
}

/// Balance / relation / weather / fortification reads for combat resolve.
#[derive(SystemParam)]
pub struct CombatResolveContext<'w> {
    clock: ResMut<'w, CombatClock>,
    balance: Res<'w, FrontBalance>,
    relations: Option<Res<'w, FactionRelationBook>>,
    forts: Option<Res<'w, FortificationIndex>>,
    stations: Res<'w, WeatherPollingStations>,
    drone_mods: Option<Res<'w, DroneCombatModifiers>>,
    ground: Option<Res<'w, crate::terrain::ground_deform::GroundDeltaBook>>,
}

/// Formation / drone / fire exposure queries for combat resolve.
#[derive(SystemParam)]
pub struct CombatResolveQueries<'w, 's> {
    packages: Query<'w, 's, &'static DronePackage>,
    fire_exp: Query<'w, 's, &'static crate::systems::fire::FormationFireExposure>,
    conditions: Query<'w, 's, &'static FormationCondition>,
    formations: Query<'w, 's, (Entity, &'static mut Formation)>,
}

/// Casualty / frag / event writers for combat resolve.
#[derive(SystemParam)]
pub struct CombatResolveWriters<'w> {
    personnel: Option<ResMut<'w, PersonnelRestockBook>>,
    frag: Option<ResMut<'w, TacticalFragMap>>,
    blasts: Option<ResMut<'w, BlastCasualtyQueue>>,
    combat_events: MessageWriter<'w, CombatEvent>,
    destroyed_events: MessageWriter<'w, FormationDestroyed>,
    losses: MessageWriter<'w, FormationLoss>,
}

pub fn combat_resolve_system(
    mut commands: Commands,
    ctx: CombatResolveContext,
    queries: CombatResolveQueries,
    writers: CombatResolveWriters,
) {
    let CombatResolveContext {
        mut clock,
        balance,
        relations,
        forts,
        stations,
        drone_mods,
        ground,
    } = ctx;
    let CombatResolveQueries {
        packages,
        fire_exp,
        conditions,
        mut formations,
    } = queries;
    let CombatResolveWriters {
        mut personnel,
        mut frag,
        mut blasts,
        mut combat_events,
        mut destroyed_events,
        mut losses,
    } = writers;

    if clock.resolve_acc_s < balance.combat.step_s {
        return;
    }
    let dt = std::mem::take(&mut clock.resolve_acc_s);
    let mut order: Vec<Entity> = formations.iter().map(|(e, _)| e).collect();
    order.sort();
    // P5: apply personnel credits before the exchange (sole strength writer stays here).
    if let Some(ref mut book) = personnel {
        for &e in &order {
            let Ok((_, mut f)) = formations.get_mut(e) else {
                continue;
            };
            let need = formation_personnel_deficit(&f, &balance);
            if need == 0 {
                continue;
            }
            let got = take_personnel_credit(book, f.faction_slot, need);
            if got == 0 {
                continue;
            }
            f.strength = (f.strength + strength_from_replacements(f.kind, &balance, got)).min(1.0);
        }
    }
    let recon_mul = drone_mods
        .as_ref()
        .map(|m| m.recon_detect_mul)
        .unwrap_or(1.0);
    let fpv_mul = drone_mods
        .as_ref()
        .map(|m| m.fpv_firepower_mul)
        .unwrap_or(1.0);
    let mut units: Vec<Combatant> = order
        .iter()
        .filter_map(|e| formations.get(*e).ok().map(|(e, f)| (e, f)))
        .map(|(e, f)| {
            let mut vis = visibility_scale_at_tile(f.tile, &stations);
            vis = (vis * recon_mul).clamp(0.35, 1.35);
            let has_fpv = packages
                .get(e)
                .ok()
                .is_some_and(|p| p.count(DroneRole::FpvStrike) + p.count(DroneRole::SwarmMember) > 0);
            let firepower_mul = if has_fpv { fpv_mul } else { 1.0 };
            let fire_exposure = fire_exp
                .get(e)
                .map(|x| x.exposure())
                .unwrap_or(0.0);
            let condition = conditions.get(e).cloned().unwrap_or_default();
            Combatant {
                key: e.to_bits(),
                slot: f.faction_slot,
                kind: f.kind,
                tile: f.tile,
                strength: f.strength,
                morale: f.morale,
                supply: f.supply,
                posture: f.posture,
                dug_in: f.dug_in,
                visibility_scale: vis,
                refitted: f.refitted,
                firepower_mul: firepower_mul * if f.refitted { balance.vehicle_refit.barrel.firepower_mul } else { 1.0 },
                fire_exposure,
                fire_share: condition.fire,
                fixed_guns: condition.fixed_guns,
                gun_share: condition.gun_share,
            }
        })
        .collect();
    // Detonations since the last step: casualties land before the exchange, so the same
    // write-back below records the loss and despawns a formation the blast destroyed.
    if let Some(queue) = blasts.as_mut() {
        let strikes = queue.take();
        if !strikes.is_empty() {
            let ground = ground.as_deref();
            apply_blast_strikes(&mut units, &strikes, &balance, |t| {
                super::blast_casualties::rubble_cover_from_book(ground, t)
            });
        }
    }
    let hostility = hostility_from_relations(relations.as_deref());
    let fort = |tile: IVec2, slot: u8| {
        let (owner, kind) = forts.as_ref()?.get(tile)?;
        (owner == slot).then(|| balance.fortification(kind).cloned()).flatten()
    };
    let outcomes = resolve_step(&mut units, &hostility, &balance, &fort, dt);
    // MP-0: presentation stream before despawn so FormationDestroyed is visible this frame.
    write_combat_event_stream(
        &mut combat_events,
        &mut destroyed_events,
        &order,
        &units,
        &outcomes,
    );
    for (i, ((e, u), o)) in order.iter().zip(&units).zip(&outcomes).enumerate() {
        if o.destroyed {
            if let Ok(mut ec) = commands.get_entity(*e) {
                ec.despawn();
            }
            continue;
        }
        let Ok((_, mut f)) = formations.get_mut(*e) else {
            continue;
        };
        let prev_strength = f.strength;
        f.strength = u.strength;
        if prev_strength > u.strength {
            losses.write(FormationLoss { formation: *e, loss: prev_strength - u.strength });
        }
        if let Some(ref mut map) = frag {
            let loss = (prev_strength - u.strength).max(0.0);
            if loss > 0.02 {
                map.record_loss(f.tile, loss);
            }
        }
        f.morale = u.morale;
        f.engaged = o.engaged();
        f.aim = aim_tile(i, &units, &outcomes);
        if u.posture != f.posture {
            f.posture = u.posture;
            if o.broke {
                let threat = o.hit_from.or_else(|| o.fired_at.map(|j| units[j].tile));
                f.target = Some(retreat_target(f.tile, threat, f.faction_slot, balance.combat.retreat_tiles));
                f.move_progress = 0.0;
            } else if o.rallied {
                f.target = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(key: u64, slot: u8, kind: UnitKind, x: i32) -> Combatant {
        Combatant {
            fire_exposure: 0.0,
            key,
            slot,
            kind,
            tile: IVec2::new(x, 0),
            strength: 1.0,
            morale: 1.0,
            supply: 1.0,
            posture: Posture::Hold,
            dug_in: 0.0,
            visibility_scale: 1.0,
            refitted: false,
            firepower_mul: 1.0,
            fire_share: 1.0,
            fixed_guns: Vec::new(),
            gun_share: 0.0,
        }
    }

    #[test]
    fn resolve_fight_feeds_combat_event_collect() {
        use super::super::events::collect_combat_events;
        let b = FrontBalance::default();
        let mut units = vec![
            unit(1, 0, UnitKind::Infantry, 0),
            unit(2, 1, UnitKind::Infantry, 4),
        ];
        let outcomes = resolve_step(&mut units, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
        let e0 = Entity::from_bits(1);
        let e1 = Entity::from_bits(2);
        let (ev, _) = collect_combat_events(&[e0, e1], &units, &outcomes);
        assert!(
            ev.iter().any(|e| matches!(e, crate::combat::CombatEvent::Shot { .. })),
            "expected shot in {ev:?}"
        );
    }

    #[test]
    fn guns_point_at_the_enemy_fired_on_until_it_is_gone() {
        let b = FrontBalance::default();
        let mut units = vec![
            unit(1, 0, UnitKind::Armor, 0),
            unit(2, 1, UnitKind::Infantry, 4),
            unit(3, 0, UnitKind::Armor, 100_000),
        ];
        let o = resolve_step(&mut units, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
        assert_eq!(aim_tile(0, &units, &o), Some(IVec2::new(4, 0)));
        assert_eq!(aim_tile(1, &units, &o), Some(IVec2::ZERO));
        assert_eq!(aim_tile(2, &units, &o), None, "nobody in range");

        units[1].strength = b.combat.destroyed_strength * 0.5;
        let o = resolve_step(&mut units, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
        assert!(o[0].fired_at.is_some() && o[1].destroyed);
        assert_eq!(aim_tile(0, &units, &o), None, "the enemy is gone");
    }

    #[test]
    fn lost_guns_scale_fire_once_and_fixed_guns_need_the_enemy_ahead() {
        let b = FrontBalance::default();
        let hurt = |share: f32, fixed: Vec<Vec2>| {
            let mut u = vec![unit(1, 0, UnitKind::Armor, 0), unit(2, 1, UnitKind::Armor, 5)];
            u[0].fire_share = share;
            u[0].gun_share = 0.5;
            u[0].fixed_guns = fixed;
            let o = resolve_step(&mut u, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
            (1.0 - u[1].strength, o[0].fired_at.is_some())
        };
        let full = hurt(1.0, vec![]).0;
        assert!((hurt(0.5, vec![]).0 - full * 0.5).abs() < 1e-6);
        assert!((hurt(0.5, vec![Vec2::X]).0 - full).abs() < 1e-6, "it faces the enemy");
        assert!((hurt(0.5, vec![Vec2::Y]).0 - full * 0.5).abs() < 1e-6);
        assert_eq!(hurt(0.0, vec![Vec2::NEG_X]), (0.0, false), "nothing bears, so no shot");
    }

    #[test]
    fn low_visibility_prevents_long_range_engage() {
        let b = FrontBalance::default();
        // Artillery range 6000 m; place enemy at 2500 m (within clear, outside fog-scaled).
        let tile_span = (2500.0 / b.tile_size_m()).round() as i32;
        let mut clear = vec![
            unit(1, 0, UnitKind::Artillery, 0),
            unit(2, 1, UnitKind::Infantry, tile_span),
        ];
        let mut foggy = clear.clone();
        foggy[0].visibility_scale = 0.35;
        let o_clear = resolve_step(&mut clear, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
        let o_fog = resolve_step(&mut foggy, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
        assert!(o_clear[0].fired_at.is_some());
        assert!(o_fog[0].fired_at.is_none());
    }

    fn no_fort(_: IVec2, _: u8) -> Option<FortificationProfile> {
        None
    }

    fn run(units: &mut Vec<Combatant>, secs: u32) {
        let b = FrontBalance::default();
        for _ in 0..secs {
            resolve_step(units, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
        }
    }

    #[test]
    fn symmetric_fight_is_symmetric_and_deterministic() {
        let mut a = vec![unit(1, 0, UnitKind::Infantry, 0), unit(2, 1, UnitKind::Infantry, 4)];
        let mut b = a.clone();
        run(&mut a, 120);
        run(&mut b, 120);
        assert_eq!(a, b);
        assert!((a[0].strength - a[1].strength).abs() < 1e-5);
        assert!(a[0].strength < 1.0);
    }

    #[test]
    fn three_to_one_with_supply_destroys_the_defender() {
        let mut u = vec![
            unit(1, 0, UnitKind::Infantry, 0),
            unit(2, 0, UnitKind::Infantry, 0),
            unit(3, 0, UnitKind::Infantry, 1),
            unit(4, 1, UnitKind::Infantry, 5),
        ];
        let b = FrontBalance::default();
        let mut broke = false;
        for _ in 0..600 {
            let o = resolve_step(&mut u, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
            broke |= o[3].broke || o[3].destroyed;
        }
        assert!(broke, "defender breaks or dies");
        assert!(u[3].strength < 0.5, "defender is ground down");
        assert!(u.iter().filter(|x| x.slot == 0).all(|x| x.strength > 0.6), "attackers stay strong");
    }

    #[test]
    fn starved_formation_breaks_first() {
        let mut u = vec![unit(1, 0, UnitKind::Infantry, 0), unit(2, 1, UnitKind::Infantry, 4)];
        u[1].supply = 0.0;
        let b = FrontBalance::default();
        let mut who = None;
        for _ in 0..1500 {
            let o = resolve_step(&mut u, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
            if let Some(i) = o.iter().position(|x| x.broke) {
                who = Some(i);
                break;
            }
        }
        assert_eq!(who, Some(1));
        assert_eq!(u[1].posture, Posture::Retreat);
        assert_eq!(u[0].posture, Posture::Hold);
    }

    #[test]
    fn armor_wins_open_ground_but_bunkered_infantry_wins() {
        let b = FrontBalance::default();
        let bunker = b.fortification(crate::combat::FortKind::Bunker).cloned().unwrap();
        let fight = |fortified: bool| {
            let mut u = vec![unit(1, 0, UnitKind::Armor, 0), unit(2, 1, UnitKind::Infantry, 5)];
            u[0].posture = Posture::Attack;
            let f = |_: IVec2, s: u8| (fortified && s == 1).then(|| bunker.clone());
            for _ in 0..300 {
                resolve_step(&mut u, &Hostility::pair(0, 1), &b, &f, 1.0);
            }
            (u[0].strength, u[1].strength)
        };
        let (a_open, i_open) = fight(false);
        let (a_fort, i_fort) = fight(true);
        assert!(a_open > i_open, "armor wins in the open");
        assert!(i_fort > a_fort, "infantry in a bunker beats the same armor");
    }

    #[test]
    fn dug_in_defender_takes_less_fire() {
        let b = FrontBalance::default();
        let take = |dug: f32| {
            let mut u = vec![unit(1, 0, UnitKind::Infantry, 0), unit(2, 1, UnitKind::Infantry, 5)];
            u[0].posture = Posture::Attack;
            u[1].dug_in = dug;
            for _ in 0..60 {
                resolve_step(&mut u, &Hostility::pair(0, 1), &b, &no_fort, 1.0);
            }
            1.0 - u[1].strength
        };
        assert!(take(1.0) < take(0.0) * 0.7);
    }

    fn refit_fight(balance: &FrontBalance) -> (f32, f32) {
        let mut units = vec![
            unit(1, 0, UnitKind::Armor, 0),
            unit(2, 1, UnitKind::Armor, 2),
        ];
        units[0].refitted = true;
        units[1].refitted = true;
        units[0].firepower_mul = balance.vehicle_refit.barrel.firepower_mul;
        units[1].firepower_mul = balance.vehicle_refit.barrel.firepower_mul;
        resolve_step(&mut units, &Hostility::pair(0, 1), balance, &no_fort, 1.0);
        (units[0].strength, units[1].strength)
    }

    #[test]
    fn default_refit_fight_matches_todays_figures_and_one_change_stays_local() {
        let base = FrontBalance::default();
        assert!((base.vehicle_refit.motor.speed_mul - 1.1).abs() < 1e-6);
        assert!((base.vehicle_refit.sensor.visibility_add - 0.1).abs() < 1e-6);
        assert!((base.vehicle_refit.barrel.firepower_mul - 1.1).abs() < 1e-6);
        assert!((base.vehicle_refit.armour.loss_mul - 0.9).abs() < 1e-6);
        let today = refit_fight(&base);
        assert_eq!(today, refit_fight(&base), "same seedless fight, same losses");

        let mut motor = base.clone();
        motor.vehicle_refit.motor.speed_mul = 1.6;
        assert_eq!(refit_fight(&motor), today, "motor does not change the fight");

        let mut barrel = base.clone();
        barrel.vehicle_refit.barrel.firepower_mul = 1.5;
        assert_ne!(refit_fight(&barrel), today);

        let mut armour = base.clone();
        armour.vehicle_refit.armour.loss_mul = 0.5;
        assert_ne!(refit_fight(&armour), today);

        // Visibility is clamped at 1, so the sensor add only shows below full sight.
        // 70 tiles × 16 m = 1120 m: inside 0.8 × 1500 m, outside 0.7 × 1500 m.
        let sees = |balance: &FrontBalance| {
            let mut units = vec![
                unit(1, 0, UnitKind::Armor, 0),
                unit(2, 1, UnitKind::Armor, 70),
            ];
            units[0].refitted = true;
            units[0].visibility_scale = 0.7;
            units[0].firepower_mul = balance.vehicle_refit.barrel.firepower_mul;
            resolve_step(&mut units, &Hostility::pair(0, 1), balance, &no_fort, 1.0);
            units[1].strength
        };
        let plain = sees(&base);
        assert!(plain < 1.0, "default sensor add reaches the far armour");
        let mut blind = base.clone();
        blind.vehicle_refit.sensor.visibility_add = 0.0;
        assert_eq!(sees(&blind), 1.0, "removing the sensor add loses the far shot");
        let mut motor_only = base.clone();
        motor_only.vehicle_refit.motor.speed_mul = 1.6;
        assert_eq!(sees(&motor_only), plain);
        let mut barrel_only = base.clone();
        barrel_only.vehicle_refit.barrel.firepower_mul = 1.5;
        assert!(sees(&barrel_only) < plain, "barrel changes the shot the sensor already allowed");
    }

    #[test]
    fn fire_exposure_attrits_strength_and_morale() {
        let b = FrontBalance::default();
        let mut alone = vec![unit(1, 0, UnitKind::Infantry, 0)];
        alone[0].fire_exposure = 0.8;
        let before_s = alone[0].strength;
        let before_m = alone[0].morale;
        resolve_step(&mut alone, &Hostility::pair(0, 1), &b, &no_fort, 5.0);
        assert!(alone[0].strength < before_s);
        assert!(alone[0].morale < before_m);
    }
}
