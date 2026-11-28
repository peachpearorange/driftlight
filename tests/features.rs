//! Exploration, fleets and the Fallout-style systems, driven through the
//! same Msg/update path the UI uses.

use driftlight::fp::MapExt;
use driftlight::sim::data::*;
use driftlight::sim::world::*;
use driftlight::sim::{fleets, gen, sites, step, tacs, workshop};
use driftlight::ui::msg::Msg;
use driftlight::ui::update::update;
use glam::{Quat, Vec3};

fn tick(w: World, secs: f32) -> World {
    (0..(secs * 30.0) as usize).fold(w, |w, _| step::step(w, 1.0 / 30.0))
}

fn place_player(w: World, pos: Vec3) -> World {
    let pid = w.player.ship;
    w.with_ship(pid, |s| Ship { body: Body { pos, rot: Quat::IDENTITY, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s })
}

/// Pirates and everyone else forgive us, so tests aren't ambushed.
fn peace(w: World) -> World {
    let all: Vec<FactionId> = w.galaxy.factions.clone();
    w.with_player(|p| Player { rep: all.iter().fold(p.rep.clone(), |r, &f| r.update(f, 60.0)), ..p })
}

fn kill_guards(w: World, site: Id) -> World {
    let ships = driftlight::fp::filter_vals(w.ships.clone(), |_, s| !matches!(s.brain, Brain::Guard { site: id, .. } if id == site));
    World { ships, ..w }
}

#[test]
fn every_system_has_signatures_and_scanning_resolves_them() {
    let w = gen::new_world(21);
    for sys in &w.galaxy.systems {
        assert!(w.sites.values().any(|s| s.system == sys.id && s.kind == SiteKind::Base), "no base in {}", sys.name);
        assert!(w.sites.values().any(|s| s.system == sys.id && s.kind.hidden() && !s.found()));
    }
    let w = peace(update(w, Msg::Undock));
    let site = w.sites.values().find(|s| s.system == w.here() && s.kind == SiteKind::Base).unwrap().clone();
    let w = place_player(w, site.pos + Vec3::X * 3_000.0);
    // Hold the scanner: a signature at 3 km resolves in well under a minute.
    let w = (0..60).fold(w, |w, _| tick(w.with_view(|v| View { scanning: true, ..v }), 1.0));
    assert!(w.sites[&site.id].found(), "scan only reached {:.2}", w.sites[&site.id].scan);
}

#[test]
fn a_pirate_base_runs_three_pockets_to_a_legendary_and_his_strongbox() {
    let w = update(gen::new_world(22), Msg::Undock);
    let id = w.sites.values().find(|s| s.system == w.here() && s.kind == SiteKind::Base).unwrap().id;
    let w = World { sites: driftlight::fp::update(w.sites.clone(), &id, |s| Site { scan: 1.0, ..s }), ..w };
    let site = w.sites[&id].clone();
    let w = place_player(w, site.pos);
    let w = update(w, Msg::Jump);
    let me = w.player_ship().unwrap().body.pos;
    assert_eq!(site.room_at(me), Some(0), "the entrance gate should lead into pocket 1");
    assert!(w.ships.values().any(|s| matches!(s.brain, Brain::Guard { site: x, .. } if x == id)), "pocket 1 should be guarded");
    // Locked until the guards are gone.
    let w = place_player(w, site.exit_gate(0));
    let w = update(w, Msg::Jump);
    assert_eq!(site.room_at(w.player_ship().unwrap().body.pos), Some(0));
    let w = kill_guards(w, id);
    let w = update(w, Msg::Jump);
    assert_eq!(site.room_at(w.player_ship().unwrap().body.pos), Some(1));
    let w = kill_guards(w, id);
    let w = place_player(w, site.exit_gate(1));
    let w = update(w, Msg::Jump);
    assert_eq!(site.room_at(w.player_ship().unwrap().body.pos), Some(2));
    assert!(w.ships.values().any(|s| s.legend.is_some() && matches!(s.brain, Brain::Guard { site: x, .. } if x == id)), "the final pocket should hold a legendary");
    let bx = w.caches.values().find(|c| c.site == Some(id) && c.kind == CacheKind::Strongbox).expect("a strongbox").clone();
    // Crack it: park beside it and hold still.
    let w = kill_guards(w, id);
    let w = place_player(w, bx.pos + Vec3::X * 60.0);
    let w = update(w, Msg::Interact);
    assert_eq!(w.player.cracking, Some(bx.id));
    let before = w.player.credits;
    let w = tick(w, 15.0);
    assert!(!w.caches.contains_key(&bx.id), "the strongbox should be open");
    assert!(w.player.credits > before, "its credits should be scooped");
    // And home again through the last gate.
    let w = place_player(w, site.exit_gate(2));
    let w = update(w, Msg::Jump);
    assert!(w.player_ship().unwrap().body.pos.distance(site.pos) < 2_000.0);
}

#[test]
fn legendaries_mutate_once_and_drop_their_weapon() {
    let w = peace(update(gen::new_world(23), Msg::Undock));
    let pid = w.player.ship;
    let me = w.player_ship().unwrap().clone();
    let (id, w) = w.fresh_id();
    let d = DesignKey { faction: w.galaxy.pirates_near(me.system), role: Role::Gunship, tier: 1, seed: 5 };
    let foe = sites::legendary(gen::new_ship(id, "Gristle", d, me.system, Body::at(me.body.pos + Vec3::Z * -300.0, Quat::IDENTITY), Brain::Pirate { lurk: me.body.pos, until: 0.0 }), LegendFx::Explosive);
    let max = foe.stats().hull;
    let w = World { ships: w.ships.update(id, foe), ..w };
    let hit = |w: World, amount: f32| driftlight::sim::combat::damage(w, driftlight::sim::events::Victim::Ship(id), amount, DamageType::Energy, pid, Vec3::ZERO);
    let w = hit(w, max * 0.6);
    let s = &w.ships[&id];
    assert!(s.legend.unwrap().mutated && s.hull > max * 0.6, "should mutate and heal");
    let w = hit(w, max * 2.0);
    assert!(!w.ships.contains_key(&id));
    let pod = w.pods.values().find(|p| !p.items.is_empty()).expect("a legendary drop").clone();
    let w = place_player(w, pod.pos);
    let w = tick(w, 0.5);
    assert!(w.player.stash.iter().any(|l| matches!(l, Loot::Weapon { legend: Some(LegendFx::Explosive), .. })));
    assert!(!w.player.scrap.is_empty(), "wrecks give components");
}

#[test]
fn workshop_tunes_and_stash_swaps() {
    let w = gen::new_world(24);
    let w = w.with_player(|p| Player { scrap: Scrap::ALL.iter().map(|&s| (s, 20u32)).collect(), stash: vec![Loot::Weapon { kind: WeaponKind::Autocannon, legend: Some(LegendFx::Rapid), tune: None }], ..p });
    let w = update(w, Msg::Craft(0, Tune::Capacitor));
    let m = w.player_ship().unwrap().mounts[0];
    assert_eq!(m.tune, Some(Tune::Capacitor));
    assert!(m.stats().damage > m.kind.stats().damage);
    assert_eq!(w.player.scrap_of(Scrap::Circuits), 16);
    let old = m.kind;
    let w = update(w, Msg::Equip(0, 0));
    let m = w.player_ship().unwrap().mounts[0];
    assert_eq!((m.kind, m.legend), (WeaponKind::Autocannon, Some(LegendFx::Rapid)));
    assert!(m.stats().cooldown < m.kind.stats().cooldown);
    assert!(matches!(w.player.stash[0], Loot::Weapon { kind, tune: Some(Tune::Capacitor), .. } if kind == old), "the old gun goes to the stash");
    let w = update(w, Msg::ScrapItem(0));
    assert!(w.player.stash.is_empty());
    assert!(workshop::can_afford(&w.player, Tune::Gyro.recipe()));
}

#[test]
fn tacs_disables_a_targeted_subsystem() {
    let w = peace(update(gen::new_world(25), Msg::Undock));
    let me = w.player_ship().unwrap().clone();
    let (id, w) = w.fresh_id();
    let d = DesignKey { faction: w.galaxy.pirates_near(me.system), role: Role::Fighter, tier: 0, seed: 1 };
    let foe = gen::new_ship(id, "Target", d, me.system, Body::at(me.body.pos + Vec3::Z * -200.0, Quat::IDENTITY), Brain::Pirate { lurk: me.body.pos, until: f64::MAX });
    let w = World { ships: w.ships.update(id, foe), ..w }.with_view(|v| View { target: Some(Target::Ship(id)), ..v });
    let w = update(w, Msg::Tacs);
    assert!(w.view.tacs.is_some());
    let w = (0..4).fold(w, |w, _| update(w, Msg::TacsQueue(Subsystem::Engines)));
    assert_eq!(w.view.tacs.as_ref().unwrap().queue.len(), 4, "100 AP buys four shots");
    let w = update(w, Msg::Tacs);
    assert!(w.view.tacs.is_none());
    assert!(w.player.ap < 5.0);
    let s = w.ships.get(&id);
    assert!(s.is_none_or(|s| s.subsys[0] < 1.0), "at least one shot should land at 200 m");
}

#[test]
fn fleet_battles_start_and_pay_for_kills() {
    let w = gen::new_world(26);
    let w = World { timers: Timers { battle: 1_000.0, ..w.timers }, ..w };
    let w = tick(w, 0.2);
    let b = w.battles.values().next().expect("a battle should start").clone();
    let fleet: Vec<&Ship> = w.ships.values().filter(|s| s.fleet.is_some_and(|(id, _)| id == b.id)).collect();
    assert!(fleet.len() >= 12, "fleets should be big: {}", fleet.len());
    assert!(fleet.iter().any(|s| matches!(s.brain, Brain::Escort { .. })), "escorts fly formation");
    // A kill by the player pays a combat bounty from the other side.
    let victim = fleet.iter().find(|s| s.fleet.unwrap().1 == 1).unwrap().id;
    let pid = w.player.ship;
    let before = w.player.credits;
    let w = w.with_ship(victim, |s| Ship { shield_up: false, ..s });
    let w = driftlight::sim::combat::damage(w, driftlight::sim::events::Victim::Ship(victim), 1e6, DamageType::Energy, pid, Vec3::ZERO);
    assert!(w.player.credits > before);
    assert_eq!(w.battles[&b.id].player_kills[1], 1);
    // Eventually it ends and leaves wreckage behind if the fighting was heavy.
    let w = World { battles: driftlight::fp::update(w.battles.clone(), &b.id, |b| Battle { ends: 0.0, losses: [3, 3], ..b }), ..w };
    let w = tick(w, 0.2);
    assert!(w.battles.is_empty());
    assert!(w.sites.values().any(|s| s.kind == SiteKind::Wrecks && s.system == b.system));
}

#[test]
fn wingmen_launch_follow_and_react() {
    let w = gen::new_world(27);
    let st = w.player.home;
    let cand = fleets::candidates(&w, st);
    let m = cand[0].clone();
    let w = w.credit(1_000_000);
    let w = update(w, Msg::HireWing(m.name.clone()));
    assert_eq!(w.player.wingmen.len(), 1);
    let w = update(w, Msg::Undock);
    let w = tick(w, 0.5);
    let ship = w.player.wingmen[0].ship.expect("wingman launched");
    assert!(w.ships[&ship].wing);
    // They hold formation as we fly.
    let pid = w.player.ship;
    let w = w.with_ship(pid, |s| Ship { controls: Controls { thrust: Vec3::NEG_Z, ..Default::default() }, ..s });
    let w = (0..20).fold(w, |w, _| tick(w.with_ship(pid, |s| Ship { controls: Controls { thrust: Vec3::NEG_Z, ..Default::default() }, ..s }), 1.0));
    let d = w.ships[&ship].body.pos.distance(w.player_ship().unwrap().body.pos);
    assert!(d < 400.0, "wingman strayed {d:.0} m");
    let a0 = w.player.wingmen[0].affinity;
    let w = fleets::affinity(w, "innocent");
    assert!(w.player.wingmen[0].affinity < a0);
}

#[test]
fn raids_hit_facilities_and_turrets_shoot_back() {
    let w = gen::new_world(28).credit(500_000);
    let w = update(w, Msg::Build(FacilityKind::MiningRig));
    let fid = *w.facilities.keys().next().unwrap();
    let w = w.with_player(|p| Player { scrap: Scrap::ALL.iter().map(|&s| (s, 30u32)).collect(), ..p });
    let w = update(w, Msg::Fortify(fid));
    assert_eq!(w.facilities[&fid].defense, 1);
    let w = World { timers: Timers { raid: 10_000.0, ..w.timers }, ..w };
    let w = tick(w, 0.2);
    assert!(w.ships.values().filter(|s| matches!(s.brain, Brain::Raider { facility } if facility == fid)).count() >= 2);
    let w = tick(w, 60.0);
    let f = &w.facilities[&fid];
    let raiders_hurt = w.ships.values().filter(|s| matches!(s.brain, Brain::Raider { .. })).any(|s| s.hull < s.stats().hull) || w.ships.values().all(|s| !matches!(s.brain, Brain::Raider { .. }));
    assert!(f.health < 1.0 || raiders_hurt, "a raid should leave a mark on someone");
    let w = World { facilities: driftlight::fp::update(w.facilities, &fid, |f| Facility { health: 0.2, ..f }), ..w };
    let w = update(w, Msg::RepairFacility(fid));
    assert_eq!(w.facilities[&fid].health, 1.0);
}

#[test]
fn a_long_run_stays_sane() {
    let w = update(gen::new_world(29), Msg::Undock);
    let w = World { timers: Timers { battle: 1_000.0, raid: 0.0, ..w.timers }, ..w };
    let w = tick(w, 600.0);
    assert!(w.ships.len() < 400, "population runaway: {}", w.ships.len());
    assert!(w.ships.values().all(|s| s.body.pos.is_finite() && s.hull.is_finite()));
    let _ = tacs::TACS_RANGE;
}
