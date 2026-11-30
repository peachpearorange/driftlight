//! Gates and jumps.

use super::events::{self, fx};
use super::world::*;
use crate::fp::Pipe;
use glam::{Quat, Vec3};

crate::tweaks! {
    pub struct Tweaks {
        /// How far inside the return gate a jump arrives, metres.
        arrival: f32 = 380.0,
        /// Speed on arrival, m/s.
        arrival_speed: f32 = 40.0,
        /// Arrival point when the system has no return gate, metres from the star.
        no_gate_arrival: f32 = 4_000.0,
        /// Jump flash: seconds.
        flash_time: f32 = 0.8,
        /// Jump flash: size, metres.
        flash_size: f32 = 60.0,
    }
}

// DECISION gate-arrival [inferred]: Jumping puts you 380 m inside the destination's return gate, facing in toward the star and moving slowly (tweak: nav). Wingmen and escorts follow; the target is cleared and the route advances.
/// Arrival point: just inside the destination's return gate, facing in.
pub fn arrival(w: &World, from: SysId, to: SysId) -> (Vec3, Quat) {
    let k = crate::tweak::tweaks().nav.clone();
    match w.gate_between(to, from) {
        Some(g) => {
            let inward = (-g.pos).normalize_or(Vec3::Z);
            let pos = g.pos + inward * k.arrival;
            (pos, Quat::from_rotation_arc(Vec3::NEG_Z, inward))
        }
        None => (Vec3::new(k.no_gate_arrival, 0.0, 0.0), Quat::IDENTITY),
    }
}

pub fn jump(w: World, ship: Id, gate: Id) -> World {
    let (Some(s), Some(g)) = (w.ships.get(&ship).cloned(), w.gates.get(&gate).cloned()) else { return w };
    if s.system != g.system {
        return w;
    }
    let (pos, rot) = arrival(&w, g.system, g.to);
    let k = crate::tweak::tweaks().nav.clone();
    let flash = |sys, p| fx(sys, FxKind::Flash, p, Vec3::ZERO, k.flash_time, k.flash_size, glam::Vec3::new(0.6, 0.5, 1.0));
    let is_player = s.is_player();
    let w = w.with_ship(ship, |s| Ship { system: g.to, body: Body { pos, rot, vel: rot * Vec3::NEG_Z * k.arrival_speed, spin: Vec3::ZERO }, ..s });
    let w = events::apply_all(w, vec![flash(g.system, g.pos), flash(g.to, pos)]);
    if !is_player {
        return w;
    }
    let w = super::fleets::follow(w, g.system, g.to, pos, rot);
    let name = w.sys(g.to).name.clone();
    let owner = w.sys(g.to).owner;
    let star = w.sys(g.to).star.class;
    w.with_view(|v| {
        let route: Vec<SysId> = v.route.iter().copied().skip_while(|&r| r == g.to).collect();
        let route = if v.route.first() == Some(&g.to) { route } else { v.route.clone() };
        let autopilot = v.autopilot && !route.is_empty();
        View { route, autopilot, target: None, cam: Camera { pos: pos - rot * Vec3::NEG_Z * 40.0 + Vec3::Y * 8.0, rot, ..v.cam }, ..v }
    })
    .note(format!("Jumped to {} ({}, {}).", name, star, owner.name()), Vec3::new(0.7, 0.8, 1.0))
    .pipe(|w| super::missions::on_enter_system(w, g.to))
}
