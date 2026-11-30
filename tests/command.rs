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
    let w = tick(w, 40.0);
    assert!(me(&w).body.vel.length() < 1.0, "space friction should bring it to a halt");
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
    let ship = w.player.ship;
    let (_, items) = driftlight::ui::radial::items(&w, Subject::Map(MapSel::Object(Target::Ship(ship))));
    assert!(items.iter().any(|i| i.label == "ALL STOP"), "your own ship has its own menu on the map");
    assert_eq!(w.view.mode, Mode::Map);
    assert_eq!(w.view.map.scope, MapScope::System);
    let w = update(w, Msg::MapOrbit(Vec2::new(40.0, 10.0)));
    let w = (0..30).fold(w, |w, _| update(w, Msg::MapZoom(-1.0)));
    // Zooming out past the system rises into the galaxy, and back in drops
    // into a system again.
    assert_eq!(w.view.map.scope, MapScope::Galaxy, "zooming out far enough shows the galaxy");
    let back = (0..40).fold(w.clone(), |w, _| update(w, Msg::MapZoom(1.0)));
    assert_eq!(back.view.map.scope, MapScope::System, "zooming in drops into a system");
    let to = w.galaxy.systems.iter().map(|s| s.id).find(|&s| s != w.here()).unwrap();
    let w = update(w, Msg::MapSelect(Some(MapSel::System(to))));
    let w = update(w, Msg::MapShow(to));
    assert_eq!((w.view.map.scope, w.view.map.sys), (MapScope::System, to));
    let w = update(w, Msg::PlotRoute(to));
    assert_eq!(w.view.mode, Mode::Map, "plotting a route leaves the map open");
    assert!(w.view.autopilot && !w.view.route.is_empty());
}

#[test]
fn approaching_something_in_another_system_routes_there() {
    let w = peace(update(gen::new_world(46), Msg::Undock));
    let here = w.here();
    let st = w.stations.values().find(|s| s.system != here && w.galaxy.hops(here, s.system) == 1).unwrap().clone();
    let w = update(w, Msg::ToggleMap);
    let w = update(w, Msg::Approach(Target::Station(st.id)));
    assert_eq!(w.view.mode, Mode::Map, "orders from the map leave it open");
    let w = (0..30).fold(w, |w, _| if w.here() == st.system { w } else { tick(w, 10.0) });
    assert_eq!(w.here(), st.system, "autopilot never jumped to the station's system");
}

fn at_rest(w: World, pos: Vec3) -> World {
    let pid = w.player.ship;
    w.with_ship(pid, |s| Ship { body: Body { pos, rot: Quat::IDENTITY, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s })
}

/// Somewhere quiet: far from anything solid in the starting system.
fn open_space(w: &World) -> Vec3 {
    let st = w.stations.values().find(|s| s.system == w.here()).unwrap();
    st.pos + Vec3::new(0.0, 6_000.0, 0.0)
}

#[test]
fn hulls_thrust_only_along_the_keel() {
    let w = peace(update(gen::new_world(47), Msg::Undock));
    let w = at_rest(w.clone(), open_space(&w));
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { controls: Controls { thrust: Vec3::new(1.0, 1.0, 0.0), ..Controls::default() }, ..s });
    let w = (0..60).fold(w, |w, _| step::step(w, 1.0 / 60.0));
    assert!(me(&w).body.vel.length() < 0.5, "strafe or lift moved the ship: {:?}", me(&w).body.vel);
}

#[test]
fn space_friction_slows_a_ship_like_a_boat() {
    let w = peace(update(gen::new_world(48), Msg::Undock));
    let w = at_rest(w.clone(), open_space(&w));
    let pid = w.player.ship;
    let v0 = 100.0;
    let w = w.with_ship(pid, |s| Ship { body: Body { vel: Vec3::NEG_Z * v0, ..s.body }, controls: Controls::default(), ..s });
    let speed_after = |w: &World, secs: f32| {
        let w = (0..(secs * 60.0) as usize).fold(w.clone(), |w, _| step::step(w, 1.0 / 60.0));
        me(&w).body.vel.length()
    };
    // Quick to shed speed while fast...
    let v = speed_after(&w, 1.6);
    assert!((v - 50.0).abs() < 4.0, "should halve in about 1.6 s: {v:.1}");
    // ...then a long glide, but it does stop.
    let v = speed_after(&w, 9.4);
    assert!(v > 5.0 && v < 15.0, "should glide on slowly: {v:.1}");
    assert!(speed_after(&w, 25.0) < 0.5, "it should stop in the end");
    // The brake is no stronger than letting go.
    let braked = w.clone().with_ship(pid, |s| Ship { controls: Controls { brake: true, ..Controls::default() }, ..s });
    let b = speed_after(&braked, 1.6);
    assert!((b - speed_after(&w, 1.6)).abs() < 0.5, "braking should just be friction");
}

