//! Flight model: `Ship -> Ship`, with flight-assist that chases a desired
//! velocity. Also crew-derived stat modifiers and collision push-out.

use super::data::*;
use super::world::*;
use crate::fp::{damp, map_vals};
use glam::{Quat, Vec3};
use std::collections::BTreeMap;

crate::tweaks! {
    pub struct Tweaks {}
}

// DECISION speed-modes [deliberate]: NPCs have three speeds: normal, boost at 2.2x, and cruise at 9x with turning cut to 45%. The player has no cruise (long trips are warps) and boosts only with a lit afterburner module, at the same 2.2x.
//   why: the player asked to drop cruise for EVE-style warp, with speed boosts as hotbar modules; NPC traffic keeps its old travel speeds.
pub const CRUISE_MULT: f32 = 9.0;
pub const BOOST_MULT: f32 = 2.2;

// DECISION crew-perks [inferred]: Crew only serve the player. Each point of skill adds: pilot +4% speed, turn and acceleration; gunner +6% damage; engineer +10% flux dissipation and out-of-combat hull repair; prospector +12% mining.
//   why: hiring crew is a player progression path; NPCs get their stats from the hull alone.
/// Stats after crew perks (crew only serve the player).
pub fn effective_stats(w: &World, s: &Ship) -> ShipStats {
    let base = s.stats();
    if !s.is_player() {
        return base;
    }
    let p = &w.player;
    let pilot = 1.0 + 0.04 * p.crew_skill(CrewRole::Pilot);
    ShipStats {
        speed: base.speed * pilot,
        turn: base.turn * pilot,
        accel: base.accel * pilot,
        gunnery: base.gunnery * (1.0 + 0.06 * p.crew_skill(CrewRole::Gunner)),
        flux_diss: base.flux_diss * (1.0 + 0.10 * p.crew_skill(CrewRole::Engineer)),
        mining: base.mining * (1.0 + 0.12 * p.crew_skill(CrewRole::Prospector)),
        ..base
    }
}

/// Is the ship's afterburner lit?
pub fn burning(s: &Ship) -> bool {
    s.active.iter().any(|(a, _)| matches!(a, Ability::Module(i) if s.modules.get(*i as usize) == Some(&ModuleKind::Afterburner)))
}

/// The top speed the player's helm answers to right now: the drive's,
/// raised by a lit afterburner, cut by a shot-out drive or a web. The
/// throttle is a share of this.
pub fn player_top(w: &World, s: &Ship) -> f32 {
    let crippled = s.broken(Subsystem::Engines);
    let boost = burning(s) && !crippled;
    effective_stats(w, s).speed * if boost { BOOST_MULT } else { 1.0 } * if crippled { 0.35 } else { 1.0 } * s.webbed
}

// DECISION space-friction [deliberate]: Space here behaves a little like water: a ship with nothing pushing it slows by 0.4 m/s² + 3% of its speed a second + its speed squared over 300 m. Like a boat it sheds speed fast when fast and glides a long way when slow: from 100 m/s it halves in 2.6 s, is down to 10 m/s after 15 s and stops after about 32 s and 540 m; out of a 220 m/s boost it halves in 1.3 s. It's the same for every ship, and it's the only thing that slows one down.
//   why: the player wanted braking to come from space friction, not the thrusters, and asked for it to be like a boat's drag but somewhat weaker.
//   alt: a single exponential rate (one speed-independent friction).
/// Space friction's deceleration (m/s²) at speed `v`.
pub fn drag(v: f32) -> f32 {
    let v = v.abs();
    0.4 + 0.03 * v + v * v / 300.0
}

/// The fastest a ship can be going and still have space friction stop it
/// within `d` metres.
pub fn stop_speed(d: f32) -> f32 {
    use std::sync::OnceLock;
    // Stopping distance from each whole m/s up to 2000.
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut out = vec![0.0f32];
        let mut dist = 0.0f32;
        for v in 1..=2000 {
            // d(dist)/dv = v / drag(v), by the midpoint rule.
            let m = v as f32 - 0.5;
            dist += m / drag(m);
            out.push(dist);
        }
        out
    });
    let d = d.max(0.0);
    let i = t.partition_point(|&x| x <= d);
    if i >= t.len() {
        return 2000.0;
    }
    let (a, b) = (t[i - 1], t[i]);
    (i - 1) as f32 + (d - a) / (b - a).max(1e-6)
}

