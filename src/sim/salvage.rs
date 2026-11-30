//! Salvage: wrecks spill cargo pods; fly close and the tractor scoops them.

use crate::fp::MapExt;
use super::data::*;
use super::economy::add_cargo;
use super::world::*;
use crate::fp::filter_vals;
use glam::Vec3;

crate::tweaks! {
    pub struct Tweaks {}
}

// DECISION scoop-pods [inferred]: Pods are scooped automatically when you fly within 70 m (plus your radius), taking what fits in the hold. Pods last 4 minutes, or 16 if they hold loot.
pub const SCOOP_RANGE: f32 = 70.0;
pub const POD_LIFETIME: f32 = 240.0;

/// Components a hull of radius `r` breaks down into.
pub fn scrap_from(g: &mut crate::rng::Gen, r: f32, rich: f32) -> Parts {
    let mut p = Parts::new();
    let exotic = g.chance(0.12 * rich);
    let mut add = |k: Scrap, n: f32| {
        let n = (n * g.range(0.5, 1.5)).round() as u32;
        if n > 0 {
            *p.entry(k).or_insert(0) += n;
        }
    };
    add(Scrap::Steel, r * 0.35 * rich);
    add(Scrap::Circuits, r * 0.12 * rich);
    add(Scrap::Polymer, r * 0.1 * rich);
    add(Scrap::Optics, r * 0.06 * rich);
    add(Scrap::Plasma, r * 0.06 * rich);
    add(Scrap::Exotics, if exotic { 1.0 } else { 0.0 });
    p
}

// DECISION wreck-loot [inferred]: A destroyed ship drops a pod holding 20-60% of its cargo, some salvaged alloy, electronics or munitions, components by hull size, up to 8% of its credits and, from a legendary, its legendary weapon (half the time already tuned). Legendaries drop three times the components.
/// What a destroyed ship leaves behind: some of its hold, components, and
/// — from a legendary — its weapon.
pub fn wreck(w: World, s: &Ship) -> World {
    let (pod, w) = w.roll(|g| {
        let mut cargo: Cargo = s.cargo.iter().filter_map(|(&c, &n)| {
            let k = (n as f32 * g.range(0.2, 0.6)) as u32;
            (k > 0).then_some((c, k))
        }).collect();
        let parts = (s.stats().radius * g.range(0.05, 0.2)) as i64;
        cargo = add_cargo(cargo, *g.pick(&[Commodity::Alloy, Commodity::Electronics, Commodity::Munitions]), parts);
        let scrap = scrap_from(g, s.stats().radius, if s.legend.is_some() { 3.0 } else { 1.0 });
        let items: Vec<Loot> = match s.legend {
            Some(l) => {
                let kind = s.mounts.iter().map(|m| m.kind).find(|k| k.stats().legend).unwrap_or(WeaponKind::legendaries()[0]);
                vec![Loot::Weapon { kind, legend: Some(l.fx), tune: if g.chance(0.5) { Some(*g.pick(&Tune::ALL)) } else { None } }]
            }
            None => Vec::new(),
        };
        (cargo, (s.credits as f32 * g.range(0.0, 0.08)) as i64, g.unit_vec3() * 6.0, scrap, items)
    });
    let (cargo, credits, drift, scrap, items) = pod;
    let (id, w) = w.fresh_id();
    let pod = Pod { id, system: s.system, pos: s.body.pos, vel: s.body.vel * 0.3 + drift, cargo, credits, ttl: POD_LIFETIME * if items.is_empty() { 1.0 } else { 4.0 }, scrap, items };
    World { pods: w.pods.update(id, pod), ..w }
}

/// Pods drift and expire; the player's tractor scoops what fits.
pub fn salvage(w: World, dt: f32) -> World {
    let pods = filter_vals(w.pods, |_, p| p.ttl > dt);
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
    if taken.is_empty() && pod.credits == 0 && pod.scrap.is_empty() && pod.items.is_empty() {
        return w;
    }
    let cargo = taken.iter().fold(me.cargo.clone(), |c, (&k, &n)| add_cargo(c, k, n as i64));
    let mut what: Vec<String> = taken.iter().map(|(c, n)| format!("{} {}", n, c.name())).collect();
    let scrap_n: u32 = pod.scrap.values().sum();
    let (w, scrap_n) = gain_scrap(w, &pod.scrap, scrap_n);
    if scrap_n > 0 {
        what.push(format!("{} components", scrap_n));
    }
    what.extend(pod.items.iter().map(|i| i.name().to_uppercase()));
    let pods = if left.is_empty() { w.pods.without(&pod.id) } else { w.pods.update(pod.id, Pod { cargo: left, credits: 0, scrap: Parts::new(), items: Vec::new(), ..pod.clone() }) };
    let msg = if pod.credits > 0 { format!("Salvaged {} and {} cr.", what.join(", "), pod.credits) } else { format!("Salvaged {}.", what.join(", ")) };
    let legendary = !pod.items.is_empty();
    let items = pod.items.clone();
    let w = World { pods, ..w }.with_ship(me.id, |s| Ship { cargo, ..s }).credit(pod.credits).with_player(|p| {
        let mut stash = p.stash.clone();
        stash.extend(items);
        Player { stash, ..p }
    });
    let w = w.note(msg, if legendary { Vec3::new(1.0, 0.8, 0.3) } else { Vec3::new(1.0, 0.85, 0.45) });
    if scrap_n > 0 { super::fleets::affinity(w, "salvage") } else { w }
}

// DECISION scavenger-bonus [inferred]: With a Scavenger wingman at full affinity, every component pickup is 50% bigger.
/// Add components to the player's lockers (Scavengers find more).
pub fn gain_scrap(w: World, scrap: &Parts, n: u32) -> (World, u32) {
    let k = if w.player.perk(Persona::Scavenger) { 1.5 } else { 1.0 };
    let total = (n as f32 * k).round() as u32;
    let w = w.with_player(|p| Player { scrap: scrap.iter().fold(p.scrap.clone(), |acc, (&s, &c)| acc.upsert(s, |v| v.unwrap_or(0) + (c as f32 * k).round() as u32)), ..p });
    (w, total)
}
