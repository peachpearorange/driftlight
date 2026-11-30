//! Flight model: `Ship -> Ship`, with flight-assist that chases a desired
//! velocity. Also crew-derived stat modifiers and collision push-out.

use super::data::*;
use super::world::*;
use crate::fp::{damp, map_vals};
use glam::{Quat, Vec3};
use std::collections::BTreeMap;

crate::tweaks! {
    /// Space friction: the deceleration of a ship with nothing pushing it.
    pub struct DragTweaks {
        /// Constant part, m/s².
        base: f32 = 0.4,
        /// Part proportional to speed, per second.
        linear: f32 = 0.073,
        /// Speed squared over this many metres.
        square: f32 = 200.0,
    }
}

crate::tweaks! {
    /// What each point of crew skill adds (shares).
    pub struct CrewTweaks {
        /// Pilot: thrust, turn rate and torque per point.
        pilot: f32 = 0.04,
        /// Gunner: damage per point.
        gunner: f32 = 0.06,
        /// Engineer: flux dissipation per point.
        engineer: f32 = 0.10,
        /// Prospector: mining yield per point.
        prospector: f32 = 0.12,
        /// Engineer: out-of-combat hull repair per point, hull per second.
        engineer_repair: f32 = 0.5,
        /// The best NPC pilot's skill, in points.
        npc_pilot_max: f32 = 5.0,
        /// How rare good NPC pilots are (higher: rarer).
        npc_pilot_skew: f32 = 3.0,
    }
}

crate::tweaks! {
    /// Aligning for and crossing in warp.
    pub struct WarpTweaks {
        /// Warp time for the shortest jump, seconds.
        base_time: f32 = 2.5,
        /// Seconds added per e-fold of distance.
        time_per_efold: f32 = 1.6,
        /// Distance scale of the e-folds, metres.
        efold_dist: f32 = 2_000.0,
        /// The nose must be this well lined up to enter warp (cosine).
        align_cos: f32 = 0.9945,
        /// The drive's light starts building at this alignment (cosine).
        charge_from: f32 = 0.9,
        /// Share of top speed needed to enter warp.
        align_speed: f32 = 0.75,
        /// Curve of the drive's light as it builds (power).
        charge_curve: f32 = 1.5,
        /// Seconds into the warp the light takes to die away.
        charge_fade: f32 = 0.35,
        /// Speed on dropping out, share of top speed.
        exit_speed: f32 = 0.25,
        /// How fast the nose swings onto the warp line, per second.
        turn_ease: f32 = 6.0,
    }
}

crate::tweaks! {
    /// Soft bumps and hard rocks.
    pub struct CollideTweaks {
        /// Push-out spring at first touch, m/s².
        spring_base: f32 = 20.0,
        /// Push-out added per share of the contact radius overlapped, m/s².
        spring_depth: f32 = 700.0,
        /// Push-out added per metre overlapped, m/s².
        spring_metres: f32 = 4.0,
        /// Strongest push-out, m/s².
        spring_max: f32 = 600.0,
        /// How fast the closing speed is damped away, per second.
        damping: f32 = 8.0,
        /// How fast a ship is eased out of an overlap, per second.
        ease: f32 = 4.0,
        /// Deepest a ship may sink in, share of the contact radius...
        max_depth_share: f32 = 0.4,
        /// ...and in metres, whichever is less.
        max_depth: f32 = 60.0,
        /// A station's solid core, share of its radius.
        station_core: f32 = 0.8,
        /// Speed into a rock taken back on touching it (1 = just stop).
        rock_bounce: f32 = 1.1,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// A lit afterburner: thrust multiplier.
        boost_thrust: f32 = 2.5,
        /// A shot-out drive's thrust, share of normal.
        crippled_thrust: f32 = 0.15,
        /// Roll rate, in turn rates.
        roll_rate: f32 = 1.4,
        /// How fast spin dies away with the helm let go, per second.
        spin_coast: f32 = 1.6,
        /// The assist's grip on sideslip and backward drift, in accelerations.
        slip_grip: f32 = 1.5,
        /// Flux dissipation while venting, multiplier.
        vent_rate: f32 = 3.0,
        /// Flux dissipation behind raised shields, multiplier.
        shield_diss: f32 = 0.6,
        /// Seconds without damage before the hull mends (engineers aboard).
        hull_repair_calm: f32 = 6.0,
        /// Seconds without damage before subsystems mend.
        subsys_repair_calm: f32 = 8.0,
        /// Subsystem repair, share per second.
        subsys_repair_rate: f32 = 0.04,
        drag: DragTweaks,
        crew: CrewTweaks,
        warp: WarpTweaks,
        collide: CollideTweaks,
    }
}

