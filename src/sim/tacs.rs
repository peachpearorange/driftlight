//! TACS — the Targeting Assist and Combat System, a cockpit VATS.
//!
//! Bring it up on a target ([V]) and time crawls. Each subsystem shows its
//! hit chance (range, the target's speed and size, your gunners); queue
//! shots with [1]–[4] while your action points last, then [V] or [SPACE]
//! lets the computer fire them. Shooting out engines strands a ship,
//! weapons silences it, shields strips them, and a cracked reactor makes
//! every hit count half again. Damage-control crews patch subsystems once
//! the shooting stops.

use super::data::*;
use super::events::{self, fx, Victim};
use super::flight::effective_stats;
use super::world::*;
use glam::Vec3;

crate::tweaks! {
    pub struct Tweaks {}
}

/// TACS works out to this range.
// DECISION tacs-range-and-ap [inferred]: TACS works on a ship within 3 km, and action points regain 6 a second in sim time, so they barely refill while TACS slows time.
//   why: you can't chain TACS turns back to back.
pub const TACS_RANGE: f32 = 3_000.0;
/// Action points regained per second (sim time, so they crawl in TACS too).
const AP_REGEN: f32 = 6.0;

// DECISION tacs-hit-chance [deliberate]: TACS hit chance falls with range and with the target's speed relative to you, rises with its size and your gunners' skill, and is scaled by the subsystem's exposure, always between 5% and 95%.
//   why: the numbers are shown before you commit, as in VATS, so the odds have to be legible.
/// Chance to hit `sub` on `t` from `me`.
pub fn chance(w: &World, me: &Ship, t: &Ship, sub: Subsystem) -> f32 {
    let d = me.body.pos.distance(t.body.pos);
    let range = 1.0 - (d / TACS_RANGE).powf(1.5) * 0.6;
    let jink = 1.0 - (t.body.vel - me.body.vel).length() / 900.0;
    let size = (0.55 + t.stats().radius / 25.0).min(1.0);
    let crew = 1.0 + 0.05 * w.player.crew_skill(CrewRole::Gunner);
    (0.95 * range * jink.max(0.4) * size * sub.exposure() * crew).clamp(0.05, 0.95)
}

pub fn open(w: World) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let target = match w.view.target {
        Some(Target::Ship(id)) => w.ships.get(&id).filter(|t| t.system == me.system && t.body.pos.distance(me.body.pos) < TACS_RANGE).cloned(),
        _ => None,
    };
    let Some(t) = target else { return w.note("TACS needs a ship targeted within 3 km.", Vec3::new(1.0, 0.55, 0.4)) };
    if w.player.ap < TACS_COST {
        return w.note("Not enough action points.", Vec3::new(1.0, 0.55, 0.4));
    }
    w.with_view(|v| View { tacs: Some(Tacs { target: t.id, queue: vec![] }), ..v })
}

pub fn queue(w: World, sub: Subsystem) -> World {
    let Some(t) = w.view.tacs.clone() else { return w };
    if w.player.ap < TACS_COST * (t.queue.len() + 1) as f32 {
        return w.note("Out of action points.", Vec3::new(1.0, 0.55, 0.4));
    }
    let mut queue = t.queue;
    queue.push(sub);
    w.with_view(|v| View { tacs: Some(Tacs { queue, ..t }), ..v })
}

pub fn close(w: World) -> World {
    w.with_view(|v| View { tacs: None, ..v })
}

/// Fire the queued shots.
pub fn execute(w: World) -> World {
    let Some(t) = w.view.tacs.clone() else { return w };
    let w = close(w);
    let Some(me) = w.player_ship().cloned() else { return w };
    if t.queue.is_empty() {
        return w;
    }
    let st = effective_stats(&w, &me);
    // DECISION tacs-shots [inferred]: A TACS hit is worth 60% of your guns' combined damage per second: it knocks a chunk off the subsystem and deals 80% of that as energy damage. Disabling shields drops them, and disabling the reactor overloads the ship.
    let punch = me.mounts.iter().map(|m| m.stats()).filter(|s| !s.guided()).map(|s| s.damage / s.cooldown.max(0.1)).sum::<f32>().max(20.0) * 0.6 * st.gunnery;
    let n = t.queue.len() as f32;
    let w = w.with_player(|p| Player { ap: p.ap - TACS_COST * n, ..p });
    t.queue.iter().fold(w, |w, &sub| {
        let Some(target) = w.ships.get(&t.target).cloned() else { return w };
        let p = chance(&w, &me, &target, sub);
        let (hit, w) = w.roll(|g| g.chance(p));
        let at = target.body.pos;
        let tracer = fx(me.system, FxKind::Spark, at, Vec3::ZERO, 0.5, target.stats().radius * 0.8, Vec3::new(0.4, 1.0, 0.8));
        if !hit {
            return events::apply(w, tracer).note(format!("TACS: {} - miss.", sub.name()), Vec3::new(0.7, 0.7, 0.7));
        }
        let i = sub as usize;
        let before = target.subsys[i];
        let after = (before - punch / (target.stats().hull * 0.22)).max(0.0);
        let w = w.with_ship(target.id, |s| {
            let mut subsys = s.subsys;
            subsys[i] = after;
            let overload = if sub == Subsystem::Reactor && after <= 0.0 { super::combat::OVERLOAD } else { s.overload };
            Ship { subsys, overload, shield_up: s.shield_up && !(sub == Subsystem::Shields && after <= 0.0), ..s }
        });
        let w = events::apply(w, tracer);
        let w = events::apply(w, fx(me.system, FxKind::Flash, at, Vec3::ZERO, 0.4, target.stats().radius * 1.5, Vec3::new(1.0, 0.8, 0.4)));
        let w = super::combat::damage(w, Victim::Ship(target.id), punch * 0.8, DamageType::Energy, me.id, at);
        let msg = if after <= 0.0 && before > 0.0 { format!("TACS: {} DISABLED!", sub.name()) } else { format!("TACS: {} hit ({:.0}% left).", sub.name(), after * 100.0) };
        w.note(msg, Vec3::new(0.5, 1.0, 0.8))
    })
}

pub fn tick(w: World, dt: f32) -> World {
    let w = if w.player.ap < 100.0 { w.with_player(|p| Player { ap: (p.ap + AP_REGEN * dt).min(100.0), ..p }) } else { w };
    // Drop TACS if the target dies or slips away.
    match &w.view.tacs {
        Some(t) => {
            let ok = w.player_ship().zip(w.ships.get(&t.target)).is_some_and(|(me, s)| s.system == me.system && s.body.pos.distance(me.body.pos) < TACS_RANGE * 1.3) && w.view.mode == Mode::Flight;
            if ok { w } else { close(w) }
        }
        None => w,
    }
}
