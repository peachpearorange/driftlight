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
    /// How many of each kind of ship a system keeps.
    pub struct QuotaTweaks {
        /// Traders in an ordinary system.
        traders: usize = 4,
        /// Traders in mercantile space.
        traders_mercantile: usize = 5,
        /// Traders in pirate space.
        traders_pirate: usize = 1,
        /// Miners per asteroid field.
        miners_per_field: usize = 2,
        /// Patrols in military or mercantile space.
        patrols_strong: usize = 3,
        /// Patrols in industrial or collective space.
        patrols_weak: usize = 2,
        /// Pirates in pirate space.
        pirates_home: usize = 4,
        /// Pirates in independent space.
        pirates_independent: usize = 2,
        /// Pirates in lawful space next to pirate space.
        pirates_border: usize = 1,
        /// Lumen rays in a system with them.
        rays: usize = 6,
        /// Void eels in a system with them.
        eels: usize = 3,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// Seconds between repopulation passes.
        every: f32 = 8.0,
        /// Chance a new ship flies the previous generation's design, 0-1.
        previous_generation: f32 = 0.3,
        /// Nearest a new ship appears to its station or gate, m.
        launch_min: f32 = 250.0,
        /// Farthest a new ship appears from its station or gate, m.
        launch_max: f32 = 450.0,
        /// Where ships appear in a system with no station or gate: this far from the star, m.
        fallback_distance: f32 = 3_000.0,
        /// Fewest escorts with a patrol.
        patrol_escorts_min: i32 = 1,
        /// Most escorts with a patrol.
        patrol_escorts_max: i32 = 3,
        /// Chance a pirate brings escorts, 0-1.
        pirate_escort_chance: f32 = 0.5,
        /// Fewest escorts with an escorted pirate.
        pirate_escorts_min: i32 = 1,
        /// Most escorts with an escorted pirate.
        pirate_escorts_max: i32 = 2,
        /// Chance a new pirate is legendary, 0-1.
        legend_chance: f32 = 0.05,
        /// Nearest creatures live to the star, m.
        creature_min: f32 = 6_000.0,
        /// Farthest creatures live from the star, m.
        creature_max: f32 = 10_000.0,
        /// Lowest a creature's home lies below the ecliptic, m.
        creature_low: f32 = 400.0,
        /// Highest a creature's home lies above the ecliptic, m.
        creature_high: f32 = 600.0,
        /// How far from home a creature appears, m.
        creature_scatter: f32 = 300.0,
        /// A creature's health.
        creature_health: f32 = 300.0,
        quota: QuotaTweaks,
    }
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

