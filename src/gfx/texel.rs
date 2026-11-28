//! A tiny language for procedural surface textures.
//!
//! A material's surface is a pure function `point -> Texel`, authored in a
//! 32-unit tile and evaluated at `RES`×`RES` at startup. A texel carries *all* PBR
//! channels together, so patterns stay coherent: a rust spot is browner,
//! rougher and less metallic in one place, because one expression said so.
//!
//! All noise here is tileable over the tile so surfaces repeat seamlessly.

use crate::rng::hash01;
use glam::{Vec2, Vec3};

pub const TILE: u32 = 32;
// DECISION function-materials [deliberate]: Materials are pure functions from a point to every PBR channel at once, authored in a 32-unit tile and baked at 128 texels per tile. Noise is used smooth, not posterized; only discrete things (one panel's tone, a window's colour) take stepped values.
//   why: one expression drives colour, roughness, metal and relief together, so a rust spot is browner, rougher and less metallic in the same place; smooth noise keeps surfaces high-definition rather than pixel-art.
/// Baked resolution of one tile.
pub const RES: u32 = 128;
const T: f32 = TILE as f32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Texel {
    /// sRGB base colour.
    pub albedo: Vec3,
    pub rough: f32,
    pub metal: f32,
    /// Emission mask in [0,1]; scaled by the material's emissive strength.
    pub emit: f32,
    /// Baked cavity / ambient occlusion.
    pub ao: f32,
    /// Relief for bump mapping in [0,1]; NaN = derive from `ao`.
    pub height: f32,
}

impl Texel {
    pub fn new(albedo: Vec3, rough: f32, metal: f32) -> Texel {
        Texel { albedo, rough, metal, emit: 0.0, ao: 1.0, height: f32::NAN }
    }
    pub fn dielectric(albedo: Vec3, rough: f32) -> Texel {
        Texel::new(albedo, rough, 0.0)
    }
    pub fn metal(albedo: Vec3, rough: f32) -> Texel {
        Texel::new(albedo, rough, 1.0)
    }
    pub fn glow(albedo: Vec3, emit: f32) -> Texel {
        Texel { emit, ..Texel::dielectric(albedo, 0.6) }
    }
    pub fn with_emit(self, emit: f32) -> Texel { Texel { emit, ..self } }
    pub fn with_ao(self, ao: f32) -> Texel { Texel { ao, ..self } }
    pub fn with_height(self, height: f32) -> Texel { Texel { height, ..self } }
    /// The relief this texel bakes to.
    pub fn relief(&self) -> f32 { if self.height.is_nan() { self.ao } else { self.height } }
    pub fn shade(self, k: f32) -> Texel { Texel { albedo: self.albedo * k, ..self } }
    pub fn rougher(self, d: f32) -> Texel { Texel { rough: (self.rough + d).clamp(0.02, 1.0), ..self } }

    /// Blend every channel: `a.mix(b, t)`.
    pub fn mix(self, b: Texel, t: f32) -> Texel {
        let t = t.clamp(0.0, 1.0);
        let l = |x: f32, y: f32| x + (y - x) * t;
        Texel {
            albedo: self.albedo.lerp(b.albedo, t),
            rough: l(self.rough, b.rough),
            metal: l(self.metal, b.metal),
            emit: l(self.emit, b.emit),
            ao: l(self.ao, b.ao),
            height: l(self.relief(), b.relief()),
        }
    }

    // DECISION crisp-masks [inferred]: Pattern masks (seams, stripes, rivets) are hard-edged choices rather than soft blends.
    //   why: panel lines and markings are sharp-edged in reality; the 128-texel bake and filtering soften them by a texel.
    /// Hard choice between two texels.
    pub fn pick(self, b: Texel, use_b: bool) -> Texel {
        if use_b { b } else { self }
    }
}

