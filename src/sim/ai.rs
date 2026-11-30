//! NPC minds. `decide : (&World, &Ship) -> Decision` is pure; `think` maps it
//! over every NPC and folds the results in.
//!
//! Brains are small state machines stored *in* the ship value, so an NPC's
//! entire mental state is visible, serialisable data.

use super::combat::hostile;
use super::data::*;
use super::economy::{ask, bid, held, stock};
use super::events::{self, Event};
use super::world::*;
use crate::fp::{max_by_f32, min_by_f32};
use crate::rng::hash01;
use glam::Vec3;

crate::tweaks! {
    pub struct Tweaks {}
}

pub struct Decision {
    pub controls: Controls,
    pub brain: Brain,
    pub target: Option<Id>,
    pub events: Vec<Event>,
}

// ---- steering primitives (shared with the player's autopilot) -------------------

/// Turn request that swings the nose toward `dir` (world space), and
/// gently rolls the ship upright.
pub fn face(body: &Body, dir: Vec3) -> Vec3 {
    let local = body.rot.inverse() * dir.normalize_or_zero();
    let yaw = (-local.x).atan2(-local.z);
    let pitch = local.y.atan2((-local.z).max(0.0).hypot(local.x));
    let up = body.rot.inverse() * Vec3::Y;
    let roll = -up.x * 0.8;
    Vec3::new((pitch * 3.0).clamp(-1.0, 1.0), (yaw * 3.0).clamp(-1.0, 1.0), roll.clamp(-1.0, 1.0))
}

pub fn facing(body: &Body, target: Vec3) -> f32 {
    (target - body.pos).normalize_or_zero().dot(body.forward())
}

// DECISION arrive-braking [inferred]: Autopilots (NPC and player) choose a speed that space friction alone can stop them from in the distance left, and only cruise when more than 2 km out, nose on target, with no threat around.
//   why: no overshooting, and no cruising into a fight.
/// Fly to `target` and come to rest about `stop` units short of it.
/// Speed is chosen so space friction can always stop us in time.
pub fn arrive(body: &Body, speed: f32, target: Vec3, stop: f32, may_cruise: bool) -> Controls {
    let to = target - body.pos;
    let dist = to.length();
    let aligned = facing(body, target);
    let remaining = (dist - stop).max(0.0);
    // Only space friction slows a ship, so cut the drive in time to glide
    // to a stop (a little early, to be safe).
    let want = super::flight::stop_speed(remaining * 0.9).min(speed);
    let throttle = (want / speed) * aligned.max(0.0).powi(2);
    // Brake when there's no way left to go, or the nose is off and we're
    // carrying speed the wrong way (flight assist only coasts otherwise).
    let off = aligned < 0.3 && body.vel.length() > want.max(5.0);
    Controls {
        thrust: Vec3::new(0.0, 0.0, -throttle),
        brake: throttle < 0.01 && (remaining < 1.0 || off) && body.vel.length() > 0.5,
        turn: face(body, to),
        cruise: may_cruise && remaining > 2_000.0 && aligned > 0.97,
        ..Controls::default()
    }
}

/// Where to steer to reach `dest` in `dest_sys`: the point itself, or the
/// gate that starts the route there.
pub fn waypoint(w: &World, from: SysId, dest_sys: SysId, dest: Vec3) -> (Vec3, Option<Id>) {
    if from == dest_sys {
        return (dest, None);
    }
    let next = w.galaxy.route(from, dest_sys).and_then(|r| r.first().copied());
    match next.and_then(|n| w.gate_between(from, n)) {
        Some(g) => (g.pos, Some(g.id)),
        None => (dest, None),
    }
}

/// Head for a destination anywhere in the galaxy; jump when at the gate.
pub fn travel(w: &World, s: &Ship, dest_sys: SysId, dest: Vec3, stop: f32, threat: bool) -> (Controls, Vec<Event>) {
    let (point, gate) = waypoint(w, s.system, dest_sys, dest);
    let speed = s.stats().speed;
    match gate {
        Some(g) if point.distance(s.body.pos) < GATE_RANGE => (Controls::default(), vec![Event::Jump { ship: s.id, gate: g }]),
        Some(_) => (arrive(&s.body, speed, point, 0.0, !threat), vec![]),
        None => (arrive(&s.body, speed, point, stop, !threat), vec![]),
    }
}

