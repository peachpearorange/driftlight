//! Fleets: squads in formation, set-piece battles between hostile factions,
//! the player's wingmen, and raids on the player's holdings.
//!
//! * Patrols and raiders fly as **squads**: a leader and escorts holding a
//!   wedge off its quarters, fighting what it fights.
//! * Every few minutes two hostile factions bring **fleets** to a border
//!   system — flagships, line ships and fighter screens, twenty-odd hulls.
//!   Anyone can join in: every enemy of a side you kill pays a combat bounty
//!   from the other, and the winners reward those who stood with them. The
//!   wreckage stays behind to be picked over.
//! * **Wingmen** are companions with opinions (Fallout-style affinity): they
//!   like and dislike what you do, and at full affinity their perk wakes.
//!   Knocked out, they bail and rejoin after a while.
//! * Your facilities get **raided** ("another settlement needs your help"):
//!   fly to their defence, or fortify them with turrets.

use crate::fp::MapExt;
use super::data::*;
use super::design::catalog;
use super::events::{self, fx};
use super::gen::new_ship;
use super::names;
use super::world::*;
use crate::fp::Pipe;
use crate::rng::Gen;
use glam::{Quat, Vec3};
use std::rc::Rc;

// DECISION battle-cadence [default]: A fleet battle can start every 170 s if none is running, and lasts up to 7 minutes. A raid on the player's facilities can come every 260 s. (tweaks: fleets.battle.every, fleets.battle.length, fleets.raid.every)
crate::tweaks! {
    /// Set-piece battles between quarrelling factions.
    pub struct BattleTweaks {
        /// Seconds between battles (when none is running).
        every: f32 = 170.0,
        /// Longest a battle lasts, s.
        length: f32 = 420.0,
        /// Neighbouring owners fight on the border below this relation (-1 to 1).
        quarrel_relation: f32 = -0.4,
        /// Fewest ships screening each flagship.
        screen_min: i32 = 3,
        /// Most ships screening each flagship.
        screen_max: i32 = 5,
        /// Fewest ships in each side's second squad (besides its leader).
        wing_min: i32 = 2,
        /// Most ships in each side's second squad (besides its leader).
        wing_max: i32 = 4,
        /// Nearest a battle is fought to the star, m.
        meet_min: f32 = 9_000.0,
        /// Farthest a battle is fought from the star, m.
        meet_max: f32 = 16_000.0,
        /// Most the battle point sits off the ecliptic, as a share of its distance.
        meet_tilt: f32 = 0.05,
        /// How far from the battle point each side arrives, m.
        approach: f32 = 4_500.0,
        /// Second squad's start, sideways from the flagship, m.
        second_side: f32 = 700.0,
        /// Second squad's start, above the flagship, m.
        second_rise: f32 = 120.0,
        /// Second squad's start, behind the flagship, m.
        second_back: f32 = 400.0,
        /// Second squad aims this far short of the battle point, m.
        second_goal_short: f32 = 400.0,
        /// Victory pay for standing with the winner, cr.
        victory_pay: i32 = 1_500,
        /// Extra victory pay per kill, cr.
        victory_pay_per_kill: i32 = 900,
        /// Standing with the winner for standing with them (rippled).
        victory_standing: f32 = 10.0,
        /// Losses (both sides) for a battle to leave a wreckage site.
        wreck_site_losses: u32 = 4,
        /// Combat bounty is the kill's price divided by this.
        bounty_divisor: i32 = 60,
        /// Smallest combat bounty, cr.
        bounty_min: i32 = 400,
    }
}

crate::tweaks! {
    /// How each persona takes what you do (affinity change, on the -100 to 100 scale).
    pub struct ReactionTweaks {
        /// Mercenary, on killing pirates or enemies.
        mercenary_kill: f32 = 2.0,
        /// Mercenary, on winning with allies.
        mercenary_ally: f32 = 4.0,
        /// Mercenary, on cracking a cache.
        mercenary_crack: f32 = 2.0,
        /// Idealist, on killing pirates.
        idealist_pirate: f32 = 3.0,
        /// Idealist, on winning with or defending allies.
        idealist_ally: f32 = 6.0,
        /// Idealist, on killing innocents.
        idealist_innocent: f32 = -15.0,
        /// Scavenger, on salvaging components.
        scavenger_salvage: f32 = 1.5,
        /// Scavenger, on cracking a cache.
        scavenger_crack: f32 = 6.0,
        /// Scavenger, on killing innocents.
        scavenger_innocent: f32 = -4.0,
        /// Anyone else, on killing innocents.
        innocent: f32 = -2.0,
        /// Anyone else, on defending allies.
        defend: f32 = 3.0,
        /// A change at least this big (either way) gets a remark.
        remark: f32 = 4.0,
    }
}

