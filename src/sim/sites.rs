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
    /// Where sites appear and what they are like.
    pub struct PlaceTweaks {
        /// Nearest a site lies to the star, m.
        distance_min: f32 = 12_000.0,
        /// Farthest a site lies from the star, m.
        distance_max: f32 = 40_000.0,
        /// Most a site sits off the ecliptic, as a share of its distance.
        tilt: f32 = 0.08,
        /// How far a site's pockets lie from it, off the ecliptic, m.
        pocket_distance: f32 = 160_000.0,
        /// Least upward lean of the pocket direction (0 sideways, 1 straight up).
        pocket_rise_min: f32 = 0.5,
        /// Lowest site level.
        level_min: i32 = 1,
        /// Highest site level.
        level_max: i32 = 3,
        /// Weakest signature of a hidden site (stronger scans faster).
        sig_min: f32 = 0.8,
        /// Strongest signature of a hidden site.
        sig_max: f32 = 2.0,
    }
}

crate::tweaks! {
    /// The scanner.
    pub struct ScanTweaks {
        /// Resolve rate per second, at point blank, for signature and scan strength 1.
        rate: f32 = 0.06,
        /// Distance at which the resolve rate halves, m.
        falloff: f32 = 25_000.0,
        /// How far off the scanner's first guess is, m.
        guess_error: f32 = 22_000.0,
        /// Vertical share of the guess's error direction.
        guess_flatness: f32 = 0.2,
        /// Radius of doubt once resolved, m.
        doubt_min: f32 = 2_000.0,
        /// Extra radius of doubt for an unscanned signature, m.
        doubt_range: f32 = 26_000.0,
        /// Seconds between scanner pulses.
        pulse_every: f32 = 2.0,
        /// Scanner pulse flash duration, s.
        pulse_time: f32 = 1.2,
        /// Scanner pulse size, times your hull radius.
        pulse_size: f32 = 12.0,
    }
}

crate::tweaks! {
    /// Guards and caches in sites and their pockets.
    pub struct PocketTweaks {
        /// A site comes alive when you are this close, m.
        wake_range: f32 = 9_000.0,
        /// Credits each guard carries, per site level.
        guard_credits: i32 = 2_000,
        /// Tier of heavy guards.
        heavy_tier: u8 = 2,
        /// Legendary hull multiplier.
        legend_hull: f32 = 2.5,
        /// Legendary flux capacity multiplier.
        legend_flux: f32 = 1.5,
        /// Nearest a guard or cache sits to the pocket centre, m.
        scatter_min: f32 = 300.0,
        /// Farthest a guard or cache sits from the pocket centre, m.
        scatter_max: f32 = 1_400.0,
        /// Vertical share of the scatter.
        scatter_flatness: f32 = 0.3,
        /// Hideout guards besides one per level.
        hideout_guards: usize = 1,
        /// Base guards per pocket besides one per level and one per depth.
        base_guards: usize = 2,
        /// The legendary commander sits this far from the last pocket's centre, m.
        commander_distance: f32 = 600.0,
        /// ...and this far above it, m.
        commander_rise: f32 = 80.0,
        /// The strongbox sits this far from the last pocket's centre, m.
        strongbox_distance: f32 = 900.0,
        /// Ruins caches besides one per level.
        ruins_caches: usize = 2,
        /// Ruins cache scatter, share of the guards' scatter.
        ruins_spread: f32 = 0.8,
        /// Hulks in battle wreckage besides one per level.
        wreck_hulks: usize = 4,
        /// Hulk scatter, share of the guards' scatter.
        wreck_spread: f32 = 1.5,
        /// You arrive this far into a pocket from its centre, m.
        arrive_distance: f32 = 2_200.0,
        /// ...and this far above it, m.
        arrive_rise: f32 = 60.0,
        /// Leaving, you come out this far from the site, m.
        exit_distance: f32 = 600.0,
        /// ...and this far above it, m.
        exit_rise: f32 = 40.0,
        /// Speed you come out of an acceleration gate at, m/s.
        exit_speed: f32 = 30.0,
        /// Acceleration gate flash duration, s.
        gate_flash_time: f32 = 0.8,
        /// Acceleration gate flash size, m.
        gate_flash_size: f32 = 60.0,
    }
}