#[test]
fn velocity_swings_round_with_the_nose() {
    let w = peace(update(gen::new_world(49), Msg::Undock));
    let w = at_rest(w.clone(), open_space(&w));
    let pid = w.player.ship;
    // Moving sideways with the nose forward: the slip bleeds away.
    let w = w.with_ship(pid, |s| Ship { body: Body { vel: Vec3::X * 60.0, ..s.body }, ..s });
    let w = (0..240).fold(w, |w, _| step::step(w, 1.0 / 60.0));
    assert!(me(&w).body.vel.x.abs() < 1.0, "still slipping sideways: {:?}", me(&w).body.vel);
}

#[test]
fn ships_bump_softly_off_each_other() {
    let w = peace(update(gen::new_world(50), Msg::Undock));
    let here = open_space(&w);
    let w = at_rest(w, here);
    let other = w.ships.values().find(|s| !s.is_player() && s.system == w.here()).unwrap().id;
    let r = me(&w).stats().radius + w.ships[&other].stats().radius;
    // Parked overlapping the player, nose to nose (and brainless: a player
    // brain gets no AI, so it just sits).
    let w = w.with_ship(other, |s| Ship { body: Body { pos: here + Vec3::X * r * 0.7, rot: Quat::IDENTITY, vel: Vec3::ZERO, spin: Vec3::ZERO }, brain: Brain::Player, ..s });
    let gap = |w: &World| w.ships[&other].body.pos.distance(me(w).body.pos);
    let w1 = step::step(w.clone(), 1.0 / 60.0);
    assert!(gap(&w1) < r * 0.75, "a hard push-out, not a soft bump");
    let w = (0..180).fold(w, |w, _| step::step(w, 1.0 / 60.0));
    assert!(gap(&w) > r * 0.95, "still overlapping: {:.1} of {r:.1}", gap(&w));
}

#[test]
fn orbiting_and_keeping_range() {
    let w = peace(update(gen::new_world(51), Msg::Undock));
    let st = w.stations.values().find(|s| s.system == w.here()).unwrap().clone();
    let w = at_rest(w, st.pos + Vec3::new(0.0, 0.0, 2_500.0));
    let t = Target::Station(st.id);
    let size = w.target_radius(t);
    let o = update(w.clone(), Msg::Orbit(t, 1_000.0));
    assert_eq!(o.view.keep, Some(Keep::Orbit(1_000.0)));
    let o = tick(o, 60.0);
    let d = me(&o).body.pos.distance(st.pos) - size;
    assert!((700.0..1_300.0).contains(&d), "orbit at {d:.0} m, wanted 1000");
    assert!(me(&o).body.vel.length() > 20.0, "an orbit keeps moving");
    let k = update(w, Msg::KeepRange(t, 1_500.0));
    let k = tick(k, 60.0);
    let d = me(&k).body.pos.distance(st.pos) - size;
    assert!((1_200.0..1_800.0).contains(&d), "kept {d:.0} m, wanted 1500");
}

#[test]
fn a_radial_menu_opens_unfolds_and_orders() {
    use driftlight::ui::radial;
    use driftlight::ui::widgets::Screen;
    let w = peace(update(gen::new_world(52), Msg::Undock));
    let st = w.stations.values().find(|s| s.system == w.here()).unwrap().id;
    let t = Target::Station(st);
    let at = Vec2::new(800.0, 450.0);
    let w = update(w, Msg::RadialOpen(at, Subject::Target(t)));
    let sc = Screen { mouse: at, ..Screen::scaled(1600.0, 900.0, 0) };
    let (_, items) = radial::items(&w, Subject::Target(t));
    let orbit = items.iter().position(|i| i.label == "ORBIT").unwrap();
    assert!(items.iter().any(|i| i.label == "DOCK"), "stations offer docking");
    let n = items.len() as f32;
    let dir = |a: f32| Vec2::new(a.cos(), a.sin());
    let a = -std::f32::consts::FRAC_PI_2 + orbit as f32 * std::f32::consts::TAU / n;
    // Letting go where you pressed is a click: it selects; twice, it flies there.
    assert_eq!(radial::release(&w, &sc, at, false), vec![Msg::RadialClose, Msg::SetTarget(t)]);
    assert_eq!(radial::release(&w, &sc, at, true), vec![Msg::RadialClose, Msg::Approach(t)]);
    // Letting go on ORBIT itself takes its default range.
    let on_orbit = at + dir(a) * 30.0 * sc.s;
    assert!(matches!(radial::release(&w, &sc, on_orbit, false).first(), Some(Msg::Orbit(x, _)) if *x == t));
    // Hovering ORBIT unfolds its ring of ranges.
    let inner = at + dir(a) * 30.0 * sc.s;
    let m = radial::hover(&w, &sc, inner).expect("hover expands");
    let w = update(w, m);
    assert_eq!(w.view.radial.unwrap().expanded, Some(orbit as u8));
    // The middle choice of five, straight out from ORBIT.
    let outer = at + dir(a) * 68.0 * sc.s;
    let msgs = radial::release(&w, &sc, outer, false);
    assert!(matches!(msgs.first(), Some(Msg::Orbit(x, _)) if *x == t), "{msgs:?}");
    let w = msgs.into_iter().fold(w, update);
    assert!(w.view.radial.is_none() && w.view.autopilot && matches!(w.view.keep, Some(Keep::Orbit(_))));
}

