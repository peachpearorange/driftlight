//! The heartbeat: a tick is a left fold of systems over the world.

use crate::fp::MapExt;
use super::world::*;
use super::*;
use crate::fp::{damp, Pipe};
use glam::{Quat, Vec3};

pub type System = fn(World, f32) -> World;

/// Order matters and is explicit: think, move, shoot, resolve, then the
/// slow processes of economy and life, then presentation.
// DECISION system-order [deliberate]: Each tick runs in a fixed order: autopilot, AI, flight, guns, projectiles, mining, then salvage, economy, industry, population, sites, fleets, TACS, fauna, effects, contracts, wages, respawn, camera, clock.
//   why: think, move, shoot, resolve, then the slow processes, so nothing acts on stale positions within a tick.
pub const SYSTEMS: &[(&str, System)] = &[
    ("autopilot", autopilot),
    ("ai", ai::think),
    ("flight", flight::fly),
    ("guns", combat::fire),
    ("bolts", combat::projectiles),
    ("mining", combat::mining),
    ("salvage", salvage::salvage),
    ("economy", economy::economy),
    ("industry", industry::run),
    ("population", spawn::populate),
    ("sites", sites::tick),
    ("fleets", fleets::tick),
    ("tacs", tacs::tick),
    ("fauna", life::creatures),
    ("effects", life::effects),
    ("contracts", missions::tick),
    ("wages", crew::wages),
    ("respawn", respawn),
    ("camera", camera),
    ("clock", clock),
];

pub fn step(w: World, dt: f32) -> World {
    SYSTEMS.iter().fold(w, |w, (_, sys)| sys(w, dt))
}

fn clock(w: World, dt: f32) -> World {
    World { time: w.time + dt as f64, ..w }
}

/// Where the autopilot is headed: the route's next gate, else the target.
pub fn autopilot_goal(w: &World) -> Option<(SysId, Vec3, f32)> {
    let s = w.player_ship()?;
    if let Some(&dest) = w.view.route.last() {
        let centre = w.gates.values().find(|g| g.system == dest).map_or(Vec3::ZERO, |g| g.pos * 0.5);
        return Some((dest, centre, 300.0)).filter(|_| dest != s.system).or(None);
    }
    let t = w.view.target?;
    // DECISION autopilot-stops [inferred]: The autopilot stops at a sensible distance for each target: half docking range for stations, flies straight into gates, 150 m from asteroids, 120 m from caches, close to rooms of a site and 1.2 km off others.
    //   why: it should leave you ready to act, not on top of the thing.
    let stop = match t {
        Target::Station(_) => DOCK_RANGE * 0.5,
        Target::Gate(_) => 0.0,
        Target::Asteroid(_) => 150.0,
        Target::Cache(_) => 120.0,
        Target::Site(id) => w.sites.get(&id).map_or(250.0, |s| if s.kind.rooms() > 0 { 90.0 } else { 1_200.0 }),
        _ => 250.0,
    };
    Some((w.target_system(t)?, w.target_pos(t)?, stop))
}

fn autopilot(w: World, _dt: f32) -> World {
    if !w.view.autopilot || w.view.mode != Mode::Flight {
        return w;
    }
    let Some(s) = w.player_ship().cloned() else { return w };
    let Some((sys, pos, stop)) = autopilot_goal(&w) else {
        return w.with_view(|v| View { autopilot: false, route: vec![], ..v }).note("Autopilot: arrived.", Vec3::new(0.7, 0.9, 1.0));
    };
    // DECISION autopilot-threat [inferred]: The autopilot won't cruise with a hostile within 1.5 km, and it keeps your fire, mining, shield and vent controls in your hands.
    //   why: you can fight while it flies, and it won't carry you through a fight at cruise speed.
    let threat = w.ships.values().any(|o| o.system == s.system && o.body.pos.distance(s.body.pos) < 1_500.0 && combat::hostile(&w, &s, o));
    // Direct gate targets: fly into the ring rather than stopping short.
    let gate_target = matches!(w.view.target, Some(Target::Gate(_))) && w.view.route.is_empty();
    let (controls, events) = if gate_target && sys == s.system {
        let gate = match w.view.target { Some(Target::Gate(g)) => g, _ => unreachable!() };
        if pos.distance(s.body.pos) < GATE_RANGE {
            (Controls::default(), vec![events::Event::Jump { ship: s.id, gate }])
        } else {
            (ai::arrive(&s.body, s.stats().speed, pos, 0.0, !threat), vec![])
        }
    } else {
        ai::travel(&w, &s, sys, pos, stop, threat)
    };
    let arrived = sys == s.system && s.body.pos.distance(pos) < stop + 60.0 && s.body.vel.length() < 15.0;
    let w = w.with_ship(s.id, |s| Ship { controls: Controls { fire: s.controls.fire, fire2: s.controls.fire2, mine: s.controls.mine, shield: s.controls.shield, vent: s.controls.vent, ..controls }, ..s });
    let w = events::apply_all(w, events);
    let done = arrived && w.view.route.is_empty();
    w.pipe_if(done, |w| w.with_view(|v| View { autopilot: false, ..v }).note("Autopilot: arrived.", Vec3::new(0.7, 0.9, 1.0)))
}

