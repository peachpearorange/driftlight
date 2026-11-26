//! Procedural ships, in the spirit of Limit Theory.
//!
//! A ship's model is a pure function of its [`DesignKey`]. The design
//! (`sim::design`) has already decided *what* the ship is — its role, size,
//! hull **form** and **motifs** — and the faction's design language says *how*
//! that faction builds: cross-section profile, rounding, proportions, bare
//! metal or paint, and habits such as wings, pods or fins. This module turns
//! that into convex hulls.
//!
//! Generation is a fold of *features* over an empty model, each
//! `Ctx -> Model -> Model`. Every feature draws from its own forked
//! generator, so adding or tweaking one never reshuffles the others. The body
//! comes first (one builder per form) and leaves behind a *spine* of
//! cross-sections that later features use to find somewhere to attach.

use super::greeble::{greeble_all, Greebles, Kit};
use crate::fp::{lerp, smoothstep};
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, Facing, GlowKind::*, Layer, Model, Part};
use crate::rng::{mix64, Gen, Rng};
use crate::sim::design::{Design, DesignKey, Form, Motif, Role};
use crate::sim::faction::Faction;
use glam::{vec2, vec3, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

// ---- per-design style ---------------------------------------------------------------

/// The shape of a hull cross-section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Profile {
    /// Regular polygon (3 = triangle, 4 = slab, 8 = near round).
    Ngon(usize),
    /// Superellipse with this exponent (2 = ellipse, 6 = rounded box).
    Squircle(f32),
    /// Flat deck, deep V keel.
    Keel,
    /// Wide and thin with knife edges.
    Lens,
    /// A square on its corner.
    Diamond,
}

/// Visual knobs for one design: the faction's language bent by the motifs.
/// All tendencies are in [0,1] unless stated otherwise.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub profile: Profile,
    /// Edge rounding as a fraction of hull width.
    pub round: f32,
    /// Smooth (moulded) shading on the main hull.
    pub organic: bool,
    pub slender: f32,
    /// Height / width.
    pub flat: f32,
    pub wings: f32,
    pub sweep: f32,
    pub nacelles: f32,
    pub fins: f32,
    pub spikes: f32,
    pub greebles: f32,
    pub struts: f32,
    pub asym: f32,
    pub banding: f32,
    /// Share of hull panels left as bare metal.
    pub metal: f32,
    pub hot_engines: bool,
}

fn style(d: &Design, f: &Faction, g: &mut Gen) -> Style {
    let l = &f.language;
    let has = |m: Motif| d.has(m);
    let mut st = Style {
        profile: match (l.sides, g.int(0, 4)) {
            (s, 0) if s >= 6 => Profile::Squircle(l.squircle),
            (_, 1) if l.squircle > 4.5 => Profile::Squircle(l.squircle),
            (s, 2) if s <= 5 => Profile::Keel,
            (s, _) => Profile::Ngon(s),
        },
        round: l.round * g.range(0.7, 1.3),
        organic: false,
        slender: l.slender * g.range(0.92, 1.08),
        flat: l.flat * g.range(0.88, 1.12),
        wings: l.wings,
        sweep: l.sweep + g.range(-0.15, 0.15),
        nacelles: l.nacelles,
        fins: l.fins,
        spikes: 0.0,
        greebles: l.greebles,
        struts: 0.0,
        asym: l.asym,
        banding: l.banding,
        metal: l.metal,
        hot_engines: l.hot_engines,
    };
    if has(Motif::Sleek) {
        st.slender *= 1.18;
        st.flat *= 0.8;
        st.round = st.round.max(0.12) * 1.3;
        st.greebles *= 0.5;
        if g.chance(0.5) {
            st.profile = Profile::Lens;
        }
    }
    if has(Motif::Armoured) || has(Motif::Monolith) {
        st.round *= 0.35;
        st.profile = match g.int(0, 2) {
            0 => Profile::Ngon(4),
            1 => Profile::Ngon(6),
            _ => Profile::Squircle(8.0),
        };
        st.flat = st.flat.max(0.65);
    }
    if has(Motif::Organic) || has(Motif::Bulbous) {
        st.organic = true;
        st.round = st.round.max(0.22) * 1.6;
        st.profile = Profile::Squircle(g.range(2.0, 2.6));
        st.greebles *= 0.3;
        st.fins *= 0.4;
    }
    if has(Motif::Crystal) {
        st.round = 0.0;
        st.profile = if g.chance(0.5) { Profile::Diamond } else { Profile::Ngon(*g.pick(&[3, 5, 6])) };
    }
    if has(Motif::Winged) {
        st.wings = 1.0;
    }
    if has(Motif::Podded) {
        st.nacelles = 1.0;
    }
    if has(Motif::Spined) {
        st.spikes = 0.9;
        st.fins = st.fins.max(0.6);
    }
    if has(Motif::Trussed) {
        st.struts = 1.0;
    }
    if has(Motif::Industrial) {
        st.struts = st.struts.max(0.6);
        st.greebles = st.greebles.max(0.85);
    }
    if has(Motif::Asymmetric) {
        st.asym = st.asym.max(0.7);
    }
    if has(Motif::Chrome) {
        st.metal = st.metal.max(0.8);
    }
    if has(Motif::Stacked) {
        st.flat = st.flat.max(0.8);
    }
    st
}

// ---- size ------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Spec {
    role: Role,
    length: f32,
    width: f32,
    /// Hull sections from nose to tail.
    sections: usize,
    /// Weapon hardpoints (high slots).
    turrets: usize,
}

fn spec(d: &Design, st: &Style) -> Spec {
    let r = d.hull.radius;
    let (w, n) = match d.key.role {
        Role::Courier => (0.62, 4),
        Role::Fighter => (0.5, 4),
        Role::Gunship => (0.46, 5),
        Role::Hauler => (0.42, 6 + d.key.tier as usize),
        Role::Miner => (0.55, 5),
        Role::Capital => (0.36, 7),
    };
    // Long ships get slimmer as they get longer; the envelope stays ~2r.
    let length = 1.85 * r * st.slender.sqrt().min(1.12);
    Spec { role: d.key.role, length, width: w * r / st.slender.sqrt(), sections: n, turrets: d.hull.high as usize }
}

// ---- the spine ---------------------------------------------------------------------------

/// One cross-section of the main hull.
#[derive(Clone, Copy, Debug)]
struct Section {
    z: f32,
    w: f32,
    h: f32,
    y: f32,
    x: f32,
}

impl Section {
    fn top(&self) -> f32 {
        self.y + self.h * 0.5
    }
    fn bottom(&self) -> f32 {
        self.y - self.h * 0.5
    }
}

/// A square-section beam between two points.
fn beam(a: Vec3, b: Vec3, r: f32) -> Shape {
    let d = (b - a).normalize_or_zero();
    let u = d.any_orthonormal_vector() * r;
    let v = d.cross(u);
    Shape::from_points([a, b].into_iter().flat_map(|p| [p + u + v, p + u - v, p - u + v, p - u - v]))
}

/// The outline of a section in its own plane.
fn outline(s: &Section, prof: Profile) -> Vec<Vec2> {
    let (a, b) = (s.w * 0.5, s.h * 0.5);
    match prof {
        Profile::Ngon(n) => {
            let k = 1.0 / (PI / n as f32).cos();
            (0..n)
                .map(|i| {
                    let t = TAU * i as f32 / n as f32 + PI / n as f32 + if n % 2 == 1 { FRAC_PI_2 - PI / n as f32 } else { 0.0 };
                    vec2(t.cos() * a * k, t.sin() * b * k)
                })
                .collect()
        }
        Profile::Squircle(e) => Shape::superellipse(12, a, b, e),
        Profile::Keel => vec![vec2(a, b * 0.6), vec2(a * 0.7, b), vec2(-a * 0.7, b), vec2(-a, b * 0.6), vec2(-a * 0.55, -b * 0.4), vec2(0.0, -b * 1.1), vec2(a * 0.55, -b * 0.4)],
        Profile::Lens => vec![vec2(a * 1.1, 0.0), vec2(a * 0.6, b), vec2(-a * 0.6, b), vec2(-a * 1.1, 0.0), vec2(-a * 0.6, -b * 0.8), vec2(a * 0.6, -b * 0.8)],
        Profile::Diamond => vec![vec2(a * 1.1, 0.0), vec2(0.0, b * 1.1), vec2(-a * 1.1, 0.0), vec2(0.0, -b * 1.1)],
    }
}