// DECISION speed-modes [deliberate]: Every ship, the player's included, flies on its drive's thrust alone; a lit afterburner multiplies the thrust by 2.5 (about 1.6x top speed, and 2.5x the kick), and ships without one can't boost (tweak: flight.boost_thrust). There is no cruise; NPC pilots light their afterburner when they want to boost, if they have one fitted.
//   why: the player asked to drop cruise for EVE-style warp, with speed boosts as hotbar modules, and then for NPCs to fly by the same rules as the player.

// DECISION crew-perks [deliberate]: Each point of crew skill adds: pilot +4% thrust, turn rate and torque; gunner +6% damage; engineer +10% flux dissipation and out-of-combat hull repair; prospector +12% mining (tweak: flight.crew). Hired crew serve the player; every NPC ship has a pilot of its own, 0 to 5 points, most of them green and a few aces (tweaks: flight.crew.npc_pilot_max, flight.crew.npc_pilot_skew).
//   why: hiring crew is a player progression path; the player asked for NPCs with good pilots to fly better too.
/// An NPC pilot's skill, fixed per ship: most are green, a few are aces.
fn npc_pilot(s: &Ship) -> f32 {
    let k = &crate::tweak::tweaks().flight.crew;
    (crate::rng::hash01(s.id as u64, 0x9170, 0, 0).powf(k.npc_pilot_skew) * (k.npc_pilot_max + 1.0)).floor().min(k.npc_pilot_max)
}

/// The skill of whoever flies `s`: the player's pilot crew, or the NPC's own.
pub fn pilot_skill(w: &World, s: &Ship) -> f32 {
    if s.is_player() { w.player.crew_skill(CrewRole::Pilot) } else { npc_pilot(s) }
}

/// Stats after the pilot's skill and (the player's) other crew.
pub fn effective_stats(w: &World, s: &Ship) -> ShipStats {
    let base = s.stats();
    let CrewTweaks { pilot, gunner, engineer, prospector, .. } = crate::tweak::tweaks().flight.crew;
    let crew = |role: CrewRole| if s.is_player() { w.player.crew_skill(role) } else { 0.0 };
    let pilot = 1.0 + pilot * pilot_skill(w, s);
    ShipStats {
        thrust: base.thrust * pilot,
        turn: base.turn * pilot,
        torque: base.torque * pilot,
        gunnery: base.gunnery * (1.0 + gunner * crew(CrewRole::Gunner)),
        flux_diss: base.flux_diss * (1.0 + engineer * crew(CrewRole::Engineer)),
        mining: base.mining * (1.0 + prospector * crew(CrewRole::Prospector)),
        ..base
    }
}

/// Is the ship's afterburner lit?
pub fn burning(s: &Ship) -> bool {
    s.active.iter().any(|(a, _)| matches!(a, Ability::Module(i) if s.modules.get(*i as usize) == Some(&ModuleKind::Afterburner)))
}


// DECISION space-friction [deliberate]: Space here behaves a little like water: a moving ship is held back by 0.4 m/s² + 7.3% of its speed a second + its speed squared over 200 m (tweak: flight.drag). It's the same for every ship, it's the only thing that slows one down, and it's what sets a ship's top speed: the speed where friction matches the drive's push. The law was fitted so the hull table's top speeds hold, with acceleration from rest 77-100% of what it was under the old hard cap (couriers lose most, fighters and haulers about none). Like a boat a ship sheds speed fast when fast and glides when slow: from 100 m/s it halves in 1.6 s, is down to 10 m/s after 9 s and stops after about 22 s and 340 m.
//   why: the player wanted braking to come from space friction, not the thrusters, like a boat's drag but somewhat weaker; then for there to be no hard speed cap, with thrust, friction and mass setting top speed, keeping the old top speeds and a little less acceleration.
//   alt: a hard top speed per hull, the drive pushing at a set acceleration up to it (0.4 + 3%·v + v²/300 then only slowed ships down); a drag coefficient per hull, to keep both the old speeds and accelerations.
/// Space friction's deceleration (m/s²) at speed `v`.
pub fn drag(k: &DragTweaks, v: f32) -> f32 {
    let v = v.abs();
    k.base + k.linear * v + v * v / k.square
}

