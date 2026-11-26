//! Salvage: wrecks spill cargo pods; fly close and the tractor scoops them.

use super::data::*;
use super::economy::add_cargo;
use super::world::*;
use crate::fp::filter_vals;
use glam::Vec3;

pub const SCOOP_RANGE: f32 = 70.0;
pub const POD_LIFETIME: f32 = 240.0;

/// What a destroyed ship leaves behind: some of its hold, plus parts.
pub fn wreck(w: World, s: &Ship) -> World {
    let (pod, w) = w.roll(|g| {
        let mut cargo: Cargo = s.cargo.iter().filter_map(|(&c, &n)| {
            let k = (n as f32 * g.range(0.2, 0.6)) as u32;
            (k > 0).then_some((c, k))
        }).collect();
        let parts = (s.stats().radius * g.range(0.1, 0.4)) as i64;
        cargo = add_cargo(cargo, *g.pick(&[Commodity::Alloy, Commodity::Electronics, Commodity::Munitions]), parts);
        (cargo, (s.credits as f32 * g.range(0.0, 0.08)) as i64, g.unit_vec3() * 6.0)
    });
    let (cargo, credits, drift) = pod;
    if cargo.is_empty() && credits == 0 {
        return w;
    }
    let (id, w) = w.fresh_id();
    let pod = Pod { id, system: s.system, pos: s.body.pos, vel: s.body.vel * 0.3 + drift, cargo, credits, ttl: POD_LIFETIME };
    World { pods: w.pods.update(id, pod), ..w }
}

/// Pods drift and expire; the player's tractor scoops what fits.
pub fn salvage(w: World, dt: f32) -> World {
    let pods = filter_vals(w.pods.clone(), |_, p| p.ttl > dt);
    let pods = crate::fp::map_vals(pods, |_, p| Pod { pos: p.pos + p.vel * dt, ttl: p.ttl - dt, ..p });
    let w = World { pods, ..w };
    let Some(me) = w.player_ship().cloned() else { return w };
    if w.view.mode != Mode::Flight {
        return w;
    }
    let near: Vec<Pod> = w.pods.values().filter(|p| p.system == me.system && p.pos.distance(me.body.pos) < SCOOP_RANGE + me.stats().radius).cloned().collect();
    near.into_iter().fold(w, scoop)
}

fn scoop(w: World, pod: Pod) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let (taken, left) = pod.cargo.iter().fold((Cargo::new(), Cargo::new()), |(mut taken, mut left), (&c, &n)| {
        let room = me.free_cargo().saturating_sub(super::world::cargo_total(&taken));
        let k = n.min(room);
        if k > 0 {
            taken.insert(c, k);
        }
        if n > k {
            left.insert(c, n - k);
        }
        (taken, left)
    });
    if taken.is_empty() && pod.credits == 0 {
        return w;
    }
    let cargo = taken.iter().fold(me.cargo.clone(), |c, (&k, &n)| add_cargo(c, k, n as i64));
    let what = taken.iter().map(|(c, n)| format!("{} {}", n, c.name())).collect::<Vec<_>>().join(", ");
    let pods = if left.is_empty() { w.pods.without(&pod.id) } else { w.pods.update(pod.id, Pod { cargo: left, credits: 0, ..pod.clone() }) };
    let msg = if pod.credits > 0 { format!("Salvaged {} and {} cr.", what, pod.credits) } else { format!("Salvaged {}.", what) };
    World { pods, ..w }.with_ship(me.id, |s| Ship { cargo, ..s }).credit(pod.credits).note(msg, Vec3::new(1.0, 0.85, 0.45))
}