#[test]
fn dock_at_flies_there_and_docks() {
    use driftlight::ui::{frame, input::Input};
    let w = peace(update(gen::new_world(53), Msg::Undock));
    let st = w.stations.values().find(|s| s.system == w.here()).unwrap().clone();
    let w = at_rest(w, st.pos + Vec3::new(0.0, 300.0, 3_000.0));
    let w = update(w, Msg::DockAt(Target::Station(st.id)));
    let input = Input::default();
    let w = (0..2_000).fold(w, |w, _| if matches!(w.view.mode, Mode::Docked { .. }) { w } else { frame(w, &input, vec![], 6, 1.0 / 60.0) });
    assert!(matches!(w.view.mode, Mode::Docked { station, .. } if station == st.id), "never docked");
}

#[test]
fn holding_the_right_button_takes_direct_control() {
    use driftlight::ui::{frame, input::{messages, Input}};
    let w = peace(update(gen::new_world(54), Msg::Undock));
    let w = update(w, Msg::FlyToward(Vec3::X));
    assert!(w.view.autopilot && !w.view.mouse_steer);
    let held = Input { direct: true, screen: Vec2::new(1600.0, 900.0), mouse: Vec2::new(1200.0, 450.0), ..Input::default() };
    let msgs = messages(&w, &held);
    let w = frame(w, &held, msgs, 1, 1.0 / 60.0);
    assert!(w.view.mouse_steer && !w.view.autopilot, "RMB should take the helm");
    assert!(me(&w).controls.turn.y < -0.1, "the cursor right of centre steers right");
    let up = Input { direct: false, ..held };
    let msgs = messages(&w, &up);
    let w = frame(w, &up, msgs, 1, 1.0 / 60.0);
    assert!(!w.view.mouse_steer, "letting go hands back the cursor");
}

#[test]
fn the_map_follows_a_focused_ship() {
    let w = update(gen::new_world(55), Msg::Undock);
    let w = update(w, Msg::ToggleMap);
    let ship = w.ships.values().find(|s| !s.is_player() && s.system == w.here() && s.body.vel.length() > 5.0).map(|s| s.id);
    let Some(id) = ship else { return };
    let w = update(w, Msg::MapSelect(Some(MapSel::Object(Target::Ship(id)))));
    let dist = w.view.map.cam.dist;
    let w = update(w, Msg::MapFocus);
    assert!(w.view.map.follow);
    assert_eq!(w.view.map.cam.dist, dist, "centring shouldn't zoom");
    let w = (0..120).fold(w, |w, _| driftlight::ui::map::animate(step::step(w, 1.0 / 60.0), 1.0 / 60.0));
    let gap = w.view.map.shown.focus.distance(w.ships[&id].body.pos);
    assert!(gap < 5.0, "the view lagged {gap:.1} m behind the ship");
}

#[test]
fn pulling_back_brakes_and_never_reverses() {
    let w = peace(update(gen::new_world(54), Msg::Undock));
    let w = at_rest(w.clone(), open_space(&w));
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { controls: Controls { thrust: Vec3::Z, ..Controls::default() }, ..s });
    let w = (0..120).fold(w, |w, _| step::step(w, 1.0 / 60.0));
    assert!(me(&w).body.vel.length() < 0.5, "reverse thrust moved the ship: {:?}", me(&w).body.vel);
    // Drifting tail-first bleeds away too.
    let w = w.with_ship(pid, |s| Ship { body: Body { vel: Vec3::Z * 50.0, ..s.body }, controls: Controls::default(), ..s });
    let w = (0..240).fold(w, |w, _| step::step(w, 1.0 / 60.0));
    assert!(me(&w).body.vel.length() < 1.0, "still drifting backwards: {:?}", me(&w).body.vel);
}