fn respawn(w: World, _dt: f32) -> World {
    let Mode::Dead { since } = w.view.mode else { return w };
    // DECISION insured-respawn [inferred]: Five seconds after death you wake at your home station in a fresh starter ship, the "Second Wind", for a fee of 10% of your credits. The lost ship, its fittings and its cargo are gone.
    //   why: death hurts but never ends a run.
    //   alt: a heavier fee; insurance you buy per ship; permadeath.
    if w.time - since < 5.0 {
        return w;
    }
    let home = w.player.home;
    let Some(st) = w.stations.get(&home).cloned() else { return w };
    let pid = w.player.ship;
    let starter = gen::starter(w.player.home as u64);
    let ship = gen::new_ship(pid, "Second Wind", starter, st.system, Body::at(st.pos + Vec3::new(0.0, 40.0, 260.0), Quat::IDENTITY), Brain::Player);
    let hull = data::Design::of(starter).title();
    let fee = (w.player.credits / 10).max(0);
    World { ships: w.ships.update(pid, ship), ..w }
        .credit(-fee)
        .with_view(|v| View { mode: Mode::Docked { station: home, tab: Tab::Shipyard }, target: None, route: vec![], ..v })
        .note(format!("Your insurer pulls you from the wreckage. A fresh {} awaits at {} (fee {} cr).", hull, st.name, fee), Vec3::new(0.9, 0.8, 0.5))
}

// DECISION chase-camera [deliberate]: The flight camera trails in rotation only, never in position. Docked, it slowly orbits the station.
//   why: positional lag feels awful at cruise speeds.
/// Chase camera with lag in rotation only (no positional rubber-banding,
/// which would feel awful at cruise speeds). Docked: a slow orbit.
fn camera(w: World, dt: f32) -> World {
    let Some(s) = w.player_ship() else { return w };
    let cam = w.view.cam;
    let r = s.stats().radius;
    if w.view.showroom.is_some() {
        let away = cam.pos.normalize_or(Vec3::Z);
        let look = Quat::from_rotation_y(0.7) * Vec3::new(away.x, away.y * 0.3 + 0.15, away.z).normalize();
        let rot = Quat::from_rotation_arc(Vec3::NEG_Z, look);
        return w.with_view(|v| View { cam: Camera { rot, ..cam }, ..v });
    }
    let new = match w.view.mode {
        Mode::Docked { station, .. } => {
            let st = &w.stations[&station];
            let a = w.time as f32 * 0.05;
            let pos = st.pos + Vec3::new(a.cos() * 420.0, 140.0, a.sin() * 420.0);
            Camera { pos, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (st.pos - pos).normalize()), ..cam }
        }
        Mode::Dead { .. } => Camera { rot: cam.rot * Quat::from_rotation_y(dt * 0.1), ..cam },
        _ => {
            let orbit = Quat::from_rotation_y(cam.orbit.x) * Quat::from_rotation_x(cam.orbit.y);
            let rot = cam.rot.slerp(s.body.rot * orbit, damp(7.0, dt)).normalize();
            let offset = Vec3::new(0.0, r * 0.75 + 1.0, r * 3.0 + 6.0) * w.view.zoom;
            Camera { pos: s.body.pos + rot * offset, rot, ..cam }
        }
    };
    w.with_view(|v| View { cam: new, ..v })
}