/// The speed at which space friction cancels a push of `a` m/s².
pub fn terminal(k: &DragTweaks, a: f32) -> f32 {
    // v²/square + linear·v + base = a
    let c = (a - k.base).max(0.0);
    0.5 * k.square * ((k.linear * k.linear + 4.0 * c / k.square).sqrt() - k.linear)
}

// DECISION crippled-drive [deliberate]: A shot-out drive allows no boost and only 15% of its thrust, a little over a third of normal top speed (tweak: flight.crippled_thrust).
//   why: shooting out engines (via TACS) strands a ship, so it can't run.
// DECISION web-drag [deliberate]: A stasis web multiplies a ship's thrust by the square of its web factor (0.5 for one web makes a quarter), which about halves its top speed against space friction.
/// What the drive's thrust is multiplied by right now: raised by a lit
/// afterburner, cut by a shot-out drive or a web.
pub fn drive(s: &Ship) -> f32 {
    let ft = &crate::tweak::tweaks().flight;
    let crippled = s.broken(Subsystem::Engines);
    let boost = burning(s) && !crippled;
    (if boost { ft.boost_thrust } else { 1.0 }) * if crippled { ft.crippled_thrust } else { 1.0 } * s.webbed * s.webbed
}

/// How fast the drive can push this ship right now from rest, m/s².
pub fn push(w: &World, s: &Ship) -> f32 {
    effective_stats(w, s).accel() * drive(s)
}

/// The top speed the ship can reach right now, at full throttle.
pub fn top_speed(w: &World, s: &Ship) -> f32 {
    terminal(&crate::tweak::tweaks().flight.drag, push(w, s))
}

/// The throttle (share of thrust) that holds speed `v` against space
/// friction, for a ship whose drive can push `push` m/s².
pub fn hold_throttle(push: f32, v: f32) -> f32 {
    if v <= 0.0 { 0.0 } else { (drag(&crate::tweak::tweaks().flight.drag, v) / push.max(1e-3)).min(1.0) }
}

/// The fastest a ship can be going and still have space friction stop it
/// within `d` metres.
pub fn stop_speed(d: f32) -> f32 {
    use std::cell::RefCell;
    use std::rc::Rc;
    thread_local! {
        // Stopping distance from each whole m/s up to 2000, for each drag
        // law it has been asked about (the drag knobs are live).
        static TABLES: RefCell<crate::tweak::Fresh<[u32; 3], Rc<Vec<f32>>>> = RefCell::new(crate::tweak::Fresh::new());
    }
    let k = crate::tweak::tweaks().flight.drag.clone();
    let key = [k.base.to_bits(), k.linear.to_bits(), k.square.to_bits()];
    let t = TABLES.with(|c| c.borrow_mut().get(&key)).unwrap_or_else(|| {
        let table = std::iter::once(0.0f32)
            .chain((1..=2000).scan(0.0f32, |dist, v| {
                // d(dist)/dv = v / drag(v), by the midpoint rule.
                let m = v as f32 - 0.5;
                *dist += m / drag(&k, m);
                Some(*dist)
            }))
            .collect();
        TABLES.with(|c| c.borrow_mut().put(key, Rc::new(table)))
    });
    let d = d.max(0.0);
    let i = t.partition_point(|&x| x <= d);
    if i >= t.len() {
        return 2000.0;
    }
    let (a, b) = (t[i - 1], t[i]);
    (i - 1) as f32 + (d - a) / (b - a).max(1e-6)
}

/// Eased warp progress, and its rate, at `u` in 0..1: quick to build, long
/// to settle.
fn warp_curve(u: f32) -> (f32, f32) {
    let u = u.clamp(0.0, 1.0);
    (u * u * u * (u * (u * 6.0 - 15.0) + 10.0), 30.0 * u * u * (u - 1.0) * (u - 1.0))
}

