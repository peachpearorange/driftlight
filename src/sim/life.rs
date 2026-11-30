//! Fauna and transient effects.

use super::world::*;
use crate::fp::{damp, map_vals};
use crate::rng::hash01;
use glam::{Quat, Vec3};

crate::tweaks! {
    pub struct Tweaks {}
}

// DECISION creature-behaviour [inferred]: Creatures drift slowly between points near their home and ignore you until hurt; then they flee from the player at 3.5x speed, beating faster, for 12 s.
//   why: harmless scenery that reacts, not monsters.
fn swim(c: Creature, w: &World, dt: f32) -> Creature {
    let speed = match c.kind {
        CreatureKind::LumenRay => 28.0,
        CreatureKind::VoidEel => 22.0,
    };
    let player = w.player_ship().filter(|p| p.system == c.system).map(|p| p.body.pos);
    let scared = c.fear > 0.0;
    let wander = if c.body.pos.distance(c.wander) < 150.0 {
        let k = (w.time * 0.1) as i64 + c.id as i64;
        c.home + Vec3::new(hash01(c.id as u64, k, 0, 0) - 0.5, (hash01(c.id as u64, k, 1, 0) - 0.5) * 0.4, hash01(c.id as u64, k, 2, 0) - 0.5) * 1_800.0
    } else {
        c.wander
    };
    let goal_dir = match player {
        Some(p) if scared => (c.body.pos - p).normalize_or_zero(),
        _ => (wander - c.body.pos).normalize_or_zero(),
    };
    let v = if scared { speed * 3.5 } else { speed };
    let vel = c.body.vel.lerp(goal_dir * v, damp(0.6, dt));
    let rot = if vel.length_squared() > 1.0 {
        let want = Quat::from_rotation_arc(Vec3::NEG_Z, vel.normalize());
        c.body.rot.slerp(want, damp(1.2, dt))
    } else {
        c.body.rot
    };
    Creature {
        body: Body { pos: c.body.pos + vel * dt, vel, rot, ..c.body },
        phase: c.phase + dt * if scared { 2.5 } else { 1.0 },
        fear: (c.fear - dt).max(0.0),
        wander,
        ..c
    }
}

pub fn creatures(w: World, dt: f32) -> World {
    // Every creature moves against the same snapshot (`&w`), so this copies
    // them once rather than moving the map out from under the reads.
    let creatures = map_vals(w.creatures.clone(), |_, c| swim(c, &w, dt));
    World { creatures, ..w }
}

pub fn effects(w: World, dt: f32) -> World {
    let fx: Vec<Fx> = w
        .fx
        .iter()
        .filter(|f| f.age + dt < f.ttl)
        .map(|f| Fx { age: f.age + dt, pos: f.pos + f.vel * dt, vel: f.vel * (1.0 - damp(0.4, dt)), ..*f })
        .collect();
    World { fx, ..w }
}
