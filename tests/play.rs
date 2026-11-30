//! Player journeys driven through the same Msg/update path the UI uses.

use driftlight::fp::MapExt;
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
    let pirates: Vec<FactionId> = w.galaxy.with_ethos(Ethos::Pirate).collect();
    let w = w.with_player(|p| Player { rep: pirates.iter().fold(p.rep.clone(), |r, &f| r.update(f, 50.0)), ..p });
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
    // Nearly flux-capped: the first hit on its shields overloads it.
    let raiders = w.galaxy.pirates_near(me.system);
    let mark = gen::new_ship(id, "Test Mark", DesignKey { faction: raiders, role: Role::Courier, tier: 0, seed: 1 }, me.system, Body::at(target_pos, Quat::IDENTITY), Brain::Player);
    let cap = mark.stats().flux_cap;
    let pirate = Ship { brain: Brain::Pirate { lurk: target_pos, until: f64::MAX }, hull: 5.0, flux: cap - 1.0, ..mark };
    let w = World { ships: w.ships.update(id, pirate), ..w };
    let credits = w.player.credits;
    let w = w.with_ship(pid, |s| Ship { controls: Controls { fire: true, ..Default::default() }, ..s });
    let w = step::step(w, 1.0 / 30.0);
    let w = tick(w, 1.0);
    assert!(!w.ships.contains_key(&id), "pirate survived");
    assert!(w.player.credits > credits, "no bounty");
    assert_eq!(w.player.kills, 1);
    let navy = w.galaxy.with_ethos(Ethos::Military).next().unwrap();
    assert!(w.player.standing(navy) > 0.0, "the navy should appreciate it");
}

#[test]
fn buying_a_ship_trades_in_the_old_one() {
    let w = gen::new_world(16);
    let yard = w.stations.values().find(|s| s.kind == StationKind::Shipyard || s.kind == StationKind::Hub).unwrap().clone();
    let w = w.with_view(|v| View { mode: Mode::Docked { station: yard.id, tab: Tab::Shipyard }, ..v }).credit(100_000);
    let old = w.player_ship().unwrap().stats().price;
    let offer = *driftlight::sim::shipyard::offers(&w, yard.id).iter().find(|k| Design::of(**k).hull.rep_req <= 0.0).expect("something for sale");
    let w = update(w, Msg::BuyShip(offer));
    let s = w.player_ship().unwrap();
    assert_eq!(s.design, offer);
    assert_eq!(w.player.credits, 103_000 - (Design::of(offer).hull.price - old / 2));
    assert!(s.mounts.len() as u32 <= s.stats().slots && s.hull == s.stats().hull);
}

#[test]
fn hiring_crew_improves_the_ship() {
    let w = gen::new_world(17);
    let st = w.player.home;
    let pid = w.player.ship;
    let big = DesignKey { faction: w.galaxy.factions[0], role: Role::Capital, tier: 1, seed: 5 };
    let w = w.credit(50_000).with_ship(pid, |s| Ship { design: big, ..s }.refit());
    let cands = driftlight::sim::crew::candidates(&w, st);
    let w = cands.iter().fold(w, |w, c| update(w, Msg::Hire(c.name.clone())));
    assert_eq!(w.player.crew.len(), cands.len());
    let me = w.player_ship().unwrap();
    let eff = driftlight::sim::flight::effective_stats(&w, me);
    let base = me.stats();
    assert!(eff.speed() >= base.speed() && eff.gunnery >= base.gunnery && eff.mining >= base.mining);
    assert!(eff.speed() > base.speed() || eff.gunnery > base.gunnery || eff.mining > base.mining || eff.flux_diss > base.flux_diss);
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
    let gunship = DesignKey { faction: w.galaxy.factions[2], role: Role::Gunship, tier: 1, seed: 2 };
    let w = w.with_ship(pid, |s| Ship { design: gunship, hull: 1.0, shield_up: false, ..s }.refit());
    let w = driftlight::sim::combat::damage(w, driftlight::sim::events::Victim::Ship(pid), 50.0, driftlight::sim::data::DamageType::Energy, 9999, Vec3::ZERO);
    assert!(matches!(w.view.mode, Mode::Dead { .. }));
    let w = tick(w, 6.0);
    assert!(matches!(w.view.mode, Mode::Docked { .. }));
    assert_eq!(w.player_ship().unwrap().design, gen::starter(w.player.home as u64));
}

