//! Texture frames fitted to a part's flat faces.
//!
//! Every flat face of a part's hull gets its own frame: `a` runs along the
//! part's long axis (projected into the face), `c` across it. Four of the
//! face's edges, the ones facing ±c and ±a, bound it; a vertex stores its
//! distance to each. Those distances are linear across the face, so they
//! interpolate exactly, and from them the shader lays an integer grid of
//! plates that fills the face edge to edge, rims it with a border that
//! follows its outline, and wears its edges, so the livery is drawn
//! around the shape rather than stamped through it on a world grid.

use crate::geom::convex_hull;
use glam::{Mat3, Vec2, Vec3};

pub struct Facet {
    pub n: Vec3,
    pub d: f32,
    /// In-plane axes: `c` across the part, `a` along it (`c = n × a`).
    pub c: Vec3,
    pub a: Vec3,
    /// Lowest corner in (c, a): the texture origin.
    pub lo: Vec2,
    /// Edges facing +c, +a, -c, -a as (inward normal, offset) in (c, a).
    pub edges: [(Vec2, f32); 4],
    /// Plates across and along the face.
    pub cells: [f32; 2],
    /// Stable per-face random seed, equal on mirrored twins.
    pub seed: f32,
}

impl Facet {
    pub fn local(&self, p: Vec3) -> Vec2 {
        Vec2::new(p.dot(self.c), p.dot(self.a))
    }
    /// Distance from `p` to each of the four bounding edges, in the plane.
    pub fn dist(&self, p: Vec3) -> [f32; 4] {
        let q = self.local(p);
        self.edges.map(|(m, o)| m.dot(q) - o)
    }
}

// DECISION livery-fitted-to-faces [deliberate]: Every flat face of a part gets its own texture frame along the part's long axis, and each vertex stores its distance to the face's four bounding edges. The shader uses those to lay a whole number of plates edge to edge, rim each face with a border that follows its outline, and wear its edges.
//   why: livery drawn around the shape instead of stamped through it on a world grid, so seams line up with the hull.
/// The two longest principal axes of a point cloud. Power iteration starts
/// from the covariance's own longest column, so mirrored clouds give
/// mirrored axes.
fn principal_axes(pts: &[Vec3]) -> (Vec3, Vec3) {
    let n = pts.len().max(1) as f32;
    let mean = pts.iter().copied().sum::<Vec3>() / n;
    let cov = pts.iter().fold(Mat3::ZERO, |m, p| {
        let d = *p - mean;
        m + Mat3::from_cols(d * d.x, d * d.y, d * d.z)
    }) * (1.0 / n);
    let dominant = |m: Mat3| {
        let mut v = [m.x_axis, m.y_axis, m.z_axis].into_iter().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap();
        if v.length_squared() < 1e-12 {
            return Vec3::Z;
        }
        for _ in 0..40 {
            v = (m * v).normalize_or_zero();
        }
        if v == Vec3::ZERO { Vec3::Z } else { v }
    };
    let a = dominant(cov);
    let lam = a.dot(cov * a);
    let rest = cov - Mat3::from_cols(a * a.x, a * a.y, a * a.z) * lam;
    let b = dominant(rest);
    let b = (b - a * a.dot(b)).try_normalize().unwrap_or_else(|| a.any_orthonormal_vector());
    (a, b)
}

/// A sign for `v` that commutes with mirroring across x: towards +z when it
/// has some z, else up, else away from the centre line.
fn orient(v: Vec3, at: Vec3) -> Vec3 {
    let s = if v.z.abs() > 0.3 {
        v.z
    } else if v.y.abs() > 0.3 {
        v.y
    } else {
        v.x * if at.x.abs() > 1e-4 { at.x.signum() } else { 1.0 }
    };
    if s < 0.0 { -v } else { v }
}

/// Convex hull of 2D points, counter-clockwise.
fn hull2(mut ps: Vec<Vec2>) -> Vec<Vec2> {
    ps.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    ps.dedup_by(|a, b| a.distance_squared(*b) < 1e-10);
    if ps.len() < 3 {
        return ps;
    }
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut h: Vec<Vec2> = Vec::new();
    for pass in 0..2 {
        let start = h.len();
        let it: Box<dyn Iterator<Item = &Vec2>> = if pass == 0 { Box::new(ps.iter()) } else { Box::new(ps.iter().rev()) };
        for &p in it {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], p) <= 0.0 {
                h.pop();
            }
            h.push(p);
        }
        h.pop();
    }
    h
}