/// Muzzle speed of the main guns, for leading targets.
fn gun_speed(s: &Ship) -> f32 {
    s.mounts.iter().map(|m| m.kind.stats()).find(|w| !w.guided()).map_or(1200.0, |w| w.speed)
}

// DECISION npc-dogfighting [deliberate]: NPCs fight by the player's rules: they lead their target, close to between 150 and 450 m and strafe up close, fire only when lined up and under 85% flux, raise shields within 1.8 km, launch missiles at a damaged target, and back off to vent when the enemy is far or overloaded.
//   why: Starsector-style flux discipline makes NPC fights readable and beatable.
/// Dogfight: lead the target, keep some distance, shoot when lined up.
/// Flux discipline, Starsector-style: shields up in the knife fight, hold
/// fire near the cap, back off and vent when the enemy is far.
pub fn attack(s: &Ship, enemy: &Ship) -> Controls {
    let to = enemy.body.pos - s.body.pos;
    let dist = to.length();
    let t = dist / gun_speed(s);
    let aim = enemy.body.pos + (enemy.body.vel - s.body.vel) * t;
    let lined = facing(&s.body, aim);
    let thrust_z = if dist > 450.0 { -1.0 } else if dist < 150.0 { 0.6 } else { -0.3 };
    let strafe = if dist < 400.0 { (hash01(s.id as u64, (dist / 100.0) as i64, 0, 0) - 0.5) * 2.0 } else { 0.0 };
    let has_boarder = s.mounts.iter().any(|m| m.kind.stats().boarding());
    Controls {
        thrust: Vec3::new(strafe, 0.0, thrust_z),
        turn: face(&s.body, aim - s.body.pos),
        fire: lined > 0.985 && dist < 1_150.0 && s.flux_frac() < 0.85,
        fire2: (lined > 0.9 && dist < 2_200.0 && enemy.hull < enemy.stats().hull * 0.8 + (s.id % 3) as f32)
            || (has_boarder && lined > 0.85 && dist < 2_200.0 && !enemy.is_derelict()),
        boost: dist > 1_200.0,
        shield: dist < 1_800.0 && s.flux_frac() < 0.92,
        vent: s.flux_frac() > 0.7 && (dist > 1_400.0 || enemy.overload > 0.0),
        ..Controls::default()
    }
}

pub fn flee(s: &Ship, from: Vec3) -> Controls {
    let away = (s.body.pos - from).normalize_or_zero();
    let jink = Vec3::new((s.id as f32 * 1.7).sin(), 0.3, 0.0) * 0.4;
    Controls { thrust: Vec3::NEG_Z, turn: face(&s.body, away + jink), boost: true, shield: true, ..Controls::default() }
}

fn nearest_hostile<'a>(w: &'a World, s: &Ship, range: f32) -> Option<&'a Ship> {
    min_by_f32(w.ships.values().filter(|o| o.system == s.system && o.id != s.id && !o.is_derelict() && o.body.pos.distance(s.body.pos) < range && hostile(w, s, o)), |o| o.body.pos.distance(s.body.pos))
}

fn attacker<'a>(w: &'a World, s: &Ship) -> Option<&'a Ship> {
    s.grudge.filter(|(_, until)| *until > w.time && s.calm < 8.0).and_then(|(id, _)| w.ships.get(&id)).filter(|a| a.system == s.system)
}

// ---- trade planning ---------------------------------------------------------

// DECISION who-docks-where [inferred]: Pirates dock only at dens (or their own stations), and lawful ships never do.
fn can_dock(s: &Ship, st: &Station) -> bool {
    (st.kind == StationKind::Den) == s.faction.is_pirate() || st.faction == s.faction
}

// DECISION npc-trade-planning [inferred]: Traders search every buy-and-sell pair within one jump for the best profit after a cost per jump and per distance, and only take runs with a real margin. With nothing worth hauling they drift to a random market and look again.
//   why: NPC traders move goods along real price gradients, which is what keeps the economy flowing.
/// Best (buy-at, item, sell-at) within one jump. Pure search over markets.
fn plan_trade(w: &World, s: &Ship) -> Option<(Id, Commodity, Id)> {
    let reachable: Vec<&Station> = w.stations.values().filter(|st| can_dock(s, st) && w.galaxy.hops(s.system, st.system) <= 1).collect();
    let cap = s.stats().cargo as f32;
    let options = reachable.iter().flat_map(|a| reachable.iter().filter(move |b| b.id != a.id).flat_map(move |b| Commodity::ALL.iter().map(move |&c| (*a, *b, c))));
    max_by_f32(options.filter(|(a, _, c)| stock(a, *c) > 25.0), |(a, b, c)| {
        let qty = cap.min(stock(a, *c) - 10.0).min(s.credits as f32 / ask(a, *c) as f32);
        let margin = (bid(b, *c) - ask(a, *c)) as f32;
        let hops = (w.galaxy.hops(s.system, a.system) + w.galaxy.hops(a.system, b.system)) as f32;
        margin * qty - hops * 250.0 - a.pos.distance(b.pos) * 0.02
    })
    .filter(|(a, b, c)| bid(b, *c) > ask(a, *c) + 2)
    .map(|(a, b, c)| (a.id, c, b.id))
}

