//! Exploration: anomalies anyone can see, cosmic signatures you must scan
//! down, and the deadspace pockets behind their acceleration gates.
//!
//! Hold the scanner on ([B]) and every unresolved signature in the system
//! firms up — faster the closer you are, so you fly toward the fuzzy circle
//! on the HUD to pin it down (a Survey Scanner doubles the strength). A
//! resolved site can be targeted and flown to like anything else.
//!
//! Pirate bases are three pockets deep. Each acceleration gate stays locked
//! until its pocket is clear, and the last pocket holds a legendary
//! commander and his strongbox. Ruins hold relic and data caches: park
//! beside one and hold [F] to crack it, but security spikes can slag the
//! contents (a Relic Analyzer helps). Battle wreckage is cut apart for
//! components.

use crate::fp::MapExt;
use super::data::*;
use super::design::catalog;
use super::events::{self, fx};
use super::flight::effective_stats;
use super::gen::new_ship;
use super::names;
use super::world::*;
use crate::fp::Pipe;
use crate::rng::Gen;
use glam::{Quat, Vec3};

crate::tweaks! {
    pub struct Tweaks {}
}

const SITE_TICK: f32 = 20.0;
// DECISION site-lifetime [inferred]: Sites last about three game days (give or take 30%), but never vanish while you're in or near them; a cleared site fades within half a day.
//   why: the map refreshes, and sites don't disappear mid-run.
/// How long a site lingers before the galaxy forgets it.
fn site_life() -> f64 {
    day_length() * 3.0
}

const GOLD: Vec3 = Vec3::new(1.0, 0.85, 0.4);
const INFO: Vec3 = Vec3::new(0.7, 0.9, 1.0);
const WARN: Vec3 = Vec3::new(1.0, 0.55, 0.4);

fn site_name(g: &mut Gen, kind: SiteKind) -> String {
    let a = *g.pick(&["Black", "Silent", "Broken", "Hollow", "Drowned", "Burning", "Pale", "Shattered", "Forgotten", "Iron"]);
    let b = match kind {
        SiteKind::Hideout => *g.pick(&["Hideout", "Rendezvous", "Lair", "Nest"]),
        SiteKind::Base => *g.pick(&["Bastion", "Stronghold", "Citadel", "Haven"]),
        SiteKind::Ruins => *g.pick(&["Reliquary", "Vault", "Archive", "Sepulchre"]),
        SiteKind::Wrecks => *g.pick(&["Graveyard", "Wreckfield", "Boneyard"]),
    };
    format!("{a} {b}")
}

/// Add a site of `kind` to `sys`.
// DECISION site-placement [inferred]: Sites lie 12 to 40 km from the star, are held by whichever pirates raid that system, and have a level from 1 to 3. Their pockets lie 160 km off the ecliptic.
pub fn spawn_site(w: World, sys: SysId, kind: SiteKind, at: Option<Vec3>) -> World {
    let (id, w) = w.fresh_id();
    let faction = w.galaxy.pirates_near(sys);
    let now = w.time;
    let (site, w) = w.roll(|g| {
        let a = g.range(0.0, std::f32::consts::TAU);
        let pos = at.unwrap_or_else(|| Vec3::new(a.cos(), g.range(-0.08, 0.08), a.sin()) * g.range(12_000.0, 40_000.0));
        let up = Vec3::new(g.range(-1.0, 1.0), g.range(0.5, 1.0), g.range(-1.0, 1.0)).normalize();
        Site {
            id,
            system: sys,
            kind,
            name: site_name(g, kind).into(),
            pos,
            faction,
            level: g.int(1, 3) as u8,
            sig: if kind.hidden() { g.range(0.8, 2.0) } else { 0.0 },
            scan: if kind.hidden() { 0.0 } else { 1.0 },
            pocket: up * 160_000.0,
            spawned: 0,
            cleared: 0,
            expires: now + site_life() * g.range(0.7, 1.3) as f64,
        }
    });
    let w = World { sites: w.sites.update(id, site.clone()), ..w };
    if !kind.hidden() && w.here() == sys {
        w.note(format!("New anomaly on scan: {} (L{}).", site.name, site.level), INFO)
    } else {
        w
    }
}