// DECISION warp-timing [deliberate]: A warp takes 2.5 s plus 1.6 s per e-fold of distance over 2 km (about 4 s for 3 km, 7 s for 30 km, 10 s for 200 km), on a smootherstep curve. Before it the ship must point within 6 degrees of the destination at 75% of top speed; after it, it drops out at a quarter of top speed (tweak: flight.warp).
//   why: EVE's align-then-warp rhythm, scaled to this game's system sizes; long trips take seconds, not minutes, without a cruise mode.
// DECISION warp-charge [deliberate]: The warp drive's light builds while the ship aligns (with how close its nose is to the line and how near it is to warp speed), peaks as it enters warp and dies away in the first moments of the jump; in warp itself the ship shows no glow or trails.
//   why: the player wanted the warp light before the warp, as the drive spools up, not during it.
/// How charged the warp drive looks, 0 to 1.
pub fn warp_charge(s: &Ship) -> f32 {
    match s.warp {
        Some(Warp { to, stage: WarpStage::Align }) => {
            let k = crate::tweak::tweaks().flight.warp.clone();
            let st = s.stats();
            let dir = (to - s.body.pos).normalize_or_zero();
            let aim = ((s.body.forward().dot(dir) - k.charge_from) / (k.align_cos - k.charge_from)).clamp(0.0, 1.0);
            let speed = (s.body.vel.dot(s.body.forward()) / (st.speed() * k.align_speed)).clamp(0.0, 1.0);
            (aim * speed).powf(k.charge_curve)
        }
        Some(Warp { stage: WarpStage::Warp { t, .. }, .. }) => (1.0 - t / crate::tweak::tweaks().flight.warp.charge_fade).max(0.0),
        None => 0.0,
    }
}

pub fn warp_time(k: &WarpTweaks, d: f32) -> f32 {
    k.base_time + k.time_per_efold * (1.0 + d / k.efold_dist).ln()
}

