//! Hotbar abilities: the gun group, missiles, the mining beam and active
//! modules. Switching one on is `activate`; `tick` keeps them running
//! (targets in range, flux paid) and applies their effects.

use super::combat::hostile;
use super::data::*;
use super::design::Activation;
use super::world::*;
use glam::Vec3;

crate::tweaks! {
    pub struct Tweaks {
        /// How far off the nose hotbar guns track a target, radians.
        track: f32 = 0.6,
        /// Hotbar reach of missiles, metres.
        missile_range: f32 = 4_000.0,
        /// Gun reach, share of how far a shot flies.
        gun_reach: f32 = 0.95,
        /// A targeted ability holds its lock out to this many times its range.
        range_slack: f32 = 1.1,
        /// How far the micro jump drive blinks the ship, metres.
        micro_jump: f32 = 6_000.0,
        /// Hull repairer: hull restored, share of maximum.
        repair_hull: f32 = 0.25,
        /// Hull repairer: each subsystem restored, share.
        repair_subsys: f32 = 0.3,
        /// Remote repairer: hull mended per second.
        remote_repair: f32 = 7.0,
        /// A stasis web's top-speed factor (webs multiply).
        web: f32 = 0.5,
    }
}

const WARN: Vec3 = Vec3::new(1.0, 0.55, 0.4);
const INFO: Vec3 = Vec3::new(0.7, 0.9, 1.0);

// DECISION turret-tracking [deliberate]: Guns switched on from the hotbar fire themselves at the target whenever it's within 0.6 rad (34 degrees) of the nose and in range, leading it (tweak: modules.track). Under the cursor (direct control) they still swivel only the gimbal.
//   why: EVE-style targeted guns let you fight from an orbit or keep-at-range without flying every shot; the cone keeps facing the enemy worthwhile.
//   alt: fully omnidirectional turrets (would make NPCs, who aim with the nose, far weaker).

/// What's on a ship's hotbar, in order: guns, missiles, mining beam, then
/// the active modules as fitted.
pub fn hotbar(s: &Ship) -> Vec<Ability> {
    let mut v = vec![];
    if s.mounts.iter().any(|m| !m.stats().guided()) {
        v.push(Ability::Guns);
    }
    if s.mounts.iter().any(|m| m.stats().guided()) {
        v.push(Ability::Missiles);
    }
    v.push(Ability::Mining);
    v.extend(s.modules.iter().enumerate().filter(|(_, m)| m.activation() != Activation::Passive).map(|(i, _)| Ability::Module(i as u8)));
    v
}

/// Reach of the ship's direct-fire guns.
pub fn gun_range(s: &Ship) -> f32 {
    let reach = crate::tweak::tweaks().modules.gun_reach;
    s.mounts.iter().map(|m| m.stats()).filter(|w| !w.guided()).map(|w| w.speed * w.ttl * reach).fold(0.0, f32::max)
}

pub fn module_of(s: &Ship, a: Ability) -> Option<ModuleKind> {
    match a {
        Ability::Module(i) => s.modules.get(i as usize).copied(),
        _ => None,
    }
}

pub fn activation(s: &Ship, a: Ability) -> Activation {
    match a {
        Ability::Guns => Activation::Targeted { range: gun_range(s), flux: 0.0 },
        Ability::Missiles => Activation::Targeted { range: crate::tweak::tweaks().modules.missile_range, flux: 0.0 },
        Ability::Mining => Activation::Targeted { range: crate::tweak::tweaks().combat.mine_range, flux: 0.0 },
        Ability::Module(_) => module_of(s, a).map_or(Activation::Passive, |m| m.activation()),
    }
}

pub fn label(s: &Ship, a: Ability) -> &'static str {
    match a {
        Ability::Guns => "GUNS",
        Ability::Missiles => "MISSILES",
        Ability::Mining => "MINING",
        Ability::Module(_) => module_of(s, a).map_or("?", |m| m.short()),
    }
}

pub fn is_on(s: &Ship, a: Ability) -> bool {
    s.active.iter().any(|(x, _)| *x == a)
}