/// Eased warp progress, and its rate, at `u` in 0..1: quick to build, long
/// to settle.
fn warp_curve(u: f32) -> (f32, f32) {
    let u = u.clamp(0.0, 1.0);
    (u * u * u * (u * (u * 6.0 - 15.0) + 10.0), 30.0 * u * u * (u - 1.0) * (u - 1.0))
}

// DECISION warp-timing [deliberate]: A warp takes 2.5 s plus 1.6 s per e-fold of distance over 2 km (about 4 s for 3 km, 7 s for 30 km, 10 s for 200 km), on a smootherstep curve. Before it the ship must point within 6 degrees of the destination at 75% of top speed; after it, it drops out at a quarter of top speed.
//   why: EVE's align-then-warp rhythm, scaled to this game's system sizes; long trips take seconds, not minutes, without a cruise mode.
// DECISION warp-charge [deliberate]: The warp drive's light builds while the ship aligns (with how close its nose is to the line and how near it is to warp speed), peaks as it enters warp and dies away in the first moments of the jump; in warp itself the ship shows no glow or trails.
//   why: the player wanted the warp light before the warp, as the drive spools up, not during it.
/// How charged the warp drive looks, 0 to 1.
pub fn warp_charge(s: &Ship) -> f32 {
    match s.warp {
        Some(Warp { to, stage: WarpStage::Align }) => {
            let st = s.stats();
            let dir = (to - s.body.pos).normalize_or_zero();
            let aim = ((s.body.forward().dot(dir) - 0.9) / (0.9945 - 0.9)).clamp(0.0, 1.0);
            let speed = (s.body.vel.dot(s.body.forward()) / (st.speed * 0.75)).clamp(0.0, 1.0);
            (aim * speed).powf(1.5)
        }
        Some(Warp { stage: WarpStage::Warp { t, .. }, .. }) => (1.0 - t / 0.35).max(0.0),
        None => 0.0,
    }
}

pub fn warp_time(d: f32) -> f32 {
    2.5 + 1.6 * (1.0 + d / 2_000.0).ln()
}