#[test]
fn warp_to_aligns_crosses_and_lands_at_range() {
    let w = peace(update(gen::new_world(55), Msg::Undock));
    let sys = w.here();
    let t = Target::Planet(sys, 0);
    let w = update(w, Msg::WarpTo(t, 10_000.0));
    assert!(me(&w).warp.is_some(), "no warp started");
    let start = w.time;
    let w = (0..120).fold(w, |w, _| if me(&w).warp.is_some() { tick(w, 0.5) } else { w });
    assert!(me(&w).warp.is_none(), "still in warp after a minute");
    assert!(w.time - start < 45.0, "the warp took {:.0} s", w.time - start);
    let pl = w.planet(sys, 0).unwrap();
    let d = pl.pos(w.time).distance(me(&w).body.pos) - pl.radius;
    assert!((6_000.0..14_000.0).contains(&d), "landed {d:.0} m off the surface, wanted 10 km");
}

#[test]
fn far_approaches_warp_on_their_own() {
    let w = peace(update(gen::new_world(56), Msg::Undock));
    let sys = w.here();
    let t = Target::Planet(sys, 1);
    let w = update(w, Msg::Approach(t));
    let w = tick(w, 1.0);
    assert!(me(&w).warp.is_some(), "the autopilot should warp a long leg");
}

#[test]
fn hotbar_afterburner_and_web() {
    use driftlight::sim::modules;
    let w = peace(update(gen::new_world(57), Msg::Undock));
    let w = at_rest(w.clone(), open_space(&w));
    let pid = w.player.ship;
    let bar = modules::hotbar(me(&w));
    let burner = bar.iter().position(|&a| modules::module_of(me(&w), a) == Some(ModuleKind::Afterburner)).expect("the starter has an afterburner");
    let top = me(&w).stats().speed();
    let fly = |w: World| w.with_ship(pid, |s| Ship { controls: Controls { thrust: Vec3::NEG_Z, ..Controls::default() }, ..s });
    let w = update(w, Msg::Activate(burner as u8));
    assert!(modules::is_on(me(&w), bar[burner]));
    let w = (0..600).fold(w, |w, _| step::step(fly(w), 1.0 / 60.0));
    assert!(me(&w).body.vel.length() > top * 1.6, "afterburner: {:.0} vs top {top:.0}", me(&w).body.vel.length());
    let w = update(w, Msg::Activate(burner as u8));
    assert!(!modules::is_on(me(&w), bar[burner]));
    // A web on the player (from a ship riding alongside) halves its top speed.
    let other = w.ships.values().find(|s| !s.is_player() && s.system == w.here()).unwrap().id;
    let w = w.with_ship(other, |s| Ship { modules: vec![ModuleKind::StasisWebifier], active: vec![(Ability::Module(0), Some(Target::Ship(pid)))], brain: Brain::Player, ..s });
    let alongside = |w: World| {
        let p = me(&w).body.pos + Vec3::X * 800.0;
        w.with_ship(other, |s| Ship { body: Body { pos: p, vel: Vec3::ZERO, ..s.body }, flux: 0.0, ..s })
    };
    let w = (0..600).fold(w, |w, _| step::step(fly(alongside(w)), 1.0 / 60.0));
    assert!(me(&w).webbed < 1.0, "the web never took");
    let v = me(&w).body.vel.length();
    assert!(v < top * 0.6, "webbed ship still makes {v:.0} of {top:.0}");
}

#[test]
fn hotbar_guns_fire_at_a_locked_target() {
    use driftlight::sim::modules;
    let w = peace(update(gen::new_world(58), Msg::Undock));
    let here = open_space(&w);
    let w = at_rest(w, here);
    let other = w.ships.values().find(|s| !s.is_player() && s.system == w.here()).unwrap().id;
    // Parked 600 m ahead and 20 degrees off the nose: guns track it.
    let at = here + Quat::from_rotation_y(0.35) * Vec3::NEG_Z * 600.0;
    let w = w.with_ship(other, |s| Ship { body: Body { pos: at, rot: Quat::IDENTITY, vel: Vec3::ZERO, spin: Vec3::ZERO }, brain: Brain::Player, ..s });
    let w = update(w, Msg::SetTarget(Target::Ship(other)));
    let guns = modules::hotbar(me(&w)).iter().position(|&a| a == Ability::Guns).unwrap();
    let w = update(w, Msg::Activate(guns as u8));
    assert!(modules::is_on(me(&w), Ability::Guns));
    let before = w.ships[&other].hull + w.ships[&other].flux;
    let w = tick(w, 3.0);
    let o = &w.ships[&other];
    assert!(o.hull + o.flux != before, "the locked target took no fire");
}