fn hash(v: Vec3) -> f32 {
    let q = (v * 64.0).round();
    let h = (q.x * 12.9898 + q.y * 78.233 + q.z * 37.719).sin() * 43758.547;
    h.fract().abs()
}

/// The flat faces of `points`' hull with fitted frames. `module` is the
/// target plate size (across, along) in model units.
pub fn facets(points: &[Vec3], module: Vec2) -> Vec<Facet> {
    let Some(h) = convex_hull(points) else { return vec![] };
    let (ax, bx) = principal_axes(&h.verts);
    // Group the hull's triangles into faces: grow each from a seed through
    // neighbours within ~12° of it, so a loft whose sections aren't quite
    // similar (its side quads slightly twisted) still frames each quad once.
    let normals: Vec<Vec3> = (0..h.tris.len()).map(|t| h.normal(t)).collect();
    let mut by_edge: std::collections::HashMap<(u32, u32), Vec<usize>> = std::collections::HashMap::new();
    for (t, tri) in h.tris.iter().enumerate() {
        for k in 0..3 {
            let (i, j) = (tri[k], tri[(k + 1) % 3]);
            by_edge.entry((i.min(j), i.max(j))).or_default().push(t);
        }
    }
    let mut taken = vec![false; h.tris.len()];
    let mut groups: Vec<(Vec3, f32, f32, Vec<Vec3>)> = vec![];
    for seed in 0..h.tris.len() {
        if taken[seed] || normals[seed] == Vec3::ZERO {
            continue;
        }
        taken[seed] = true;
        let (mut ns, mut ds, mut w, mut pts) = (Vec3::ZERO, 0.0, 0.0, vec![]);
        let mut stack = vec![seed];
        while let Some(t) = stack.pop() {
            let ps = h.tris[t].map(|i| h.verts[i as usize]);
            let area = (ps[1] - ps[0]).cross(ps[2] - ps[0]).length();
            ns += normals[t] * area;
            ds += normals[t].dot(ps[0]) * area;
            w += area;
            pts.extend(ps);
            let tri = h.tris[t];
            for k in 0..3 {
                let (i, j) = (tri[k], tri[(k + 1) % 3]);
                for &u in &by_edge[&(i.min(j), i.max(j))] {
                    if !taken[u] && normals[u].dot(normals[seed]) > 0.978 {
                        taken[u] = true;
                        stack.push(u);
                    }
                }
            }
        }
        groups.push((ns, ds, w, pts));
    }
    groups
        .into_iter()
        .filter(|g| g.2 > 0.0)
        .map(|(ns, ds, w, pts)| {
            let n = ns.normalize();
            let centre = pts.iter().copied().sum::<Vec3>() / pts.len() as f32;
            let flat = |v: Vec3| v - n * v.dot(n);
            let a = [flat(ax), flat(bx)].into_iter().find(|v| v.length() > 0.35).unwrap_or_else(|| flat(ax).try_normalize().map_or(n.any_orthonormal_vector(), |v| v));
            let a = orient(a.normalize(), centre);
            let c = n.cross(a);
            let poly = hull2(pts.iter().map(|p| Vec2::new(p.dot(c), p.dot(a))).collect());
            let k = poly.len();
            let edges: Vec<(Vec2, f32, f32)> = (0..k)
                .map(|i| {
                    let (u, v) = (poly[i], poly[(i + 1) % k]);
                    let m = (v - u).perp().normalize_or_zero();
                    (m, m.dot(u), (v - u).length())
                })
                .collect();
            let perim: f32 = edges.iter().map(|e| e.2).sum::<f32>().max(1e-6);
            let pick = |dir: Vec2| {
                edges
                    .iter()
                    .max_by(|x, y| ((-x.0).dot(dir) + 0.15 * x.2 / perim).total_cmp(&((-y.0).dot(dir) + 0.15 * y.2 / perim)))
                    .map_or((-dir, 0.0), |e| (e.0, e.1))
            };
            let edges = [pick(Vec2::X), pick(Vec2::Y), pick(-Vec2::X), pick(-Vec2::Y)];
            let (plo, phi) = poly.iter().fold((Vec2::MAX, Vec2::MIN), |(a, b), &p| (a.min(p), b.max(p)));
            // DECISION mirrored-plating [deliberate]: Plate layouts and per-face seeds are mirror-stable, so a symmetric hull's two sides carry identical plating.
            //   why: symmetric faces should read as designed, not as two random rolls.
            // Quantised, so mirror twins (whose hulls may triangulate a hair
            // differently) never round to different plate counts.
            let size = ((phi - plo) / module * 64.0).round() / 64.0 * module + module * 0.01;
            // Seams run between a pair of opposite edges; tapered trapezoids
            // (swept wings, hull sides, noses) keep their fitted grid as long
            // as the opposite edges don't collapse into a sharp triangle.
            let parallel = |i: usize| edges[i].0.dot(-edges[i + 2].0) > 0.55;
            let cells = [
                if parallel(0) && size.x > module.x * 0.45 { (size.x / module.x).round().max(1.0) } else { 1.0 },
                if parallel(1) && size.y > module.y * 0.45 { (size.y / module.y).round().max(1.0) } else { 1.0 },
            ];
            let seed = hash(Vec3::new(centre.x.abs(), centre.y, centre.z) + n.abs() * 0.37);
            Facet { n, d: ds / w, c, a, lo: plo, edges, cells, seed }
        })
        .collect()
}