crate::tweaks! {
    /// Your wingmen: hiring, pay, and keeping up.
    pub struct WingTweaks {
        /// Most wingmen you can have.
        max: usize = 2,
        /// Pilots each station offers a day.
        candidates: usize = 2,
        /// Most affinity a new hire starts with.
        start_affinity: f32 = 30.0,
        /// Lowest daily wage, cr.
        wage_base: i32 = 120,
        /// Daily wage step (0 to 4 steps above the lowest), cr.
        wage_step: i32 = 40,
        /// Hiring fee: the ship's price divided by this, plus fee_base.
        fee_divisor: i32 = 6,
        /// Hiring fee on top of the share of the ship's price, cr.
        fee_base: i32 = 1_000,
        /// A downed wingman relaunches after this, game days.
        relaunch_days: f32 = 0.4,
        /// Wingmen farther than this are brought back into formation, m.
        straggle: f32 = 30_000.0,
        /// Launching wingmen start this many times their formation slot out.
        launch_spread: f32 = 3.0,
        /// Launch flash duration, s.
        launch_flash_time: f32 = 0.6,
        /// Launch flash size, m.
        launch_flash_size: f32 = 30.0,
        /// Wingman spacing coming out of gates, m.
        gate_spacing: f32 = 60.0,
        reaction: ReactionTweaks,
    }
}

crate::tweaks! {
    /// Raids on your facilities, and their turrets.
    pub struct RaidTweaks {
        /// Seconds between raids.
        every: f32 = 260.0,
        /// Fewest raiders.
        size_min: i32 = 2,
        /// Most raiders.
        size_max: i32 = 3,
        /// Raiders arrive this far from the facility, m.
        distance: f32 = 3_500.0,
        /// How flat the raiders' approach is (vertical share of their direction).
        flatness: f32 = 0.2,
        /// Turret volleys per second.
        turret_rate: f32 = 2.0,
        /// Turret reach, m.
        turret_range: f32 = 1_600.0,
        /// Turret bolt speed, m/s.
        turret_speed: f32 = 1_400.0,
        /// Turret bolt lifetime, s.
        turret_ttl: f32 = 1.3,
        /// Turret damage per defence level.
        turret_damage: f32 = 9.0,
        /// Turret bolts start this far out from the facility, m.
        turret_muzzle: f32 = 20.0,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// Escort spacing per metre of leader radius.
        spacing_per_radius: f32 = 3.0,
        /// Escort spacing added to that, m.
        spacing_base: f32 = 40.0,
        /// Height stagger between wedge slots, share of spacing.
        wedge_rise: f32 = 0.2,
        /// Depth of each wedge row, share of spacing.
        wedge_depth: f32 = 0.8,
        battle: BattleTweaks,
        wing: WingTweaks,
        raid: RaidTweaks,
    }
}

const NEWS: Vec3 = Vec3::new(1.0, 0.75, 0.4);
const GOOD: Vec3 = Vec3::new(0.5, 1.0, 0.6);

// DECISION wedge-formation [inferred]: Squads fly a wedge: escorts alternate left and right behind the leader, each row further back, spaced by the leader's size.
/// Formation slot `i` (0-based) in a wedge behind the leader.
pub fn slot(i: usize, spacing: f32) -> Vec3 {
    let t = crate::tweak::tweaks();
    let row = (i / 2 + 1) as f32;
    let side = if i % 2 == 0 { 1.0 } else { -1.0 };
    Vec3::new(side * row * spacing, ((i % 3) as f32 - 1.0) * t.fleets.wedge_rise * spacing, row * spacing * t.fleets.wedge_depth)
}

/// Escort spacing in a squad led by a ship of radius `r`.
fn spacing(r: f32) -> f32 {
    let t = crate::tweak::tweaks();
    r * t.fleets.spacing_per_radius + t.fleets.spacing_base
}