#[test]
fn shields_turn_damage_into_flux_until_overload() {
    use driftlight::sim::combat::damage;
    use driftlight::sim::data::DamageType;
    use driftlight::sim::events::Victim;
    let w = update(gen::new_world(21), Msg::Undock);
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { shield_up: true, ..s });
    let hull = w.player_ship().unwrap().hull;
    let w = damage(w, Victim::Ship(pid), 20.0, DamageType::Kinetic, 9999, Vec3::ZERO);
    let me = w.player_ship().unwrap();
    assert_eq!(me.hull, hull, "shields should take it");
    assert!(me.flux > 20.0, "kinetic is hard on shields: {}", me.flux);
    // Keep hammering: overload drops shields and the hull starts to suffer.
    let w = (0..40).fold(w, |w, _| damage(w, Victim::Ship(pid), 20.0, DamageType::Kinetic, 9999, Vec3::ZERO));
    let me = w.player_ship().unwrap();
    assert!(me.overload > 0.0 && !me.shielded());
    assert!(me.hull < hull);
}

#[test]
fn outfitting_swaps_weapons_for_credits() {
    let w = gen::new_world(22);
    let station = match w.view.mode { Mode::Docked { station, .. } => station, _ => panic!() };
    // Find a rack that sells something other than what we carry.
    let w = w.with_station(station, |s| Station { kind: StationKind::Shipyard, ..s });
    let w = w.credit(50_000);
    let before = w.player.credits;
    let old = w.player_ship().unwrap().mounts[0].kind;
    let w = update(w, Msg::Fit(0, WeaponKind::Autocannon));
    let me = w.player_ship().unwrap();
    assert_eq!(me.mounts[0].kind, WeaponKind::Autocannon);
    assert_eq!(w.player.credits, before - WeaponKind::Autocannon.stats().price + old.stats().price / 2);
    let w = update(w, Msg::Strip(0));
    assert!(w.player_ship().unwrap().mounts.is_empty());
    // Modules: fitting one costs grid and CPU and shows up in the stats.
    let me = w.player_ship().unwrap().clone();
    let free = w.player_ship().unwrap().modules.len();
    let w = w.with_ship(me.id, |s| Ship { modules: Default::default(), ..s }.refit());
    let cargo0 = w.player_ship().unwrap().stats().cargo;
    let w = update(w, Msg::FitModule(ModuleKind::CargoExpander));
    let me = w.player_ship().unwrap();
    assert_eq!(me.modules.len(), 1, "had {free} before");
    assert!(me.stats().cargo > cargo0);
    // A hull can't take more than its powergrid allows.
    let w = (0..10).fold(w, |w, _| update(w, Msg::FitModule(ModuleKind::Afterburner)));
    let r = driftlight::sim::shipyard::report(w.player_ship().unwrap());
    assert!(r.ok(), "overfitted: {r:?}");
}

#[test]
fn wrecks_leave_pods_that_can_be_scooped() {
    let w = update(gen::new_world(23), Msg::Undock);
    let me = w.player_ship().unwrap().clone();
    let (id, w) = w.fresh_id();
    let mut victim = gen::new_ship(id, "Loot Piñata", DesignKey { faction: w.galaxy.factions[0], role: Role::Hauler, tier: 0, seed: 4 }, me.system, Body::at(me.body.pos + Vec3::new(0.0, 0.0, 30.0), Quat::IDENTITY), Brain::Player);
    victim.cargo = victim.cargo.update(Commodity::Food, 40);
    let w = World { ships: w.ships.update(id, Ship { brain: Brain::Trader(TradeStage::Pick), ..victim }), ..w };
    let w = driftlight::sim::combat::damage(w, driftlight::sim::events::Victim::Ship(id), 99_999.0, driftlight::sim::data::DamageType::Explosive, 4242, Vec3::ZERO);
    assert!(!w.pods.is_empty(), "no pod dropped");
    let held_before = cargo_total(&w.player_ship().unwrap().cargo);
    let w = tick(w, 0.5);
    assert!(cargo_total(&w.player_ship().unwrap().cargo) > held_before, "nothing scooped");
}

