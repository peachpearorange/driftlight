//! Player journeys driven through the same Msg/update path the UI uses.

use driftlight::sim::data::*;
use driftlight::sim::world::*;
use driftlight::sim::{gen, step};
use driftlight::ui::msg::Msg;
use driftlight::ui::update::update;
use glam::{Quat, Vec3};

fn tick(w: World, secs: f32) -> World {
    (0..(secs * 30.0) as usize).fold(w, |w, _| step::step(w, 1.0 / 30.0))
}

fn place_player(w: World, pos: Vec3, rot: Quat) -> World {
    let pid = w.player.ship;
    w.with_ship(pid, |s| Ship { body: Body { pos, rot, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s })
}

#[test]
fn undock_fly_and_redock() {
    let w = gen::new_world(11);
    let home = w.player.home;
    let w = update(w, Msg::Undock);
    assert_eq!(w.view.mode, Mode::Flight);
    let w = tick(w, 1.0);
    let w = update(w, Msg::Dock);
    assert!(matches!(w.view.mode, Mode::Docked { station, .. } if station == home));
}

#[test]
fn jumping_through_a_gate_changes_system() {
    let w = update(gen::new_world(12), Msg::Undock);
    let gate = w.gates.values().find(|g| g.system == w.here()).unwrap().clone();
    let w = place_player(w, gate.pos + Vec3::X * 50.0, Quat::IDENTITY);
    let w = update(w, Msg::Jump);
    assert_eq!(w.here(), gate.to);
    // Arrived near the return gate.
    let back = w.gate_between(gate.to, gate.system).unwrap();
    assert!(w.player_ship().unwrap().body.pos.distance(back.pos) < 600.0);
}

#[test]
fn autopilot_follows_a_route_across_systems() {
    let w = update(gen::new_world(13), Msg::Undock);
    let here = w.here();
    let far = w.galaxy.systems.iter().map(|s| s.id).max_by_key(|&s| w.galaxy.hops(here, s)).unwrap();
    let hops = w.galaxy.hops(here, far);
    let w = update(w, Msg::PlotRoute(far));
    assert!(w.view.autopilot);
    // Make the trip safe: nobody hates us for this test.
    let w = w.with_player(|p| Player { rep: p.rep.update(DRIFT, 50.0), ..p });
    let w = (0..hops * 4).fold(w, |w, _| if w.here() == far { w } else { tick(w, 30.0) });
    assert_eq!(w.here(), far, "autopilot did not arrive after {hops} hops");
}

#[test]
fn mining_fills_the_hold() {
    let w = update(gen::new_world(14), Msg::Undock);
    let rock = w.asteroids.values().find(|a| a.system == w.here() && a.ore == Commodity::Ore && a.radius > 12.0).unwrap().clone();
    let start = rock.pos + Vec3::Z * (rock.radius + 60.0);
    let w = place_player(w, start, Quat::IDENTITY);
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { controls: Controls { mine: true, ..Default::default() }, ..s });
    let w = tick(w, 10.0);
    let held = w.player_ship().unwrap().cargo.get(&rock.ore).copied().unwrap_or(0);
    assert!(held >= 5, "mined only {held}");
}

#[test]
fn shooting_a_pirate_to_death_pays_a_bounty() {
    let w = update(gen::new_world(15), Msg::Undock);
    let pid = w.player.ship;
    let me = w.player_ship().unwrap().clone();
    let (id, w) = w.fresh_id();
    let target_pos = me.body.pos + me.body.forward() * 200.0;
    let pirate = Ship { brain: Brain::Pirate { lurk: target_pos, until: f64::MAX }, hull: 5.0, shield: 0.0, ..gen::new_ship(id, "Test Mark", ShipClass::Wren, DRIFT, me.system, Body::at(target_pos, Quat::IDENTITY), Brain::Player) };
    let w = World { ships: w.ships.update(id, pirate), ..w };
    let credits = w.player.credits;
    let w = w.with_ship(pid, |s| Ship { controls: Controls { fire: true, ..Default::default() }, ..s });
    let w = step::step(w, 1.0 / 30.0);
    let w = tick(w, 0.5);
    assert!(!w.ships.contains_key(&id), "pirate survived");
    assert!(w.player.credits > credits, "no bounty");
    assert_eq!(w.player.kills, 1);
    assert!(w.player.standing(NAVY) > 0.0, "the Navy should appreciate it");
}

#[test]
fn buying_a_ship_trades_in_the_old_one() {
    let w = gen::new_world(16);
    let yard = w.stations.values().find(|s| s.kind == StationKind::Shipyard || s.kind == StationKind::Hub).unwrap().clone();
    let w = w.with_view(|v| View { mode: Mode::Docked { station: yard.id, tab: Tab::Shipyard }, ..v }).credit(100_000);
    let w = update(w, Msg::BuyShip(ShipClass::Mule));
    let s = w.player_ship().unwrap();
    assert_eq!(s.class, ShipClass::Mule);
    assert_eq!(w.player.credits, 103_000 - (ShipClass::Mule.stats().price - ShipClass::Wren.stats().price / 2));
}

#[test]
fn hiring_crew_improves_the_ship() {
    let w = gen::new_world(17);
    let st = w.player.home;
    let pid = w.player.ship;
    let w = w.credit(50_000).with_ship(pid, |s| Ship { class: ShipClass::Sovereign, ..s });
    let cands = driftlight::sim::crew::candidates(&w, st);
    let w = cands.iter().fold(w, |w, c| update(w, Msg::Hire(c.name.clone())));
    assert_eq!(w.player.crew.len(), cands.len());
    let me = w.player_ship().unwrap();
    let eff = driftlight::sim::flight::effective_stats(&w, me);
    let base = me.stats();
    assert!(eff.speed >= base.speed && eff.damage >= base.damage && eff.mining >= base.mining);
    assert!(eff.speed > base.speed || eff.damage > base.damage || eff.mining > base.mining || eff.shield_regen > base.shield_regen);
}

#[test]
fn facilities_earn_money() {
    let w = gen::new_world(18);
    let st = w.player.home;
    let w = w.with_view(|v| View { mode: Mode::Docked { station: st, tab: Tab::Industry }, ..v }).credit(20_000);
    let w = update(w, Msg::Build(FacilityKind::MiningRig));
    assert_eq!(w.facilities.len(), 1);
    let before = w.player.credits;
    let w = tick(w, 65.0);
    assert!(w.player.credits > before, "facility never sold anything");
}

#[test]
fn death_respawns_at_home_in_a_wren() {
    let w = update(gen::new_world(19), Msg::Undock);
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { class: ShipClass::Warden, hull: 1.0, shield: 0.0, ..s });
    let w = driftlight::sim::combat::damage(w, driftlight::sim::events::Victim::Ship(pid), 50.0, 9999, Vec3::ZERO);
    assert!(matches!(w.view.mode, Mode::Dead { .. }));
    let w = tick(w, 6.0);
    assert!(matches!(w.view.mode, Mode::Docked { .. }));
    assert_eq!(w.player_ship().unwrap().class, ShipClass::Wren);
}