/// Spawn a leader with `brain` and escorts in wedge formation. Returns the
/// world and the leader's id.
#[allow(clippy::too_many_arguments)]
pub fn squad(w: World, sys: SysId, at: Vec3, rot: Quat, leader: DesignKey, escorts: &[DesignKey], brain: Brain, fleet: Option<(Id, u8)>) -> (World, Id) {
    let (lid, w) = w.fresh_id();
    let (name, w) = w.roll(names::ship);
    let lead = Ship { fleet, ..new_ship(lid, &name, leader, sys, Body::at(at, rot), brain) };
    let spacing = spacing(lead.stats().radius);
    let w = World { ships: w.ships.update(lid, lead), ..w };
    let w = escorts.iter().enumerate().fold(w, |w, (i, &d)| {
        let (id, w) = w.fresh_id();
        let (name, w) = w.roll(names::ship);
        let s = slot(i, spacing);
        let e = Ship { fleet, ..new_ship(id, &name, d, sys, Body::at(at + rot * s, rot), Brain::Escort { leader: lid, slot: s }) };
        World { ships: w.ships.update(id, e), ..w }
    });
    (w, lid)
}

fn pick_design(g: &mut Gen, f: FactionId, roles: &[Role], tiers: &[u8], generation: u32) -> DesignKey {
    let r = *g.pick(roles);
    let r = if f.get().builds(r) { r } else { Role::Gunship };
    let tier = *g.pick(tiers);
    *g.pick(&catalog(f, r, tier, generation, 3))
}

// ---- battles --------------------------------------------------------------------------

// DECISION battle-causes [inferred]: Battles come from quarrels: pirates raiding any lawful system, or two neighbouring owners whose relation is below -0.4 meeting on the border. (tweak: fleets.battle.quarrel_relation)
/// Pairs of factions with a quarrel, and where they'd fight it.
fn quarrels(w: &World) -> Vec<(SysId, FactionId, FactionId)> {
    let quarrel = crate::tweak::tweaks().fleets.battle.quarrel_relation;
    w.galaxy
        .systems
        .iter()
        .filter(|s| s.owner != INDEPENDENT)
        .flat_map(|s| {
            let pirates = w.galaxy.pirates_near(s.id);
            let raid = (!s.owner.is_pirate() && pirates != INDEPENDENT).then_some((s.id, s.owner, pirates));
            let border = s.lanes.iter().map(|&l| w.sys(l).owner).filter(|&o| o != INDEPENDENT && o != s.owner && s.owner.relation(o) < quarrel).map(|o| (s.id, s.owner, o)).collect::<Vec<_>>();
            raid.into_iter().chain(border)
        })
        .collect()
}

// DECISION fleet-composition [inferred]: Each side brings two squads: a capital flagship (a gunship for factions without capitals) with 3 to 5 fighters and gunships, and a second gunship with 2 to 4 more. They meet 9 to 16 km from the star. (tweaks: fleets.battle)
fn fleet_for(g: &mut Gen, f: FactionId, generation: u32) -> (DesignKey, Vec<DesignKey>, DesignKey, Vec<DesignKey>) {
    let t = crate::tweak::tweaks();
    let &BattleTweaks { screen_min, screen_max, wing_min, wing_max, .. } = &t.fleets.battle;
    let flag_role = if f.get().builds(Role::Capital) { Role::Capital } else { Role::Gunship };
    let tier = *g.pick(&[1u8, 2]);
    let flagship = *g.pick(&catalog(f, flag_role, tier, generation, 3));
    let screen: Vec<DesignKey> = (0..g.int(screen_min, screen_max)).map(|_| pick_design(g, f, &[Role::Fighter, Role::Fighter, Role::Gunship], &[0, 1], generation)).collect();
    let second = pick_design(g, f, &[Role::Gunship], &[1, 2], generation);
    let wing: Vec<DesignKey> = (0..g.int(wing_min, wing_max)).map(|_| pick_design(g, f, &[Role::Fighter, Role::Gunship], &[0, 1], generation)).collect();
    (flagship, screen, second, wing)
}

