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

const PLANET_POINTS: usize = 1400;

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
            PlanetKind::Lava => dry(rgb(0x2a2220).lerp(rgb(0x4a3a34), m) * if h > 0.62 { 0.6 } else { 1.0 }),
            PlanetKind::Barren => dry(rgb(0x7a746e).lerp(rgb(0xa8a098), h) * if m > 0.62 { 0.7 } else { 1.0 }),
            PlanetKind::Gas => {
                let warp = fbm3(n * 3.0, 4, seed + 2);
                let band = (n.y * 9.0 + warp * 5.0).sin() * 0.5 + 0.5;
                let palette = [(0xd9b48a, 0x9a6a48), (0x8fb3d9, 0x3d5a8a), (0xd9c98a, 0x8a7a48), (0xc98fd9, 0x5a3d8a)];
                let (a, b) = palette[(seed % palette.len() as u64) as usize];
                dry(rgb(a).lerp(rgb(b), band))
            }
        }
    }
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
    let rings: Vec<Part> = (0..48)
        .map(|i| {
            let a0 = i as f32 / 48.0 * TAU;
            let band = i % 3;
            part(Shape::ring_segment(1.5 + band as f32 * 0.0, 2.3, 0.004, a0, a0 + TAU / 48.0).rot_x(FRAC_PI_2 + tilt), Mat::PlanetGas)
                .field(move |q: Vec3| {
                    let r = q.length();
                    let stripe = ((r * 23.0).sin() * 0.5 + 0.5) * 0.5 + 0.5;
                    Vec4::new(0.85 * stripe, 0.78 * stripe, 0.66 * stripe, 0.0)
                })
                .uv(30.0)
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
