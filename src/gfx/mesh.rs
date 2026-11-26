//! Model → GPU-ready triangle soup. Flat shaded: every triangle owns its
//! three vertices, so faceted hulls read as crisp planes.

use super::atlas::MatInfo;
use super::materials::Mat;
use super::model::Model;
use crate::geom::convex_hull;
use glam::{Vec3, Vec4};
use std::collections::HashMap;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// Texture coordinate in *texels*; the shader wraps it inside the tile.
    pub uv: [f32; 2],
    /// rgb tint, a = wetness.
    pub tint: [f32; 4],
    /// xy = tile origin (atlas px), z = emissive strength, w = bone index.
    pub misc: [f32; 4],
}

pub struct MeshData {
    pub verts: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub radius: f32,
}

/// Planar projection on the face's dominant axis keeps texels square and
/// continuous across coplanar triangles.
fn project(p: Vec3, n: Vec3) -> [f32; 2] {
    let a = n.abs();
    if a.x >= a.y && a.x >= a.z {
        [p.z, -p.y]
    } else if a.y >= a.z {
        [p.x, p.z]
    } else {
        [p.x, -p.y]
    }
}

pub fn bake_mesh(model: &Model, info: &HashMap<Mat, MatInfo>) -> MeshData {
    let mut verts = Vec::new();
    for part in &model.parts {
        let Some(hull) = convex_hull(&part.shape.points) else { continue };
        let mi = info[&part.mat];
        let density = mi.density * part.uv_scale;
        for (t, tri) in hull.tris.iter().enumerate() {
            let n = hull.normal(t);
            let ps = tri.map(|i| hull.verts[i as usize]);
            let centre = (ps[0] + ps[1] + ps[2]) / 3.0;
            let tint = part.field.as_ref().map_or(Vec4::new(1.0, 1.0, 1.0, 0.0), |f| f(centre));
            verts.extend(ps.iter().map(|&p| Vertex {
                pos: p.to_array(),
                normal: n.to_array(),
                uv: project(p, n).map(|c| c * density),
                tint: tint.to_array(),
                misc: [mi.tile.0 as f32, mi.tile.1 as f32, mi.emissive, part.bone as f32],
            }));
        }
    }
    let indices = (0..verts.len() as u32).collect();
    MeshData { verts, indices, radius: model.radius() }
}