fn start_battle(w: World) -> World {
    let options = quarrels(&w);
    if options.is_empty() {
        return w;
    }
    let t = crate::tweak::tweaks();
    let &BattleTweaks { length, meet_min, meet_max, meet_tilt, approach, second_side, second_rise, second_back, second_goal_short, .. } = &t.fleets.battle;
    let generation = w.generation();
    let ((sys, a, b), w) = w.roll(|g| *g.pick(&options));
    let (bid, w) = w.fresh_id();
    let ((pos, axis, fleets), w) = w.roll(|g| {
        let ang = g.range(0.0, std::f32::consts::TAU);
        let pos = Vec3::new(ang.cos(), g.range(-meet_tilt, meet_tilt), ang.sin()) * g.range(meet_min, meet_max);
        let axis = Vec3::new(-ang.sin(), 0.0, ang.cos());
        (pos, axis, [fleet_for(g, a, generation), fleet_for(g, b, generation)])
    });
    let battle = Battle { id: bid, system: sys, pos, sides: [a, b], ends: w.time + length as f64, losses: [0, 0], player_kills: [0, 0] };
    let w = World { battles: w.battles.update(bid, battle), ..w };
    let w = fleets.iter().enumerate().fold(w, |w, (side, (flag, screen, second, wing))| {
        let dir = if side == 0 { -axis } else { axis };
        let rot = Quat::from_rotation_arc(Vec3::NEG_Z, -dir);
        let at = pos + dir * approach;
        let (w, _) = squad(w, sys, at, rot, *flag, screen, Brain::Assault { goal: pos }, Some((bid, side as u8)));
        let (w, _) = squad(w, sys, at + rot * Vec3::new(second_side, second_rise, second_back), rot, *second, wing, Brain::Assault { goal: pos - dir * second_goal_short }, Some((bid, side as u8)));
        w
    });
    let msg = format!("FLEET ACTION in {}: {} engages {}. Pick a side - kills pay combat bounties.", w.sys(sys).name, a.name(), b.name());
    w.note(msg, NEWS)
}

fn side_left(w: &World, bid: Id, side: u8) -> usize {
    w.ships.values().filter(|s| s.fleet == Some((bid, side))).count()
}

fn end_battle(w: World, b: &Battle) -> World {
    let left = [side_left(&w, b.id, 0), side_left(&w, b.id, 1)];
    let winner = if left[0] == 0 && left[1] > 0 {
        Some(1)
    } else if left[1] == 0 && left[0] > 0 {
        Some(0)
    } else {
        None
    };
    // Survivors go home: patrols again, or raiders.
    let ships = crate::fp::map_vals(w.ships, |_, s| {
        if s.fleet.is_some_and(|(id, _)| id == b.id) {
            let brain = match s.brain {
                Brain::Escort { .. } => s.brain.clone(),
                _ if s.faction.is_pirate() => Brain::Pirate { lurk: s.body.pos, until: 0.0 },
                _ => Brain::Patrol { waypoint: s.body.pos, until: 0.0 },
            };
            Ship { fleet: None, brain, ..s }
        } else {
            s
        }
    });
    let w = World { ships, battles: w.battles.without(&b.id), ..w };
    // DECISION choosing-sides [deliberate]: You pick a side in a battle just by killing the other side's ships; each kill pays a combat bounty from your side. If your side wins, you get 1,500 cr plus 900 per kill and +10 standing (rippled). (tweaks: fleets.battle.victory_*)
    //   why: joining a battle needs no menu or commitment.
    // The player sided with whoever's enemies they killed.
    let t = crate::tweak::tweaks();
    let &BattleTweaks { victory_pay, victory_pay_per_kill, victory_standing, wreck_site_losses, .. } = &t.fleets.battle;
    let ally = if b.player_kills[1] > b.player_kills[0] { Some(0) } else if b.player_kills[0] > 0 { Some(1) } else { None };
    let w = match (winner, ally) {
        (Some(win), Some(a)) if win == a => {
            let f = b.sides[a];
            let pay = victory_pay as i64 + victory_pay_per_kill as i64 * (b.player_kills[0] + b.player_kills[1]) as i64;
            let w = super::combat::rep_ripple(w, f, victory_standing).credit(pay);
            super::fleets::affinity(w, "ally").note(format!("Victory! {} thanks you for standing with them: {} cr and their favour.", f.name(), pay), GOOD)
        }
        (Some(win), _) => {
            let msg = format!("The battle in {} is over: {} holds the field.", w.sys(b.system).name, b.sides[win].name());
            w.note(msg, NEWS)
        }
        (None, _) => {
            let msg = format!("The fleets in {} break off.", w.sys(b.system).name);
            w.note(msg, NEWS)
        }
    };
    // DECISION battle-wreckage [inferred]: A battle with at least four losses leaves a wreckage site behind to salvage. (tweak: fleets.battle.wreck_site_losses)
    // What's left of the dead becomes a salvage field.
    if b.losses[0] + b.losses[1] >= wreck_site_losses {
        super::sites::spawn_site(w, b.system, SiteKind::Wrecks, Some(b.pos))
    } else {
        w
    }
}