/// The face a surface triangle (normal `n`, centre `p`) lies on or bevels
/// away from: the best-aligned face whose plane it is within `reach` of.
pub fn owner(fs: &[Facet], n: Vec3, p: Vec3, reach: f32) -> Option<&Facet> {
    let by_dot = |x: &&Facet, y: &&Facet| x.n.dot(n).total_cmp(&y.n.dot(n));
    let best = fs.iter().max_by(by_dot)?;
    if best.n.dot(n) > 0.97 {
        return Some(best);
    }
    fs.iter().filter(|f| (f.n.dot(p) - f.d).abs() <= reach).max_by(by_dot).or(Some(best))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Shape;

    #[test]
    fn box_faces_get_four_true_edges_and_fitted_cells() {
        let pts = Shape::cuboid(2.0, 1.0, 6.0).points;
        let fs = facets(&pts, Vec2::new(0.5, 1.0));
        assert_eq!(fs.len(), 6);
        let top = fs.iter().find(|f| f.n.y > 0.9).unwrap();
        // Along the long axis (z), across x.
        assert!(top.a.z.abs() > 0.99, "{:?}", top.a);
        assert_eq!(top.cells, [4.0, 6.0]);
        // Centre of the top face: 1 from each side, 3 from each end.
        let d = top.dist(Vec3::new(0.0, 0.5, 0.0));
        let mut s = d;
        s.sort_by(f32::total_cmp);
        assert!((s[0] - 1.0).abs() < 1e-4 && (s[1] - 1.0).abs() < 1e-4 && (s[2] - 3.0).abs() < 1e-4 && (s[3] - 3.0).abs() < 1e-4, "{d:?}");
        // Edges read zero on the rim.
        assert!(top.dist(Vec3::new(1.0, 0.5, 0.0)).iter().any(|v| v.abs() < 1e-4));
    }

    #[test]
    fn mirrored_parts_get_mirrored_frames() {
        let pts = Shape::cuboid(4.0, 0.3, 1.5).points.iter().map(|p| *p + Vec3::new(3.0, 0.0, 0.0) + Vec3::new(0.0, 0.0, p.x * 0.4)).collect::<Vec<_>>();
        let mir: Vec<Vec3> = pts.iter().map(|p| *p * Vec3::new(-1.0, 1.0, 1.0)).collect();
        let (fa, fb) = (facets(&pts, Vec2::ONE), facets(&mir, Vec2::ONE));
        let m = Vec3::new(-1.0, 1.0, 1.0);
        for f in &fa {
            let g = fb.iter().find(|g| g.n.dot(f.n * m) > 0.999).unwrap();
            assert!(g.a.dot(f.a * m) > 0.999, "{:?} {:?}", f.a, g.a);
            assert_eq!(f.cells, g.cells);
            assert_eq!(f.seed, g.seed);
        }
    }
}
