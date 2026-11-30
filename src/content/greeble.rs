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
    /// Ship-kit greebles. Sizes are in units of the scatter's typical greeble size.
    pub struct ShipKitTweaks {
        /// Armour patch: narrowest.
        plate_width_min: f32 = 1.4,
        /// Armour patch: widest.
        plate_width_max: f32 = 3.6,
        /// Armour patch: thinnest.
        plate_height_min: f32 = 0.08,
        /// Armour patch: thickest.
        plate_height_max: f32 = 0.18,
        /// Armour patch: shortest.
        plate_length_min: f32 = 1.6,
        /// Armour patch: longest.
        plate_length_max: f32 = 4.8,
        /// Chance an armour patch wears the hull's own paint.
        plate_paint: f32 = 0.68,
        /// Armour patch bevel: top face width as a share of the base.
        plate_top_width: f32 = 0.84,
        /// Armour patch bevel: top layer thickness as a share of the base.
        plate_top_height: f32 = 0.45,
        /// Armour patch bevel: top face length as a share of the base.
        plate_top_length: f32 = 0.88,
        /// Armour patch bevel: top layer centre height, in base thicknesses.
        plate_top_rise: f32 = 1.15,
        /// Housing: narrowest.
        housing_width_min: f32 = 0.55,
        /// Housing: widest.
        housing_width_max: f32 = 1.3,
        /// Housing: lowest.
        housing_height_min: f32 = 0.18,
        /// Housing: tallest.
        housing_height_max: f32 = 0.45,
        /// Housing: shortest.
        housing_length_min: f32 = 0.8,
        /// Housing: longest.
        housing_length_max: f32 = 2.0,
        /// Housing chamfer as a share of its height.
        housing_bevel: f32 = 0.25,
        /// Radiator grille: narrowest.
        grille_width_min: f32 = 0.8,
        /// Radiator grille: widest.
        grille_width_max: f32 = 1.7,
        /// Radiator grille: shortest.
        grille_length_min: f32 = 1.2,
        /// Radiator grille: longest.
        grille_length_max: f32 = 2.8,
        /// Radiator grille thickness.
        grille_thickness: f32 = 0.1,
        /// Conduit: thinnest radius.
        conduit_radius_min: f32 = 0.07,
        /// Conduit: thickest radius.
        conduit_radius_max: f32 = 0.13,
        /// Conduit: shortest.
        conduit_length_min: f32 = 2.8,
        /// Conduit: longest.
        conduit_length_max: f32 = 6.8,
        /// Chance a conduit is bare metal.
        conduit_metal: f32 = 0.5,
        /// Sensor blister: smallest radius.
        blister_radius_min: f32 = 0.22,
        /// Sensor blister: largest radius.
        blister_radius_max: f32 = 0.42,
        /// Sensor blister height as a share of its radius.
        blister_squash: f32 = 0.42,
        /// Sensor blister centre height, in radii.
        blister_rise: f32 = 0.12,
        /// Chance a sensor blister is painted rather than metal.
        blister_paint: f32 = 0.6,
        /// Blade antenna: shortest.
        antenna_min: f32 = 0.6,
        /// Blade antenna: tallest.
        antenna_max: f32 = 1.4,
        /// Blade antenna radius.
        antenna_radius: f32 = 0.035,
    }
}

