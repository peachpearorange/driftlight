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
    /// Steering shared by NPCs and the player's autopilot.
    pub struct SteerTweaks {
        /// Near the heading, turn this many rad/s per radian off the line (the settling rate).
        settle: f32 = 3.0,
        /// Plan to stop a turn using this share of the helm's torque (a safety margin).
        stop_share: f32 = 0.8,
        /// How hard ships roll back upright (share of their roll rate).
        upright: f32 = 0.8,
        /// Plan to stop within this share of the distance left (a safety margin).
        stop_margin: f32 = 0.9,
        /// Brake when the nose is further off than this (cosine) while carrying speed.
        off_nose: f32 = 0.3,
        /// ...and moving faster than this, m/s.
        brake_speed: f32 = 5.0,
    }
}

crate::tweaks! {
    /// How NPCs dogfight and run.
    pub struct DogfightTweaks {
        /// Close in when farther than this, metres.
        close: f32 = 450.0,
        /// Back off when nearer than this, metres.
        too_close: f32 = 150.0,
        /// Reverse throttle when backing off.
        back_off: f32 = 0.6,
        /// Throttle while holding the band.
        hold: f32 = 0.3,
        /// Strafe within this range, metres.
        strafe_range: f32 = 400.0,
        /// Fire guns with the aim point this well lined up (cosine).
        fire_align: f32 = 0.985,
        /// Fire guns within this range, metres.
        fire_range: f32 = 1_150.0,
        /// Hold fire above this share of flux.
        fire_flux: f32 = 0.85,
        /// Launch missiles this well lined up (cosine).
        missile_align: f32 = 0.9,
        /// Launch missiles and boarding pods within this range, metres.
        missile_range: f32 = 2_200.0,
        /// Launch missiles once the enemy is below this share of hull.
        missile_hull: f32 = 0.8,
        /// Launch boarding pods this well lined up (cosine).
        boarder_align: f32 = 0.85,
        /// Boost when farther than this, metres.
        boost_range: f32 = 1_200.0,
        /// Shields up within this range, metres.
        shield_range: f32 = 1_800.0,
        /// Shields up only below this share of flux.
        shield_flux: f32 = 0.92,
        /// Vent above this share of flux...
        vent_flux: f32 = 0.7,
        /// ...when the enemy is farther than this (or overloaded), metres.
        vent_range: f32 = 1_400.0,
        /// Sideways jink while fleeing.
        flee_jink: f32 = 0.4,
        /// Upward part of the fleeing jink.
        flee_lift: f32 = 0.3,
        /// A grudge only drives a fight until this many seconds without being hit.
        grudge_calm: f32 = 8.0,
    }
}

crate::tweaks! {
    /// NPC trade planning.
    pub struct TradeTweaks {
        /// Only buy where a market holds more than this.
        min_stock: f32 = 25.0,
        /// Leave this much in the market when planning.
        stock_reserve: f32 = 10.0,
        /// Leave this much in the market when buying.
        buy_reserve: f32 = 5.0,
        /// Cost counted per jump of a run, credits.
        hop_cost: f32 = 250.0,
        /// Cost counted per metre between the markets, credits.
        distance_cost: f32 = 0.02,
        /// Only take runs earning more than this per unit, credits.
        min_margin: i32 = 2,
        /// Price a buyer must beat per extra jump, credits.
        buyer_hop_cost: f32 = 3.0,
        /// With nothing worth hauling, drift to one of this many markets.
        drift_markets: f32 = 3.0,
        /// Within this share of docking range counts as docked.
        dock_reach: f32 = 0.7,
        /// Stop this share of docking range off a market.
        dock_approach: f32 = 0.4,
    }
}

crate::tweaks! {
    /// NPC miners.
    pub struct MinerTweaks {
        /// Go and sell with fewer than this many units of room left.
        sell_room: u32 = 4,
        /// Ignore rocks with less ore than this.
        min_rock: f32 = 10.0,
        /// Metres of detour a credit of ore price is worth.
        ore_value: f32 = 10.0,
        /// Hold this far off a rock's surface, metres.
        standoff: f32 = 90.0,
        /// Start the beam within this share of mining range.
        reach: f32 = 0.8,
        /// Start the beam with the nose this well lined up (cosine).
        aim: f32 = 0.95,
    }
}