pub fn battles(w: World, dt: f32) -> World {
    let every = crate::tweak::tweaks().fleets.battle.every;
    let t = w.timers.battle + dt;
    let w = if t >= every && w.battles.is_empty() {
        start_battle(World { timers: Timers { battle: 0.0, ..w.timers }, ..w })
    } else {
        World { timers: Timers { battle: t.min(every), ..w.timers }, ..w }
    };
    let over: Vec<Battle> = w.battles.values().filter(|b| w.time > b.ends || side_left(&w, b.id, 0) == 0 || side_left(&w, b.id, 1) == 0).cloned().collect();
    over.iter().fold(w, end_battle)
}

/// Bookkeeping when any ship dies: battle losses and combat pay, wingmen
/// knocked out.
pub fn on_ship_lost(w: World, s: &Ship, by: Id) -> World {
    let w = match s.fleet {
        Some((bid, side)) if w.battles.contains_key(&bid) => {
            let by_player = by == w.player.ship;
            let w = World {
                battles: crate::fp::update(w.battles, &bid, |b| {
                    let mut b = b;
                    b.losses[side as usize] += 1;
                    if by_player {
                        b.player_kills[side as usize] += 1;
                    }
                    b
                }),
                ..w
            };
            if by_player {
                let payer = w.battles[&bid].sides[1 - side as usize];
                let t = crate::tweak::tweaks();
                let pay = (s.stats().price / t.fleets.battle.bounty_divisor as i64).max(t.fleets.battle.bounty_min as i64);
                w.credit(pay).note(format!("{} pays a combat bounty: {} cr.", payer.short(), pay), Vec3::new(1.0, 0.85, 0.4))
            } else {
                w
            }
        }
        _ => w,
    };
    if !s.wing {
        return w;
    }
    let t = w.time;
    let name = s.name.clone();
    // DECISION wingmen-eject [deliberate]: Wingmen never die: when their ship is destroyed they eject, and they relaunch beside you 0.4 game days later. (tweak: fleets.wing.relaunch_days)
    //   why: companions you've built affinity with shouldn't be lost to one bad fight.
    let wingmen = w.player.wingmen.iter().map(|m| if m.ship == Some(s.id) { Wingman { ship: None, down_until: t + day_length() * crate::tweak::tweaks().fleets.wing.relaunch_days as f64, ..m.clone() } } else { m.clone() }).collect();
    w.with_player(|p| Player { wingmen, ..p }).note(format!("{} ejects! They'll be back in the fight before long.", name), Vec3::new(1.0, 0.6, 0.4))
}

// ---- wingmen --------------------------------------------------------------------------

// DECISION wingman-hiring [inferred]: Each station offers two pilots a day (pure in station and day), flying fighters or gunships built by the station's faction (independent ships at pirate stations). They start with 0 to 30 affinity. (tweaks: fleets.wing)
/// Pilots looking for a berth on your wing. Pure in (station, day).
pub fn candidates(w: &World, station: Id) -> Vec<Wingman> {
    let Some(st) = w.stations.get(&station) else { return vec![] };
    let mut g = Gen::seeded(station as u64 * 977 + w.day() as u64 * 7_919 + 5);
    let builder = if st.faction.is_pirate() || !st.faction.get().builds(Role::Fighter) { INDEPENDENT } else { st.faction };
    let generation = w.generation();
    let t = crate::tweak::tweaks();
    let &WingTweaks { candidates, start_affinity, wage_base, wage_step, .. } = &t.fleets.wing;
    (0..candidates)
        .map(|_| {
            let persona = *g.pick(&[Persona::Mercenary, Persona::Idealist, Persona::Scavenger]);
            let role = *g.pick(&[Role::Fighter, Role::Fighter, Role::Gunship]);
            let tier = g.int(0, 1) as u8;
            let design = *g.pick(&catalog(builder, if builder.get().builds(role) { role } else { Role::Courier }, tier, generation, 3));
            Wingman { name: names::person(&mut g).into(), persona, design, ship: None, affinity: g.range(0.0, start_affinity), down_until: 0.0, wage: wage_base as i64 + g.int(0, 4) as i64 * wage_step as i64 }
        })
        .filter(|c| !w.player.wingmen.iter().any(|m| m.name == c.name))
        .collect()
}