crate::tweaks! {
    /// What a relic cache holds.
    pub struct RelicTweaks {
        /// Components, as from a hull of this radius per level, m.
        scrap_per_level: f32 = 10.0,
        /// Fewest exotics.
        exotics_min: i32 = 1,
        /// Most exotics, besides one per level.
        exotics_max: i32 = 2,
        /// Fewest optics.
        optics_min: i32 = 1,
        /// Most optics.
        optics_max: i32 = 4,
        /// Least crystal, units.
        crystal_min: i32 = 2,
        /// Most crystal, units.
        crystal_max: i32 = 6,
        /// Least credits per level.
        credits_min: f32 = 300.0,
        /// Most credits per level.
        credits_max: f32 = 900.0,
        /// Chance of a legendary weapon, 0-1.
        legend: f32 = 0.2,
        /// Extra chance of a legendary weapon per level, 0-1.
        legend_per_level: f32 = 0.1,
    }
}

crate::tweaks! {
    /// What a data core holds.
    pub struct DataTweaks {
        /// Fewest circuits.
        circuits_min: i32 = 3,
        /// Most circuits, besides circuits_per_level per level.
        circuits_max: i32 = 6,
        /// Extra most circuits per level.
        circuits_per_level: i32 = 2,
        /// Least electronics, units.
        goods_min: i32 = 2,
        /// Most electronics, units.
        goods_max: i32 = 5,
        /// Least credits per level.
        credits_min: f32 = 1_200.0,
        /// Most credits per level.
        credits_max: f32 = 3_500.0,
    }
}

crate::tweaks! {
    /// What a strongbox holds.
    pub struct StrongboxTweaks {
        /// Least munitions, units.
        goods_min: i32 = 2,
        /// Most munitions, units.
        goods_max: i32 = 6,
        /// Components, as from a hull of this radius per level, m.
        scrap_per_level: f32 = 8.0,
        /// Least credits per level.
        credits_min: f32 = 1_500.0,
        /// Most credits per level.
        credits_max: f32 = 4_000.0,
        /// Chance of a legendary weapon per level, 0-1.
        legend_per_level: f32 = 0.15,
    }
}

crate::tweaks! {
    /// What a wrecked hulk holds.
    pub struct HulkTweaks {
        /// Least salvaged goods, units.
        goods_min: i32 = 2,
        /// Most salvaged goods, units.
        goods_max: i32 = 8,
        /// Components, as from a hull of this radius, m...
        scrap: f32 = 30.0,
        /// ...plus this per level, m.
        scrap_per_level: f32 = 10.0,
        /// Component richness multiplier.
        richness: f32 = 1.5,
        /// Chance of a legendary weapon, 0-1.
        legend: f32 = 0.04,
    }
}

crate::tweaks! {
    /// What cracked caches spill.
    pub struct LootTweaks {
        /// How long a cracked cache's pod lasts, s.
        pod_lifetime: f32 = 600.0,
        /// Opening flash duration, s.
        flash_time: f32 = 0.6,
        /// Opening flash size, m.
        flash_size: f32 = 30.0,
        relic: RelicTweaks,
        data: DataTweaks,
        strongbox: StrongboxTweaks,
        hulk: HulkTweaks,
    }
}