// DECISION sites-per-system [inferred]: Every system always has one pirate base and one set of ruins; lawless systems (independent, pirate, or bordering pirate space) also have a hideout. Battle wreckage only appears after fleet battles.
/// What each system should have on offer.
fn wanted(w: &World, sys: &StarSystem) -> Vec<SiteKind> {
    let lawless = sys.owner == INDEPENDENT || sys.owner.is_pirate() || sys.lanes.iter().any(|&l| w.sys(l).owner.is_pirate());
    let mut v = vec![SiteKind::Base, SiteKind::Ruins];
    if lawless {
        v.push(SiteKind::Hideout);
    }
    v
}

/// Stock every system with sites at the dawn of time.
pub fn seed(w: World) -> World {
    upkeep(w)
}

/// Keep every system stocked with sites; retire stale ones.
fn upkeep(w: World) -> World {
    let now = w.time;
    let here = w.player_ship().map(|s| (s.system, s.body.pos));
    let inside = |s: &Site| here.is_some_and(|(sys, p)| sys == s.system && (s.room_at(p).is_some() || s.pos.distance(p) < 10_000.0));
    let stale: Vec<Id> = w.sites.values().filter(|s| s.expires < now && !inside(s)).map(|s| s.id).collect();
    let w = stale.into_iter().fold(w, |w, id| {
        let ships = crate::fp::filter_vals(w.ships, |_, s| !matches!(s.brain, Brain::Guard { site, .. } if site == id));
        let caches = crate::fp::filter_vals(w.caches, |_, c| c.site != Some(id));
        World { sites: w.sites.without(&id), ships, caches, ..w }
    });
    let missing: Vec<(SysId, SiteKind)> = w
        .galaxy
        .systems
        .iter()
        .flat_map(|sys| wanted(&w, sys).into_iter().filter(|k| !w.sites.values().any(|s| s.system == sys.id && s.kind == *k)).map(move |k| (sys.id, k)))
        .collect();
    w.fold_in(missing, |w, (sys, k)| spawn_site(w, sys, k, None))
}

// ---- scanning ------------------------------------------------------------------------

// DECISION scanning [deliberate]: Holding the scanner resolves every signature in the system at once, faster the closer you are. The HUD shows a fuzzy circle that starts up to 22 km off and shrinks as the scan converges, so you triangulate by flying toward it.
//   why: scanning is a flying activity, not a minigame.
/// How long a full resolve takes at range `d` with strength `k`: seconds.
pub fn scan_rate(sig: f32, d: f32, k: f32) -> f32 {
    k * 0.06 / (sig * (1.0 + d / 25_000.0))
}

/// The scanner's best guess at where `s` is: a point that converges on the
/// truth as the scan firms up, and the radius of doubt around it.
pub fn estimate(s: &Site) -> (Vec3, f32) {
    let doubt = (1.0 - s.scan).clamp(0.0, 1.0);
    let h = |k: i64| crate::rng::hash01(s.id as u64, k, 77, 0) * 2.0 - 1.0;
    let off = Vec3::new(h(0), h(1) * 0.2, h(2)).normalize_or_zero();
    (s.pos + off * doubt * 22_000.0, 2_000.0 + doubt * 26_000.0)
}

fn scan(w: World, dt: f32) -> World {
    if !w.view.scanning || w.view.mode != Mode::Flight {
        return w;
    }
    let Some(me) = w.player_ship().cloned() else { return w };
    let k = effective_stats(&w, &me).scan;
    let resolved: Vec<(Id, f32, bool)> = w
        .sites
        .values()
        .filter(|s| s.system == me.system && !s.found())
        .map(|s| {
            let next = (s.scan + scan_rate(s.sig, s.pos.distance(me.body.pos), k) * dt).min(1.0);
            (s.id, next, next >= 1.0)
        })
        .collect();
    let pulse = (w.time * 0.5).fract() < (dt as f64 * 0.5);
    let w = w.pipe_if(pulse, |w| events::apply(w, fx(me.system, FxKind::Flash, me.body.pos, Vec3::ZERO, 1.2, me.stats().radius * 12.0, Vec3::new(0.3, 0.6, 1.0))));
    resolved.into_iter().fold(w, |w, (id, scan, done)| {
        let w = World { sites: crate::fp::update(w.sites, &id, |s| Site { scan, ..s }), ..w };
        if done {
            let s = &w.sites[&id];
            let msg = format!("Signature resolved: {} (L{}). Target it from the contact list.", s.name, s.level);
            w.note(msg, Vec3::new(0.5, 0.9, 1.0))
        } else {
            w
        }
    })
}