#[test]
fn letting_go_of_the_throttle_holds_speed() {
    use driftlight::ui::{frame, input::Input};
    use miniquad::KeyCode;
    let w = peace(update(gen::new_world(61), Msg::Undock));
    let p = open_space(&w);
    let w = at_rest(w, p);
    let sc = Vec2::new(1600.0, 900.0);
    let mut held = Input { screen: sc, ..Input::default() };
    held.held.insert(KeyCode::W);
    let w = (0..300).fold(w, |w, _| frame(w, &held, vec![], 1, 1.0 / 30.0));
    let v0 = me(&w).body.vel.length();
    assert!(v0 > 30.0, "W should build speed: {v0}");
    let off = Input { screen: sc, ..Input::default() };
    let w = (0..300).fold(w, |w, _| frame(w, &off, vec![], 1, 1.0 / 30.0));
    let v1 = me(&w).body.vel.length();
    assert!(v1 > v0 * 0.95, "speed should hold with the keys up: {v0:.0} -> {v1:.0}");
}

#[test]
fn the_map_pulls_back_from_the_ship_and_returns() {
    use driftlight::ui::{frame, input::Input};
    let w = update(gen::new_world(62), Msg::Undock);
    let w = tick(w, 1.0);
    let ship = me(&w).body.pos;
    let eye = w.view.cam.pos;
    let w = update(w, Msg::ToggleMap);
    assert_eq!(w.view.mode, Mode::Map);
    // It starts where the flight camera is, and heads out over the ship.
    assert!(w.view.map.shown.eye().distance(eye) < 1.0, "the map should start at the flight camera");
    assert!(w.view.map.cam.focus.distance(ship) < 1.0 && w.view.map.cam.dist > 5_000.0);
    let idle = Input { screen: Vec2::new(1600.0, 900.0), ..Input::default() };
    let w = (0..60).fold(w, |w, _| frame(w, &idle, vec![], 1, 1.0 / 30.0));
    assert!(w.view.map.shown.dist > 5_000.0, "eased out: {}", w.view.map.shown.dist);
    // Closing goes straight back to flight while the camera blends in.
    let w = update(w, Msg::ToggleMap);
    assert_eq!(w.view.mode, Mode::Flight);
    assert!(w.view.map.closing.is_some());
    let w = frame(w, &idle, vec![], 1, 1.0 / 30.0);
    assert!(w.view.cam.pos.distance(me(&w).body.pos) > 2_000.0, "the camera starts out where the map was");
    let w = (0..40).fold(w, |w, _| frame(w, &idle, vec![], 1, 1.0 / 30.0));
    assert!(w.view.map.closing.is_none(), "the blend should be done");
    assert!(w.view.cam.pos.distance(me(&w).body.pos) < 300.0, "back on the chase camera");
}

#[test]
fn asteroid_fields_are_targets_you_can_warp_to() {
    let w = peace(update(gen::new_world(63), Msg::Undock));
    let here = w.here();
    let f = w.sys(here).fields[0];
    let t = Target::Field(f as u16);
    assert!(driftlight::ui::update::contacts(&w).iter().any(|(x, _)| *x == t), "fields are on the overview");
    let field = w.galaxy.fields[f].clone();
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { body: Body { pos: field.center + Vec3::new(30_000.0, 0.0, 0.0), rot: Quat::IDENTITY, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s });
    let w = update(w, Msg::WarpTo(t, 0.0));
    assert!(me(&w).warp.is_some(), "should align to warp");
    let w = (0..40).fold(w, |w, _| if me(&w).warp.is_some() { tick(w, 1.0) } else { w });
    let d = me(&w).body.pos.distance(field.center);
    assert!(d < field.radius + 600.0, "should land at the field's edge: {d:.0} (radius {:.0})", field.radius);
}

#[test]
fn moving_back_to_the_middle_folds_an_open_ring() {
    use driftlight::ui::radial;
    use driftlight::ui::widgets::Screen;
    let w = peace(update(gen::new_world(64), Msg::Undock));
    let st = w.stations.values().find(|s| s.system == w.here()).unwrap().id;
    let at = Vec2::new(800.0, 450.0);
    let w = update(w, Msg::RadialOpen(at, Subject::Target(Target::Station(st))));
    let w = update(w, Msg::RadialExpand(Some(1)));
    let sc = Screen { mouse: at, ..Screen::scaled(1600.0, 900.0, 0) };
    assert_eq!(radial::hover(&w, &sc, at), Some(Msg::RadialExpand(None)));
}

