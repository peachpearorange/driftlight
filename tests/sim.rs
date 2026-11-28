//! Headless simulation tests. The world is a value, so we can run minutes of
//! game time with no window and inspect the result.

use driftlight::fp::MapExt;
use driftlight::sim::data::*;
use driftlight::sim::world::*;
use driftlight::sim::{gen, missions, step};

fn run(w: World, seconds: f32) -> World {
    let dt = 1.0 / 30.0;
    (0..(seconds / dt) as usize).fold(w, |w, _| step::step(w, dt))
}

fn undocked(w: World) -> World {
    World { view: View { mode: Mode::Flight, ..w.view.clone() }, ..w }
}

#[test]
fn generation_is_deterministic() {
    let a = gen::new_world(7);
    let b = gen::new_world(7);
    assert_eq!(a.ships.len(), b.ships.len());
    assert_eq!(a.galaxy.systems.iter().map(|s| s.name.to_string()).collect::<Vec<_>>(), b.galaxy.systems.iter().map(|s| s.name.to_string()).collect::<Vec<_>>());
    let pa: Vec<_> = a.ships.values().map(|s| s.body.pos).collect();
    let pb: Vec<_> = b.ships.values().map(|s| s.body.pos).collect();
    assert_eq!(pa, pb);
}

#[test]
fn galaxy_is_connected_and_populated() {
    let w = gen::new_world(1);
    for s in &w.galaxy.systems {
        assert!(w.galaxy.route(SysId(0), s.id).is_some(), "system {} unreachable", s.name);
        assert!(w.gates.values().filter(|g| g.system == s.id).count() == s.lanes.len());
    }
    assert!(w.ships.len() > 40, "only {} ships", w.ships.len());
    assert!(w.stations.len() >= 16);
}

#[test]
fn ten_minutes_of_universe() {
    let w0 = undocked(gen::new_world(42));
    let stock0: f32 = w0.stations.values().map(|s| s.stock.values().sum::<f32>()).sum();
    let w = run(w0.clone(), 600.0);

    for s in w.ships.values() {
        assert!(s.body.pos.is_finite() && s.body.rot.is_finite(), "{} went non-finite", s.name);
    }
    for c in w.creatures.values() {
        assert!(c.body.pos.is_finite());
    }
    // Markets moved: traders and miners actually traded.
    let stock1: f32 = w.stations.values().map(|s| s.stock.values().sum::<f32>()).sum();
    assert!((stock1 - stock0).abs() > 1.0);
    let busy = w.ships.values().filter(|s| matches!(s.brain, Brain::Trader(TradeStage::Sell { .. }) | Brain::Miner(MineStage::Sell { .. }))).count()
        + w.ships.values().filter(|s| !s.cargo.is_empty()).count();
    assert!(busy > 0, "nobody is hauling anything");
    // Ships have crossed gates.
    let moved = w.ships.values().filter(|s| w0.ships.get(&s.id).is_some_and(|o| o.system != s.system)).count();
    println!("ships: {}  changed system: {}  fx: {}  bolts: {}", w.ships.len(), moved, w.fx.len(), w.projectiles.len());
    assert!(moved > 0, "no NPC ever jumped");
}

#[test]
fn a_contract_from_offer_to_payout() {
    let w = gen::new_world(3);
    let home = w.player.home;
    let offers = missions::offers(&w, home);
    assert!(!offers.is_empty());
    let w = offers.iter().fold(w, |w, o| missions::accept(w, home, o.slot));
    assert!(!w.player.missions.is_empty());
    // Offers taken today vanish from the board; the rest remain.
    assert_eq!(missions::offers(&w, home).len() + w.player.missions.len(), offers.len());
    // A procurement job can be fulfilled on the spot if we have the goods.
    let procure = w.player.missions.iter().find(|m| matches!(m.kind, MissionKind::Procure { .. })).cloned();
    if let Some(m) = procure {
        let MissionKind::Procure { item, qty, .. } = m.kind else { unreachable!() };
        let pid = w.player.ship;
        let w = w.with_ship(pid, |s| Ship { cargo: s.cargo.update(item, qty), ..s });
        let credits = w.player.credits;
        let w = missions::on_dock(w, home);
        assert_eq!(w.player.credits, credits + m.reward);
    }
}

#[test]
fn player_can_trade() {
    let w = gen::new_world(5);
    let home = w.player.home;
    let pid = w.player.ship;
    let c0 = w.player.credits;
    let w = driftlight::sim::economy::trade(w, pid, home, Commodity::Food, 5).map_err(|(_, e)| e).expect("buy");
    assert!(w.player.credits < c0);
    assert_eq!(w.player_ship().unwrap().cargo.get(&Commodity::Food), Some(&5));
    let w = driftlight::sim::economy::trade(w, pid, home, Commodity::Food, -5).map_err(|(_, e)| e).expect("sell");
    assert!(w.player_ship().unwrap().cargo.is_empty());
    assert!(w.player.credits < c0, "the spread should cost something");
}