// ---- pockets ----------------------------------------------------------------------------

fn guard_design(g: &mut Gen, f: FactionId, generation: u32, heavy: bool) -> DesignKey {
    let role = if heavy { Role::Gunship } else { *g.pick(&[Role::Fighter, Role::Fighter, Role::Gunship, Role::Courier]) };
    let role = if f.get().builds(role) { role } else { Role::Gunship };
    let tier = if heavy { 2 } else { *g.pick(&[0u8, 1, 1]) };
    *g.pick(&catalog(f, role, tier, generation, 3))
}

// DECISION legendary-ships [deliberate]: Legendary ships have 2.5x hull and 1.5x flux capacity, and every gun carries the same legendary effect.
/// Make `s` a legendary: tougher, legendary guns, a star on the name.
pub fn legendary(s: Ship, fx_: LegendFx) -> Ship {
    let fit = ShipStats { hull: s.fit.hull * 2.5, flux_cap: s.fit.flux_cap * 1.5, ..s.fit };
    let mounts = s.mounts.iter().map(|m| Mount { legend: Some(fx_), ..*m }).collect();
    Ship { hull: fit.hull, fit, mounts, legend: Some(Legend { fx: fx_, mutated: false }), ..s }
}

fn add_guard(w: World, site: &Site, post: Vec3, heavy: bool, legend: bool) -> World {
    let (id, w) = w.fresh_id();
    let generation = w.generation();
    let ((design, name, yaw, fx_), w) = w.roll(|g| (guard_design(g, site.faction, generation, heavy), names::ship(g), g.range(0.0, 6.28), *g.pick(&LegendFx::ALL)));
    let s = new_ship(id, &name, design, site.system, Body::at(post, Quat::from_rotation_y(yaw)), Brain::Guard { site: site.id, post });
    let s = Ship { credits: 2_000 * site.level as i64, ..s };
    let s = if legend { legendary(s, fx_) } else { s };
    World { ships: w.ships.update(id, s), ..w }
}

fn add_cache(w: World, site: &Site, kind: CacheKind, pos: Vec3) -> World {
    let (id, w) = w.fresh_id();
    let c = Cache { id, system: site.system, site: Some(site.id), kind, pos, level: site.level, progress: 0.0, integrity: 1.0 };
    World { caches: w.caches.update(id, c), ..w }
}

// DECISION site-contents [inferred]: Hideouts hold 1 + level guards and a strongbox. Base pockets hold 2 + level + depth guards, getting heavier deeper in, and the last holds a legendary commander and his strongbox. Ruins hold a few guards and relic and data caches; battle wreckage holds 4 + level hulks.
/// Populate pocket `k` of a gated site (or, for open sites, the site itself).
fn populate(w: World, site: &Site, k: u8) -> World {
    let centre = if site.kind.rooms() > 0 { site.room_centre(k) } else { site.pos };
    let (offsets, w) = w.roll(|g| (0..12).map(|_| g.unit_vec3() * Vec3::new(1.0, 0.3, 1.0) * g.range(300.0, 1_400.0)).collect::<Vec<_>>());
    let lvl = site.level as usize;
    let last = k + 1 == site.kind.rooms();
    let w = match site.kind {
        SiteKind::Hideout => {
            let w = (0..1 + lvl).fold(w, |w, i| add_guard(w, site, centre + offsets[i], i == 0 && lvl == 3, false));
            add_cache(w, site, CacheKind::Strongbox, centre)
        }
        SiteKind::Base => {
            let n = 2 + lvl + k as usize;
            let w = (0..n).fold(w, |w, i| add_guard(w, site, centre + offsets[i], i < k as usize, false));
            if last {
                let w = add_guard(w, site, centre + Vec3::new(0.0, 80.0, -600.0), true, true);
                add_cache(w, site, CacheKind::Strongbox, centre + Vec3::new(0.0, 0.0, -900.0))
            } else {
                w
            }
        }
        SiteKind::Ruins => {
            let w = (0..lvl).fold(w, |w, i| add_guard(w, site, centre + offsets[i], false, false));
            (0..2 + lvl).fold(w, |w, i| add_cache(w, site, if i % 2 == 0 { CacheKind::Relic } else { CacheKind::Data }, centre + offsets[6 + i] * 0.8))
        }
        SiteKind::Wrecks => (0..4 + lvl).fold(w, |w, i| add_cache(w, site, CacheKind::Hulk, centre + offsets[i] * 1.5)),
    };
    let id = site.id;
    World { sites: crate::fp::update(w.sites, &id, |s| Site { spawned: s.spawned.max(k + 1), ..s }), ..w }
}

