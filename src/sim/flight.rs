//! Flight model: `Ship -> Ship`, with flight-assist that chases a desired
//! velocity. Also crew-derived stat modifiers and collision push-out.

use super::data::*;
use super::world::*;
use crate::fp::{damp, map_vals};
use glam::{Quat, Vec3};

// DECISION speed-modes [inferred]: Three speeds: normal, boost at 2.2x, and cruise at 9x with turning cut to 45%.
//   why: cruise crosses a system quickly but can't dogfight; boost is the combat burst.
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

fn fly_ship(st: &ShipStats, repair: f32, s: Ship, dt: f32) -> Ship {
    let c = s.controls;
    // DECISION crippled-drive [deliberate]: A shot-out drive allows no boost or cruise and only 35% of normal speed.
    //   why: shooting out engines (via TACS) strands a ship, so it can't run.
    // A shot-out drive limps: no boost, no cruise, a third of the thrust.
    let crippled = s.subsys[0] <= 0.0;
    let c = if crippled { Controls { boost: false, cruise: false, ..c } } else { c };
    let speed_mult = if c.cruise { CRUISE_MULT } else if c.boost { BOOST_MULT } else { 1.0 } * if crippled { 0.35 } else { 1.0 };
    let turn_mult = if c.cruise { 0.45 } else { 1.0 };

    // Rotation: spin eases toward the requested rate.
    let want_spin = c.turn.clamp(Vec3::splat(-1.0), Vec3::splat(1.0)) * Vec3::new(st.turn, st.turn, st.turn * 1.4) * turn_mult;
    // The player's helm answers a little quicker than an NPC's.
    let spin = s.body.spin.lerp(want_spin, damp(if s.is_player() { 10.0 } else { 6.0 }, dt));
    let rot = (s.body.rot * Quat::from_euler(glam::EulerRot::YXZ, spin.y * dt, spin.x * dt, spin.z * dt)).normalize();

    // DECISION flight-assist [deliberate]: Flight is assisted: the ship steers its velocity toward the one the stick commands, rather than Newtonian thrust. Strafing and vertical thrust run at half power, and the assist brakes four times harder than it accelerates.
    //   why: arcade-readable flight that still drifts a little; braking hard makes leaving cruise snappy.
    //   alt: full Newtonian flight with an optional assist toggle.
    // Translation: flight assist steers velocity toward the commanded one.
    let thrust = c.thrust.clamp(Vec3::splat(-1.0), Vec3::splat(1.0)) * Vec3::new(0.5, 0.5, 1.0);
    let want_vel = rot * thrust * st.speed * speed_mult;
    let accel = st.accel * speed_mult.sqrt() * if c.cruise { 2.5 } else { 1.0 };
    // Flight assist fires retros hard when shedding speed (e.g. leaving cruise).
    let braking = want_vel.length_squared() < s.body.vel.length_squared();
    let accel = if braking { accel.max(st.accel * 4.0) } else { accel };
    let vel = s.body.vel + (want_vel - s.body.vel).clamp_length_max(accel * dt);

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
        hull: if calm > 6.0 { (s.hull + repair * dt).min(st.hull) } else { s.hull },
        // Damage-control crews bring subsystems back once the shooting stops.
        subsys: if calm > 8.0 { s.subsys.map(|x| (x + 0.04 * dt).min(1.0)) } else { s.subsys },
        throttle: (thrust.z.abs() * speed_mult).max(vel.length() / (st.speed * 4.0)).min(6.0),
        calm,
        ..s
    }
}

// DECISION soft-collisions [inferred]: Ships are pushed out of stations, nearby big asteroids, planets and the star, bouncing off with a little rebound; they take no collision damage, and ships never collide with each other.
//   why: no frustrating crash deaths, and no cost of testing every ship against every other.
/// Keep ships out of stations and big rocks: a soft push along the normal.
fn collide(w: &World, s: Ship) -> Ship {
    let (sys, here) = (s.system, s.body.pos);
    let obstacles: Vec<(Vec3, f32)> = w
        .stations
        .values()
        .filter(|st| st.system == sys)
        .map(|st| (st.pos, STATION_RADIUS * 0.8))
        .chain(w.asteroids.values().filter(|a| a.system == sys && a.pos.distance_squared(here) < 160.0 * 160.0).map(|a| (a.pos, a.radius * 0.9)))
        .chain(std::iter::once((Vec3::ZERO, w.sys(sys).star.radius)))
        .chain(w.sys(sys).planets.iter().map(|p| (p.pos(w.time), p.radius)))
        .collect();
    let r = s.stats().radius;
    obstacles.into_iter().fold(s, |s, (c, rad)| {
        let d = s.body.pos - c;
        let min = rad + r;
        let dist = d.length();
        if dist >= min || dist < 1e-3 {
            return s;
        }
        let n = d / dist;
        let vn = s.body.vel.dot(n).min(0.0);
        Ship { body: Body { pos: c + n * min, vel: s.body.vel - n * vn * 1.3, ..s.body }, ..s }
    })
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
    let ships = map_vals(w.ships.clone(), |&id, s| {
        if Some(id) == docked {
            return s;
        }
        let st = effective_stats(&w, &s);
        let s = fly_ship(&st, if s.is_player() { repair } else { 0.0 }, s, dt);
        collide(&w, s)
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
