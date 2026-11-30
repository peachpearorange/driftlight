//! The heartbeat: a tick is a left fold of systems over the world.

use crate::fp::MapExt;
use super::world::*;
use super::*;
use crate::fp::{damp, Pipe};
use glam::{Quat, Vec3};

crate::tweaks! {
    pub struct Tweaks {}
}

pub type System = fn(World, f32) -> World;

/// Order matters and is explicit: think, move, shoot, resolve, then the
/// slow processes of economy and life, then presentation.
// DECISION system-order [deliberate]: Each tick runs in a fixed order: autopilot, AI, modules, flight, guns, projectiles, mining, then salvage, economy, industry, population, sites, fleets, TACS, fauna, effects, contracts, wages, respawn, camera, clock.
//   why: think, move, shoot, resolve, then the slow processes, so nothing acts on stale positions within a tick.
pub const SYSTEMS: &[(&str, System)] = &[
    ("autopilot", autopilot),
    ("ai", ai::think),
    ("modules", modules::tick),
    ("flight", flight::fly),
    ("guns", combat::fire),
    ("bolts", combat::projectiles),
    ("boarding", boarding::tick),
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
    ("husks", combat::husks),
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
    // DECISION autopilot-stops [inferred]: The autopilot stops at a sensible distance for each target: half docking range for stations, flies straight into gates, 150 m from asteroids, 300 m outside the edge of asteroid fields, 120 m from caches, close to rooms of a site and 1.2 km off others.
    //   why: it should leave you ready to act, not on top of the thing.
    let stop = match t {
        Target::Station(_) => DOCK_RANGE * 0.5,
        Target::Gate(_) => 0.0,
        Target::Asteroid(_) => 150.0,
        Target::Cache(_) => 120.0,
        Target::Field(f) => w.galaxy.fields.get(f as usize).map_or(800.0, |f| f.radius + 300.0),
        Target::Planet(sys, i) => w.planet(sys, i).map_or(2_000.0, |p| p.radius + 1_500.0),
        Target::Site(id) => w.sites.get(&id).map_or(250.0, |s| if s.kind.rooms() > 0 { 90.0 } else { 1_200.0 }),
        _ => 250.0,
    };
    Some((w.target_system(t)?, w.target_pos(t)?, stop))
}

// DECISION autopilot-warps [deliberate]: When the autopilot's next leg (to a target, an orbit or keep-range point, a fight or the next gate) is more than 8 km beyond where it means to stop, it warps there first, landing at that stopping distance on the near side.
//   why: with cruise gone, warp is how long trips happen; the player shouldn't have to sequence warp-then-approach by hand.
pub const WARP_AUTO: f32 = 8_000.0;

/// Where the autopilot would warp to for its current leg, if it's far.
pub fn warp_leg(w: &World, s: &Ship) -> Option<Vec3> {
    if w.view.heading.is_some() || s.warp.is_some() || s.pinned {
        return None;
    }
    let land = |tp: Vec3, standoff: f32| {
        let off = (s.body.pos - tp).normalize_or(Vec3::Z);
        (s.body.pos.distance(tp) - standoff > WARP_AUTO).then_some(tp + off * standoff)
    };
    let t = w.view.target;
    if let (Some(k), Some(t)) = (w.view.keep, t) {
        let r = match k {
            Keep::Orbit(r) | Keep::Range(r) => r,
        } + w.target_radius(t);
        return (w.target_system(t)? == s.system).then(|| land(w.target_pos(t)?, r)).flatten();
    }
    if w.view.engage {
        let t = t?;
        return (w.target_system(t)? == s.system).then(|| land(w.target_pos(t)?, w.target_radius(t) + 800.0)).flatten();
    }
    let (sys, pos, stop) = autopilot_goal(w)?;
    if sys == s.system {
        let gate = matches!(t, Some(Target::Gate(_))) && w.view.route.is_empty();
        return land(pos, if gate { GATE_RANGE * 0.5 } else { stop });
    }
    let (gate, _) = ai::waypoint(w, s.system, sys, pos);
    land(gate, GATE_RANGE * 0.5)
}