fn fly_ship(st: &ShipStats, repair: f32, s: Ship, dt: f32) -> Ship {
    // In warp proper the drive is out of the pilot's hands.
    if let Some(Warp { to, stage: WarpStage::Warp { from, t, dur } }) = s.warp {
        let t = t + dt;
        let (k, rate) = warp_curve(t / dur);
        let dir = (to - from).normalize_or(s.body.forward());
        let rot = Quat::from_rotation_arc(Vec3::NEG_Z, dir);
        let rot = s.body.rot.slerp(rot, damp(6.0, dt)).normalize();
        if t >= dur {
            let body = Body { pos: to, vel: dir * st.speed * 0.25, rot, spin: Vec3::ZERO };
            return Ship { body, warp: None, throttle: 0.0, ..s };
        }
        let body = Body { pos: from + (to - from) * k, vel: (to - from) * rate / dur, rot, spin: Vec3::ZERO };
        return Ship { body, warp: Some(Warp { to, stage: WarpStage::Warp { from, t, dur } }), throttle: 1.0, ..s };
    }
    let aligning = matches!(s.warp, Some(Warp { stage: WarpStage::Align, .. }));
    let c = match s.warp {
        Some(Warp { to, .. }) if aligning => Controls { thrust: Vec3::NEG_Z, turn: super::ai::face(&s.body, to - s.body.pos), brake: false, cruise: false, ..s.controls },
        _ => s.controls,
    };
    // DECISION crippled-drive [deliberate]: A shot-out drive allows no boost or cruise and only 35% of normal speed.
    //   why: shooting out engines (via TACS) strands a ship, so it can't run.
    // A shot-out drive limps: no boost, no cruise, a third of the thrust.
    let crippled = s.broken(Subsystem::Engines);
    // The player's boost is the afterburner module; NPC pilots boost as before.
    let boost = if s.is_player() { burning(&s) } else { c.boost };
    let c = Controls { boost: boost && !crippled, cruise: c.cruise && !crippled && !s.is_player(), ..c };
    let speed_mult = if c.cruise { CRUISE_MULT } else if c.boost { BOOST_MULT } else { 1.0 } * if crippled { 0.35 } else { 1.0 } * s.webbed;
    let turn_mult = if c.cruise { 0.45 } else { 1.0 };

    // Rotation: spin eases toward the requested rate.
    let want_spin = c.turn.clamp(Vec3::splat(-1.0), Vec3::splat(1.0)) * Vec3::new(st.turn, st.turn, st.turn * 1.4) * turn_mult;
    // DECISION spin-coast [deliberate]: The helm spins a ship up quickly (rate 10 a second for the player, 6 for NPCs), and stops it as quickly when you steer the other way; let go of an axis and the spin dies away slowly instead (rate 1.6, about 0.6 s), as a little rotational friction.
    //   why: the player asked for less space friction, rotation included, so turns carry on a moment after you let go.
    // The player's helm answers a little quicker than an NPC's.
    let helm = if s.is_player() { 10.0 } else { 6.0 };
    let axis = |have: f32, want: f32| {
        let k = if want == 0.0 { 1.6 } else { helm };
        have + (want - have) * damp(k, dt)
    };
    let spin = Vec3::new(axis(s.body.spin.x, want_spin.x), axis(s.body.spin.y, want_spin.y), axis(s.body.spin.z, want_spin.z));
    let rot = (s.body.rot * Quat::from_euler(glam::EulerRot::YXZ, spin.y * dt, spin.x * dt, spin.z * dt)).normalize();

    // DECISION flight-assist [deliberate]: Ships thrust only forward along the keel (no strafing, no lift, no reverse) and their velocity follows the nose: sideslip, and any drift backwards, is bled off by the assist at 1.5x the drive's acceleration. With the throttle open, the drive pushes up to the commanded speed. Nothing pushes a ship slower: pulling back on the throttle, S, the throttle at zero and dropping out of a boost all leave it to space friction (see space-friction).
    //   why: EVE-like flight that carves turns; the player asked for no sideways, vertical or backwards movement, and said that braking isn't the thrusters' job but space friction's.
    //   alt: brakes shedding speed at 2.5x the drive's acceleration (4x over top speed), with coasting losing 1.5% a second (the previous model).
    // Translation: thrust along the keel only; velocity follows the nose.
    let fwd = rot * Vec3::NEG_Z;
    let throttle = c.thrust.z.clamp(-1.0, 1.0);
    let brake = c.brake || throttle > 0.0;
    let thrust = Vec3::new(0.0, 0.0, throttle.min(0.0));
    let accel = st.accel * speed_mult.sqrt() * if c.cruise { 2.5 } else { 1.0 };
    let along = s.body.vel.dot(fwd);
    // Sideslip bleeds off, so the velocity swings round with the nose.
    let slip = s.body.vel - fwd * along;
    let slip = slip - slip.clamp_length_max(st.accel * 1.5 * dt);
    // Nor does a ship drift tail-first for long.
    let along = if along < 0.0 { (along + st.accel * 1.5 * dt).min(0.0) } else { along };
    let top = st.speed * speed_mult;
    let want = if brake { 0.0 } else { -thrust.z * top };
    let along = if along > want { (along - drag(along) * dt).max(want) } else { (along + accel * dt).min(want) };
    let vel = fwd * along + slip;
    // Aligned and up to speed: into warp.
    let warp = match s.warp {
        Some(Warp { to, .. }) if aligning && !s.pinned => {
            let dir = (to - s.body.pos).normalize_or_zero();
            if fwd.dot(dir) > 0.9945 && along >= st.speed * 0.75 * s.webbed.min(1.0) {
                let d = to.distance(s.body.pos);
                Some(Warp { to, stage: WarpStage::Warp { from: s.body.pos, t: 0.0, dur: warp_time(d) } })
            } else {
                s.warp
            }
        }
        Some(_) if aligning => None,
        w => w,
    };
    let calm = s.calm + dt;
    // DECISION flux-dissipation [deliberate]: Flux drains continuously: at 60% speed with shields up, and three times faster while venting, but a venting ship can't raise shields.
    //   why: venting is a gamble that trades defence for recovery, as in Starsector.
    // Flux: shed continuously, slower behind raised shields, fast when venting.
    let overload = (s.overload - dt).max(0.0);
    let venting = (s.venting || (c.vent && s.flux > 0.0)) && overload <= 0.0;
    let diss = st.flux_diss * if venting { 3.0 } else if s.shield_up { 0.6 } else { 1.0 };
    let flux = (s.flux - diss * dt).max(0.0);
    Ship {
        body: Body { pos: s.body.pos + vel * dt, vel, rot, spin },
        flux,
        venting: venting && flux > 0.0,
        overload,
        shield_up: c.shield && overload <= 0.0 && !venting,
        mounts: s.mounts.iter().map(|m| Mount { cooldown: (m.cooldown - dt).max(0.0), ..*m }).collect(),
        // DECISION out-of-combat-repair [inferred]: After 6 s without taking damage, the player's hull repairs itself only if there are engineers aboard. After 8 s, every ship's subsystems come back at 4% a second.
        //   why: subsystem damage is a fight-local effect; hull damage is meant to persist unless you invest in crew.
        hull: if calm > 6.0 && !s.is_derelict() { (s.hull + repair * dt).min(st.hull) } else { s.hull },
        // Damage-control crews bring subsystems back once the shooting stops (unless derelict).
        subsys: if calm > 8.0 && !s.is_derelict() { s.subsys.map(|x| (x + 0.04 * dt).min(1.0)) } else { s.subsys },
        throttle: if brake { 0.0 } else { (thrust.z.abs() * speed_mult).min(6.0) },
        calm,
        warp,
        ..s
    }
}

