//! Stations, gates, player facilities, asteroids.

use crate::geom::noise::fbm3;
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, GlowKind::*, Model, Part};
use crate::rng::Gen;
use crate::sim::data::{Commodity, FacilityKind, StationKind};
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

/// Every station shares a spine: hub, rotating habitat ring, spokes.
fn spine(f: u8, ring_mat: Mat) -> Model {
    let m = Model::new()
        .bone(0, Vec3::ZERO)
        .with(part(Shape::cylinder(12, 16.0, 70.0).rot_x(FRAC_PI_2), Plate))
        .with(part(Shape::cylinder(12, 22.0, 14.0).rot_x(FRAC_PI_2).at_xyz(0.0, 20.0, 0.0), Paint(f)))
        .with(part(Shape::cylinder(12, 22.0, 14.0).rot_x(FRAC_PI_2).at_xyz(0.0, -20.0, 0.0), Accent(f)))
        .with(part(Shape::cone(10, 12.0, 20.0).rot_x(FRAC_PI_2).at_xyz(0.0, 45.0, 0.0), DarkPlate))
        .with(part(Shape::cylinder(6, 1.5, 40.0).rot_x(FRAC_PI_2).at_xyz(0.0, 70.0, 0.0), Chrome))
        .with_all(ring(16, 82.0, 96.0, 14.0, |i| if i % 4 == 0 { Paint(f) } else { ring_mat }, 1))
        .with_all(around(4, 50.0, 0.0).map(|(a, _)| part(Shape::cuboid(64.0, 4.0, 5.0).rot_y(-a).at(vec3(a.cos(), 0.0, a.sin()) * 50.0), DarkPlate).on(1)))
        // Docking arm with a lit approach.
        .with(part(Shape::cuboid(8.0, 8.0, 60.0).at_xyz(0.0, -6.0, 50.0), Grille))
        .with(part(Shape::cuboid(14.0, 12.0, 10.0).at_xyz(0.0, -6.0, 82.0), Hazard))
        .glow(glow(Steady, vec3(0.0, -6.0, 88.0), CYAN, 8.0))
        .glow(glow(Blink, vec3(0.0, 92.0, 0.0), RED, 6.0));
    blinkers(m, 8, 96.0, 8.0, AMBER)
}

pub fn station(kind: StationKind, f: u8) -> Model {
    match kind {
        StationKind::Hub => spine(f, Windows).with_all(around(3, 0.0, 0.0).map(|(a, _)| part(Shape::cuboid(70.0, 1.0, 22.0).rot_y(a).at_xyz(a.cos() * 0.0, -38.0, 0.0), Solar))),
        StationKind::Refinery => spine(f, Plate)
            .with_all(around(4, 34.0, -30.0).map(|(_, p)| part(Shape::sphere(40, 13.0).at(p), Copper)))
            .with_all(around(3, 28.0, 30.0).map(|(_, p)| part(Shape::cylinder(8, 3.0, 30.0).rot_x(FRAC_PI_2).at(p), Rust)))
            .glows_symmetric([glow(Steady, vec3(28.0, 46.0, 0.0), Vec3::new(1.0, 0.5, 0.2), 6.0)]),
        StationKind::Shipyard => spine(f, Windows)
            .with_all((0..6).flat_map(|i| {
                let z = -40.0 - i as f32 * 14.0;
                [
                    part(Shape::cuboid(3.0, 3.0, 3.0).scale(vec3(1.0, 20.0, 1.0)).at_xyz(-30.0, 0.0, z), Hazard),
                    part(Shape::cuboid(3.0, 3.0, 3.0).scale(vec3(1.0, 20.0, 1.0)).at_xyz(30.0, 0.0, z), Hazard),
                    part(Shape::cuboid(60.0, 2.0, 2.0).at_xyz(0.0, 30.0, z), DarkPlate),
                ]
            }))
            .with(part(Shape::cuboid(18.0, 12.0, 55.0).taper(0.6).at_xyz(0.0, 0.0, -75.0), Plate))
            .glow(glow(Steady, vec3(0.0, 0.0, -75.0), Vec3::new(1.0, 0.9, 0.6), 10.0)),
        StationKind::Farm => spine(f, Glass).with_all(ring(12, 104.0, 126.0, 6.0, |_| Solar, 1)),
        StationKind::Foundry => spine(f, DarkPlate)
            .with_all(around(3, 36.0, -26.0).map(|(a, p)| part(Shape::cuboid(26.0, 26.0, 26.0).rot_y(a).at(p), Rust)))
            .with_all(around(3, 36.0, -26.0).map(|(a, p)| part(Shape::cuboid(12.0, 4.0, 27.0).rot_y(a).at(p + Vec3::Y * 12.0), EngineHot)))
            .glows_symmetric([glow(Steady, vec3(36.0, -12.0, 0.0), Vec3::new(1.0, 0.5, 0.15), 14.0)]),
        StationKind::Outpost => Model::new()
            .with(part(Shape::cylinder(8, 14.0, 40.0).rot_x(FRAC_PI_2), Rust))
            .with(part(Shape::cuboid(60.0, 8.0, 8.0), DarkPlate))
            .with(part(Shape::cuboid(8.0, 8.0, 60.0), DarkPlate))
            .with_all(around(4, 34.0, 0.0).map(|(_, p)| part(Shape::cuboid(14.0, 14.0, 14.0).at(p), Paint(f))))
            .with(part(Shape::cone(8, 10.0, 30.0).rot_x(-FRAC_PI_2).at_xyz(0.0, -36.0, 0.0), Chrome))
            .with(part(Shape::sphere(30, 9.0).scale(vec3(1.0, 0.4, 1.0)).at_xyz(0.0, 24.0, 0.0), GoldFoil))
            .bone(0, Vec3::ZERO)
            .glow(glow(Blink, vec3(0.0, 30.0, 0.0), AMBER, 5.0))
            .pipe(|m| blinkers(m, 4, 42.0, 0.0, AMBER)),
        StationKind::Den => {
            let mut g = Gen::seeded(4242);
            let junk: Vec<Part> = (0..14)
                .map(|i| {
                    let s = vec3(g.range(10.0, 34.0), g.range(8.0, 22.0), g.range(10.0, 40.0));
                    let p = g.unit_vec3() * g.range(10.0, 48.0);
                    let mat = [Rust, DarkPlate, Paint(f), Accent(f), Rust, Grille][i % 6];
                    part(Shape::cuboid(s.x, s.y, s.z).rot_y(g.range(0.0, 3.0)).rot_x(g.range(-0.4, 0.4)).at(p), mat)
                })
                .collect();
            Model::new()
                .bone(0, Vec3::ZERO)
                .with(part(Shape::sphere(50, 28.0).jitter(&mut g, 6.0), Rock))
                .with_all(junk)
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
            part(Shape::sphere(48, r).displace(|n| (fbm3(n * 2.0, 3, seed + i as u64) - 0.5) * 0.6).jitter(&mut g, 0.05 * r).scale(stretch).at(off), mat).uv(14.0)
        })
        .collect();
    Model::new().with_all(parts)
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
