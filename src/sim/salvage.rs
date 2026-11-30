//! Salvage: wrecks spill cargo pods; fly close and the tractor scoops them.

use crate::fp::MapExt;
use super::data::*;
use super::economy::add_cargo;
use super::world::*;
use crate::fp::filter_vals;
use glam::Vec3;

crate::tweaks! {
    /// Components a broken hull yields, per metre of hull radius.
    pub struct ScrapTweaks {
        /// Chance of one exotic component (scaled by richness).
        exotic_chance: f32 = 0.12,
        /// Smallest random multiplier on each component count.
        jitter_min: f32 = 0.5,
        /// Largest random multiplier on each component count.
        jitter_max: f32 = 1.5,
        /// Steel per metre of hull radius.
        steel: f32 = 0.35,
        /// Circuits per metre of hull radius.
        circuits: f32 = 0.12,
        /// Polymer per metre of hull radius.
        polymer: f32 = 0.1,
        /// Optics per metre of hull radius.
        optics: f32 = 0.06,
        /// Plasma per metre of hull radius.
        plasma: f32 = 0.06,
    }
}

crate::tweaks! {
    /// What a destroyed ship's pod holds.
    pub struct WreckTweaks {
        /// Least share of each cargo stack that survives, 0-1.
        cargo_min: f32 = 0.2,
        /// Most share of each cargo stack that survives, 0-1.
        cargo_max: f32 = 0.6,
        /// Least salvaged goods per metre of hull radius.
        parts_min: f32 = 0.05,
        /// Most salvaged goods per metre of hull radius.
        parts_max: f32 = 0.2,
        /// Most share of the ship's credits dropped, 0-1.
        credits_max: f32 = 0.08,
        /// Component multiplier for a legendary wreck.
        legendary_scrap: f32 = 3.0,
        /// Chance a dropped legendary weapon is already tuned, 0-1.
        tuned_chance: f32 = 0.5,
        /// Random drift speed of a pod, m/s.
        drift_speed: f32 = 6.0,
        /// Share of the wreck's velocity a pod keeps, 0-1.
        inherit_velocity: f32 = 0.3,
    }
}

// DECISION scoop-pods [inferred]: Pods are scooped automatically when you fly within 70 m (plus your radius), taking what fits in the hold. Pods last 4 minutes, or 16 if they hold loot. (tweaks: salvage.scoop_range, salvage.pod_lifetime, salvage.loot_lifetime)
crate::tweaks! {
    pub struct Tweaks {
        /// Tractor reach beyond your hull radius, m.
        scoop_range: f32 = 70.0,
        /// How long a pod drifts before it is gone, s.
        pod_lifetime: f32 = 240.0,
        /// Lifetime multiplier for pods holding loot.
        loot_lifetime: f32 = 4.0,
        /// Component pickup multiplier with a Scavenger wingman.
        scavenger_bonus: f32 = 1.5,
        scrap: ScrapTweaks,
        wreck: WreckTweaks,
    }
}

/// Components a hull of radius `r` breaks down into.
pub fn scrap_from(g: &mut crate::rng::Gen, r: f32, rich: f32) -> Parts {
    let t = crate::tweak::tweaks();
    let ScrapTweaks { exotic_chance, jitter_min, jitter_max, steel, circuits, polymer, optics, plasma } = t.salvage.scrap;
    let mut p = Parts::new();
    let exotic = g.chance(exotic_chance * rich);
    let mut add = |k: Scrap, n: f32| {
        let n = (n * g.range(jitter_min, jitter_max)).round() as u32;
        if n > 0 {
            *p.entry(k).or_insert(0) += n;
        }
    };
    add(Scrap::Steel, r * steel * rich);
    add(Scrap::Circuits, r * circuits * rich);
    add(Scrap::Polymer, r * polymer * rich);
    add(Scrap::Optics, r * optics * rich);
    add(Scrap::Plasma, r * plasma * rich);
    add(Scrap::Exotics, if exotic { 1.0 } else { 0.0 });
    p
}

// DECISION wreck-loot [inferred]: A destroyed ship drops a pod holding 20-60% of its cargo, some salvaged alloy, electronics or munitions, components by hull size, up to 8% of its credits and, from a legendary, its legendary weapon (half the time already tuned). Legendaries drop three times the components. (tweaks: salvage.wreck)
/// What a destroyed ship leaves behind: some of its hold, components, and
/// — from a legendary — its weapon.
pub fn wreck(w: World, s: &Ship) -> World {
    let t = crate::tweak::tweaks();
    let WreckTweaks { cargo_min, cargo_max, parts_min, parts_max, credits_max, legendary_scrap, tuned_chance, drift_speed, inherit_velocity } = t.salvage.wreck;
    let (pod, w) = w.roll(|g| {
        let mut cargo: Cargo = s.cargo.iter().filter_map(|(&c, &n)| {
            let k = (n as f32 * g.range(cargo_min, cargo_max)) as u32;
            (k > 0).then_some((c, k))
        }).collect();
        let parts = (s.stats().radius * g.range(parts_min, parts_max)) as i64;
        cargo = add_cargo(cargo, *g.pick(&[Commodity::Alloy, Commodity::Electronics, Commodity::Munitions]), parts);
        let scrap = scrap_from(g, s.stats().radius, if s.legend.is_some() { legendary_scrap } else { 1.0 });
        let items: Vec<Loot> = match s.legend {
            Some(l) => {
                let kind = s.mounts.iter().map(|m| m.kind).find(|k| k.stats().legend).unwrap_or(WeaponKind::legendaries()[0]);
                vec![Loot::Weapon { kind, legend: Some(l.fx), tune: if g.chance(tuned_chance) { Some(*g.pick(&Tune::ALL)) } else { None } }]
            }
            None => Vec::new(),
        };
        (cargo, (s.credits as f32 * g.range(0.0, credits_max)) as i64, g.unit_vec3() * drift_speed, scrap, items)
    });
    let (cargo, credits, drift, scrap, items) = pod;
    let (id, w) = w.fresh_id();
    let pod = Pod { id, system: s.system, pos: s.body.pos, vel: s.body.vel * inherit_velocity + drift, cargo, credits, ttl: t.salvage.pod_lifetime * if items.is_empty() { 1.0 } else { t.salvage.loot_lifetime }, scrap, items };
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
    let reach = crate::tweak::tweaks().salvage.scoop_range + me.stats().radius;
    let near: Vec<Pod> = w.pods.values().filter(|p| p.system == me.system && p.pos.distance(me.body.pos) < reach).cloned().collect();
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

// DECISION scavenger-bonus [inferred]: With a Scavenger wingman at full affinity, every component pickup is 50% bigger. (tweak: salvage.scavenger_bonus)
/// Add components to the player's lockers (Scavengers find more).
pub fn gain_scrap(w: World, scrap: &Parts, n: u32) -> (World, u32) {
    let k = if w.player.perk(Persona::Scavenger) { crate::tweak::tweaks().salvage.scavenger_bonus } else { 1.0 };
    let total = (n as f32 * k).round() as u32;
    let w = w.with_player(|p| Player { scrap: scrap.iter().fold(p.scrap.clone(), |acc, (&s, &c)| acc.upsert(s, |v| v.unwrap_or(0) + (c as f32 * k).round() as u32)), ..p });
    (w, total)
}
