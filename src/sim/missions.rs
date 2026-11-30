//! Faction work: job boards, contracts, bounties.
//!
//! Boards are a *pure function* of (station, day) — nothing is stored until
//! you accept, and `player.taken` remembers which slots you've claimed.

use crate::fp::{MapExt, SetExt};
use super::data::*;
use super::economy::{add_cargo, held, price};
use super::gen::new_ship;
use super::names;
use super::world::*;
use crate::fp::Pipe;
use crate::rng::{Gen, Rng};
use glam::{Quat, Vec3};

crate::tweaks! {
    /// Bounty contracts.
    pub struct BountyTweaks {
        /// Share of offers that are bounties, 0-1.
        share: f32 = 0.35,
        /// Farthest a mark is from the board, jumps.
        hops: usize = 2,
        /// Lowest pay, cr.
        reward: i32 = 1_500,
        /// Pay rises in this many random steps...
        reward_steps: i32 = 10,
        /// ...of this much, cr.
        reward_step: i32 = 250,
        /// Extra pay per jump, cr.
        reward_per_hop: i32 = 400,
        /// Standing gained.
        rep: f32 = 6.0,
        /// Lowest tier of the mark's hull.
        tier_min: i32 = 1,
        /// Highest tier of the mark's hull.
        tier_max: i32 = 2,
        /// Nearest the mark lurks to the star, m.
        distance_min: f32 = 6_000.0,
        /// Farthest the mark lurks from the star, m.
        distance_max: f32 = 9_000.0,
    }
}

crate::tweaks! {
    /// Courier contracts.
    pub struct CourierTweaks {
        /// Share of offers that are bounties or courier runs (the rest are procurement), 0-1.
        share: f32 = 0.7,
        /// Farthest a destination is from the board, jumps.
        hops: usize = 3,
        /// Fewest units carried.
        qty_min: i32 = 4,
        /// Most units carried.
        qty_max: i32 = 14,
        /// Base pay, cr.
        reward: i32 = 350,
        /// Pay per jump, cr.
        reward_per_hop: i32 = 450,
        /// Pay per unit, cr.
        reward_per_unit: i32 = 20,
        /// Standing gained...
        rep: f32 = 3.0,
        /// ...plus this per jump.
        rep_per_hop: f32 = 1.0,
    }
}

crate::tweaks! {
    /// Procurement contracts.
    pub struct ProcureTweaks {
        /// Fewest units wanted.
        qty_min: i32 = 10,
        /// Most units wanted.
        qty_max: i32 = 30,
        /// Pay, times the station's current price for the goods.
        markup: f32 = 1.6,
        /// Standing gained.
        rep: f32 = 3.0,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// Fewest offers on a board.
        offers_min: i32 = 2,
        /// Most offers on a board.
        offers_max: i32 = 4,
        /// Time to complete a contract, game days.
        deadline_days: f32 = 4.0,
        /// Most contracts you can hold.
        max_contracts: usize = 6,
        /// Standing lost when a contract expires.
        expire_penalty: f32 = 5.0,
        /// Standing lost on abandoning a contract.
        abandon_penalty: f32 = 3.0,
        bounty: BountyTweaks,
        courier: CourierTweaks,
        procure: ProcureTweaks,
    }
}

#[derive(Clone, Debug)]
pub struct Offer {
    pub slot: u8,
    pub mission: Mission,
}

const GOOD: Vec3 = Vec3::new(0.5, 1.0, 0.6);

fn offer_rng(station: Id, day: u32) -> Gen {
    let (_, r) = Rng::new(station as u64 * 7919 + day as u64 * 104_729).next_u64();
    Gen::seeded(r.fork(3).next_u64().0)
}