pub fn target_of(s: &Ship, a: Ability) -> Option<Target> {
    s.active.iter().find(|(x, _)| *x == a).and_then(|(_, t)| *t)
}

pub fn cooldown(s: &Ship, a: Ability) -> f32 {
    s.cooldowns.iter().find(|(x, _)| *x == a).map_or(0.0, |c| c.1)
}

/// The ship this target names, if any.
fn ship_target(t: Target) -> Option<Id> {
    match t {
        Target::Ship(id) => Some(id),
        _ => None,
    }
}

/// Does ability `a` take `t` as its target?
fn accepts(w: &World, s: &Ship, a: Ability, t: Target) -> bool {
    match (a, t) {
        (Ability::Mining, Target::Asteroid(_)) => true,
        (Ability::Mining, _) => false,
        (_, Target::Ship(id)) if id == s.id => false,
        (_, Target::Ship(id)) => match module_of(s, a) {
            Some(ModuleKind::RemoteRepairer) => w.ships.get(&id).is_some_and(|o| !hostile(w, s, o)),
            _ => true,
        },
        _ => false,
    }
}

/// Distance from the ship to the target's surface, if it's in the same system.
pub fn reach(w: &World, s: &Ship, t: Target) -> Option<f32> {
    if w.target_system(t)? != s.system {
        return None;
    }
    let p = w.target_pos(t)?;
    Some((p.distance(s.body.pos) - w.target_radius(t)).max(0.0))
}

fn say(w: World, s: &Ship, text: String, c: Vec3) -> World {
    if s.is_player() { w.note(text, c) } else { w }
}

/// Press ability `a` on ship `id`, with `t` the pilot's current target:
/// flip a toggle, lock a targeted ability on (or off), or fire a one-off.
pub fn activate(w: World, id: Id, a: Ability, t: Option<Target>) -> World {
    let Some(s) = w.ships.get(&id).cloned() else { return w };
    let name = label(&s, a);
    let set = |w: World, active: Vec<(Ability, Option<Target>)>| w.with_ship(id, |sh| Ship { active, ..sh });
    let off: Vec<(Ability, Option<Target>)> = s.active.iter().filter(|(x, _)| *x != a).copied().collect();
    match activation(&s, a) {
        Activation::Passive => w,
        Activation::Toggle { .. } => {
            if is_on(&s, a) {
                set(w, off)
            } else {
                let on = off.into_iter().chain([(a, None)]).collect();
                set(w, on)
            }
        }
        Activation::Targeted { range, .. } => {
            // Pressing again on the same target switches it off; on a new
            // target it moves over.
            if is_on(&s, a) && (t.is_none() || target_of(&s, a) == t) {
                return set(w, off);
            }
            let Some(t) = t else { return say(w, &s, format!("{name}: select a target first."), WARN) };
            if !accepts(&w, &s, a, t) {
                let what = w.target_name(t);
                return say(w, &s, format!("{name}: can't use that on {what}."), WARN);
            }
            match reach(&w, &s, t) {
                Some(d) if d <= range => {
                    let on = off.into_iter().chain([(a, Some(t))]).collect();
                    set(w, on)
                }
                Some(d) => say(w, &s, format!("{name}: out of range ({} / {}).", fmt_km(d), fmt_km(range)), WARN),
                None => say(w, &s, format!("{name}: target not here."), WARN),
            }
        }
        Activation::Pulse { cooldown: cd, flux } => {
            let left = cooldown(&s, a);
            if left > 0.0 {
                return say(w, &s, format!("{name}: ready in {:.0} s.", left.ceil()), WARN);
            }
            let st = s.stats();
            if s.flux + flux > st.flux_cap || s.overload > 0.0 {
                return say(w, &s, format!("{name}: not enough flux."), WARN);
            }
            let tw = crate::tweak::tweaks();
            let k = &tw.modules;
            let fired = match module_of(&s, a) {
                // DECISION micro-jump [deliberate]: The micro jump drive blinks the ship 6 km along its nose (tweak: modules.micro_jump), keeping its speed; a warp disruptor stops it.
                //   why: a one-off escape or gap-closer, the EVE MJD without the spool-up.
                Some(ModuleKind::MicroJumpDrive) if s.pinned => return say(w, &s, "Micro jump disrupted!".into(), WARN),
                Some(ModuleKind::MicroJumpDrive) => {
                    let to = s.body.pos + s.body.forward() * k.micro_jump;
                    let w = super::events::apply(w, super::events::fx(s.system, FxKind::Flash, s.body.pos, Vec3::ZERO, 0.6, st.radius * 4.0, Vec3::new(0.5, 0.8, 1.0)));
                    let w = w.with_ship(id, |sh| Ship { body: Body { pos: to, ..sh.body }, ..sh });
                    super::events::apply(w, super::events::fx(s.system, FxKind::Flash, to, Vec3::ZERO, 0.6, st.radius * 4.0, Vec3::new(0.5, 0.8, 1.0)))
                }
                // DECISION hull-repairer [deliberate]: The hull repairer restores a quarter of the hull and 30% of each subsystem at once, every 30 s (tweaks: modules.repair_hull, modules.repair_subsys, design.activation.hull_repairer_cooldown).
                Some(ModuleKind::HullRepairer) => w.with_ship(id, |sh| Ship { hull: (sh.hull + st.hull * k.repair_hull).min(st.hull), subsys: sh.subsys.map(|x| (x + k.repair_subsys).min(1.0)), ..sh }),
                _ => return w,
            };
            fired.with_ship(id, |sh| Ship { flux: sh.flux + flux, cooldowns: sh.cooldowns.iter().copied().filter(|c| c.0 != a).chain([(a, cd)]).collect(), ..sh })
        }
    }
}

