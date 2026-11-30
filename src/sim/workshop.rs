//! The workshop: salvage becomes upgrades, Fallout-style. Components from
//! wrecks, hulks and caches build weapon tunes; looted weapons wait in the
//! stash until you bolt them on or break them down.

use crate::fp::MapExt;
use super::shipyard::report;
use super::world::*;
use glam::Vec3;

crate::tweaks! {
    /// What breaking down a weapon yields.
    pub struct BreakdownTweaks {
        /// Steel from any weapon.
        steel: u32 = 4,
        /// Circuits from any weapon.
        circuits: u32 = 2,
        /// Extra exotics from a legendary.
        legend_exotics: u32 = 2,
        /// Extra plasma from a legendary.
        legend_plasma: u32 = 2,
        /// Extra optics from a tuned weapon.
        tune_optics: u32 = 1,
    }
}

crate::tweaks! {
    /// Facility repairs and turret batteries.
    pub struct FacilityTweaks {
        /// Credits to repair a wrecked facility (less when partly damaged).
        repair_cost: f32 = 3_000.0,
        /// Steel per repair.
        repair_steel: u32 = 6,
        /// Polymer per repair.
        repair_polymer: u32 = 2,
        /// Credits per turret battery.
        turret_cost: i32 = 2_000,
        /// Steel per turret battery.
        turret_steel: u32 = 8,
        /// Circuits per turret battery.
        turret_circuits: u32 = 4,
        /// Optics per turret battery.
        turret_optics: u32 = 2,
        /// Most turret batteries on one facility.
        max_turrets: u8 = 3,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        breakdown: BreakdownTweaks,
        facility: FacilityTweaks,
    }
}

const BAD: Vec3 = Vec3::new(1.0, 0.5, 0.4);
const GOOD: Vec3 = Vec3::new(0.5, 1.0, 0.6);

pub fn can_afford(p: &Player, recipe: &[(Scrap, u32)]) -> bool {
    recipe.iter().all(|&(s, n)| p.scrap_of(s) >= n)
}

fn spend(p: Player, recipe: &[(Scrap, u32)]) -> Player {
    let scrap = recipe.iter().fold(p.scrap.clone(), |acc, &(s, n)| acc.upsert(s, |v| v.unwrap_or(0).saturating_sub(n)));
    Player { scrap, ..p }
}

// DECISION crafting-replaces [inferred]: Crafting a tune onto a weapon replaces any tune it had; the old one is lost.
/// Build `tune` onto the weapon in mount `slot` (replacing any other).
pub fn craft(w: World, slot: usize, tune: Tune) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let Some(m) = me.mounts.get(slot).copied() else { return w.note("No weapon in that mount.", BAD) };
    if m.tune == Some(tune) {
        return w;
    }
    if !can_afford(&w.player, tune.recipe()) {
        return w.note("Not enough components.", BAD);
    }
    let mut mounts = me.mounts.clone();
    mounts[slot] = Mount { tune: Some(tune), ..m };
    w.with_player(|p| spend(p, tune.recipe())).with_ship(me.id, |s| Ship { mounts, ..s }).note(format!("Fitted a {} to your {}.", tune.name(), m.kind.stats().name), GOOD)
}

// DECISION stash-swaps [inferred]: Looted weapons wait in a weightless stash. Bolting one on swaps the old gun into the stash, as long as the fit still has power and CPU for it.
/// Swap stash item `i` into mount `slot`; whatever was there goes to the stash.
pub fn equip(w: World, i: usize, slot: usize) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let Some(Loot::Weapon { kind, legend, tune }) = w.player.stash.get(i).copied() else { return w };
    if slot >= me.stats().slots as usize {
        return w.note("No such mount.", BAD);
    }
    let mut mounts = me.mounts.clone();
    let old = mounts.get(slot).copied();
    let m = Mount { kind, cooldown: 0.0, legend, tune };
    if slot < mounts.len() {
        mounts[slot] = m;
    } else {
        mounts.push(m);
    }
    let next = Ship { mounts, ..me.clone() };
    if !report(&next).ok() {
        return w.note("That won't fit: not enough powergrid or CPU.", BAD);
    }
    let mut stash = w.player.stash.clone();
    stash.remove(i);
    if let Some(o) = old {
        stash.push(o.loot());
    }
    let name = w.player.stash[i].name();
    w.with_player(|p| Player { stash, ..p }).with_ship(me.id, |_| next.refit()).note(format!("Bolted the {} onto mount {}.", name, slot + 1), GOOD)
}