fn fly_ship(ft: &Tweaks, st: &ShipStats, repair: f32, s: Ship, dt: f32) -> Ship {
    // In warp proper the drive is out of the pilot's hands.
    if let Some(Warp { to, stage: WarpStage::Warp { from, t, dur } }) = s.warp {
        let t = t + dt;
        let (k, rate) = warp_curve(t / dur);
        let dir = (to - from).normalize_or(s.body.forward());
        let rot = Quat::from_rotation_arc(Vec3::NEG_Z, dir);
        let rot = s.body.rot.slerp(rot, damp(ft.warp.turn_ease, dt)).normalize();
        if t >= dur {
            let body = Body { pos: to, vel: dir * st.speed() * ft.warp.exit_speed, rot, spin: Vec3::ZERO };
            return Ship { body, warp: None, throttle: 0.0, ..s };
        }
        let body = Body { pos: from + (to - from) * k, vel: (to - from) * rate / dur, rot, spin: Vec3::ZERO };
        return Ship { body, warp: Some(Warp { to, stage: WarpStage::Warp { from, t, dur } }), throttle: 1.0, ..s };
    }
    let aligning = matches!(s.warp, Some(Warp { stage: WarpStage::Align, .. }));
    let c = match s.warp {
        Some(Warp { to, .. }) if aligning => Controls { thrust: Vec3::NEG_Z, turn: super::ai::face(&s, to - s.body.pos), brake: false, ..s.controls },
        _ => s.controls,
    };
    let mult = drive(&s);

    // Rotation: the helm twists toward the requested spin as fast as the
    // ship's torque can turn its mass.
    let want_spin = c.turn.clamp(Vec3::splat(-1.0), Vec3::splat(1.0)) * Vec3::new(st.turn, st.turn, st.turn * ft.roll_rate);
    // DECISION rotational-inertia [deliberate]: The helm changes a ship's spin at a steady rate set by its torque over its moment of inertia (mass × radius²; roll 1.4x easier), speeding a turn up or, with reverse torque, slowing it down. Torque comes from the hull: each role's light hull reaches full turn rate in a set time (fighter 0.3 s, courier 0.5, gunship 0.8, miner 1.2, hauler 1.5, capital 3), each tier up 25% slower, and heavier forms and motifs, armour plates and bigger jittered radii slower still; gyrostabilizers (+20%), nanofiber frames (+10%) and pilot skill (+4% a point) add torque. In manual flight, letting go of an axis lets the spin die away slowly (rate 1.6, about 0.6 s) as a little rotational friction; NPCs and the autopilot counter-spin to stop (see face-and-stop). Every ship, the player's included, works the same way (tweaks: design.spin_up, design.effects.*_torque, flight.spin_coast).
    //   why: the player asked for less space friction, rotation included, so turns carry on a moment after you let go; then for the player's helm not to be special and for ships to have rotational inertia from their mass, with their torque from their generated stats and modules, so bigger ships turn slower.
    //   alt: every ship's spin easing toward the request at a fixed rate (10 a second for the player, 6 for NPCs), whatever its size.
    let a = st.spin_accel() * dt * Vec3::new(1.0, 1.0, ft.roll_rate);
    let axis = |have: f32, want: f32, a: f32| if want == 0.0 && c.coast { have * (1.0 - damp(ft.spin_coast, dt)) } else { have + (want - have).clamp(-a, a) };
    let spin = Vec3::new(axis(s.body.spin.x, want_spin.x, a.x), axis(s.body.spin.y, want_spin.y, a.y), axis(s.body.spin.z, want_spin.z, a.z));
    let rot = (s.body.rot * Quat::from_euler(glam::EulerRot::YXZ, spin.y * dt, spin.x * dt, spin.z * dt)).normalize();

    // DECISION flight-assist [deliberate]: Ships thrust only forward along the keel (no strafing, no lift, no reverse) and their velocity follows the nose: sideslip, and any drift backwards, is bled off by the assist at 1.5x the drive's acceleration from rest (tweak: flight.slip_grip). The throttle is a share of the drive's thrust, which is pushed against space friction; nothing caps the speed but that. Nothing pushes a ship slower: pulling back on the throttle, S, the throttle at zero and dropping out of a boost all leave it to space friction (see space-friction).
    //   why: EVE-like flight that carves turns; the player asked for no sideways, vertical or backwards movement, and said that braking isn't the thrusters' job but space friction's.
    //   alt: brakes shedding speed at 2.5x the drive's acceleration (4x over top speed), with coasting losing 1.5% a second (the previous model).
    // Translation: thrust along the keel only; velocity follows the nose.
    let fwd = rot * Vec3::NEG_Z;
    let throttle = c.thrust.z.clamp(-1.0, 1.0);
    let brake = c.brake || throttle > 0.0;
    let thrust = Vec3::new(0.0, 0.0, throttle.min(0.0));
    let push = if brake { 0.0 } else { -thrust.z * st.accel() * mult };
    let along = s.body.vel.dot(fwd);
    // Sideslip bleeds off, so the velocity swings round with the nose.
    let slip = s.body.vel - fwd * along;
    let slip = slip - slip.clamp_length_max(st.accel() * ft.slip_grip * dt);
    // Nor does a ship drift tail-first for long; going forward, the drive
    // pushes and space friction holds it back.
    let along = if along < 0.0 { (along + st.accel() * ft.slip_grip * dt).min(0.0) + push * dt } else { (along + (push - drag(&ft.drag, along)) * dt).max(0.0) };
    let vel = fwd * along + slip;
    // Aligned and up to speed: into warp.
    let warp = match s.warp {
        Some(Warp { to, .. }) if aligning && !s.pinned => {
            let dir = (to - s.body.pos).normalize_or_zero();
            if fwd.dot(dir) > ft.warp.align_cos && along >= st.speed() * ft.warp.align_speed * s.webbed.min(1.0) {
                let d = to.distance(s.body.pos);
                Some(Warp { to, stage: WarpStage::Warp { from: s.body.pos, t: 0.0, dur: warp_time(&ft.warp, d) } })
            } else {
                s.warp
            }
        }
        Some(_) if aligning => None,
        w => w,
    };
    let calm = s.calm + dt;
    // DECISION flux-dissipation [deliberate]: Flux drains continuously: at 60% speed with shields up, and three times faster while venting, but a venting ship can't raise shields (tweaks: flight.shield_diss, flight.vent_rate).
    //   why: venting is a gamble that trades defence for recovery, as in Starsector.
    // Flux: shed continuously, slower behind raised shields, fast when venting.
    let overload = (s.overload - dt).max(0.0);
    let venting = (s.venting || (c.vent && s.flux > 0.0)) && overload <= 0.0;
    let diss = st.flux_diss * if venting { ft.vent_rate } else if s.shield_up { ft.shield_diss } else { 1.0 };
    let flux = (s.flux - diss * dt).max(0.0);
    Ship {
        body: Body { pos: s.body.pos + vel * dt, vel, rot, spin },
        flux,
        venting: venting && flux > 0.0,
        overload,
        shield_up: c.shield && overload <= 0.0 && !venting,
        mounts: s.mounts.iter().map(|m| Mount { cooldown: (m.cooldown - dt).max(0.0), ..*m }).collect(),
        // DECISION out-of-combat-repair [inferred]: After 6 s without taking damage, the player's hull repairs itself only if there are engineers aboard. After 8 s, every ship's subsystems come back at 4% a second (tweaks: flight.hull_repair_calm, flight.subsys_repair_calm, flight.subsys_repair_rate).
        //   why: subsystem damage is a fight-local effect; hull damage is meant to persist unless you invest in crew.
        hull: if calm > ft.hull_repair_calm && !s.is_derelict() { (s.hull + repair * dt).min(st.hull) } else { s.hull },
        // Damage-control crews bring subsystems back once the shooting stops (unless derelict).
        subsys: if calm > ft.subsys_repair_calm && !s.is_derelict() { s.subsys.map(|x| (x + ft.subsys_repair_rate * dt).min(1.0)) } else { s.subsys },
        throttle: if brake { 0.0 } else { (thrust.z.abs() * mult).min(6.0) },
        calm,
        warp,
        ..s
    }
}