crate::tweaks! {
    /// Patrols.
    pub struct PatrolTweaks {
        /// Engage hostiles within this range, metres.
        engage: f32 = 2_200.0,
        /// A waypoint counts as reached within this, metres.
        reached: f32 = 200.0,
        /// Seconds before picking a new waypoint anyway.
        duration: f32 = 120.0,
        /// Stop this far off the waypoint, metres.
        stop: f32 = 100.0,
        /// Throttle while patrolling.
        throttle: f32 = 0.7,
    }
}

crate::tweaks! {
    /// Pirates.
    pub struct PirateTweaks {
        /// Run below this share of hull.
        flee_hull: f32 = 0.3,
        /// Attack hostiles within this range, metres.
        engage: f32 = 2_400.0,
        /// Patrols count as this many times farther (pirates prefer soft prey).
        patrol_weight: f32 = 2.0,
        /// Seconds before moving to a new lurk point.
        duration: f32 = 150.0,
        /// Lazy circling of the lurk point, radians per second.
        circle_rate: f32 = 0.05,
        /// Radius of that circle, metres.
        circle_radius: f32 = 350.0,
        /// Throttle while lurking.
        throttle: f32 = 0.5,
    }
}

crate::tweaks! {
    /// Escorts and wingmen.
    pub struct EscortTweaks {
        /// Aim for where the leader will be this many seconds ahead.
        lead: f32 = 0.5,
        /// Boost to catch up beyond this gap, metres.
        boost_gap: f32 = 500.0,
        /// How hard to close the gap, per second.
        close_gain: f32 = 0.9,
        /// How hard to correct sideways and vertically.
        side_gain: f32 = 2.0,
        /// Face the slot beyond this gap, else face where the leader faces, metres.
        face_gap: f32 = 250.0,
        /// Shoot the leader's target within this range, metres.
        mark_range: f32 = 4_000.0,
        /// Engage any hostile within this range (not wingmen), metres.
        defend_range: f32 = 1_800.0,
        /// Follow the leader through a gate within this many jump ranges of it.
        gate_follow: f32 = 1.5,
        /// The leader counts as moving above this speed, m/s.
        leader_moving: f32 = 5.0,
    }
}

crate::tweaks! {
    /// Site guards.
    pub struct GuardTweaks {
        /// Engage hostiles within this range, metres.
        engage: f32 = 3_500.0,
        /// Hold within this of the post, metres.
        stop: f32 = 40.0,
        /// Throttle returning to the post.
        throttle: f32 = 0.6,
    }
}

crate::tweaks! {
    /// Battle-fleet flagships.
    pub struct AssaultTweaks {
        /// Engage hostiles within this range, metres.
        engage: f32 = 7_000.0,
        /// Stop this far off the goal, metres.
        stop: f32 = 300.0,
        /// Throttle on the way.
        throttle: f32 = 0.7,
    }
}

crate::tweaks! {
    /// Raiders sent against the player's facilities.
    pub struct RaiderTweaks {
        /// Turn on attackers within this range, metres.
        engage: f32 = 2_000.0,
        /// Stop this far off the facility, metres.
        stop: f32 = 380.0,
        /// Start shooting and strafing within this, metres.
        strafe_range: f32 = 900.0,
        /// Fire with the nose this well lined up (cosine).
        fire_align: f32 = 0.98,
        /// Sideways strafe throttle.
        strafe: f32 = 1.5,
        /// Seconds between changes of strafe direction.
        strafe_period: f32 = 3.0,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// Wander this far round a patrol or lurk anchor, metres.
        wander: f32 = 1_200.0,
        /// Vertical squash of that wander (1 = as tall as wide).
        wander_flatten: f32 = 0.3,
        /// Out of a fight, vent above this share of flux.
        vent_calm: f32 = 0.25,
        steer: SteerTweaks,
        dogfight: DogfightTweaks,
        trade: TradeTweaks,
        miner: MinerTweaks,
        patrol: PatrolTweaks,
        pirate: PirateTweaks,
        escort: EscortTweaks,
        guard: GuardTweaks,
        assault: AssaultTweaks,
        raider: RaiderTweaks,
    }
}