fn ring(s: &Section, prof: Profile) -> impl Iterator<Item = Vec3> + '_ {
    outline(s, prof).into_iter().map(move |p| vec3(s.x + p.x, s.y + p.y, s.z))
}

/// A lofted segment between two sections.
fn loft(a: &Section, b: &Section, prof: Profile) -> Shape {
    Shape::from_points(ring(a, prof).chain(ring(b, prof)).collect::<Vec<_>>())
}

/// Everything a feature may consult.
struct Ctx {
    d: Rc<Design>,
    st: Style,
    sp: Spec,
    /// Attachment envelope: where the hull is, nose to tail.
    spine: Vec<Section>,
    /// Half-span of the widest structure (wingtips, twin hulls, discs).
    span: f32,
    paint: Mat,
    accent: Mat,
    metal: Mat,
    lamp: Mat,
    lamp_color: Vec3,
    rng: Rng,
}

impl Ctx {
    /// A generator private to one feature.
    fn gen(&self, feature: u64) -> Gen {
        Gen::seeded(self.rng.fork(feature).next_u64().0)
    }
    fn has(&self, m: Motif) -> bool {
        self.d.has(m)
    }
    fn tail(&self) -> Section {
        *self.spine.last().unwrap()
    }
    /// The hull section at (interpolated) position `t` ∈ [0,1] nose→tail.
    fn at(&self, t: f32) -> Section {
        let n = self.spine.len() - 1;
        let x = t.clamp(0.0, 1.0) * n as f32;
        let i = (x.floor() as usize).min(n - 1);
        let (a, b, f) = (self.spine[i], self.spine[i + 1], x - i as f32);
        Section { z: lerp(a.z, b.z, f), w: lerp(a.w, b.w, f), h: lerp(a.h, b.h, f), y: lerp(a.y, b.y, f), x: 0.0 }
    }
    fn max_w(&self) -> f32 {
        self.spine.iter().map(|s| s.w).fold(0.0, f32::max)
    }
    fn engine_mat(&self) -> Mat {
        if self.st.hot_engines { EngineHot } else { EngineCold }
    }
    fn engine_color(&self) -> Vec3 {
        if self.st.hot_engines { vec3(1.0, 0.65, 0.3) } else { vec3(0.4, 0.85, 1.0) }
    }
    /// Mirror a part across X unless the style rolls asymmetry.
    fn pair(&self, g: &mut Gen, p: Part) -> Vec<Part> {
        if g.chance(self.st.asym * 0.5) { vec![p] } else { vec![p.clone(), p.mirror_x()] }
    }
    /// Material for hull plating: paint mostly, the odd accent band, bare
    /// metal as the language prefers, ceramic tiles up front if that's the motif.
    fn plate(&self, g: &mut Gen, i: usize, n: usize) -> Mat {
        let front = i * 3 < n;
        if self.has(Motif::Ceramic) && (front || g.chance(0.25)) {
            return Ceramic;
        }
        if g.chance(self.st.metal * 0.7) {
            return self.metal;
        }
        if g.chance(self.st.banding * 0.35) {
            return *g.pick(&[self.accent, DarkPlate, Gunmetal]);
        }
        self.paint
    }
    fn crewed(&self) -> bool {
        matches!(self.sp.role, Role::Capital | Role::Hauler) || (self.sp.role == Role::Gunship && self.sp.length > 20.0)
    }
    /// Window rows or a light strip for a hull segment.
    fn dress(&self, p: Part, i: usize, accent_band: bool) -> Part {
        let rows = if self.sp.role == Role::Capital { 3 } else { 1 };
        if self.crewed() && i % 2 == 1 {
            p.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.3, 0.7).rows(rows).pitch((self.sp.width * 0.04).max(0.35)).glow(2.0).seed(i as f32 * 3.7 + self.sp.length))
        } else if accent_band {
            p.layer(Layer::strip(self.lamp, Vec3::Y).facing(Facing::Side).band(0.46, 0.54).pitch((self.sp.length * 0.05).max(0.6)).glow(3.0))
        } else {
            p
        }
    }
    fn greeble_kit(&self, salt: u64) -> Greebles {
        let size = (self.sp.width * 0.07).max(0.12);
        let density = 10.0 * (0.4 + self.st.greebles) / (size * size);
        Greebles::new(size, density, self.rng.fork(salt).next_u64().0).axis(Vec3::Z).facing(Facing::Side).band(0.04, 0.96).kit(Kit::Ship(self.paint))
    }
}

/// The keel profile: nose taper, mid bulge, tail flare, a hump.
fn sections(g: &mut Gen, st: &Style, sp: &Spec, n: usize, width: f32) -> Vec<Section> {
    let len = sp.length;
    let nose_w = g.range(0.15, 0.55);
    let nose_len = g.range(0.18, 0.45);
    let tail_w = g.range(0.55, 1.0);
    let bulge = g.range(-0.12, 0.3);
    let hump = g.range(-0.05, 0.14);
    let flat = st.flat * g.range(0.85, 1.2) * if sp.role == Role::Hauler { 1.3 } else { 1.0 };
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let w = width * lerp(nose_w, 1.0, smoothstep(0.0, nose_len, t)) * lerp(1.0, tail_w, smoothstep(0.6, 1.0, t)) * (1.0 + bulge * (t * PI).sin()) * g.range(0.92, 1.08);
            let h = w * flat * g.range(0.9, 1.1);
            Section { z: (t - 0.45) * len, w, h, y: hump * width * (t * PI).sin(), x: 0.0 }
        })
        .collect()
}

// ---- bodies ----------------------------------------------------------------------------

/// What a body builder hands on: its parts and the attachment spine.
struct Body {
    parts: Vec<Part>,
    spine: Vec<Section>,
    span: f32,
}

/// Lofted segments along a keel, with a small seam between them.
fn lofted(c: &Ctx, g: &mut Gen, sections: &[Section], prof: Profile) -> Vec<Part> {
    let n = sections.len() - 1;
    let band = g.int(1, (n as i32 - 2).max(1)) as usize;
    sections
        .windows(2)
        .enumerate()
        .map(|(i, s)| {
            let gap = (s[1].z - s[0].z) * 0.02;
            let a = Section { z: s[0].z + gap, ..s[0] };
            let b = Section { z: s[1].z - gap, ..s[1] };
            let mat = if i == band && g.chance(0.6) { c.accent } else { c.plate(g, i, n) };
            let p = part(loft(&a, &b, prof), mat);
            // Organic hulls are moulded: soft normals across the facets.
            let p = if c.st.organic { p.soft() } else { p };
            c.dress(p, i, i == band)
        })
        .collect()
}

fn body_spine(c: &Ctx, g: &mut Gen) -> Body {
    let spine = sections(g, &c.st, &c.sp, c.sp.sections, c.sp.width);
    let parts = greeble_all(lofted(c, g, &spine, c.st.profile), c.greeble_kit(11));
    Body { span: c.sp.width * 0.5, parts, spine }
}

