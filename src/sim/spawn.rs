//! Population control: a pure "what's missing?" query, then a fold that
//! adds it. Keeps every system lively without scripting.

use super::data::*;
use super::gen::{new_ship, spawn_asteroid};
use super::names;
use super::world::*;
use crate::fp::Pipe;
use crate::rng::Gen;
use glam::{Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Trader,
    Miner,
    Patrol,
    Pirate,
}

fn role_of(b: &Brain) -> Option<Role> {
    match b {
        Brain::Trader(_) => Some(Role::Trader),
        Brain::Miner(_) => Some(Role::Miner),
        Brain::Patrol { .. } => Some(Role::Patrol),
        Brain::Pirate { .. } => Some(Role::Pirate),
        Brain::Player => None,
    }
}

fn quota(w: &World, sys: &StarSystem, role: Role) -> usize {
    let near_drift = sys.lanes.iter().any(|&l| w.sys(l).owner == DRIFT);
    match (role, sys.owner) {
        (Role::Trader, DRIFT) => 1,
        (Role::Trader, _) => 4,
        (Role::Miner, _) => 2 * sys.fields.len(),
        (Role::Patrol, COMBINE | NAVY) => 3,
        (Role::Patrol, PROSPECTORS) => 2,
        (Role::Patrol, _) => 0,
        (Role::Pirate, DRIFT) => 4,
        (Role::Pirate, INDEPENDENT) => 2,
        (Role::Pirate, _) => usize::from(near_drift),
    }
}

fn faction_for(sys: &StarSystem, role: Role) -> FactionId {
    match (role, sys.owner) {
        (Role::Pirate, _) => DRIFT,
        (_, DRIFT) => INDEPENDENT,
        (Role::Miner, INDEPENDENT) => PROSPECTORS,
        (_, owner) => owner,
    }
}

fn class_for(g: &mut Gen, role: Role, faction: FactionId) -> ShipClass {
    match role {
        Role::Trader => *g.pick(&[ShipClass::Mule, ShipClass::Mule, ShipClass::Wren, ShipClass::Atlas]),
        Role::Miner => ShipClass::Prospector,
        Role::Patrol if faction == NAVY => *g.pick(&[ShipClass::Kestrel, ShipClass::Lancer, ShipClass::Warden, ShipClass::Warden, ShipClass::Sovereign]),
        Role::Patrol => *g.pick(&[ShipClass::Kestrel, ShipClass::Kestrel, ShipClass::Lancer, ShipClass::Warden]),
        Role::Pirate => *g.pick(&[ShipClass::Kestrel, ShipClass::Kestrel, ShipClass::Wren, ShipClass::Lancer, ShipClass::Warden]),
    }
}

fn brain_for(role: Role, at: Vec3, now: f64) -> Brain {
    match role {
        Role::Trader => Brain::Trader(TradeStage::Pick),
        Role::Miner => Brain::Miner(MineStage::Pick),
        Role::Patrol => Brain::Patrol { waypoint: at, until: now },
        Role::Pirate => Brain::Pirate { lurk: at, until: now },
    }
}

/// Where do new ships appear? At a station (or a gate, for pirates).
fn spawn_point(w: &World, sys: SysId, role: Role, g: &mut Gen) -> Vec3 {
    let stations: Vec<Vec3> = w.stations.values().filter(|s| s.system == sys && (role == Role::Pirate) == (s.kind == StationKind::Den)).map(|s| s.pos).collect();
    let gates: Vec<Vec3> = w.gates.values().filter(|gt| gt.system == sys).map(|gt| gt.pos).collect();
    let base = if !stations.is_empty() { *g.pick(&stations) } else if !gates.is_empty() { *g.pick(&gates) } else { Vec3::new(3000.0, 0.0, 0.0) };
    base + g.unit_vec3() * g.range(250.0, 450.0)
}