// DECISION job-boards [deliberate]: Each station's job board is a pure function of the station and the day: 2 to 4 offers, nothing stored until you accept, and taken slots remembered so they don't come back. (tweaks: missions.offers_*)
//   why: endless contracts at no storage cost, and the board is stable within a day.
/// Today's jobs at a station.
pub fn offers(w: &World, station: Id) -> Vec<Offer> {
    let Some(st) = w.stations.get(&station) else { return vec![] };
    let day = w.day();
    let mut g = offer_rng(station, day);
    let t = crate::tweak::tweaks();
    let Tweaks { offers_min, offers_max, deadline_days, bounty: ref b, courier: ref c, procure: ref p, .. } = t.missions;
    let others: Vec<&Station> = w.stations.values().filter(|o| o.id != station && o.kind != StationKind::Den && w.galaxy.hops(st.system, o.system) <= c.hops).collect();
    let n = g.int(offers_min, offers_max);
    (0..n as u8)
        .filter_map(|slot| {
            let roll = g.f32();
            // DECISION mission-mix [inferred]: About a third of offers are bounties (never from pirates or independents), about a third courier runs to a station within 3 jumps, and the rest procurement of whatever this station is shortest of. All have 4 game days to complete. (tweaks: missions)
            let kind_is_bounty = roll < b.share && !st.faction.is_pirate() && st.faction != INDEPENDENT;
            let deadline = w.time + day_length() * deadline_days as f64;
            let m = if kind_is_bounty {
                let sys = w.galaxy.systems.iter().filter(|s| w.galaxy.hops(st.system, s.id) <= b.hops).map(|s| s.id).collect::<Vec<_>>();
                let target_sys = *g.pick(&sys);
                // DECISION mission-rewards [default]: Bounties pay 1,500 to 4,000 cr plus 400 per jump and +6 standing; courier runs 350 cr plus 450 per jump and 20 per unit, +3 standing plus 1 per jump; procurement pays 1.6x the station's current price for the goods, +3 standing. (tweaks: missions.bounty, missions.courier, missions.procure)
                let reward = b.reward as i64 + g.int(0, b.reward_steps) as i64 * b.reward_step as i64 + b.reward_per_hop as i64 * w.galaxy.hops(st.system, target_sys) as i64;
                let name = names::person(&mut g);
                Mission {
                    id: 0,
                    faction: st.faction,
                    giver: station,
                    kind: MissionKind::Bounty { target: 0, system: target_sys },
                    reward,
                    rep: b.rep,
                    deadline,
                    title: format!("Bounty: {} in {}", name, w.sys(target_sys).name).into(),
                }
            } else if roll < c.share && !others.is_empty() {
                let to = *g.pick(&others);
                let item = *g.pick(&[Commodity::Electronics, Commodity::Food, Commodity::Munitions, Commodity::Alloy, Commodity::Crystal]);
                let qty = g.int(c.qty_min, c.qty_max) as u32;
                let hops = w.galaxy.hops(st.system, to.system) as i64;
                Mission {
                    id: 0,
                    faction: st.faction,
                    giver: station,
                    kind: MissionKind::Deliver { to: to.id, item, qty },
                    reward: c.reward as i64 + c.reward_per_hop as i64 * hops + qty as i64 * c.reward_per_unit as i64,
                    rep: c.rep + c.rep_per_hop * hops as f32,
                    deadline,
                    title: format!("Courier {} {} to {} ({})", qty, item.name(), to.name, w.sys(to.system).name).into(),
                }
            } else {
                // Procurement: whatever this station is shortest of.
                let item = *Commodity::ALL.iter().filter(|c| **c != Commodity::Biogel).max_by(|a, b| (price(st, **a) / a.base_price()).total_cmp(&(price(st, **b) / b.base_price()))).unwrap();
                let qty = g.int(p.qty_min, p.qty_max) as u32;
                Mission {
                    id: 0,
                    faction: st.faction,
                    giver: station,
                    kind: MissionKind::Procure { to: station, item, qty },
                    reward: (price(st, item) * qty as f32 * p.markup) as i64,
                    rep: p.rep,
                    deadline,
                    title: format!("Supply {} {} to {}", qty, item.name(), st.name).into(),
                }
            };
            (!w.player.taken.contains(&(station, day, slot))).then_some(Offer { slot, mission: m })
        })
        .collect()
}

pub fn accept(w: World, station: Id, slot: u8) -> World {
    let Some(offer) = offers(&w, station).into_iter().find(|o| o.slot == slot) else { return w };
    let pid = w.player.ship;
    let free = w.player_ship().map_or(0, |s| s.free_cargo());
    if let MissionKind::Deliver { qty, .. } = offer.mission.kind {
        if free < qty {
            return w.note("Not enough cargo space for the consignment.", Vec3::new(1.0, 0.5, 0.4));
        }
    }
    // DECISION six-contracts [default]: You can hold at most six contracts at once. Courier contracts load their sealed cargo into your hold on accepting, so you need the space. (tweak: missions.max_contracts)
    let max_contracts = crate::tweak::tweaks().missions.max_contracts;
    if w.player.missions.len() >= max_contracts {
        return w.note(format!("You can only juggle {max_contracts} contracts at once."), Vec3::new(1.0, 0.5, 0.4));
    }
    let (mid, w) = w.fresh_id();
    let day = w.day();
    let mission = Mission { id: mid, ..offer.mission };
    let w = w.with_player(|p| Player { taken: p.taken.update((station, day, slot)), ..p });
    let (mission, w) = match mission.kind.clone() {
        MissionKind::Deliver { item, qty, .. } => (mission, w.with_ship(pid, |s| Ship { cargo: add_cargo(s.cargo, item, qty as i64), ..s })),
        MissionKind::Bounty { system, .. } => spawn_mark(w, mission, system),
        MissionKind::Procure { .. } => (mission, w),
    };
    let title = mission.title.clone();
    w.with_player(|p| {
        let mut ms = p.missions.clone();
        ms.push(mission);
        Player { missions: ms, ..p }
    })
    .note(format!("Accepted: {}", title), GOOD)
}

