//! Buying ships and outfitting them. Your old hull is taken in
//! part-exchange (with whatever is bolted to it); fittings resell at half.
//!
//! Yards sell their faction's current designs, and the catalogue turns over
//! as the design bureaus release new generations. Outfitting is EVE-style:
//! a fit must stay within the hull's powergrid and CPU and its high, mid and
//! low slots; bulky fittings eat into the hold.

use super::data::*;
use super::design::{catalog, fit_check, FitReport};
use super::world::*;
use glam::Vec3;

crate::tweaks! {
    pub struct Tweaks {
        /// Trade-in value of your old hull: its price divided by this.
        trade_in_divisor: i32 = 2,
        /// Resale value of weapons and modules: their price divided by this.
        resale_divisor: i32 = 2,
        /// Most hulls a yard offers.
        max_offers: usize = 6,
        /// Most hulls a yard offers per role.
        max_per_role: usize = 3,
    }
}

const BAD: Vec3 = Vec3::new(1.0, 0.5, 0.4);
const GOOD: Vec3 = Vec3::new(0.5, 1.0, 0.6);

// DECISION trade-in [inferred]: Buying a ship trades in your old hull for half its price (tweak: shipyard.trade_in_divisor), along with its stock fittings. Legendary and tuned guns go to your stash instead, crew beyond the new hull's bunks stay behind, and cargo that won't fit is lost.
pub fn trade_in(s: &Ship) -> i64 {
    s.stats().price / crate::tweak::tweaks().shipyard.trade_in_divisor as i64
}

// DECISION yard-stock [inferred]: A yard offers up to six of its faction's current designs for the roles it builds, rotating daily. Each hull needs a minimum standing with the faction to buy. (tweaks: shipyard.max_offers, shipyard.max_per_role)
/// The hulls on offer at a station today (at most six).
pub fn offers(w: &World, station: Id) -> Vec<DesignKey> {
    let Some(st) = w.stations.get(&station) else { return vec![] };
    let roles: Vec<Role> = st.kind.sells_roles().iter().copied().filter(|&r| st.faction.get().builds(r)).collect();
    if roles.is_empty() {
        return vec![];
    }
    let t = crate::tweak::tweaks();
    let Tweaks { max_offers, max_per_role, .. } = t.shipyard;
    let per_role = (max_offers / roles.len()).clamp(1, max_per_role.max(1));
    let pick = (station as u64 + w.day() as u64) as usize;
    roles
        .iter()
        .flat_map(|&r| {
            (0..per_role).map(move |i| {
                let tier = if per_role == 1 { ((pick + r as usize) % 3) as u8 } else { (i as u8).min(2) };
                catalog(st.faction, r, tier, w.generation(), 3)[(pick + i) % 3]
            })
        })
        .take(max_offers)
        .collect()
}

pub fn quote(w: &World, station: Id, key: DesignKey) -> Result<i64, String> {
    let st = w.stations.get(&station).ok_or("no station")?;
    let me = w.player_ship().ok_or("no ship")?;
    let d = Design::of(key);
    if me.design == key {
        return Err("You already fly one.".into());
    }
    if !offers(w, station).contains(&key) {
        return Err("Not sold here.".into());
    }
    if w.player.standing(st.faction) < d.hull.rep_req {
        return Err(format!("Needs {:.0} standing with {}.", d.hull.rep_req, st.faction.short()));
    }
    Ok(d.hull.price - trade_in(me))
}

pub fn buy(w: World, station: Id, key: DesignKey) -> World {
    match quote(&w, station, key) {
        Err(e) => w.note(e, BAD),
        Ok(cost) if cost > w.player.credits => w.note("Insufficient credits.", BAD),
        Ok(cost) => {
            let d = Design::of(key);
            let pid = w.player.ship;
            // Legendary and tuned guns are worth keeping: they go to the stash.
            let keep: Vec<Loot> = w.player_ship().map(|s| s.mounts.iter().filter(|m| m.legend.is_some() || m.tune.is_some()).map(|m| m.loot()).collect()).unwrap_or_default();
            let w = w.with_player(|p| {
                let mut stash = p.stash.clone();
                stash.extend(keep);
                Player { stash, ..p }
            });
            let w = w.with_ship(pid, |s| {
                let fresh = super::gen::new_ship(s.id, &s.name, key, s.system, s.body, Brain::Player);
                // Cargo that no longer fits is left on the dock (sold at a pittance).
                let mut room = fresh.stats().cargo;
                let cargo = s
                    .cargo
                    .iter()
                    .filter_map(|(&c, &n)| {
                        let keep = n.min(room);
                        room -= keep;
                        (keep > 0).then_some((c, keep))
                    })
                    .collect();
                // Yard-fresh hulls fly the buyer's colours.
                Ship { cargo, faction: s.faction, credits: s.credits, ..fresh }
            });
            let bunks = d.hull.crew as usize;
            let crew: Vec<CrewMember> = w.player.crew.iter().take(bunks).cloned().collect();
            let left = w.player.crew.len() - crew.len();
            let w = w.credit(-cost).with_player(|p| Player { crew, ..p });
            let w = if left > 0 { w.note(format!("{} crew had no bunk and stayed behind.", left), Vec3::new(1.0, 0.7, 0.4)) } else { w };
            w.note(format!("Took delivery of a {}. {}", d.title(), d.blurb), GOOD)
        }
    }
}