// DECISION soft-collisions [deliberate]: Collisions with big things are soft, EVE-style: anything overlapping a station, a planet, the star or another ship is pushed apart by a spring that grows with the overlap and eased out of it (and the closing speed is damped away), so ships bump and slide off rather than stop dead. Ships shove each other in proportion to their mass (radius cubed). A ship more than 40% of the way in (or 60 m, for big things) is put back on that line. No collision damage.
//   why: the player asked for EVE-like soft collisions; bumps read as physical without ever trapping or killing you.
//   alt: hard push-out with a rebound and no ship-to-ship contact (the earlier model).
/// One soft contact: push `s` out of a sphere at `c` (radius `rad`), with
/// `share` of the shove (1 for immovable things).
fn bump(s: Ship, c: Vec3, rad: f32, share: f32, dt: f32) -> Ship {
    let r = s.stats().radius;
    let d = s.body.pos - c;
    let min = rad + r;
    let dist = d.length();
    if dist >= min || dist < 1e-3 {
        return s;
    }
    let n = d / dist;
    let over = min - dist;
    // Spring out, harder the deeper it goes; damp the closing speed.
    let push = (20.0 + 700.0 * over / min + 4.0 * over).min(600.0) * share * dt;
    let closing = s.body.vel.dot(n).min(0.0);
    let vel = s.body.vel - n * closing * (1.0 - (-8.0 * share * dt).exp()) + n * push;
    // Ease out of the overlap too: the assist's slip grip would otherwise eat
    // a sideways shove.
    let pos = s.body.pos + n * over * (1.0 - (-4.0 * share * dt).exp());
    let limit = (min * 0.4).min(60.0);
    let pos = if (pos - c).length() < min - limit { c + n * (min - limit) } else { pos };
    Ship { body: Body { pos, vel, ..s.body }, ..s }
}

/// Everything big and solid in a system that ships bump off softly
/// (centre, radius).
fn obstacles(w: &World, sys: SysId) -> Vec<(Vec3, f32)> {
    w.stations
        .values()
        .filter(|st| st.system == sys)
        .map(|st| (st.pos, STATION_RADIUS * 0.8))
        .chain(std::iter::once((Vec3::ZERO, w.sys(sys).star.radius)))
        .chain(w.sys(sys).planets.iter().map(|p| (p.pos(w.time), p.radius)))
        .collect()
}