// DECISION two-wingmen [default]: At most two wingmen. Hiring costs a sixth of their ship's price plus 1,000 cr, and they draw 120 to 280 cr a day. (tweaks: fleets.wing)
pub fn hiring_fee(m: &Wingman) -> i64 {
    let t = crate::tweak::tweaks();
    super::design::Design::of(m.design).hull.price / t.fleets.wing.fee_divisor as i64 + t.fleets.wing.fee_base as i64
}

pub fn hire(w: World, station: Id, name: &str) -> World {
    let Some(m) = candidates(&w, station).into_iter().find(|c| &*c.name == name) else { return w };
    if w.player.wingmen.len() >= crate::tweak::tweaks().fleets.wing.max {
        return w.note("Your wing is full.", Vec3::new(1.0, 0.5, 0.4));
    }
    let fee = hiring_fee(&m);
    if w.player.credits < fee {
        return w.note("You can't cover their signing fee.", Vec3::new(1.0, 0.5, 0.4));
    }
    let msg = format!("{} ({}) joins your wing in a {}.", m.name, m.persona.name(), super::design::Design::of(m.design).title());
    w.credit(-fee)
        .with_player(|p| {
            let mut wingmen = p.wingmen.clone();
            wingmen.push(m);
            Player { wingmen, ..p }
        })
        .note(msg, Vec3::new(0.6, 0.9, 1.0))
}

pub fn dismiss(w: World, name: &str) -> World {
    let ship = w.player.wingmen.iter().find(|m| &*m.name == name).and_then(|m| m.ship);
    let wingmen = w.player.wingmen.iter().filter(|m| &*m.name != name).cloned().collect();
    let ships = match ship {
        Some(id) => w.ships.without(&id),
        None => w.ships,
    };
    World { ships, ..w }.with_player(|p| Player { wingmen, ..p }).note(format!("{} peels off and heads for the nearest bar.", name), Vec3::new(0.8, 0.8, 0.8))
}

/// Bring wingmen in `from` along to `pos` in `to` (gates, acceleration gates).
pub fn follow(w: World, from: SysId, to: SysId, pos: Vec3, rot: Quat) -> World {
    let gap = crate::tweak::tweaks().fleets.wing.gate_spacing;
    let ids: Vec<Id> = w.player.wingmen.iter().filter_map(|m| m.ship).collect();
    ids.into_iter().enumerate().fold(w, |w, (i, id)| {
        if w.ships.get(&id).is_none_or(|s| s.system != from) {
            return w;
        }
        let at = pos + rot * slot(i, gap);
        w.with_ship(id, |s| Ship { system: to, body: Body { pos: at, rot, vel: Vec3::ZERO, spin: Vec3::ZERO }, ..s })
    })
}

// DECISION wingmen-keep-up [inferred]: Wingmen launch around you when you undock, and any left behind (in another system, or more than 30 km away) are teleported back into formation. (tweak: fleets.wing.straggle)
//   why: no babysitting companions across the map.
/// Keep wingmen flying: launch them when they're fit and you're out, and
/// let stragglers catch up.
fn wing_upkeep(w: World) -> World {
    if w.view.mode != Mode::Flight {
        return w;
    }
    let Some(me) = w.player_ship().cloned() else { return w };
    let pid = me.id;
    let now = w.time;
    let t = crate::tweak::tweaks();
    let &WingTweaks { straggle, launch_spread, launch_flash_time, launch_flash_size, .. } = &t.fleets.wing;
    let list: Vec<(usize, Wingman)> = w.player.wingmen.iter().cloned().enumerate().collect();
    list.into_iter().fold(w, |w, (i, m)| {
        let slot_i = slot(i, spacing(me.stats().radius));
        match m.ship.and_then(|id| w.ships.get(&id).cloned()) {
            Some(s) if s.system != me.system || s.body.pos.distance(me.body.pos) > straggle => {
                let at = me.body.pos + me.body.rot * slot_i;
                w.with_ship(s.id, |s| Ship { system: me.system, body: Body { pos: at, rot: me.body.rot, vel: me.body.vel, spin: Vec3::ZERO }, ..s })
            }
            Some(_) => w,
            None if now >= m.down_until => {
                let (id, w) = w.fresh_id();
                let at = me.body.pos + me.body.rot * slot_i * launch_spread;
                let s = Ship { wing: true, faction: INDEPENDENT, credits: 0, ..new_ship(id, &m.name, m.design, me.system, Body::at(at, me.body.rot), Brain::Escort { leader: pid, slot: slot_i }) };
                let wingmen = w.player.wingmen.iter().map(|x| if x.name == m.name { Wingman { ship: Some(id), ..x.clone() } } else { x.clone() }).collect();
                let w = World { ships: w.ships.update(id, s), ..w }.with_player(|p| Player { wingmen, ..p });
                events::apply(w, fx(me.system, FxKind::Flash, at, Vec3::ZERO, launch_flash_time, launch_flash_size, Vec3::new(0.5, 0.8, 1.0)))
            }
            None => w,
        }
    })
}