// DECISION soft-collisions [deliberate]: Collisions with big things are soft, EVE-style: anything overlapping a station, a planet, the star or another ship is pushed apart by a spring that grows with the overlap and eased out of it (and the closing speed is damped away), so ships bump and slide off rather than stop dead. Ships shove each other in proportion to their mass (radius cubed). A ship more than 40% of the way in (or 60 m, for big things) is put back on that line (tweak: flight.collide). No collision damage.
//   why: the player asked for EVE-like soft collisions; bumps read as physical without ever trapping or killing you.
//   alt: hard push-out with a rebound and no ship-to-ship contact (the earlier model).
/// One soft contact: push `s` out of a sphere at `c` (radius `rad`), with
/// `share` of the shove (1 for immovable things).
fn bump(k: &CollideTweaks, s: Ship, c: Vec3, rad: f32, share: f32, dt: f32) -> Ship {
    let r = s.stats().radius;
    let d = s.body.pos - c;
    let min = rad + r;
    let dist = d.length();
    if dist >= min || dist < 1e-3 {
        return s;
    }
    let n = d / dist;
    let over = min - dist;
    // Spring out, harder the deeper it goes; damp the closing speed.
    let push = (k.spring_base + k.spring_depth * over / min + k.spring_metres * over).min(k.spring_max) * share * dt;
    let closing = s.body.vel.dot(n).min(0.0);
    let vel = s.body.vel - n * closing * (1.0 - (-k.damping * share * dt).exp()) + n * push;
    // Ease out of the overlap too: the assist's slip grip would otherwise eat
    // a sideways shove.
    let pos = s.body.pos + n * over * (1.0 - (-k.ease * share * dt).exp());
    let limit = (min * k.max_depth_share).min(k.max_depth);
    let pos = if (pos - c).length() < min - limit { c + n * (min - limit) } else { pos };
    Ship { body: Body { pos, vel, ..s.body }, ..s }
}

/// Everything big and solid in a system that ships bump off softly
/// (centre, radius).
fn obstacles(w: &World, sys: SysId, station: f32) -> Vec<(Vec3, f32)> {
    w.stations
        .values()
        .filter(|st| st.system == sys)
        .map(|st| (st.pos, station))
        .chain(std::iter::once((Vec3::ZERO, w.sys(sys).star.radius)))
        .chain(w.sys(sys).planets.iter().map(|p| (p.pos(w.time), p.radius)))
        .collect()
}

