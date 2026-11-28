//! Command mode (click-to-fly), the 3D maps and gimballed guns, driven
//! through the same Msg/update path the UI uses.

use driftlight::fp::MapExt;
use driftlight::sim::data::*;
use driftlight::sim::world::*;
use driftlight::sim::{gen, step};
use driftlight::ui::msg::Msg;
use driftlight::ui::update::update;
use glam::{Quat, Vec2, Vec3};

fn tick(w: World, secs: f32) -> World {
    (0..(secs * 30.0) as usize).fold(w, |w, _| step::step(w, 1.0 / 30.0))
}

fn peace(w: World) -> World {
    let all: Vec<FactionId> = w.galaxy.factions.clone();
    w.with_player(|p| Player { rep: all.iter().fold(p.rep.clone(), |r, &f| r.update(f, 60.0)), ..p })
}

fn me(w: &World) -> &Ship {
    w.player_ship().unwrap()
}

#[test]
fn clicking_a_planet_flies_you_to_it() {
    let w = peace(update(gen::new_world(41), Msg::Undock));
    let sys = w.here();
    let t = Target::Planet(sys, 0);
    let w = update(w, Msg::Approach(t));
    assert!(w.view.autopilot && w.view.target == Some(t));
    let w = (0..40).fold(w, |w, _| if w.view.autopilot { tick(w, 5.0) } else { w });
    let pl = w.planet(sys, 0).unwrap();
    let d = pl.pos(w.time).distance(me(&w).body.pos);
    assert!(d < pl.radius + 4_000.0, "still {d:.0} from {} (radius {:.0})", pl.name, pl.radius);
}

#[test]
fn clicking_space_holds_a_heading_and_stop_stops() {
    let w = peace(update(gen::new_world(42), Msg::Undock));
    let dir = Vec3::new(1.0, 0.2, 0.3).normalize();
    let w = update(w, Msg::FlyToward(dir));
    assert_eq!(w.view.heading, Some(dir));
    let w = tick(w, 12.0);
    let s = me(&w);
    assert!(s.body.forward().dot(dir) > 0.98, "nose not on the heading");
    assert!(s.body.vel.normalize_or_zero().dot(dir) > 0.9 && s.body.vel.length() > 20.0, "not flying the heading");
    let w = update(w, Msg::Stop);
    assert!(!w.view.autopilot && w.view.heading.is_none());
    let w = tick(w, 10.0);
    assert!(me(&w).body.vel.length() < 5.0, "flight assist should brake to a halt");
}

#[test]
fn engaging_a_rock_mines_it() {
    let w = peace(update(gen::new_world(43), Msg::Undock));
    let rock = w.asteroids.values().find(|a| a.system == w.here() && a.radius > 12.0).unwrap().clone();
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { body: Body { pos: rock.pos + Vec3::new(0.0, 0.0, 900.0), rot: Quat::IDENTITY, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s });
    let w = update(w, Msg::Engage(Target::Asteroid(rock.id)));
    assert!(w.view.engage);
    let w = tick(w, 60.0);
    assert!(cargo_total(&me(&w).cargo) > 0, "nothing mined");
}

#[test]
fn guns_swivel_toward_the_aim_within_the_gimbal() {
    let w = peace(update(gen::new_world(44), Msg::Undock));
    let pid = w.player.ship;
    // Aim 5 degrees right of the nose (well inside the gimbal).
    let aim = Quat::from_rotation_y(-0.087) * Vec3::NEG_Z;
    let w = w.with_ship(pid, |s| Ship { body: Body { rot: Quat::IDENTITY, vel: Vec3::ZERO, spin: Vec3::ZERO, ..s.body }, controls: Controls { fire: true, aim, ..Controls::default() }, ..s });
    let w = step::step(w, 1.0 / 60.0);
    let shots: Vec<&Projectile> = w.projectiles.iter().filter(|p| p.owner == pid).collect();
    assert!(!shots.is_empty(), "no shots");
    for p in shots {
        assert!(p.vel.normalize().dot(aim) > 0.995, "shot ignored the aim");
    }
}

#[test]
fn the_map_opens_switches_scope_and_plots_routes() {
    let w = update(gen::new_world(45), Msg::Undock);
    let w = update(w, Msg::ToggleMap);
    assert_eq!(w.view.mode, Mode::Map);
    assert_eq!(w.view.map.scope, MapScope::System);
    let w = update(w, Msg::MapOrbit(Vec2::new(40.0, 10.0)));
    let w = (0..30).fold(w, |w, _| update(w, Msg::MapZoom(-1.0)));
    let (_, far) = (0.0, w.sys(w.here()).extent() * 7.0);
    assert!(w.view.map.cam.dist <= far + 1.0, "zoom should clamp");
    let w = update(w, Msg::MapScope(MapScope::Galaxy));
    assert_eq!(w.view.map.scope, MapScope::Galaxy);
    let to = w.galaxy.systems.iter().map(|s| s.id).find(|&s| s != w.here()).unwrap();
    let w = update(w, Msg::MapSelect(Some(MapSel::System(to))));
    let w = update(w, Msg::MapShow(to));
    assert_eq!((w.view.map.scope, w.view.map.sys), (MapScope::System, to));
    let w = update(w, Msg::PlotRoute(to));
    assert_eq!(w.view.mode, Mode::Flight);
    assert!(w.view.autopilot && !w.view.route.is_empty());
}

#[test]
fn approaching_something_in_another_system_routes_there() {
    let w = peace(update(gen::new_world(46), Msg::Undock));
    let here = w.here();
    let st = w.stations.values().find(|s| s.system != here && w.galaxy.hops(here, s.system) == 1).unwrap().clone();
    let w = update(w, Msg::ToggleMap);
    let w = update(w, Msg::Approach(Target::Station(st.id)));
    assert_eq!(w.view.mode, Mode::Flight);
    let w = (0..30).fold(w, |w, _| if w.here() == st.system { w } else { tick(w, 10.0) });
    assert_eq!(w.here(), st.system, "autopilot never jumped to the station's system");
}
