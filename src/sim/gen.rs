//! Universe generation: `seed -> World`. Pure, deterministic.

use super::data::*;
use super::names;
use super::world::*;
use crate::rng::{Gen, Rng};
use glam::{Quat, Vec2, Vec3};
use std::collections::{BTreeMap};
use std::rc::Rc;

crate::tweaks! {
    /// Where systems sit on the galaxy map and how lanes join them.
    pub struct MapTweaks {
        /// Width of the galaxy map, in map units.
        width: f32 = 100.0,
        /// Height of the galaxy map, in map units.
        height: f32 = 60.0,
        /// Least distance between two systems, in map units. Too much for the map's area and system count, and generation never ends.
        min_spacing: f32 = 18.0,
        /// Shortest extra lanes added to the spanning tree, making loops.
        extra_lanes: usize = 3,
    }
}

crate::tweaks! {
    /// Star sizes by class: radius ranges, in m.
    pub struct StarTweaks {
        /// Smallest G yellow dwarf radius, m.
        yellow_min: f32 = 1800.0,
        /// Largest G yellow dwarf radius, m.
        yellow_max: f32 = 2400.0,
        /// Smallest K orange dwarf radius, m.
        orange_min: f32 = 1500.0,
        /// Largest K orange dwarf radius, m.
        orange_max: f32 = 2000.0,
        /// Smallest M red dwarf radius, m.
        red_min: f32 = 1100.0,
        /// Largest M red dwarf radius, m.
        red_max: f32 = 1500.0,
        /// Smallest B blue giant radius, m.
        blue_min: f32 = 3000.0,
        /// Largest B blue giant radius, m.
        blue_max: f32 = 3800.0,
        /// Smallest F white star radius, m.
        white_min: f32 = 2000.0,
        /// Largest F white star radius, m.
        white_max: f32 = 2600.0,
    }
}

crate::tweaks! {
    /// How many planets a system has, where they orbit and how big they are.
    pub struct PlanetTweaks {
        /// Fewest planets in a system.
        count_min: i32 = 2,
        /// Most planets in a system (at most 5: the numerals run out).
        count_max: i32 = 4,
        /// Orbit radius of the innermost planet, m.
        first_orbit: f32 = 16_000.0,
        /// Extra orbit radius per planet further out, m.
        orbit_spacing: f32 = 10_000.0,
        /// Random extra orbit radius, up to, m.
        orbit_jitter: f32 = 3_000.0,
        /// Orbital speed of the innermost planet, rad/s; planet i orbits at this / (1 + i).
        orbit_speed: f32 = 0.0004,
        /// Largest orbital inclination, rad.
        max_incline: f32 = 0.12,
        /// Smallest gas or ice giant radius, m.
        giant_radius_min: f32 = 2600.0,
        /// Largest gas or ice giant radius, m.
        giant_radius_max: f32 = 3800.0,
        /// Smallest rocky planet radius, m.
        rocky_radius_min: f32 = 700.0,
        /// Largest rocky planet radius, m.
        rocky_radius_max: f32 = 1600.0,
        /// Chance a gas or ice giant has rings, 0..1.
        giant_ring_chance: f32 = 0.6,
        /// Chance an ice world has rings, 0..1.
        ice_ring_chance: f32 = 0.15,
    }
}

crate::tweaks! {
    /// Asteroid fields: how many, where, how big, what they hold.
    pub struct FieldTweaks {
        /// Fewest fields in a system.
        count_min: i32 = 1,
        /// Most fields in a system.
        count_max: i32 = 2,
        /// Fields in a system owned by an industrial faction.
        industrial_count: usize = 2,
        /// Nearest a field centre sits, past the star's clearance, m.
        inner: f32 = 2_000.0,
        /// Furthest a field centre sits, past the star's clearance, m.
        outer: f32 = 5_500.0,
        /// Largest height of a field centre above or below the plane, m.
        height: f32 = 300.0,
        /// Smallest field radius, m.
        radius_min: f32 = 700.0,
        /// Largest field radius, m.
        radius_max: f32 = 1100.0,
        /// Fewest rocks in a field.
        rocks_min: i32 = 22,
        /// Most rocks in a field.
        rocks_max: i32 = 32,
        /// Ore share of an ore-and-ice field, 0..1 (the rest is ice).
        ore_ice: f32 = 0.7,
        /// Ice share of an ice-and-ore field, 0..1 (the rest is ore).
        ice_ore: f32 = 0.8,
        /// Ore share of an ore-and-crystal field, 0..1 (the rest is crystal).
        ore_crystal: f32 = 0.6,
        /// Ore share of a rich ore field, 0..1 (the rest is crystal).
        rich_ore: f32 = 0.9,
    }
}

