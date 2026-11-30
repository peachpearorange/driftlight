//! Space fauna with skeletons. Each hull rides a bone; animation is a pure
//! function `phase -> Pose`.

use crate::geom::Shape;
use crate::gfx::anim::Pose;
use crate::gfx::materials::Mat::*;
use crate::gfx::model::{glow, part, GlowKind, Model, Part};
use glam::{vec2, vec3, Quat, Vec3};

crate::tweaks! {
    /// The lumen ray: body, wings, tail and how it flaps.
    pub struct RayTweaks {
        /// Body half-width, m.
        body_width: f32 = 3.6,
        /// Body half-height, m.
        body_height: f32 = 1.6,
        /// Body half-length, m.
        body_length: f32 = 7.5,
        /// Back carapace half-width, m.
        carapace_width: f32 = 2.4,
        /// Back carapace half-height, m.
        carapace_height: f32 = 1.0,
        /// Back carapace half-length, m.
        carapace_length: f32 = 3.0,
        /// Back carapace rise above the body's centre, m.
        carapace_rise: f32 = 0.9,
        /// Back carapace shift forward, m.
        carapace_forward: f32 = 1.0,
        /// Inner wing span, m.
        wing_span: f32 = 8.0,
        /// Inner wing thickness at the root, m.
        wing_thickness: f32 = 1.6,
        /// Inner wing chord, m.
        wing_chord: f32 = 10.0,
        /// Inner wing's leading-edge thickness, m.
        wing_edge: f32 = 0.5,
        /// Inner wing's taper toward the front, 0-1.
        wing_taper: f32 = 0.7,
        /// Inner wing centre, out from the middle, m.
        wing_out: f32 = 7.0,
        /// Outer wing span, m.
        tip_span: f32 = 8.0,
        /// Outer wing thickness, m.
        tip_thickness: f32 = 0.8,
        /// Outer wing chord, m.
        tip_chord: f32 = 7.0,
        /// Outer wing's taper toward the front, 0-1.
        tip_taper: f32 = 0.2,
        /// Outer wing sweep (sideways shear per metre along).
        tip_sweep: f32 = 0.6,
        /// Outer wing centre, out from the middle, m.
        tip_out: f32 = 14.0,
        /// Outer wing centre, back from the middle, m.
        tip_back: f32 = 1.5,
        /// Cephalic fin width, m.
        fin_width: f32 = 1.4,
        /// Cephalic fin height, m.
        fin_height: f32 = 1.0,
        /// Cephalic fin length, m.
        fin_length: f32 = 4.0,
        /// Cephalic fin's front height, m.
        fin_edge: f32 = 0.2,
        /// Freckle radius, m.
        freckle: f32 = 0.45,
        /// Freckle height above the wing, m.
        freckle_rise: f32 = 0.75,
        /// Tail: first segment's centre, back from the middle, m.
        tail_start: f32 = 8.5,
        /// Tail: spacing between segments, m.
        tail_step: f32 = 5.0,
        /// Tail: segment length, m.
        tail_length: f32 = 5.2,
        /// Tail: first segment's radius, m.
        tail_radius: f32 = 0.9,
        /// Tail: radius lost per segment, m.
        tail_thinning: f32 = 0.18,
        /// Tail: each segment's front radius as a share of its back.
        tail_taper: f32 = 0.75,
        /// Tail tip bulb radius, m.
        tail_bulb: f32 = 0.6,
        /// Flap rate, radians of the stroke per unit phase.
        flap_rate: f32 = 1.4,
        /// Inner wing stroke, radians.
        flap: f32 = 0.42,
        /// Outer wing stroke, radians.
        tip_flap: f32 = 0.5,
        /// How far the outer wing lags the inner, radians of the stroke.
        tip_lag: f32 = 0.7,
        /// Body bob, m.
        bob: f32 = 0.8,
        /// Body bob's lead on the stroke, radians.
        bob_lead: f32 = 1.5,
        /// Tail swing, radians.
        tail_swing: f32 = 0.18,
        /// Tail's lag behind the stroke, radians.
        tail_lag: f32 = 1.0,
        /// Extra lag per tail segment, radians.
        tail_ripple: f32 = 0.6,
        /// Edge rounding radius, m.
        rounding: f32 = 1.5,
    }
}