// DECISION half-price-resale [inferred]: Weapons and modules resell for half price. (tweak: shipyard.resale_divisor)
/// Half price back for anything you unbolt.
pub fn resale(k: WeaponKind) -> i64 {
    k.stats().price / crate::tweak::tweaks().shipyard.resale_divisor as i64
}

pub fn module_resale(k: ModuleKind) -> i64 {
    k.stats().price / crate::tweak::tweaks().shipyard.resale_divisor as i64
}

/// The player's fit as it stands.
pub fn report(s: &Ship) -> FitReport {
    let guns: Vec<WeaponKind> = s.mounts.iter().map(|m| m.kind).collect();
    let mods: Vec<ModuleKind> = s.modules.iter().copied().collect();
    fit_check(&s.spec().hull, &guns, &mods)
}

fn why_not(r: &FitReport) -> String {
    if r.power > r.power_max {
        format!("Not enough powergrid ({:.0}/{:.0} MW).", r.power, r.power_max)
    } else if r.cpu > r.cpu_max {
        format!("Not enough CPU ({:.0}/{:.0} tf).", r.cpu, r.cpu_max)
    } else {
        "No free slot.".into()
    }
}

/// Install `kind` in mount `slot` (appending if the slot is new), selling
/// whatever was there.
pub fn fit(w: World, station: Id, slot: usize, kind: WeaponKind) -> World {
    let Some(st) = w.stations.get(&station) else { return w };
    let Some(me) = w.player_ship().cloned() else { return w };
    if !st.kind.sells_weapons().contains(&kind) {
        return w.note("Not stocked here.", BAD);
    }
    if slot >= me.stats().slots as usize {
        return w.note("No such mount.", BAD);
    }
    let refund = me.mounts.get(slot).map_or(0, |m| resale(m.kind));
    let cost = kind.stats().price - refund;
    if cost > w.player.credits {
        return w.note("Insufficient credits.", BAD);
    }
    let mut ms = me.mounts.clone();
    let m = Mount::new(kind);
    if slot < ms.len() {
        ms[slot] = m;
    } else {
        ms.push(m);
    }
    let next = Ship { mounts: ms, ..me.clone() };
    let r = report(&next);
    if !r.ok() {
        return w.note(why_not(&r), BAD);
    }
    w.credit(-cost).with_ship(me.id, |_| next.refit()).note(format!("Fitted {} to mount {}.", kind.stats().name, slot + 1), GOOD)
}

/// Unbolt and sell the weapon in `slot`.
pub fn strip(w: World, slot: usize) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let Some(m) = me.mounts.get(slot).copied() else { return w };
    let mut ms = me.mounts.clone();
    ms.remove(slot);
    w.credit(resale(m.kind)).with_ship(me.id, |s| Ship { mounts: ms, ..s }.refit()).note(format!("Sold {} for {} cr.", m.kind.stats().name, resale(m.kind)), Vec3::new(0.7, 0.9, 1.0))
}

/// Buy and fit a utility module into a free mid or low slot.
pub fn fit_module(w: World, station: Id, kind: ModuleKind) -> World {
    let Some(st) = w.stations.get(&station) else { return w };
    let Some(me) = w.player_ship().cloned() else { return w };
    if !st.kind.sells_modules().contains(&kind) {
        return w.note("Not stocked here.", BAD);
    }
    let price = kind.stats().price;
    if price > w.player.credits {
        return w.note("Insufficient credits.", BAD);
    }
    let mut mods = me.modules.clone();
    mods.push(kind);
    let next = Ship { modules: mods, ..me.clone() };
    let r = report(&next);
    if !r.ok() {
        return w.note(why_not(&r), BAD);
    }
    let next = next.refit();
    // DECISION fittings-vs-cargo [inferred]: You can't fit or remove a module if the change would leave your cargo with nowhere to go; sell some first.
    // Fittings that eat the hold can leave cargo with nowhere to go.
    if crate::sim::world::cargo_total(&next.cargo) > next.stats().cargo {
        return w.note("That would crowd out your cargo. Sell some first.", BAD);
    }
    w.credit(-price).with_ship(me.id, |_| next).note(format!("Fitted {}.", kind.stats().name), GOOD)
}

/// Unbolt and sell module `i`.
pub fn strip_module(w: World, i: usize) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let Some(k) = me.modules.get(i).copied() else { return w };
    let mut mods = me.modules.clone();
    mods.remove(i);
    let next = Ship { modules: mods, ..me.clone() }.refit();
    if crate::sim::world::cargo_total(&next.cargo) > next.stats().cargo {
        return w.note("Your hold would overflow without it. Sell some cargo first.", BAD);
    }
    w.credit(module_resale(k)).with_ship(me.id, |_| next).note(format!("Sold {} for {} cr.", k.stats().name, module_resale(k)), Vec3::new(0.7, 0.9, 1.0))
}
