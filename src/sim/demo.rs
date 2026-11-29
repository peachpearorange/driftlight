//! Staged starts for screenshots and quick testing: build with
//! `DRIFTLIGHT_DEMO=fly|rocks|mine|boom|battle|pocket|tacs|workshop|crew` to begin in the thick
//! of something. Each is a pure `World -> World`.

use crate::fp::MapExt;
use super::world::*;
use super::{fleets, sites, tacs};
use glam::{Quat, Vec3};
use crate::sim::design::{DesignKey, Role};
use crate::sim::data::WeaponKind;

fn undock(w: World) -> World {
    crate::ui::update::update(w, crate::ui::msg::Msg::Undock)
}

fn loaded(w: World) -> World {
    w.with_player(|p| Player {
        scrap: Scrap::ALL.iter().map(|&s| (s, 18u32)).collect(),
        stash: vec![
            Loot::Weapon { kind: super::data::WeaponKind::Autocannon, legend: Some(LegendFx::Twin), tune: None },
            Loot::Weapon { kind: super::data::WeaponKind::Railgun, legend: Some(LegendFx::Explosive), tune: Some(Tune::Gyro) },
            Loot::Weapon { kind: super::data::WeaponKind::PulseLaser, legend: None, tune: Some(Tune::Loader) },
        ],
        credits: p.credits + 60_000,
        ..p
    })
}

fn wing(w: World) -> World {
    let st = w.player.home;
    let names: Vec<std::rc::Rc<str>> = fleets::candidates(&w, st).into_iter().map(|c| c.name).collect();
    let w = w.credit(200_000);
    names.into_iter().fold(w, |w, n| fleets::hire(w, st, &n))
}