#[test]
fn looking_round_keeps_the_ship_up() {
    let w = update(gen::new_world(65), Msg::Undock);
    let pid = w.player.ship;
    let rolled = Quat::from_rotation_z(1.0);
    let w = w.with_ship(pid, |s| Ship { body: Body { rot: rolled, spin: Vec3::ZERO, ..s.body }, ..s });
    let w = update(w, Msg::CamOrbit(Vec2::new(120.0, -40.0)));
    let w = tick(w, 2.0);
    let up = w.view.cam.rot * Vec3::Y;
    let ship_up = me(&w).body.rot * Vec3::Y;
    let look = w.view.cam.rot * Vec3::NEG_Z;
    let want = (ship_up - look * ship_up.dot(look)).normalize();
    assert!(up.dot(want) > 0.98, "camera up {up} should follow the ship's {ship_up}");
}

#[test]
fn pressing_on_a_model_finds_it_not_just_its_marker() {
    use driftlight::ui::widgets::{hot, Screen};
    use driftlight::ui::{camera::camera, view::view};
    let w = driftlight::sim::demo::stage(gen::new_world(42), "rocks");
    let w = tick(w, 0.5);
    let Some(Target::Asteroid(id)) = w.view.target else { panic!("the demo targets a rock") };
    let rock = w.asteroids[&id].clone();
    let sc = Screen::scaled(1600.0, 900.0, 0);
    let cam = camera(&w, sc.w / sc.h);
    let centre = cam.project(rock.pos, sc.size()).expect("the rock is in view");
    // Halfway from its centre to its edge on screen, well off the marker.
    let px = cam.pixels_per_unit(cam.depth(rock.pos), sc.h) * rock.radius * 0.5;
    let p = centre + Vec2::new(px, px * 0.3);
    let widgets = view(&w, &Screen { mouse: p, ..sc }, &cam);
    assert_eq!(hot(&widgets, p), Some(&Msg::Approach(Target::Asteroid(id))));
}

#[test]
fn taking_direct_control_turns_the_ship_to_the_camera() {
    use driftlight::ui::{frame, input::{messages, Input}};
    let w = peace(update(gen::new_world(66), Msg::Undock));
    let p = open_space(&w);
    let w = at_rest(w, p);
    // Look off to the side and up a little, then take the helm.
    let w = update(w, Msg::CamOrbit(Vec2::new(-260.0, -60.0)));
    let w = tick(w, 1.0);
    let look = w.view.cam.rot * Vec3::NEG_Z;
    assert!(me(&w).body.forward().dot(look) < 0.9, "the camera should look away from the nose first");
    let held = Input { direct: true, screen: Vec2::new(1600.0, 900.0), mouse: Vec2::new(800.0, 450.0), ..Input::default() };
    let w = (0..2400).fold(w, |w, _| {
        let msgs = messages(&w, &held);
        frame(w, &held, msgs, 1, 1.0 / 30.0)
    });
    let fwd = me(&w).body.forward();
    assert!(fwd.dot(look) > 0.99, "the ship should have turned to where the camera looked: {}", fwd.dot(look));
    assert!(!w.view.catchup);
    // And rolled to the camera's up, so the view doesn't snap.
    let up = me(&w).body.rot * Vec3::Y;
    assert!(up.dot(w.view.cam.rot * Vec3::Y) > 0.99, "the ship should be upright to the camera: {}", up.dot(w.view.cam.rot * Vec3::Y));
}

#[test]
fn w_reaches_full_throttle_against_an_obstacle() {
    use driftlight::ui::{frame, input::Input};
    use miniquad::KeyCode;
    let w = peace(update(gen::new_world(74), Msg::Undock));
    let rock = w.asteroids.values().filter(|a| a.system == w.here()).max_by(|a, b| a.radius.total_cmp(&b.radius)).unwrap().clone();
    // Parked nose-first against the rock.
    let w = at_rest(w, rock.pos + Vec3::new(0.0, 0.0, rock.radius * 1.6));
    let sc = Vec2::new(1600.0, 900.0);
    let off = Input { screen: sc, ..Input::default() };
    let w = (0..120).fold(w, |w, _| frame(w, &off, vec![], 1, 1.0 / 30.0));
    let mut held = Input { screen: sc, ..Input::default() };
    held.held.insert(KeyCode::W);
    let w = (0..60).fold(w, |w, _| frame(w, &held, vec![], 1, 1.0 / 30.0));
    // The rock holds the ship well under the speed full throttle means.
    let along = me(&w).body.vel.dot(me(&w).body.forward()) / me(&w).stats().speed();
    assert!(along < 0.6, "the rock should be in the way: {along:.2}");
    let w = (0..30).fold(w, |w, _| frame(w, &off, vec![], 1, 1.0 / 30.0));
    assert_eq!(w.view.set_speed, Some(1.0), "2 s of W should set full throttle");
    assert!(me(&w).throttle > 0.95, "the engines should burn at full: {}", me(&w).throttle);
}

