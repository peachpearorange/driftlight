//! Events: the only way systems that "decide" change the world.
//!
//! A decision phase reads `&World` and returns `Vec<Event>`; `apply` folds
//! them in. Deciding never mutates, applying never decides — which makes
//! every rule easy to test and reorder.

use super::data::*;
use super::world::*;
use crate::fp::Pipe;
use glam::Vec3;

// DECISION decide-then-apply [deliberate]: Systems that make decisions read the world and return a list of events, which are then folded in. Deciding never changes the world and applying never decides.
//   why: rules are easy to test and reorder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Victim {
    Ship(Id),
    Creature(Id),
    Asteroid(Id),
    Facility(Id),
}

#[derive(Clone, Debug)]
pub enum Event {
    Damage { victim: Victim, amount: f32, dtype: DamageType, by: Id, at: Vec3 },
    Fx(Fx),
    Trade { ship: Id, station: Id, item: Commodity, qty: i64 },
    Jump { ship: Id, gate: Id },
    Note(String, Vec3),
    /// Patch a ship's hull (vampiric hits).
    Heal { ship: Id, amount: f32 },
}

pub fn apply_all(w: World, events: Vec<Event>) -> World {
    w.fold_in(events, apply)
}

pub fn apply(w: World, e: Event) -> World {
    match e {
        Event::Damage { victim, amount, dtype, by, at } => super::combat::damage(w, victim, amount, dtype, by, at),
        Event::Fx(fx) => {
            let mut v = w.fx.clone();
            // DECISION fx-cap [default]: At most 1,500 visual effects exist at once; new ones beyond that are dropped.
            if v.len() < 1500 {
                v.push_back(fx);
            }
            World { fx: v, ..w }
        }
        Event::Trade { ship, station, item, qty } => super::economy::trade(w.clone(), ship, station, item, qty).unwrap_or(w),
        Event::Jump { ship, gate } => super::nav::jump(w, ship, gate),
        Event::Note(text, color) => w.note(text, color),
        Event::Heal { ship, amount } => w.with_ship(ship, |s| Ship { hull: (s.hull + amount).min(s.stats().hull), ..s }),
    }
}

/// Run a decision function and fold its events into the world.
pub fn react(w: World, decide: impl FnOnce(&World) -> Vec<Event>) -> World {
    let events = decide(&w);
    apply_all(w, events)
}

pub fn fx(system: SysId, kind: FxKind, pos: Vec3, vel: Vec3, ttl: f32, size: f32, color: Vec3) -> Event {
    Event::Fx(Fx { system, kind, pos, vel, age: 0.0, ttl, size, color })
}
