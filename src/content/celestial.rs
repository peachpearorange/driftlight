//! Stars and planets: one big faceted hull each, coloured by a spatial
//! field (continents, ice caps, cloud bands) evaluated per face.

use crate::geom::noise::fbm3;
use crate::geom::Shape;
use crate::gfx::materials::Mat;
use crate::gfx::model::{part, Model, Part};
use crate::gfx::texel::hex;
use crate::sim::world::{Planet, PlanetKind, Star};
use glam::{Vec3, Vec4};
use std::f32::consts::{FRAC_PI_2, TAU};

const PLANET_POINTS: usize = 2600;

fn rgb(c: u32) -> Vec3 {
    // Fields work in linear-ish multipliers of an sRGB texture; hex is fine.
    hex(c)
}

fn dry(c: Vec3) -> Vec4 {
    c.extend(0.0)
}

fn wet(c: Vec3) -> Vec4 {
    c.extend(1.0)
}

/// The surface field of a planet: direction (unit) -> tint & wetness.
fn surface(kind: PlanetKind, seed: u64) -> impl Fn(Vec3) -> Vec4 {
    move |p: Vec3| {
        let n = p.normalize_or_zero();
        let h = fbm3(n * 2.2, 5, seed);
        let m = fbm3(n * 4.0 + Vec3::splat(9.0), 3, seed + 1);
        let lat = n.y.abs();
        match kind {
            PlanetKind::Terran | PlanetKind::Ocean => {
                let sea = if kind == PlanetKind::Ocean { 0.56 } else { 0.5 };
                if lat > 0.86 - (h - 0.5) * 0.4 {
                    dry(rgb(0xeef4f8))
                } else if h < sea - 0.06 {
                    wet(rgb(0x173a6e))
                } else if h < sea {
                    wet(rgb(0x24609a))
                } else if h < sea + 0.02 {
                    dry(rgb(0xc9b27a))
                } else if h > 0.68 {
                    dry(rgb(0x8a8078))
                } else if lat < 0.35 && m > 0.5 {
                    dry(rgb(0xb59a55))
                } else {
                    dry(rgb(0x3c7a3a).lerp(rgb(0x2a5a2c), m))
                }
            }
            PlanetKind::Desert => {
                let band = (n.y * 6.0 + h * 4.0).sin() * 0.5 + 0.5;
                dry(rgb(0xc78a4a).lerp(rgb(0xe8c38a), band).lerp(rgb(0x8a4a2a), (h - 0.6).max(0.0) * 3.0))
            }
            PlanetKind::Ice => {
                if h < 0.42 { wet(rgb(0x7fb8d6)) } else { dry(rgb(0xdbeaf2).lerp(rgb(0xffffff), m)) }
            }
            // Black crust over glowing lowland seas (the crack texture's
            // emission is tinted by this, so the seas light up).
            PlanetKind::Lava if h < 0.4 => dry(rgb(0xff5a18).lerp(rgb(0xffb050), m)),
            PlanetKind::Lava => dry(rgb(0x2a2220).lerp(rgb(0x4a3a34), m) * if h > 0.62 { 0.6 } else { 1.0 }),
            PlanetKind::Barren => dry(rgb(0x7a746e).lerp(rgb(0xa8a098), h) * if m > 0.62 { 0.7 } else { 1.0 }),
            PlanetKind::Gas => {
                // Zonal bands of different widths, sheared by turbulence that
                // grows towards the band edges, plus a big storm oval.
                let palettes = [
                    [0xe8d2b0, 0xc79a6a, 0x8a5a3a, 0xf2e6d0],
                    [0xb8d2ec, 0x6f95c4, 0x2f4f86, 0xe2eef8],
                    [0xe6dca8, 0xb89a5a, 0x6e5a32, 0xf4eed2],
                    [0xdcb8e6, 0x9a6ab8, 0x4e3478, 0xf0e2f4],
                ];
                let pal = palettes[(seed % palettes.len() as u64) as usize].map(rgb);
                let turb = fbm3(n * Vec3::new(3.0, 9.0, 3.0), 5, seed + 2) - 0.5;
                let lat = n.y + turb * 0.09 + (fbm3(n * 14.0, 3, seed + 3) - 0.5) * 0.025;
                let zone = (lat * 7.0 + (lat * 2.3).sin() * 1.5).sin() * 0.5 + 0.5;
                let belt = (lat * 17.0 + 1.3).sin() * 0.5 + 0.5;
                let mut c = pal[0].lerp(pal[1], zone).lerp(pal[2], ramp01((belt - 0.6) * 2.5) * 0.7);
                c = c.lerp(pal[3], ramp01((zone - 0.8) * 4.0) * 0.6);
                // The storm: an oval at a fixed latitude, with a pale collar.
                let storm = {
                    let ang = n.z.atan2(n.x) - (seed % 7) as f32;
                    ((ang.sin() * 0.5).powi(2) / 0.012 + (n.y + 0.32).powi(2) / 0.004).sqrt()
                };
                c = c.lerp(pal[3], ramp01((1.6 - storm) * 2.0) * 0.7).lerp(pal[2] * 1.2, ramp01((1.0 - storm) * 3.0));
                dry(c * (0.9 + 0.2 * fbm3(n * 30.0, 2, seed + 4)))
            }
        }
    }
}