fn best_buyer(w: &World, s: &Ship, item: Commodity, same_system: bool) -> Option<Id> {
    max_by_f32(w.stations.values().filter(|st| can_dock(s, st) && (!same_system || st.system == s.system) && w.galaxy.hops(s.system, st.system) <= 1), |st| {
        bid(st, item) as f32 - 3.0 * w.galaxy.hops(s.system, st.system) as f32
    })
    .map(|st| st.id)
}

fn dock_close(s: &Ship, st: &Station) -> bool {
    s.system == st.system && s.body.pos.distance(st.pos) < DOCK_RANGE * 0.7
}

// ---- brains -----------------------------------------------------------------

fn idle(s: &Ship, brain: Brain) -> Decision {
    Decision { controls: Controls { turn: Vec3::ZERO, ..Default::default() }, brain, target: s.target, events: vec![] }
}

// DECISION civilians-flee [inferred]: Traders and miners never fight back: when attacked they boost away with shields up and jink.
fn trader(w: &World, s: &Ship, stage: &TradeStage) -> Decision {
    if let Some(a) = attacker(w, s) {
        return Decision { controls: flee(s, a.body.pos), brain: Brain::Trader(stage.clone()), target: Some(a.id), events: vec![] };
    }
    let goto = |st: &Station, next: TradeStage, on_arrive: Vec<Event>| {
        if dock_close(s, st) {
            Decision { controls: Controls::default(), brain: Brain::Trader(next), target: None, events: on_arrive }
        } else {
            let (controls, events) = travel(w, s, st.system, st.pos, DOCK_RANGE * 0.4, false);
            Decision { controls, brain: Brain::Trader(stage.clone()), target: None, events }
        }
    };
    match stage {
        TradeStage::Pick => {
            if let Some((&item, _)) = s.cargo.iter().next() {
                return match best_buyer(w, s, item, false) {
                    Some(b) => idle(s, Brain::Trader(TradeStage::Sell { at: b, item })),
                    None => idle(s, Brain::Trader(TradeStage::Pick)),
                };
            }
            match plan_trade(w, s) {
                Some((at, item, sell_at)) => idle(s, Brain::Trader(TradeStage::Buy { at, item, sell_at })),
                // Nothing worth hauling: drift toward a random market and look again.
                None => match w.stations.values().filter(|st| can_dock(s, st)).nth((hash01(s.id as u64, w.day() as i64, 0, 0) * 3.0) as usize) {
                    Some(st) => goto(st, TradeStage::Pick, vec![]),
                    None => idle(s, Brain::Trader(TradeStage::Pick)),
                },
            }
        }
        TradeStage::Buy { at, item, sell_at } => match w.stations.get(at) {
            None => idle(s, Brain::Trader(TradeStage::Pick)),
            Some(st) => {
                let qty = (s.free_cargo() as f32).min(stock(st, *item) - 5.0).min(s.credits as f32 / ask(st, *item).max(1) as f32).max(0.0) as i64;
                goto(st, TradeStage::Sell { at: *sell_at, item: *item }, vec![Event::Trade { ship: s.id, station: *at, item: *item, qty }])
            }
        },
        TradeStage::Sell { at, item } => match w.stations.get(at) {
            None => idle(s, Brain::Trader(TradeStage::Pick)),
            Some(st) => goto(st, TradeStage::Pick, vec![Event::Trade { ship: s.id, station: *at, item: *item, qty: -(held(s, *item) as i64) }]),
        },
    }
}

