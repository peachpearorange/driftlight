//! Point-cloud shapes: the authoring vocabulary for convex hulls.
//!
//! A `Shape` is just a set of points; its surface is their convex hull.
//! Every operation is a pure `Shape -> Shape` function, so shapes compose
//! like values: `Shape::cylinder(8, 1.0, 4.0).taper(0.5).at(v)`.
//!
//! Conventions: +Y up, -Z forward (nose), +X right.

use crate::rng::Gen;
use glam::{Quat, Vec3};
use std::f32::consts::TAU;

#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub points: Vec<Vec3>,
}

impl Shape {
    pub fn from_points(points: impl IntoIterator<Item = Vec3>) -> Shape {
        Shape { points: points.into_iter().collect() }
    }

    // ---- primitives -------------------------------------------------------

    /// Axis-aligned box with full extents `w × h × l`, centred.
    pub fn cuboid(w: f32, h: f32, l: f32) -> Shape {
        let e = Vec3::new(w, h, l) * 0.5;
        Shape::from_points((0..8).map(|i| e * Vec3::new(sgn(i & 1), sgn(i & 2), sgn(i & 4))))
    }

    /// `n`-sided prism along Z with radius `r` and length `l`.
    pub fn cylinder(n: usize, r: f32, l: f32) -> Shape {
        Shape::frustum(n, r, r, l)
    }

    /// Prism along Z whose front (-Z) radius is `r_front` and back `r_back`.
    pub fn frustum(n: usize, r_front: f32, r_back: f32, l: f32) -> Shape {
        let ring = |r: f32, z: f32| (0..n).map(move |i| {
            let a = (i as f32 + 0.5) / n as f32 * TAU;
            Vec3::new(a.cos() * r, a.sin() * r, z)
        });
        Shape::from_points(ring(r_front, -l * 0.5).chain(ring(r_back, l * 0.5)))
    }

    /// Pointed cone along Z: apex at front (-Z).
    pub fn cone(n: usize, r: f32, l: f32) -> Shape {
        Shape::frustum(n, r * 0.001, r, l)
    }

    /// Near-uniform sphere of `n` points (Fibonacci lattice).
    pub fn sphere(n: usize, r: f32) -> Shape {
        let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
        Shape::from_points((0..n).map(|i| {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
            let rr = (1.0 - y * y).sqrt();
            let a = golden * i as f32;
            Vec3::new(a.cos() * rr, y, a.sin() * rr) * r
        }))
    }

    /// Box whose top-front edge slopes down to `front_h` — the classic
    /// spaceship nose / wing wedge.
    pub fn wedge(w: f32, h: f32, l: f32, front_h: f32) -> Shape {
        Shape::cuboid(w, h, l).map(|p| {
            if p.z < 0.0 && p.y > 0.0 { Vec3::new(p.x, -h * 0.5 + front_h, p.z) } else { p }
        })
    }

    /// Extrude a closed 2D outline (XY) along Z, front outline scaled by
    /// `front`: any cross-section becomes a prism or a frustum.
    pub fn loft(outline: &[glam::Vec2], l: f32, front: f32) -> Shape {
        let ring = |k: f32, z: f32| outline.iter().map(move |p| Vec3::new(p.x * k, p.y * k, z));
        Shape::from_points(ring(front, -l * 0.5).chain(ring(1.0, l * 0.5)))
    }

    /// Two spheres shrink-wrapped: a pill along Z.
    pub fn capsule(n: usize, r: f32, l: f32) -> Shape {
        let half = (l * 0.5 - r).max(0.0);
        Shape::sphere(n, r).at(Vec3::new(0.0, 0.0, -half)).hull_with(Shape::sphere(n, r).at(Vec3::new(0.0, 0.0, half)))
    }

    /// Bipyramid gem along Z: an `n`-gon girdle at `girdle` (0 = front tip,
    /// 1 = back tip) with pointed ends.
    pub fn gem(n: usize, r: f32, l: f32, girdle: f32) -> Shape {
        let z = -l * 0.5 + l * girdle;
        let ring = (0..n).map(|i| {
            let a = (i as f32 + 0.5) / n as f32 * TAU;
            Vec3::new(a.cos() * r, a.sin() * r, z)
        });
        Shape::from_points(ring.chain([Vec3::new(0.0, 0.0, -l * 0.5), Vec3::new(0.0, 0.0, l * 0.5)]))
    }

    /// A lens: a flat disc in XZ whose rim is a knife edge.
    pub fn lens(n: usize, r: f32, t: f32) -> Shape {
        let rim = (0..n).map(|i| {
            let a = (i as f32 + 0.5) / n as f32 * TAU;
            Vec3::new(a.cos() * r, 0.0, a.sin() * r)
        });
        let cap = |y: f32| (0..n).map(move |i| {
            let a = (i as f32 + 0.5) / n as f32 * TAU;
            Vec3::new(a.cos() * r * 0.55, y, a.sin() * r * 0.55)
        });
        Shape::from_points(rim.chain(cap(t * 0.5)).chain(cap(-t * 0.5)))
    }