// DECISION rock-collisions [deliberate]: Asteroids, and the rubble filling their fields, are hard: a ship touching one is put back on its surface (the rock's real shape, not a bounding ball) and loses the speed it had into it, keeping the rest, so it slides along. Ships, stations, planets and the star stay soft bumps.
//   why: the player flew straight through rocks; a rock you can see should stop you.
/// Where `p` (a ball of radius `rs`) touches something hard: the point it
/// must be put back to, and the surface normal there.
type Touch = (Vec3, Vec3);

/// Touching asteroid `a`?
fn touch_rock(a: &Asteroid, time: f64, p: Vec3, rs: f32) -> Option<Touch> {
    let d = p - a.pos;
    let dist = d.length();
    if dist >= a.radius + rs || dist < 1e-3 {
        return None;
    }
    let rot = a.rot(time);
    let form = crate::content::structures::rock_form(a.variant);
    let local = rot.inverse() * (d / dist);
    let at = |n: Vec3| n * form.surface(n) * a.radius;
    let s = at(local);
    let reach = s.length() + rs;
    if dist >= reach {
        return None;
    }
    // The surface's normal there, from two nearby points on it.
    let t1 = local.any_orthonormal_vector();
    let t2 = local.cross(t1);
    let e = 0.06;
    let n = (at((local + t1 * e).normalize()) - s).cross(at((local + t2 * e).normalize()) - s).normalize_or(local);
    let n = if n.dot(local) < 0.0 { -n } else { n };
    Some((a.pos + d / dist * reach, (rot * n).normalize()))
}

/// Touching any rock of a field's rubble near `p`?
fn touch_rubble(w: &World, sys: SysId, p: Vec3, rs: f32) -> Vec<Touch> {
    w.sys(sys)
        .fields
        .iter()
        .filter(|&&fi| w.galaxy.fields[fi].center.distance(p) < w.galaxy.fields[fi].radius * 1.2 + 250.0)
        .flat_map(|&fi| {
            let f = &w.galaxy.fields[fi];
            (0..crate::tweak::tweaks().world.rubble.per_field).filter_map(move |k| {
                let (c, rot) = rubble(f, fi, k, w.time);
                (c.distance_squared(p) < (190.0 + rs) * (190.0 + rs)).then_some((k, c, rot))
            })
        })
        .flat_map(|(k, c, rot)| {
            let local = rot.inverse() * (p - c);
            crate::content::structures::debris_layout((k % 4) as u8).into_iter().filter_map(move |pb| {
                let d = local - pb.at;
                let reach = pb.solid() + rs;
                let dist = d.length();
                (dist < reach && dist > 1e-3).then(|| {
                    let n = rot * (d / dist);
                    (c + rot * pb.at + n * reach, n)
                })
            })
        })
        .collect()
}

/// Put a ship back outside a hard surface, keeping its slide along it.
fn rebound(bounce: f32, s: Ship, (to, n): Touch) -> Ship {
    let into = s.body.vel.dot(n).min(0.0);
    Ship { body: Body { pos: to, vel: s.body.vel - n * into * bounce, ..s.body }, ..s }
}

/// Ships by system, for ship-to-ship bumps: (id, position, radius).
type Crowd = BTreeMap<SysId, Vec<(Id, Vec3, f32)>>;

fn crowd(w: &World, skip: Option<Id>) -> Crowd {
    w.ships.values().filter(|s| Some(s.id) != skip).fold(Crowd::new(), |mut m, s| {
        m.entry(s.system).or_default().push((s.id, s.body.pos, s.stats().radius));
        m
    })
}

fn collide(tw: &crate::tweak::Tweaks, w: &World, crowd: &Crowd, s: Ship, dt: f32) -> Ship {
    let k = &tw.flight.collide;
    let (sys, here, r) = (s.system, s.body.pos, s.stats().radius);
    let s = obstacles(w, sys, tw.world.station_radius * k.station_core).into_iter().fold(s, |s, (c, rad)| bump(k, s, c, rad, 1.0, dt));
    let s = w.asteroids.values().filter(|a| a.system == sys && a.pos.distance_squared(here) < (a.radius + r) * (a.radius + r)).fold(s, |s, a| match touch_rock(a, w.time, s.body.pos, r) {
        Some(t) => rebound(k.rock_bounce, s, t),
        None => s,
    });
    let s = touch_rubble(w, sys, s.body.pos, r).into_iter().fold(s, |s, t| rebound(k.rock_bounce, s, t));
    let me = s.id;
    let mass = |x: f32| x * x * x;
    crowd.get(&sys).into_iter().flatten().filter(|(id, p, ro)| *id != me && p.distance_squared(here) < (r + ro) * (r + ro)).fold(s, |s, &(_, p, ro)| {
        let share = mass(ro) / (mass(ro) + mass(r));
        bump(k, s, p, ro, share, dt)
    })
}