fn miner(w: &World, s: &Ship, stage: &MineStage) -> Decision {
    if let Some(a) = attacker(w, s) {
        return Decision { controls: flee(s, a.body.pos), brain: Brain::Miner(stage.clone()), target: Some(a.id), events: vec![] };
    }
    let speed = s.stats().speed;
    match stage {
        MineStage::Pick => {
            if s.free_cargo() < 4 {
                let item = s.cargo.iter().max_by_key(|(_, n)| **n).map(|(c, _)| *c).unwrap_or(Commodity::Ore);
                return match best_buyer(w, s, item, true) {
                    Some(at) => idle(s, Brain::Miner(MineStage::Sell { at })),
                    None => idle(s, Brain::Miner(MineStage::Pick)),
                };
            }
            // DECISION npc-mining [inferred]: NPC miners stay in their system, pick a rock by distance and ore value, mine until nearly full, and sell where the price is best locally.
            match min_by_f32(w.asteroids.values().filter(|a| a.system == s.system && a.amount > 10.0), |a| a.pos.distance(s.body.pos) - a.ore.base_price() * 10.0) {
                Some(a) => idle(s, Brain::Miner(MineStage::Mine { rock: a.id })),
                None => idle(s, Brain::Miner(MineStage::Pick)),
            }
        }
        MineStage::Mine { rock } => match w.asteroids.get(rock) {
            Some(a) if s.free_cargo() > 0 => {
                let dist = a.pos.distance(s.body.pos) - a.radius;
                let mut c = arrive(&s.body, speed, a.pos, a.radius + 90.0, true);
                c.mine = dist < super::combat::MINE_RANGE * 0.8 && facing(&s.body, a.pos) > 0.95;
                Decision { controls: c, brain: Brain::Miner(stage.clone()), target: None, events: vec![] }
            }
            _ => idle(s, Brain::Miner(MineStage::Pick)),
        },
        MineStage::Sell { at } => match w.stations.get(at) {
            None => idle(s, Brain::Miner(MineStage::Pick)),
            Some(st) if dock_close(s, st) => Decision {
                controls: Controls::default(),
                brain: Brain::Miner(MineStage::Pick),
                target: None,
                events: s.cargo.iter().map(|(&item, &n)| Event::Trade { ship: s.id, station: *at, item, qty: -(n as i64) }).collect(),
            },
            Some(st) => {
                let (controls, events) = travel(w, s, st.system, st.pos, DOCK_RANGE * 0.4, false);
                Decision { controls, brain: Brain::Miner(stage.clone()), target: None, events }
            }
        },
    }
}

fn pick_point(w: &World, s: &Ship, salt: i64) -> Vec3 {
    let anchors: Vec<Vec3> = w
        .stations
        .values()
        .filter(|st| st.system == s.system)
        .map(|st| st.pos)
        .chain(w.gates.values().filter(|g| g.system == s.system).map(|g| g.pos))
        .chain(w.sys(s.system).fields.iter().map(|&f| w.galaxy.fields[f].center))
        .collect();
    let i = (hash01(s.id as u64, salt, 1, 0) * anchors.len() as f32) as usize;
    let jitter = Vec3::new(hash01(s.id as u64, salt, 2, 0) - 0.5, (hash01(s.id as u64, salt, 3, 0) - 0.5) * 0.3, hash01(s.id as u64, salt, 4, 0) - 0.5) * 1_200.0;
    anchors.get(i.min(anchors.len().saturating_sub(1))).copied().unwrap_or(Vec3::ZERO) + jitter
}

// DECISION patrols [inferred]: Patrols wander between the system's stations, gates and asteroid fields, attacking anything hostile within 2.2 km.
fn patrol(w: &World, s: &Ship, waypoint: Vec3, until: f64) -> Decision {
    if let Some(e) = attacker(w, s).or_else(|| nearest_hostile(w, s, 2_200.0)) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    if w.time > until || s.body.pos.distance(waypoint) < 200.0 {
        let next = pick_point(w, s, (w.time / 7.0) as i64);
        return idle(s, Brain::Patrol { waypoint: next, until: w.time + 120.0 });
    }
    let mut c = arrive(&s.body, s.stats().speed, waypoint, 100.0, true);
    c.thrust *= 0.7;
    Decision { controls: c, brain: s.brain.clone(), target: None, events: vec![] }
}