crate::tweaks! {
    /// Single asteroids: size, ore, spin.
    pub struct AsteroidTweaks {
        /// Smallest asteroid radius, m.
        size_min: f32 = 6.0,
        /// Largest asteroid radius, m (before the boulder scale).
        size_max: f32 = 34.0,
        /// Chance an asteroid is a boulder, 0..1.
        boulder_chance: f32 = 0.12,
        /// Size multiplier of a boulder.
        boulder_scale: f32 = 2.2,
        /// Vertical squash of a field: rocks spread this fraction of the field radius above and below its centre.
        flatten: f32 = 0.35,
        /// Ore in an asteroid per square metre of radius.
        ore_per_area: f32 = 0.4,
        /// Fastest tumble, rad/s.
        max_spin: f32 = 0.3,
    }
}

crate::tweaks! {
    /// Stations: how many per system, where, how stocked.
    pub struct StationTweaks {
        /// Fewest stations in a system (the owner's list may allow fewer).
        count_min: i32 = 2,
        /// Most stations in a system (the owner's list may allow fewer).
        count_max: i32 = 3,
        /// Nearest a station sits, past the star's clearance, m.
        inner: f32 = 2_500.0,
        /// Furthest a station sits, past the star's clearance, m.
        outer: f32 = 6_500.0,
        /// Largest height of a station above or below the plane, m.
        height: f32 = 400.0,
        /// Least starting stock of each commodity, units.
        stock_min: f32 = 40.0,
        /// Most starting stock of each commodity, units.
        stock_max: f32 = 220.0,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// Star systems in a galaxy (at most 255; the map must have room for them).
        system_count: usize = 8,
        /// Empty space around a star before fields and stations begin, past its radius, m.
        star_clearance: f32 = 1_500.0,
        /// Distance of a jump gate past the star's radius, m.
        gate_distance: f32 = 7_000.0,
        /// Largest height of a gate above or below the plane, m.
        gate_height: f32 = 300.0,
        /// Chance a system with room for void eels has them, 0..1.
        eel_chance: f32 = 0.6,
        /// Fewest wildcard factions beyond the four the economy needs.
        wildcards_min: i32 = 1,
        /// Most wildcard factions beyond the four the economy needs.
        wildcards_max: i32 = 2,
        /// How many courier designs the galaxy seed picks the starter ship from.
        starter_designs: u32 = 7,
        /// Credits every new NPC ship starts with.
        npc_credits: i32 = 6_000,
        /// Credits the player starts with.
        player_credits: i32 = 3_000,
        /// Player's starting standing with pirates.
        pirate_standing: f32 = -30.0,
        /// Player ship's start height above the home station, m.
        start_height: f32 = 40.0,
        /// Player ship's start distance behind the home station, m.
        start_distance: f32 = 260.0,
        /// Starting camera height above the home station, m.
        camera_height: f32 = 60.0,
        /// Starting camera distance behind the home station, m.
        camera_distance: f32 = 320.0,
        map: MapTweaks,
        star: StarTweaks,
        planet: PlanetTweaks,
        field: FieldTweaks,
        asteroid: AsteroidTweaks,
        station: StationTweaks,
    }
}

// DECISION eight-systems [default]: A galaxy has 8 star systems (tweak: galaxy.system_count).
//   alt: more systems, now that factions and ships are unlimited.