/// Twin hulls joined by a deck.
fn body_twin(c: &Ctx, g: &mut Gen) -> Body {
    let w = c.sp.width;
    let hull_w = w * g.range(0.38, 0.5);
    let gap = w * g.range(0.35, 0.6);
    let x = (hull_w + gap) * 0.5;
    let base = sections(g, &c.st, &c.sp, c.sp.sections, hull_w);
    let left: Vec<Section> = base.iter().map(|s| Section { x, ..*s }).collect();
    let mut parts = lofted(c, g, &left, c.st.profile);
    let mirrored: Vec<Part> = parts.iter().cloned().map(Part::mirror_x).collect();
    parts.extend(mirrored);
    // The deck: a flat slab spanning the gap over the middle of the hulls.
    let (a, b) = (base[base.len() / 4], base[base.len() * 3 / 4]);
    let deck_h = a.h.min(b.h) * g.range(0.25, 0.45);
    let y = (a.y + b.y) * 0.5 + if g.chance(0.5) { a.h * 0.25 } else { 0.0 };
    parts.push(part(Shape::chamfered(gap + hull_w * 0.6, deck_h, (b.z - a.z) * g.range(0.7, 1.0), deck_h * 0.3).at_xyz(0.0, y, (a.z + b.z) * 0.5), c.paint));
    // A central pod forward, or not.
    if g.chance(0.6) {
        let s = base[1];
        let l = c.sp.length * g.range(0.3, 0.45);
        parts.push(part(Shape::capsule(24, gap * 0.35, l).at_xyz(0.0, y, s.z + l * 0.3), c.accent).smooth());
    }
    let parts = greeble_all(parts, c.greeble_kit(12));
    let spine = base.iter().map(|s| Section { w: s.w * 0.6 + gap, ..*s }).collect();
    Body { parts, spine, span: x + hull_w * 0.5 }
}

/// A core threaded through a ring (or two), on spokes.
fn body_ring(c: &Ctx, g: &mut Gen) -> Body {
    let core_w = c.sp.width * g.range(0.5, 0.7);
    let spine = sections(g, &c.st, &c.sp, c.sp.sections, core_w);
    let mut parts = lofted(c, g, &spine, c.st.profile);
    let rings = if c.sp.role == Role::Capital && g.chance(0.5) { 2 } else { 1 };
    let mut span: f32 = core_w * 0.5;
    for k in 0..rings {
        let t = if rings == 1 { g.range(0.45, 0.65) } else { 0.35 + 0.35 * k as f32 };
        let s = spine[((spine.len() - 1) as f32 * t) as usize];
        let r_out = c.sp.width * g.range(0.9, 1.2);
        let r_in = r_out - c.sp.width * g.range(0.12, 0.22);
        let thick = c.sp.length * g.range(0.05, 0.1);
        let segs = *g.pick(&[8usize, 10, 12, 16]);
        let mat = if g.chance(0.5) { c.metal } else { c.accent };
        let windows = c.crewed();
        for i in 0..segs {
            let a0 = i as f32 / segs as f32 * TAU;
            let a1 = (i as f32 + 0.94) / segs as f32 * TAU;
            let p = part(Shape::ring_segment(r_in, r_out, thick, a0, a1).at_xyz(0.0, s.y, s.z), mat);
            parts.push(if windows { p.layer(Layer::windows(Vec3::Z).around(vec3(0.0, s.y, s.z)).facing(Facing::Out).band(0.2, 0.8).rows(2).pitch(0.6).seed(i as f32)) } else { p });
        }
        let spokes = *g.pick(&[2usize, 3, 4]);
        for i in 0..spokes {
            let a = i as f32 / spokes as f32 * TAU + FRAC_PI_2;
            let d = vec3(a.cos(), a.sin(), 0.0);
            parts.push(part(beam(vec3(0.0, s.y, s.z) + d * s.w * 0.3, vec3(0.0, s.y, s.z) + d * r_in, thick * 0.18), DarkPlate).sharp());
        }
        span = span.max(r_out);
    }
    Body { parts: greeble_all(parts, c.greeble_kit(13)), spine, span }
}

/// A flat arrowhead with a raised fuselage.
fn body_delta(c: &Ctx, g: &mut Gen) -> Body {
    let fuse_w = c.sp.width * g.range(0.45, 0.6);
    let spine = sections(g, &c.st, &c.sp, c.sp.sections, fuse_w);
    let mut parts = lofted(c, g, &spine, c.st.profile);
    let span = c.sp.width * g.range(1.0, 1.5);
    let thick = spine[spine.len() / 2].h * g.range(0.18, 0.3);
    let (nose, tail) = (spine[1].z, spine[spine.len() - 1].z);
    let y = spine[spine.len() / 2].y - spine[spine.len() / 2].h * g.range(0.0, 0.3);
    let notch = g.range(0.0, 0.25) * (tail - nose);
    let wing = |x: f32| {
        Shape::from_points([
            vec3(0.0, y + thick * 0.5, nose),
            vec3(0.0, y - thick * 0.5, nose),
            vec3(x, y + thick * 0.15, tail - notch),
            vec3(x, y - thick * 0.15, tail - notch),
            vec3(x * 0.85, y + thick * 0.2, tail),
            vec3(x * 0.85, y - thick * 0.2, tail),
            vec3(0.0, y + thick * 0.5, tail),
            vec3(0.0, y - thick * 0.5, tail),
        ])
    };
    let mat = if g.chance(0.5) { c.accent } else { c.paint };
    parts.push(part(wing(span), mat));
    parts.push(part(wing(span), mat).mirror_x());
    Body { parts: greeble_all(parts, c.greeble_kit(14)), spine, span }
}

/// Stacked blocks and slabs.
fn body_block(c: &Ctx, g: &mut Gen) -> Body {
    let spine = sections(g, &c.st, &c.sp, c.sp.sections, c.sp.width);
    let n = spine.len() - 1;
    let chamfer = g.range(0.0, 0.25);
    let mut parts = vec![];
    for i in 0..n {
        let (a, b) = (spine[i], spine[i + 1]);
        let w = a.w.max(b.w) * g.range(0.85, 1.05);
        let h = a.h.max(b.h) * g.range(0.85, 1.1);
        let l = (b.z - a.z) * g.range(0.82, 0.98);
        let y = (a.y + b.y) * 0.5 + h * g.range(-0.08, 0.08);
        let mat = c.plate(g, i, n);
        let shape = if chamfer > 0.05 { Shape::chamfered(w, h, l, w.min(h) * chamfer) } else { Shape::cuboid(w, h, l) };
        let shape = if i == 0 { shape.taper(g.range(0.5, 0.85)) } else { shape };
        parts.push(c.dress(part(shape.at_xyz(0.0, y, (a.z + b.z) * 0.5), mat), i, false));
        // A second tier on some blocks.
        if (c.has(Motif::Stacked) || g.chance(0.25)) && i > 0 && i + 1 < n && g.chance(0.6) {
            let h2 = h * g.range(0.35, 0.6);
            parts.push(part(Shape::chamfered(w * g.range(0.55, 0.85), h2, l * g.range(0.6, 0.95), h2 * chamfer).at_xyz(0.0, y + h * 0.5 + h2 * 0.5, (a.z + b.z) * 0.5), *g.pick(&[c.paint, c.accent, DarkPlate])));
        }
    }
    Body { parts: greeble_all(parts, c.greeble_kit(15)), spine, span: c.sp.width * 0.55 }
}