pub struct Decision {
    pub controls: Controls,
    pub brain: Brain,
    pub target: Option<Id>,
    pub events: Vec<Event>,
}

// ---- steering primitives (shared with the player's autopilot) -------------------

// DECISION face-and-stop [deliberate]: NPCs and the autopilot turn toward a heading as fast as their helm can while still stopping on it: on each axis the spin asked for is the fastest the ship's torque can bring to rest in the angle left (planning on 80% of it), capped at its top turn rate and easing to 3 rad/s per radian near the line, so heavy ships start braking their spin early with reverse torque rather than swinging past (tweaks: ai.steer.stop_share, ai.steer.settle, ai.steer.upright).
//   why: the player gave ships rotational inertia and wanted NPCs to counter-spin on their own to stop their turns.
/// Turn request that swings the nose toward `dir` (world space) as fast as
/// the ship can while still stopping on it, and rolls it upright.
pub fn face(s: &Ship, dir: Vec3) -> Vec3 {
    let body = &s.body;
    let local = body.rot.inverse() * dir.normalize_or_zero();
    let yaw = (-local.x).atan2(-local.z);
    let pitch = local.y.atan2((-local.z).max(0.0).hypot(local.x));
    let roll = (-(body.rot.inverse() * Vec3::Y).x).clamp(-1.0, 1.0).asin();
    let tw = crate::tweak::tweaks();
    let SteerTweaks { settle, stop_share, upright, .. } = tw.ai.steer;
    let st = s.stats();
    let a = st.spin_accel() * stop_share;
    // The fastest spin that can still be stopped within `angle`, as a share of `top`.
    let rate = |angle: f32, top: f32, a: f32| ((2.0 * a * angle.abs()).sqrt().min(angle.abs() * settle).min(top) * angle.signum() / top.max(1e-6)).clamp(-1.0, 1.0);
    let roll_top = st.turn * tw.flight.roll_rate;
    Vec3::new(rate(pitch, st.turn, a), rate(yaw, st.turn, a), rate(roll, roll_top * upright, a * tw.flight.roll_rate) * upright)
}

pub fn facing(body: &Body, target: Vec3) -> f32 {
    (target - body.pos).normalize_or_zero().dot(body.forward())
}

