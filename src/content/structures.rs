//! Stations, gates, player facilities, asteroids.

use crate::geom::noise::fbm3;
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, GlowKind::*, Model, Part};
use crate::rng::Gen;
use crate::sim::data::{Commodity, FacilityKind, FactionId, StationKind};
use crate::sim::world::CacheKind;
use glam::{vec3, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

// DECISION lamp-palette [default]: A faction's running-light colour is snapped to one of four lamp materials (white, amber, red, cyan) for station lights.
/// The lamp material closest to a faction's running-light colour.
pub fn lamp(f: FactionId) -> Mat {
    let c = f.get().lamp;
    let (mx, mn) = (c.max_element(), c.min_element());
    if mx - mn < 0.25 {
        LampWhite
    } else if c.x >= c.y && c.x >= c.z {
        if c.y > c.x * 0.55 { LampAmber } else { LampRed }
    } else if c.y > c.z * 1.2 && c.x > c.z {
        LampAmber
    } else {
        LampCyan
    }
}

pub fn station(kind: StationKind, f: FactionId) -> Model {
    super::stations::station(kind, f)
}

trait PipeModel: Sized {
    fn pipe(self, f: impl FnOnce(Self) -> Self) -> Self {
        f(self)
    }
}
impl PipeModel for Model {}

// DECISION fixed-props [inferred]: Gates, acceleration gates, caches, facilities and cargo pods are hand-built props, the same in every galaxy.
//   why: they're interface landmarks and should read the same everywhere.
pub fn gate() -> Model {
    Model::new()
        .bone(0, Vec3::ZERO)
        .with_all((0..12).map(|i| {
            let a0 = i as f32 / 12.0 * TAU;
            part(Shape::ring_segment(80.0, 100.0, 16.0, a0, a0 + TAU / 12.0 * 0.94), if i % 3 == 0 { Hazard } else { DarkPlate })
        }))
        .with_all((0..8).map(|i| {
            let a0 = i as f32 / 8.0 * TAU;
            part(Shape::ring_segment(62.0, 72.0, 6.0, a0, a0 + TAU / 8.0 * 0.7), Chrome).on(1)
        }))
        .with(part(Shape::cylinder(24, 60.0, 0.6), GateCore))
        .with_all((0..4).map(|i| {
            let a = i as f32 / 4.0 * TAU + 0.4;
            part(Shape::cuboid(12.0, 30.0, 22.0).rot_z(a).at(vec3(a.sin(), -a.cos(), 0.0) * -104.0), Plate)
        }))
        .pipe(|m| (0..4).fold(m, |m, i| {
            let a = i as f32 / 4.0 * TAU;
            m.glow(glow(Blink, vec3(a.cos(), a.sin(), 0.0) * 100.0, Vec3::new(0.7, 0.5, 1.0), 8.0))
        }))
}

/// An acceleration gate: a compact ring that flings ships into deadspace.
pub fn accel_gate() -> Model {
    let cyan = Vec3::new(0.4, 0.9, 1.0);
    Model::new()
        .bone(0, Vec3::ZERO)
        .with_all((0..10).map(|i| {
            let a0 = i as f32 / 10.0 * TAU;
            part(Shape::ring_segment(34.0, 44.0, 9.0, a0, a0 + TAU / 10.0 * 0.9), if i % 2 == 0 { Hazard } else { Gunmetal })
        }))
        .with_all((0..6).map(|i| {
            let a0 = i as f32 / 6.0 * TAU;
            part(Shape::ring_segment(27.0, 31.0, 4.0, a0, a0 + TAU / 6.0 * 0.6), Chrome).on(1)
        }))
        .with(part(Shape::cylinder(20, 26.0, 0.4), EngineCold))
        .with_all([-1.0, 1.0].map(|k| part(Shape::chamfered(8.0, 20.0, 14.0, 2.0).at_xyz(k * 50.0, 0.0, 0.0), DarkPlate)))
        .glow(glow(Steady, Vec3::ZERO, cyan, 30.0))
        .glow(glow(Blink, Vec3::new(50.0, 12.0, 0.0), cyan, 4.0))
        .glow(glow(Blink, Vec3::new(-50.0, 12.0, 0.0), cyan, 4.0))
}

/// Things to crack open: relic monoliths, data cores, strongboxes, hulks.
pub fn cache(kind: CacheKind) -> Model {
    match kind {
        CacheKind::Relic => Model::new()
            .with(part(Shape::gem(6, 6.0, 30.0, 0.5).rot_x(FRAC_PI_2), CrystalRock).sharp())
            .with_all([-1.0, 1.0].map(|k| part(Shape::cuboid(3.0, 22.0, 10.0).at_xyz(k * 8.0, -2.0, 0.0), Brass)))
            .with(part(Shape::cylinder(8, 10.0, 3.0).rot_x(FRAC_PI_2).at_xyz(0.0, -14.0, 0.0), Gunmetal))
            .glow(glow(Steady, Vec3::ZERO, Vec3::new(0.7, 0.5, 1.0), 12.0)),
        CacheKind::Data => Model::new()
            .with(part(Shape::chamfered(12.0, 12.0, 12.0, 2.0), DarkPlate).layer(crate::gfx::model::Layer::strip(LampCyan, Vec3::Y).facing(crate::gfx::model::Facing::Side).band(0.3, 0.7).pitch(1.2)))
            .with(part(Shape::cylinder(6, 0.5, 14.0).rot_x(FRAC_PI_2).at_xyz(0.0, 12.0, 0.0), Chrome))
            .glow(glow(Blink, Vec3::new(0.0, 19.0, 0.0), Vec3::new(0.4, 0.9, 1.0), 3.0)),
        CacheKind::Strongbox => Model::new()
            .with(part(Shape::chamfered(16.0, 10.0, 12.0, 2.0), Hazard))
            .with(part(Shape::cuboid(16.5, 2.0, 12.5).at_xyz(0.0, 2.0, 0.0), DarkPlate))
            .glow(glow(Blink, Vec3::new(0.0, 7.0, 0.0), Vec3::new(1.0, 0.8, 0.3), 2.5)),
        CacheKind::Hulk => {
            let mut g = Gen::seeded(77);
            Model::new()
                .with_all((0..7).map(|i| {
                    let s = vec3(g.range(8.0, 26.0), g.range(4.0, 12.0), g.range(10.0, 40.0));
                    part(Shape::cuboid(s.x, s.y, s.z).rot_y(g.range(-0.6, 0.6)).rot_z(g.range(-0.4, 0.4)).at(g.unit_vec3() * g.range(0.0, 14.0)), [Hull, Rust, DarkPlate][i % 3])
                }))
                .with(part(Shape::cylinder(10, 7.0, 20.0).rot_y(0.7).at_xyz(10.0, -4.0, 12.0), Rust))
        }
    }
}

pub fn facility(kind: FacilityKind) -> Model {
    let base = Model::new().with(part(Shape::cuboid(14.0, 6.0, 14.0), Plate)).with(part(Shape::cuboid(30.0, 0.6, 9.0).at_xyz(0.0, 4.0, 0.0), Solar));
    match kind {
        FacilityKind::MiningRig => base
            .with(part(Shape::cylinder(6, 1.2, 26.0).rot_x(FRAC_PI_2).at_xyz(0.0, -14.0, 0.0), Hazard))
            .with(part(Shape::cone(6, 3.0, 6.0).rot_x(-FRAC_PI_2).at_xyz(0.0, -29.0, 0.0), Chrome)),
        FacilityKind::IceHarvester => base.with_all([-8.0, 8.0].map(|x| part(Shape::sphere(24, 6.0).at_xyz(x, -6.0, 0.0), Chrome))),
        FacilityKind::Hydroponics => base.with(part(Shape::sphere(40, 10.0).scale(vec3(1.0, 0.6, 1.0)).at_xyz(0.0, -5.0, 0.0), Glass)),
        FacilityKind::Smelter => base.with(part(Shape::cuboid(10.0, 10.0, 10.0).at_xyz(0.0, -7.0, 0.0), Rust)).with(part(Shape::cuboid(4.0, 2.0, 10.5).at_xyz(0.0, -4.0, 0.0), EngineHot)),
        FacilityKind::FabLab => base.with(part(Shape::cuboid(12.0, 10.0, 12.0).at_xyz(0.0, -7.0, 0.0), Windows)),
    }
    .glow(glow(Blink, vec3(0.0, 8.0, 0.0), Vec3::new(0.4, 1.0, 0.6), 2.5))
}

// DECISION asteroid-shapes [inferred]: Asteroids are one to three noise-displaced lumps fused together, in rock, ore rock, ice or crystal by what they hold.
//   why: you can tell what a rock holds by looking at it.
/// Unit-radius asteroid; one to three lumpy hulls fused together.
pub fn asteroid(variant: u8, ore: Commodity) -> Model {
    let mut g = Gen::seeded(variant as u64 * 7 + 1);
    let mat = match ore {
        Commodity::Ice => IceRock,
        Commodity::Crystal => CrystalRock,
        _ if variant % 2 == 0 => OreRock,
        _ => Rock,
    };
    let seed = variant as u64;
    let lumps = 1 + (variant % 3) as usize;
    let parts: Vec<Part> = (0..lumps)
        .map(|i| {
            let r = if i == 0 { 1.0 } else { g.range(0.4, 0.7) };
            let off = if i == 0 { Vec3::ZERO } else { g.unit_vec3() * 0.6 };
            let stretch = vec3(g.range(0.8, 1.3), g.range(0.6, 1.0), g.range(0.8, 1.3));
            let shape = Shape::sphere(160, r).displace(|n| (fbm3(n * 2.0, 4, seed + i as u64) - 0.5) * 0.7 + (fbm3(n * 6.0, 2, seed + 50) - 0.5) * 0.12);
            part(shape.jitter(&mut g, 0.02 * r).scale(stretch).at(off), mat).uv(14.0).soft()
        })
        .collect();
    Model::new().with_all(parts)
}

// DECISION debris-scenery [deliberate]: Asteroid fields are filled out with clusters of 44 small rocks baked into one model each; they're scenery only and can't be mined.
//   why: a dense field without a draw call per pebble.
/// A drifting cluster of small rocks and gravel, baked as one model so an
/// asteroid field can be dense without a draw call per pebble. Purely
/// scenery: the minable asteroids are separate.
pub fn debris(variant: u8) -> Model {
    let mut g = Gen::seeded(variant as u64 * 31 + 5);
    let seed = 1000 + variant as u64 * 17;
    let rocks: Vec<Part> = (0..44)
        .map(|i| {
            let big = g.chance(0.12);
            let r = g.range(0.8, 4.5) * if big { 2.2 } else { 1.0 };
            let at = g.unit_vec3() * g.range(10.0, 170.0) * vec3(1.0, 0.35, 1.0);
            let stretch = vec3(g.range(0.7, 1.3), g.range(0.5, 0.9), g.range(0.7, 1.3));
            let mat = *g.pick(&[Rock, Rock, Rock, OreRock, IceRock]);
            let s = seed + i as u64;
            let n = if big { 48 } else { 20 };
            let shape = Shape::sphere(n, r).displace(move |q| (fbm3(q * 2.0, 3, s) - 0.5) * 0.8).scale(stretch).rot_y(g.range(0.0, 6.0)).at(at);
            part(shape, mat).uv(14.0 / r.max(1.0)).soft()
        })
        .collect();
    Model::new().with_all(rocks)
}

/// A jettisoned cargo pod: hazard-striped canister with a beacon.
pub fn pod() -> Model {
    Model::new()
        .with(part(Shape::cylinder(8, 1.6, 4.0).rot_x(std::f32::consts::FRAC_PI_2), Hazard))
        .with(part(Shape::cylinder(8, 1.75, 0.6).rot_x(std::f32::consts::FRAC_PI_2).at_xyz(0.0, 1.6, 0.0), DarkPlate))
        .with(part(Shape::cylinder(8, 1.75, 0.6).rot_x(std::f32::consts::FRAC_PI_2).at_xyz(0.0, -1.6, 0.0), DarkPlate))
        .glow(glow(Blink, Vec3::new(0.0, 2.3, 0.0), Vec3::new(1.0, 0.8, 0.3), 1.6))
        .rounded(0.4)
}
