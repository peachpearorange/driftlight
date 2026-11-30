//! Population control: a pure "what's missing?" query, then a fold that
//! adds it. Keeps every system lively without scripting.

use crate::fp::MapExt;
use super::data::*;
use super::design::catalog;
use super::gen::{new_ship, spawn_asteroid};
use super::names;
use super::world::*;
use crate::fp::Pipe;
use crate::rng::Gen;
use glam::{Quat, Vec3};

crate::tweaks! {
    pub struct Tweaks {}
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Job {
    Trader,
    Miner,
    Patrol,
    Pirate,
}

fn role_of(b: &Brain) -> Option<Job> {
    match b {
        Brain::Trader(_) => Some(Job::Trader),
        Brain::Miner(_) => Some(Job::Miner),
        Brain::Patrol { .. } => Some(Job::Patrol),
        Brain::Pirate { .. } => Some(Job::Pirate),
        Brain::Player | Brain::Escort { .. } | Brain::Guard { .. } | Brain::Assault { .. } | Brain::Raider { .. } | Brain::Derelict => None,
    }
}

// DECISION traffic-quotas [inferred]: Each system keeps a quota of traffic set by its owner: 4 traders (5 under traders, 1 in pirate space), 2 miners per asteroid field, 2 or 3 patrols in lawful space, and 4 pirates in pirate space, 2 in independent space and 1 next to pirate space.
//   why: the owner's temperament shows in who you meet there.
fn quota(w: &World, sys: &StarSystem, role: Job) -> usize {
    let near_pirates = sys.lanes.iter().any(|&l| w.sys(l).owner.is_pirate());
    let ethos = if sys.owner == INDEPENDENT { None } else { Some(sys.owner.ethos()) };
    match (role, ethos) {
        (Job::Trader, Some(Ethos::Pirate)) => 1,
        (Job::Trader, Some(Ethos::Mercantile)) => 5,
        (Job::Trader, _) => 4,
        (Job::Miner, _) => 2 * sys.fields.len(),
        (Job::Patrol, Some(Ethos::Military | Ethos::Mercantile)) => 3,
        (Job::Patrol, Some(Ethos::Industrial | Ethos::Collective)) => 2,
        (Job::Patrol, _) => 0,
        (Job::Pirate, Some(Ethos::Pirate)) => 4,
        (Job::Pirate, None) => 2,
        (Job::Pirate, _) => usize::from(near_pirates),
    }
}

// DECISION who-flies-where [inferred]: Pirates come from whoever raids that system; traders, miners and patrols fly the owner's flag, except in pirate space (independents) and independent space, where the industrial faction mines.
fn faction_for(w: &World, sys: &StarSystem, role: Job) -> FactionId {
    match role {
        Job::Pirate => w.galaxy.pirates_near(sys.id),
        _ if sys.owner.is_pirate() => INDEPENDENT,
        Job::Miner if sys.owner == INDEPENDENT => w.galaxy.with_ethos(Ethos::Industrial).next().unwrap_or(INDEPENDENT),
        _ => sys.owner,
    }
}

/// Pick a hull from the faction's current catalogue for the job.
fn design_for(g: &mut Gen, role: Job, faction: FactionId, generation: u32) -> DesignKey {
    let military = faction != INDEPENDENT && faction.ethos() == Ethos::Military;
    let (r, tier) = match role {
        Job::Trader => (*g.pick(&[Role::Hauler, Role::Hauler, Role::Courier, Role::Hauler]), *g.pick(&[0u8, 1, 1, 2])),
        Job::Miner => (Role::Miner, *g.pick(&[0u8, 1, 1, 2])),
        Job::Patrol if military => (*g.pick(&[Role::Fighter, Role::Gunship, Role::Gunship, Role::Gunship, Role::Capital]), *g.pick(&[0u8, 1, 1, 2])),
        Job::Patrol => (*g.pick(&[Role::Fighter, Role::Fighter, Role::Gunship, Role::Gunship]), *g.pick(&[0u8, 1, 1])),
        Job::Pirate => (*g.pick(&[Role::Fighter, Role::Fighter, Role::Courier, Role::Gunship, Role::Gunship]), *g.pick(&[0u8, 0, 1, 1, 2])),
    };
    let r = if faction.get().builds(r) { r } else { Role::Gunship };
    // DECISION mixed-generations [inferred]: 70% of new ships fly the current generation's designs and 30% the previous one.
    //   why: old models fade out gradually rather than vanishing.
    // Mostly this generation's hulls, some from the last one still flying.
    let gen = if g.chance(0.3) { generation.saturating_sub(1) } else { generation };
    *g.pick(&catalog(faction, r, tier, gen, 3))
}

fn brain_for(role: Job, at: Vec3, now: f64) -> Brain {
    match role {
        Job::Trader => Brain::Trader(TradeStage::Pick),
        Job::Miner => Brain::Miner(MineStage::Pick),
        Job::Patrol => Brain::Patrol { waypoint: at, until: now },
        Job::Pirate => Brain::Pirate { lurk: at, until: now },
    }
}

// DECISION spawn-points [inferred]: New lawful ships launch from a station and new pirates from a den, or from a gate if the system has none.
//   why: ships come from somewhere; nothing pops into existence in open space.
/// Where do new ships appear? At a station (or a gate, for pirates).
fn spawn_point(w: &World, sys: SysId, role: Job, g: &mut Gen) -> Vec3 {
    let stations: Vec<Vec3> = w.stations.values().filter(|s| s.system == sys && (role == Job::Pirate) == (s.kind == StationKind::Den)).map(|s| s.pos).collect();
    let gates: Vec<Vec3> = w.gates.values().filter(|gt| gt.system == sys).map(|gt| gt.pos).collect();
    let base = if !stations.is_empty() { *g.pick(&stations) } else if !gates.is_empty() { *g.pick(&gates) } else { Vec3::new(3000.0, 0.0, 0.0) };
    base + g.unit_vec3() * g.range(250.0, 450.0)
}

/// Add one ship of `role` to `sys`.
fn spawn(w: World, sys: SysId, role: Job) -> World {
    let (id, w) = w.fresh_id();
    let faction = faction_for(&w, w.sys(sys), role);
    let rng = w.rng;
    let generation = w.generation();
    let ((design, pos, name, yaw), rng) = rng.run(|g| (design_for(g, role, faction, generation), spawn_point(&w, sys, role, g), names::ship(g), g.range(0.0, 6.28)));
    let w = World { rng, ..w };
    // DECISION squads [inferred]: Patrols always fly with 1 to 3 escorts; half of pirate spawns bring 1 or 2. One pirate in twenty is legendary.
    // Warships travel in squads: a leader and a few escorts in formation.
    let ((escorts, legend), w) = w.roll(|g| {
        let n = match role {
            Job::Patrol => g.int(1, 3),
            Job::Pirate if g.chance(0.5) => g.int(1, 2),
            _ => 0,
        };
        let escorts: Vec<DesignKey> = (0..n).map(|_| design_for(g, Job::Pirate, faction, generation)).map(|d| if d.role == Role::Courier { DesignKey { role: Role::Fighter, ..d } } else { d }).filter(|d| faction.get().builds(d.role)).collect();
        let legend = (role == Job::Pirate && g.chance(0.05)).then(|| *g.pick(&LegendFx::ALL));
        (escorts, legend)
    });
    let rot = Quat::from_rotation_y(yaw);
    let w = if escorts.is_empty() {
        let s = new_ship(id, &name, design, sys, Body::at(pos, rot), brain_for(role, pos, w.time));
        World { ships: w.ships.update(id, s), ..w }
    } else {
        // The squad gets fresh ids; `id` stays unused.
        let brain = brain_for(role, pos, w.time);
        super::fleets::squad(w, sys, pos, rot, design, &escorts, brain, None).0
    };
    match legend {
        Some(fx_) => {
            let lead = w.ships.values().filter(|s| s.system == sys && s.body.pos.distance(pos) < 1.0).map(|s| s.id).next();
            match lead {
                Some(l) => w.with_ship(l, |s| super::sites::legendary(s, fx_)),
                None => w,
            }
        }
        None => w,
    }
}

fn missing(w: &World) -> Vec<(SysId, Job)> {
    let roles = [Job::Trader, Job::Miner, Job::Patrol, Job::Pirate];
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

// DECISION creature-numbers [default]: A system with fauna keeps 6 lumen rays or 3 void eels, living 6 to 10 km from the star.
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

// DECISION gentle-repopulation [inferred]: Every 8 s, each system gets at most one new ship per missing role, missing creatures come back, and mined-out rocks regrow, but never in the system the player is in.
//   why: losses are replaced steadily, and you never see a rock appear.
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