/// Are the guards of pocket `k` all dead?
pub fn room_clear(w: &World, site: &Site, k: u8) -> bool {
    !w.ships.values().any(|s| matches!(s.brain, Brain::Guard { site: id, .. } if id == site.id) && site.room_at(s.body.pos) == Some(k))
}

// DECISION lazy-sites [inferred]: A site's guards and caches only appear when the player comes within 9 km or enters its pocket.
//   why: no cost for sites nobody visits.
/// Open sites come alive as the player arrives.
fn wake(w: World) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let near: Vec<Site> = w.sites.values().filter(|s| s.system == me.system && s.kind.rooms() == 0 && s.spawned == 0 && s.found() && s.pos.distance(me.body.pos) < 9_000.0).cloned().collect();
    near.into_iter().fold(w, |w, s| populate(w, &s, 0))
}

/// The acceleration gate the player is sitting at, if any: (site, the
/// pocket it leads out of — `None` for the entrance).
pub fn gate_here(w: &World) -> Option<(Site, Option<u8>)> {
    let me = w.player_ship()?;
    w.sites.values().filter(|s| s.system == me.system && s.kind.rooms() > 0 && s.found()).find_map(|s| {
        if s.pos.distance(me.body.pos) < crate::tweak::tweaks().world.accel_range {
            return Some((s.clone(), None));
        }
        let k = s.room_at(me.body.pos)?;
        (s.exit_gate(k).distance(me.body.pos) < crate::tweak::tweaks().world.accel_range).then(|| (s.clone(), Some(k)))
    })
}

// DECISION locked-pocket-gates [deliberate]: An acceleration gate out of a pocket stays locked until every guard in that pocket is dead. The last pocket's gate leads home.
//   why: each pocket is a fight you must win to go deeper.
/// Ride an acceleration gate (the player and their wingmen).
pub fn accelerate(w: World, site: &Site, from: Option<u8>) -> World {
    let rooms = site.kind.rooms();
    if let Some(k) = from {
        if !room_clear(&w, site, k) {
            return w.note("The gate is locked down. Clear the pocket first.", WARN);
        }
    }
    let next = match from {
        None => Some(0),
        Some(k) if k + 1 < rooms => Some(k + 1),
        _ => None,
    };
    let (dest, rot) = match next {
        Some(k) => (site.room_centre(k) + Vec3::new(0.0, 60.0, 2_200.0), Quat::IDENTITY),
        None => (site.pos + Vec3::new(0.0, 40.0, 600.0), Quat::IDENTITY),
    };
    let pid = w.player.ship;
    let sys = site.system;
    let from_pos = w.player_ship().map_or(dest, |s| s.body.pos);
    let w = events::apply(w, fx(sys, FxKind::Flash, from_pos, Vec3::ZERO, 0.8, 60.0, Vec3::new(0.5, 0.9, 1.0)));
    let w = w.with_ship(pid, |s| Ship { body: Body { pos: dest, rot, vel: rot * Vec3::NEG_Z * 30.0, spin: Vec3::ZERO }, ..s });
    let w = super::fleets::follow(w, sys, sys, dest, rot);
    let w = events::apply(w, fx(sys, FxKind::Flash, dest, Vec3::ZERO, 0.8, 60.0, Vec3::new(0.5, 0.9, 1.0)));
    let w = w.with_view(|v| View { cam: Camera { pos: dest + Vec3::new(0.0, 8.0, 40.0), rot, ..v.cam }, autopilot: false, ..v });
    match next {
        Some(k) => {
            let w = if site.spawned <= k { populate(w, site, k) } else { w };
            let what = if k + 1 == rooms { "the final pocket" } else { "the next pocket" };
            w.note(format!("Acceleration gate engaged: {} of {} ({}/{}).", what, site.name, k + 1, rooms), Vec3::new(0.5, 0.9, 1.0))
        }
        None => w.note(format!("Back in normal space beside {}.", site.name), INFO),
    }
}

