//! Space fauna with skeletons. Each hull rides a bone; animation is a pure
//! function `phase -> Pose`.

use crate::geom::Shape;
use crate::gfx::anim::Pose;
use crate::gfx::materials::Mat::*;
use crate::gfx::model::{glow, part, GlowKind, Model, Part};
use glam::{vec2, vec3, Quat, Vec3};

crate::tweaks! {
    pub struct Tweaks {}
}

const GLOW: Vec3 = Vec3::new(0.5, 1.0, 1.0);

/// Mirror a part onto the other side's bone.
fn pair(p: Part, left: u8, right: u8) -> [Part; 2] {
    [p.clone().on(left), p.mirror_x().on(right)]
}

// Bone layout for the ray.
const BODY: u8 = 0;
const L_INNER: u8 = 1;
const L_OUTER: u8 = 2;
const R_INNER: u8 = 3;
const R_OUTER: u8 = 4;
const TAIL: [u8; 4] = [5, 6, 7, 8];

// DECISION hand-built-creatures [inferred]: The two creatures are the one hand-modelled content in the game: a 34 m manta-like lumen ray and a long void eel, both in organic materials with bioluminescent spots.
//   alt: grow creatures from a genome too, like ships.
/// A manta-like drifter, ~34 m across, lit by bioluminescent freckles.
pub fn lumen_ray() -> Model {
    let m = Model::new()
        .bone(BODY, vec3(-3.0, 0.0, 0.0))
        .bone(L_INNER, vec3(-10.0, 0.0, 0.5))
        .bone(BODY, vec3(3.0, 0.0, 0.0))
        .bone(R_INNER, vec3(10.0, 0.0, 0.5))
        .bone(BODY, vec3(0.0, 0.0, 6.0))
        .bone(TAIL[0], vec3(0.0, 0.0, 11.0))
        .bone(TAIL[1], vec3(0.0, 0.0, 16.0))
        .bone(TAIL[2], vec3(0.0, 0.0, 21.0));
    let wing_inner = part(Shape::wedge(8.0, 1.6, 10.0, 0.5).taper(0.7).shear(vec2(0.0, 0.0)).at_xyz(-7.0, 0.0, 0.0), Skin);
    let wing_outer = part(Shape::cuboid(8.0, 0.8, 7.0).taper(0.2).shear(vec2(0.6, 0.0)).at_xyz(-14.0, 0.0, 1.5), Membrane);
    let fin = part(Shape::wedge(1.4, 1.0, 4.0, 0.2).at_xyz(-2.2, -0.2, -7.5), Membrane);
    let freckle = |x: f32, z: f32| part(Shape::sphere(10, 0.45).at_xyz(x, 0.75, z), Biolume);
    let m = m
        .with(part(Shape::sphere(60, 1.0).scale(vec3(3.6, 1.6, 7.5)), Skin))
        .with(part(Shape::sphere(30, 1.0).scale(vec3(2.4, 1.0, 3.0)).at_xyz(0.0, 0.9, -1.0), Chitin))
        .with_all(pair(wing_inner, L_INNER, R_INNER))
        .with_all(pair(wing_outer, L_OUTER, R_OUTER))
        .with_all(pair(fin, BODY, BODY))
        .with_all([(-6.0, -1.0), (-8.0, 1.5), (-4.5, 2.5)].into_iter().flat_map(|(x, z)| pair(freckle(x, z), L_INNER, R_INNER)))
        .with_all([(-13.0, 1.0), (-15.5, 2.5)].into_iter().flat_map(|(x, z)| pair(freckle(x, z), L_OUTER, R_OUTER)))
        .with_all(TAIL.iter().enumerate().map(|(i, &b)| {
            let z = 8.5 + i as f32 * 5.0;
            let r = 0.9 - i as f32 * 0.18;
            part(Shape::frustum(5, r, r * 0.75, 5.2).at_xyz(0.0, 0.0, z), Chitin).on(b)
        }))
        .with(part(Shape::sphere(12, 0.6).at_xyz(0.0, 0.0, 24.0), Biolume).on(TAIL[3]));
    let m = m.glow(Glowing::at(vec3(-1.6, 0.6, -6.5), BODY)).glow(Glowing::at(vec3(1.6, 0.6, -6.5), BODY)).glow(Glowing::at(vec3(0.0, 0.0, 24.5), TAIL[3]));
    m
}