// DECISION arrive-braking [inferred]: Autopilots (NPC and player) choose a speed that space friction alone can stop them from in the distance left, (tweak: ai.steer).
//   why: no overshooting.
/// Fly to `target` and come to rest about `stop` units short of it.
/// Speed is chosen so space friction can always stop us in time.
pub fn arrive(s: &Ship, speed: f32, target: Vec3, stop: f32) -> Controls {
    let body = &s.body;
    let to = target - body.pos;
    let dist = to.length();
    let aligned = facing(body, target);
    let remaining = (dist - stop).max(0.0);
    let SteerTweaks { stop_margin, off_nose, brake_speed, .. } = crate::tweak::tweaks().ai.steer;
    // Only space friction slows a ship, so cut the drive in time to glide
    // to a stop (a little early, to be safe).
    let want = super::flight::stop_speed(remaining * stop_margin).min(speed);
    let throttle = super::flight::hold_throttle(s.stats().accel() * super::flight::drive(s), want * aligned.max(0.0).powi(2));
    // Brake when there's no way left to go, or the nose is off and we're
    // carrying speed the wrong way (flight assist only coasts otherwise).
    let off = aligned < off_nose && body.vel.length() > want.max(brake_speed);
    Controls {
        thrust: Vec3::new(0.0, 0.0, -throttle),
        brake: throttle < 0.01 && (remaining < 1.0 || off) && body.vel.length() > 0.5,
        turn: face(s, to),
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

// DECISION npc-warp [deliberate]: NPCs warp by the player's autopilot rule: a leg (to a station, a gate, a rock, a patrol or lurk point, a post, a facility) more than 8 km beyond where they mean to stop is warped, landing at that stopping distance on the near side (tweaks: step.autopilot.warp_auto, step.autopilot.gate_landing). Escorts align and warp with their leader, to their slot off its landing point, and warp to catch up if they're left more than 8 km behind. A disruptor or a shot-out drive stops it, as it does the player's.
//   why: the player asked for cruise to go and for NPCs to warp like the player.
/// Fly to `point` and come to rest `stop` short of it, warping most of the
/// way first when it's far.
pub fn go(s: &Ship, point: Vec3, stop: f32) -> (Controls, Vec<Event>) {
    let ap = crate::tweak::tweaks().step.autopilot.clone();
    let far = s.warp.is_none() && !s.pinned && s.body.pos.distance(point) - stop > ap.warp_auto;
    let land = point + (s.body.pos - point).normalize_or(Vec3::Z) * stop;
    (arrive(s, s.stats().speed(), point, stop), far.then_some(Event::Warp { ship: s.id, to: land }).into_iter().collect())
}

/// Head for a destination anywhere in the galaxy; jump when at the gate.
pub fn travel(w: &World, s: &Ship, dest_sys: SysId, dest: Vec3, stop: f32) -> (Controls, Vec<Event>) {
    let (point, gate) = waypoint(w, s.system, dest_sys, dest);
    let tw = crate::tweak::tweaks();
    match gate {
        Some(g) if point.distance(s.body.pos) < tw.world.gate_range => (Controls::default(), vec![Event::Jump { ship: s.id, gate: g }]),
        // Warp in to land inside jump range, then fly into the ring.
        Some(_) if s.body.pos.distance(point) > tw.world.gate_range * tw.step.autopilot.gate_landing + tw.step.autopilot.warp_auto => go(s, point, tw.world.gate_range * tw.step.autopilot.gate_landing),
        Some(_) => (arrive(s, s.stats().speed(), point, 0.0), vec![]),
        None => go(s, point, stop),
    }
}

/// Muzzle speed of the main guns, for leading targets.
fn gun_speed(s: &Ship) -> f32 {
    s.mounts.iter().map(|m| m.kind.stats()).find(|w| !w.guided()).map_or(1200.0, |w| w.speed)
}

// DECISION npc-dogfighting [deliberate]: NPCs fight by the player's rules: they lead their target, close to between 150 and 450 m and strafe up close, fire only when lined up and under 85% flux, raise shields within 1.8 km, launch missiles at a damaged target, and back off to vent when the enemy is far or overloaded (tweak: ai.dogfight).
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
    let tw = crate::tweak::tweaks();
    let k = &tw.ai.dogfight;
    let thrust_z = if dist > k.close { -1.0 } else if dist < k.too_close { k.back_off } else { -k.hold };
    let strafe = if dist < k.strafe_range { (hash01(s.id as u64, (dist / 100.0) as i64, 0, 0) - 0.5) * 2.0 } else { 0.0 };
    let has_boarder = s.mounts.iter().any(|m| m.kind.stats().boarding());
    Controls {
        thrust: Vec3::new(strafe, 0.0, thrust_z),
        turn: face(s, aim - s.body.pos),
        fire: lined > k.fire_align && dist < k.fire_range && s.flux_frac() < k.fire_flux,
        fire2: (lined > k.missile_align && dist < k.missile_range && enemy.hull < enemy.stats().hull * k.missile_hull + (s.id % 3) as f32)
            || (has_boarder && lined > k.boarder_align && dist < k.missile_range && !enemy.is_derelict()),
        boost: dist > k.boost_range,
        shield: dist < k.shield_range && s.flux_frac() < k.shield_flux,
        vent: s.flux_frac() > k.vent_flux && (dist > k.vent_range || enemy.overload > 0.0),
        ..Controls::default()
    }
}

pub fn flee(s: &Ship, from: Vec3) -> Controls {
    let away = (s.body.pos - from).normalize_or_zero();
    let DogfightTweaks { flee_jink, flee_lift, .. } = crate::tweak::tweaks().ai.dogfight;
    let jink = Vec3::new((s.id as f32 * 1.7).sin(), flee_lift, 0.0) * flee_jink;
    Controls { thrust: Vec3::NEG_Z, turn: face(s, away + jink), boost: true, shield: true, ..Controls::default() }
}

fn nearest_hostile<'a>(w: &'a World, s: &Ship, range: f32) -> Option<&'a Ship> {
    min_by_f32(w.ships.values().filter(|o| o.system == s.system && o.id != s.id && !o.is_derelict() && o.body.pos.distance(s.body.pos) < range && hostile(w, s, o)), |o| o.body.pos.distance(s.body.pos))
}