#[test]
fn a_beam_laser_lands_the_instant_it_fires_and_draws_a_beam() {
    let w = update(gen::new_world(15), Msg::Undock);
    let pid = w.player.ship;
    let me = w.player_ship().unwrap().clone();
    let (id, w) = w.fresh_id();
    // Far enough that a pulse bolt would still be in flight a step later.
    let target_pos = me.body.pos + me.body.forward() * 1_200.0;
    let raiders = w.galaxy.pirates_near(me.system);
    let mark = gen::new_ship(id, "Test Mark", DesignKey { faction: raiders, role: Role::Courier, tier: 0, seed: 1 }, me.system, Body::at(target_pos, Quat::IDENTITY), Brain::Pirate { lurk: target_pos, until: f64::MAX });
    let mark = Ship { shield_up: false, ..mark };
    let hull = mark.hull;
    let w = World { ships: w.ships.update(id, mark), ..w };
    let w = w.with_ship(pid, |s| Ship { mounts: mounts([WeaponKind::BeamLaser]), controls: Controls { fire: true, ..Default::default() }, ..s });
    let w = step::step(w, 1.0 / 30.0);
    assert!(w.projectiles.iter().all(|p| p.owner != pid), "a beam fires no bolts");
    let beam = w.lasers.iter().find(|l| l.owner == pid).expect("a beam is drawn");
    assert!(beam.hit && (beam.len - 1_200.0).abs() < 40.0, "the beam should end on the mark, len {}", beam.len);
    // (It may have raised its shields this step: then the hit is flux.)
    let m = &w.ships[&id];
    assert!(m.hull < hull || m.flux > 0.0, "the hit should land at once");
    // Let go and the beam goes out.
    let w = w.with_ship(pid, |s| Ship { controls: Controls::default(), ..s });
    let w = tick(w, 0.5);
    assert!(w.lasers.iter().all(|l| l.owner != pid));
}

#[test]
fn a_destroyed_ship_tumbles_burning_then_blows_apart() {
    let w = update(gen::new_world(15), Msg::Undock);
    let me = w.player_ship().unwrap().clone();
    let (id, w) = w.fresh_id();
    let pos = me.body.pos + me.body.forward() * 300.0;
    let raiders = w.galaxy.pirates_near(me.system);
    let mark = gen::new_ship(id, "Test Mark", DesignKey { faction: raiders, role: Role::Courier, tier: 0, seed: 1 }, me.system, Body::at(pos, Quat::IDENTITY), Brain::Pirate { lurk: pos, until: f64::MAX });
    let w = World { ships: w.ships.update(id, Ship { hull: 1.0, shield_up: false, ..mark }), ..w };
    let w = driftlight::sim::combat::damage(w, driftlight::sim::events::Victim::Ship(id), 50.0, DamageType::Kinetic, me.id, pos);
    assert!(!w.ships.contains_key(&id), "the ship is gone from play");
    assert_eq!(w.husks.len(), 1, "its hulk lingers");
    let w = tick(w, 3.0);
    assert!(w.husks.is_empty(), "the hulk should have blown");
    assert!(w.fx.iter().any(|f| matches!(f.kind, FxKind::Chunk(_))), "pieces of hull fly");
    assert!(w.fx.iter().any(|f| f.kind == FxKind::Ember), "embers fly");
}