fn pirate(w: &World, s: &Ship, lurk: Vec3, until: f64) -> Decision {
    let st = s.stats();
    if let Some(a) = attacker(w, s).filter(|_| s.hull < st.hull * 0.3) {
        return Decision { controls: flee(s, a.body.pos), brain: s.brain.clone(), target: Some(a.id), events: vec![] };
    }
    // DECISION pirates-prey-on-soft [inferred]: Pirates lurk near stations, gates and fields, attack hostiles within 2.4 km preferring anything that isn't a patrol, and run below 30% hull.
    //   why: pirates threaten traders and the player more than they fight the law.
    // Prefer soft targets: whoever's closest, but patrols count double distance.
    let prey = attacker(w, s).or_else(|| {
        min_by_f32(w.ships.values().filter(|o| o.system == s.system && o.id != s.id && hostile(w, s, o) && o.body.pos.distance(s.body.pos) < 2_400.0), |o| {
            o.body.pos.distance(s.body.pos) * if matches!(o.brain, Brain::Patrol { .. }) { 2.0 } else { 1.0 }
        })
    });
    if let Some(p) = prey {
        return Decision { controls: attack(s, p), brain: s.brain.clone(), target: Some(p.id), events: vec![] };
    }
    if w.time > until {
        return idle(s, Brain::Pirate { lurk: pick_point(w, s, (w.time / 11.0) as i64), until: w.time + 150.0 });
    }
    // Circle the lurk point lazily.
    let ang = (w.time as f32 * 0.05 + s.id as f32) % std::f32::consts::TAU;
    let orbit = lurk + Vec3::new(ang.cos(), 0.0, ang.sin()) * 350.0;
    let mut c = arrive(&s.body, st.speed, orbit, 0.0, true);
    c.thrust *= 0.5;
    Decision { controls: c, brain: s.brain.clone(), target: None, events: vec![] }
}

// DECISION formations [deliberate]: Escorts hold a slot off their leader by matching its velocity and closing the gap, boosting or cruising with it, raising shields when it does, and following it through gates.
/// Hold station at `slot` off a leader: match its velocity, close the
/// gap, face where it faces; boost or cruise with it to keep up.
pub fn formation(s: &Ship, leader: &Ship, slot: Vec3) -> Controls {
    let goal = leader.body.pos + leader.body.rot * slot + leader.body.vel * 0.5;
    let to = goal - s.body.pos;
    let gap = to.length();
    let cruise = leader.controls.cruise && gap < 2_500.0;
    let boost = !cruise && gap > 500.0;
    let mult = if cruise { super::flight::CRUISE_MULT } else if boost { super::flight::BOOST_MULT } else { 1.0 };
    let speed = s.stats().speed * mult;
    let want = (leader.body.vel + to * 0.9).clamp_length_max(speed);
    let local = s.body.rot.inverse() * want / speed.max(1.0);
    let thrust = Vec3::new(local.x * 2.0, local.y * 2.0, local.z).clamp(Vec3::splat(-1.0), Vec3::splat(1.0));
    let heading = if gap > 250.0 { to } else { leader.body.forward() };
    Controls { thrust, turn: face(&s.body, heading), boost, cruise, shield: leader.controls.shield, ..Controls::default() }
}

// DECISION escort-targeting [inferred]: Escorts shoot, in order: the player's target (wingmen under Engage), the leader's target, whoever is shooting at them or the leader, then any nearby hostile. Wingmen on Form Up only fight back.
/// Who an escort should be shooting: the leader's mark, whoever is shooting
/// at it or us, or any hostile close by.
fn escort_target<'a>(w: &'a World, s: &Ship, leader: &Ship) -> Option<&'a Ship> {
    let engage = if s.wing { w.player.orders == Orders::Engage } else { true };
    let mark = leader.target.and_then(|t| w.ships.get(&t)).filter(|t| t.system == s.system && engage && hostile(w, s, t) && t.body.pos.distance(s.body.pos) < 4_000.0);
    let player_mark = if s.wing && engage { match w.view.target { Some(Target::Ship(t)) => w.ships.get(&t).filter(|t| t.system == s.system && hostile(w, s, t)), _ => None } } else { None };
    player_mark
        .or(mark)
        .or_else(|| attacker(w, s))
        .or_else(|| attacker(w, leader))
        .or_else(|| if s.wing { None } else { nearest_hostile(w, s, 1_800.0) })
}