// ---- caches ------------------------------------------------------------------------

/// The cache within reach of the player, if any.
pub fn cache_here(w: &World) -> Option<&Cache> {
    let me = w.player_ship()?;
    crate::fp::min_by_f32(w.caches.values().filter(|c| c.system == me.system && c.pos.distance(me.body.pos) < crate::tweak::tweaks().world.cache_range + me.stats().radius), |c| c.pos.distance(me.body.pos))
}

pub fn start_cracking(w: World, id: Id) -> World {
    let Some(c) = w.caches.get(&id) else { return w };
    let verb = match c.kind {
        CacheKind::Hulk => "Cutting into",
        CacheKind::Strongbox => "Breaking open",
        _ => "Cracking",
    };
    let msg = format!("{} the {}. Hold position.", verb, c.kind.name());
    w.with_player(|p| Player { cracking: Some(id), ..p }).note(msg, INFO)
}

// DECISION cache-loot [inferred]: Relic caches yield exotics, optics, crystal and sometimes a legendary weapon (more likely at higher levels); data cores yield credits, circuits and electronics; strongboxes credits, munitions, components and a level-scaled chance of a legendary; hulks lots of components and rarely a legendary.
fn loot(w: World, c: &Cache) -> World {
    let lvl = c.level as f32;
    let ((cargo, credits, scrap, items), w) = w.roll(|g| {
        let mut cargo = Cargo::new();
        let legend = |g: &mut Gen, p: f32| -> Vec<Loot> {
            if g.chance(p) {
                vec![Loot::Weapon { kind: *g.pick(&WeaponKind::legendaries()), legend: Some(*g.pick(&LegendFx::ALL)), tune: None }]
            } else {
                Vec::new()
            }
        };
        match c.kind {
            CacheKind::Relic => {
                let mut s = super::salvage::scrap_from(g, 10.0 * lvl, 1.0);
                *s.entry(Scrap::Exotics).or_insert(0) += g.int(1, 2 + c.level as i32) as u32;
                *s.entry(Scrap::Optics).or_insert(0) += g.int(1, 4) as u32;
                cargo.insert(Commodity::Crystal, g.int(2, 6) as u32);
                (cargo, (g.range(300.0, 900.0) * lvl) as i64, s, legend(g, 0.2 + 0.1 * lvl))
            }
            CacheKind::Data => {
                let mut s = Parts::new();
                s.insert(Scrap::Circuits, g.int(3, 6 + 2 * c.level as i32) as u32);
                cargo.insert(Commodity::Electronics, g.int(2, 5) as u32);
                (cargo, (g.range(1_200.0, 3_500.0) * lvl) as i64, s, Vec::new())
            }
            CacheKind::Strongbox => {
                cargo.insert(Commodity::Munitions, g.int(2, 6) as u32);
                let s = super::salvage::scrap_from(g, 8.0 * lvl, 1.0);
                (cargo, (g.range(1_500.0, 4_000.0) * lvl) as i64, s, legend(g, 0.15 * lvl))
            }
            CacheKind::Hulk => {
                cargo.insert(*g.pick(&[Commodity::Alloy, Commodity::Electronics, Commodity::Fuel]), g.int(2, 8) as u32);
                (cargo, 0, super::salvage::scrap_from(g, 30.0 + 10.0 * lvl, 1.5), legend(g, 0.04))
            }
        }
    });
    let (id, w) = w.fresh_id();
    let pod = Pod { id, system: c.system, pos: c.pos, vel: Vec3::ZERO, cargo, credits, ttl: 600.0, scrap, items };
    let w = World { pods: w.pods.update(id, pod), caches: w.caches.without(&c.id), ..w }.with_player(|p| Player { cracking: None, ..p });
    let w = events::apply(w, fx(c.system, FxKind::Flash, c.pos, Vec3::ZERO, 0.6, 30.0, GOLD));
    super::fleets::affinity(w, "crack").note(format!("The {} is open. Its contents drift free.", c.kind.name()), GOLD)
}

