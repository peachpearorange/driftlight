//! Stations, gates, player facilities, asteroids.

use crate::geom::noise::fbm3;
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use super::greeble::{greeble_all, Greebles};
use crate::gfx::model::{glow, part, Facing, GlowKind::*, Layer, Model, Part};
use crate::rng::Gen;
use crate::sim::data::{Commodity, FacilityKind, FactionId, StationKind};
use glam::{vec3, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

const AMBER: Vec3 = Vec3::new(1.0, 0.75, 0.35);
const RED: Vec3 = Vec3::new(1.0, 0.25, 0.2);
const CYAN: Vec3 = Vec3::new(0.4, 0.9, 1.0);

/// A ring of `n` box segments in the XZ plane, on `bone`.
fn ring(n: usize, r_in: f32, r_out: f32, thick: f32, mat: impl Fn(usize) -> Mat, bone: u8) -> Vec<Part> {
    (0..n)
        .map(|i| {
            let a0 = i as f32 / n as f32 * TAU;
            let a1 = (i as f32 + 0.92) / n as f32 * TAU;
            part(Shape::ring_segment(r_in, r_out, thick, a0, a1).rot_x(FRAC_PI_2), mat(i)).on(bone)
        })
        .collect()
}

fn around(n: usize, r: f32, y: f32) -> impl Iterator<Item = (f32, Vec3)> {
    (0..n).map(move |i| {
        let a = i as f32 / n as f32 * TAU;
        (a, vec3(a.cos() * r, y, a.sin() * r))
    })
}

fn blinkers(m: Model, n: usize, r: f32, y: f32, color: Vec3) -> Model {
    around(n, r, y).fold(m, |m, (_, p)| m.glow(glow(Blink, p, color, 4.0)))
}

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

/// The livery pattern a faction paints its structures in.
fn pattern(f: FactionId) -> u8 {
    f.get().pattern
}

/// Rows of windows wrapping round a vertical cylinder or ring.
fn windows_around(rows: u32, lo: f32, hi: f32, seed: f32) -> Layer {
    Layer::windows(Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(lo, hi).rows(rows).pitch(1.25).glow(2.2).seed(seed)
}

/// A dashed light strip round the middle of a vertical part.
fn strip_around(f: FactionId, lo: f32, hi: f32) -> Layer {
    Layer::strip(lamp(f), Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(lo, hi).pitch(5.0)
}

/// Dashed lights along the sides of a horizontal beam.
fn strip_sides(f: FactionId) -> Layer {
    Layer::strip(lamp(f), Vec3::Y).facing(Facing::Side).band(0.4, 0.6).pitch(4.0)
}

/// How a station's habitat ring is fitted out.
#[derive(Clone, Copy)]
struct RingFit {
    hull: Mat,
    /// Window rows on the walls (0 = none).
    rows: u32,
    greebles: f32,
}

/// Every station shares a spine: hub tower, rotating habitat ring, spokes,
/// docking arm. Detail comes from layers (windows, lights) and greebles.
fn spine(f: FactionId, fit: RingFit) -> Model {
    let pipe_x = |a: f32| Shape::cylinder(8, 1.1, 62.0).rot_y(FRAC_PI_2 - a);
    let hub = vec![
        part(Shape::cylinder(16, 16.0, 70.0).rot_x(FRAC_PI_2), Hull).layer(windows_around(22, 0.08, 0.92, 1.0)),
        part(Shape::cylinder(16, 22.0, 12.0).rot_x(FRAC_PI_2).at_xyz(0.0, 20.0, 0.0), Livery(pattern(f))).layer(strip_around(f, 0.4, 0.6)),
        part(Shape::cylinder(16, 22.0, 12.0).rot_x(FRAC_PI_2).at_xyz(0.0, -20.0, 0.0), Trim(pattern(f))).layer(strip_around(f, 0.4, 0.6)),
        // Command deck and spire.
        part(Shape::frustum(16, 9.0, 15.0, 14.0).rot_x(FRAC_PI_2).at_xyz(0.0, 42.0, 0.0), Hull),
        part(Shape::cylinder(16, 11.0, 5.0).rot_x(FRAC_PI_2).at_xyz(0.0, 51.0, 0.0), DarkPlate).layer(windows_around(2, 0.15, 0.85, 2.0)),
        part(Shape::cone(12, 9.0, 16.0).rot_x(FRAC_PI_2).at_xyz(0.0, 61.0, 0.0), Hull),
        part(Shape::cylinder(6, 1.2, 40.0).rot_x(FRAC_PI_2).at_xyz(0.0, 84.0, 0.0), Chrome),
        // Lower stem down to the service bay.
        part(Shape::frustum(16, 15.0, 9.0, 16.0).rot_x(FRAC_PI_2).at_xyz(0.0, -43.0, 0.0), Hull),
        part(Shape::cylinder(12, 10.0, 6.0).rot_x(FRAC_PI_2).at_xyz(0.0, -54.0, 0.0), DarkPlate).layer(strip_around(f, 0.3, 0.7)),
    ];
    let hub = greeble_all(hub, Greebles::new(1.6, 4.0, 11).facing(Facing::Caps));
    let ring_parts: Vec<Part> = (0..16)
        .map(|i| {
            let a0 = i as f32 / 16.0 * TAU;
            let a1 = (i as f32 + 0.9) / 16.0 * TAU;
            let shape = Shape::ring_segment(82.0, 96.0, 14.0, a0, a1).rot_x(FRAC_PI_2);
            let p = if i % 4 == 0 {
                part(shape, Livery(pattern(f))).layer(strip_around(f, 0.42, 0.58))
            } else if fit.rows > 0 {
                part(shape, fit.hull).layer(windows_around(fit.rows, 0.14, 0.86, 10.0 + i as f32))
            } else {
                part(shape, fit.hull)
            };
            p.on(1)
        })
        .collect();
    let ring_parts = greeble_all(ring_parts, Greebles::new(1.8, fit.greebles, 21).facing(Facing::Caps));
    // Joints bridging the gaps between ring segments.
    let joints = (0..16).map(|i| {
        let a = (i as f32 + 0.95) / 16.0 * TAU;
        part(Shape::cuboid(18.0, 10.0, 5.0).rot_y(-a).at(vec3(a.cos(), 0.0, a.sin()) * 89.0), DarkPlate).on(1)
    });
    let spokes = around(4, 50.0, 0.0).flat_map(|(a, _)| {
        let dir = vec3(a.cos(), 0.0, a.sin());
        [
            part(Shape::cuboid(64.0, 4.0, 5.0).rot_y(-a).at(dir * 50.0), Hull).layer(strip_sides(f)).on(1),
            part(pipe_x(a).at(dir * 50.0 + Vec3::Y * 4.5), Chrome).on(1),
            part(pipe_x(a).at(dir * 50.0 - Vec3::Y * 4.5), Chrome).on(1),
        ]
    });
    let m = Model::new()
        .bone(0, Vec3::ZERO)
        .with_all(hub)
        .with_all(ring_parts)
        .with_all(joints)
        .with_all(spokes)
        // Docking arm with a lit approach.
        .with(part(Shape::cuboid(8.0, 8.0, 60.0).at_xyz(0.0, -6.0, 50.0), Hull).layer(Layer::strip(lamp(f), Vec3::Y).facing(Facing::Side).band(0.15, 0.3).pitch(3.0)))
        .with(part(Shape::cuboid(14.0, 12.0, 10.0).at_xyz(0.0, -6.0, 82.0), DarkPlate).layer(Layer::overlay(Hazard, Vec3::Z).band(0.55, 1.0).facing(Facing::Any)))
        .glow(glow(Steady, vec3(0.0, -6.0, 88.0), CYAN, 8.0))
        .glow(glow(Blink, vec3(0.0, 104.0, 0.0), RED, 6.0));
    blinkers(m, 8, 96.0, 8.0, AMBER)
}

pub fn station(kind: StationKind, f: FactionId) -> Model {
    let fac = f.get();
    station_parts(kind, f).liveried(fac.paint, fac.trim)
}

fn station_parts(kind: StationKind, f: FactionId) -> Model {
    let habitat = RingFit { hull: Hull, rows: 6, greebles: 2.5 };
    match kind {
        StationKind::Hub => spine(f, habitat).with_all(around(3, 0.0, 0.0).map(|(a, _)| part(Shape::cuboid(70.0, 1.0, 22.0).rot_y(a).at_xyz(0.0, -38.0, 0.0), Solar))),
        StationKind::Refinery => {
            let tanks = around(4, 34.0, -30.0).map(|(_, p)| part(Shape::sphere(40, 13.0).at(p), Copper).smooth());
            let feeds = around(4, 17.0, -30.0).map(|(a, p)| part(Shape::cylinder(8, 2.0, 22.0).rot_y(FRAC_PI_2 - a).at(p), Chrome));
            let stacks = around(3, 28.0, 30.0).flat_map(|(_, p)| {
                [part(Shape::cylinder(8, 3.0, 30.0).rot_x(FRAC_PI_2).at(p), Rust), part(Shape::cylinder(8, 3.4, 2.0).rot_x(FRAC_PI_2).at(p + Vec3::Y * 15.0), EngineHot)]
            });
            spine(f, RingFit { hull: DarkPlate, rows: 2, greebles: 5.0 })
                .with_all(tanks)
                .with_all(feeds)
                .with_all(stacks)
                .glows_symmetric([glow(Steady, vec3(28.0, 46.0, 0.0), Vec3::new(1.0, 0.5, 0.2), 6.0)])
        }
        StationKind::Shipyard => spine(f, habitat)
            .with_all((0..6).flat_map(|i| {
                let z = -40.0 - i as f32 * 14.0;
                let pillar = |x: f32| part(Shape::cuboid(3.0, 60.0, 3.0).at_xyz(x, 0.0, z), Hull).layer(Layer::overlay(Hazard, Vec3::Y).band(0.0, 0.12).facing(Facing::Any));
                [pillar(-30.0), pillar(30.0), part(Shape::cuboid(60.0, 2.0, 2.0).at_xyz(0.0, 30.0, z), DarkPlate).layer(strip_sides(f))]
            }))
            .with_all(greeble_all(vec![part(Shape::cuboid(18.0, 12.0, 55.0).taper(0.6).at_xyz(0.0, 0.0, -75.0), Plate)], Greebles::new(1.2, 6.0, 5)))
            .glow(glow(Steady, vec3(0.0, 0.0, -75.0), Vec3::new(1.0, 0.9, 0.6), 10.0)),
        StationKind::Farm => spine(f, RingFit { hull: Glass, rows: 0, greebles: 0.0 }).with_all(ring(12, 104.0, 126.0, 6.0, |_| Solar, 1)),
        StationKind::Foundry => {
            let blocks = around(3, 36.0, -26.0).map(|(a, p)| part(Shape::cuboid(26.0, 26.0, 26.0).rot_y(a).at(p), Rust));
            spine(f, RingFit { hull: DarkPlate, rows: 2, greebles: 5.0 })
                .with_all(greeble_all(blocks.collect(), Greebles::new(1.6, 5.0, 9).facing(Facing::Side)))
                .with_all(around(3, 36.0, -26.0).map(|(a, p)| part(Shape::cuboid(12.0, 4.0, 27.0).rot_y(a).at(p + Vec3::Y * 12.0), EngineHot)))
                .glows_symmetric([glow(Steady, vec3(36.0, -12.0, 0.0), Vec3::new(1.0, 0.5, 0.15), 14.0)])
        }
        StationKind::Outpost => {
            let core = vec![
                part(Shape::cylinder(8, 14.0, 40.0).rot_x(FRAC_PI_2), Rust),
                part(Shape::cuboid(60.0, 8.0, 8.0), Hull).layer(strip_sides(f)),
                part(Shape::cuboid(8.0, 8.0, 60.0), Hull).layer(strip_sides(f)),
            ];
            let pods = around(4, 34.0, 0.0).map(|(_, p)| part(Shape::cuboid(14.0, 14.0, 14.0).at(p), Livery(pattern(f))).layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.2, 0.8).rows(4).pitch(1.3).seed(p.x + p.z)));
            Model::new()
                .with_all(greeble_all(core, Greebles::new(1.2, 5.0, 3)))
                .with_all(pods)
                .with(part(Shape::cone(8, 10.0, 30.0).rot_x(-FRAC_PI_2).at_xyz(0.0, -36.0, 0.0), Chrome))
                .with(part(Shape::sphere(30, 9.0).scale(vec3(1.0, 0.4, 1.0)).at_xyz(0.0, 24.0, 0.0), GoldFoil))
                .bone(0, Vec3::ZERO)
                .glow(glow(Blink, vec3(0.0, 30.0, 0.0), AMBER, 5.0))
                .pipe(|m| blinkers(m, 4, 42.0, 0.0, AMBER))
        }
        StationKind::Den => {
            let mut g = Gen::seeded(4242);
            let junk: Vec<Part> = (0..14)
                .map(|i| {
                    let s = vec3(g.range(10.0, 34.0), g.range(8.0, 22.0), g.range(10.0, 40.0));
                    let p = g.unit_vec3() * g.range(10.0, 48.0);
                    let mat = [Rust, DarkPlate, Livery(pattern(f)), Trim(pattern(f)), Rust, Hull][i % 6];
                    let pt = part(Shape::cuboid(s.x, s.y, s.z).rot_y(g.range(0.0, 3.0)).rot_x(g.range(-0.4, 0.4)).at(p), mat);
                    if i % 3 == 0 { pt.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.25, 0.75).rows(3).pitch(1.4).seed(i as f32)) } else { pt }
                })
                .collect();
            Model::new()
                .bone(0, Vec3::ZERO)
                .with(part(Shape::sphere(50, 28.0).jitter(&mut g, 6.0), Rock))
                .with_all(greeble_all(junk, Greebles::new(1.5, 3.0, 17)))
                .with(part(Shape::cuboid(12.0, 4.0, 4.0).at_xyz(0.0, 0.0, 60.0), Windows))
                .pipe(|m| blinkers(m, 6, 56.0, 0.0, RED))
        }
    }
}

trait PipeModel: Sized {
    fn pipe(self, f: impl FnOnce(Self) -> Self) -> Self {
        f(self)
    }
}
impl PipeModel for Model {}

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
