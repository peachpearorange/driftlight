//! Surface detail: scatter small bolted-on parts — boxes, pipes, vents,
//! tanks, dishes, antennae — over the faces of a host part, following the
//! same placement rules as material layers (`Facing`, a band along an axis).
//!
//! Each greeble is placed in the face's own frame and kept only if its
//! footprint lies flat on the host, so nothing hangs off an edge.

use crate::geom::{convex_hull, Shape};
use crate::gfx::materials::Mat;
use crate::gfx::model::{part, Facing, Part};
use crate::rng::Gen;
use glam::{Vec2, Vec3};
use std::f32::consts::FRAC_PI_2;

crate::tweaks! {
    pub struct Tweaks {}
}

#[derive(Clone, Copy, Debug)]
pub struct Greebles {
    /// Expected greebles per 100 square units of matching surface.
    pub density: f32,
    pub facing: Facing,
    pub axis: Vec3,
    /// (lo, hi) fraction of the host's extent along `axis`.
    pub band: (f32, f32),
    /// Typical greeble size in model units.
    pub size: f32,
    pub seed: u64,
    pub kit: Kit,
}

// DECISION greeble-kits [inferred]: Two greeble kits: an industrial one for stations (boxes, pipes, vents, tanks, dishes, masts) and a ship one (armour plates mostly in the hull's own paint, sensor blisters, vents, conduits, antennae).
//   why: ship detail should read as part of the hull, station detail as bolted-on hardware.
/// Which family of parts to scatter.
#[derive(Clone, Copy, Debug)]
pub enum Kit {
    /// Industrial hardware: boxes, pipes, vents, tanks, dishes, masts.
    Station,
    /// Ship-scale detail: armour plates in the hull's paint, structural vents/blisters,
    /// and metallic conduits/antennae from the ship's own palette.
    Ship(Mat, Mat, Mat),
}

impl Greebles {
    pub fn new(size: f32, density: f32, seed: u64) -> Greebles {
        Greebles { density, facing: Facing::Any, axis: Vec3::Y, band: (0.0, 1.0), size, seed, kit: Kit::Station }
    }
    pub fn kit(self, kit: Kit) -> Greebles {
        Greebles { kit, ..self }
    }
    pub fn facing(self, facing: Facing) -> Greebles {
        Greebles { facing, ..self }
    }
    pub fn axis(self, axis: Vec3) -> Greebles {
        Greebles { axis: axis.normalize_or_zero(), ..self }
    }
    pub fn band(self, lo: f32, hi: f32) -> Greebles {
        Greebles { band: (lo, hi), ..self }
    }
}

const MATS: [Mat; 6] = [Mat::DarkPlate, Mat::Plate, Mat::DarkPlate, Mat::Grille, Mat::Hull, Mat::Chrome];

/// A ship-kit greeble, in the same local frame as [`shape`].
fn ship_shape(g: &mut Gen, s: f32, hull: Mat, second: Mat, metal: Mat) -> (Shape, Vec2, Mat) {
    match g.int(0, 11) {
        // Low-profile bevelled armour patches in the hull's own paint or structural armour.
        0..=4 => {
            let (w, h, l) = (s * g.range(1.4, 3.6), s * g.range(0.08, 0.18), s * g.range(1.6, 4.8));
            let mat = if g.chance(0.68) { hull } else { second };
            let plate = Shape::cuboid(w, h, l).at_xyz(0.0, h * 0.5, 0.0).hull_with(Shape::cuboid(w * 0.84, h * 0.45, l * 0.88).at_xyz(0.0, h * 1.15, 0.0));
            (plate, Vec2::new(w, l) * 0.5, mat)
        }
        // Compact structural housings.
        5 | 6 => {
            let (w, h, l) = (s * g.range(0.55, 1.3), s * g.range(0.18, 0.45), s * g.range(0.8, 2.0));
            (Shape::chamfered(w, h, l, h * 0.25).at_xyz(0.0, h * 0.5, 0.0), Vec2::new(w, l) * 0.5, second)
        }
        // Flush radiator / cooling grilles.
        7 => {
            let (w, l) = (s * g.range(0.8, 1.7), s * g.range(1.2, 2.8));
            (Shape::cuboid(w, s * 0.1, l).at_xyz(0.0, s * 0.05, 0.0), Vec2::new(w, l) * 0.5, Mat::Grille)
        }
        // Longitudinal conduits running along the hull.
        8 | 9 => {
            let (r, l) = (s * g.range(0.07, 0.13), s * g.range(2.8, 6.8));
            (Shape::cylinder(6, r, l).at_xyz(0.0, r, 0.0), Vec2::new(r, l * 0.5), if g.chance(0.5) { metal } else { second })
        }
        // Low sensor blisters.
        10 => {
            let r = s * g.range(0.22, 0.42);
            (Shape::sphere(12, r).scale(glam::vec3(1.0, 0.42, 1.0)).at_xyz(0.0, r * 0.12, 0.0), Vec2::splat(r), if g.chance(0.6) { second } else { metal })
        }
        // Short comms blade antenna.
        _ => {
            let h = s * g.range(0.6, 1.4);
            (Shape::cylinder(4, s * 0.035, h).rot_x(FRAC_PI_2).at_xyz(0.0, h * 0.5, 0.0), Vec2::splat(s * 0.035), metal)
        }
    }
}