// DECISION persona-reactions [inferred]: Mercenaries like kills on pirates and enemies, cracked caches and winning with allies. Idealists like killing pirates and defending allies, and hate killing innocents (-15). Scavengers like salvage and cracked caches (+6), and dislike killing innocents. At -100 affinity a wingman quits. (tweaks: fleets.wing.reaction)
/// How a persona takes something the player did.
fn reaction(r: &ReactionTweaks, p: Persona, what: &str) -> f32 {
    match (p, what) {
        (Persona::Mercenary, "pirate" | "enemy") => r.mercenary_kill,
        (Persona::Mercenary, "ally") => r.mercenary_ally,
        (Persona::Mercenary, "crack") => r.mercenary_crack,
        (Persona::Idealist, "pirate") => r.idealist_pirate,
        (Persona::Idealist, "ally" | "defend") => r.idealist_ally,
        (Persona::Idealist, "innocent") => r.idealist_innocent,
        (Persona::Scavenger, "salvage") => r.scavenger_salvage,
        (Persona::Scavenger, "crack") => r.scavenger_crack,
        (Persona::Scavenger, "innocent") => r.scavenger_innocent,
        (_, "innocent") => r.innocent,
        (_, "defend") => r.defend,
        _ => 0.0,
    }
}

/// Wingmen react to what the player just did.
pub fn affinity(w: World, what: &str) -> World {
    if w.player.wingmen.is_empty() {
        return w;
    }
    let t = crate::tweak::tweaks();
    let r = &t.fleets.wing.reaction;
    let mut notes = vec![];
    let wingmen = w
        .player
        .wingmen
        .iter()
        .map(|m| {
            let d = reaction(r, m.persona, what);
            let a = (m.affinity + d).clamp(-100.0, 100.0);
            if m.affinity < 100.0 && a >= 100.0 {
                notes.push((format!("{} trusts you completely. Perk: {}.", m.name, m.persona.perk()), Vec3::new(1.0, 0.85, 0.3)));
            } else if d >= r.remark {
                notes.push((format!("{} liked that.", m.name), Vec3::new(0.6, 1.0, 0.7)));
            } else if d <= -r.remark {
                notes.push((format!("{} disliked that.", m.name), Vec3::new(1.0, 0.5, 0.4)));
            }
            if a <= -100.0 && m.affinity > -100.0 {
                notes.push((format!("{} has had enough of you and leaves your wing.", m.name), Vec3::new(1.0, 0.4, 0.3)));
            }
            Wingman { affinity: a, ..m.clone() }
        })
        .collect::<Vec<_>>();
    let quitters: Vec<Rc<str>> = wingmen.iter().filter(|m| m.affinity <= -100.0).map(|m| m.name.clone()).collect();
    let w = w.with_player(|p| Player { wingmen, ..p });
    let w = quitters.iter().fold(w, |w, n| dismiss(w, n));
    notes.into_iter().fold(w, |w, (t, c)| w.note(t, c))
}

// ---- raids -----------------------------------------------------------------------------