fn fmt_km(d: f32) -> String {
    if d >= 1_000.0 { format!("{:.1} km", d / 1_000.0) } else { format!("{:.0} m", d) }
}

// DECISION npc-modules [deliberate]: NPC pilots work their modules by the player's rules: webs and disruptors go on whoever they're fighting, in range, and the afterburner is lit while the pilot wants to boost (running, chasing, catching up with a leader); it costs flux and drops out when the flux runs out, as the player's does.
//   why: the player asked for NPCs not to get a boost the player doesn't, but to boost with an afterburner when they have one.
/// What an NPC wants switched on: webs and disruptors on what it's
/// fighting, the afterburner while it wants to boost.
fn npc_modules(w: &World, s: &Ship) -> Option<Vec<(Ability, Option<Target>)>> {
    let enemy = s.target.and_then(|id| w.ships.get(&id)).filter(|o| o.system == s.system && hostile(w, s, o));
    let want: Vec<(Ability, Option<Target>)> = s
        .modules
        .iter()
        .enumerate()
        .filter_map(|(i, m)| match (m, m.activation(), enemy) {
            (ModuleKind::StasisWebifier | ModuleKind::WarpDisruptor, Activation::Targeted { range, .. }, Some(o)) if o.body.pos.distance(s.body.pos) < range => Some((Ability::Module(i as u8), Some(Target::Ship(o.id)))),
            (ModuleKind::Afterburner, _, _) if s.controls.boost && s.overload <= 0.0 => Some((Ability::Module(i as u8), None)),
            _ => None,
        })
        .collect();
    (!s.is_player() && want != s.active).then_some(want)
}

