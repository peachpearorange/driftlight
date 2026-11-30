//! Hiring hands, paying wages.

use super::data::*;
use super::names;
use super::world::*;
use crate::rng::Gen;
use glam::Vec3;

crate::tweaks! {
    pub struct Tweaks {
        /// Crew candidates in each station's bar a day.
        candidates: usize = 3,
        /// Lowest candidate skill.
        skill_min: i32 = 1,
        /// Highest candidate skill.
        skill_max: i32 = 5,
        /// Daily wage before skill, cr.
        wage_base: i32 = 40,
        /// Daily wage per skill point, cr.
        wage_per_skill: i32 = 45,
        /// Signing fee before skill, cr.
        fee_base: i32 = 200,
        /// Signing fee per skill point squared, cr.
        fee_per_skill_sq: i32 = 120,
    }
}

// DECISION bar-candidates [deliberate]: Each station's bar offers three crew candidates a day, a pure function of the station and the day, so nothing is stored until you hire. (tweak: crew.candidates)
/// Who's drinking in the station bar today. Pure in (station, day).
pub fn candidates(w: &World, station: Id) -> Vec<CrewMember> {
    let mut g = Gen::seeded(station as u64 * 31 + w.day() as u64 * 1_000_003 + 17);
    let t = crate::tweak::tweaks();
    let Tweaks { candidates, skill_min, skill_max, wage_base, wage_per_skill, .. } = t.crew;
    (0..candidates)
        .map(|_| {
            let skill = g.int(skill_min, skill_max) as u8;
            CrewMember { name: names::person(&mut g).into(), role: *g.pick(&CrewRole::ALL), skill, wage: wage_base as i64 + skill as i64 * wage_per_skill as i64 }
        })
        .filter(|c| !w.player.crew.iter().any(|h| h.name == c.name))
        .collect()
}

// DECISION crew-costs [default]: Crew charge a signing fee that grows with the square of their skill (1 to 5), plus a daily wage of 40 cr plus 45 per skill point. Your ship's crew capacity limits how many you can hire. (tweaks: crew)
pub fn signing_fee(c: &CrewMember) -> i64 {
    let t = crate::tweak::tweaks();
    c.skill as i64 * c.skill as i64 * t.crew.fee_per_skill_sq as i64 + t.crew.fee_base as i64
}

pub fn hire(w: World, station: Id, name: &str) -> World {
    let Some(c) = candidates(&w, station).into_iter().find(|c| &*c.name == name) else { return w };
    let slots = w.player_ship().map_or(0, |s| s.stats().crew) as usize;
    if w.player.crew.len() >= slots {
        return w.note("No free bunks on this ship.", Vec3::new(1.0, 0.5, 0.4));
    }
    let fee = signing_fee(&c);
    if w.player.credits < fee {
        return w.note("You can't cover the signing bonus.", Vec3::new(1.0, 0.5, 0.4));
    }
    let msg = format!("{} signs on as {} (skill {}).", c.name, c.role.name(), c.skill);
    w.credit(-fee).with_player(|p| {
        let mut crew = p.crew.clone();
        crew.push(c);
        Player { crew, ..p }
    })
    .note(msg, Vec3::new(0.6, 0.9, 1.0))
}

pub fn dismiss(w: World, name: &str) -> World {
    let crew = w.player.crew.iter().filter(|c| &*c.name != name).cloned().collect();
    w.with_player(|p| Player { crew, ..p }).note(format!("{} packs their bag.", name), Vec3::new(0.8, 0.8, 0.8))
}

// DECISION unpaid-walk [inferred]: Crew and wingmen are paid at the turn of each game day; anyone you can't pay leaves.
//   why: crew is an ongoing cost, not a one-off purchase.
/// Pay crew at the turn of each day; unpaid crew walk.
pub fn wages(w: World, _dt: f32) -> World {
    let day = w.day();
    if day == w.timers.day {
        return w;
    }
    let w = World { timers: Timers { day, ..w.timers }, ..w };
    // Wingmen draw pay too; unpaid, they fly off.
    let wing: Vec<Wingman> = w.player.wingmen.iter().cloned().collect();
    let w = wing.into_iter().fold(w, |w, m| {
        if w.player.credits >= m.wage {
            w.credit(-m.wage)
        } else {
            let msg = format!("{} won't fly for free.", m.name);
            super::fleets::dismiss(w, &m.name).note(msg, Vec3::new(1.0, 0.5, 0.4))
        }
    });
    let crew: Vec<CrewMember> = w.player.crew.iter().cloned().collect();
    crew.into_iter().fold(w, |w, c| {
        if w.player.credits >= c.wage {
            w.credit(-c.wage)
        } else {
            let msg = format!("{} quits over unpaid wages.", c.name);
            dismiss(w, &c.name).note(msg, Vec3::new(1.0, 0.5, 0.4))
        }
    })
}