#[test]
fn boarding_pods_fly_breach_fight_and_leave_ship_derelict() {
    let w = update(gen::new_world(15), Msg::Undock);
    let pid = w.player.ship;
    // Just the player and the mark: NPCs warp in fast enough to join the fight.
    let others: Vec<Id> = w.ships.keys().copied().filter(|&k| k != pid).collect();
    let w = World { ships: others.iter().fold(w.ships.clone(), |ships, k| ships.without(k)), ..w };
    let me = w.player_ship().unwrap().clone();
    let (id, w) = w.fresh_id();
    let pos = me.body.pos + me.body.forward() * 350.0;
    let raiders = w.galaxy.pirates_near(me.system);
    let mark = gen::new_ship(
        id,
        "Test Raider",
        DesignKey { faction: raiders, role: Role::Courier, tier: 0, seed: 1 },
        me.system,
        Body::at(pos, Quat::IDENTITY),
        Brain::Pirate { lurk: pos, until: f64::MAX },
    );
    let mark = Ship { shield_up: false, ..mark };
    let w = World { ships: w.ships.update(id, mark), ..w };
    let w = w.with_ship(pid, |s| {
        let cargo = driftlight::sim::economy::add_cargo(s.cargo, Commodity::Munitions, 4);
        Ship {
            mounts: mounts([WeaponKind::BoardingPod, WeaponKind::BoardingPod]),
            cargo,
            target: Some(id),
            controls: Controls { fire2: true, ..Default::default() },
            ..s
        }
    });
    let w = step::step(w, 1.0 / 30.0);
    assert!(
        w.projectiles.iter().any(|p| p.owner == pid && p.kind == ProjectileKind::BoardingPod),
        "boarding pod should launch as a BoardingPod projectile"
    );
    let w = w.with_ship(pid, |s| Ship { controls: Controls::default(), ..s });
    // Let the pods fly in, breach, and resolve the internal fight.
    let w = tick(w, 2.5);
    assert!(w.boardings.contains_key(&id), "boarding fight should be active inside the target");
    assert!(
        w.view.notes.iter().any(|n| n.text.contains("Test Raider") && n.text.contains("droids")),
        "breach note should report the assault on the target"
    );
    let w = tick(w, 30.0);
    let mark = &w.ships[&id];
    assert!(mark.is_derelict(), "two pods of droids should overwhelm a courier and leave it derelict");
    assert!(mark.subsys.iter().all(|&x| x <= 0.0), "derelict ship should have all subsystems disabled");
    assert!(!w.pods.is_empty(), "victorious droids should eject the target's hold as salvage");
    assert!(
        w.view.notes.iter().any(|n| n.text.contains("BRIDGE TAKEN")),
        "capture note should announce bridge takeover"
    );
}

#[test]
fn enemy_boarding_player_ship_reports_crew_and_turret_defense() {
    let w = update(gen::new_world(15), Msg::Undock);
    let pid = w.player.ship;
    let me = w.player_ship().unwrap().clone();
    let (eid, w) = w.fresh_id();
    let raiders = w.galaxy.pirates_near(me.system);
    let enemy = gen::new_ship(
        eid,
        "Corsair",
        DesignKey { faction: raiders, role: Role::Fighter, tier: 0, seed: 2 },
        me.system,
        Body::at(me.body.pos + Vec3::new(0.0, 0.0, -300.0), Quat::IDENTITY),
        Brain::Pirate { lurk: me.body.pos, until: f64::MAX },
    );
    let w = World { ships: w.ships.update(eid, enemy), ..w }.with_player(|mut p| {
        p.crew.push(CrewMember { name: "Kael".into(), role: CrewRole::Engineer, skill: 5, wage: 100 });
        p.crew.push(CrewMember { name: "Vera".into(), role: CrewRole::Gunner, skill: 5, wage: 100 });
        p
    });
    let w = driftlight::sim::boarding::breach(w, pid, eid, me.body.pos);
    let b = w.boardings.get(&pid).expect("player ship should be under boarding");
    assert!(b.defenders >= 8 && b.turrets >= 2, "hired crew and engineer should bolster internal defenses");
    assert!(
        w.view.notes.iter().any(|n| n.text.contains("HULL BREACH")),
        "breach alert should warn the player"
    );
    let w = tick(w, 20.0);
    assert!(!w.boardings.contains_key(&pid), "well-crewed ship with turrets should clear a single pod");
    assert!(
        w.view.notes.iter().any(|n| n.text.contains("Boarders wiped out")),
        "player should get a message when internal security clears the decks"
    );
}