/// A ship fresh from the yard: the design's stock fit, full hull, empty hold.
pub fn new_ship(id: Id, name: &str, design: DesignKey, system: SysId, body: Body, brain: Brain) -> Ship {
    let (guns, modules) = Design::of(design).stock_fit();
    let ship = Ship {
        id,
        name: name.into(),
        design,
        faction: design.faction,
        system,
        body,
        hull: 0.0,
        flux: 0.0,
        shield_up: false,
        overload: 0.0,
        venting: false,
        mounts: mounts(guns),
        modules: modules.into_iter().collect(),
        fit: Design::of(design).hull_stats_unfitted(),
        cargo: BTreeMap::new(),
        ore_acc: 0.0,
        // DECISION npc-wallets [default]: Every new NPC ship starts with 6,000 cr to trade with (tweak: galaxy.npc_credits).
        credits: crate::tweak::tweaks().galaxy.npc_credits as i64,
        brain,
        controls: Controls::default(),
        calm: 99.0,
        target: None,
        grudge: None,
        beam: None,
        wanted: None,
        throttle: 0.0,
        subsys: [1.0; 4],
        legend: None,
        fleet: None,
        wing: false,
        warp: None,
        active: vec![],
        cooldowns: vec![],
        webbed: 1.0,
        pinned: false,
    }
    .refit();
    Ship { hull: ship.fit.hull, ..ship }
}

// DECISION starter-ship [inferred]: Players start, and restart after death, in a light independent courier: one of 7 designs, picked by the galaxy seed (tweak: galaxy.starter_designs).
/// The hull a new pilot starts in: a light independent courier.
pub fn starter(seed: u64) -> DesignKey {
    DesignKey { faction: INDEPENDENT, role: Role::Courier, tier: 0, seed: (seed % crate::tweak::tweaks().galaxy.starter_designs.max(1) as u64) as u32 }
}

// DECISION starter-fit [deliberate]: The starter courier flies its stock fit (always an afterburner in its mid slot) with its first low slot swapped for a hull repairer when the powergrid allows, so a new pilot has a toggle, a one-off and the targeted guns and mining beam on the hotbar from the start.
//   why: the player asked for the starter ship to have a speed boost module and for the module system to be visible early.
/// The player's ship: a starter hull with the starter fit.
pub fn player_ship(id: Id, name: &str, design: DesignKey, system: SysId, body: Body) -> Ship {
    let s = new_ship(id, name, design, system, body, Brain::Player);
    let d = Design::of(design);
    let guns: Vec<WeaponKind> = s.mounts.iter().map(|m| m.kind).collect();
    let mids = s.modules.iter().copied().filter(|m| m.stats().slot == Slot::Mid);
    let lows = s.modules.iter().copied().filter(|m| m.stats().slot == Slot::Low).skip(1);
    let fit: Vec<ModuleKind> = mids.chain([ModuleKind::HullRepairer]).chain(lows).collect();
    if !crate::sim::design::fit_check(&d.hull, &guns, &fit).ok() {
        return s;
    }
    let s = Ship { modules: fit, ..s }.refit();
    Ship { hull: s.fit.hull, ..s }
}

// DECISION star-classes [inferred]: Each system has one star: a yellow, orange or red dwarf, a white star, or a blue giant, sized to match.
fn star_for(g: &mut Gen) -> Star {
    let t = crate::tweak::tweaks();
    let s = &t.galaxy.star;
    let (class, color, r): (&'static str, Vec3, (f32, f32)) = *g.pick(&[
        ("G yellow dwarf", Vec3::new(1.0, 0.9, 0.72), (s.yellow_min, s.yellow_max)),
        ("K orange dwarf", Vec3::new(1.0, 0.68, 0.42), (s.orange_min, s.orange_max)),
        ("M red dwarf", Vec3::new(1.0, 0.42, 0.28), (s.red_min, s.red_max)),
        ("B blue giant", Vec3::new(0.62, 0.78, 1.0), (s.blue_min, s.blue_max)),
        ("F white star", Vec3::new(0.96, 0.95, 1.0), (s.white_min, s.white_max)),
    ]);
    Star { color, radius: g.range(r.0, r.1), class }
}

fn sky_for(g: &mut Gen) -> Sky {
    let palettes = [
        (0x3a1d5c, 0x0f3550),
        (0x5c1d2e, 0x1d2b5c),
        (0x0f4a3f, 0x2a1d4f),
        (0x4f3a12, 0x14243f),
        (0x1d2f6b, 0x5a1d5c),
        (0x123b4a, 0x3d1a12),
    ];
    let (a, b) = *g.pick(&palettes);
    Sky { a: crate::gfx::texel::hex(a), b: crate::gfx::texel::hex(b), axis: g.unit_vec3(), seed: g.range(0.0, 100.0) }
}