crate::tweaks! {
    /// Station-kit greebles. Sizes are in units of the scatter's typical greeble size.
    pub struct StationKitTweaks {
        /// Box: narrowest.
        box_width_min: f32 = 0.6,
        /// Box: widest.
        box_width_max: f32 = 2.2,
        /// Box: lowest.
        box_height_min: f32 = 0.25,
        /// Box: tallest.
        box_height_max: f32 = 1.0,
        /// Box: shortest.
        box_length_min: f32 = 0.6,
        /// Box: longest.
        box_length_max: f32 = 2.2,
        /// Stacked box: narrowest.
        stack_width_min: f32 = 1.0,
        /// Stacked box: widest.
        stack_width_max: f32 = 2.0,
        /// Stacked box: lowest tier.
        stack_height_min: f32 = 0.3,
        /// Stacked box: tallest tier.
        stack_height_max: f32 = 0.6,
        /// Stacked box: shortest.
        stack_length_min: f32 = 1.0,
        /// Stacked box: longest.
        stack_length_max: f32 = 2.0,
        /// Stacked box: top tier's size as a share of the bottom.
        stack_top: f32 = 0.6,
        /// Pipe: thinnest radius.
        pipe_radius_min: f32 = 0.12,
        /// Pipe: thickest radius.
        pipe_radius_max: f32 = 0.3,
        /// Pipe: shortest.
        pipe_length_min: f32 = 3.0,
        /// Pipe: longest.
        pipe_length_max: f32 = 7.0,
        /// Vent: narrowest.
        vent_width_min: f32 = 1.0,
        /// Vent: widest.
        vent_width_max: f32 = 2.4,
        /// Vent: shortest.
        vent_length_min: f32 = 0.8,
        /// Vent: longest.
        vent_length_max: f32 = 1.6,
        /// Vent thickness.
        vent_thickness: f32 = 0.2,
        /// Tank: smallest radius.
        tank_radius_min: f32 = 0.5,
        /// Tank: largest radius.
        tank_radius_max: f32 = 0.9,
        /// Tank centre height, in radii (below 1 it's half-buried).
        tank_rise: f32 = 0.35,
        /// Dish: smallest radius.
        dish_radius_min: f32 = 0.5,
        /// Dish: largest radius.
        dish_radius_max: f32 = 1.0,
        /// Dish: back radius as a share of the rim.
        dish_back: f32 = 0.15,
        /// Dish: depth as a share of the rim radius.
        dish_depth: f32 = 0.5,
        /// Dish: centre height, in rim radii.
        dish_rise: f32 = 0.9,
        /// Dish stalk width, in rim radii.
        dish_stalk: f32 = 0.3,
        /// Dish stalk height, in rim radii.
        dish_stalk_height: f32 = 0.2,
        /// Dish stalk centre height, model units.
        dish_stalk_rise: f32 = 0.1,
        /// Mast: shortest.
        mast_min: f32 = 1.5,
        /// Mast: tallest.
        mast_max: f32 = 4.0,
        /// Mast radius.
        mast_radius: f32 = 0.06,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        ship: ShipKitTweaks,
        station: StationKitTweaks,
    }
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
fn ship_shape(g: &mut Gen, s: f32, hull: Mat, second: Mat, metal: Mat, k: &ShipKitTweaks) -> (Shape, Vec2, Mat) {
    match g.int(0, 11) {
        // Low-profile bevelled armour patches in the hull's own paint or structural armour.
        0..=4 => {
            let (w, h, l) = (s * g.range(k.plate_width_min, k.plate_width_max), s * g.range(k.plate_height_min, k.plate_height_max), s * g.range(k.plate_length_min, k.plate_length_max));
            let mat = if g.chance(k.plate_paint) { hull } else { second };
            let plate = Shape::cuboid(w, h, l).at_xyz(0.0, h * 0.5, 0.0).hull_with(Shape::cuboid(w * k.plate_top_width, h * k.plate_top_height, l * k.plate_top_length).at_xyz(0.0, h * k.plate_top_rise, 0.0));
            (plate, Vec2::new(w, l) * 0.5, mat)
        }
        // Compact structural housings.
        5 | 6 => {
            let (w, h, l) = (s * g.range(k.housing_width_min, k.housing_width_max), s * g.range(k.housing_height_min, k.housing_height_max), s * g.range(k.housing_length_min, k.housing_length_max));
            (Shape::chamfered(w, h, l, h * k.housing_bevel).at_xyz(0.0, h * 0.5, 0.0), Vec2::new(w, l) * 0.5, second)
        }
        // Flush radiator / cooling grilles.
        7 => {
            let (w, l) = (s * g.range(k.grille_width_min, k.grille_width_max), s * g.range(k.grille_length_min, k.grille_length_max));
            (Shape::cuboid(w, s * k.grille_thickness, l).at_xyz(0.0, s * k.grille_thickness * 0.5, 0.0), Vec2::new(w, l) * 0.5, Mat::Grille)
        }
        // Longitudinal conduits running along the hull.
        8 | 9 => {
            let (r, l) = (s * g.range(k.conduit_radius_min, k.conduit_radius_max), s * g.range(k.conduit_length_min, k.conduit_length_max));
            (Shape::cylinder(6, r, l).at_xyz(0.0, r, 0.0), Vec2::new(r, l * 0.5), if g.chance(k.conduit_metal) { metal } else { second })
        }
        // Low sensor blisters.
        10 => {
            let r = s * g.range(k.blister_radius_min, k.blister_radius_max);
            (Shape::sphere(12, r).scale(glam::vec3(1.0, k.blister_squash, 1.0)).at_xyz(0.0, r * k.blister_rise, 0.0), Vec2::splat(r), if g.chance(k.blister_paint) { second } else { metal })
        }
        // Short comms blade antenna.
        _ => {
            let h = s * g.range(k.antenna_min, k.antenna_max);
            (Shape::cylinder(4, s * k.antenna_radius, h).rot_x(FRAC_PI_2).at_xyz(0.0, h * 0.5, 0.0), Vec2::splat(s * k.antenna_radius), metal)
        }
    }
}

/// One greeble in its local frame (x along the face, y out of it, z across),
/// sitting on y = 0, plus the half-extent of its footprint.
fn shape(g: &mut Gen, s: f32, k: &StationKitTweaks) -> (Shape, Vec2, Mat) {
    let mat = MATS[g.int(0, MATS.len() as i32 - 1) as usize];
    match g.int(0, 9) {
        // Plain boxes and stacked boxes are the bread and butter.
        0..=3 => {
            let (w, h, l) = (s * g.range(k.box_width_min, k.box_width_max), s * g.range(k.box_height_min, k.box_height_max), s * g.range(k.box_length_min, k.box_length_max));
            (Shape::cuboid(w, h, l).at_xyz(0.0, h * 0.5, 0.0), Vec2::new(w, l) * 0.5, mat)
        }
        4 => {
            let (w, h, l) = (s * g.range(k.stack_width_min, k.stack_width_max), s * g.range(k.stack_height_min, k.stack_height_max), s * g.range(k.stack_length_min, k.stack_length_max));
            let top = Shape::cuboid(w * k.stack_top, h, l * k.stack_top).at_xyz(0.0, h * 1.5, 0.0);
            (Shape::cuboid(w, h, l).at_xyz(0.0, h * 0.5, 0.0).hull_with(top), Vec2::new(w, l) * 0.5, mat)
        }
        // A pipe run lying on the surface.
        5 => {
            let (r, l) = (s * g.range(k.pipe_radius_min, k.pipe_radius_max), s * g.range(k.pipe_length_min, k.pipe_length_max));
            (Shape::cylinder(6, r, l).at_xyz(0.0, r, 0.0), Vec2::new(r, l * 0.5), Mat::Chrome)
        }
        // A low vent block.
        6 => {
            let (w, l) = (s * g.range(k.vent_width_min, k.vent_width_max), s * g.range(k.vent_length_min, k.vent_length_max));
            (Shape::cuboid(w, s * k.vent_thickness, l).at_xyz(0.0, s * k.vent_thickness * 0.5, 0.0), Vec2::new(w, l) * 0.5, Mat::Grille)
        }
        // A half-buried tank.
        7 => {
            let r = s * g.range(k.tank_radius_min, k.tank_radius_max);
            (Shape::sphere(18, r).at_xyz(0.0, r * k.tank_rise, 0.0), Vec2::splat(r), Mat::Plate)
        }
        // A dish on a short stalk.
        8 => {
            let r = s * g.range(k.dish_radius_min, k.dish_radius_max);
            let dish = Shape::frustum(10, r, r * k.dish_back, r * k.dish_depth).rot_x(-FRAC_PI_2).at_xyz(0.0, r * k.dish_rise, 0.0);
            (dish.hull_with(Shape::cuboid(r * k.dish_stalk, r * k.dish_stalk_height, r * k.dish_stalk).at_xyz(0.0, k.dish_stalk_rise, 0.0)), Vec2::splat(r * k.dish_stalk), Mat::Plate)
        }
        // An antenna mast.
        _ => {
            let h = s * g.range(k.mast_min, k.mast_max);
            (Shape::cylinder(4, s * k.mast_radius, h).rot_x(FRAC_PI_2).at_xyz(0.0, h * 0.5, 0.0), Vec2::splat(s * k.mast_radius), Mat::Chrome)
        }
    }
}

/// Scatter greebles over the faces of `host` that pass the rules.
pub fn scatter(host: &Part, spec: Greebles) -> Vec<Part> {
    let Some(hull) = convex_hull(&host.shape.points) else { return vec![] };
    let tw = crate::tweak::tweaks();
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
                Kit::Station => shape(&mut g, spec.size, &tw.greeble.station),
                Kit::Ship(hull, second, metal) => ship_shape(&mut g, spec.size, hull, second, metal, &tw.greeble.ship),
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