/// Where `s` will be over the next `secs` seconds, sampled every `every`
/// seconds, flying the real flight model: `steer` gives the controls at each
/// moment (an autopilot's), or `None` to hold the ones it has now.
pub fn predict(w: &World, s: &Ship, secs: f32, every: f32, steer: &dyn Fn(&Ship) -> Option<Controls>) -> Vec<Body> {
    let st = effective_stats(w, s);
    let tw = crate::tweak::tweaks();
    // The sim's own fixed step, so the prediction is the flight it will fly.
    let dt = 1.0 / 60.0;
    let per = (every / dt).round().max(1.0) as usize;
    let steps = (secs / dt).round() as usize;
    // Only what flight reads; skip the rest of the ship's state.
    let mut sh = Ship { mounts: vec![], ..s.clone() };
    let mut out = Vec::with_capacity(steps / per + 1);
    for k in 1..=steps {
        if let Some(c) = steer(&sh) {
            sh.controls = Controls { fire: false, fire2: false, ..c };
        }
        sh = fly_ship(&tw.flight, &st, 0.0, sh, dt);
        if k % per == 0 {
            out.push(sh.body);
        }
    }
    out
}

/// Begin aligning `id` for a warp to `to`. Errors say why it can't.
pub fn start_warp(w: &World, id: Id, to: Vec3) -> Result<Ship, &'static str> {
    let s = w.ships.get(&id).ok_or("No ship.")?;
    if s.pinned {
        return Err("Warp drive disrupted!");
    }
    if s.broken(Subsystem::Engines) {
        return Err("Drive offline: can't warp.");
    }
    if to.distance(s.body.pos) < crate::tweak::tweaks().world.warp_min {
        return Err("Too close to warp.");
    }
    Ok(Ship { warp: Some(Warp { to, stage: WarpStage::Align }), ..s.clone() })
}

pub fn fly(w: World, dt: f32) -> World {
    // DECISION world-runs-while-docked [inferred]: The universe keeps running while you're docked or in menus; only your own ship is frozen in place.
    //   why: the galaxy is meant to feel alive; you can't pause it by opening a menu.
    let docked = match w.view.mode {
        Mode::Docked { .. } | Mode::Dead { .. } => Some(w.player.ship),
        _ => None,
    };
    let tw = crate::tweak::tweaks();
    let repair = tw.flight.crew.engineer_repair * w.player.crew_skill(CrewRole::Engineer);
    // Every ship integrates against the same snapshot (`&w`: collisions,
    // stats), so this copies the ships once per step.
    let crowd = crowd(&w, docked);
    let ships = map_vals(w.ships.clone(), |&id, s| {
        if Some(id) == docked {
            return s;
        }
        let st = effective_stats(&w, &s);
        let s = fly_ship(&tw.flight, &st, if s.is_player() { repair } else { 0.0 }, s, dt);
        if s.warp.is_some_and(|wp| matches!(wp.stage, WarpStage::Warp { .. })) {
            return s;
        }
        collide(&tw, &w, &crowd, s, dt)
    });
    World { ships, ..w }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::gen::new_ship;

    #[test]
    fn full_throttle_approaches_top_speed_forward() {
        let s = new_ship(1, "t", DesignKey { faction: FactionId(7), role: Role::Fighter, tier: 1, seed: 3 }, SysId(0), Body::default(), Brain::Player);
        let s = Ship { controls: Controls { thrust: Vec3::NEG_Z, ..Default::default() }, ..s };
        let st = s.stats();
        let ft = crate::tweak::tweaks().flight.clone();
        let s = (0..600).fold(s, |s, _| fly_ship(&ft, &st, 0.0, s, 1.0 / 60.0));
        assert!((s.body.vel.length() - st.speed()).abs() < 1.0);
        assert!(s.body.vel.normalize().dot(Vec3::NEG_Z) > 0.999);
    }
}
