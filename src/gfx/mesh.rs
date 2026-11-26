//! Model → GPU-ready triangle soup. Every triangle owns its three vertices;
//! flat hulls shade as crisp planes, rounded hulls carry smooth bevel normals.

use super::atlas::MatInfo;
use super::materials::Mat;
use super::model::Model;
use super::texel::{RES, TILE};
use crate::geom::round::{faceted, rounded};
use crate::geom::convex_hull;
use glam::{Vec3, Vec4};
use std::collections::HashMap;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// Texture coordinate in level-0 texels; the shader wraps it in the tile.
    pub uv: [f32; 2],
    /// rgb tint, a = wetness.
    pub tint: [f32; 4],
    /// xy = block origin (atlas px), z = emissive strength, w = bone index.
    pub misc: [f32; 4],
    /// x = projection axis (0,1,2), y = level-0 texels per model unit.
    pub frame: [f32; 4],
}

pub struct MeshData {
    pub verts: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub radius: f32,
}

/// Planar projection on the face's dominant axis keeps texels square and
/// continuous across coplanar triangles. Returns (axis, uv).
pub fn project(p: Vec3, n: Vec3) -> (u32, [f32; 2]) {
    let a = n.abs();
    if a.x >= a.y && a.x >= a.z {
        (0, [p.z, -p.y])
    } else if a.y >= a.z {
        (1, [p.x, p.z])
    } else {
        (2, [p.x, -p.y])
    }
}

pub fn bake_mesh(model: &Model, info: &HashMap<Mat, MatInfo>) -> MeshData {
    let mut verts = Vec::new();
    for part in &model.parts {
        let surf = if part.round > 0.0 { rounded(&part.shape.points, part.round) } else { convex_hull(&part.shape.points).map(|h| faceted(&h)) };
        let Some(mut surf) = surf else { continue };
        if part.smooth {
            let c = part.shape.centroid();
            surf.normals = surf.tris.iter().map(|t| t.map(|p| (p - c).normalize_or_zero())).collect();
        }
        let mi = info[&part.mat];
        let tpu = mi.density * part.uv_scale * (RES / TILE) as f32;
        for ((ps, ns), &n) in surf.tris.iter().zip(&surf.normals).zip(&surf.face) {
            let centre = (ps[0] + ps[1] + ps[2]) / 3.0;
            let tint = part.field.as_ref().map_or(Vec4::new(1.0, 1.0, 1.0, 0.0), |f| f(centre));
            let axis = project(centre, n).0;
            verts.extend(ps.iter().zip(ns).map(|(&p, &sn)| Vertex {
                pos: p.to_array(),
                normal: sn.to_array(),
                uv: project(p, n).1.map(|c| c * tpu),
                tint: tint.to_array(),
                misc: [mi.tile.0 as f32, mi.tile.1 as f32, mi.emissive, part.bone as f32],
                frame: [axis as f32, tpu, 0.0, 0.0],
            }));
        }
    }
    let indices = (0..verts.len() as u32).collect();
    MeshData { verts, indices, radius: model.radius() }
}