fn escort(w: &World, s: &Ship, leader_id: Id, slot: Vec3) -> Decision {
    let Some(leader) = w.ships.get(&leader_id).filter(|l| l.system == s.system) else {
        // DECISION leaderless-escorts [inferred]: An escort that loses its leader becomes a patrol, or a pirate if it is one; a wingman waits to be found.
        // Leaderless: carry on alone — or, for a wingman, wait to be found.
        if s.wing {
            return idle(s, s.brain.clone());
        }
        let brain = if s.faction.is_pirate() { Brain::Pirate { lurk: s.body.pos, until: w.time } } else { Brain::Patrol { waypoint: s.body.pos, until: w.time } };
        return idle(s, brain);
    };
    if let Some(e) = escort_target(w, s, leader) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    // Follow the leader through gates.
    let jump = w.gates.values().find(|g| g.system == s.system && g.pos.distance(s.body.pos) < GATE_RANGE && leader.body.pos.distance(g.pos) < GATE_RANGE * 1.5);
    let events = jump.filter(|_| leader.body.vel.length() > 5.0).map(|g| vec![Event::Jump { ship: s.id, gate: g.id }]).unwrap_or_default();
    Decision { controls: formation(s, leader, slot), brain: s.brain.clone(), target: None, events }
}

// DECISION site-guards [inferred]: Site guards hold their post and engage anything hostile within 3.5 km.
fn guard(w: &World, s: &Ship, post: Vec3) -> Decision {
    if let Some(e) = attacker(w, s).or_else(|| nearest_hostile(w, s, 3_500.0)) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    let mut c = arrive(&s.body, s.stats().speed, post, 40.0, false);
    c.thrust *= 0.6;
    Decision { controls: c, brain: s.brain.clone(), target: None, events: vec![] }
}

fn assault(w: &World, s: &Ship, goal: Vec3) -> Decision {
    if let Some(e) = attacker(w, s).or_else(|| nearest_hostile(w, s, 7_000.0)) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    let mut c = arrive(&s.body, s.stats().speed, goal, 300.0, false);
    c.thrust *= 0.7;
    c.shield = true;
    Decision { controls: c, brain: s.brain.clone(), target: None, events: vec![] }
}

// DECISION raiders [inferred]: Raiders fly to their target facility and circle-strafe it from about 400 m, only turning on attackers who come within 2 km.
fn raider(w: &World, s: &Ship, facility: Id) -> Decision {
    let Some(f) = w.facilities.get(&facility).filter(|f| f.health > 0.0 && f.system == s.system) else {
        return idle(s, Brain::Pirate { lurk: s.body.pos, until: w.time });
    };
    if let Some(e) = attacker(w, s).filter(|e| e.body.pos.distance(s.body.pos) < 2_000.0) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    let dist = f.pos.distance(s.body.pos);
    let mut c = arrive(&s.body, s.stats().speed, f.pos, 380.0, true);
    if dist < 900.0 {
        c.turn = face(&s.body, f.pos - s.body.pos);
        c.fire = facing(&s.body, f.pos) > 0.98;
        c.thrust.x = (hash01(s.id as u64, (w.time / 3.0) as i64, 0, 0) - 0.5) * 1.5;
    }
    Decision { controls: c, brain: s.brain.clone(), target: None, events: vec![] }
}

pub fn decide(w: &World, s: &Ship) -> Decision {
    match &s.brain {
        Brain::Player => idle(s, Brain::Player),
        Brain::Trader(stage) => trader(w, s, stage),
        Brain::Miner(stage) => miner(w, s, stage),
        Brain::Patrol { waypoint, until } => patrol(w, s, *waypoint, *until),
        Brain::Pirate { lurk, until } => pirate(w, s, *lurk, *until),
        Brain::Escort { leader, slot } => escort(w, s, *leader, *slot),
        Brain::Guard { post, .. } => guard(w, s, *post),
        Brain::Assault { goal } => assault(w, s, *goal),
        Brain::Raider { facility } => raider(w, s, *facility),
        Brain::Derelict => idle(s, Brain::Derelict),
    }
}

pub fn think(w: World, _dt: f32) -> World {
    let decisions: Vec<(Id, Decision)> = w.ships.values().filter(|s| !s.is_player()).map(|s| (s.id, decide(&w, s))).collect();
    decisions.into_iter().fold(w, |w, (id, d)| {
        // DECISION npcs-vent-when-calm [inferred]: NPCs not shooting or shielding vent whenever they hold more than 25% flux.
        // Out of a fight, everyone vents what they're carrying.
        let w = w.with_ship(id, |s| {
            let calm = !d.controls.shield && !d.controls.fire;
            let controls = Controls { vent: d.controls.vent || (calm && s.flux_frac() > 0.25), ..d.controls };
            Ship { controls, brain: d.brain, target: d.target, ..s }
        });
        events::apply_all(w, d.events)
    })
}
