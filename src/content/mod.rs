//! All the things that can be drawn, keyed by value.

pub mod celestial;
pub mod creatures;
pub mod greeble;
pub mod shipgen;
pub mod structures;

use crate::gfx::anim::Pose;
use crate::gfx::model::Model;
use crate::sim::data::{Commodity, FacilityKind, FactionId, ShipClass, StationKind};
use crate::sim::world::{CreatureKind, Galaxy, SysId};
use glam::Quat;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelKey {
    /// (class, faction, hull variant)
    Ship(ShipClass, u8, u8),
    Station(StationKind, u8),
    Gate,
    Facility(FacilityKind),
    Asteroid(u8, Commodity),
    /// Scenery: a cluster of small rocks inside an asteroid field.
    Debris(u8),
    Planet(u8, u8),
    Star(u8),
    Creature(CreatureKind),
    Pod,
}

pub fn build(key: ModelKey, galaxy: &Galaxy) -> Model {
    match key {
        ModelKey::Ship(c, f, v) => shipgen::design(c, FactionId(f), v),
        ModelKey::Station(k, f) => structures::station(k, f).uv_scale(0.4).rounded(2.5),
        ModelKey::Gate => structures::gate().uv_scale(0.5).rounded(2.0),
        ModelKey::Facility(k) => structures::facility(k).rounded(0.8),
        ModelKey::Asteroid(v, ore) => structures::asteroid(v, ore),
        ModelKey::Debris(v) => structures::debris(v),
        ModelKey::Planet(s, i) => celestial::planet(&galaxy.systems[s as usize].planets[i as usize]),
        ModelKey::Star(s) => celestial::star(&galaxy.systems[s as usize].star),
        ModelKey::Creature(CreatureKind::LumenRay) => creatures::lumen_ray().rounded(1.5),
        ModelKey::Creature(CreatureKind::VoidEel) => creatures::void_eel().rounded(1.2),
        ModelKey::Pod => structures::pod(),
    }
}

/// Animation for a model at time `t` (seconds) with per-instance `phase`.
pub fn pose(key: ModelKey, bones: usize, t: f32, phase: f32) -> Pose {
    match key {
        ModelKey::Station(..) => Pose::rest(bones).rotate(1, Quat::from_rotation_y(t * 0.06 + phase)),
        ModelKey::Gate => Pose::rest(bones).rotate(1, Quat::from_rotation_z(t * 0.4)),
        ModelKey::Creature(CreatureKind::LumenRay) => creatures::lumen_ray_pose(phase),
        ModelKey::Creature(CreatureKind::VoidEel) => creatures::void_eel_pose(phase),
        _ => Pose::rest(bones),
    }
}

/// Everything worth admiring, for the showroom. Planets come from `sys`.
pub fn gallery(galaxy: &Galaxy, sys: SysId) -> Vec<(ModelKey, String)> {
    let mut v: Vec<(ModelKey, String)> = vec![
        (ModelKey::Creature(CreatureKind::LumenRay), "Lumen Ray".into()),
        (ModelKey::Creature(CreatureKind::VoidEel), "Void Eel".into()),
    ];
    v.extend(ShipClass::ALL.iter().flat_map(|&c| {
        (0..5u8).flat_map(move |f| (0..shipgen::VARIANTS).map(move |k| (ModelKey::Ship(c, f, k), format!("{} - {} #{}", c.stats().name, FactionId(f).name(), k + 1))))
    }));
    v.extend([StationKind::Hub, StationKind::Refinery, StationKind::Shipyard, StationKind::Farm, StationKind::Foundry, StationKind::Outpost, StationKind::Den].map(|k| (ModelKey::Station(k, 1), k.name().to_string())));
    v.push((ModelKey::Gate, "Jump Gate".into()));
    v.extend(FacilityKind::ALL.map(|k| (ModelKey::Facility(k), k.name().to_string())));
    v.extend([(0, Commodity::Ore), (1, Commodity::Ore), (2, Commodity::Ice), (5, Commodity::Crystal)].map(|(i, c)| (ModelKey::Asteroid(i, c), format!("{} asteroid", c.name()))));
    v.push((ModelKey::Debris(0), "Debris cluster".into()));
    let s = galaxy.sys(sys);
    v.extend(s.planets.iter().enumerate().map(|(i, p)| (ModelKey::Planet(sys.0, i as u8), format!("{} ({:?})", p.name, p.kind))));
    v
}

/// (model scale, viewing distance in radii) for the showroom.
pub fn showroom_scale(key: ModelKey, galaxy: &Galaxy) -> (f32, f32) {
    match key {
        ModelKey::Planet(s, p) => (galaxy.systems[s as usize].planets[p as usize].radius, 3.0),
        ModelKey::Asteroid(..) => (30.0, 3.0),
        ModelKey::Debris(_) => (1.0, 1.1),
        ModelKey::Creature(_) => (1.0, 1.5),
        ModelKey::Ship(..) => (1.0, 1.45),
        _ => (1.0, 2.2),
    }
}
