//! Rounded convex hulls.
//!
//! A rounded hull is the Minkowski sum of an *inset* hull with a small
//! sphere: `inset(H, r) ⊕ ball(r)`. It has the same flat faces as `H`, but
//! every edge and corner becomes a smooth bevel of radius `r`. Because each
//! surface point is `core + r·d` for a known sphere direction `d`, the bevel
//! normals come for free — `d` *is* the normal — so the shading is smooth
//! without any guesswork, and the result is still exactly one convex hull.

// DECISION exact-bevels [deliberate]: Rounded parts are the Minkowski sum of an inset hull with a small sphere, so they keep their flat faces, every edge becomes a bevel, and the bevel normals are exact. The result is still one convex hull.
//   why: smooth bevel shading with no normal guesswork.
use super::hull::{convex_hull, Hull};
use glam::{Mat3, Vec3};

/// A triangle soup with per-corner shading normals.
pub struct Surface {
    pub tris: Vec<[Vec3; 3]>,
    /// Shading normal at each corner.
    pub normals: Vec<[Vec3; 3]>,
    /// Geometric (flat) normal, for texture projection.
    pub face: Vec<Vec3>,
}

/// Bevel sample directions from a 3×3×3 lattice, symmetric under every
/// axis mirror (so mirrored parts stay mirrored). `fine` keeps all 26 (two
/// bevel steps per right angle); coarse keeps the 14 axes and corners for
/// hulls that already have many vertices.
fn directions(fine: bool) -> Vec<Vec3> {
    (-1..=1)
        .flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| Vec3::new(x as f32, y as f32, z as f32))))
        .filter(|v| *v != Vec3::ZERO)
        .filter(|v| fine || v.abs().element_sum() != 2.0)
        .map(Vec3::normalize)
        .collect()
}

/// Above this many hull vertices, rounding is skipped: the facets are
/// already fine enough that bevels only add triangles.
const MAX_ROUNDED_VERTS: usize = 16;

/// Unique face planes of a hull as (normal, offset).
fn planes(h: &Hull) -> Vec<(Vec3, f32)> {
    (0..h.tris.len()).fold(Vec::new(), |mut acc: Vec<(Vec3, f32)>, t| {
        let n = h.normal(t);
        let d = n.dot(h.verts[h.tris[t][0] as usize]);
        if n != Vec3::ZERO && !acc.iter().any(|(m, e)| m.dot(n) > 0.9995 && (e - d).abs() < 1e-3) {
            acc.push((n, d));
        }
        acc
    })
}

/// Thinnest extent of the hull across any of its face normals.
fn min_width(h: &Hull, ps: &[(Vec3, f32)]) -> f32 {
    ps.iter()
        .map(|(n, d)| d - h.verts.iter().map(|v| n.dot(*v)).fold(f32::MAX, f32::min))
        .fold(f32::MAX, f32::min)
}

/// Move each vertex inward so that its incident planes all retreat by `r`:
/// a small regularised least-squares solve per vertex.
fn inset(h: &Hull, ps: &[(Vec3, f32)], r: f32) -> Vec<Vec3> {
    h.verts
        .iter()
        .map(|&v| {
            let incident: Vec<Vec3> = ps.iter().filter(|(n, d)| (n.dot(v) - d).abs() < 1e-3 * (1.0 + d.abs())).map(|(n, _)| *n).collect();
            let eps = 1e-3;
            let m = incident.iter().fold(Mat3::from_diagonal(Vec3::splat(eps)), |m, n| {
                m + Mat3::from_cols(*n * n.x, *n * n.y, *n * n.z)
            });
            let rhs = incident.iter().fold(Vec3::ZERO, |a, n| a - *n * r);
            v + (m.inverse() * rhs).clamp_length_max(r * 2.0)
        })
        .collect()
}

/// Flat-shaded surface of a plain hull.
pub fn faceted(h: &Hull) -> Surface {
    let tris: Vec<[Vec3; 3]> = h.tris.iter().map(|t| t.map(|i| h.verts[i as usize])).collect();
    let face: Vec<Vec3> = (0..h.tris.len()).map(|t| h.normal(t)).collect();
    Surface { normals: face.iter().map(|n| [*n; 3]).collect(), tris, face }
}

/// The surface of `points`' convex hull with edges rounded to radius `r`
/// (clamped so thin parts never invert).
pub fn rounded(points: &[Vec3], r: f32) -> Option<Surface> {
    let h = convex_hull(points)?;
    let ps = planes(&h);
    let r = r.min(min_width(&h, &ps) * 0.3);
    if r <= 1e-3 || h.verts.len() > MAX_ROUNDED_VERTS {
        return Some(faceted(&h));
    }
    let dirs = directions(h.verts.len() <= 12);
    let core = inset(&h, &ps, r);
    let cloud: Vec<Vec3> = core.iter().flat_map(|c| dirs.iter().map(move |d| *c + *d * r)).collect();
    let rh = convex_hull(&cloud)?;
    // Snap each sample direction to the true face normal it stands for, so
    // flat faces and their bevel strips agree exactly at the seam.
    let snap: Vec<Vec3> = dirs
        .iter()
        .map(|d| ps.iter().map(|(n, _)| *n).filter(|n| n.dot(*d) > 0.93).max_by(|a, b| a.dot(*d).total_cmp(&b.dot(*d))).unwrap_or(*d))
        .collect();
    let dir_of = |vi: u32| (rh.src[vi as usize] as usize) % dirs.len();
    let face: Vec<Vec3> = (0..rh.tris.len()).map(|t| rh.normal(t)).collect();
    let normals = rh
        .tris
        .iter()
        .zip(&face)
        .map(|(t, n)| {
            let ds = t.map(dir_of);
            if ds[0] == ds[1] && ds[1] == ds[2] { [*n; 3] } else { ds.map(|d| snap[d]) }
        })
        .collect();
    let tris = rh.tris.iter().map(|t| t.map(|i| rh.verts[i as usize])).collect();
    Some(Surface { tris, normals, face })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Shape;

    #[test]
    fn rounded_cube_stays_inside_and_keeps_flat_faces() {
        let pts = Shape::cuboid(2.0, 2.0, 2.0).points;
        let s = rounded(&pts, 0.2).unwrap();
        for t in &s.tris {
            for p in t {
                assert!(p.abs().max_element() <= 1.0 + 1e-3, "{p}");
            }
        }
        // Faces still touch the original planes.
        let top = s.tris.iter().flatten().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((top - 1.0).abs() < 1e-3);
        // Corners are cut: no vertex at the original corner.
        assert!(s.tris.iter().flatten().all(|p| p.distance(Vec3::ONE) > 0.05));
        // Normals are unit and point outward.
        for (t, ns) in s.tris.iter().zip(&s.normals) {
            for (p, n) in t.iter().zip(ns) {
                assert!((n.length() - 1.0).abs() < 1e-3);
                assert!(n.dot(*p) > 0.0);
            }
        }
    }
}