// DECISION planet-layout [inferred]: Each system has 2 to 4 planets 10 km apart: hot rocky worlds innermost, temperate or icy ones next, gas and ice giants further out. Most giants and a few ice worlds have rings. (tweaks: gen.planet)
//   why: a plausible-looking system at a glance.
fn planets_for(g: &mut Gen, sys_name: &str) -> Vec<Planet> {
    let t = crate::tweak::tweaks();
    let tp = &t.galaxy.planet;
    let n = g.int(tp.count_min, tp.count_max) as usize;
    (0..n)
        .map(|i| {
            let orbit = tp.first_orbit + i as f32 * tp.orbit_spacing + g.range(0.0, tp.orbit_jitter);
            let kind = match i {
                0 => *g.pick(&[PlanetKind::Lava, PlanetKind::Barren, PlanetKind::Desert, PlanetKind::Toxic]),
                1 => *g.pick(&[PlanetKind::Terran, PlanetKind::Ocean, PlanetKind::Desert, PlanetKind::Terran, PlanetKind::Ice]),
                _ => *g.pick(&[PlanetKind::Gas, PlanetKind::Gas, PlanetKind::IceGiant, PlanetKind::Ice, PlanetKind::Terran, PlanetKind::Barren]),
            };
            let radius = match kind {
                PlanetKind::Gas | PlanetKind::IceGiant => g.range(tp.giant_radius_min, tp.giant_radius_max),
                _ => g.range(tp.rocky_radius_min, tp.rocky_radius_max),
            };
            Planet {
                name: format!("{} {}", sys_name, ["I", "II", "III", "IV", "V"][i]).into(),
                kind,
                radius,
                orbit,
                phase: g.range(0.0, std::f32::consts::TAU),
                speed: tp.orbit_speed / (1.0 + i as f32),
                incline: g.range(-tp.max_incline, tp.max_incline),
                seed: g.u64(),
                ring: matches!(kind, PlanetKind::Gas | PlanetKind::IceGiant) && g.chance(tp.giant_ring_chance) || kind == PlanetKind::Ice && g.chance(tp.ice_ring_chance),
            }
        })
        .collect()
}

// DECISION lane-network [inferred]: Systems are scattered on the map at least 18 units apart and joined by a minimum spanning tree plus the three shortest extra lanes. (tweaks: gen.map)
//   why: every system is reachable and there are a few loops, so routes have alternatives.
/// Lay out system positions on the map and connect them with a minimum
/// spanning tree plus a few extra short lanes (so there are loops).
fn layout(g: &mut Gen) -> (Vec<Vec2>, Vec<(usize, usize)>) {
    let t = crate::tweak::tweaks();
    let m = &t.galaxy.map;
    let mut pts: Vec<Vec2> = vec![];
    while pts.len() < t.galaxy.system_count {
        let p = Vec2::new(g.range(0.0, m.width), g.range(0.0, m.height));
        if pts.iter().all(|q| q.distance(p) > m.min_spacing) {
            pts.push(p);
        }
    }
    let mut edges = vec![];
    let mut inside = vec![0usize];
    while inside.len() < pts.len() {
        let (a, b) = inside
            .iter()
            .flat_map(|&a| (0..pts.len()).filter(|b| !inside.contains(b)).map(move |b| (a, b)))
            .min_by(|x, y| pts[x.0].distance(pts[x.1]).total_cmp(&pts[y.0].distance(pts[y.1])))
            .unwrap();
        edges.push((a, b));
        inside.push(b);
    }
    let mut extra: Vec<(usize, usize)> = (0..pts.len()).flat_map(|a| (a + 1..pts.len()).map(move |b| (a, b))).filter(|e| !edges.contains(e) && !edges.contains(&(e.1, e.0))).collect();
    extra.sort_by(|x, y| pts[x.0].distance(pts[x.1]).total_cmp(&pts[y.0].distance(pts[y.1])));
    edges.extend(extra.into_iter().take(m.extra_lanes));
    (pts, edges)
}