/// A thin keel carrying pods.
fn body_spindle(c: &Ctx, g: &mut Gen) -> Body {
    let keel_w = c.sp.width * g.range(0.25, 0.38);
    let spine = sections(g, &c.st, &c.sp, c.sp.sections, keel_w);
    let sides = *g.pick(&[4, 6, 8]);
    let mut parts = lofted(c, g, &spine, Profile::Ngon(sides));
    let n = g.int(1, 3);
    let round_pods = g.chance(0.5) || c.st.organic;
    let mut span: f32 = keel_w;
    for k in 0..n {
        let t = 0.3 + 0.45 * k as f32 / n.max(1) as f32 + g.range(-0.05, 0.05);
        let s = spine[((spine.len() - 1) as f32 * t).round() as usize];
        let r = c.sp.width * g.range(0.16, 0.26);
        let l = c.sp.length * g.range(0.16, 0.28);
        let x = s.w * 0.5 + r * g.range(1.1, 1.6);
        let pod = if round_pods { Shape::capsule(24, r, l) } else { Shape::chamfered(r * 2.0, r * 2.0, l, r * 0.4) };
        let mat = *g.pick(&[c.paint, c.accent, c.metal]);
        let pod = part(pod.at_xyz(x, s.y, s.z), mat);
        let pod = if round_pods { pod.smooth() } else { pod };
        let arm = part(beam(vec3(s.w * 0.3, s.y, s.z), vec3(x, s.y, s.z), r * 0.25), DarkPlate).sharp();
        let both = c.pair(g, pod).into_iter().chain(c.pair(g, arm));
        parts.extend(both);
        // Sometimes a dorsal pod too.
        if g.chance(0.35) {
            parts.push(part(Shape::chamfered(r * 1.6, r * 1.2, l * 0.8, r * 0.3).at_xyz(0.0, s.top() + r * 0.7, s.z), mat));
        }
        span = span.max(x + r);
    }
    Body { parts: greeble_all(parts, c.greeble_kit(16)), spine, span }
}

/// A saucer with a stern.
fn body_disc(c: &Ctx, g: &mut Gen) -> Body {
    let r = c.sp.length * g.range(0.36, 0.46);
    let t = r * g.range(0.18, 0.3);
    let zc = -c.sp.length * 0.08;
    let sides = if c.st.organic || matches!(c.st.profile, Profile::Squircle(_)) { 32 } else { *g.pick(&[6usize, 8, 12, 24]) };
    let mut parts = vec![part(Shape::lens(sides, r, t).at_xyz(0.0, 0.0, zc), c.paint).layer(Layer::strip(c.lamp, Vec3::Y).facing(Facing::Side).band(0.42, 0.58).pitch(1.0).glow(3.0))];
    // A second, smaller disc stacked on top or a dome.
    if g.chance(0.5) {
        parts.push(part(Shape::lens(sides, r * 0.6, t * 0.9).at_xyz(0.0, t * 0.45, zc), c.accent));
    } else {
        parts.push(part(Shape::sphere(40, r * 0.32).scale(vec3(1.0, 0.45, 1.0)).at_xyz(0.0, t * 0.35, zc), Glass).smooth());
    }
    // Stern: a short keel behind the disc carrying the engines.
    let stern_w = r * g.range(0.35, 0.55);
    let n = 3;
    let spine: Vec<Section> = (0..=n)
        .map(|i| {
            let k = i as f32 / n as f32;
            let z = lerp(zc - r * 0.6, zc + r + c.sp.length * 0.12, k);
            let w = if k < 0.6 { lerp(r * 1.4, stern_w, k / 0.6) } else { stern_w };
            Section { z, w, h: t * 1.2, y: 0.0, x: 0.0 }
        })
        .collect();
    let stern = [Section { w: stern_w * 0.9, ..spine[1] }, spine[2], spine[3]];
    parts.extend(lofted(c, g, &stern, c.st.profile));
    Body { parts: greeble_all(parts, c.greeble_kit(17)), spine, span: r }
}

/// Bulbs strung on a keel.
fn body_cluster(c: &Ctx, g: &mut Gen) -> Body {
    let spine = sections(g, &c.st, &c.sp, c.sp.sections, c.sp.width);
    let n = spine.len() - 1;
    let mut parts = vec![];
    let squash = g.range(0.6, 1.0);
    for i in 0..n {
        let (a, b) = (spine[i], spine[i + 1]);
        let s = Section { z: (a.z + b.z) * 0.5, w: (a.w + b.w) * 0.5, h: (a.h + b.h) * 0.5, y: (a.y + b.y) * 0.5, x: 0.0 };
        let len = (b.z - a.z) * g.range(0.9, 1.2);
        let mat = c.plate(g, i, n);
        let bulb = Shape::sphere(48, 0.5).scale(vec3(s.w, s.h.max(s.w * squash), len)).at_xyz(0.0, s.y, s.z);
        parts.push(c.dress(part(bulb, mat).smooth(), i, false));
        if i + 1 < n {
            parts.push(part(Shape::cylinder(10, s.w * 0.22, len * 0.6).at_xyz(0.0, s.y, b.z), DarkPlate));
        }
    }
    // Satellite bulbs.
    for _ in 0..g.int(0, 2) {
        let s = spine[g.int(1, n as i32 - 1) as usize];
        let r = s.w * g.range(0.25, 0.4);
        let p = part(Shape::sphere(32, r).at_xyz(s.w * 0.5 + r * 0.6, s.y - s.h * 0.2, s.z), c.accent).smooth();
        parts.extend(c.pair(g, p));
    }
    Body { parts, spine, span: c.sp.width * 0.6 }
}

// ---- features ----------------------------------------------------------------------------

type Feature = fn(&Ctx, Model) -> Model;

/// Extra plate on the flanks; a broad armoured prow on hammerheads.
fn armour(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(20);
    let mut m = m;
    if c.has(Motif::Armoured) || c.has(Motif::Monolith) {
        let n = g.int(2, 4);
        let plates: Vec<Part> = (0..n)
            .map(|i| {
                let s = c.at(0.2 + 0.6 * (i as f32 + 0.5) / n as f32);
                let (h, l) = (s.h * g.range(0.5, 0.85), c.sp.length * g.range(0.1, 0.18));
                let th = (s.w * 0.08).max(0.12);
                part(Shape::chamfered(th, h, l, th * 0.4).taper(0.85).at_xyz(s.w * 0.5 + th * 0.4, s.y, s.z), *g.pick(&[c.paint, Gunmetal, DarkPlate])).sharp()
            })
            .collect();
        m = m.symmetric(plates);
    }
    if c.has(Motif::Hammerhead) {
        let s = c.at(0.08);
        let w = c.span.max(c.max_w() * 0.6) * g.range(1.6, 2.2);
        let h = c.at(0.3).h * g.range(0.45, 0.7);
        let l = c.sp.length * g.range(0.1, 0.16);
        m = m.with(part(Shape::chamfered(w, h, l, h * 0.35).at_xyz(0.0, s.y, s.z), *g.pick(&[c.paint, c.accent, Gunmetal])).layer(Layer::overlay(Hazard, Vec3::Z).band(0.0, 0.15).facing(Facing::Toward(Vec3::NEG_Z))));
        m = m.glows_symmetric([glow(Blink, vec3(w * 0.5, s.y, s.z), vec3(1.0, 0.3, 0.2), 0.9)]);
    }
    m
}