// DECISION rock-collisions [deliberate]: Asteroids, and the rubble filling their fields, are hard: a ship touching one is put back on its surface (the rock's real shape, not a bounding ball) and loses the speed it had into it, keeping the rest, so it slides along. Ships, stations, planets and the star stay soft bumps.
//   why: the player flew straight through rocks; a rock you can see should stop you.
/// Where `p` (a ball of radius `rs`) touches something hard: the point it
/// must be put back to, and the surface normal there.
type Touch = (Vec3, Vec3);

/// Touching asteroid `a`?
fn touch_rock(a: &Asteroid, time: f64, p: Vec3, rs: f32) -> Option<Touch> {
    let d = p - a.pos;
    let dist = d.length();
    if dist >= a.radius + rs || dist < 1e-3 {
        return None;
    }
    let rot = a.rot(time);
    let form = crate::content::structures::rock_form(a.variant);
    let local = rot.inverse() * (d / dist);
    let at = |n: Vec3| n * form.surface(n) * a.radius;
    let s = at(local);
    let reach = s.length() + rs;
    if dist >= reach {
        return None;
    }
    // The surface's normal there, from two nearby points on it.
    let t1 = local.any_orthonormal_vector();
    let t2 = local.cross(t1);
    let e = 0.06;
    let n = (at((local + t1 * e).normalize()) - s).cross(at((local + t2 * e).normalize()) - s).normalize_or(local);
    let n = if n.dot(local) < 0.0 { -n } else { n };
    Some((a.pos + d / dist * reach, (rot * n).normalize()))
}

/// Touching any rock of a field's rubble near `p`?
fn touch_rubble(w: &World, sys: SysId, p: Vec3, rs: f32) -> Vec<Touch> {
    w.sys(sys)
        .fields
        .iter()
        .filter(|&&fi| w.galaxy.fields[fi].center.distance(p) < w.galaxy.fields[fi].radius * 1.2 + 250.0)
        .flat_map(|&fi| {
            let f = &w.galaxy.fields[fi];
            (0..RUBBLE_PER_FIELD).filter_map(move |k| {
                let (c, rot) = rubble(f, fi, k, w.time);
                (c.distance_squared(p) < (190.0 + rs) * (190.0 + rs)).then_some((k, c, rot))
            })
        })
        .flat_map(|(k, c, rot)| {
            let local = rot.inverse() * (p - c);
            crate::content::structures::debris_layout((k % 4) as u8).into_iter().filter_map(move |pb| {
                let d = local - pb.at;
                let reach = pb.solid() + rs;
                let dist = d.length();
                (dist < reach && dist > 1e-3).then(|| {
                    let n = rot * (d / dist);
                    (c + rot * pb.at + n * reach, n)
                })
            })
        })
        .collect()
}

/// Put a ship back outside a hard surface, keeping its slide along it.
fn rebound(s: Ship, (to, n): Touch) -> Ship {
    let into = s.body.vel.dot(n).min(0.0);
    Ship { body: Body { pos: to, vel: s.body.vel - n * into * 1.1, ..s.body }, ..s }
}

/// Ships by system, for ship-to-ship bumps: (id, position, radius).
type Crowd = BTreeMap<SysId, Vec<(Id, Vec3, f32)>>;

fn crowd(w: &World, skip: Option<Id>) -> Crowd {
    w.ships.values().filter(|s| Some(s.id) != skip).fold(Crowd::new(), |mut m, s| {
        m.entry(s.system).or_default().push((s.id, s.body.pos, s.stats().radius));
        m
    })
}

fn collide(w: &World, crowd: &Crowd, s: Ship, dt: f32) -> Ship {
    let (sys, here, r) = (s.system, s.body.pos, s.stats().radius);
    let s = obstacles(w, sys).into_iter().fold(s, |s, (c, rad)| bump(s, c, rad, 1.0, dt));
    let s = w.asteroids.values().filter(|a| a.system == sys && a.pos.distance_squared(here) < (a.radius + r) * (a.radius + r)).fold(s, |s, a| match touch_rock(a, w.time, s.body.pos, r) {
        Some(t) => rebound(s, t),
        None => s,
    });
    let s = touch_rubble(w, sys, s.body.pos, r).into_iter().fold(s, rebound);
    let me = s.id;
    let mass = |x: f32| x * x * x;
    crowd.get(&sys).into_iter().flatten().filter(|(id, p, ro)| *id != me && p.distance_squared(here) < (r + ro) * (r + ro)).fold(s, |s, &(_, p, ro)| {
        let share = mass(ro) / (mass(ro) + mass(r));
        bump(s, p, ro, share, dt)
    })
}