fn ramp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn material(kind: PlanetKind) -> Mat {
    match kind {
        PlanetKind::Gas => Mat::PlanetGas,
        PlanetKind::Lava => Mat::PlanetLava,
        _ => Mat::PlanetRock,
    }
}

/// Unit-radius planet (scaled at draw time).
pub fn planet(p: &Planet) -> Model {
    let seed = p.seed;
    let relief = if p.kind == PlanetKind::Gas { 0.0 } else { 0.035 };
    let body = Shape::sphere(PLANET_POINTS, 1.0).displace(move |n| (fbm3(n * 2.2, 5, seed) - 0.5).max(-0.02) * relief);
    let body = part(body, material(p.kind)).field(surface(p.kind, seed)).uv(1200.0 / p.radius.max(1.0) * 20.0).smooth();
    let body = match atmosphere(p.kind) {
        Some((c, k)) => body.atmosphere(c, k),
        None => body,
    };
    let m = Model::new().with(body);
    if !p.ring {
        return m;
    }
    let tilt = 0.35;
    // Concentric ringlets of varying brightness, with gaps (the odd Cassini
    // division) so the rings read as many orbiting lanes, not a plate.
    let mut g = crate::rng::Gen::seeded(seed ^ 0x7269_6e67);
    let mut r = 1.45;
    let mut lanes = vec![];
    while r < 2.35 {
        let w = g.range(0.02, 0.07);
        if !g.chance(0.12) {
            lanes.push((r, r + w, g.range(0.35, 1.0)));
        }
        r += w + if g.chance(0.15) { g.range(0.02, 0.05) } else { 0.002 };
    }
    let tint = [hex(0xd8c8a8), hex(0xb8a080), hex(0xe8dcc4)][(seed % 3) as usize];
    let rings: Vec<Part> = lanes
        .iter()
        .flat_map(|&(r0, r1, k)| {
            (0..32).map(move |i| {
                let a0 = i as f32 / 32.0 * TAU;
                part(Shape::ring_segment(r0, r1, 0.003, a0, a0 + TAU / 32.0 * 1.001).rot_x(FRAC_PI_2 + tilt), Mat::PlanetGas).field(move |_| (tint * k).extend(0.0)).uv(30.0).sharp()
            })
        })
        .collect();
    m.with_all(rings)
}

/// Rim-light colour and strength of a planet's air, if it has any.
pub fn atmosphere(kind: PlanetKind) -> Option<(Vec3, f32)> {
    match kind {
        PlanetKind::Terran | PlanetKind::Ocean => Some((Vec3::new(0.45, 0.68, 1.0), 1.0)),
        PlanetKind::Desert => Some((Vec3::new(1.0, 0.72, 0.48), 0.6)),
        PlanetKind::Ice => Some((Vec3::new(0.7, 0.88, 1.0), 0.5)),
        PlanetKind::Gas => Some((Vec3::new(0.85, 0.8, 0.7), 0.7)),
        PlanetKind::Lava => Some((Vec3::new(1.0, 0.45, 0.25), 0.35)),
        PlanetKind::Barren => None,
    }
}

pub fn star(s: &Star) -> Model {
    let c = s.color;
    Model::new().with(part(Shape::sphere(600, 1.0), Mat::Star).smooth().uv(0.25 * s.radius / 100.0).field(move |p: Vec3| {
        let k = 0.8 + 0.4 * fbm3(p.normalize() * 6.0, 3, 5);
        (c * c * k).extend(0.0)
    }))
}