/// Cockpit canopy for small craft; a stepped bridge tower for large ones.
fn bridge(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(2);
    match c.sp.role {
        Role::Capital | Role::Gunship | Role::Hauler => {
            let t = g.range(0.55, 0.8);
            let s = c.at(t);
            let (w, h, l) = (s.w * g.range(0.3, 0.5), s.h * g.range(0.35, 0.6), (c.sp.length * 0.14).max(2.0));
            let base = s.top() - h * 0.1;
            let tower = match g.int(0, 2) {
                0 => Shape::cuboid(w, h, l).taper(0.7),
                1 => Shape::chamfered(w, h, l, w * 0.25).taper(0.8),
                _ => Shape::loft(&Shape::superellipse(10, w * 0.5, h * 0.5, 3.0), l, 0.75),
            };
            m.with(part(tower.at_xyz(0.0, base + h * 0.5, s.z), c.paint))
                .with(part(Shape::cuboid(w * 1.15, h * 0.35, l * 0.5).taper(0.8).at_xyz(0.0, base + h * 1.1, s.z - l * 0.15), Windows))
                .with(part(Shape::cuboid(w * 0.9, h * 0.22, l * 0.25).at_xyz(0.0, base + h * 1.1, s.z - l * 0.45), Glass))
                .with(part(Shape::cylinder(6, 0.08 * w, h * 1.4).rot_x(-FRAC_PI_2).at_xyz(0.0, base + h * 1.8, s.z + l * 0.2), Chrome).sharp())
        }
        _ => {
            let t = g.range(0.12, 0.32);
            let s = c.at(t);
            let w = s.w * g.range(0.4, 0.62);
            let l = c.sp.length * g.range(0.18, 0.3);
            let canopy = match g.int(0, 2) {
                0 => Shape::sphere(40, 1.0).scale(vec3(w * 0.5, s.h * 0.35, l * 0.5)),
                1 => Shape::teardrop(32, w * 0.45, l).scale(vec3(1.0, s.h * 0.7 / w, 1.0)),
                _ => Shape::gem(6, w * 0.5, l, 0.35).scale(vec3(1.0, 0.6, 1.0)),
            };
            let p = part(canopy.at_xyz(0.0, s.top() - s.h * 0.1, s.z), Glass);
            m.with(if c.has(Motif::Crystal) { p.sharp() } else { p.smooth() })
        }
    }
}

/// A wing pair: swept slabs, delta blades or a biplane stack, with tip pods,
/// fins or guns.
fn wings(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(3);
    let want = match c.sp.role {
        Role::Fighter => 0.35 + c.st.wings,
        Role::Courier | Role::Gunship => c.st.wings,
        Role::Miner => c.st.wings * 0.3,
        _ => c.st.wings * 0.15,
    };
    if !g.chance(want) || c.d.form == Form::Delta || c.d.form == Form::Disc {
        return m;
    }
    let s = c.at(g.range(0.45, 0.7));
    let span = c.sp.width * g.range(0.9, 1.8);
    let chord = c.sp.length * g.range(0.22, 0.4);
    let taper = g.range(0.2, 0.7);
    let sweep = c.st.sweep * span;
    let dihedral = g.range(-0.25, 0.25) * span;
    let thick = (s.h * 0.16).max(0.12);
    let (x0, y0, z0) = (s.w * 0.35, s.y - s.h * g.range(0.0, 0.3), s.z - chord * 0.4);
    let tip = vec3(x0 + span, y0 + dihedral, z0 + sweep);
    let wing = |yo: f32, k: f32| {
        Shape::from_points([
            vec3(x0, y0 + yo - thick, z0),
            vec3(x0, y0 + yo + thick, z0),
            vec3(x0, y0 + yo - thick, z0 + chord),
            vec3(x0, y0 + yo + thick, z0 + chord),
            tip * vec3(k, 1.0, 1.0) + vec3(0.0, yo - thick * 0.4, 0.0),
            tip * vec3(k, 1.0, 1.0) + vec3(0.0, yo + thick * 0.4, 0.0),
            tip * vec3(k, 1.0, 1.0) + vec3(0.0, yo - thick * 0.4, chord * taper),
            tip * vec3(k, 1.0, 1.0) + vec3(0.0, yo + thick * 0.4, chord * taper),
        ])
    };
    let mat = if g.chance(0.5) { c.accent } else { c.paint };
    let mut parts = vec![part(wing(0.0, 1.0), mat)];
    let biplane = g.chance(0.2);
    if biplane {
        parts.push(part(wing(s.h * 0.7, 0.8), mat));
        parts.push(part(beam(tip * vec3(0.8, 1.0, 1.0) + vec3(0.0, 0.0, chord * taper * 0.5), tip * vec3(0.8, 1.0, 1.0) + vec3(0.0, s.h * 0.7, chord * taper * 0.5), thick * 0.5), DarkPlate).sharp());
    }
    let tip_c = tip + vec3(0.0, 0.0, chord * taper * 0.5);
    match g.int(0, 3) {
        0 => parts.push(part(Shape::cylinder(6, thick * 1.1, chord * taper * 1.6).at(tip_c - vec3(0.0, 0.0, chord * 0.3)), c.metal)),
        1 => parts.push(part(Shape::cuboid(thick * 0.8, span * 0.35, chord * taper).taper(0.5).at(tip_c + vec3(0.0, span * 0.15, 0.0)), c.paint)),
        2 => parts.push(part(Shape::capsule(16, thick * 1.6, chord * taper * 1.5).at(tip_c), c.accent).smooth()),
        _ => parts.push(part(Shape::frustum(8, thick * 1.4, thick * 2.0, chord * taper * 1.4).at(tip_c), DarkPlate)),
    }
    m.symmetric(parts).glows_symmetric([glow(Blink, tip_c + vec3(0.3, 0.0, 0.0), vec3(1.0, 0.25, 0.2), 0.9)])
}

/// Engine nacelles on struts beside the hull.
fn nacelles(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(4);
    if !g.chance(c.st.nacelles * if c.sp.role == Role::Capital { 0.6 } else { 1.0 }) {
        return m;
    }
    let pairs = if c.has(Motif::Podded) && c.sp.length > 18.0 && g.chance(0.5) { 2 } else { 1 };
    let style = g.int(0, 2);
    let mut m = m;
    for k in 0..pairs {
        let s = c.at(g.range(0.55, 0.8));
        let r = c.sp.width * g.range(0.13, 0.21);
        let len = c.sp.length * g.range(0.3, 0.5);
        let x = c.span.max(s.w * 0.5) + r * g.range(1.0, 1.8);
        let y = s.y + s.h * if pairs == 2 { if k == 0 { 0.45 } else { -0.45 } } else { g.range(-0.3, 0.3) };
        let z = s.z + len * 0.1;
        let sides = if matches!(c.st.profile, Profile::Ngon(n) if n < 6) { 6 } else { 12 };
        let pod = match style {
            0 => part(Shape::frustum(sides, r * 0.7, r, len).at_xyz(x, y, z), c.paint).round(r * 0.4),
            1 => part(Shape::capsule(24, r, len).at_xyz(x, y, z), c.paint).smooth(),
            _ => part(Shape::chamfered(r * 2.0, r * 1.6, len, r * 0.5).taper(0.7).at_xyz(x, y, z), c.paint),
        };
        let cap = part(Shape::cone(sides, r * 0.7, r * 1.2).at_xyz(x, y, z - len * 0.5 - r * 0.6), c.accent);
        let strut = part(Shape::cuboid((x - s.w * 0.3).max(0.1), r * 0.4, len * 0.35).at_xyz((x + s.w * 0.3) * 0.5, y * 0.5 + s.y * 0.5, z), DarkPlate);
        let nozzle = part(Shape::frustum(sides, r * 0.85, r * 0.75, r * 0.6).at_xyz(x, y, z + len * 0.5 + r * 0.3), c.metal);
        let fire = part(Shape::cylinder(sides, r * 0.65, 0.1).at_xyz(x, y, z + len * 0.5 + r * 0.62), c.engine_mat());
        let mut ps = vec![pod, nozzle, fire, strut];
        if style != 1 {
            ps.push(cap);
        }
        m = m.symmetric(ps).glows_symmetric([glow(Engine, vec3(x, y, z + len * 0.5 + r * 0.9), c.engine_color(), r * 3.2)]);
    }
    m
}