fn attacker<'a>(w: &'a World, s: &Ship) -> Option<&'a Ship> {
    let calm = crate::tweak::tweaks().ai.dogfight.grudge_calm;
    s.grudge.filter(|(_, until)| *until > w.time && s.calm < calm).and_then(|(id, _)| w.ships.get(&id)).filter(|a| a.system == s.system)
}

// ---- trade planning ---------------------------------------------------------

// DECISION who-docks-where [inferred]: Pirates dock only at dens (or their own stations), and lawful ships never do.
fn can_dock(s: &Ship, st: &Station) -> bool {
    (st.kind == StationKind::Den) == s.faction.is_pirate() || st.faction == s.faction
}

// DECISION npc-trade-planning [inferred]: Traders search every buy-and-sell pair within one jump for the best profit after a cost per jump and per distance, and only take runs with a real margin (tweak: ai.trade). With nothing worth hauling they drift to a random market and look again.
//   why: NPC traders move goods along real price gradients, which is what keeps the economy flowing.
/// Best (buy-at, item, sell-at) within one jump. Pure search over markets.
fn plan_trade(w: &World, s: &Ship) -> Option<(Id, Commodity, Id)> {
    let reachable: Vec<&Station> = w.stations.values().filter(|st| can_dock(s, st) && w.galaxy.hops(s.system, st.system) <= 1).collect();
    let cap = s.stats().cargo as f32;
    let TradeTweaks { min_stock, stock_reserve, hop_cost, distance_cost, min_margin, .. } = crate::tweak::tweaks().ai.trade;
    let options = reachable.iter().flat_map(|a| reachable.iter().filter(move |b| b.id != a.id).flat_map(move |b| Commodity::ALL.iter().map(move |&c| (*a, *b, c))));
    max_by_f32(options.filter(|(a, _, c)| stock(a, *c) > min_stock), |(a, b, c)| {
        let qty = cap.min(stock(a, *c) - stock_reserve).min(s.credits as f32 / ask(a, *c) as f32);
        let margin = (bid(b, *c) - ask(a, *c)) as f32;
        let hops = (w.galaxy.hops(s.system, a.system) + w.galaxy.hops(a.system, b.system)) as f32;
        margin * qty - hops * hop_cost - a.pos.distance(b.pos) * distance_cost
    })
    .filter(|(a, b, c)| bid(b, *c) > ask(a, *c) + min_margin as i64)
    .map(|(a, b, c)| (a.id, c, b.id))
}

fn best_buyer(w: &World, s: &Ship, item: Commodity, same_system: bool) -> Option<Id> {
    let hop_cost = crate::tweak::tweaks().ai.trade.buyer_hop_cost;
    max_by_f32(w.stations.values().filter(|st| can_dock(s, st) && (!same_system || st.system == s.system) && w.galaxy.hops(s.system, st.system) <= 1), |st| {
        bid(st, item) as f32 - hop_cost * w.galaxy.hops(s.system, st.system) as f32
    })
    .map(|st| st.id)
}

fn dock_close(s: &Ship, st: &Station) -> bool {
    let tw = crate::tweak::tweaks();
    s.system == st.system && s.body.pos.distance(st.pos) < tw.world.dock_range * tw.ai.trade.dock_reach
}