// DECISION real-bounty-marks [deliberate]: A bounty's mark is a real pirate ship spawned 6 to 9 km out in the target system, flagged as wanted. It lurks there until killed. (tweaks: missions.bounty.distance_*)
//   why: bounties are found and fought in the world, not abstracted.
/// Bounty marks are real pirate ships, flagged as wanted.
fn spawn_mark(w: World, m: Mission, system: SysId) -> (Mission, World) {
    let (id, w) = w.fresh_id();
    let pirates = w.galaxy.pirates_near(system);
    let generation = w.generation();
    let BountyTweaks { tier_min, tier_max, distance_min, distance_max, .. } = crate::tweak::tweaks().missions.bounty;
    let ((pos, design), w) = w.roll(|g| {
        let a = g.range(0.0, 6.28);
        let role = *g.pick(&[Role::Fighter, Role::Gunship]);
        let tier = g.int(tier_min, tier_max) as u8;
        let line = super::design::catalog(pirates, role, tier, generation, 3);
        (Vec3::new(a.cos(), 0.0, a.sin()) * g.range(distance_min, distance_max), *g.pick(&line))
    });
    let name = m.title.split(':').nth(1).and_then(|s| s.split(" in ").next()).unwrap_or("Mark").trim().to_string();
    let ship = Ship { wanted: Some(m.id), credits: 0, ..new_ship(id, &name, design, system, Body::at(pos, Quat::IDENTITY), Brain::Pirate { lurk: pos, until: f64::MAX }) };
    let m = Mission { kind: MissionKind::Bounty { target: id, system }, ..m };
    (m, World { ships: w.ships.update(id, ship), ..w })
}

fn complete(w: World, m: &Mission) -> World {
    let w = w
        .credit(m.reward)
        .with_player(|p| {
            let missions = p.missions.iter().filter(|x| x.id != m.id).cloned().collect();
            let v = (p.standing(m.faction) + m.rep).min(100.0);
            let rep = p.rep.update(m.faction, v);
            Player { missions, rep, ..p }
        })
        .note(format!("Contract complete: {} (+{} cr, +{:.0} {})", m.title, m.reward, m.rep, m.faction.short()), GOOD);
    w
}

// DECISION hand-in-on-dock [inferred]: Deliveries and procurements complete automatically when you dock at the right station with the goods aboard; delivered goods go into its stock.
/// Called when the player docks: hand over anything that's due here.
pub fn on_dock(w: World, station: Id) -> World {
    let due: Vec<Mission> = w
        .player
        .missions
        .iter()
        .filter(|m| match m.kind {
            MissionKind::Deliver { to, item, qty } | MissionKind::Procure { to, item, qty } => {
                to == station && w.player_ship().is_some_and(|s| held(s, item) >= qty)
            }
            _ => false,
        })
        .cloned()
        .collect();
    let pid = w.player.ship;
    w.fold_in(due, |w, m| {
        let (item, qty) = match m.kind {
            MissionKind::Deliver { item, qty, .. } | MissionKind::Procure { item, qty, .. } => (item, qty),
            _ => unreachable!(),
        };
        w.with_ship(pid, |s| Ship { cargo: add_cargo(s.cargo, item, -(qty as i64)), ..s })
            .with_station(station, |st| super::economy::adjust(st, item, qty as f32))
            .pipe(|w| complete(w, &m))
    })
}

pub fn on_ship_destroyed(w: World, s: &Ship) -> World {
    match s.wanted.and_then(|mid| w.player.missions.iter().find(|m| m.id == mid).cloned()) {
        Some(m) => complete(w, &m),
        None => w,
    }
}

pub fn on_enter_system(w: World, sys: SysId) -> World {
    let marks = w.player.missions.iter().filter(|m| matches!(m.kind, MissionKind::Bounty { system, .. } if system == sys)).count();
    w.pipe_if(marks > 0, |w| w.note("Your bounty mark is somewhere in this system. Check the contacts list.", Vec3::new(1.0, 0.8, 0.4)))
}

// DECISION contract-penalties [inferred]: Letting a contract expire costs 5 standing with its faction; abandoning one costs 3. (tweaks: missions.expire_penalty, missions.abandon_penalty)
//   why: abandoning honestly is a little better than letting it lapse.
/// Expire overdue contracts.
pub fn tick(w: World, _dt: f32) -> World {
    let now = w.time;
    let penalty = crate::tweak::tweaks().missions.expire_penalty;
    let late: Vec<Mission> = w.player.missions.iter().filter(|m| m.deadline < now).cloned().collect();
    w.fold_in(late, |w, m| {
        w.with_player(|p| Player {
            missions: p.missions.iter().filter(|x| x.id != m.id).cloned().collect(),
            rep: { let v = p.standing(m.faction) - penalty; p.rep.update(m.faction, v) },
            ..p
        })
        .note(format!("Contract expired: {}", m.title), Vec3::new(1.0, 0.45, 0.35))
    })
}

pub fn abandon(w: World, mid: Id) -> World {
    let Some(m) = w.player.missions.iter().find(|m| m.id == mid).cloned() else { return w };
    w.with_player(|p| Player {
        missions: p.missions.iter().filter(|x| x.id != mid).cloned().collect(),
        rep: { let v = p.standing(m.faction) - crate::tweak::tweaks().missions.abandon_penalty; p.rep.update(m.faction, v) },
        ..p
    })
    .note(format!("Abandoned: {}", m.title), Vec3::new(1.0, 0.6, 0.4))
}