    /// Box with its four long edges (along Z) chamfered by `c`.
    pub fn chamfered(w: f32, h: f32, l: f32, c: f32) -> Shape {
        let (x, y) = (w * 0.5, h * 0.5);
        let c = c.min(x).min(y);
        let outline = [(x, y - c), (x - c, y), (-x + c, y), (-x, y - c), (-x, -y + c), (-x + c, -y), (x - c, -y), (x, -y + c)].map(|(a, b)| glam::Vec2::new(a, b));
        Shape::loft(&outline, l, 1.0)
    }

    /// Teardrop along Z: round front, tapering to a point behind.
    pub fn teardrop(n: usize, r: f32, l: f32) -> Shape {
        Shape::sphere(n, r).at(Vec3::new(0.0, 0.0, -l * 0.5 + r)).hull_with(Shape::from_points([Vec3::new(0.0, 0.0, l * 0.5)]))
    }

    /// Superellipse outline with `n` points, half-extents `a`, `b` and
    /// exponent `e` (2 = ellipse; larger = squarer).
    pub fn superellipse(n: usize, a: f32, b: f32, e: f32) -> Vec<glam::Vec2> {
        (0..n)
            .map(|i| {
                let t = (i as f32 + 0.5) / n as f32 * TAU;
                let (c, s) = (t.cos(), t.sin());
                let k = 2.0 / e;
                glam::Vec2::new(a * c.signum() * c.abs().powf(k), b * s.signum() * s.abs().powf(k))
            })
            .collect()
    }

    /// Torus-like ring approximated by `segs` separate boxes is a *model*
    /// concern; here we provide a single ring segment between two angles.
    pub fn ring_segment(r_in: f32, r_out: f32, thick: f32, a0: f32, a1: f32) -> Shape {
        Shape::from_points([a0, a1].into_iter().flat_map(|a| {
            let d = Vec3::new(a.cos(), a.sin(), 0.0);
            [r_in, r_out].into_iter().flat_map(move |r| [-thick, thick].map(|z| d * r + Vec3::Z * z * 0.5))
        }))
    }

    // ---- transforms -------------------------------------------------------

    pub fn map(self, f: impl Fn(Vec3) -> Vec3) -> Shape {
        Shape { points: self.points.into_iter().map(f).collect() }
    }

    pub fn at(self, offset: Vec3) -> Shape {
        self.map(|p| p + offset)
    }

    pub fn at_xyz(self, x: f32, y: f32, z: f32) -> Shape {
        self.at(Vec3::new(x, y, z))
    }

    pub fn scale(self, s: Vec3) -> Shape {
        self.map(|p| p * s)
    }

    pub fn scale_all(self, s: f32) -> Shape {
        self.map(|p| p * s)
    }

    pub fn rotate(self, q: Quat) -> Shape {
        self.map(|p| q * p)
    }

    pub fn rot_x(self, a: f32) -> Shape { self.rotate(Quat::from_rotation_x(a)) }
    pub fn rot_y(self, a: f32) -> Shape { self.rotate(Quat::from_rotation_y(a)) }
    pub fn rot_z(self, a: f32) -> Shape { self.rotate(Quat::from_rotation_z(a)) }

    /// Shrink the cross-section linearly toward the front: at the front end
    /// the X/Y extents are multiplied by `front`, at the back by 1.
    pub fn taper(self, front: f32) -> Shape {
        let (z0, z1) = self.z_range();
        self.map(|p| {
            let t = if z1 > z0 { (p.z - z0) / (z1 - z0) } else { 1.0 };
            let s = front + (1.0 - front) * t;
            Vec3::new(p.x * s, p.y * s, p.z)
        })
    }

    /// Shear: shift X/Y proportional to Z (swept wings, raked fins).
    pub fn shear(self, per_z: glam::Vec2) -> Shape {
        self.map(|p| Vec3::new(p.x + per_z.x * p.z, p.y + per_z.y * p.z, p.z))
    }

    pub fn mirror_x(self) -> Shape {
        self.map(|p| Vec3::new(-p.x, p.y, p.z))
    }

    /// Randomly displace points (radially for roughly spherical shapes).
    pub fn jitter(self, g: &mut Gen, amount: f32) -> Shape {
        Shape { points: self.points.into_iter().map(|p| p + g.unit_vec3() * amount * g.f32()).collect() }
    }

    /// Radial displacement by a scalar field — lumpy asteroids, planets.
    pub fn displace(self, f: impl Fn(Vec3) -> f32) -> Shape {
        self.map(|p| p * (1.0 + f(p.normalize_or_zero())))
    }

    /// Convex hull of the union: `a.hull_with(b)` blends two shapes the
    /// way a shrink-wrap would. Two spheres become a capsule.
    pub fn hull_with(mut self, other: Shape) -> Shape {
        self.points.extend(other.points);
        self
    }

    pub fn centroid(&self) -> Vec3 {
        self.points.iter().copied().sum::<Vec3>() / self.points.len().max(1) as f32
    }

    fn z_range(&self) -> (f32, f32) {
        self.points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.z), b.max(p.z)))
    }
}

fn sgn(bit: usize) -> f32 {
    if bit != 0 { 1.0 } else { -1.0 }
}