pub fn stage(w: World, name: &str) -> World {
    match name {
        // The model viewer on the asteroids.
        "rock" => {
            let i = crate::content::gallery(&w.galaxy, w.here()).iter().position(|(_, n)| n.contains("asteroid")).unwrap_or(0);
            let n = std::env::var("ROCK").ok().and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
            // Up close, to see the surface.
            w.with_view(|v| View { showroom: Some(i + n), zoom: 0.42, ..v })
        }
        // Coasting past the biggest rock in the system, seen from the side:
        // close-up asteroids and engine trails.
        "rocks" => {
            let w = undock(w);
            let here = w.here();
            let Some(a) = w.asteroids.values().filter(|a| a.system == here).max_by(|x, y| x.radius.total_cmp(&y.radius)).cloned() else { return w };
            let pid = w.player.ship;
            let pos = a.pos + Vec3::new(a.radius * 2.2, a.radius * 0.4, a.radius * 1.4);
            let rot = Quat::from_rotation_arc(Vec3::NEG_Z, Vec3::new(-0.2, 0.0, -1.0).normalize());
            let w = w.with_ship(pid, |s| Ship { body: Body { pos, rot, vel: rot * Vec3::NEG_Z * 90.0, spin: Vec3::new(0.0, 0.25, 0.0) }, controls: Controls { thrust: Vec3::NEG_Z, ..s.controls }, ..s });
            w.with_view(|v| View { cam: Camera { look: rot.inverse() * Quat::from_rotation_y(2.0) * Quat::from_rotation_x(-0.25) * Vec3::NEG_Z, ..v.cam }, target: Some(Target::Asteroid(a.id)), ..v })
        }
        // Mining the biggest rock in the system, among its field's rubble,
        // seen from off to the side: the mining beam.
        "mine" => {
            let w = undock(w);
            let here = w.here();
            let Some(a) = w.asteroids.values().filter(|a| a.system == here).max_by(|x, y| x.radius.total_cmp(&y.radius)).cloned() else { return w };
            let pid = w.player.ship;
            let pos = a.pos + Vec3::new(0.0, a.radius * 0.3, a.radius + 120.0);
            let rot = Quat::from_rotation_arc(Vec3::NEG_Z, (a.pos - pos).normalize());
            let w = w.with_ship(pid, |s| Ship { body: Body { pos, rot, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s });
            let w = crate::ui::update::update(w, crate::ui::msg::Msg::Engage(Target::Asteroid(a.id)));
            w.with_view(|v| View { cam: Camera { look: Quat::from_rotation_y(0.75) * Quat::from_rotation_x(-0.15) * Vec3::NEG_Z, ..v.cam }, zoom: 1.3, ..v })
        }
        // Flying away from home in a gentle turn, seen from behind: the
        // path markers, plumes and trails.
        "fly" => {
            let w = undock(w);
            let pid = w.player.ship;
            let st = w.stations[&w.player.home].pos;
            let rot = Quat::from_rotation_y(0.4);
            let pos = st + Vec3::new(0.0, 2_500.0, 0.0);
            let w = w.with_ship(pid, |s| Ship { body: Body { pos, rot, vel: rot * Vec3::NEG_Z * 120.0, spin: Vec3::new(0.0, 0.18, 0.0) }, controls: Controls { thrust: Vec3::NEG_Z, turn: Vec3::new(0.0, 0.4, 0.0), ..s.controls }, ..s });
            w.with_view(|v| View { cam: Camera { look: Quat::from_rotation_x(-0.12) * Vec3::NEG_Z, ..v.cam }, ..v })
        }
        // Beam lasers on a crippled raider sitting still, until it blows
        // apart (press 1 to fire).
        "boom" => {
            let w = undock(w);
            let pid = w.player.ship;
            let st = w.stations[&w.player.home].pos;
            let pos = st + Vec3::new(0.0, 2_500.0, 0.0);
            let me = w.player_ship().unwrap().clone();
            let (id, w) = w.fresh_id();
            let away = pos.normalize();
            let tp = pos + away * 260.0 + away.any_orthonormal_vector() * 30.0;
            let raiders = w.galaxy.pirates_near(me.system);
            let mark = super::gen::new_ship(id, "Mark", DesignKey { faction: raiders, role: Role::Gunship, tier: 0, seed: 1 }, me.system, Body::at(tp, Quat::from_rotation_y(1.2)), Brain::Patrol { waypoint: tp, until: f64::MAX });
            let mark = Ship { hull: 110.0, shield_up: false, flux: mark.stats().flux_cap, venting: true, ..mark };
            let w = World { ships: w.ships.update(id, mark), ..w };
            let aim = (tp - pos).normalize();
            let w = w.with_ship(pid, |s| Ship { body: Body { pos, rot: Quat::from_rotation_arc(Vec3::NEG_Z, aim), vel: Vec3::ZERO, spin: Vec3::ZERO }, mounts: super::world::mounts([WeaponKind::BeamLaser, WeaponKind::BeamLaser]), controls: Controls { fire: true, aim, ..s.controls }, ..s });
            w.with_view(|v| View { cam: Camera { look: Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.2) * Vec3::NEG_Z, ..v.cam }, zoom: 1.6, target: Some(Target::Ship(id)), ..v })
        }
        "battle" => {
            let w = undock(wing(w));
            let w = World { timers: Timers { battle: 1_000.0, ..w.timers }, ..w };
            let w = super::step::step(w, 0.01);
            let Some(b) = w.battles.values().next().cloned() else { return w };
            // Fly the player to the edge of the fight, friends with side 0.
            let pid = w.player.ship;
            let side0 = b.sides[0];
            let w = w.with_player(|p| Player { rep: p.rep.update(side0, 50.0), ..p });
            // Let the lines close before we look.
            let w = (0..220).fold(w, |w, _| super::step::step(w, 0.1));
            let centre = w.ships.values().filter(|s| s.fleet.is_some_and(|(id, _)| id == b.id)).map(|s| s.body.pos).fold((Vec3::ZERO, 0.0), |(a, n), p| (a + p, n + 1.0));
            let centre = if centre.1 > 0.0 { centre.0 / centre.1 } else { b.pos };
            let pos = centre + Vec3::new(1_700.0, 350.0, 900.0);
            let rot = Quat::from_rotation_arc(Vec3::NEG_Z, (centre - pos).normalize());
            let sys = b.system;
            let w = w.with_ship(pid, |s| Ship { system: sys, body: Body { pos, rot, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s });
            w.with_view(|v| View { cam: Camera { pos, rot, ..v.cam }, help: false, ..v })
        }
        "pocket" | "tacs" => {
            let w = undock(wing(loaded(w)));
            let Some(id) = w.sites.values().find(|s| s.system == w.here() && s.kind == SiteKind::Base).map(|s| s.id) else { return w };
            let w = World { sites: crate::fp::update(w.sites, &id, |s| Site { scan: 1.0, ..s }), ..w };
            let site = w.sites[&id].clone();
            let w = sites::accelerate(w, &site, None).with_view(|v| View { help: false, ..v });
            if name == "pocket" {
                return w;
            }
            let me = w.player_ship().unwrap().body.pos;
            let guard = crate::fp::min_by_f32(w.ships.values().filter(|s| matches!(s.brain, Brain::Guard { .. })), |s| s.body.pos.distance(me)).map(|s| s.id);
            let Some(g) = guard else { return w };
            let pid = w.player.ship;
            let gpos = w.ships[&g].body.pos;
            let pos = gpos + Vec3::new(120.0, 60.0, 700.0);
            let rot = Quat::from_rotation_arc(Vec3::NEG_Z, (gpos - pos).normalize());
            let w = w.with_ship(pid, |s| Ship { body: Body { pos, rot, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s }).with_view(|v| View { target: Some(Target::Ship(g)), cam: Camera { pos, rot, ..v.cam }, ..v });
            let w = tacs::open(w);
            tacs::queue(tacs::queue(w, Subsystem::Engines), Subsystem::Reactor)
        }
        "workshop" => {
            let st = w.player.home;
            loaded(w).with_view(|v| View { mode: Mode::Docked { station: st, tab: Tab::Workshop }, ..v })
        }
        "crew" => {
            let st = w.player.home;
            wing(w).with_view(|v| View { mode: Mode::Docked { station: st, tab: Tab::Crew }, ..v })
        }
        _ => w,
    }
}
