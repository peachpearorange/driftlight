//! All the things that can be drawn, keyed by value.

pub mod celestial;
pub mod creatures;
pub mod fittings;
pub mod greeble;
pub mod hullgen;
pub mod shipgen;
pub mod stations;
pub mod structures;

use crate::gfx::anim::Pose;
use crate::gfx::model::Model;
use crate::sim::data::{Commodity, FacilityKind, FactionId, StationKind};
use crate::sim::design::{catalog, Design, DesignKey, Role};
use crate::sim::world::{CacheKind, CreatureKind, Galaxy, SysId};
use glam::Quat;

crate::tweaks! {
    /// How things turn.
    pub struct SpinTweaks {
        /// Station habitat ring turn rate, radians/s.
        station_ring: f32 = 0.06,
        /// Jump gate halo turn rate, radians/s.
        gate: f32 = 0.4,
        /// Acceleration gate halo turn rate, radians/s.
        accel_gate: f32 = 1.2,
    }
}

crate::tweaks! {
    /// How the showroom frames things.
    pub struct ShowroomTweaks {
        /// Factions from other galaxies in the parade.
        parade: usize = 16,
        /// Asteroids' size in the showroom, m.
        asteroid_scale: f32 = 30.0,
        /// Viewing distance for planets, in radii.
        planet_view: f32 = 3.0,
        /// Viewing distance for asteroids, in radii.
        asteroid_view: f32 = 3.0,
        /// Viewing distance for debris clusters, in radii.
        debris_view: f32 = 1.1,
        /// Viewing distance for creatures, in radii.
        creature_view: f32 = 1.5,
        /// Viewing distance for ships, in radii.
        ship_view: f32 = 1.45,
        /// Viewing distance for everything else, in radii.
        other_view: f32 = 2.2,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        spin: SpinTweaks,
        showroom: ShowroomTweaks,
    }
}

// DECISION models-are-keyed-values [deliberate]: Every drawable thing is named by a small key value (a ship's design key, a station's kind and faction, an asteroid variant), and its model is a pure function of that key.
//   why: models are built once per key and cached, and nothing about them is stored in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelKey {
    /// A generated ship design.
    Ship(DesignKey),
    Station(StationKind, FactionId),
    Gate,
    Facility(FacilityKind),
    Asteroid(u8, Commodity),
    /// Scenery: a cluster of small rocks inside an asteroid field.
    Debris(u8),
    /// A torn-off piece of a ship's hull, about a metre across.
    Scrap(u8),
    Planet(u8, u8),
    Star(u8),
    Creature(CreatureKind),
    Pod,
    BoardingPod,
    AccelGate,
    Cache(CacheKind),
    /// A weapon or module standing on a hull socket.
    Fitting(fittings::Fitting),
}

pub fn build(key: ModelKey, galaxy: &Galaxy) -> Model {
    let t = crate::tweak::tweaks();
    let s = &t.structures;
    match key {
        ModelKey::Ship(k) => hullgen::design(k),
        ModelKey::Station(k, f) => structures::station(k, f).uv_scale(t.stations.uv_scale).rounded(t.stations.rounding),
        ModelKey::Gate => structures::gate().uv_scale(s.gate.uv_scale).rounded(s.gate.rounding),
        ModelKey::Facility(k) => structures::facility(k).rounded(s.facility.rounding),
        ModelKey::Asteroid(v, ore) => structures::asteroid(v, ore),
        ModelKey::Debris(v) => structures::debris(v),
        ModelKey::Scrap(v) => structures::scrap(v).rounded(s.scrap.rounding),
        ModelKey::Planet(s, i) => celestial::planet(&galaxy.systems[s as usize].planets[i as usize]),
        ModelKey::Star(s) => celestial::star(&galaxy.systems[s as usize].star),
        ModelKey::Creature(CreatureKind::LumenRay) => creatures::lumen_ray().rounded(t.creatures.ray.rounding),
        ModelKey::Creature(CreatureKind::VoidEel) => creatures::void_eel().rounded(t.creatures.eel.rounding),
        ModelKey::Pod => structures::pod(),
        ModelKey::BoardingPod => structures::boarding_pod(),
        ModelKey::AccelGate => structures::accel_gate().uv_scale(s.accel_gate.uv_scale).rounded(s.accel_gate.rounding),
        ModelKey::Cache(k) => structures::cache(k).rounded(s.cache.rounding),
        ModelKey::Fitting(f) => fittings::model(f),
    }
}

// DECISION spinning-structures [inferred]: Station rings turn slowly (each at its own phase), jump gate rings turn, and acceleration gates spin three times faster. (Tweaks: content.spin.)
/// Animation for a model at time `t` (seconds) with per-instance `phase`.
pub fn pose(key: ModelKey, bones: usize, t: f32, phase: f32) -> Pose {
    let tw = crate::tweak::tweaks();
    let spin = &tw.content.spin;
    match key {
        ModelKey::Station(..) => Pose::rest(bones).rotate(1, Quat::from_rotation_y(t * spin.station_ring + phase)),
        ModelKey::Gate => Pose::rest(bones).rotate(1, Quat::from_rotation_z(t * spin.gate)),
        ModelKey::AccelGate => Pose::rest(bones).rotate(1, Quat::from_rotation_z(t * spin.accel_gate)),
        ModelKey::Creature(CreatureKind::LumenRay) => creatures::lumen_ray_pose(phase),
        ModelKey::Creature(CreatureKind::VoidEel) => creatures::void_eel_pose(phase),
        _ => Pose::rest(bones),
    }
}