crate::tweaks! {
    /// The void eel: its segments, head and how it swims.
    pub struct EelTweaks {
        /// Spacing between segments, m.
        segment_step: f32 = 6.0,
        /// Segment length (a little over the spacing, so they overlap), m.
        segment_length: f32 = 6.4,
        /// Radius at the head, m.
        radius: f32 = 3.2,
        /// Share of the radius lost from head to tail, 0-1.
        thinning: f32 = 0.75,
        /// Each segment's front radius as a share of its back.
        segment_taper: f32 = 0.86,
        /// Dorsal fin width, m.
        fin_width: f32 = 0.5,
        /// Dorsal fin height, m.
        fin_height: f32 = 2.6,
        /// Dorsal fin length, m.
        fin_length: f32 = 4.0,
        /// Dorsal fin's front height, m.
        fin_edge: f32 = 0.3,
        /// Dorsal fin's rise above the segment's top, m.
        fin_rise: f32 = 0.8,
        /// Side spot radius, m.
        spot: f32 = 0.5,
        /// Side spots' distance out, as a share of the segment radius.
        spot_out: f32 = 0.9,
        /// Side spots' height, m.
        spot_rise: f32 = 0.3,
        /// Head width, m.
        head_width: f32 = 4.6,
        /// Head height, m.
        head_height: f32 = 2.2,
        /// Head length, m.
        head_length: f32 = 6.0,
        /// Head's snout height, m.
        head_edge: f32 = 0.6,
        /// Head's rise, m.
        head_rise: f32 = 0.6,
        /// Head's centre, forward of the first segment, m.
        head_forward: f32 = 5.0,
        /// Jaw width, m.
        jaw_width: f32 = 4.0,
        /// Jaw height, m.
        jaw_height: f32 = 1.2,
        /// Jaw length, m.
        jaw_length: f32 = 5.0,
        /// Jaw's front height, m.
        jaw_edge: f32 = 0.2,
        /// Jaw's drop below the spine, m.
        jaw_drop: f32 = 1.4,
        /// Jaw's centre, forward of the first segment, m.
        jaw_forward: f32 = 4.4,
        /// Eye radius, m.
        eye: f32 = 0.7,
        /// Eyes' distance either side, m.
        eye_spread: f32 = 1.8,
        /// Eyes' height, m.
        eye_rise: f32 = 1.4,
        /// Eyes, forward of the first segment, m.
        eye_forward: f32 = 5.2,
        /// Eye glow, forward of the first segment, m.
        eye_glow_forward: f32 = 5.6,
        /// Swim rate, radians of the wave per unit phase.
        swim_rate: f32 = 2.0,
        /// Wave phase step per segment, radians (about 2π/5 keeps an S-wave).
        wave_step: f32 = 1.25,
        /// Head's swing, radians.
        head_swing: f32 = 0.08,
        /// Each body segment's swing, radians.
        swing: f32 = 0.26,
        /// Roll that goes with a swing, as a share of it.
        roll: f32 = 0.25,
        /// Edge rounding radius, m.
        rounding: f32 = 1.2,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        ray: RayTweaks,
        eel: EelTweaks,
        /// Bioluminescent glow size, m.
        glow_size: f32 = 2.2,
    }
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

struct Glowing;
impl Glowing {
    fn at(p: Vec3, bone: u8, size: f32) -> crate::gfx::model::Glow {
        crate::gfx::model::Glow { bone, ..glow(GlowKind::Steady, p, GLOW, size) }
    }
}

// DECISION hand-built-creatures [inferred]: The two creatures are the one hand-modelled content in the game: a 34 m manta-like lumen ray and a long void eel, both in organic materials with bioluminescent spots. (Tweaks: creatures.)
//   alt: grow creatures from a genome too, like ships.
/// A manta-like drifter, ~34 m across, lit by bioluminescent freckles.
pub fn lumen_ray() -> Model {
    let t = crate::tweak::tweaks();
    let (k, size) = (&t.creatures.ray, t.creatures.glow_size);
    let m = Model::new()
        .bone(BODY, vec3(-3.0, 0.0, 0.0))
        .bone(L_INNER, vec3(-10.0, 0.0, 0.5))
        .bone(BODY, vec3(3.0, 0.0, 0.0))
        .bone(R_INNER, vec3(10.0, 0.0, 0.5))
        .bone(BODY, vec3(0.0, 0.0, 6.0))
        .bone(TAIL[0], vec3(0.0, 0.0, 11.0))
        .bone(TAIL[1], vec3(0.0, 0.0, 16.0))
        .bone(TAIL[2], vec3(0.0, 0.0, 21.0));
    let wing_inner = part(Shape::wedge(k.wing_span, k.wing_thickness, k.wing_chord, k.wing_edge).taper(k.wing_taper).shear(vec2(0.0, 0.0)).at_xyz(-k.wing_out, 0.0, 0.0), Skin);
    let wing_outer = part(Shape::cuboid(k.tip_span, k.tip_thickness, k.tip_chord).taper(k.tip_taper).shear(vec2(k.tip_sweep, 0.0)).at_xyz(-k.tip_out, 0.0, k.tip_back), Membrane);
    let fin = part(Shape::wedge(k.fin_width, k.fin_height, k.fin_length, k.fin_edge).at_xyz(-2.2, -0.2, -7.5), Membrane);
    let freckle = |x: f32, z: f32| part(Shape::sphere(10, k.freckle).at_xyz(x, k.freckle_rise, z), Biolume);
    let m = m
        .with(part(Shape::sphere(60, 1.0).scale(vec3(k.body_width, k.body_height, k.body_length)), Skin))
        .with(part(Shape::sphere(30, 1.0).scale(vec3(k.carapace_width, k.carapace_height, k.carapace_length)).at_xyz(0.0, k.carapace_rise, -k.carapace_forward), Chitin))
        .with_all(pair(wing_inner, L_INNER, R_INNER))
        .with_all(pair(wing_outer, L_OUTER, R_OUTER))
        .with_all(pair(fin, BODY, BODY))
        .with_all([(-6.0, -1.0), (-8.0, 1.5), (-4.5, 2.5)].into_iter().flat_map(|(x, z)| pair(freckle(x, z), L_INNER, R_INNER)))
        .with_all([(-13.0, 1.0), (-15.5, 2.5)].into_iter().flat_map(|(x, z)| pair(freckle(x, z), L_OUTER, R_OUTER)))
        .with_all(TAIL.iter().enumerate().map(|(i, &b)| {
            let z = k.tail_start + i as f32 * k.tail_step;
            let r = k.tail_radius - i as f32 * k.tail_thinning;
            part(Shape::frustum(5, r, r * k.tail_taper, k.tail_length).at_xyz(0.0, 0.0, z), Chitin).on(b)
        }))
        .with(part(Shape::sphere(12, k.tail_bulb).at_xyz(0.0, 0.0, 24.0), Biolume).on(TAIL[3]));
    let m = m.glow(Glowing::at(vec3(-1.6, 0.6, -6.5), BODY, size)).glow(Glowing::at(vec3(1.6, 0.6, -6.5), BODY, size)).glow(Glowing::at(vec3(0.0, 0.0, 24.5), TAIL[3], size));
    m
}

// DECISION creature-animation [deliberate]: Animation is a pure function of phase: the ray flaps with the outer wing lagging the inner, its tail rippling behind; the eel swims by a travelling S-wave down 11 vertebrae.
//   why: organic motion from a couple of sine waves, with no animation data.
pub fn lumen_ray_pose(phase: f32) -> Pose {
    let tw = crate::tweak::tweaks();
    let k = &tw.creatures.ray;
    let t = phase * k.flap_rate;
    let flap = t.sin() * k.flap;
    let flap2 = (t - k.tip_lag).sin() * k.tip_flap;
    let pose = Pose::rest(9)
        .shift(BODY as usize, Vec3::Y * (t + k.bob_lead).sin() * k.bob)
        .rotate(L_INNER as usize, Quat::from_rotation_z(-flap))
        .rotate(L_OUTER as usize, Quat::from_rotation_z(-flap2))
        .rotate(R_INNER as usize, Quat::from_rotation_z(flap))
        .rotate(R_OUTER as usize, Quat::from_rotation_z(flap2));
    TAIL.iter().enumerate().fold(pose, |p, (i, &b)| p.rotate(b as usize, Quat::from_rotation_x((t - k.tail_lag - i as f32 * k.tail_ripple).sin() * k.tail_swing)))
}

pub const EEL_SEGMENTS: usize = 11;

/// A long serpent that swims by a travelling wave down its spine.
pub fn void_eel() -> Model {
    let t = crate::tweak::tweaks();
    let (k, size) = (&t.creatures.eel, t.creatures.glow_size);
    let m = (1..EEL_SEGMENTS).fold(Model::new(), |m, i| m.bone((i - 1) as u8, vec3(0.0, 0.0, i as f32 * k.segment_step - k.segment_step * 0.5)));
    let segs: Vec<Part> = (0..EEL_SEGMENTS)
        .flat_map(|i| {
            let z = i as f32 * k.segment_step;
            let r = k.radius * (1.0 - i as f32 / EEL_SEGMENTS as f32 * k.thinning);
            let b = i as u8;
            let mut v = vec![part(Shape::frustum(7, r, r * k.segment_taper, k.segment_length).at_xyz(0.0, 0.0, z), if i % 2 == 0 { Chitin } else { Skin }).on(b)];
            if i % 2 == 1 {
                v.push(part(Shape::wedge(k.fin_width, k.fin_height, k.fin_length, k.fin_edge).at_xyz(0.0, r + k.fin_rise, z), Membrane).on(b));
                v.push(part(Shape::sphere(8, k.spot).at_xyz(r * k.spot_out, k.spot_rise, z), Biolume).on(b));
                v.push(part(Shape::sphere(8, k.spot).at_xyz(-r * k.spot_out, k.spot_rise, z), Biolume).on(b));
            }
            v
        })
        .collect();
    m.with_all(segs)
        .with(part(Shape::wedge(k.head_width, k.head_height, k.head_length, k.head_edge).at_xyz(0.0, k.head_rise, -k.head_forward), Chitin))
        .with(part(Shape::wedge(k.jaw_width, k.jaw_height, k.jaw_length, k.jaw_edge).at_xyz(0.0, -k.jaw_drop, -k.jaw_forward), Skin))
        .with_all([-k.eye_spread, k.eye_spread].map(|x| part(Shape::sphere(10, k.eye).at_xyz(x, k.eye_rise, -k.eye_forward), Biolume)))
        .glow(Glowing::at(vec3(-k.eye_spread, k.eye_rise, -k.eye_glow_forward), 0, size))
        .glow(Glowing::at(vec3(k.eye_spread, k.eye_rise, -k.eye_glow_forward), 0, size))
}

pub fn void_eel_pose(phase: f32) -> Pose {
    let tw = crate::tweak::tweaks();
    let k = &tw.creatures.eel;
    (0..EEL_SEGMENTS).fold(Pose::rest(EEL_SEGMENTS), |p, i| {
        // Phase step ~2π/5 per segment keeps the curvature oscillating along
        // the body (a travelling S-wave) instead of accumulating into a curl.
        let w = (phase * k.swim_rate - i as f32 * k.wave_step).sin() * if i == 0 { k.head_swing } else { k.swing };
        p.rotate(i, Quat::from_rotation_y(w) * Quat::from_rotation_x(w * k.roll))
    })
}