/// Add one ship of `role` to `sys`.
fn spawn(w: World, sys: SysId, role: Role) -> World {
    let (id, w) = w.fresh_id();
    let faction = faction_for(w.sys(sys), role);
    let rng = w.rng;
    let ((class, pos, name, yaw), rng) = rng.run(|g| (class_for(g, role, faction), spawn_point(&w, sys, role, g), names::ship(g), g.range(0.0, 6.28)));
    let s = new_ship(id, &name, class, faction, sys, Body::at(pos, Quat::from_rotation_y(yaw)), brain_for(role, pos, w.time));
    World { ships: w.ships.update(id, s), rng, ..w }
}

fn missing(w: &World) -> Vec<(SysId, Role)> {
    let roles = [Role::Trader, Role::Miner, Role::Patrol, Role::Pirate];
    w.galaxy
        .systems
        .iter()
        .flat_map(|sys| {
            roles.iter().filter_map(move |&role| {
                let have = w.ships.values().filter(|s| s.system == sys.id && role_of(&s.brain) == Some(role) && s.wanted.is_none()).count();
                (have < quota(w, sys, role)).then_some((sys.id, role))
            })
        })
        .collect()
}

fn creature_quota(kind: CreatureKind) -> usize {
    match kind {
        CreatureKind::LumenRay => 6,
        CreatureKind::VoidEel => 3,
    }
}

fn spawn_creature(w: World, sys: SysId, kind: CreatureKind) -> World {
    let (id, w) = w.fresh_id();
    let ((home, pos, phase), w) = w.roll(|g| {
        let a = g.range(0.0, 6.28);
        let home = Vec3::new(a.cos(), 0.0, a.sin()) * g.range(6_000.0, 10_000.0) + Vec3::Y * g.range(-400.0, 600.0);
        (home, home + g.unit_vec3() * 300.0, g.range(0.0, 10.0))
    });
    let c = Creature { id, kind, system: sys, body: Body::at(pos, Quat::IDENTITY), health: 300.0, phase, home, wander: home, fear: 0.0 };
    World { creatures: w.creatures.update(id, c), ..w }
}

fn missing_creatures(w: &World) -> Vec<(SysId, CreatureKind)> {
    w.galaxy
        .systems
        .iter()
        .filter_map(|sys| sys.fauna.map(|k| (sys.id, k)))
        .filter(|&(sys, k)| w.creatures.values().filter(|c| c.system == sys).count() < creature_quota(k))
        .collect()
}

fn missing_rocks(w: &World) -> Vec<usize> {
    (0..w.galaxy.fields.len()).filter(|&fi| w.asteroids.values().filter(|a| a.field == fi).count() < w.galaxy.fields[fi].count).collect()
}

fn regrow_rock(w: World, field: usize) -> World {
    let (id, w) = w.fresh_id();
    let galaxy = w.galaxy.clone();
    let (rock, w) = w.roll(|g| spawn_asteroid(g, id, field, &galaxy.fields[field]));
    World { asteroids: w.asteroids.update(id, rock), ..w }
}

/// Fill one missing slot per (system, role) — gentle, continuous repopulation.
pub fn populate(w: World, dt: f32) -> World {
    let t = w.timers.spawn + dt;
    if t < 8.0 {
        return World { timers: Timers { spawn: t, ..w.timers }, ..w };
    }
    let w = World { timers: Timers { spawn: 0.0, ..w.timers }, ..w };
    let ships = missing(&w);
    let beasts = missing_creatures(&w);
    let here = w.here();
    // Rocks regrow slowly, and never in front of the player.
    let rocks: Vec<usize> = missing_rocks(&w).into_iter().filter(|&f| w.galaxy.fields[f].system != here).collect();
    w.fold_in(ships, |w, (s, r)| spawn(w, s, r)).fold_in(beasts, |w, (s, k)| spawn_creature(w, s, k)).fold_in(rocks, regrow_rock)
}

/// At world creation: fill every quota completely.
pub fn populate_all(w: World) -> World {
    (0..8).fold(w, |w, _| {
        let ships = missing(&w);
        let beasts = missing_creatures(&w);
        w.fold_in(ships, |w, (s, r)| spawn(w, s, r)).fold_in(beasts, |w, (s, k)| spawn_creature(w, s, k))
    })
    .pipe(|w| World { timers: Timers::default(), ..w })
}
