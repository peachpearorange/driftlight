//! Fauna and transient effects.

use super::world::*;
use crate::fp::{damp, map_vals};
use crate::rng::hash01;
use glam::{Quat, Vec3};

// DECISION creature-behaviour [inferred]: Creatures drift slowly between points near their home and ignore you until hurt; then they flee from the player at 3.5x speed, beating faster, for 12 s. (tweaks: life)
//   why: harmless scenery that reacts, not monsters.
crate::tweaks! {
    pub struct Tweaks {
        /// Lumen ray cruising speed, m/s.
        ray_speed: f32 = 28.0,
        /// Void eel cruising speed, m/s.
        eel_speed: f32 = 22.0,
        /// Speed multiplier while fleeing.
        flee_speed: f32 = 3.5,
        /// Wingbeat rate multiplier while fleeing.
        flee_beat: f32 = 2.5,
        /// A creature picks a new wander point once this close to the last, m.
        wander_reach: f32 = 150.0,
        /// Seconds before the next wander point changes.
        wander_period: f32 = 10.0,
        /// Width of the wander area around home, m.
        wander_spread: f32 = 1_800.0,
        /// Height of the wander area, share of its width.
        wander_flatness: f32 = 0.4,
        /// How quickly a creature takes up a new velocity, per second.
        agility: f32 = 0.6,
        /// How quickly a creature turns to face its way, per second.
        turn: f32 = 1.2,
        /// How quickly effect particles slow down, per second.
        fx_drag: f32 = 0.4,
    }
}

fn swim(c: Creature, w: &World, dt: f32, t: &Tweaks) -> Creature {
    let &Tweaks { ray_speed, eel_speed, flee_speed, flee_beat, wander_reach, wander_period, wander_spread, wander_flatness, agility, turn, .. } = t;
    let speed = match c.kind {
        CreatureKind::LumenRay => ray_speed,
        CreatureKind::VoidEel => eel_speed,
    };
    let player = w.player_ship().filter(|p| p.system == c.system).map(|p| p.body.pos);
    let scared = c.fear > 0.0;
    let wander = if c.body.pos.distance(c.wander) < wander_reach {
        let k = (w.time / wander_period as f64) as i64 + c.id as i64;
        c.home + Vec3::new(hash01(c.id as u64, k, 0, 0) - 0.5, (hash01(c.id as u64, k, 1, 0) - 0.5) * wander_flatness, hash01(c.id as u64, k, 2, 0) - 0.5) * wander_spread
    } else {
        c.wander
    };
    let goal_dir = match player {
        Some(p) if scared => (c.body.pos - p).normalize_or_zero(),
        _ => (wander - c.body.pos).normalize_or_zero(),
    };
    let v = if scared { speed * flee_speed } else { speed };
    let vel = c.body.vel.lerp(goal_dir * v, damp(agility, dt));
    let rot = if vel.length_squared() > 1.0 {
        let want = Quat::from_rotation_arc(Vec3::NEG_Z, vel.normalize());
        c.body.rot.slerp(want, damp(turn, dt))
    } else {
        c.body.rot
    };
    Creature {
        body: Body { pos: c.body.pos + vel * dt, vel, rot, ..c.body },
        phase: c.phase + dt * if scared { flee_beat } else { 1.0 },
        fear: (c.fear - dt).max(0.0),
        wander,
        ..c
    }
}

pub fn creatures(w: World, dt: f32) -> World {
    // Every creature moves against the same snapshot (`&w`), so this copies
    // them once rather than moving the map out from under the reads.
    let t = crate::tweak::tweaks();
    let creatures = map_vals(w.creatures.clone(), |_, c| swim(c, &w, dt, &t.life));
    World { creatures, ..w }
}

pub fn effects(w: World, dt: f32) -> World {
    let drag = crate::tweak::tweaks().life.fx_drag;
    let fx: Vec<Fx> = w
        .fx
        .iter()
        .filter(|f| f.age + dt < f.ttl)
        .map(|f| Fx { age: f.age + dt, pos: f.pos + f.vel * dt, vel: f.vel * (1.0 - damp(drag, dt)), ..*f })
        .collect();
    World { fx, ..w }
}