// DECISION traffic-quotas [inferred]: Each system keeps a quota of traffic set by its owner: 4 traders (5 under traders, 1 in pirate space), 2 miners per asteroid field, 2 or 3 patrols in lawful space, and 4 pirates in pirate space, 2 in independent space and 1 next to pirate space. (tweaks: spawn.quota)
//   why: the owner's temperament shows in who you meet there.
fn quota(q: &QuotaTweaks, w: &World, sys: &StarSystem, role: Job) -> usize {
    let near_pirates = sys.lanes.iter().any(|&l| w.sys(l).owner.is_pirate());
    let ethos = if sys.owner == INDEPENDENT { None } else { Some(sys.owner.ethos()) };
    match (role, ethos) {
        (Job::Trader, Some(Ethos::Pirate)) => q.traders_pirate,
        (Job::Trader, Some(Ethos::Mercantile)) => q.traders_mercantile,
        (Job::Trader, _) => q.traders,
        (Job::Miner, _) => q.miners_per_field * sys.fields.len(),
        (Job::Patrol, Some(Ethos::Military | Ethos::Mercantile)) => q.patrols_strong,
        (Job::Patrol, Some(Ethos::Industrial | Ethos::Collective)) => q.patrols_weak,
        (Job::Patrol, _) => 0,
        (Job::Pirate, Some(Ethos::Pirate)) => q.pirates_home,
        (Job::Pirate, None) => q.pirates_independent,
        (Job::Pirate, _) => if near_pirates { q.pirates_border } else { 0 },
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
    // DECISION mixed-generations [inferred]: 70% of new ships fly the current generation's designs and 30% the previous one. (tweak: spawn.previous_generation)
    //   why: old models fade out gradually rather than vanishing.
    // Mostly this generation's hulls, some from the last one still flying.
    let gen = if g.chance(crate::tweak::tweaks().spawn.previous_generation) { generation.saturating_sub(1) } else { generation };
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
    let t = crate::tweak::tweaks();
    let base = if !stations.is_empty() { *g.pick(&stations) } else if !gates.is_empty() { *g.pick(&gates) } else { Vec3::new(t.spawn.fallback_distance, 0.0, 0.0) };
    base + g.unit_vec3() * g.range(t.spawn.launch_min, t.spawn.launch_max)
}

/// Add one ship of `role` to `sys`.
fn spawn(w: World, sys: SysId, role: Job) -> World {
    let (id, w) = w.fresh_id();
    let faction = faction_for(&w, w.sys(sys), role);
    let rng = w.rng;
    let generation = w.generation();
    let ((design, pos, name, yaw), rng) = rng.run(|g| (design_for(g, role, faction, generation), spawn_point(&w, sys, role, g), names::ship(g), g.range(0.0, 6.28)));
    let w = World { rng, ..w };
    // DECISION squads [inferred]: Patrols always fly with 1 to 3 escorts; half of pirate spawns bring 1 or 2. One pirate in twenty is legendary. (tweaks: spawn.*_escort*, spawn.legend_chance)
    // Warships travel in squads: a leader and a few escorts in formation.
    let t = crate::tweak::tweaks();
    let Tweaks { patrol_escorts_min, patrol_escorts_max, pirate_escort_chance, pirate_escorts_min, pirate_escorts_max, legend_chance, .. } = t.spawn;
    let ((escorts, legend), w) = w.roll(|g| {
        let n = match role {
            Job::Patrol => g.int(patrol_escorts_min, patrol_escorts_max),
            Job::Pirate if g.chance(pirate_escort_chance) => g.int(pirate_escorts_min, pirate_escorts_max),
            _ => 0,
        };
        let escorts: Vec<DesignKey> = (0..n).map(|_| design_for(g, Job::Pirate, faction, generation)).map(|d| if d.role == Role::Courier { DesignKey { role: Role::Fighter, ..d } } else { d }).filter(|d| faction.get().builds(d.role)).collect();
        let legend = (role == Job::Pirate && g.chance(legend_chance)).then(|| *g.pick(&LegendFx::ALL));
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
    let t = crate::tweak::tweaks();
    let q = &t.spawn.quota;
    w.galaxy
        .systems
        .iter()
        .flat_map(|sys| {
            roles.iter().filter_map(move |&role| {
                let have = w.ships.values().filter(|s| s.system == sys.id && role_of(&s.brain) == Some(role) && s.wanted.is_none()).count();
                (have < quota(q, w, sys, role)).then_some((sys.id, role))
            })
        })
        .collect()
}

// DECISION creature-numbers [default]: A system with fauna keeps 6 lumen rays or 3 void eels, living 6 to 10 km from the star. (tweaks: spawn.quota.rays, spawn.quota.eels, spawn.creature_*)
fn creature_quota(q: &QuotaTweaks, kind: CreatureKind) -> usize {
    match kind {
        CreatureKind::LumenRay => q.rays,
        CreatureKind::VoidEel => q.eels,
    }
}

fn spawn_creature(w: World, sys: SysId, kind: CreatureKind) -> World {
    let (id, w) = w.fresh_id();
    let t = crate::tweak::tweaks();
    let Tweaks { creature_min, creature_max, creature_low, creature_high, creature_scatter, creature_health, .. } = t.spawn;
    let ((home, pos, phase), w) = w.roll(|g| {
        let a = g.range(0.0, 6.28);
        let home = Vec3::new(a.cos(), 0.0, a.sin()) * g.range(creature_min, creature_max) + Vec3::Y * g.range(-creature_low, creature_high);
        (home, home + g.unit_vec3() * creature_scatter, g.range(0.0, 10.0))
    });
    let c = Creature { id, kind, system: sys, body: Body::at(pos, Quat::IDENTITY), health: creature_health, phase, home, wander: home, fear: 0.0 };
    World { creatures: w.creatures.update(id, c), ..w }
}

fn missing_creatures(w: &World) -> Vec<(SysId, CreatureKind)> {
    let t = crate::tweak::tweaks();
    w.galaxy
        .systems
        .iter()
        .filter_map(|sys| sys.fauna.map(|k| (sys.id, k)))
        .filter(|&(sys, k)| w.creatures.values().filter(|c| c.system == sys).count() < creature_quota(&t.spawn.quota, k))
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

// DECISION gentle-repopulation [inferred]: Every 8 s, each system gets at most one new ship per missing role, missing creatures come back, and mined-out rocks regrow, but never in the system the player is in. (tweak: spawn.every)
//   why: losses are replaced steadily, and you never see a rock appear.
/// Fill one missing slot per (system, role) — gentle, continuous repopulation.
pub fn populate(w: World, dt: f32) -> World {
    let t = w.timers.spawn + dt;
    if t < crate::tweak::tweaks().spawn.every {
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
