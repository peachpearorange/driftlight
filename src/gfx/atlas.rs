//! Bake every material's texel function into two RGBA atlases:
//! `albedo` (rgb = sRGB colour, a = emission mask) and
//! `surface` (r = roughness, g = metalness, b = ambient occlusion).

use super::materials::Mat;
use super::texel::TILE;
use glam::Vec2;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct MatInfo {
    /// Tile origin in atlas pixels.
    pub tile: (u32, u32),
    pub emissive: f32,
    pub density: f32,
}

pub struct Atlas {
    pub size: u32,
    pub albedo: Vec<u8>,
    pub surface: Vec<u8>,
    pub info: HashMap<Mat, MatInfo>,
}

pub fn bake_atlas(mats: &[Mat]) -> Atlas {
    let per_row = ((mats.len() as f32).sqrt().ceil() as u32).max(1);
    let size = (per_row * TILE).next_power_of_two();
    let per_row = size / TILE;
    let mut albedo = vec![0u8; (size * size * 4) as usize];
    let mut surface = vec![0u8; (size * size * 4) as usize];
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;

    let info = mats
        .iter()
        .enumerate()
        .map(|(i, &m)| {
            let tile = ((i as u32 % per_row) * TILE, (i as u32 / per_row) * TILE);
            let def = m.def();
            for y in 0..TILE {
                for x in 0..TILE {
                    let t = (def.surface)(Vec2::new(x as f32, y as f32));
                    let o = (((tile.1 + y) * size + tile.0 + x) * 4) as usize;
                    albedo[o..o + 4].copy_from_slice(&[byte(t.albedo.x), byte(t.albedo.y), byte(t.albedo.z), byte(t.emit)]);
                    surface[o..o + 4].copy_from_slice(&[byte(t.rough), byte(t.metal), byte(t.ao), 255]);
                }
            }
            (m, MatInfo { tile, emissive: def.emissive, density: def.density })
        })
        .collect();
    Atlas { size, albedo, surface, info }
}
