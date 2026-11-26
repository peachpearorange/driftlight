//! 3D value noise for spatial fields (planet surfaces, asteroid lumps).

use crate::rng::hash01;
use glam::Vec3;

pub fn noise3(p: Vec3, seed: u64) -> f32 {
    let i = p.floor();
    let f = p - i;
    let s = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let h = |dx: i64, dy: i64, dz: i64| hash01(seed, i.x as i64 + dx, i.y as i64 + dy, i.z as i64 + dz);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(
        l(l(h(0, 0, 0), h(1, 0, 0), s.x), l(h(0, 1, 0), h(1, 1, 0), s.x), s.y),
        l(l(h(0, 0, 1), h(1, 0, 1), s.x), l(h(0, 1, 1), h(1, 1, 1), s.x), s.y),
        s.z,
    )
}

pub fn fbm3(p: Vec3, octaves: u32, seed: u64) -> f32 {
    let (sum, norm) = (0..octaves).fold((0.0, 0.0), |(s, n), o| {
        let k = 2f32.powi(o as i32);
        let a = 1.0 / k;
        (s + a * noise3(p * k, seed.wrapping_add(o as u64 * 977)), n + a)
    });
    sum / norm
}