fn crack(w: World, dt: f32) -> World {
    let Some(id) = w.player.cracking else { return w };
    let stop = |w: World, why: &str| w.with_player(|p| Player { cracking: None, ..p }).note(why.to_string(), WARN);
    let Some(c) = w.caches.get(&id).cloned() else { return w.with_player(|p| Player { cracking: None, ..p }) };
    let Some(me) = w.player_ship().cloned() else { return w };
    if w.view.mode != Mode::Flight || me.system != c.system || c.pos.distance(me.body.pos) > crate::tweak::tweaks().world.cache_range + me.stats().radius + 40.0 {
        return stop(w, "Cracking interrupted: out of range.");
    }
    // DECISION hold-still-to-crack [deliberate]: Cracking a cache needs you to stay within range and almost still. Relic and data caches throw security spikes that wear down integrity, and at zero the contents are destroyed. Analyzers and engineers crack faster and soften the spikes.
    //   why: cracking is a tense pause, best done once the area is clear.
    if me.body.vel.length() > 45.0 {
        return stop(w, "Cracking interrupted: hold still.");
    }
    let skill = effective_stats(&w, &me).hack * (1.0 + 0.15 * w.player.crew_skill(CrewRole::Engineer));
    let secure = matches!(c.kind, CacheKind::Relic | CacheKind::Data);
    let time = match c.kind {
        CacheKind::Hulk => 10.0,
        CacheKind::Strongbox => 8.0,
        _ => 12.0 + 5.0 * c.level as f32,
    };
    let (spike, w) = w.roll(|g| (secure && g.chance(dt * 0.35)).then(|| g.range(0.08, 0.22) / skill.sqrt()));
    let progress = c.progress + dt * skill / time;
    let integrity = c.integrity - spike.unwrap_or(0.0);
    if integrity <= 0.0 {
        let w = super::combat::explode(w, c.system, c.pos, 20.0, Vec3::new(0.6, 0.8, 1.0));
        return World { caches: w.caches.without(&id), ..w }.with_player(|p| Player { cracking: None, ..p }).note("Security purge! The cache slags its own contents.", WARN);
    }
    let w = w.pipe_if(spike.is_some(), |w| {
        let w = events::apply(w, fx(c.system, FxKind::Spark, c.pos, Vec3::ZERO, 0.4, 12.0, Vec3::new(0.5, 0.8, 1.0)));
        w.note(format!("Security spike! Cache integrity {:.0}%.", integrity * 100.0), WARN)
    });
    let c = Cache { progress, integrity, ..c };
    if progress >= 1.0 {
        return loot(w, &c);
    }
    World { caches: w.caches.update(id, c), ..w }
}

/// Note a site complete once its last pocket and strongbox are done.
fn completion(w: World) -> World {
    let done: Vec<Site> = w
        .sites
        .values()
        .filter(|s| s.spawned > 0 && s.cleared == 0)
        .filter(|s| {
            let rooms = s.kind.rooms().max(1);
            s.spawned >= rooms && (0..rooms).all(|k| if s.kind.rooms() > 0 { room_clear(&w, s, k) } else { !w.ships.values().any(|x| matches!(x.brain, Brain::Guard { site, .. } if site == s.id)) })
        })
        .cloned()
        .collect();
    done.into_iter().fold(w, |w, s| {
        let w = World { sites: crate::fp::update(w.sites, &s.id, |x| Site { cleared: 1, expires: x.expires.min(w.time + day_length() * 0.5), ..x }), ..w };
        let msg = match s.kind {
            SiteKind::Wrecks | SiteKind::Ruins => return w,
            _ => format!("{} is cleared. Crack the strongbox and claim the spoils.", s.name),
        };
        w.note(msg, GOLD)
    })
}

pub fn tick(w: World, dt: f32) -> World {
    let t = w.timers.sites + dt;
    let w = if t >= SITE_TICK { upkeep(World { timers: Timers { sites: 0.0, ..w.timers }, ..w }) } else { World { timers: Timers { sites: t, ..w.timers }, ..w } };
    w.pipe(|w| scan(w, dt)).pipe(wake).pipe(|w| crack(w, dt)).pipe(completion)
}
