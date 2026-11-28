//! 3D convex hull (incremental algorithm).
//!
//! Models are authored as point clouds; every part's surface is the convex
//! hull of its points. Point counts are small (tens to ~1500 for planets), so
//! a clear O(n·f) incremental construction is plenty.

use glam::Vec3;
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct Hull {
    pub verts: Vec<Vec3>,
    /// Counter-clockwise when seen from outside.
    pub tris: Vec<[u32; 3]>,
    /// For each vertex, its index in the input point list.
    pub src: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Face {
    v: [usize; 3],
    n: Vec3,
    d: f32,
}

impl Face {
    fn new(pts: &[Vec3], v: [usize; 3]) -> Face {
        let n = (pts[v[1]] - pts[v[0]]).cross(pts[v[2]] - pts[v[0]]).normalize_or_zero();
        Face { v, n, d: n.dot(pts[v[0]]) }
    }
    fn dist(&self, p: Vec3) -> f32 {
        self.n.dot(p) - self.d
    }
}

impl Hull {
    pub fn normal(&self, t: usize) -> Vec3 {
        let [a, b, c] = self.tris[t].map(|i| self.verts[i as usize]);
        (b - a).cross(c - a).normalize_or_zero()
    }

    pub fn contains(&self, p: Vec3, eps: f32) -> bool {
        (0..self.tris.len()).all(|t| self.normal(t).dot(p - self.verts[self.tris[t][0] as usize]) <= eps)
    }
}

/// Compute the convex hull of `input`. Returns `None` for degenerate
/// (flat / collinear / tiny) inputs.
pub fn convex_hull(input: &[Vec3]) -> Option<Hull> {
    let (lo, hi) = input.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let extent = (hi - lo).max_element();
    if !(extent > 1e-6) {
        return None;
    }
    let eps = extent * 1e-5;

    // Dedupe on a fine grid so coincident points don't create slivers.
    let mut seen = HashSet::new();
    let (pts, origin): (Vec<Vec3>, Vec<u32>) = input
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, p)| {
            let k = ((*p - lo) / (eps * 4.0)).round();
            seen.insert((k.x as i64, k.y as i64, k.z as i64))
        })
        .map(|(i, p)| (p, i as u32))
        .unzip();
    if pts.len() < 4 {
        return None;
    }

    // Initial tetrahedron from extreme points.
    let i0 = (0..pts.len()).min_by(|&a, &b| pts[a].x.total_cmp(&pts[b].x))?;
    let i1 = (0..pts.len()).max_by(|&a, &b| pts[a].distance_squared(pts[i0]).total_cmp(&pts[b].distance_squared(pts[i0])))?;
    let line = (pts[i1] - pts[i0]).normalize_or_zero();
    let off_line = |p: Vec3| {
        let d = p - pts[i0];
        (d - line * d.dot(line)).length_squared()
    };
    let i2 = (0..pts.len()).max_by(|&a, &b| off_line(pts[a]).total_cmp(&off_line(pts[b])))?;
    let plane = Face::new(&pts, [i0, i1, i2]);
    let i3 = (0..pts.len()).max_by(|&a, &b| plane.dist(pts[a]).abs().total_cmp(&plane.dist(pts[b]).abs()))?;
    if off_line(pts[i2]) < eps * eps || plane.dist(pts[i3]).abs() < eps {
        return None;
    }

    let centroid = (pts[i0] + pts[i1] + pts[i2] + pts[i3]) / 4.0;
    let oriented = |v: [usize; 3]| {
        let f = Face::new(&pts, v);
        if f.dist(centroid) > 0.0 { Face::new(&pts, [v[0], v[2], v[1]]) } else { f }
    };
    let mut faces: Vec<Face> = [[i0, i1, i2], [i0, i1, i3], [i0, i2, i3], [i1, i2, i3]].into_iter().map(oriented).collect();

    for (pi, &p) in pts.iter().enumerate() {
        if [i0, i1, i2, i3].contains(&pi) {
            continue;
        }
        let (visible, keep): (Vec<Face>, Vec<Face>) = faces.iter().partition(|f| f.dist(p) > eps);
        if visible.is_empty() {
            continue;
        }
        // In face order (a HashSet's order would make the hull, and every
        // model built on it, differ from run to run).
        let all = visible.iter().flat_map(|f| [(f.v[0], f.v[1]), (f.v[1], f.v[2]), (f.v[2], f.v[0])]);
        let mut set: HashSet<(usize, usize)> = HashSet::new();
        let edges: Vec<(usize, usize)> = all.filter(|e| set.insert(*e)).collect();
        let horizon = edges.iter().filter(|(a, b)| !set.contains(&(*b, *a)));
        faces = keep.into_iter().chain(horizon.map(|&(a, b)| Face::new(&pts, [a, b, pi]))).collect();
    }

    // Compact to the vertices actually used.
    let mut remap = vec![u32::MAX; pts.len()];
    let mut verts = Vec::new();
    let mut src = Vec::new();
    let tris = faces
        .iter()
        .filter(|f| f.n != Vec3::ZERO)
        .map(|f| {
            f.v.map(|i| {
                if remap[i] == u32::MAX {
                    remap[i] = verts.len() as u32;
                    verts.push(pts[i]);
                    src.push(origin[i]);
                }
                remap[i]
            })
        })
        .collect();
    Some(Hull { verts, tris, src })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::shape::Shape;

    #[test]
    fn cube_hull_has_twelve_triangles() {
        let h = convex_hull(&Shape::cuboid(2.0, 2.0, 2.0).points).unwrap();
        assert_eq!(h.verts.len(), 8);
        assert_eq!(h.tris.len(), 12);
    }

    #[test]
    fn interior_points_are_discarded_and_normals_point_out() {
        let mut pts = Shape::sphere(200, 3.0).points;
        pts.extend((0..50).map(|i| Vec3::splat(i as f32 * 0.01)));
        let h = convex_hull(&pts).unwrap();
        assert_eq!(h.verts.len(), 200);
        for t in 0..h.tris.len() {
            let c = h.tris[t].iter().map(|&i| h.verts[i as usize]).sum::<Vec3>() / 3.0;
            assert!(h.normal(t).dot(c) > 0.0);
        }
        // Euler: closed triangulated sphere has F = 2V - 4.
        assert_eq!(h.tris.len(), 2 * h.verts.len() - 4);
    }

    #[test]
    fn flat_input_is_degenerate() {
        let pts = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::new(1.0, 1.0, 0.0)];
        assert!(convex_hull(&pts).is_none());
    }
}