/// The main engines at the tail: round nozzle clusters, slot exhausts or a ring.
fn engines(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(5);
    let t = c.tail();
    let block_l = t.w.min(t.h) * g.range(0.35, 0.6);
    let block = part(Shape::cuboid(t.w * 0.95, t.h * 0.85, block_l).taper(1.1).at_xyz(0.0, t.y, t.z + block_l * 0.4), *g.pick(&[DarkPlate, Gunmetal, c.metal]));
    let ez = t.z + block_l * 0.9;
    let kind = if c.d.form == Form::Ring || c.d.form == Form::Disc { g.int(0, 2) } else { g.int(0, 3).min(1) + if g.chance(0.25) { 1 } else { 0 } };
    match kind {
        // Slot exhausts: wide letterbox nozzles.
        1 => {
            let rows = if t.h > t.w * 0.6 { 2 } else { 1 };
            let (sw, sh) = (t.w * 0.6, (t.h * 0.45 / rows as f32 * 0.6).min(t.w * 0.12));
            let mut m = m.with(block);
            for r in 0..rows {
                let y = t.y + (r as f32 - (rows as f32 - 1.0) * 0.5) * t.h * 0.4;
                m = m
                    .with(part(Shape::chamfered(sw, sh, block_l * 0.6, sh * 0.3).at_xyz(0.0, y, ez), c.metal))
                    .with(part(Shape::cuboid(sw * 0.9, sh * 0.7, 0.1).at_xyz(0.0, y, ez + block_l * 0.31), c.engine_mat()))
                    .glow(glow(Engine, vec3(-sw * 0.25, y, ez + block_l * 0.5), c.engine_color(), sh * 3.0))
                    .glow(glow(Engine, vec3(sw * 0.25, y, ez + block_l * 0.5), c.engine_color(), sh * 3.0));
            }
            m
        }
        // A ring exhaust.
        2 => {
            let r = t.w.min(t.h) * 0.45;
            let segs = 12;
            let ring: Vec<Part> = (0..segs)
                .map(|i| {
                    let a0 = i as f32 / segs as f32 * TAU;
                    part(Shape::ring_segment(r * 0.7, r, block_l * 0.5, a0, a0 + TAU / segs as f32 * 1.02).at_xyz(0.0, t.y, ez), c.metal)
                })
                .collect();
            m.with(block).with_all(ring).with(part(Shape::cylinder(16, r * 0.72, 0.1).at_xyz(0.0, t.y, ez + block_l * 0.2), c.engine_mat())).glow(glow(Engine, vec3(0.0, t.y, ez + block_l * 0.4), c.engine_color(), r * 3.5))
        }
        // Round nozzle clusters.
        _ => {
            let n = match c.sp.role {
                Role::Capital => g.int(2, 4),
                Role::Hauler | Role::Gunship => g.int(1, 3),
                _ => g.int(1, 2),
            } as usize;
            let r = (t.w / (n as f32 * 2.0 + 0.5)).min(t.h * 0.42);
            let rows: &[f32] = if t.h > 4.5 * r { &[-1.0, 1.0] } else { &[0.0] };
            let spots: Vec<Vec3> = rows.iter().flat_map(|&row| (0..n).map(move |i| vec3((i as f32 - (n as f32 - 1.0) * 0.5) * r * 2.2, t.y + row * r * 1.1, ez))).collect();
            let sides = *g.pick(&[8usize, 10, 12]);
            let flare = g.range(0.75, 1.0);
            let parts = spots.iter().flat_map(|p| {
                [
                    part(Shape::frustum(sides, r * flare, r, r * 1.2).at(*p + vec3(0.0, 0.0, r * 0.3)), c.metal).round(r * 0.15),
                    part(Shape::cylinder(sides, r * 0.82 * flare, 0.1).at(*p + vec3(0.0, 0.0, r * 0.92)), c.engine_mat()),
                ]
            });
            spots.iter().fold(m.with(block).with_all(parts.collect::<Vec<_>>()), |m, p| m.glow(glow(Engine, *p + vec3(0.0, 0.0, r * 1.3), c.engine_color(), r * 3.5)))
        }
    }
}

/// Vertical and ventral fins.
fn fins(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(6);
    if !g.chance(c.st.fins) {
        return m;
    }
    let s = c.at(g.range(0.7, 0.9));
    let hgt = s.h * g.range(0.7, 1.4);
    let l = c.sp.length * g.range(0.12, 0.25);
    let rake = g.range(0.2, 0.8);
    let fin = Shape::cuboid(s.w * 0.08 + 0.1, hgt, l).taper(0.3).shear(vec2(0.0, -rake)).at_xyz(0.0, s.top() + hgt * 0.4, s.z);
    let fin = part(fin, if g.chance(0.5) { c.accent } else { c.paint });
    let m = match g.int(0, 2) {
        0 => m.symmetric([fin.map_shape(|sh| sh.rot_z(-0.35).at_xyz(s.w * 0.3, 0.0, 0.0))]),
        1 => m.with(fin.clone()).with(fin.map_shape(|sh| sh.scale(vec3(1.0, -0.7, 1.0)).at_xyz(0.0, s.y * 2.0 - s.h * 0.1, 0.0))),
        _ => m.with(fin),
    };
    m.glow(glow(Blink, vec3(0.0, s.top() + hgt * 0.9, s.z + l * 0.3), vec3(1.0, 0.95, 0.8), 0.7))
}

/// Forward-raked spikes and a dorsal ridge of blades.
fn spikes(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(21);
    if !g.chance(c.st.spikes) {
        return m;
    }
    let k = g.int(1, 3);
    let flank: Vec<Part> = (0..k)
        .map(|i| {
            let s = c.at(0.2 + 0.2 * i as f32 + g.range(0.0, 0.1));
            let l = c.sp.length * g.range(0.15, 0.3);
            part(Shape::cone(4, s.h * 0.15 + 0.1, l).rot_y(g.range(0.2, 0.6)).at_xyz(s.w * 0.45, s.y + s.h * g.range(-0.3, 0.3), s.z), c.accent).sharp()
        })
        .collect();
    let mut m = m.symmetric(flank);
    if g.chance(0.6) {
        let n = g.int(3, 6);
        let ridge: Vec<Part> = (0..n)
            .map(|i| {
                let s = c.at(0.25 + 0.55 * i as f32 / n as f32);
                let h = s.h * g.range(0.35, 0.6) * (1.0 - 0.3 * i as f32 / n as f32);
                part(Shape::gem(3, s.w * 0.08 + 0.08, h * 2.0, 0.5).rot_x(-FRAC_PI_2 + 0.6).at_xyz(0.0, s.top() + h * 0.35, s.z), *g.pick(&[c.accent, c.metal, DarkPlate])).sharp()
            })
            .collect();
        m = m.with_all(ridge);
    }
    m
}

/// Field hoops around the hull.
fn hoops(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(22);
    if !c.has(Motif::Ringed) || c.d.form == Form::Ring {
        return m;
    }
    let n = g.int(1, 3);
    let segs = 12;
    let mat = *g.pick(&[c.metal, Brass, Copper, c.accent]);
    let parts: Vec<Part> = (0..n)
        .flat_map(|i| {
            let s = c.at(0.3 + 0.4 * (i as f32 + 0.5) / n as f32);
            let r_out = s.w.max(s.h) * g.range(0.62, 0.75);
            let r_in = r_out * 0.86;
            let th = c.sp.length * 0.025 + 0.05;
            (0..segs).map(move |j| {
                let a0 = j as f32 / segs as f32 * TAU;
                part(Shape::ring_segment(r_in, r_out, th, a0, a0 + TAU / segs as f32 * 1.01).at_xyz(0.0, s.y, s.z), mat)
            })
        })
        .collect();
    m.with_all(parts)
}