/// One greeble in its local frame (x along the face, y out of it, z across),
/// sitting on y = 0, plus the half-extent of its footprint.
fn shape(g: &mut Gen, s: f32) -> (Shape, Vec2, Mat) {
    let mat = MATS[g.int(0, MATS.len() as i32 - 1) as usize];
    match g.int(0, 9) {
        // Plain boxes and stacked boxes are the bread and butter.
        0..=3 => {
            let (w, h, l) = (s * g.range(0.6, 2.2), s * g.range(0.25, 1.0), s * g.range(0.6, 2.2));
            (Shape::cuboid(w, h, l).at_xyz(0.0, h * 0.5, 0.0), Vec2::new(w, l) * 0.5, mat)
        }
        4 => {
            let (w, h, l) = (s * g.range(1.0, 2.0), s * g.range(0.3, 0.6), s * g.range(1.0, 2.0));
            let top = Shape::cuboid(w * 0.6, h, l * 0.6).at_xyz(0.0, h * 1.5, 0.0);
            (Shape::cuboid(w, h, l).at_xyz(0.0, h * 0.5, 0.0).hull_with(top), Vec2::new(w, l) * 0.5, mat)
        }
        // A pipe run lying on the surface.
        5 => {
            let (r, l) = (s * g.range(0.12, 0.3), s * g.range(3.0, 7.0));
            (Shape::cylinder(6, r, l).at_xyz(0.0, r, 0.0), Vec2::new(r, l * 0.5), Mat::Chrome)
        }
        // A low vent block.
        6 => {
            let (w, l) = (s * g.range(1.0, 2.4), s * g.range(0.8, 1.6));
            (Shape::cuboid(w, s * 0.2, l).at_xyz(0.0, s * 0.1, 0.0), Vec2::new(w, l) * 0.5, Mat::Grille)
        }
        // A half-buried tank.
        7 => {
            let r = s * g.range(0.5, 0.9);
            (Shape::sphere(18, r).at_xyz(0.0, r * 0.35, 0.0), Vec2::splat(r), Mat::Plate)
        }
        // A dish on a short stalk.
        8 => {
            let r = s * g.range(0.5, 1.0);
            let dish = Shape::frustum(10, r, r * 0.15, r * 0.5).rot_x(-FRAC_PI_2).at_xyz(0.0, r * 0.9, 0.0);
            (dish.hull_with(Shape::cuboid(r * 0.3, r * 0.2, r * 0.3).at_xyz(0.0, 0.1, 0.0)), Vec2::splat(r * 0.3), Mat::Plate)
        }
        // An antenna mast.
        _ => {
            let h = s * g.range(1.5, 4.0);
            (Shape::cylinder(4, s * 0.06, h).rot_x(FRAC_PI_2).at_xyz(0.0, h * 0.5, 0.0), Vec2::splat(s * 0.06), Mat::Chrome)
        }
    }
}

/// Scatter greebles over the faces of `host` that pass the rules.
pub fn scatter(host: &Part, spec: Greebles) -> Vec<Part> {
    let Some(hull) = convex_hull(&host.shape.points) else { return vec![] };
    let mut g = Gen::seeded(spec.seed.wrapping_mul(0x9e37_79b9) ^ host.shape.points.len() as u64);
    let centroid = host.shape.centroid();
    let (lo, hi) = hull.verts.iter().map(|p| p.dot(spec.axis)).fold((f32::MAX, f32::MIN), |(a, b), t| (a.min(t), b.max(t)));
    let (b0, b1) = (lo + (hi - lo) * spec.band.0, lo + (hi - lo) * spec.band.1);
    let mut out = vec![];
    for t in 0..hull.tris.len() {
        let [a, b, c] = hull.tris[t].map(|i| hull.verts[i as usize]);
        let n = hull.normal(t);
        let area = (b - a).cross(c - a).length() * 0.5;
        if !spec.facing.accepts(n, (a + b + c) / 3.0, spec.axis, centroid) {
            continue;
        }
        let expect = area * spec.density / 100.0;
        let count = expect.floor() as usize + usize::from(g.f32() < expect.fract());
        // Greebles line up with the band axis where they can, like real hardware.
        let tx = spec.axis.cross(n);
        let tx = if tx.length_squared() < 1e-4 { n.any_orthonormal_vector() } else { tx.normalize() };
        let tz = tx.cross(n);
        for _ in 0..count {
            let (mut u, mut v) = (g.f32(), g.f32());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            let p = a + (b - a) * u + (c - a) * v;
            if !(b0..=b1).contains(&p.dot(spec.axis)) {
                continue;
            }
            let (local, half, mat) = match spec.kit {
                Kit::Station => shape(&mut g, spec.size),
                Kit::Ship(hull, second, metal) => ship_shape(&mut g, spec.size, hull, second, metal),
            };
            // DECISION greebles-sit-flat [deliberate]: Greebles line up with the host's band axis, turn only in quarter turns, and are kept only if their whole footprint sits flat on the host face.
            //   why: nothing hangs off an edge, and the detail reads as hardware on a panel grid rather than scatter.
            // Quarter turns only: greebles follow the panel grid.
            let (x, z) = if g.chance(0.5) { (tx, tz) } else { (tz, -tx) };
            let corners = [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0)];
            let fits = corners.iter().all(|k| hull.contains(p + x * half.x * k.x + z * half.y * k.y - n * 0.02, 0.01));
            if !fits {
                continue;
            }
            let shape = local.map(|q| p + x * q.x + n * (q.y - 0.01) + z * q.z);
            out.push(Part { bone: host.bone, uv_scale: host.uv_scale, ..part(shape, mat).sharp() });
        }
    }
    out
}

/// Every part of `parts` that passes `pick`, with greebles scattered over it.
pub fn greeble_all(parts: Vec<Part>, spec: Greebles) -> Vec<Part> {
    let extra: Vec<Part> = parts.iter().enumerate().flat_map(|(i, p)| scatter(p, Greebles { seed: spec.seed + i as u64 * 7919, ..spec })).collect();
    parts.into_iter().chain(extra).collect()
}
