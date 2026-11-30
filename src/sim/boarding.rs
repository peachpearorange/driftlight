//! Ship-to-ship boarding: breacher pods deliver combat droids that fight
//! deck-by-deck against crew and internal security turrets.

use super::combat::{hostile, rep_ripple};
use super::data::*;
use super::events::{self, fx};
use super::world::*;
use crate::fp::{MapExt, Pipe};
use glam::Vec3;

crate::tweaks! {
    pub struct Tweaks {}
}

const GOOD: Vec3 = Vec3::new(0.45, 0.95, 0.65);
const INFO: Vec3 = Vec3::new(0.7, 0.9, 1.0);
const WARN: Vec3 = Vec3::new(1.0, 0.72, 0.35);
const BAD: Vec3 = Vec3::new(1.0, 0.4, 0.35);

/// Combat droids packed into one breacher pod.
pub const POD_BOTS: u16 = 6;
/// Droids fried pushing through an active deflector shield.
pub const SHIELD_BURN_LOSS: u16 = 2;
/// Seconds between internal skirmish beats.
pub const BEAT: f32 = 2.0;

fn involves_player(w: &World, target: Id, attacker: Id) -> bool {
    target == w.player.ship
        || attacker == w.player.ship
        || w.ships.get(&attacker).is_some_and(|s| s.wing)
}

/// Initial `(defenders, turrets)` inside a ship when first breached.
pub fn defenses(w: &World, s: &Ship) -> (u16, u16) {
    let base_crew = s.stats().crew as u16;
    if s.is_player() {
        let hired: u16 = w.player.crew.iter().map(|c| 1 + (c.skill as u16) / 2).sum();
        let engineers = w.player.crew.iter().filter(|c| c.role == CrewRole::Engineer).count() as u16;
        (2 + hired, ((base_crew + 1) / 2).max(1) + engineers)
    } else {
        let legend_crew = if s.legend.is_some() { 4 } else { 0 };
        let legend_turrets = if s.legend.is_some() { 2 } else { 0 };
        (base_crew.max(2) + legend_crew, (base_crew / 2).max(1) + legend_turrets)
    }
}

/// A breacher pod clamps onto `target` and disgorges its droid squad.
pub fn breach(w: World, target: Id, by: Id, at: Vec3) -> World {
    let Some(s) = w.ships.get(&target).cloned() else {
        return w;
    };
    if (s.is_player() && !w.player_in_flight()) || s.is_derelict() {
        w
    } else {
        let shielded = s.shielded();
        let bots = if shielded { POD_BOTS.saturating_sub(SHIELD_BURN_LOSS).max(1) } else { POD_BOTS };
        let by_player = by == w.player.ship;
        let attacker_faction = w.ships.get(&by).map_or(INDEPENDENT, |a| a.faction);
        let was_hostile = w.ships.get(&by).is_some_and(|a| hostile(&w, a, &s));
        let st = s.stats();
        let s2 = if shielded {
            let flux = (s.flux + 18.0 * st.shield_eff).min(st.flux_cap);
            Ship { flux, calm: 0.0, grudge: Some((by, w.time + 40.0)), ..s.clone() }
        } else {
            Ship { hull: (s.hull - 6.0).max(1.0), calm: 0.0, grudge: Some((by, w.time + 40.0)), ..s.clone() }
        };
        let w = World { ships: w.ships.update(target, s2), ..w }
            .pipe_if(by_player && !was_hostile && !s.is_player(), |w| rep_ripple(w, s.faction, -1.5));
        let w = events::apply(
            w,
            fx(s.system, FxKind::Spark, at, Vec3::ZERO, 0.5, 8.0, Vec3::new(0.45, 0.95, 0.65)),
        );
        let notify = involves_player(&w, target, by);
        if let Some(existing) = w.boardings.get(&target).cloned() {
            let total = existing.bots.saturating_add(bots);
            let updated = Boarding { bots: total, ..existing };
            let w = World { boardings: w.boardings.update(target, updated), ..w };
            if notify {
                let (msg, col) = if s.is_player() {
                    (format!("BREACH ALERT! +{} enemy droids reinforce the {} ({} active)!", bots, existing.zone.name(), total), BAD)
                } else {
                    (format!("Reinforcements breach {} — +{} droids join the fight ({} active).", s.name, bots, total), GOOD)
                };
                w.note(msg, col)
            } else {
                w
            }
        } else {
            let (defenders, turrets) = defenses(&w, &s);
            let b = Boarding {
                attacker: by,
                attacker_faction,
                bots,
                defenders,
                turrets,
                zone: DeckZone::Airlock,
                timer: BEAT,
                progress: 0,
            };
            let w = World { boardings: w.boardings.update(target, b), ..w };
            if notify {
                let (msg, col) = if s.is_player() {
                    (format!("HULL BREACH! {} enemy droids storm the Airlock ({} crew, {} turrets defending)!", bots, defenders, turrets), BAD)
                } else if shielded {
                    (format!("Breacher pod punches through {}'s shields — {} droids storm the Airlock ({} crew, {} turrets).", s.name, bots, defenders, turrets), GOOD)
                } else {
                    (format!("Breacher pod clamps onto {} — {} droids storm the Airlock ({} crew, {} turrets).", s.name, bots, defenders, turrets), GOOD)
                };
                w.note(msg, col)
            } else {
                w
            }
        }
    }
}