// DECISION facility-raids [inferred]: Raids send a squad of 2 or 3 pirate fighters and gunships at one of your working facilities from 3.5 km out, one raid at a time. (tweaks: fleets.raid)
fn raid(w: World) -> World {
    let targets: Vec<Facility> = w.facilities.values().filter(|f| f.health > 0.0).cloned().collect();
    if targets.is_empty() || w.ships.values().any(|s| matches!(s.brain, Brain::Raider { .. })) {
        return w;
    }
    let t = crate::tweak::tweaks();
    let RaidTweaks { size_min, size_max, distance, flatness, .. } = t.fleets.raid;
    let generation = w.generation();
    let galaxy = w.galaxy.clone();
    let ((f, dir, designs), w) = w.roll(|g| {
        let f = g.pick(&targets).clone();
        let pirates = galaxy.pirates_near(f.system);
        let n = g.int(size_min, size_max);
        let designs: Vec<DesignKey> = (0..n).map(|_| pick_design(g, pirates, &[Role::Fighter, Role::Gunship], &[0, 1], generation)).collect();
        (f, g.unit_vec3() * Vec3::new(1.0, flatness, 1.0), designs)
    });
    let at = f.pos + dir.normalize_or_zero() * distance;
    let rot = Quat::from_rotation_arc(Vec3::NEG_Z, (f.pos - at).normalize_or_zero());
    let (w, _) = squad(w, f.system, at, rot, designs[0], &designs[1..], Brain::Raider { facility: f.id }, None);
    // Escorts raid too, rather than just flying formation.
    let raiders: Vec<Id> = w.ships.values().filter(|s| matches!(s.brain, Brain::Escort { .. }) && s.body.pos.distance(at) < 800.0 && s.system == f.system).map(|s| s.id).collect();
    let w = raiders.into_iter().fold(w, |w, id| w.with_ship(id, |s| Ship { brain: Brain::Raider { facility: f.id }, ..s }));
    let st = w.stations.get(&f.station).map_or("?".into(), |s| s.name.to_string());
    let msg = format!("RAID! Pirates are hitting your {} at {} ({}). Defend it!", f.kind.name(), st, w.sys(f.system).name);
    w.note(msg, Vec3::new(1.0, 0.45, 0.35))
}

// DECISION turret-defence [inferred]: Facility turrets fire twice a second at raiders and anything hostile to the player within 1.6 km, doing 9 energy damage per turret level. (tweaks: fleets.raid.turret_*)
/// Facility turrets: point defence against anything hostile close by.
fn defences(w: World) -> World {
    let t = crate::tweak::tweaks();
    let RaidTweaks { turret_range, turret_speed, turret_ttl, turret_damage, turret_muzzle, .. } = t.fleets.raid;
    let shots: Vec<Projectile> = w
        .facilities
        .values()
        .filter(|f| f.defense > 0 && f.health > 0.0)
        .filter_map(|f| {
            let target = crate::fp::min_by_f32(w.ships.values().filter(|s| s.system == f.system && (matches!(s.brain, Brain::Raider { .. }) || super::combat::hostile_to_player(&w, s.faction)) && s.body.pos.distance(f.pos) < turret_range), |s| s.body.pos.distance(f.pos))?;
            let lead = target.body.pos + target.body.vel * (target.body.pos.distance(f.pos) / turret_speed);
            let dir = (lead - f.pos).normalize_or_zero();
            Some(Projectile { system: f.system, pos: f.pos + dir * turret_muzzle, vel: dir * turret_speed, ttl: turret_ttl, damage: turret_damage * f.defense as f32, dtype: DamageType::Energy, owner: f.id, color: Vec3::new(0.5, 1.0, 0.6), kind: ProjectileKind::Bolt, seek: None, fx: None })
        })
        .collect();
    let mut w = w;
    w.projectiles.extend(shots);
    w
}

pub fn tick(w: World, dt: f32) -> World {
    let RaidTweaks { every, turret_rate, .. } = crate::tweak::tweaks().fleets.raid;
    let t = w.timers.raid + dt;
    let w = if t >= every { raid(World { timers: Timers { raid: 0.0, ..w.timers }, ..w }) } else { World { timers: Timers { raid: t, ..w.timers }, ..w } };
    // Turrets cycle twice a second (tweak: fleets.raid.turret_rate).
    let volley = (w.time * turret_rate as f64).floor() != ((w.time - dt as f64) * turret_rate as f64).floor();
    w.pipe(|w| battles(w, dt)).pipe(wing_upkeep).pipe_if(volley, defences)
}