// DECISION settlement-by-ethos [deliberate]: Which stations a system gets depends on its owner: traders build hubs, farms and foundries; industrials outposts, refineries and foundries; navies shipyards and hubs; pirates dens and outposts; collectives farms, shipyards and refineries. Each system gets 2 or 3.
fn station_kinds(owner: FactionId) -> &'static [StationKind] {
    if owner == INDEPENDENT {
        return &[StationKind::Hub, StationKind::Refinery, StationKind::Shipyard];
    }
    match owner.ethos() {
        Ethos::Mercantile => &[StationKind::Hub, StationKind::Farm, StationKind::Foundry],
        Ethos::Industrial => &[StationKind::Outpost, StationKind::Refinery, StationKind::Foundry],
        Ethos::Military => &[StationKind::Shipyard, StationKind::Hub],
        Ethos::Pirate => &[StationKind::Den, StationKind::Outpost],
        Ethos::Collective => &[StationKind::Farm, StationKind::Shipyard, StationKind::Refinery],
    }
}

// DECISION galaxy-factions [deliberate]: Each galaxy picks one faction of each ethos the economy needs (mercantile, industrial, military, pirate) plus one or two wildcards, from the whole id space.
//   why: the economy always works, and no two galaxies have the same factions.
/// Which factions live in this galaxy: one of each temperament the economy
/// needs, plus one or two wildcards. All drawn from the endless id space.
fn factions_for(g: &mut Gen) -> Vec<FactionId> {
    let mut v: Vec<FactionId> = vec![];
    let mut want = vec![Ethos::Mercantile, Ethos::Industrial, Ethos::Military, Ethos::Pirate];
    let t = crate::tweak::tweaks();
    for _ in 0..g.int(t.galaxy.wildcards_min, t.galaxy.wildcards_max) {
        want.push(*g.pick(&[Ethos::Collective, Ethos::Mercantile, Ethos::Industrial, Ethos::Military, Ethos::Collective]));
    }
    for e in want {
        let start = g.int(1, 60_000) as u16;
        let f = (0..).map(|k| Faction::find(e, start, k)).find(|f| !v.contains(f)).unwrap();
        v.push(f);
    }
    v
}

fn ring_pos(g: &mut Gen, r0: f32, r1: f32, y: f32) -> Vec3 {
    let a = g.range(0.0, std::f32::consts::TAU);
    let r = g.range(r0, r1);
    Vec3::new(a.cos() * r, g.range(-y, y), a.sin() * r)
}