#[test]
fn the_throttle_stays_down_with_the_afterburner_lit() {
    use driftlight::ui::{frame, input::Input};
    use miniquad::KeyCode;
    let w = peace(update(gen::new_world(75), Msg::Undock));
    let p = open_space(&w);
    let w = at_rest(w, p);
    let burner = me(&w).modules.iter().position(|m| *m == driftlight::sim::design::ModuleKind::Afterburner).expect("the starter has a burner");
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { active: vec![(driftlight::sim::world::Ability::Module(burner as u8), None)], flux: 0.0, ..s });
    let sc = Vec2::new(1600.0, 900.0);
    let mut held = Input { screen: sc, ..Input::default() };
    held.held.insert(KeyCode::W);
    let w = (0..90).fold(w, |w, _| frame(w, &held, vec![], 1, 1.0 / 30.0));
    let mut brake = Input { screen: sc, ..Input::default() };
    brake.held.insert(KeyCode::S);
    let w = (0..6).fold(w, |w, _| frame(w, &brake, vec![], 1, 1.0 / 30.0));
    let off = Input { screen: sc, ..Input::default() };
    let w = (0..90).fold(w, |w, _| frame(w, &off, vec![], 1, 1.0 / 30.0));
    let set = w.view.set_speed.unwrap();
    assert!(driftlight::sim::flight::burning(me(&w)), "the burner went out");
    assert!(set < 0.9, "pulling back should lower the throttle: {set}");
    assert!(me(&w).throttle < 2.2 * 0.95, "the engines shouldn't be at full burn: {}", me(&w).throttle);
}

#[test]
fn bumping_a_rock_keeps_the_engines_burning() {
    use driftlight::ui::{frame, input::Input};
    use miniquad::KeyCode;
    let w = peace(update(gen::new_world(70), Msg::Undock));
    let rock = w.asteroids.values().filter(|a| a.system == w.here()).max_by(|a, b| a.radius.total_cmp(&b.radius)).unwrap().clone();
    // Up to speed with W, then let go, nose on the rock.
    let w = at_rest(w, rock.pos + Vec3::new(0.0, 0.0, rock.radius + 900.0));
    let sc = Vec2::new(1600.0, 900.0);
    let mut held = Input { screen: sc, ..Input::default() };
    held.held.insert(KeyCode::W);
    let w = (0..150).fold(w, |w, _| frame(w, &held, vec![], 1, 1.0 / 30.0));
    let off = Input { screen: sc, ..Input::default() };
    let w = (0..12).fold(w, |w, _| frame(w, &off, vec![], 1, 1.0 / 30.0));
    let set = w.view.set_speed.expect("letting go sets a speed");
    assert!(set > 0.5, "set {set}");
    let mut w = w;
    let mut worst = f32::MAX;
    for _ in 0..600 {
        w = frame(w, &off, vec![], 1, 1.0 / 30.0);
        let a = &w.asteroids[&rock.id];
        let d = me(&w).body.pos - a.pos;
        let surf = driftlight::content::structures::rock_form(a.variant).surface(a.rot(w.time).inverse() * d.normalize()) * a.radius;
        worst = worst.min(d.length() - surf);
    }
    assert!(worst > me(&w).stats().radius * 0.9, "the ship sank into the rock: clearance {worst:.1}");
    assert_eq!(w.view.set_speed, Some(set), "the bump changed the set speed");
    assert!(me(&w).throttle > set * 0.9, "the engines died on contact: {}", me(&w).throttle);
}