/// Keep abilities running: drop those whose target is gone, out of range
/// or that the flux can't pay for; tick cooldowns; apply webs, disruptors
/// and remote repairs.
pub fn tick(w: World, dt: f32) -> World {
    let busy: Vec<Id> = w.ships.values().filter(|s| !s.active.is_empty() || !s.cooldowns.is_empty() || s.webbed != 1.0 || s.pinned || npc_modules(&w, s).is_some()).map(|s| s.id).collect();
    if busy.is_empty() {
        return w;
    }
    let docked = !matches!(w.view.mode, Mode::Flight | Mode::Map);
    let tw = crate::tweak::tweaks();
    let k = &tw.modules;
    // Pass 1: each ship's own upkeep; collect what lands on others.
    let mut webs: Vec<Id> = vec![];
    let mut pins: Vec<Id> = vec![];
    let mut heals: Vec<(Id, f32)> = vec![];
    let mut w = w;
    for id in &busy {
        let Some(s) = w.ships.get(id).cloned() else { continue };
        let s = match npc_modules(&w, &s) {
            Some(active) => Ship { active, ..s },
            None => s,
        };
        let st = s.stats();
        let frozen = docked && s.is_player();
        let mut dropped: Vec<(&'static str, &'static str)> = vec![];
        let mut flux = s.flux;
        let active: Vec<(Ability, Option<Target>)> = s
            .active
            .iter()
            .copied()
            .filter(|&(a, t)| {
                if frozen || s.warp.is_some_and(|wp| matches!(wp.stage, WarpStage::Warp { .. })) {
                    dropped.push((label(&s, a), "off"));
                    return false;
                }
                let (range, cost) = match activation(&s, a) {
                    Activation::Toggle { flux } => (f32::MAX, flux),
                    Activation::Targeted { range, flux } => (range, flux),
                    _ => return false,
                };
                if let Some(t) = t {
                    match reach(&w, &s, t) {
                        Some(d) if d <= range * k.range_slack => {}
                        Some(_) => {
                            dropped.push((label(&s, a), "target out of range"));
                            return false;
                        }
                        None => {
                            dropped.push((label(&s, a), "target lost"));
                            return false;
                        }
                    }
                }
                if s.overload > 0.0 || flux + cost * dt > st.flux_cap {
                    dropped.push((label(&s, a), "out of flux"));
                    return false;
                }
                flux += cost * dt;
                true
            })
            .collect();
        for &(a, t) in &active {
            let Some(t) = t.and_then(ship_target) else { continue };
            match module_of(&s, a) {
                Some(ModuleKind::StasisWebifier) => webs.push(t),
                Some(ModuleKind::WarpDisruptor) => pins.push(t),
                Some(ModuleKind::RemoteRepairer) => heals.push((t, k.remote_repair * dt)),
                _ => {}
            }
        }
        let cooldowns = s.cooldowns.iter().map(|&(a, c)| (a, c - dt)).filter(|c| c.1 > 0.0).collect();
        let me = s.is_player();
        w = w.with_ship(*id, |sh| Ship { active, cooldowns, flux, ..sh });
        if me {
            for (name, why) in dropped.into_iter().filter(|d| d.1 != "off") {
                w = w.note(format!("{name}: {why}."), WARN);
            }
        }
    }
    // Pass 2: effects on their targets. Everything touched last tick is
    // reset first.
    let touched: Vec<Id> = w.ships.values().filter(|s| s.webbed != 1.0 || s.pinned).map(|s| s.id).chain(webs.iter().copied()).chain(pins.iter().copied()).collect();
    // DECISION stasis-web [deliberate]: A stasis web halves its target's top speed; two webs stack to a quarter. Remote repairers mend 7 hull a second (tweaks: modules.web, modules.remote_repair).
    for id in touched {
        let n = webs.iter().filter(|&&x| x == id).count() as i32;
        let pinned = pins.contains(&id);
        let was = w.ships.get(&id).map(|s| (s.pinned, s.warp));
        w = w.with_ship(id, |s| Ship { webbed: k.web.powi(n), pinned, ..s });
        if let Some((false, Some(Warp { stage: WarpStage::Align, .. }))) = was {
            if pinned {
                w = w.with_ship(id, |s| Ship { warp: None, ..s });
                if id == w.player.ship {
                    w = w.note("Warp drive disrupted!", WARN);
                }
            }
        }
    }
    for (id, amount) in heals {
        w = w.with_ship(id, |s| {
            let max = s.stats().hull;
            Ship { hull: (s.hull + amount).min(max), ..s }
        });
    }
    let _ = INFO;
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotbar_lists_active_modules_only() {
        let w = super::super::gen::new_world(3);
        let me = w.player_ship().unwrap();
        let bar = hotbar(me);
        assert!(bar.contains(&Ability::Mining));
        for a in bar {
            assert_ne!(activation(me, a), Activation::Passive);
        }
    }
}