pub fn new_world(seed: u64) -> World {
    let t = crate::tweak::tweaks();
    let count = t.galaxy.system_count;
    let mut g = Gen::seeded(seed);
    let (map, lanes) = layout(&mut g);

    // DECISION territories [inferred]: The start system belongs to the trading faction, one system is independent, every galaxy faction owns at least one, and the rest go to the four core factions.
    //   why: a safe, well-supplied start.
    // Faction territories: the start system belongs to a trading power.
    let factions = factions_for(&mut g);
    let mut owners: Vec<FactionId> = factions.iter().copied().chain([INDEPENDENT]).collect();
    while owners.len() < count {
        let f = *g.pick(&factions[..4]);
        owners.push(f);
    }
    owners.truncate(count);
    for i in (2..owners.len()).rev() {
        let j = g.int(1, i as i32) as usize;
        owners.swap(i, j);
    }

    let mut fields = vec![];
    let tf = &t.galaxy.field;
    let mut systems: Vec<StarSystem> = (0..count)
        .map(|i| {
            let name = names::place(&mut g);
            let id = SysId(i as u8);
            let star = star_for(&mut g);
            let clear = star.radius + t.galaxy.star_clearance;
            // DECISION asteroid-fields [inferred]: Each system has 1 or 2 asteroid fields (always 2 under an industrial owner) of 22 to 32 rocks, each mixing ore with ice or crystal. (tweaks: gen.field)
            let n_fields = if owners[i].ethos() == Ethos::Industrial && owners[i] != INDEPENDENT { tf.industrial_count } else { g.int(tf.count_min, tf.count_max) as usize };
            let field_ids = (0..n_fields)
                .map(|_| {
                    let ores = match g.int(0, 3) {
                        0 => vec![(Commodity::Ore, tf.ore_ice), (Commodity::Ice, 1.0 - tf.ore_ice)],
                        1 => vec![(Commodity::Ice, tf.ice_ore), (Commodity::Ore, 1.0 - tf.ice_ore)],
                        2 => vec![(Commodity::Ore, tf.ore_crystal), (Commodity::Crystal, 1.0 - tf.ore_crystal)],
                        _ => vec![(Commodity::Ore, tf.rich_ore), (Commodity::Crystal, 1.0 - tf.rich_ore)],
                    };
                    fields.push(AsteroidField { system: id, center: ring_pos(&mut g, clear + tf.inner, clear + tf.outer, tf.height), radius: g.range(tf.radius_min, tf.radius_max), ores, count: g.int(tf.rocks_min, tf.rocks_max) as usize });
                    fields.len() - 1
                })
                .collect();
            StarSystem {
                id,
                name: name.clone().into(),
                map: map[i],
                star,
                planets: planets_for(&mut g, &name),
                lanes: lanes.iter().filter_map(|&(a, b)| if a == i { Some(SysId(b as u8)) } else if b == i { Some(SysId(a as u8)) } else { None }).collect(),
                owner: owners[i],
                sky: sky_for(&mut g),
                fields: field_ids,
                fauna: None,
            }
        })
        .collect();
    // DECISION fauna [inferred]: Lumen rays live in the start system and every third system after it; void eels in about 60% of another third (tweak: galaxy.eel_chance).
    //   why: something to look at near the start.
    // Fauna in a few quiet systems.
    for (i, sys) in systems.iter_mut().enumerate().skip(1) {
        if i % 3 == 1 {
            sys.fauna = Some(CreatureKind::LumenRay);
        } else if i % 3 == 2 && g.chance(t.galaxy.eel_chance) {
            sys.fauna = Some(CreatureKind::VoidEel);
        }
    }
    systems[0].fauna = Some(CreatureKind::LumenRay);

    let galaxy = Rc::new(Galaxy { systems, fields, factions: factions.clone() });
    let mut next: Id = 1;
    let mut id = || {
        next += 1;
        next - 1
    };

    // Stations
    let mut stations = BTreeMap::new();
    let ts = &t.galaxy.station;
    for sys in &galaxy.systems {
        let kinds = station_kinds(sys.owner);
        let n = kinds.len().min(g.int(ts.count_min, ts.count_max) as usize);
        for &kind in &kinds[..n] {
            let sid = id();
            let clear = sys.star.radius + t.galaxy.star_clearance;
            let pos = ring_pos(&mut g, clear + ts.inner, clear + ts.outer, ts.height);
            let stock = Commodity::ALL.iter().map(|&c| (c, g.range(ts.stock_min, ts.stock_max))).collect();
            let name = names::place(&mut g);
            stations.insert(sid, Station { id: sid, name: name.into(), kind, faction: if sys.owner == INDEPENDENT { INDEPENDENT } else { sys.owner }, system: sys.id, pos, rot: Quat::from_rotation_y(g.range(0.0, 6.28)), stock });
        }
    }

    // DECISION gate-placement [deliberate]: Each gate sits in the direction of the system it leads to on the galaxy map, 7 km past the star (tweak: galaxy.gate_distance).
    //   why: the map and the sky agree, so you can navigate by eye.
    // Gates face the neighbouring system's map direction.
    let mut gates = BTreeMap::new();
    for sys in &galaxy.systems {
        for &to in &sys.lanes {
            let d = (galaxy.sys(to).map - sys.map).normalize();
            let pos = Vec3::new(d.x, 0.0, d.y) * (sys.star.radius + t.galaxy.gate_distance) + Vec3::Y * g.range(-t.galaxy.gate_height, t.galaxy.gate_height);
            let gid = id();
            gates.insert(gid, Gate { id: gid, system: sys.id, pos, rot: Quat::from_rotation_y((-d.y).atan2(d.x) + std::f32::consts::FRAC_PI_2), to });
        }
    }

    // Asteroids
    let mut asteroids = BTreeMap::new();
    for (fi, f) in galaxy.fields.iter().enumerate() {
        for _ in 0..f.count {
            let aid = id();
            asteroids.insert(aid, spawn_asteroid(&mut g, aid, fi, f));
        }
    }

    // DECISION starting-state [inferred]: The player starts docked at the start system's hub with 3,000 cr, a starter courier, help shown, and -30 standing with pirates (tweaks: gen.player_credits, gen.pirate_standing).
    // The player starts docked at a hub in system 0.
    let home = stations.values().find(|s| s.system == SysId(0)).map(|s| s.id).unwrap();
    let home_pos = stations[&home].pos;
    let pid = id();
    let player_ship = player_ship(pid, "Second Chance", starter(seed), SysId(0), Body::at(home_pos + Vec3::new(0.0, t.galaxy.start_height, t.galaxy.start_distance), Quat::IDENTITY));

    let world = World {
        time: 0.0,
        rng: Rng::new(g.u64()),
        next_id: 0,
        galaxy,
        ships: BTreeMap::from([(pid, player_ship)]),
        stations,
        gates,
        asteroids,
        creatures: BTreeMap::new(),
        facilities: BTreeMap::new(),
        projectiles: Vec::new(),
        pods: BTreeMap::new(),
        sites: BTreeMap::new(),
        caches: BTreeMap::new(),
        battles: BTreeMap::new(),
        boardings: BTreeMap::new(),
        fx: Vec::new(),
        husks: Vec::new(),
        lasers: Vec::new(),
        player: Player {
            scrap: BTreeMap::new(),
            stash: Vec::new(),
            ap: 100.0,
            wingmen: Vec::new(),
            orders: Orders::FormUp,
            cracking: None,
            ship: pid,
            credits: t.galaxy.player_credits as i64,
            crew: Vec::new(),
            missions: Vec::new(),
            rep: factions.iter().map(|&f| (f, if f.is_pirate() { t.galaxy.pirate_standing } else { 0.0 })).collect(),
            kills: 0,
            taken: Default::default(),
            home,
            earned: 0,
        },
        view: View {
            mode: Mode::Docked { station: home, tab: Tab::Market },
            cam: Camera { pos: home_pos + Vec3::new(0.0, t.galaxy.camera_height, t.galaxy.camera_distance), rot: Quat::IDENTITY, orbit: Vec2::ZERO, look: Vec3::NEG_Z, rel: Quat::IDENTITY },
            target: None,
            autopilot: false,
            route: vec![],
            notes: Vec::new(),
            help: false,
            catchup: false,
            set_speed: None,
            // Direct control lasts only while the right button is held.
            mouse_steer: false,
            zoom: 1.0,
            showroom: None,
            scanning: false,
            tacs: None,
            map: MapView::new(SysId(0)),
            heading: None,
            engage: false,
            ui_scale: 0,
            halt: false,
            keep: None,
            dock_on_arrival: false,
            radial: None,
            overview: 0,
            tweaks: None,
        },
        timers: Timers::default(),
    };
    let world = World { next_id: next, ..world };
    // DECISION prepopulated-world [inferred]: Traffic and sites are spawned before the player first looks, so the galaxy is already busy.
    // Let the economy and traffic settle before the player looks.
    let world = super::spawn::populate_all(world);
    let world = super::sites::seed(world);
    let start = world.sys(SysId(0)).name.clone();
    let home_name = world.stations[&home].name.clone();
    let hull = Design::of(starter(seed)).title();
    world.note(format!("Docked at {} in the {} system.", home_name, start), Vec3::new(0.7, 0.9, 1.0)).note(format!("A {hull}, three thousand credits, and the whole black sky."), Vec3::new(0.7, 0.9, 1.0))
}

pub fn spawn_asteroid(g: &mut Gen, id: Id, field: usize, f: &AsteroidField) -> Asteroid {
    let roll = g.f32();
    let mut acc = 0.0;
    let ore = f.ores.iter().find(|(_, p)| { acc += p; roll < acc }).map_or(Commodity::Ore, |(c, _)| *c);
    // DECISION asteroid-sizes [default]: Asteroids are 6 to 34 m across, with one in eight boulders 2.2x bigger; ore content grows with size squared. (tweaks: gen.asteroid)
    let t = crate::tweak::tweaks();
    let ta = &t.galaxy.asteroid;
    let radius = g.range(ta.size_min, ta.size_max) * if g.chance(ta.boulder_chance) { ta.boulder_scale } else { 1.0 };
    Asteroid {
        id,
        system: f.system,
        pos: f.center + g.unit_vec3() * g.range(0.0, f.radius) * Vec3::new(1.0, ta.flatten, 1.0),
        radius,
        ore,
        amount: radius * radius * ta.ore_per_area,
        variant: g.int(0, 7) as u8,
        axis: g.unit_vec3(),
        spin: g.range(-ta.max_spin, ta.max_spin),
        field,
    }
}
