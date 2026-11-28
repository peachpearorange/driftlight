//! Bake every material's texel function into two RGBA atlases:
//! `albedo` (rgb = sRGB colour, a = emission mask) and
//! `surface` (r = roughness, g = metalness, b = ambient occlusion, a = relief).
//!
//! Each material owns a block holding its full mip chain side by side,
//! level `L` (size `RES >> L`) padded by a one-texel wrapped border, so the
//! shader can use hardware bilinear filtering and still tile seamlessly:
//!
//! ```text
//! +--------130--------+--66--+-34-+..
//! |                   |  L1  | L2 |
//! |        L0         +------+----+
//! |                   |
//! +-------------------+
//! ```

use super::materials::Mat;
use super::texel::{Texel, RES, TILE};
use glam::{Vec2, Vec4};
use std::collections::HashMap;

pub const LEVELS: u32 = 6;

#[derive(Clone, Copy, Debug)]
pub struct MatInfo {
    // DECISION baked-atlases [deliberate]: Every material is baked at startup into two atlases (albedo with an emission mask; roughness, metalness, occlusion and relief), each mip level stored with a one-texel wrapped border.
    //   why: hardware bilinear filtering still tiles seamlessly, and there are no texture files.
    /// Block origin in atlas pixels.
    pub tile: (u32, u32),
    pub emissive: f32,
    /// Design texels (1/32 tile) per world unit.
    pub density: f32,
}

pub struct Atlas {
    pub width: u32,
    pub height: u32,
    pub albedo: Vec<u8>,
    pub surface: Vec<u8>,
    pub info: HashMap<Mat, MatInfo>,
}

/// X offset of mip level `l` inside a block (matches the shader).
pub fn level_x(l: u32) -> u32 {
    (0..l).map(|k| (RES >> k) + 2).sum()
}

pub const BLOCK_W: u32 = 264;
pub const BLOCK_H: u32 = RES + 2;

/// One mip level as linear (albedo, surface) channels.
type Level = Vec<(Vec4, Vec4)>;

fn level0(f: &dyn Fn(Vec2) -> Texel) -> Level {
    let k = TILE as f32 / RES as f32;
    (0..RES * RES)
        .map(|i| {
            let t = f(Vec2::new((i % RES) as f32 + 0.5, (i / RES) as f32 + 0.5) * k);
            (t.albedo.extend(t.emit), Vec4::new(t.rough, t.metal, t.ao, t.relief()))
        })
        .collect()
}

fn downsample(l: &Level, size: u32) -> Level {
    let h = size / 2;
    (0..h * h)
        .map(|i| {
            let (x, y) = ((i % h) * 2, (i / h) * 2);
            let at = |dx: u32, dy: u32| l[((y + dy) * size + x + dx) as usize];
            let s = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            (s.iter().map(|p| p.0).sum::<Vec4>() * 0.25, s.iter().map(|p| p.1).sum::<Vec4>() * 0.25)
        })
        .collect()
}

pub fn bake_atlas(mats: &[Mat]) -> Atlas {
    let width = 2048u32;
    let per_row = width / BLOCK_W;
    let rows = (mats.len() as u32).div_ceil(per_row);
    let height = (rows * BLOCK_H).next_power_of_two();
    let mut albedo = vec![0u8; (width * height * 4) as usize];
    let mut surface = vec![0u8; (width * height * 4) as usize];
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;

    let info = mats
        .iter()
        .enumerate()
        .map(|(i, &m)| {
            let tile = ((i as u32 % per_row) * BLOCK_W, (i as u32 / per_row) * BLOCK_H);
            let def = m.def();
            let mut lv = level0(&*def.surface);
            for l in 0..LEVELS {
                let size = RES >> l;
                let (ox, oy) = (tile.0 + level_x(l), tile.1);
                // Write with a one-texel wrapped border.
                for y in 0..size + 2 {
                    for x in 0..size + 2 {
                        let sx = (x + size - 1) % size;
                        let sy = (y + size - 1) % size;
                        let (a, s) = lv[(sy * size + sx) as usize];
                        let o = (((oy + y) * width + ox + x) * 4) as usize;
                        albedo[o..o + 4].copy_from_slice(&[byte(a.x), byte(a.y), byte(a.z), byte(a.w)]);
                        surface[o..o + 4].copy_from_slice(&[byte(s.x), byte(s.y), byte(s.z), byte(s.w)]);
                    }
                }
                if l + 1 < LEVELS {
                    lv = downsample(&lv, size);
                }
            }
            (m, MatInfo { tile, emissive: def.emissive, density: def.density })
        })
        .collect();
    Atlas { width, height, albedo, surface, info }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels_fit_in_block() {
        assert_eq!(level_x(LEVELS), BLOCK_W);
    }
}