/// Spherical tanks.
fn bulbs(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(23);
    if !c.has(Motif::Bulbous) || c.d.form == Form::Cluster {
        return m;
    }
    let n = g.int(1, 3);
    let tanks: Vec<Part> = (0..n)
        .map(|i| {
            let s = c.at(0.35 + 0.4 * i as f32 / n.max(1) as f32);
            let r = s.w * g.range(0.3, 0.45);
            part(Shape::sphere(36, r).at_xyz(s.w * 0.45 + r * 0.4, s.y - s.h * 0.15, s.z), *g.pick(&[c.accent, Copper, Hazard, c.metal])).smooth()
        })
        .collect();
    let ventral = g.chance(0.5);
    let m = m.symmetric(tanks);
    if ventral {
        let s = c.at(0.5);
        m.with(part(Shape::sphere(40, s.w * 0.4).scale(vec3(1.0, 0.7, 1.6)).at_xyz(0.0, s.bottom(), s.z), c.paint).smooth())
    } else {
        m
    }
}

/// Glowing crystal growths: lattice reactors.
fn crystals(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(24);
    if !c.has(Motif::Crystal) {
        return m;
    }
    let n = g.int(2, 5);
    let parts: Vec<Part> = (0..n)
        .map(|_| {
            let s = c.at(g.range(0.2, 0.85));
            let l = s.h * g.range(0.6, 1.4);
            let r = l * g.range(0.12, 0.22);
            let tilt = g.range(-0.6, 0.6);
            part(Shape::gem(*g.pick(&[4, 5, 6]), r, l, g.range(0.3, 0.6)).rot_x(-FRAC_PI_2).rot_z(tilt).at_xyz(s.w * g.range(0.0, 0.4), s.top() + l * 0.3, s.z), CrystalRock).sharp()
        })
        .collect();
    let s = c.at(0.5);
    let m = m.symmetric(parts);
    m.glow(glow(Steady, vec3(0.0, s.top() + s.h * 0.4, s.z), c.lamp_color, s.h * 1.5))
}

/// Exposed lattice and strapped-on tanks — the scrapyard look.
fn struts(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(8);
    if !g.chance(c.st.struts) {
        return m;
    }
    let a = c.at(g.range(0.2, 0.4));
    let b = c.at(g.range(0.6, 0.85));
    let x = c.max_w() * g.range(0.55, 0.75);
    let r = c.sp.width * 0.03 + 0.05;
    let rail = |y: f32| part(beam(vec3(x, y, a.z), vec3(x, y, b.z), r), Chrome).sharp();
    let tank_r = c.sp.width * g.range(0.1, 0.16);
    let tanks: Vec<Part> = (0..g.int(1, 3))
        .map(|i| part(Shape::cylinder(8, tank_r, (b.z - a.z) * 0.3).at_xyz(x, a.y, lerp(a.z, b.z, 0.2 + 0.3 * i as f32)), *g.pick(&[Hazard, Rust, Plate, c.accent])).round(tank_r * 0.5))
        .collect();
    let braces: Vec<Part> = (0..3)
        .map(|i| {
            let s = c.at(lerp(0.25, 0.8, i as f32 / 2.0));
            part(Shape::cuboid(x - s.w * 0.35, r * 2.0, r * 3.0).at_xyz((x + s.w * 0.35) * 0.5, s.y, s.z), DarkPlate).sharp()
        })
        .collect();
    // Cross-bracing between the rails.
    let diag: Vec<Part> = (0..3)
        .map(|i| {
            let z0 = lerp(a.z, b.z, i as f32 / 3.0);
            let z1 = lerp(a.z, b.z, (i + 1) as f32 / 3.0);
            part(beam(vec3(x, a.y + tank_r, z0), vec3(x, a.y - tank_r, z1), r * 0.6), DarkPlate).sharp()
        })
        .collect();
    let mut parts = vec![rail(a.y + tank_r), rail(a.y - tank_r)];
    parts.extend(tanks);
    parts.extend(braces);
    parts.extend(diag);
    if g.chance(c.st.asym) { m.with_all(parts) } else { m.symmetric(parts) }
}

/// Role equipment: cargo racks, drills, sponsons, hangars.
fn equipment(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(9);
    match c.sp.role {
        Role::Hauler => {
            let (a, b) = (c.at(0.25), c.at(0.75));
            let n = g.int(3, 5);
            let cw = c.max_w() * g.range(0.3, 0.45);
            let ch = c.at(0.5).h * g.range(0.55, 0.8);
            let cl = (b.z - a.z) / n as f32 * 0.9;
            let x = c.span.max(c.at(0.5).w * 0.5) + cw * 0.5 + 0.1;
            let pal = [c.accent, Hazard, Rust, Plate, c.paint, c.metal];
            let cargo = g.int(0, 2);
            let boxes: Vec<Part> = (0..n)
                .flat_map(|i| {
                    let z = a.z + (i as f32 + 0.5) * (b.z - a.z) / n as f32;
                    let y = c.at(0.5).y;
                    let (l, r) = (*g.pick(&pal), *g.pick(&pal));
                    let pod = |x: f32, mat: Mat| match cargo {
                        // Cylindrical tanks.
                        1 => part(Shape::cylinder(12, cw.min(ch) * 0.5, cl).at_xyz(x, y, z), mat).round(cw.min(ch) * 0.15),
                        // Spheres in a frame.
                        2 => part(Shape::sphere(32, cw.min(ch) * 0.5).at_xyz(x, y, z), mat).smooth(),
                        _ => part(Shape::cuboid(cw, ch, cl).at_xyz(x, y, z), mat),
                    };
                    let mut v = vec![pod(-x, l), pod(x, r)];
                    if g.chance(0.4) {
                        v.push(part(Shape::cuboid(cw * 1.2, ch * 0.5, cl * 0.9).at_xyz(0.0, y + c.at(0.5).h * 0.5 + ch * 0.3, z), *g.pick(&pal)));
                    }
                    v
                })
                .collect();
            m.with_all(boxes)
        }
        Role::Miner => {
            let s = c.spine[0];
            let r = c.at(0.15).w * 0.35;
            let l = c.sp.length * g.range(0.18, 0.28);
            let drill = match g.int(0, 2) {
                0 => Shape::cone(8, r * 0.8, l),
                1 => Shape::gem(6, r * 0.8, l, 0.7),
                _ => Shape::frustum(6, r * 0.3, r * 0.8, l),
            };
            let m = m
                .with(part(Shape::frustum(8, r * 0.9, r * 1.2, l * 0.4).at_xyz(0.0, s.y, s.z - l * 0.1), DarkPlate))
                .with(part(drill.at_xyz(0.0, s.y, s.z - l * 0.75), Chrome).sharp());
            // Hoppers, or claw arms.
            let side = if g.chance(0.6) {
                vec![
                    part(Shape::cuboid(c.max_w() * 0.35, c.at(0.5).h * 0.8, c.sp.length * 0.3).at_xyz(c.at(0.55).w * 0.5 + c.max_w() * 0.15, c.at(0.55).y, c.at(0.55).z), Hazard),
                    part(Shape::cuboid(r * 0.5, r * 0.5, l * 0.9).at_xyz(c.at(0.2).w * 0.5, s.y + r, s.z), c.accent),
                ]
            } else {
                let x = c.at(0.2).w * 0.5;
                vec![
                    part(beam(vec3(x, s.y, c.at(0.25).z), vec3(x + r, s.y - r * 0.5, s.z - l * 0.6), r * 0.2), c.metal).sharp(),
                    part(Shape::gem(4, r * 0.3, r * 1.6, 0.3).at_xyz(x + r, s.y - r * 0.5, s.z - l * 0.8), Chrome).sharp(),
                ]
            };
            m.symmetric(side).glow(glow(Steady, vec3(0.0, s.y, s.z - l * 1.25), vec3(1.0, 0.8, 0.4), 1.2))
        }
        Role::Capital => {
            let s = c.at(0.5);
            let sw = s.w * g.range(0.25, 0.4);
            m.symmetric([
                part(Shape::chamfered(sw, s.h * 0.6, c.sp.length * 0.45, sw * 0.2).taper(0.7).at_xyz(s.w * 0.5 + sw * 0.4, s.y - s.h * 0.1, s.z), c.accent),
                part(Shape::cuboid(sw * 0.3, s.h * 0.4, c.sp.length * 0.3).at_xyz(s.w * 0.5 + sw * 0.95, s.y - s.h * 0.1, s.z), Windows),
            ])
            .with(part(Shape::cuboid(s.w * 0.5, s.h * 0.3, c.sp.length * 0.2).at_xyz(0.0, s.bottom(), c.at(0.35).z), Grille))
        }
        _ => m,
    }
}