// DECISION breakdown-yield [default]: Breaking down a weapon yields 4 steel and 2 circuits, plus exotics and plasma for a legendary and optics for a tuned one. (tweaks: workshop.breakdown)
/// What an item breaks down into.
pub fn breakdown(l: &Loot) -> Vec<(Scrap, u32)> {
    match l {
        Loot::Weapon { legend, tune, .. } => {
            let BreakdownTweaks { steel, circuits, legend_exotics, legend_plasma, tune_optics } = crate::tweak::tweaks().workshop.breakdown;
            let mut v = vec![(Scrap::Steel, steel), (Scrap::Circuits, circuits)];
            if legend.is_some() {
                v.push((Scrap::Exotics, legend_exotics));
                v.push((Scrap::Plasma, legend_plasma));
            }
            if tune.is_some() {
                v.push((Scrap::Optics, tune_optics));
            }
            v
        }
    }
}

pub fn scrap_item(w: World, i: usize) -> World {
    let Some(item) = w.player.stash.get(i).copied() else { return w };
    let parts = breakdown(&item);
    let mut stash = w.player.stash.clone();
    stash.remove(i);
    let scrap = parts.iter().fold(w.player.scrap.clone(), |acc, &(s, n)| acc.upsert(s, |v| v.unwrap_or(0) + n));
    let what = parts.iter().map(|(s, n)| format!("{} {}", n, s.name())).collect::<Vec<_>>().join(", ");
    w.with_player(|p| Player { stash, scrap, ..p }).note(format!("Broke down the {}: {}.", item.name(), what), Vec3::new(0.9, 0.85, 0.6))
}

/// Unbolt mount `slot` into the stash (keeps legendaries and tunes).
pub fn unmount(w: World, slot: usize) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let Some(m) = me.mounts.get(slot).copied() else { return w };
    let mut mounts = me.mounts.clone();
    mounts.remove(slot);
    w.with_player(|p| {
        let mut stash = p.stash.clone();
        stash.push(m.loot());
        Player { stash, ..p }
    })
    .with_ship(me.id, |s| Ship { mounts, ..s }.refit())
    .note(format!("Stowed the {} in your stash.", m.loot().name()), Vec3::new(0.7, 0.9, 1.0))
}

/// Facility repairs and fortifications, paid in components and credits.
// DECISION facility-upkeep-costs [default]: Repairing a facility costs up to 3,000 cr by damage plus 6 steel and 2 polymer; each turret battery costs 2,000 cr, 8 steel, 4 circuits and 2 optics. (tweaks: workshop.facility)
/// Components for a turret battery.
pub fn fortify_recipe() -> Vec<(Scrap, u32)> {
    let FacilityTweaks { turret_steel, turret_circuits, turret_optics, .. } = crate::tweak::tweaks().workshop.facility;
    vec![(Scrap::Steel, turret_steel), (Scrap::Circuits, turret_circuits), (Scrap::Optics, turret_optics)]
}

pub fn repair_facility(w: World, id: Id) -> World {
    let Some(f) = w.facilities.get(&id).cloned() else { return w };
    if f.health >= 1.0 {
        return w;
    }
    let FacilityTweaks { repair_cost, repair_steel, repair_polymer, .. } = crate::tweak::tweaks().workshop.facility;
    let recipe = [(Scrap::Steel, repair_steel), (Scrap::Polymer, repair_polymer)];
    let cost = ((1.0 - f.health) * repair_cost) as i64;
    if !can_afford(&w.player, &recipe) || w.player.credits < cost {
        return w.note(format!("Repairs need {} cr, {} steel and {} polymer.", cost, repair_steel, repair_polymer), BAD);
    }
    World { facilities: w.facilities.update(id, Facility { health: 1.0, ..f.clone() }), ..w }.credit(-cost).with_player(|p| spend(p, &recipe)).note(format!("Your {} is back in working order.", f.kind.name()), GOOD)
}

pub fn fortify(w: World, id: Id) -> World {
    let Some(f) = w.facilities.get(&id).cloned() else { return w };
    let FacilityTweaks { turret_cost, turret_steel, turret_circuits, turret_optics, max_turrets, .. } = crate::tweak::tweaks().workshop.facility;
    let recipe = fortify_recipe();
    if f.defense >= max_turrets {
        return w.note("Fully fortified.", BAD);
    }
    if !can_afford(&w.player, &recipe) || w.player.credits < turret_cost as i64 {
        return w.note(format!("Turrets need {} cr, {} steel, {} circuits, {} optics.", turret_cost, turret_steel, turret_circuits, turret_optics), BAD);
    }
    World { facilities: w.facilities.update(id, Facility { defense: f.defense + 1, ..f.clone() }), ..w }.credit(-(turret_cost as i64)).with_player(|p| spend(p, &recipe)).note(format!("Turret battery {} installed on your {}.", f.defense + 1, f.kind.name()), GOOD)
}