// DECISION showroom-parade [deliberate]: The showroom shows this galaxy's current fleets, then a parade of 16 factions (tweak: content.showroom.parade) from other galaxies, then other factions' stations, gates, caches, facilities, asteroids and every planet in the galaxy.
//   why: shows off how far the generator reaches beyond what one galaxy uses.
/// Everything worth admiring, for the showroom. Planets come from `sys`.
pub fn gallery(galaxy: &Galaxy, sys: SysId) -> Vec<(ModelKey, String)> {
    let mut v: Vec<(ModelKey, String)> = vec![
        (ModelKey::Creature(CreatureKind::LumenRay), "Lumen Ray".into()),
        (ModelKey::Creature(CreatureKind::VoidEel), "Void Eel".into()),
    ];
    // This galaxy's fleets: one current design per faction and role...
    let ship = |k: DesignKey| {
        let d = Design::of(k);
        (ModelKey::Ship(k), format!("{} - {} {} ({})", d.title(), k.faction.short(), d.form.name(), d.motifs.iter().map(|m| m.name()).collect::<Vec<_>>().join(", ")))
    };
    v.extend(galaxy.factions.iter().flat_map(|&f| Role::ALL.into_iter().filter(move |&r| f.get().builds(r)).map(move |r| ship(catalog(f, r, 1, 0, 1)[0]))));
    // ...then a parade from other galaxies: whole line-ups of factions
    // nobody here has met.
    v.extend((0..crate::tweak::tweaks().content.showroom.parade).flat_map(|i| {
        let f = FactionId(1 + (crate::rng::mix64(0x9a4a_de ^ i as u64) % 60_000) as u16);
        Role::ALL.into_iter().filter(move |&r| f.get().builds(r)).enumerate().map(move |(j, r)| ship(DesignKey { faction: f, role: r, tier: (j % 3) as u8, seed: 7 + f.0 as u32 }))
    }));
    let owner = galaxy.factions.first().copied().unwrap_or_default();
    v.extend([StationKind::Hub, StationKind::Refinery, StationKind::Shipyard, StationKind::Farm, StationKind::Foundry, StationKind::Outpost, StationKind::Den].map(|k| (ModelKey::Station(k, owner), k.name().to_string())));
    // Other factions' architecture.
    let kinds = [StationKind::Hub, StationKind::Shipyard, StationKind::Refinery, StationKind::Farm, StationKind::Foundry, StationKind::Hub, StationKind::Shipyard, StationKind::Farm];
    v.extend(kinds.iter().enumerate().map(|(i, &k)| {
        let f = FactionId(1 + (crate::rng::mix64(0x57a7 ^ i as u64) % 60_000) as u16);
        (ModelKey::Station(k, f), format!("{} {} ({})", f.short(), k.name(), f.ethos().name()))
    }));
    v.push((ModelKey::Gate, "Jump Gate".into()));
    v.push((ModelKey::AccelGate, "Acceleration Gate".into()));
    v.push((ModelKey::BoardingPod, "Breacher Pod".into()));
    v.extend([CacheKind::Relic, CacheKind::Data, CacheKind::Strongbox, CacheKind::Hulk].map(|k| (ModelKey::Cache(k), k.name().to_string())));
    v.extend(FacilityKind::ALL.map(|k| (ModelKey::Facility(k), k.name().to_string())));
    v.extend([(0, Commodity::Ore), (1, Commodity::Ore), (2, Commodity::Ice), (5, Commodity::Crystal)].map(|(i, c)| (ModelKey::Asteroid(i, c), format!("{} asteroid", c.name()))));
    v.push((ModelKey::Debris(0), "Debris cluster".into()));
    // Worlds: this system's first, then every other system's.
    let order = std::iter::once(galaxy.sys(sys)).chain(galaxy.systems.iter().filter(|s| s.id != sys));
    v.extend(order.flat_map(|s| s.planets.iter().enumerate().map(move |(i, p)| (ModelKey::Planet(s.id.0, i as u8), format!("{} ({:?})", p.name, p.kind)))));
    v
}

/// (model scale, viewing distance in radii) for the showroom.
pub fn showroom_scale(key: ModelKey, galaxy: &Galaxy) -> (f32, f32) {
    let t = crate::tweak::tweaks();
    let k = &t.content.showroom;
    match key {
        ModelKey::Planet(s, p) => (galaxy.systems[s as usize].planets[p as usize].radius, k.planet_view),
        ModelKey::Asteroid(..) => (k.asteroid_scale, k.asteroid_view),
        ModelKey::Debris(_) => (1.0, k.debris_view),
        ModelKey::Creature(_) => (1.0, k.creature_view),
        ModelKey::Ship(..) => (1.0, k.ship_view),
        _ => (1.0, k.other_view),
    }
}