/// Where `s` will be over the next `secs` seconds, sampled every `every`
/// seconds, flying the real flight model: `steer` gives the controls at each
/// moment (an autopilot's), or `None` to hold the ones it has now.
pub fn predict(w: &World, s: &Ship, secs: f32, every: f32, steer: &dyn Fn(&Ship) -> Option<Controls>) -> Vec<Body> {
    let st = effective_stats(w, s);
    // The sim's own fixed step, so the prediction is the flight it will fly.
    let dt = 1.0 / 60.0;
    let per = (every / dt).round().max(1.0) as usize;
    let steps = (secs / dt).round() as usize;
    // Only what flight reads; skip the rest of the ship's state.
    let mut sh = Ship { mounts: vec![], ..s.clone() };
    let mut out = Vec::with_capacity(steps / per + 1);
    for k in 1..=steps {
        if let Some(c) = steer(&sh) {
            sh.controls = Controls { fire: false, fire2: false, ..c };
        }
        sh = fly_ship(&st, 0.0, sh, dt);
        if k % per == 0 {
            out.push(sh.body);
        }
    }
    out
}

/// Begin aligning `id` for a warp to `to`. Errors say why it can't.
pub fn start_warp(w: &World, id: Id, to: Vec3) -> Result<Ship, &'static str> {
    let s = w.ships.get(&id).ok_or("No ship.")?;
    if s.pinned {
        return Err("Warp drive disrupted!");
    }
    if s.broken(Subsystem::Engines) {
        return Err("Drive offline: can't warp.");
    }
    if to.distance(s.body.pos) < WARP_MIN {
        return Err("Too close to warp.");
    }
    Ok(Ship { warp: Some(Warp { to, stage: WarpStage::Align }), ..s.clone() })
}

pub fn fly(w: World, dt: f32) -> World {
    // DECISION world-runs-while-docked [inferred]: The universe keeps running while you're docked or in menus; only your own ship is frozen in place.
    //   why: the galaxy is meant to feel alive; you can't pause it by opening a menu.
    let docked = match w.view.mode {
        Mode::Docked { .. } | Mode::Dead { .. } => Some(w.player.ship),
        _ => None,
    };
    let repair = 0.5 * w.player.crew_skill(CrewRole::Engineer);
    // Every ship integrates against the same snapshot (`&w`: collisions,
    // stats), so this copies the ships once per step.
    let crowd = crowd(&w, docked);
    let ships = map_vals(w.ships.clone(), |&id, s| {
        if Some(id) == docked {
            return s;
        }
        let st = effective_stats(&w, &s);
        let s = fly_ship(&st, if s.is_player() { repair } else { 0.0 }, s, dt);
        if s.warp.is_some_and(|wp| matches!(wp.stage, WarpStage::Warp { .. })) {
            return s;
        }
        collide(&w, &crowd, s, dt)
    });
    World { ships, ..w }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::gen::new_ship;

    #[test]
    fn full_throttle_approaches_top_speed_forward() {
        let s = new_ship(1, "t", DesignKey { faction: FactionId(7), role: Role::Fighter, tier: 1, seed: 3 }, SysId(0), Body::default(), Brain::Player);
        let s = Ship { controls: Controls { thrust: Vec3::NEG_Z, ..Default::default() }, ..s };
        let st = s.stats();
        let s = (0..600).fold(s, |s, _| fly_ship(&st, 0.0, s, 1.0 / 60.0));
        assert!((s.body.vel.length() - st.speed).abs() < 1.0);
        assert!(s.body.vel.normalize().dot(Vec3::NEG_Z) > 0.999);
    }
}
