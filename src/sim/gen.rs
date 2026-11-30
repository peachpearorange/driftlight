//! Universe generation: `seed -> World`. Pure, deterministic.

use super::data::*;
use super::names;
use super::world::*;
use crate::rng::{Gen, Rng};
use glam::{Quat, Vec2, Vec3};
use std::collections::{BTreeMap};
use std::rc::Rc;

crate::tweaks! {
    pub struct Tweaks {}
}

// DECISION eight-systems [default]: A galaxy has 8 star systems.
//   alt: more systems, now that factions and ships are unlimited.
const SYSTEM_COUNT: usize = 8;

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
        // DECISION npc-wallets [default]: Every new NPC ship starts with 6,000 cr to trade with.
        credits: 6_000,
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

// DECISION starter-ship [inferred]: Players start, and restart after death, in a light independent courier: one of 7 designs, picked by the galaxy seed.
/// The hull a new pilot starts in: a light independent courier.
pub fn starter(seed: u64) -> DesignKey {
    DesignKey { faction: INDEPENDENT, role: Role::Courier, tier: 0, seed: (seed % 7) as u32 }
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
    let (class, color, r): (&'static str, Vec3, (f32, f32)) = *g.pick(&[
        ("G yellow dwarf", Vec3::new(1.0, 0.9, 0.72), (1800.0, 2400.0)),
        ("K orange dwarf", Vec3::new(1.0, 0.68, 0.42), (1500.0, 2000.0)),
        ("M red dwarf", Vec3::new(1.0, 0.42, 0.28), (1100.0, 1500.0)),
        ("B blue giant", Vec3::new(0.62, 0.78, 1.0), (3000.0, 3800.0)),
        ("F white star", Vec3::new(0.96, 0.95, 1.0), (2000.0, 2600.0)),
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

// DECISION planet-layout [inferred]: Each system has 2 to 4 planets 10 km apart: hot rocky worlds innermost, temperate or icy ones next, gas and ice giants further out. Most giants and a few ice worlds have rings.
//   why: a plausible-looking system at a glance.
fn planets_for(g: &mut Gen, sys_name: &str) -> Vec<Planet> {
    let n = g.int(2, 4) as usize;
    (0..n)
        .map(|i| {
            let orbit = 16_000.0 + i as f32 * 10_000.0 + g.range(0.0, 3_000.0);
            let kind = match i {
                0 => *g.pick(&[PlanetKind::Lava, PlanetKind::Barren, PlanetKind::Desert, PlanetKind::Toxic]),
                1 => *g.pick(&[PlanetKind::Terran, PlanetKind::Ocean, PlanetKind::Desert, PlanetKind::Terran, PlanetKind::Ice]),
                _ => *g.pick(&[PlanetKind::Gas, PlanetKind::Gas, PlanetKind::IceGiant, PlanetKind::Ice, PlanetKind::Terran, PlanetKind::Barren]),
            };
            let radius = match kind {
                PlanetKind::Gas | PlanetKind::IceGiant => g.range(2600.0, 3800.0),
                _ => g.range(700.0, 1600.0),
            };
            Planet {
                name: format!("{} {}", sys_name, ["I", "II", "III", "IV", "V"][i]).into(),
                kind,
                radius,
                orbit,
                phase: g.range(0.0, std::f32::consts::TAU),
                speed: 0.0004 / (1.0 + i as f32),
                incline: g.range(-0.12, 0.12),
                seed: g.u64(),
                ring: matches!(kind, PlanetKind::Gas | PlanetKind::IceGiant) && g.chance(0.6) || kind == PlanetKind::Ice && g.chance(0.15),
            }
        })
        .collect()
}

// DECISION lane-network [inferred]: Systems are scattered on the map at least 18 units apart and joined by a minimum spanning tree plus the three shortest extra lanes.
//   why: every system is reachable and there are a few loops, so routes have alternatives.
/// Lay out system positions on the map and connect them with a minimum
/// spanning tree plus a few extra short lanes (so there are loops).
fn layout(g: &mut Gen) -> (Vec<Vec2>, Vec<(usize, usize)>) {
    let mut pts: Vec<Vec2> = vec![];
    while pts.len() < SYSTEM_COUNT {
        let p = Vec2::new(g.range(0.0, 100.0), g.range(0.0, 60.0));
        if pts.iter().all(|q| q.distance(p) > 18.0) {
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
    edges.extend(extra.into_iter().take(3));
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
    for _ in 0..g.int(1, 2) {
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
    let mut g = Gen::seeded(seed);
    let (map, lanes) = layout(&mut g);

    // DECISION territories [inferred]: The start system belongs to the trading faction, one system is independent, every galaxy faction owns at least one, and the rest go to the four core factions.
    //   why: a safe, well-supplied start.
    // Faction territories: the start system belongs to a trading power.
    let factions = factions_for(&mut g);
    let mut owners: Vec<FactionId> = factions.iter().copied().chain([INDEPENDENT]).collect();
    while owners.len() < SYSTEM_COUNT {
        let f = *g.pick(&factions[..4]);
        owners.push(f);
    }
    owners.truncate(SYSTEM_COUNT);
    for i in (2..owners.len()).rev() {
        let j = g.int(1, i as i32) as usize;
        owners.swap(i, j);
    }

    let mut fields = vec![];
    let mut systems: Vec<StarSystem> = (0..SYSTEM_COUNT)
        .map(|i| {
            let name = names::place(&mut g);
            let id = SysId(i as u8);
            let star = star_for(&mut g);
            let clear = star.radius + 1_500.0;
            // DECISION asteroid-fields [inferred]: Each system has 1 or 2 asteroid fields (always 2 under an industrial owner) of 22 to 32 rocks, each mixing ore with ice or crystal.
            let n_fields = if owners[i].ethos() == Ethos::Industrial && owners[i] != INDEPENDENT { 2 } else { g.int(1, 2) as usize };
            let field_ids = (0..n_fields)
                .map(|_| {
                    let ores = match g.int(0, 3) {
                        0 => vec![(Commodity::Ore, 0.7), (Commodity::Ice, 0.3)],
                        1 => vec![(Commodity::Ice, 0.8), (Commodity::Ore, 0.2)],
                        2 => vec![(Commodity::Ore, 0.6), (Commodity::Crystal, 0.4)],
                        _ => vec![(Commodity::Ore, 0.9), (Commodity::Crystal, 0.1)],
                    };
                    fields.push(AsteroidField { system: id, center: ring_pos(&mut g, clear + 2_000.0, clear + 5_500.0, 300.0), radius: g.range(700.0, 1100.0), ores, count: g.int(22, 32) as usize });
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
    // DECISION fauna [inferred]: Lumen rays live in the start system and every third system after it; void eels in about 60% of another third.
    //   why: something to look at near the start.
    // Fauna in a few quiet systems.
    for (i, sys) in systems.iter_mut().enumerate().skip(1) {
        if i % 3 == 1 {
            sys.fauna = Some(CreatureKind::LumenRay);
        } else if i % 3 == 2 && g.chance(0.6) {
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
    for sys in &galaxy.systems {
        let kinds = station_kinds(sys.owner);
        let n = kinds.len().min(g.int(2, 3) as usize);
        for &kind in &kinds[..n] {
            let sid = id();
            let clear = sys.star.radius + 1_500.0;
            let pos = ring_pos(&mut g, clear + 2_500.0, clear + 6_500.0, 400.0);
            let stock = Commodity::ALL.iter().map(|&c| (c, g.range(40.0, 220.0))).collect();
            let name = names::place(&mut g);
            stations.insert(sid, Station { id: sid, name: name.into(), kind, faction: if sys.owner == INDEPENDENT { INDEPENDENT } else { sys.owner }, system: sys.id, pos, rot: Quat::from_rotation_y(g.range(0.0, 6.28)), stock });
        }
    }

    // DECISION gate-placement [deliberate]: Each gate sits in the direction of the system it leads to on the galaxy map, 7 km past the star.
    //   why: the map and the sky agree, so you can navigate by eye.
    // Gates face the neighbouring system's map direction.
    let mut gates = BTreeMap::new();
    for sys in &galaxy.systems {
        for &to in &sys.lanes {
            let d = (galaxy.sys(to).map - sys.map).normalize();
            let pos = Vec3::new(d.x, 0.0, d.y) * (sys.star.radius + 7_000.0) + Vec3::Y * g.range(-300.0, 300.0);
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

    // DECISION starting-state [inferred]: The player starts docked at the start system's hub with 3,000 cr, a starter courier, help shown, and -30 standing with pirates.
    // The player starts docked at a hub in system 0.
    let home = stations.values().find(|s| s.system == SysId(0)).map(|s| s.id).unwrap();
    let home_pos = stations[&home].pos;
    let pid = id();
    let player_ship = player_ship(pid, "Second Chance", starter(seed), SysId(0), Body::at(home_pos + Vec3::new(0.0, 40.0, 260.0), Quat::IDENTITY));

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
            credits: 3_000,
            crew: Vec::new(),
            missions: Vec::new(),
            rep: factions.iter().map(|&f| (f, if f.is_pirate() { -30.0f32 } else { 0.0 })).collect(),
            kills: 0,
            taken: Default::default(),
            home,
            earned: 0,
        },
        view: View {
            mode: Mode::Docked { station: home, tab: Tab::Market },
            cam: Camera { pos: home_pos + Vec3::new(0.0, 60.0, 320.0), rot: Quat::IDENTITY, orbit: Vec2::ZERO, look: Vec3::NEG_Z, rel: Quat::IDENTITY },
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
    // DECISION asteroid-sizes [default]: Asteroids are 6 to 34 m across, with one in eight boulders 2.2x bigger; ore content grows with size squared.
    let radius = g.range(6.0, 34.0) * if g.chance(0.12) { 2.2 } else { 1.0 };
    Asteroid {
        id,
        system: f.system,
        pos: f.center + g.unit_vec3() * g.range(0.0, f.radius) * Vec3::new(1.0, 0.35, 1.0),
        radius,
        ore,
        amount: radius * radius * 0.4,
        variant: g.int(0, 7) as u8,
        axis: g.unit_vec3(),
        spin: g.range(-0.3, 0.3),
        field,
    }
}