/// How far off a market NPCs stop before docking.
fn dock_approach() -> f32 {
    let tw = crate::tweak::tweaks();
    tw.world.dock_range * tw.ai.trade.dock_approach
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
            let (controls, events) = travel(w, s, st.system, st.pos, dock_approach());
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
                None => match w.stations.values().filter(|st| can_dock(s, st)).nth((hash01(s.id as u64, w.day() as i64, 0, 0) * crate::tweak::tweaks().ai.trade.drift_markets) as usize) {
                    Some(st) => goto(st, TradeStage::Pick, vec![]),
                    None => idle(s, Brain::Trader(TradeStage::Pick)),
                },
            }
        }
        TradeStage::Buy { at, item, sell_at } => match w.stations.get(at) {
            None => idle(s, Brain::Trader(TradeStage::Pick)),
            Some(st) => {
                let qty = (s.free_cargo() as f32).min(stock(st, *item) - crate::tweak::tweaks().ai.trade.buy_reserve).min(s.credits as f32 / ask(st, *item).max(1) as f32).max(0.0) as i64;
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
    let tw = crate::tweak::tweaks();
    let k = &tw.ai.miner;
    match stage {
        MineStage::Pick => {
            if s.free_cargo() < k.sell_room {
                let item = s.cargo.iter().max_by_key(|(_, n)| **n).map(|(c, _)| *c).unwrap_or(Commodity::Ore);
                return match best_buyer(w, s, item, true) {
                    Some(at) => idle(s, Brain::Miner(MineStage::Sell { at })),
                    None => idle(s, Brain::Miner(MineStage::Pick)),
                };
            }
            // DECISION npc-mining [inferred]: NPC miners stay in their system, pick a rock by distance and ore value, mine until nearly full, and sell where the price is best locally.
            match min_by_f32(w.asteroids.values().filter(|a| a.system == s.system && a.amount > k.min_rock), |a| a.pos.distance(s.body.pos) - a.ore.base_price() * k.ore_value) {
                Some(a) => idle(s, Brain::Miner(MineStage::Mine { rock: a.id })),
                None => idle(s, Brain::Miner(MineStage::Pick)),
            }
        }
        MineStage::Mine { rock } => match w.asteroids.get(rock) {
            Some(a) if s.free_cargo() > 0 => {
                let dist = a.pos.distance(s.body.pos) - a.radius;
                let (mut c, events) = go(s, a.pos, a.radius + k.standoff);
                c.mine = dist < tw.combat.mine_range * k.reach && facing(&s.body, a.pos) > k.aim;
                Decision { controls: c, brain: Brain::Miner(stage.clone()), target: None, events }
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
                let (controls, events) = travel(w, s, st.system, st.pos, dock_approach());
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
    let tw = crate::tweak::tweaks();
    let jitter = Vec3::new(hash01(s.id as u64, salt, 2, 0) - 0.5, (hash01(s.id as u64, salt, 3, 0) - 0.5) * tw.ai.wander_flatten, hash01(s.id as u64, salt, 4, 0) - 0.5) * tw.ai.wander;
    anchors.get(i.min(anchors.len().saturating_sub(1))).copied().unwrap_or(Vec3::ZERO) + jitter
}

// DECISION patrols [inferred]: Patrols wander between the system's stations, gates and asteroid fields, attacking anything hostile within 2.2 km (tweak: ai.patrol).
fn patrol(w: &World, s: &Ship, waypoint: Vec3, until: f64) -> Decision {
    let PatrolTweaks { engage, reached, duration, stop, throttle } = crate::tweak::tweaks().ai.patrol;
    if let Some(e) = attacker(w, s).or_else(|| nearest_hostile(w, s, engage)) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    if w.time > until || s.body.pos.distance(waypoint) < reached {
        let next = pick_point(w, s, (w.time / 7.0) as i64);
        return idle(s, Brain::Patrol { waypoint: next, until: w.time + duration as f64 });
    }
    let (mut c, events) = go(s, waypoint, stop);
    c.thrust *= throttle;
    Decision { controls: c, brain: s.brain.clone(), target: None, events }
}

fn pirate(w: &World, s: &Ship, lurk: Vec3, until: f64) -> Decision {
    let st = s.stats();
    let PirateTweaks { flee_hull, engage, patrol_weight, duration, circle_rate, circle_radius, throttle } = crate::tweak::tweaks().ai.pirate;
    if let Some(a) = attacker(w, s).filter(|_| s.hull < st.hull * flee_hull) {
        return Decision { controls: flee(s, a.body.pos), brain: s.brain.clone(), target: Some(a.id), events: vec![] };
    }
    // DECISION pirates-prey-on-soft [inferred]: Pirates lurk near stations, gates and fields, attack hostiles within 2.4 km preferring anything that isn't a patrol, and run below 30% hull (tweak: ai.pirate).
    //   why: pirates threaten traders and the player more than they fight the law.
    // Prefer soft targets: whoever's closest, but patrols count double distance.
    let prey = attacker(w, s).or_else(|| {
        min_by_f32(w.ships.values().filter(|o| o.system == s.system && o.id != s.id && hostile(w, s, o) && o.body.pos.distance(s.body.pos) < engage), |o| {
            o.body.pos.distance(s.body.pos) * if matches!(o.brain, Brain::Patrol { .. }) { patrol_weight } else { 1.0 }
        })
    });
    if let Some(p) = prey {
        return Decision { controls: attack(s, p), brain: s.brain.clone(), target: Some(p.id), events: vec![] };
    }
    if w.time > until {
        return idle(s, Brain::Pirate { lurk: pick_point(w, s, (w.time / 11.0) as i64), until: w.time + duration as f64 });
    }
    // Circle the lurk point lazily.
    let ang = (w.time as f32 * circle_rate + s.id as f32) % std::f32::consts::TAU;
    let orbit = lurk + Vec3::new(ang.cos(), 0.0, ang.sin()) * circle_radius;
    let (mut c, events) = go(s, orbit, 0.0);
    c.thrust *= throttle;
    Decision { controls: c, brain: s.brain.clone(), target: None, events }
}

// DECISION formations [deliberate]: Escorts hold a slot off their leader by matching its velocity and closing the gap, lighting their afterburner to catch up, raising shields when it does, and following it through gates.
/// Hold station at `slot` off a leader: match its velocity, close the
/// gap, face where it faces; boost to catch up.
pub fn formation(s: &Ship, leader: &Ship, slot: Vec3) -> Controls {
    let tw = crate::tweak::tweaks();
    let k = &tw.ai.escort;
    let goal = leader.body.pos + leader.body.rot * slot + leader.body.vel * k.lead;
    let to = goal - s.body.pos;
    let gap = to.length();
    let boost = gap > k.boost_gap;
    let push = s.stats().accel() * super::flight::drive(s);
    let speed = super::flight::terminal(&tw.flight.drag, push);
    let want = (leader.body.vel + to * k.close_gain).clamp_length_max(speed);
    let local = s.body.rot.inverse() * want;
    let thrust = Vec3::new(local.x * k.side_gain / speed.max(1.0), local.y * k.side_gain / speed.max(1.0), -super::flight::hold_throttle(push, -local.z)).clamp(Vec3::splat(-1.0), Vec3::splat(1.0));
    let heading = if gap > k.face_gap { to } else { leader.body.forward() };
    Controls { thrust, turn: face(s, heading), boost, shield: leader.controls.shield, ..Controls::default() }
}

// DECISION escort-targeting [inferred]: Escorts shoot, in order: the player's target (wingmen under Engage), the leader's target, whoever is shooting at them or the leader, then any nearby hostile. Wingmen on Form Up only fight back.
/// Who an escort should be shooting: the leader's mark, whoever is shooting
/// at it or us, or any hostile close by.
fn escort_target<'a>(w: &'a World, s: &Ship, leader: &Ship) -> Option<&'a Ship> {
    let engage = if s.wing { w.player.orders == Orders::Engage } else { true };
    let EscortTweaks { mark_range, defend_range, .. } = crate::tweak::tweaks().ai.escort;
    let mark = leader.target.and_then(|t| w.ships.get(&t)).filter(|t| t.system == s.system && engage && hostile(w, s, t) && t.body.pos.distance(s.body.pos) < mark_range);
    let player_mark = if s.wing && engage { match w.view.target { Some(Target::Ship(t)) => w.ships.get(&t).filter(|t| t.system == s.system && hostile(w, s, t)), _ => None } } else { None };
    player_mark
        .or(mark)
        .or_else(|| attacker(w, s))
        .or_else(|| attacker(w, leader))
        .or_else(|| if s.wing { None } else { nearest_hostile(w, s, defend_range) })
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
    let tw = crate::tweak::tweaks();
    let (gate_range, k) = (tw.world.gate_range, &tw.ai.escort);
    let jump = w.gates.values().find(|g| g.system == s.system && g.pos.distance(s.body.pos) < gate_range && leader.body.pos.distance(g.pos) < gate_range * k.gate_follow);
    let jump = jump.filter(|_| leader.body.vel.length() > k.leader_moving).map(|g| Event::Jump { ship: s.id, gate: g.id });
    // Warp with the leader to its slot off where the leader lands, or warp to
    // catch up when left far behind.
    let at_slot = |p: Vec3| p + leader.body.rot * slot;
    let follow = leader.warp.map(|wp| at_slot(wp.to)).filter(|to| to.distance(s.body.pos) > tw.world.warp_min);
    let catch_up = Some(at_slot(leader.body.pos)).filter(|to| to.distance(s.body.pos) > tw.step.autopilot.warp_auto);
    let warp = follow.or(catch_up).filter(|_| s.warp.is_none() && !s.pinned).map(|to| Event::Warp { ship: s.id, to });
    Decision { controls: formation(s, leader, slot), brain: s.brain.clone(), target: None, events: jump.into_iter().chain(warp).collect() }
}

// DECISION site-guards [inferred]: Site guards hold their post and engage anything hostile within 3.5 km (tweak: ai.guard).
fn guard(w: &World, s: &Ship, post: Vec3) -> Decision {
    let GuardTweaks { engage, stop, throttle } = crate::tweak::tweaks().ai.guard;
    if let Some(e) = attacker(w, s).or_else(|| nearest_hostile(w, s, engage)) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    let (mut c, events) = go(s, post, stop);
    c.thrust *= throttle;
    Decision { controls: c, brain: s.brain.clone(), target: None, events }
}

fn assault(w: &World, s: &Ship, goal: Vec3) -> Decision {
    let AssaultTweaks { engage, stop, throttle } = crate::tweak::tweaks().ai.assault;
    if let Some(e) = attacker(w, s).or_else(|| nearest_hostile(w, s, engage)) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    let (mut c, events) = go(s, goal, stop);
    c.thrust *= throttle;
    c.shield = true;
    Decision { controls: c, brain: s.brain.clone(), target: None, events }
}

// DECISION raiders [inferred]: Raiders fly to their target facility and circle-strafe it from about 400 m, only turning on attackers who come within 2 km (tweak: ai.raider).
fn raider(w: &World, s: &Ship, facility: Id) -> Decision {
    let Some(f) = w.facilities.get(&facility).filter(|f| f.health > 0.0 && f.system == s.system) else {
        return idle(s, Brain::Pirate { lurk: s.body.pos, until: w.time });
    };
    let RaiderTweaks { engage, stop, strafe_range, fire_align, strafe, strafe_period } = crate::tweak::tweaks().ai.raider;
    if let Some(e) = attacker(w, s).filter(|e| e.body.pos.distance(s.body.pos) < engage) {
        return Decision { controls: attack(s, e), brain: s.brain.clone(), target: Some(e.id), events: vec![] };
    }
    let dist = f.pos.distance(s.body.pos);
    let (mut c, events) = go(s, f.pos, stop);
    if dist < strafe_range {
        c.turn = face(s, f.pos - s.body.pos);
        c.fire = facing(&s.body, f.pos) > fire_align;
        c.thrust.x = (hash01(s.id as u64, (w.time / strafe_period as f64) as i64, 0, 0) - 0.5) * strafe;
    }
    Decision { controls: c, brain: s.brain.clone(), target: None, events }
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
    let vent_calm = crate::tweak::tweaks().ai.vent_calm;
    decisions.into_iter().fold(w, |w, (id, d)| {
        // DECISION npcs-vent-when-calm [inferred]: NPCs not shooting or shielding vent whenever they hold more than 25% flux (tweak: ai.vent_calm).
        // Out of a fight, everyone vents what they're carrying.
        let w = w.with_ship(id, |s| {
            let calm = !d.controls.shield && !d.controls.fire;
            let controls = Controls { vent: d.controls.vent || (calm && s.flux_frac() > vent_calm), ..d.controls };
            Ship { controls, brain: d.brain, target: d.target, ..s }
        });
        events::apply_all(w, d.events)
    })
}