struct Glowing;
impl Glowing {
    fn at(p: Vec3, bone: u8) -> crate::gfx::model::Glow {
        crate::gfx::model::Glow { bone, ..glow(GlowKind::Steady, p, GLOW, 2.2) }
    }
}

// DECISION creature-animation [deliberate]: Animation is a pure function of phase: the ray flaps with the outer wing lagging the inner, its tail rippling behind; the eel swims by a travelling S-wave down 11 vertebrae.
//   why: organic motion from a couple of sine waves, with no animation data.
pub fn lumen_ray_pose(phase: f32) -> Pose {
    let t = phase * 1.4;
    let flap = t.sin() * 0.42;
    let flap2 = (t - 0.7).sin() * 0.5;
    let pose = Pose::rest(9)
        .shift(BODY as usize, Vec3::Y * (t + 1.5).sin() * 0.8)
        .rotate(L_INNER as usize, Quat::from_rotation_z(-flap))
        .rotate(L_OUTER as usize, Quat::from_rotation_z(-flap2))
        .rotate(R_INNER as usize, Quat::from_rotation_z(flap))
        .rotate(R_OUTER as usize, Quat::from_rotation_z(flap2));
    TAIL.iter().enumerate().fold(pose, |p, (i, &b)| p.rotate(b as usize, Quat::from_rotation_x((t - 1.0 - i as f32 * 0.6).sin() * 0.18)))
}

pub const EEL_SEGMENTS: usize = 11;

/// A long serpent that swims by a travelling wave down its spine.
pub fn void_eel() -> Model {
    let m = (1..EEL_SEGMENTS).fold(Model::new(), |m, i| m.bone((i - 1) as u8, vec3(0.0, 0.0, i as f32 * 6.0 - 3.0)));
    let segs: Vec<Part> = (0..EEL_SEGMENTS)
        .flat_map(|i| {
            let z = i as f32 * 6.0;
            let r = 3.2 * (1.0 - i as f32 / EEL_SEGMENTS as f32 * 0.75);
            let b = i as u8;
            let mut v = vec![part(Shape::frustum(7, r, r * 0.86, 6.4).at_xyz(0.0, 0.0, z), if i % 2 == 0 { Chitin } else { Skin }).on(b)];
            if i % 2 == 1 {
                v.push(part(Shape::wedge(0.5, 2.6, 4.0, 0.3).at_xyz(0.0, r + 0.8, z), Membrane).on(b));
                v.push(part(Shape::sphere(8, 0.5).at_xyz(r * 0.9, 0.3, z), Biolume).on(b));
                v.push(part(Shape::sphere(8, 0.5).at_xyz(-r * 0.9, 0.3, z), Biolume).on(b));
            }
            v
        })
        .collect();
    m.with_all(segs)
        .with(part(Shape::wedge(4.6, 2.2, 6.0, 0.6).at_xyz(0.0, 0.6, -5.0), Chitin))
        .with(part(Shape::wedge(4.0, 1.2, 5.0, 0.2).at_xyz(0.0, -1.4, -4.4), Skin))
        .with_all([-1.8, 1.8].map(|x| part(Shape::sphere(10, 0.7).at_xyz(x, 1.4, -5.2), Biolume)))
        .glow(Glowing::at(vec3(-1.8, 1.4, -5.6), 0))
        .glow(Glowing::at(vec3(1.8, 1.4, -5.6), 0))
}

pub fn void_eel_pose(phase: f32) -> Pose {
    (0..EEL_SEGMENTS).fold(Pose::rest(EEL_SEGMENTS), |p, i| {
        // Phase step ~2π/5 per segment keeps the curvature oscillating along
        // the body (a travelling S-wave) instead of accumulating into a curl.
        let w = (phase * 2.0 - i as f32 * 1.25).sin() * if i == 0 { 0.08 } else { 0.26 };
        p.rotate(i, Quat::from_rotation_y(w) * Quat::from_rotation_x(w * 0.25))
    })
}