crate::tweaks! {
    /// Cracking caches.
    pub struct CrackTweaks {
        /// Slack beyond cache range before cracking stops, m.
        range_slack: f32 = 40.0,
        /// Fastest you can drift and keep cracking, m/s.
        still_speed: f32 = 45.0,
        /// Cracking speed bonus per engineer skill level.
        engineer_bonus: f32 = 0.15,
        /// Seconds to cut into a hulk.
        hulk_time: f32 = 10.0,
        /// Seconds to break open a strongbox.
        strongbox_time: f32 = 8.0,
        /// Seconds to crack a relic or data cache...
        secure_time: f32 = 12.0,
        /// ...plus this per level.
        secure_time_per_level: f32 = 5.0,
        /// Security spikes per second (relic and data caches).
        spike_rate: f32 = 0.35,
        /// Least integrity a spike takes, 0-1.
        spike_min: f32 = 0.08,
        /// Most integrity a spike takes, 0-1.
        spike_max: f32 = 0.22,
        /// Size of the explosion when a cache slags itself, m.
        purge_size: f32 = 20.0,
        /// Spike spark duration, s.
        spark_time: f32 = 0.4,
        /// Spike spark size, m.
        spark_size: f32 = 12.0,
    }
}

// DECISION site-lifetime [inferred]: Sites last about three game days (give or take 30%), but never vanish while you're in or near them; a cleared site fades within half a day. (tweaks: sites.life_*, sites.keep_near, sites.cleared_days)
//   why: the map refreshes, and sites don't disappear mid-run.
crate::tweaks! {
    pub struct Tweaks {
        /// Seconds between restocking and retiring sites.
        tick: f32 = 20.0,
        /// How long a site lingers before the galaxy forgets it, game days.
        life_days: f32 = 3.0,
        /// Shortest lifetime, share of life_days.
        life_min: f32 = 0.7,
        /// Longest lifetime, share of life_days.
        life_max: f32 = 1.3,
        /// A stale site stays while you're within this of it, m.
        keep_near: f32 = 10_000.0,
        /// A cleared site fades within this, game days.
        cleared_days: f32 = 0.5,
        place: PlaceTweaks,
        scan: ScanTweaks,
        pocket: PocketTweaks,
        loot: LootTweaks,
        crack: CrackTweaks,
    }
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
// DECISION site-placement [inferred]: Sites lie 12 to 40 km from the star, are held by whichever pirates raid that system, and have a level from 1 to 3. Their pockets lie 160 km off the ecliptic. (tweaks: sites.place)
pub fn spawn_site(w: World, sys: SysId, kind: SiteKind, at: Option<Vec3>) -> World {
    let (id, w) = w.fresh_id();
    let faction = w.galaxy.pirates_near(sys);
    let now = w.time;
    let t = crate::tweak::tweaks();
    let PlaceTweaks { distance_min, distance_max, tilt, pocket_distance, pocket_rise_min, level_min, level_max, sig_min, sig_max } = t.sites.place;
    let Tweaks { life_days, life_min, life_max, .. } = t.sites;
    let (site, w) = w.roll(|g| {
        let a = g.range(0.0, std::f32::consts::TAU);
        let pos = at.unwrap_or_else(|| Vec3::new(a.cos(), g.range(-tilt, tilt), a.sin()) * g.range(distance_min, distance_max));
        let up = Vec3::new(g.range(-1.0, 1.0), g.range(pocket_rise_min, 1.0), g.range(-1.0, 1.0)).normalize();
        Site {
            id,
            system: sys,
            kind,
            name: site_name(g, kind).into(),
            pos,
            faction,
            level: g.int(level_min, level_max) as u8,
            sig: if kind.hidden() { g.range(sig_min, sig_max) } else { 0.0 },
            scan: if kind.hidden() { 0.0 } else { 1.0 },
            pocket: up * pocket_distance,
            spawned: 0,
            cleared: 0,
            expires: now + day_length() * life_days as f64 * g.range(life_min, life_max) as f64,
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
    let keep_near = crate::tweak::tweaks().sites.keep_near;
    let here = w.player_ship().map(|s| (s.system, s.body.pos));
    let inside = |s: &Site| here.is_some_and(|(sys, p)| sys == s.system && (s.room_at(p).is_some() || s.pos.distance(p) < keep_near));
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

// DECISION scanning [deliberate]: Holding the scanner resolves every signature in the system at once, faster the closer you are. The HUD shows a fuzzy circle that starts up to 22 km off and shrinks as the scan converges, so you triangulate by flying toward it. (tweaks: sites.scan)
//   why: scanning is a flying activity, not a minigame.
/// How long a full resolve takes at range `d` with strength `k`: seconds.
pub fn scan_rate(sig: f32, d: f32, k: f32) -> f32 {
    let t = crate::tweak::tweaks();
    k * t.sites.scan.rate / (sig * (1.0 + d / t.sites.scan.falloff))
}

/// The scanner's best guess at where `s` is: a point that converges on the
/// truth as the scan firms up, and the radius of doubt around it.
pub fn estimate(s: &Site) -> (Vec3, f32) {
    let t = crate::tweak::tweaks();
    let ScanTweaks { guess_error, guess_flatness, doubt_min, doubt_range, .. } = t.sites.scan;
    let doubt = (1.0 - s.scan).clamp(0.0, 1.0);
    let h = |k: i64| crate::rng::hash01(s.id as u64, k, 77, 0) * 2.0 - 1.0;
    let off = Vec3::new(h(0), h(1) * guess_flatness, h(2)).normalize_or_zero();
    (s.pos + off * doubt * guess_error, doubt_min + doubt * doubt_range)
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
    let ScanTweaks { pulse_every, pulse_time, pulse_size, .. } = crate::tweak::tweaks().sites.scan;
    let pulse = (w.time / pulse_every as f64).fract() < (dt as f64 / pulse_every as f64);
    let w = w.pipe_if(pulse, |w| events::apply(w, fx(me.system, FxKind::Flash, me.body.pos, Vec3::ZERO, pulse_time, me.stats().radius * pulse_size, Vec3::new(0.3, 0.6, 1.0))));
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
    let tier = if heavy { crate::tweak::tweaks().sites.pocket.heavy_tier } else { *g.pick(&[0u8, 1, 1]) };
    *g.pick(&catalog(f, role, tier, generation, 3))
}

// DECISION legendary-ships [deliberate]: Legendary ships have 2.5x hull and 1.5x flux capacity, and every gun carries the same legendary effect. (tweaks: sites.pocket.legend_hull, sites.pocket.legend_flux)
/// Make `s` a legendary: tougher, legendary guns, a star on the name.
pub fn legendary(s: Ship, fx_: LegendFx) -> Ship {
    let t = crate::tweak::tweaks();
    let fit = ShipStats { hull: s.fit.hull * t.sites.pocket.legend_hull, flux_cap: s.fit.flux_cap * t.sites.pocket.legend_flux, ..s.fit };
    let mounts = s.mounts.iter().map(|m| Mount { legend: Some(fx_), ..*m }).collect();
    Ship { hull: fit.hull, fit, mounts, legend: Some(Legend { fx: fx_, mutated: false }), ..s }
}

fn add_guard(w: World, site: &Site, post: Vec3, heavy: bool, legend: bool) -> World {
    let (id, w) = w.fresh_id();
    let generation = w.generation();
    let ((design, name, yaw, fx_), w) = w.roll(|g| (guard_design(g, site.faction, generation, heavy), names::ship(g), g.range(0.0, 6.28), *g.pick(&LegendFx::ALL)));
    let s = new_ship(id, &name, design, site.system, Body::at(post, Quat::from_rotation_y(yaw)), Brain::Guard { site: site.id, post });
    let s = Ship { credits: crate::tweak::tweaks().sites.pocket.guard_credits as i64 * site.level as i64, ..s };
    let s = if legend { legendary(s, fx_) } else { s };
    World { ships: w.ships.update(id, s), ..w }
}

fn add_cache(w: World, site: &Site, kind: CacheKind, pos: Vec3) -> World {
    let (id, w) = w.fresh_id();
    let c = Cache { id, system: site.system, site: Some(site.id), kind, pos, level: site.level, progress: 0.0, integrity: 1.0 };
    World { caches: w.caches.update(id, c), ..w }
}

// DECISION site-contents [inferred]: Hideouts hold 1 + level guards and a strongbox. Base pockets hold 2 + level + depth guards, getting heavier deeper in, and the last holds a legendary commander and his strongbox. Ruins hold a few guards and relic and data caches; battle wreckage holds 4 + level hulks. (tweaks: sites.pocket)
/// Populate pocket `k` of a gated site (or, for open sites, the site itself).
fn populate(w: World, site: &Site, k: u8) -> World {
    let t = crate::tweak::tweaks();
    let p = &t.sites.pocket;
    let centre = if site.kind.rooms() > 0 { site.room_centre(k) } else { site.pos };
    let (offsets, w) = w.roll(|g| (0..12).map(|_| g.unit_vec3() * Vec3::new(1.0, p.scatter_flatness, 1.0) * g.range(p.scatter_min, p.scatter_max)).collect::<Vec<_>>());
    // Tuned-up counts reuse spots rather than run off the end.
    let spot = |i: usize| offsets[i % offsets.len()];
    let lvl = site.level as usize;
    let last = k + 1 == site.kind.rooms();
    let w = match site.kind {
        SiteKind::Hideout => {
            let w = (0..p.hideout_guards + lvl).fold(w, |w, i| add_guard(w, site, centre + spot(i), i == 0 && lvl == 3, false));
            add_cache(w, site, CacheKind::Strongbox, centre)
        }
        SiteKind::Base => {
            let n = p.base_guards + lvl + k as usize;
            let w = (0..n).fold(w, |w, i| add_guard(w, site, centre + spot(i), i < k as usize, false));
            if last {
                let w = add_guard(w, site, centre + Vec3::new(0.0, p.commander_rise, -p.commander_distance), true, true);
                add_cache(w, site, CacheKind::Strongbox, centre + Vec3::new(0.0, 0.0, -p.strongbox_distance))
            } else {
                w
            }
        }
        SiteKind::Ruins => {
            let w = (0..lvl).fold(w, |w, i| add_guard(w, site, centre + spot(i), false, false));
            (0..p.ruins_caches + lvl).fold(w, |w, i| add_cache(w, site, if i % 2 == 0 { CacheKind::Relic } else { CacheKind::Data }, centre + spot(6 + i) * p.ruins_spread))
        }
        SiteKind::Wrecks => (0..p.wreck_hulks + lvl).fold(w, |w, i| add_cache(w, site, CacheKind::Hulk, centre + spot(i) * p.wreck_spread)),
    };
    let id = site.id;
    World { sites: crate::fp::update(w.sites, &id, |s| Site { spawned: s.spawned.max(k + 1), ..s }), ..w }
}

/// Are the guards of pocket `k` all dead?
pub fn room_clear(w: &World, site: &Site, k: u8) -> bool {
    !w.ships.values().any(|s| matches!(s.brain, Brain::Guard { site: id, .. } if id == site.id) && site.room_at(s.body.pos) == Some(k))
}

// DECISION lazy-sites [inferred]: A site's guards and caches only appear when the player comes within 9 km or enters its pocket. (tweak: sites.pocket.wake_range)
//   why: no cost for sites nobody visits.
/// Open sites come alive as the player arrives.
fn wake(w: World) -> World {
    let Some(me) = w.player_ship().cloned() else { return w };
    let wake_range = crate::tweak::tweaks().sites.pocket.wake_range;
    let near: Vec<Site> = w.sites.values().filter(|s| s.system == me.system && s.kind.rooms() == 0 && s.spawned == 0 && s.found() && s.pos.distance(me.body.pos) < wake_range).cloned().collect();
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
    let t = crate::tweak::tweaks();
    let PocketTweaks { arrive_distance, arrive_rise, exit_distance, exit_rise, exit_speed, gate_flash_time, gate_flash_size, .. } = t.sites.pocket;
    let (dest, rot) = match next {
        Some(k) => (site.room_centre(k) + Vec3::new(0.0, arrive_rise, arrive_distance), Quat::IDENTITY),
        None => (site.pos + Vec3::new(0.0, exit_rise, exit_distance), Quat::IDENTITY),
    };
    let pid = w.player.ship;
    let sys = site.system;
    let from_pos = w.player_ship().map_or(dest, |s| s.body.pos);
    let w = events::apply(w, fx(sys, FxKind::Flash, from_pos, Vec3::ZERO, gate_flash_time, gate_flash_size, Vec3::new(0.5, 0.9, 1.0)));
    let w = w.with_ship(pid, |s| Ship { body: Body { pos: dest, rot, vel: rot * Vec3::NEG_Z * exit_speed, spin: Vec3::ZERO }, ..s });
    let w = super::fleets::follow(w, sys, sys, dest, rot);
    let w = events::apply(w, fx(sys, FxKind::Flash, dest, Vec3::ZERO, gate_flash_time, gate_flash_size, Vec3::new(0.5, 0.9, 1.0)));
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

// DECISION cache-loot [inferred]: Relic caches yield exotics, optics, crystal and sometimes a legendary weapon (more likely at higher levels); data cores yield credits, circuits and electronics; strongboxes credits, munitions, components and a level-scaled chance of a legendary; hulks lots of components and rarely a legendary. (tweaks: sites.loot)
fn loot(w: World, c: &Cache) -> World {
    let lvl = c.level as f32;
    let t = crate::tweak::tweaks();
    let LootTweaks { pod_lifetime, flash_time, flash_size, ref relic, ref data, ref strongbox, ref hulk } = t.sites.loot;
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
                let mut s = super::salvage::scrap_from(g, relic.scrap_per_level * lvl, 1.0);
                *s.entry(Scrap::Exotics).or_insert(0) += g.int(relic.exotics_min, relic.exotics_max + c.level as i32) as u32;
                *s.entry(Scrap::Optics).or_insert(0) += g.int(relic.optics_min, relic.optics_max) as u32;
                cargo.insert(Commodity::Crystal, g.int(relic.crystal_min, relic.crystal_max) as u32);
                (cargo, (g.range(relic.credits_min, relic.credits_max) * lvl) as i64, s, legend(g, relic.legend + relic.legend_per_level * lvl))
            }
            CacheKind::Data => {
                let mut s = Parts::new();
                s.insert(Scrap::Circuits, g.int(data.circuits_min, data.circuits_max + data.circuits_per_level * c.level as i32) as u32);
                cargo.insert(Commodity::Electronics, g.int(data.goods_min, data.goods_max) as u32);
                (cargo, (g.range(data.credits_min, data.credits_max) * lvl) as i64, s, Vec::new())
            }
            CacheKind::Strongbox => {
                cargo.insert(Commodity::Munitions, g.int(strongbox.goods_min, strongbox.goods_max) as u32);
                let s = super::salvage::scrap_from(g, strongbox.scrap_per_level * lvl, 1.0);
                (cargo, (g.range(strongbox.credits_min, strongbox.credits_max) * lvl) as i64, s, legend(g, strongbox.legend_per_level * lvl))
            }
            CacheKind::Hulk => {
                cargo.insert(*g.pick(&[Commodity::Alloy, Commodity::Electronics, Commodity::Fuel]), g.int(hulk.goods_min, hulk.goods_max) as u32);
                (cargo, 0, super::salvage::scrap_from(g, hulk.scrap + hulk.scrap_per_level * lvl, hulk.richness), legend(g, hulk.legend))
            }
        }
    });
    let (id, w) = w.fresh_id();
    let pod = Pod { id, system: c.system, pos: c.pos, vel: Vec3::ZERO, cargo, credits, ttl: pod_lifetime, scrap, items };
    let w = World { pods: w.pods.update(id, pod), caches: w.caches.without(&c.id), ..w }.with_player(|p| Player { cracking: None, ..p });
    let w = events::apply(w, fx(c.system, FxKind::Flash, c.pos, Vec3::ZERO, flash_time, flash_size, GOLD));
    super::fleets::affinity(w, "crack").note(format!("The {} is open. Its contents drift free.", c.kind.name()), GOLD)
}

fn crack(w: World, dt: f32) -> World {
    let Some(id) = w.player.cracking else { return w };
    let stop = |w: World, why: &str| w.with_player(|p| Player { cracking: None, ..p }).note(why.to_string(), WARN);
    let Some(c) = w.caches.get(&id).cloned() else { return w.with_player(|p| Player { cracking: None, ..p }) };
    let Some(me) = w.player_ship().cloned() else { return w };
    let t = crate::tweak::tweaks();
    let CrackTweaks { range_slack, still_speed, engineer_bonus, hulk_time, strongbox_time, secure_time, secure_time_per_level, spike_rate, spike_min, spike_max, purge_size, spark_time, spark_size } = t.sites.crack;
    if w.view.mode != Mode::Flight || me.system != c.system || c.pos.distance(me.body.pos) > crate::tweak::tweaks().world.cache_range + me.stats().radius + range_slack {
        return stop(w, "Cracking interrupted: out of range.");
    }
    // DECISION hold-still-to-crack [deliberate]: Cracking a cache needs you to stay within range and almost still. Relic and data caches throw security spikes that wear down integrity, and at zero the contents are destroyed. Analyzers and engineers crack faster and soften the spikes. (tweaks: sites.crack)
    //   why: cracking is a tense pause, best done once the area is clear.
    if me.body.vel.length() > still_speed {
        return stop(w, "Cracking interrupted: hold still.");
    }
    let skill = effective_stats(&w, &me).hack * (1.0 + engineer_bonus * w.player.crew_skill(CrewRole::Engineer));
    let secure = matches!(c.kind, CacheKind::Relic | CacheKind::Data);
    let time = match c.kind {
        CacheKind::Hulk => hulk_time,
        CacheKind::Strongbox => strongbox_time,
        _ => secure_time + secure_time_per_level * c.level as f32,
    };
    let (spike, w) = w.roll(|g| (secure && g.chance(dt * spike_rate)).then(|| g.range(spike_min, spike_max) / skill.sqrt()));
    let progress = c.progress + dt * skill / time;
    let integrity = c.integrity - spike.unwrap_or(0.0);
    if integrity <= 0.0 {
        let w = super::combat::explode(w, c.system, c.pos, purge_size, Vec3::new(0.6, 0.8, 1.0));
        return World { caches: w.caches.without(&id), ..w }.with_player(|p| Player { cracking: None, ..p }).note("Security purge! The cache slags its own contents.", WARN);
    }
    let w = w.pipe_if(spike.is_some(), |w| {
        let w = events::apply(w, fx(c.system, FxKind::Spark, c.pos, Vec3::ZERO, spark_time, spark_size, Vec3::new(0.5, 0.8, 1.0)));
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
    let cleared_days = crate::tweak::tweaks().sites.cleared_days as f64;
    done.into_iter().fold(w, |w, s| {
        let w = World { sites: crate::fp::update(w.sites, &s.id, |x| Site { cleared: 1, expires: x.expires.min(w.time + day_length() * cleared_days), ..x }), ..w };
        let msg = match s.kind {
            SiteKind::Wrecks | SiteKind::Ruins => return w,
            _ => format!("{} is cleared. Crack the strongbox and claim the spoils.", s.name),
        };
        w.note(msg, GOLD)
    })
}

pub fn tick(w: World, dt: f32) -> World {
    let tick = crate::tweak::tweaks().sites.tick;
    let t = w.timers.sites + dt;
    let w = if t >= tick { upkeep(World { timers: Timers { sites: 0.0, ..w.timers }, ..w }) } else { World { timers: Timers { sites: t, ..w.timers }, ..w } };
    w.pipe(|w| scan(w, dt)).pipe(wake).pipe(|w| crack(w, dt)).pipe(completion)
}