/// `0xRRGGBB` to an sRGB colour.
pub const fn hex(c: u32) -> Vec3 {
    Vec3::new(((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0)
}

/// Quantize to `n` levels, for discrete per-panel or per-cell values.
pub fn steps(x: f32, n: f32) -> f32 {
    (x * n).floor() / n
}

/// Per-texel white noise (at baked resolution).
pub fn dither(p: Vec2, seed: u64) -> f32 {
    let q = (p * (RES / TILE) as f32).floor();
    hash01(seed, q.x as i64, q.y as i64, 7)
}

/// Smooth ramp: 0 below `a`, 1 above `b`.
pub fn ramp(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn wrap(i: i64, n: i64) -> i64 {
    i.rem_euclid(n)
}

/// Tileable value noise with `cells` lattice cells across the tile.
pub fn vnoise(p: Vec2, cells: u32, seed: u64) -> f32 {
    let n = cells as i64;
    let q = p / T * cells as f32;
    let i = q.floor();
    let f = q - i;
    let s = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let h = |dx: i64, dy: i64| hash01(seed, wrap(i.x as i64 + dx, n), wrap(i.y as i64 + dy, n), 0);
    let a = h(0, 0) + (h(1, 0) - h(0, 0)) * s.x;
    let b = h(0, 1) + (h(1, 1) - h(0, 1)) * s.x;
    a + (b - a) * s.y
}

/// Tileable fractal noise, roughly in [0,1].
pub fn fbm(p: Vec2, cells: u32, octaves: u32, seed: u64) -> f32 {
    let (sum, norm) = (0..octaves).fold((0.0, 0.0), |(s, n), o| {
        let amp = 0.5f32.powi(o as i32);
        (s + amp * vnoise(p, cells << o, seed.wrapping_add(o as u64 * 131)), n + amp)
    });
    sum / norm
}

/// Tileable Worley noise: (distance to nearest feature in cell units, cell id).
pub fn worley(p: Vec2, cells: u32, seed: u64) -> (f32, f32) {
    let n = cells as i64;
    let q = p / T * cells as f32;
    let i = q.floor();
    let mut best = (f32::MAX, 0.0);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (i.x as i64 + dx, i.y as i64 + dy);
            let (wx, wy) = (wrap(cx, n), wrap(cy, n));
            let feat = Vec2::new(cx as f32 + hash01(seed, wx, wy, 1), cy as f32 + hash01(seed, wx, wy, 2));
            let d = feat.distance(q);
            if d < best.0 {
                best = (d, hash01(seed, wx, wy, 3));
            }
        }
    }
    best
}

/// Rectangular plating. Returns per-panel id in [0,1), the distance in
/// pixels to the nearest seam, and the pixel position inside the panel.
pub struct Panel {
    pub id: f32,
    pub edge: f32,
    pub local: Vec2,
    pub size: Vec2,
}

pub fn panels(p: Vec2, cols: u32, rows: u32, seed: u64) -> Panel {
    let size = Vec2::new(T / cols as f32, T / rows as f32);
    // Offset alternate rows like brickwork for a less grid-like hull.
    let row = (p.y / size.y).floor();
    let shift = if (row as i64) % 2 == 1 { size.x * 0.5 } else { 0.0 };
    let px = Vec2::new((p.x + shift).rem_euclid(T), p.y);
    let cell = (px / size).floor();
    let local = px - cell * size;
    let edge = local.min(size - local).min_element();
    Panel { id: hash01(seed, cell.x as i64, cell.y as i64, 9), edge, local, size }
}

/// Repeating stripe mask along `v` (period and duty in pixels).
pub fn stripes(v: f32, period: f32, width: f32) -> bool {
    v.rem_euclid(period) < width
}

/// A pixel-perfect disc test, for rivets and portholes.
pub fn dot_grid(p: Vec2, spacing: f32, radius: f32) -> bool {
    let c = (p / spacing).floor() * spacing + Vec2::splat(spacing * 0.5);
    (p + Vec2::splat(0.5)).distance(c) <= radius
}