/// Weapon hardpoints: one per high slot. Fighters carry fixed guns; bigger
/// hulls carry turrets along the dorsal and ventral lines.
fn turrets(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(25);
    let n = c.sp.turrets;
    if n == 0 {
        return m;
    }
    if matches!(c.sp.role, Role::Fighter | Role::Courier) {
        let s = c.at(g.range(0.3, 0.5));
        let r = (s.w * 0.06).max(0.08);
        let l = c.sp.length * g.range(0.3, 0.45);
        let pairs = n.div_ceil(2);
        let guns: Vec<Part> = (0..pairs)
            .flat_map(|i| {
                let x = s.w * (0.35 + 0.2 * i as f32);
                [
                    part(Shape::cylinder(6, r, l).at_xyz(x, s.y - s.h * 0.2, s.z - l * 0.3), c.metal).sharp(),
                    part(Shape::cuboid(r * 3.0, r * 3.0, l * 0.3).at_xyz(x, s.y - s.h * 0.2, s.z + l * 0.1), DarkPlate),
                ]
            })
            .collect();
        return m.symmetric(guns);
    }
    let r = c.at(0.5).w * if c.sp.role == Role::Capital { 0.11 } else { 0.15 };
    let kind = g.int(0, 2);
    let pairs = n.div_ceil(2).max(1);
    let barrels = if g.chance(0.5) { 2 } else { 1 };
    let ts: Vec<Part> = (0..pairs)
        .flat_map(|i| {
            let s = c.at(0.12 + 0.55 * i as f32 / pairs as f32);
            let top = i % 2 == 0 || c.sp.role != Role::Capital;
            let (y, sgn) = if top { (s.top(), 1.0) } else { (s.bottom(), -1.0) };
            let x = s.w * 0.28;
            let base = match kind {
                0 => part(Shape::sphere(20, r).scale(vec3(1.0, 0.55, 1.0)).at_xyz(x, y + sgn * r * 0.2, s.z), DarkPlate).smooth(),
                1 => part(Shape::chamfered(r * 1.8, r * 0.9, r * 2.0, r * 0.3).at_xyz(x, y + sgn * r * 0.45, s.z), Gunmetal),
                _ => part(Shape::frustum(8, r * 0.7, r, r * 0.8).rot_x(-FRAC_PI_2 * sgn).at_xyz(x, y + sgn * r * 0.4, s.z), c.accent),
            };
            let mut v = vec![base];
            for b in 0..barrels {
                let bx = x + (b as f32 - (barrels as f32 - 1.0) * 0.5) * r * 0.45;
                v.push(part(Shape::cylinder(6, r * 0.14, r * 2.6).at_xyz(bx, y + sgn * r * 0.5, s.z - r * 1.4), c.metal).sharp());
            }
            v
        })
        .collect();
    m.symmetric(ts)
}

/// Small detail boxes, vents and sensor pods over the hull.
fn greebles(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(7);
    let n = (c.st.greebles * (4.0 + c.sp.length * 0.5)) as usize;
    let mats = [DarkPlate, Plate, Grille, c.metal, c.accent, Gunmetal];
    let parts: Vec<Part> = (0..n)
        .flat_map(|_| {
            let s = c.at(g.range(0.15, 0.9));
            let size = s.w * g.range(0.08, 0.2);
            let (x, y) = if g.chance(0.6) { (g.range(0.0, s.w * 0.3), s.top()) } else { (s.w * 0.5, s.y + g.range(-0.3, 0.3) * s.h) };
            let shape = match g.int(0, 4) {
                0 => Shape::cylinder(8, size * 0.4, size * g.range(1.0, 3.0)),
                1 => Shape::chamfered(size, size * 0.6, size * g.range(1.0, 3.0), size * 0.2),
                _ => Shape::cuboid(size * g.range(0.6, 1.4), size * g.range(0.4, 0.9), size * g.range(1.0, 3.0)),
            };
            let p = part(shape.at_xyz(x, y, s.z + g.range(-1.0, 1.0) * size), *g.pick(&mats));
            if x.abs() < 0.2 { vec![p] } else { c.pair(&mut g, p) }
        })
        .collect();
    m.with_all(parts)
}

/// Navigation lights at the widest point.
fn lights(c: &Ctx, m: Model) -> Model {
    let s = c.spine.iter().max_by(|a, b| a.w.total_cmp(&b.w)).unwrap();
    let x = c.span.max(s.w * 0.5) * 1.05;
    m.glow(glow(Blink, vec3(-x, s.y, s.z), vec3(1.0, 0.2, 0.2), 0.8)).glow(glow(Blink, vec3(x, s.y, s.z), vec3(0.2, 1.0, 0.4), 0.8))
}

const FEATURES: [Feature; 15] = [armour, bridge, wings, nacelles, engines, fins, spikes, hoops, bulbs, crystals, struts, equipment, turrets, greebles, lights];

/// The model for a design. Pure and deterministic.
pub fn design(key: DesignKey) -> Model {
    let d = Design::of(key);
    let f = Faction::of(key.faction);
    let rng = Rng::new(mix64(key.seed as u64 ^ 0x5419_9e11 ^ (key.faction.0 as u64) << 40));
    let mut g = Gen::seeded(rng.fork(0).next_u64().0);
    let st = style(&d, &f, &mut g);
    let sp = spec(&d, &st);
    let metal = if d.has(Motif::Chrome) { *g.pick(&[Chrome, Brushed, Titanium]) } else { *g.pick(&[Brushed, Gunmetal, Titanium, Chrome, Brushed, Gunmetal]) };
    let lamp = super::structures::lamp(key.faction);
    let mut ctx = Ctx {
        d: d.clone(),
        st,
        sp,
        spine: vec![Section { z: 0.0, w: 1.0, h: 1.0, y: 0.0, x: 0.0 }; 2],
        span: 0.0,
        paint: Livery(f.pattern),
        accent: Trim(f.pattern),
        metal,
        lamp,
        lamp_color: f.lamp,
        rng,
    };
    let mut bg = ctx.gen(1);
    let body = match d.form {
        Form::Spine => body_spine(&ctx, &mut bg),
        Form::Twin => body_twin(&ctx, &mut bg),
        Form::Ring => body_ring(&ctx, &mut bg),
        Form::Delta => body_delta(&ctx, &mut bg),
        Form::Block => body_block(&ctx, &mut bg),
        Form::Spindle => body_spindle(&ctx, &mut bg),
        Form::Disc => body_disc(&ctx, &mut bg),
        Form::Cluster => body_cluster(&ctx, &mut bg),
    };
    ctx.spine = body.spine;
    ctx.span = body.span;
    // Bevels: modest for most (heavy rounding with smooth shading reads as
    // moulded plastic), generous for organic hulls, none for crystal ones.
    let round = ctx.st.round * ctx.sp.width * 0.55;
    FEATURES.iter().fold(Model::new().with_all(body.parts), |m, feat| feat(&ctx, m)).rounded(round).liveried(f.paint, f.trim)
}