#[test]
fn npcs_warp_long_legs_and_fly_short_ones() {
    let w = update(gen::new_world(15), Msg::Undock);
    let me = w.player_ship().unwrap().clone();
    let at = me.body.pos + Vec3::new(0.0, 0.0, 600.0);
    let patrol = |id: Id, waypoint: Vec3| {
        let s = gen::new_ship(id, "Test Patrol", DesignKey { faction: me.faction, role: Role::Fighter, tier: 0, seed: 1 }, me.system, Body::at(at, Quat::IDENTITY), Brain::Patrol { waypoint, until: f64::MAX });
        Ship { faction: me.faction, ..s }
    };
    let (far, w) = w.fresh_id();
    let (near, w) = w.fresh_id();
    let w = World { ships: w.ships.update(far, patrol(far, at + Vec3::new(30_000.0, 0.0, 0.0))).update(near, patrol(near, at + Vec3::new(3_000.0, 0.0, 0.0))), ..w };
    let w = step::step(w, 1.0 / 30.0);
    assert!(w.ships[&far].warp.is_some(), "a patrol with a 30 km leg should warp");
    assert!(w.ships[&near].warp.is_none(), "a 3 km leg is flown");
    // Turning to align takes a while (a quarter turn), then about 7 s in
    // warp; once there it may well warp on to its next waypoint, so track
    // the farthest it got.
    let (_, farthest) = (0..25 * 30).fold((w, 0.0f32), |(w, d), _| {
        let w = step::step(w, 1.0 / 30.0);
        let d = d.max(w.ships[&far].body.pos.distance(at));
        (w, d)
    });
    assert!(farthest > 20_000.0, "the warp should carry it most of the way: {farthest:.0}");
}

#[test]
fn heavy_and_light_npcs_turn_onto_a_heading_without_swinging_past() {
    let w = update(gen::new_world(15), Msg::Undock);
    let me = w.player_ship().unwrap().clone();
    let at = me.body.pos + Vec3::new(0.0, 0.0, 2_000.0);
    // A quarter turn onto a point off to the side, close enough to fly.
    let goal = at + Vec3::new(3_000.0, 0.0, 0.0);
    [Role::Fighter, Role::Hauler, Role::Capital].into_iter().for_each(|role| {
        let (id, w) = w.clone().fresh_id();
        let s = gen::new_ship(id, "Test", DesignKey { faction: me.faction, role, tier: 2, seed: 1 }, me.system, Body::at(at, Quat::IDENTITY), Brain::Patrol { waypoint: goal, until: f64::MAX });
        let w = World { ships: w.ships.update(id, Ship { faction: me.faction, ..s }), ..w };
        let st = w.ships[&id].stats();
        // How far past the line to the goal the nose swings, radians.
        let (_, past, settled) = (0..30 * 30).fold((w, 0.0f32, None), |(w, past, settled), i| {
            let w = step::step(w, 1.0 / 30.0);
            let s = &w.ships[&id];
            let local = s.body.rot.inverse() * (goal - s.body.pos).normalize();
            let off = (-local.x).atan2(-local.z);
            let past = past.max(off);
            let settled = settled.or_else(|| (off.abs() < 0.02 && s.body.spin.y.abs() < 0.02).then_some(i as f32 / 30.0));
            (w, past, settled)
        });
        eprintln!("{role:?}: turn {:.2} rad/s, spin accel {:.2} rad/s², swung past by {:.3} rad, settled at {settled:?} s", st.turn, st.spin_accel(), past);
        assert!(past < 0.1, "{role:?} should not swing far past the heading: {past:.3} rad");
        assert!(settled.is_some(), "{role:?} should settle on the heading");
    });
}