fn autopilot(w: World, _dt: f32) -> World {
    if !w.view.autopilot || !matches!(w.view.mode, Mode::Flight | Mode::Map) {
        return w;
    }
    let Some(s) = w.player_ship().cloned() else { return w };
    // In (or aligning for) warp, the drive is busy.
    if s.warp.is_some() {
        return w;
    }
    if let Some(to) = warp_leg(&w, &s) {
        if let Ok(sh) = flight::start_warp(&w, s.id, to) {
            let d = to.distance(s.body.pos);
            return World { ships: w.ships.update(s.id, sh), ..w }.note(format!("Warping ({:.0} km)...", d / 1_000.0), Vec3::new(0.7, 0.9, 1.0));
        }
    }
    let keep = |c: Controls| Controls { fire: s.controls.fire || c.fire, fire2: s.controls.fire2 || c.fire2, mine: s.controls.mine || c.mine, shield: s.controls.shield, vent: s.controls.vent, aim: s.controls.aim, ..c };
    // Command mode: hold a heading.
    if let Some(dir) = w.view.heading {
        let aligned = dir.dot(s.body.forward());
        let c = Controls { thrust: Vec3::new(0.0, 0.0, -aligned.max(0.0).powi(2)), turn: ai::face(&s.body, dir), ..Controls::default() };
        return w.with_ship(s.id, |sh| Ship { controls: keep(c), ..sh });
    }
    // Orbit it, or hold a range off it.
    if let (Some(k), Some(t)) = (w.view.keep, w.view.target) {
        match (w.target_system(t), w.target_pos(t)) {
            (Some(sys), Some(tp)) if sys == s.system => {
                let c = keep_station(&s, tp, w.target_radius(t), k, false);
                return w.with_ship(s.id, |sh| Ship { controls: keep(c), ..sh });
            }
            (Some(_), Some(_)) => {}
            _ => {
                return w.with_view(|v| View { autopilot: false, keep: None, ..v }).with_ship(s.id, |sh| Ship { controls: keep(Controls::default()), ..sh }).note("Autopilot: target gone.", Vec3::new(0.7, 0.9, 1.0));
            }
        }
    }
    // Engage: fight a ship, or mine a rock, from up close.
    if w.view.engage {
        match w.view.target {
            Some(Target::Ship(id)) if w.ships.get(&id).is_some_and(|o| o.system == s.system) => {
                let c = ai::attack(&s, &w.ships[&id]);
                let c = Controls { shield: true, ..c };
                return w.with_ship(s.id, |sh| Ship { controls: Controls { fire: sh.controls.fire || c.fire, fire2: sh.controls.fire2 || c.fire2, vent: sh.controls.vent || c.vent, ..c }, ..sh });
            }
            Some(Target::Asteroid(id)) if w.asteroids.get(&id).is_some_and(|a| a.system == s.system) => {
                let a = &w.asteroids[&id];
                let c = ai::arrive(&s.body, s.stats().speed, a.pos, a.radius + 140.0, false);
                let near = a.pos.distance(s.body.pos) - a.radius < combat::MINE_RANGE * 0.9;
                let full = s.free_cargo() == 0;
                let c = Controls { mine: near && ai::facing(&s.body, a.pos) > 0.95 && !full, ..c };
                let w = w.with_ship(s.id, |sh| Ship { controls: keep(c), ..sh });
                return w.pipe_if(full, |w| w.with_view(|v| View { autopilot: false, engage: false, ..v }).note("Autopilot: hold full, mining stopped.", Vec3::new(1.0, 0.8, 0.4)));
            }
            Some(Target::Ship(_)) | Some(Target::Asteroid(_)) if w.view.target.and_then(|t| w.target_system(t)) != Some(s.system) && w.view.target.and_then(|t| w.target_pos(t)).is_some() => {}
            _ => {
                return w.with_view(|v| View { autopilot: false, engage: false, ..v }).with_ship(s.id, |sh| Ship { controls: keep(Controls::default()), ..sh }).note("Autopilot: target gone.", Vec3::new(0.7, 0.9, 1.0));
            }
        }
    }
    let Some((sys, pos, stop)) = autopilot_goal(&w) else {
        return w.with_view(|v| View { autopilot: false, engage: false, route: vec![], ..v }).note("Autopilot: arrived.", Vec3::new(0.7, 0.9, 1.0));
    };
    // DECISION autopilot-threat [inferred]: The autopilot keeps your fire, mining, shield and vent controls in your hands.
    //   why: you can fight while it flies.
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

// DECISION orbit-and-keep-range [deliberate]: Besides approaching, the autopilot can orbit a target or hold a range off it, EVE-style. Ranges count from the target's surface. Orbiting flies a circle in the plane of the target's horizon, steering in or out toward the range; keeping range closes, backs off (by turning away) or brakes to hold within 10%.
//   why: the radial menu offers EVE's ship commands; with keel-only thrust, orbiting is the natural way to fight or watch something.
/// Autopilot controls to orbit `tp` or keep range from it.
pub fn keep_station(s: &Ship, tp: Vec3, size: f32, k: Keep, may_cruise: bool) -> Controls {
    let speed = s.stats().speed;
    let to = tp - s.body.pos;
    let d = to.length().max(1e-3);
    let out = -to / d;
    match k {
        Keep::Range(r) => {
            let r = r + size;
            if d > r * 1.1 + 40.0 {
                ai::arrive(&s.body, speed, tp, r, may_cruise)
            } else if d < r * 0.9 - 40.0 {
                let aligned = s.body.forward().dot(out);
                Controls { thrust: Vec3::new(0.0, 0.0, -aligned.max(0.0)), turn: ai::face(&s.body, out), ..Controls::default() }
            } else {
                Controls { brake: true, turn: ai::face(&s.body, to), ..Controls::default() }
            }
        }
        Keep::Orbit(r) => {
            let r = r + size;
            if d > r * 2.5 + 2_000.0 {
                return ai::arrive(&s.body, speed, tp + out * r, 0.0, may_cruise);
            }
            // Round the target's horizon (or its pole, overhead).
            let axis = if out.y.abs() > 0.95 { Vec3::X } else { Vec3::Y };
            let along = axis.cross(out).normalize_or_zero();
            let dir = (along + out * ((r - d) / r * 2.5).clamp(-1.5, 1.5)).normalize_or_zero();
            let aligned = s.body.forward().dot(dir);
            // DECISION orbit-speed [deliberate]: An orbit is flown no faster than the ship can hold it: at most 75% of the speed at which its turn rate just carries it round the circle, and slow enough that the flight assist's grip (1.5x its acceleration) can bend its path that hard; it backs off further while it's still outside the ring and closing.
            //   why: the player saw ships orbit at full speed and swing far wider than the range asked for.
            let st = s.stats();
            let hold = (st.turn * r * 0.75).min((st.accel * 1.2 * r).sqrt()).min(speed);
            let want = if d > r * 1.15 { hold.max(speed * ((d - r) / r).min(1.0)) } else { hold };
            Controls { thrust: Vec3::new(0.0, 0.0, -(want / speed) * (0.35 + 0.65 * aligned.max(0.0))), turn: ai::face(&s.body, dir), ..Controls::default() }
        }
    }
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
    let ship = gen::player_ship(pid, "Second Wind", starter, st.system, Body::at(st.pos + Vec3::new(0.0, 40.0, 260.0), Quat::IDENTITY));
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
        // Command mode: the camera is fixed to the ship, looking where you
        // last dragged it.
        // DECISION rigid-camera [deliberate]: The camera turns with the ship with no lag at all, in both control modes: only changes to where you're looking (a drag, a new look target) are eased, in the ship's own frame.
        //   why: the player saw the camera trail the ship when turning with A/D and wanted no latency.
        //   alt: the camera chasing the ship's rotation with a short ease (14 a second in command mode, 11 under direct control).
        _ if !w.view.mouse_steer => {
            let want = crate::sim::world::look_rot(cam.look.normalize_or(Vec3::NEG_Z), Vec3::Y, cam.rel);
            let rel = cam.rel.slerp(want, damp(14.0, dt)).normalize();
            let rot = (s.body.rot * rel).normalize();
            let offset = Vec3::new(0.0, r * 0.75 + 1.0, r * 3.0 + 6.0) * w.view.zoom;
            Camera { pos: s.body.pos + rot * offset, rot, rel, ..cam }
        }
        // Taking direct control: the camera holds its aim while the ship
        // swings round to it.
        _ if w.view.catchup => {
            let offset = Vec3::new(0.0, r * 0.75 + 1.0, r * 3.0 + 6.0) * w.view.zoom;
            Camera { pos: s.body.pos + cam.rot * offset, ..cam }
        }
        _ => {
            let orbit = Quat::from_rotation_y(cam.orbit.x) * Quat::from_rotation_x(cam.orbit.y);
            let rel = cam.rel.slerp(orbit, damp(11.0, dt)).normalize();
            let rot = (s.body.rot * rel).normalize();
            let offset = Vec3::new(0.0, r * 0.75 + 1.0, r * 3.0 + 6.0) * w.view.zoom;
            Camera { pos: s.body.pos + rot * offset, rot, rel, ..cam }
        }
    };
    // Just back from the map: blend from its view into the chase camera.
    if let (Some((from, k)), Mode::Flight) = (w.view.map.closing, w.view.mode) {
        let k = k + dt / 0.9;
        let to = crate::sim::world::MapCam::seeing(&new, new.pos.distance(s.body.pos).max(1.0), from.yaw);
        let e = k.min(1.0);
        let e = e * e * (3.0 - 2.0 * e);
        let c = from.lerp(to, e);
        let cam = if k >= 1.0 { new } else { Camera { pos: c.eye(), rot: c.rot(), ..new } };
        let closing = (k < 1.0).then_some((from, k));
        return w.with_view(|v| View { cam, map: crate::sim::world::MapView { closing, ..v.map }, ..v });
    }
    // Wherever the camera went (docked, catching up, the map), its turn
    // relative to the ship is what flight picks up from.
    let new = if matches!(w.view.mode, Mode::Flight) && (w.view.catchup || w.view.showroom.is_some()) || !matches!(w.view.mode, Mode::Flight) { Camera { rel: (s.body.rot.inverse() * new.rot).normalize(), ..new } } else { new };
    w.with_view(|v| View { cam: new, ..v })
}