#[test]
fn the_predicted_path_is_the_flown_path() {
    let w = peace(update(gen::new_world(71), Msg::Undock));
    let p = open_space(&w);
    let pid = w.player.ship;
    let c = Controls { thrust: Vec3::new(0.0, 0.0, -0.8), turn: Vec3::new(0.3, 0.6, 0.0), ..Controls::default() };
    let w = w.with_ship(pid, |s| Ship { body: Body { pos: p, rot: Quat::IDENTITY, vel: Vec3::NEG_Z * 60.0, spin: Vec3::ZERO }, controls: c, ..s });
    let path = driftlight::sim::flight::predict(&w, me(&w), 2.0, 0.5, &|_| None);
    assert_eq!(path.len(), 4);
    let flown = (0..120).fold(w, |w, _| step::step(w.with_ship(pid, |s| Ship { controls: c, ..s }), 1.0 / 60.0));
    let miss = path.last().unwrap().pos.distance(me(&flown).body.pos);
    assert!(miss < 1.0, "predicted end {miss:.2} m off the real one");
}

#[test]
fn taking_over_another_ship() {
    let w = peace(update(gen::new_world(72), Msg::Undock));
    let old = w.player.ship;
    let them = w.ships.values().find(|s| !s.is_player() && s.system == w.here()).unwrap().id;
    let cargo = w.ships[&them].cargo.clone();
    let w = update(w, Msg::MindSwap(them));
    assert_eq!(w.player.ship, them);
    assert!(me(&w).is_player() && !w.ships[&old].is_player(), "brains not swapped");
    assert_eq!(me(&w).cargo, cargo, "you get their hold too");
    // Your old body flies on its own now.
    let w = tick(w, 3.0);
    assert!(w.ships.get(&old).is_some_and(|s| !s.is_player()));
}

#[test]
fn a_tight_orbit_slows_to_hold_its_range() {
    let w = peace(update(gen::new_world(73), Msg::Undock));
    let p = open_space(&w);
    let rock = Asteroid { id: 999_999, system: w.here(), pos: p, radius: 20.0, ore: driftlight::sim::data::Commodity::Ore, amount: 100.0, variant: 1, axis: Vec3::Y, spin: 0.0, field: 0 };
    let w = World { asteroids: w.asteroids.update(rock.id, rock.clone()), ..w };
    let w = at_rest(w, p + Vec3::new(0.0, 0.0, 600.0));
    let t = Target::Asteroid(rock.id);
    let w = update(w, Msg::Orbit(t, 500.0));
    let w = tick(w, 40.0);
    let (_, lo, hi) = (0..120).fold((w, f32::MAX, 0.0f32), |(w, lo, hi), _| {
        let w = tick(w, 0.25);
        let d = me(&w).body.pos.distance(p) - 20.0;
        (w, lo.min(d), hi.max(d))
    });
    assert!(lo > 350.0 && hi < 650.0, "orbit swung between {lo:.0} and {hi:.0} m, wanted 500");
}

#[test]
fn zooming_out_of_a_system_rises_into_the_galaxy_seamlessly() {
    use driftlight::ui::map;
    let w = update(gen::new_world(74), Msg::Undock);
    let w = map::open(w);
    // Out to the system's limit, settled.
    let settle = |w: World| (0..200).fold(w, |w, _| map::animate(w, 1.0 / 30.0));
    let mut w = w;
    while w.view.map.scope == MapScope::System {
        let before = settle(update(w.clone(), Msg::MapZoom(-1.0)));
        if before.view.map.scope == MapScope::Galaxy {
            // The view across the switch: the same eye, the same blend.
            let g0 = map::galaxy_blend(&w);
            let e0 = map::system_view(&w).eye();
            let w1 = update(w.clone(), Msg::MapZoom(-1.0));
            let e1 = map::system_view(&w1).eye();
            assert!(e0.distance(e1) < e0.length() * 1e-3, "the camera jumped at the switch");
            assert!((map::galaxy_blend(&w1) - g0).abs() < 0.02, "the layers popped at the switch");
        }
        w = before;
    }
    assert!(map::galaxy_blend(&w) > 0.999);
}

#[test]
fn the_camera_turns_with_the_ship_without_lag() {
    let w = peace(update(gen::new_world(76), Msg::Undock));
    let p = open_space(&w);
    let w = at_rest(w, p);
    let w = tick(w, 1.0);
    let pid = w.player.ship;
    let c = Controls { turn: Vec3::new(0.0, 1.0, 0.0), ..Controls::default() };
    let w = (0..45).fold(w, |w, _| step::step(w.with_ship(pid, |s| Ship { controls: c, ..s }), 1.0 / 60.0));
    let fwd = me(&w).body.forward();
    let look = w.view.cam.rot * Vec3::NEG_Z;
    assert!(me(&w).body.spin.y.abs() > me(&w).stats().turn * 0.5, "the ship should be turning");
    assert!(fwd.dot(look) > 0.9999, "the camera trails the turn: {:.5}", fwd.dot(look));
}