fn sabotage_for(zone: DeckZone) -> (Subsystem, f32, &'static str) {
    match zone {
        DeckZone::Airlock => (Subsystem::Shields, 0.25, "shield emitters"),
        DeckZone::Corridors => (Subsystem::Weapons, 0.45, "weapons conduits"),
        DeckZone::Engineering => (Subsystem::Engines, 0.55, "engine drives"),
        DeckZone::Bridge => (Subsystem::Reactor, 0.65, "reactor controls"),
    }
}

fn resolve_beat(w: World, target: Id, b: Boarding) -> World {
    let Some(s) = w.ships.get(&target).cloned() else {
        return World { boardings: w.boardings.without(&target), ..w };
    };
    let notify = involves_player(&w, target, b.attacker);
    let ((atk_roll, def_roll, hit_turret, push_roll, crew_idx), w) = w.roll(|g| {
        (
            g.range(0.75, 1.35),
            g.range(0.75, 1.35),
            g.chance(0.45),
            g.chance(0.55),
            g.int(0, 1024) as usize,
        )
    });
    let atk_power = b.bots as f32 * atk_roll;
    let def_power = (b.defenders as f32 * 0.85 + b.turrets as f32 * 1.35) * def_roll;

    let bots_lost = ((def_power / 3.2).round() as u16)
        .max(u16::from(def_power > 0.8 && def_roll > 0.95))
        .min(b.bots);
    let turret_lost = u16::from(b.turrets > 0 && hit_turret && atk_power > 1.8);
    let def_lost = if turret_lost > 0 {
        0
    } else {
        ((atk_power / 3.4).round() as u16)
            .max(u16::from(atk_power > 0.8 && atk_roll > 0.95))
            .min(b.defenders)
    };

    let bots = b.bots.saturating_sub(bots_lost);
    let defenders = b.defenders.saturating_sub(def_lost);
    let turrets = b.turrets.saturating_sub(turret_lost);

    if bots == 0 {
        let w = World { boardings: w.boardings.without(&target), ..w };
        if notify {
            let (msg, col) = if s.is_player() {
                ("Boarders wiped out! Internal security clears the decks.".to_string(), GOOD)
            } else {
                (format!("{} [{}]: Boarding droids eliminated by ship security.", s.name, b.zone.name()), WARN)
            };
            w.note(msg, col)
        } else {
            w
        }
    } else if defenders == 0 && turrets == 0 {
        let w = World { boardings: w.boardings.without(&target), ..w };
        if s.is_player() {
            let t = w.time;
            w.note("BRIDGE OVERRUN! Enemy droids seize control — emergency pod ejected!", BAD)
                .with_view(|v| View { mode: Mode::Dead { since: t }, autopilot: false, ..v })
        } else {
            let disabled = Ship {
                brain: Brain::Derelict,
                controls: Controls::default(),
                shield_up: false,
                subsys: [0.0; 4],
                grudge: None,
                target: None,
                fleet: None,
                warp: None,
                active: Vec::new(),
                ..s.clone()
            };
            let w = World { ships: w.ships.update(target, disabled), ..w };
            let w = super::salvage::wreck(w, &s);
            let w = super::missions::on_ship_destroyed(w, &s);
            if notify {
                w.note(format!("BRIDGE TAKEN! {} is derelict — droids disable all systems and eject the hold.", s.name), GOOD)
            } else {
                w
            }
        }
    } else {
        let advance = (atk_power > def_power || b.progress >= 2) && (push_roll || b.progress >= 2);
        let (next_zone, advanced) = if advance {
            b.zone.next().map_or((b.zone, false), |nz| (nz, true))
        } else {
            (b.zone, false)
        };
        let next_b = Boarding {
            bots,
            defenders,
            turrets,
            zone: next_zone,
            timer: BEAT,
            progress: if advanced { 0 } else { b.progress.saturating_add(1) },
            ..b
        };
        let w = World { boardings: w.boardings.update(target, next_b), ..w };
        let (w, sab_label) = if advanced {
            let (sub, dmg, label) = sabotage_for(next_zone);
            let w = w.with_ship(target, |mut sh| {
                sh.subsys[sub as usize] = (sh.subsys[sub as usize] - dmg).max(0.0);
                sh
            });
            (w, Some(label))
        } else {
            (w, None)
        };
        if notify {
            let status = format!("({} bots vs {} crew, {} turrets)", bots, defenders, turrets);
            let (msg, col) = if s.is_player() {
                if let Some(sab) = sab_label {
                    (format!("Your ship [{}]: Droids breach deeper and sabotage {}! {}", next_zone.name(), sab, status), BAD)
                } else if turret_lost > 0 {
                    (format!("Your ship [{}]: Enemy droids destroy an internal security turret! {}", next_zone.name(), status), WARN)
                } else if bots_lost > 0 {
                    let hero = w.player.crew.get(crew_idx % w.player.crew.len().max(1));
                    let line = match hero {
                        Some(c) => format!("Your ship [{}]: {} and security turrets drop {} droids! {}", next_zone.name(), c.name, bots_lost, status),
                        None => format!("Your ship [{}]: Security turrets shred {} droids! {}", next_zone.name(), bots_lost, status),
                    };
                    (line, INFO)
                } else {
                    (format!("Your ship [{}]: Heavy fire in the corridor — {} crew down! {}", next_zone.name(), def_lost.max(1), status), WARN)
                }
            } else if let Some(sab) = sab_label {
                (format!("{} [{}]: Droids push in and sabotage {}! {}", s.name, next_zone.name(), sab, status), GOOD)
            } else if turret_lost > 0 {
                (format!("{} [{}]: Droids blast a security turret offline. {}", s.name, next_zone.name(), status), GOOD)
            } else if def_lost > 0 {
                (format!("{} [{}]: Droids cut down {} defenders. {}", s.name, next_zone.name(), def_lost, status), GOOD)
            } else {
                (format!("{} [{}]: Security turrets mow down {} droids! {}", s.name, next_zone.name(), bots_lost.max(1), status), WARN)
            };
            w.note(msg, col)
        } else {
            w
        }
    }
}

/// Advance all active internal boarding battles.
pub fn tick(w: World, dt: f32) -> World {
    if w.boardings.is_empty() {
        w
    } else {
        let active: Vec<(Id, Boarding)> = w.boardings.iter().map(|(&id, b)| (id, b.clone())).collect();
        active.into_iter().fold(w, |w, (target, b)| {
            if !w.ships.contains_key(&target) {
                World { boardings: w.boardings.without(&target), ..w }
            } else if target == w.player.ship && !w.player_in_flight() {
                w
            } else if b.timer > dt {
                World { boardings: w.boardings.update(target, Boarding { timer: b.timer - dt, ..b }), ..w }
            } else {
                resolve_beat(w, target, b)
            }
        })
    }
}
