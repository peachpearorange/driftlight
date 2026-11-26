//! Procedural ships, in the spirit of Limit Theory.
//!
//! A ship's model is a pure function of its [`DesignKey`]. The design
//! (`sim::design`) has already decided *what* the ship is — role, size, hull
//! form and motifs. How it looks comes from the faction's **school**
//! ([`School`]): every faction builds in one silhouette family, with its own
//! faction-wide *habits* (nose shape, engine layout, fin count, stripe…), so a
//! fleet reads as a fleet and two factions read as two. The design's seed
//! only nudges proportions inside that family, and its role and motifs add
//! the equipment.
//!
//! Colour follows a 60/30/10 rule. The faction's paint covers the big
//! masses, one structural material (gunmetal, brushed steel, rust…) the
//! frames, recesses and machinery, and the trim colour is spent sparingly on
//! stripes, nose bands, fin tips and petals. Lights and engines glow in the
//! faction's lamp colour.
//!
//! Hulls are still convex hulls: each school has a builder that lays out a
//! few big, clean primary masses, then secondary ones, then detail, and
//! places attachments by casting rays onto the parts already there so
//! nothing floats.

use super::greeble::{greeble_all, Greebles, Kit};
use crate::fp::lerp;
use crate::geom::{convex_hull, Shape};
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, Facing, Glow, GlowKind::*, Layer, Model, Part};
use crate::rng::{mix64, Gen, Rng};
use crate::sim::design::{Design, DesignKey, Form, Motif, Role};
use crate::sim::faction::{Faction, School};
use glam::{vec2, vec3, Quat, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

// ---- palette -------------------------------------------------------------------------

/// The few materials a design may use.
#[derive(Clone, Copy, Debug)]
struct Palette {
    /// The faction's paint: the big masses.
    hull: Mat,
    /// Structure: frames, recesses, engine blocks, machinery.
    second: Mat,
    /// The trim colour, for small accents only.
    trim: Mat,
    /// Nozzles, barrels, fittings.
    metal: Mat,
    lamp: Mat,
    lamp_color: Vec3,
    engine: Mat,
    engine_color: Vec3,
}

/// The materials a faction builds its stations from: (paint, structure,
/// trim, metal) — the same school, at a larger scale.
pub(super) fn structure_palette(f: &Faction) -> (Mat, Mat, Mat, Mat) {
    let p = f.pattern;
    let (second, metal) = match f.language.school {
        School::Wedge | School::Cathedral => (Gunmetal, if f.language.school == School::Cathedral { Brass } else { Brushed }),
        School::Lancer | School::Saucer => (Brushed, Chrome),
        School::Frame => (DarkPlate, Brushed),
        School::Seed => (Trim(p), Titanium),
        School::Junker => (Rust, Gunmetal),
        School::Deco => (Hull, Chrome),
    };
    (Livery(p), second, Trim(p), metal)
}

fn palette(f: &Faction, d: &Design) -> Palette {
    let p = f.pattern;
    let h = &f.language.habits;
    let school = f.language.school;
    let (second, metal) = match school {
        School::Wedge => (if h[6] < 0.5 { Gunmetal } else { DarkPlate }, Brushed),
        School::Lancer => (if h[6] < 0.5 { Brushed } else { Titanium }, Chrome),
        School::Frame => (DarkPlate, Brushed),
        School::Seed => (Trim(p), Titanium),
        School::Junker => (if h[6] < 0.5 { Rust } else { DarkPlate }, Gunmetal),
        School::Saucer => (Brushed, Chrome),
        School::Cathedral => (Gunmetal, Brass),
        School::Deco => (Chrome, Chrome),
    };
    // Bare-metal builders leave chromed hulls unpainted; the rest just
    // brighten the fittings.
    let bare = d.has(Motif::Chrome) && school != School::Seed && h[5] > 0.6;
    let hull = if bare { if h[4] < 0.5 { Brushed } else { Titanium } } else { Livery(p) };
    let metal = if d.has(Motif::Chrome) { Chrome } else { metal };
    let hot = f.language.hot_engines;
    Palette {
        hull,
        second,
        trim: Trim(p),
        metal,
        lamp: super::structures::lamp(f.id),
        lamp_color: f.lamp,
        engine: if hot { EngineHot } else { EngineCold },
        engine_color: if hot { vec3(1.0, 0.62, 0.28) } else { vec3(0.4, 0.82, 1.0) },
    }
}

// ---- context -------------------------------------------------------------------------

/// Everything a builder may consult.
struct Ctx {
    d: Rc<Design>,
    role: Role,
    tier: u8,
    /// Faction-wide habits, each in [0,1] (see `Language::habits`).
    h: [f32; 8],
    pal: Palette,
    /// Hull length, nose to tail.
    len: f32,
    /// Weapon hardpoints (high slots).
    guns: usize,
    rng: Rng,
}

impl Ctx {
    fn gen(&self, salt: u64) -> Gen {
        Gen::seeded(self.rng.fork(salt).next_u64().0)
    }
    fn has(&self, m: Motif) -> bool {
        self.d.has(m)
    }
    fn form(&self) -> Form {
        self.d.form
    }
    /// Big enough to carry a crew deck (windows, bridges).
    fn crewed(&self) -> bool {
        matches!(self.role, Role::Capital | Role::Hauler) || (self.role == Role::Gunship && self.tier > 0)
    }
    fn small(&self) -> bool {
        matches!(self.role, Role::Fighter | Role::Courier)
    }
    /// Choose by habit `i` among `n` options.
    fn pick(&self, i: usize, n: usize) -> usize {
        ((self.h[i] * n as f32) as usize).min(n - 1)
    }
    /// A habit-driven value with a little per-design wobble.
    fn knob(&self, g: &mut Gen, i: usize, lo: f32, hi: f32) -> f32 {
        lerp(lo, hi, (self.h[i] + g.range(-0.08, 0.08)).clamp(0.0, 1.0))
    }
    /// Rows of lit windows along a part's sides.
    fn windows(&self, rows: u32, lo: f32, hi: f32, seed: f32) -> Layer {
        Layer::windows(Vec3::Y).facing(Facing::Side).band(lo, hi).rows(rows).pitch((self.len * 0.018).clamp(0.3, 0.8)).glow(2.2).seed(seed)
    }
    /// Small surface detail over the upward faces of big parts.
    fn greebles(&self, parts: Vec<Part>, salt: u64, amount: f32) -> Vec<Part> {
        let size = (self.len * 0.028).max(0.12);
        greeble_all(parts, Greebles::new(size, 7.0 * amount / (size * size), self.rng.fork(salt).next_u64().0).facing(Facing::Toward(Vec3::Y)).kit(Kit::Ship(self.pal.hull)))
    }
}

// ---- geometry helpers ----------------------------------------------------------------

/// The shape of a hull cross-section.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Profile {
    /// Regular polygon.
    Ngon(usize),
    /// Superellipse (2 = ellipse, 6 = rounded box).
    Squircle(f32),
    /// Gothic: deep keel, broad shoulders, a ridge on top.
    Arch,
}

fn outline(w: f32, h: f32, p: Profile) -> Vec<Vec2> {
    let (a, b) = (w * 0.5, h * 0.5);
    match p {
        Profile::Ngon(n) => {
            let k = 1.0 / (PI / n as f32).cos();
            (0..n)
                .map(|i| {
                    let t = TAU * (i as f32 + 0.5) / n as f32;
                    vec2(t.cos() * a * k, t.sin() * b * k)
                })
                .collect()
        }
        Profile::Squircle(e) => Shape::superellipse(16, a, b, e),
        Profile::Arch => vec![
            vec2(0.0, -b * 1.1),
            vec2(a * 0.7, -b * 0.55),
            vec2(a, b * 0.05),
            vec2(a * 0.78, b * 0.6),
            vec2(a * 0.2, b),
            vec2(-a * 0.2, b),
            vec2(-a * 0.78, b * 0.6),
            vec2(-a, b * 0.05),
            vec2(-a * 0.7, -b * 0.55),
        ],
    }
}

/// One cross-section of a lofted hull.
#[derive(Clone, Copy, Debug)]
struct Sec {
    z: f32,
    w: f32,
    h: f32,
    y: f32,
}

fn sec(z: f32, w: f32, h: f32, y: f32) -> Sec {
    Sec { z, w, h, y }
}

fn ring(s: &Sec, p: Profile, x: f32) -> impl Iterator<Item = Vec3> + '_ {
    outline(s.w.max(0.02), s.h.max(0.02), p).into_iter().map(move |q| vec3(x + q.x, s.y + q.y, s.z))
}

fn loft(a: &Sec, b: &Sec, p: Profile, x: f32) -> Shape {
    Shape::from_points(ring(a, p, x).chain(ring(b, p, x)).collect::<Vec<_>>())
}

/// A hull lofted through `secs` in one material, seamless; `dress` may add a
/// layer to segment `i`.
fn chain(secs: &[Sec], p: Profile, x: f32, mat: Mat, mut dress: impl FnMut(usize, Part) -> Part) -> Vec<Part> {
    secs.windows(2).enumerate().map(|(i, s)| dress(i, part(loft(&s[0], &s[1], p, x), mat))).collect()
}

/// The section at fraction `t` (0 = first, 1 = last) of a chain.
fn along(secs: &[Sec], t: f32) -> Sec {
    let n = secs.len() - 1;
    let x = t.clamp(0.0, 1.0) * n as f32;
    let i = (x.floor() as usize).min(n - 1);
    let (a, b, f) = (secs[i], secs[i + 1], x - i as f32);
    Sec { z: lerp(a.z, b.z, f), w: lerp(a.w, b.w, f), h: lerp(a.h, b.h, f), y: lerp(a.y, b.y, f) }
}

/// A convex part as planes, for placing things on its surface.
struct Solid(Vec<(Vec3, f32)>);

impl Solid {
    fn of(s: &Shape) -> Solid {
        let Some(h) = convex_hull(&s.points) else { return Solid(vec![]) };
        Solid(
            (0..h.tris.len())
                .map(|t| {
                    let n = h.normal(t);
                    (n, n.dot(h.verts[h.tris[t][0] as usize]))
                })
                .collect(),
        )
    }
    fn of_parts(ps: &[Part]) -> Vec<Solid> {
        ps.iter().map(|p| Solid::of(&p.shape)).collect()
    }
    fn inside(&self, p: Vec3) -> bool {
        !self.0.is_empty() && self.0.iter().all(|(n, d)| n.dot(p) <= d + 1e-4)
    }
    /// Where a ray from `o` (inside) leaves the solid.
    fn exit(&self, o: Vec3, dir: Vec3) -> Option<Vec3> {
        if !self.inside(o) {
            return None;
        }
        let t = self.0.iter().filter(|(n, _)| n.dot(dir) > 1e-5).map(|(n, d)| (d - n.dot(o)) / n.dot(dir)).fold(f32::MAX, f32::min);
        (t < f32::MAX).then(|| o + dir * t)
    }
}

/// The surface of a set of solids hit by a ray from `o` along `dir`: the
/// farthest exit among the solids that contain `o`, or `o` itself.
fn cast(solids: &[Solid], o: Vec3, dir: Vec3) -> Vec3 {
    solids.iter().filter_map(|s| s.exit(o, dir)).max_by(|a, b| (*a - o).dot(dir).total_cmp(&(*b - o).dot(dir))).unwrap_or(o)
}

/// A fin: root chord `a`→`b` on the hull, tip chord `ta`→`tb`, `t` thick at the root.
pub(super) fn blade(a: Vec3, b: Vec3, ta: Vec3, tb: Vec3, t: f32) -> Shape {
    let n = (b - a).cross(ta - a).normalize_or_zero();
    let n = if n == Vec3::ZERO { Vec3::X } else { n };
    Shape::from_points([a + n * t, a - n * t, b + n * t, b - n * t, ta + n * t * 0.35, ta - n * t * 0.35, tb + n * t * 0.35, tb - n * t * 0.35])
}

/// A square-section beam between two points.
pub(super) fn beam(a: Vec3, b: Vec3, r: f32) -> Shape {
    let d = (b - a).normalize_or_zero();
    let u = d.any_orthonormal_vector() * r;
    let v = d.cross(u);
    Shape::from_points([a, b].into_iter().flat_map(|p| [p + u + v, p + u - v, p - u + v, p - u - v]))
}

/// A ring of `n` segments around the Z axis at height `y`, station `z`.
fn hoop(n: usize, r_in: f32, r_out: f32, thick: f32, y: f32, z: f32, mat: Mat) -> Vec<Part> {
    (0..n)
        .map(|i| {
            let a0 = i as f32 / n as f32 * TAU;
            part(Shape::ring_segment(r_in, r_out, thick, a0, a0 + TAU / n as f32 * 1.01).at_xyz(0.0, y, z), mat)
        })
        .collect()
}

/// A round engine bell opening aft at `at`, with its glow.
fn nozzle(c: &Ctx, at: Vec3, r: f32) -> (Vec<Part>, Glow) {
    let sides = if r > 1.2 { 16 } else { 10 };
    (
        vec![
            part(Shape::frustum(sides, r * 0.82, r, r * 1.1).at(at + vec3(0.0, 0.0, r * 0.5)), c.pal.metal).round(r * 0.1),
            part(Shape::cylinder(sides, r * 0.8, r * 0.08).at(at + vec3(0.0, 0.0, r * 1.02)), c.pal.engine),
        ],
        glow(Engine, at + vec3(0.0, 0.0, r * 1.4), c.pal.engine_color, r * 3.4),
    )
}

/// A letterbox exhaust `w` wide and `h` tall.
fn slot(c: &Ctx, at: Vec3, w: f32, h: f32) -> (Vec<Part>, Vec<Glow>) {
    (
        vec![
            part(Shape::chamfered(w * 1.08, h * 1.3, h * 1.6, h * 0.3).at(at + vec3(0.0, 0.0, h * 0.5)), c.pal.metal),
            part(Shape::cuboid(w, h, h * 0.1).at(at + vec3(0.0, 0.0, h * 1.32)), c.pal.engine),
        ],
        [-0.3, 0.3].map(|k| glow(Engine, at + vec3(w * k, 0.0, h * 1.8), c.pal.engine_color, h * 2.6)).to_vec(),
    )
}

/// How a school mounts its guns.
#[derive(Clone, Copy, PartialEq)]
enum Gun {
    /// A low dome with twin barrels.
    Dome,
    /// A slab-sided box.
    Box,
    /// A faceted wedge housing.
    Wedge,
    /// A smooth blister with a single long barrel.
    Blister,
}

/// A turret sitting at `at` on a surface facing `up` (+1 top, -1 belly).
fn turret(c: &Ctx, style: Gun, at: Vec3, up: f32, r: f32, barrels: usize) -> Vec<Part> {
    let base = match style {
        Gun::Dome => part(Shape::sphere(24, r).scale(vec3(1.0, 0.55, 1.0)).at(at), c.pal.second).smooth(),
        Gun::Box => part(Shape::chamfered(r * 1.7, r * 0.9, r * 1.9, r * 0.25).at(at + vec3(0.0, up * r * 0.4, 0.0)), c.pal.second),
        Gun::Wedge => part(Shape::wedge(r * 1.8, r * 0.8, r * 2.2, r * 0.3).at(at + vec3(0.0, up * r * 0.35, 0.0)), c.pal.second).sharp(),
        Gun::Blister => part(Shape::teardrop(20, r * 0.8, r * 2.4).scale(vec3(1.0, 0.6, 1.0)).at(at), c.pal.hull).smooth(),
    };
    let y = at.y + up * r * if style == Gun::Dome || style == Gun::Blister { 0.25 } else { 0.45 };
    let len = r * if style == Gun::Blister { 3.2 } else { 2.4 };
    let barrels = (0..barrels).map(|b| {
        let x = at.x + (b as f32 - (barrels as f32 - 1.0) * 0.5) * r * 0.5;
        part(Shape::cylinder(6, r * 0.13, len).at_xyz(x, y, at.z - len * 0.5), c.pal.metal).sharp()
    });
    std::iter::once(base).chain(barrels).collect()
}

/// A glass canopy whose base is at `at`.
fn canopy(at: Vec3, w: f32, h: f32, l: f32, faceted: bool) -> Part {
    let p = part(Shape::teardrop(24, w * 0.5, l).scale(vec3(1.0, h / w * 2.0, 1.0)).at(at), Glass);
    if faceted { p.sharp() } else { p.smooth() }
}

/// Red and green running lights at ∓`port.x`, a white strobe aft.
fn lights(m: Model, port: Vec3, tail: Vec3) -> Model {
    m.glow(glow(Blink, port, vec3(1.0, 0.2, 0.18), 0.8)).glow(glow(Blink, port * vec3(-1.0, 1.0, 1.0), vec3(0.2, 1.0, 0.4), 0.8)).glow(glow(Blink, tail, vec3(1.0, 0.95, 0.85), 0.6))
}

/// A row of `n` round nozzles across `width` centred on `at`.
fn nozzle_row(c: &Ctx, at: Vec3, width: f32, n: usize, r_max: f32) -> (Vec<Part>, Vec<Glow>) {
    let r = (width / (n as f32 * 2.25)).min(r_max);
    let mut parts = vec![];
    let mut glows = vec![];
    for i in 0..n {
        let x = (i as f32 - (n as f32 - 1.0) * 0.5) * r * 2.25;
        let (p, gl) = nozzle(c, at + vec3(x, 0.0, 0.0), r);
        parts.extend(p);
        glows.push(gl);
    }
    (parts, glows)
}

fn engine_count(c: &Ctx) -> usize {
    match c.role {
        Role::Fighter => 2,
        Role::Courier => 1 + (c.h[3] > 0.5) as usize,
        Role::Gunship => 2 + c.tier.min(1) as usize,
        Role::Hauler | Role::Miner => 2,
        Role::Capital => 3 + c.tier as usize,
    }
}

fn with_glows(m: Model, gs: impl IntoIterator<Item = Glow>) -> Model {
    gs.into_iter().fold(m, Model::glow)
}

fn mirror(g: Glow) -> Glow {
    Glow { pos: g.pos * vec3(-1.0, 1.0, 1.0), ..g }
}

// ---- Wedge -----------------------------------------------------------------------------

/// Angular arrowheads: one great faceted wedge, a stepped superstructure on
/// the stern deck, a row of engines across the transom.
fn wedge(c: &Ctx, g: &mut Gen) -> Model {
    let l = c.len;
    let role = c.role;
    let w = l * match role {
        Role::Fighter => 0.66,
        Role::Courier => 0.46,
        Role::Hauler => 0.44,
        Role::Miner => 0.52,
        Role::Gunship => 0.56,
        Role::Capital => 0.52,
    } * c.knob(g, 7, 0.88, 1.12)
        * if c.has(Motif::Sleek) { 0.85 } else { 1.0 };
    let hw = w * 0.5;
    let h = w * c.knob(g, 7, 0.26, 0.36) * if c.has(Motif::Monolith) || c.has(Motif::Armoured) { 1.25 } else { 1.0 };
    let z0 = -l * 0.5;
    let z1 = if role == Role::Hauler { z0 + l * 0.42 } else { l * 0.5 - l * 0.1 };
    let nose = hw * c.knob(g, 0, 0.02, 0.22);
    let double = c.h[1] > 0.55 && !c.small();
    let bot = -h * 0.3;
    let (top_n, top_s, ridge) = (bot + h * 0.2, h * 0.5, h * 0.14);
    let mut pts = vec![vec3(0.0, top_n + ridge * 0.4, z0), vec3(0.0, top_s + ridge, z1)];
    for sx in [-1.0, 1.0] {
        pts.extend([
            vec3(sx * nose, bot + h * 0.04, z0),
            vec3(sx * nose, top_n, z0),
            vec3(sx * hw, bot + (top_s - bot) * 0.35, z1),
            vec3(sx * hw * 0.8, top_s, z1),
            vec3(sx * hw * 0.88, bot, z1),
        ]);
    }
    if double {
        pts.extend([vec3(0.0, bot - h * 0.32, z1 - l * 0.08), vec3(0.0, bot - h * 0.02, z0 + l * 0.05)]);
    }
    let stripe = match c.pick(4, 3) {
        0 => None,
        1 => Some(Layer::paint(Vec3::Z).band(0.0, 0.09)),
        _ => Some(Layer::paint(Vec3::Y).facing(Facing::Side).band(0.3, 0.5).rows(1 + (c.h[2] > 0.5) as u32)),
    };
    let hull = part(Shape::from_points(pts), c.pal.hull);
    let hull = match stripe {
        Some(s) => hull.layer(s),
        None => hull,
    };
    let solids = Solid::of_parts(std::slice::from_ref(&hull));
    let mut body = c.greebles(vec![hull], 11, 0.5);
    let deck = |x: f32, z: f32| cast(&solids, vec3(x, bot + h * 0.05, z), Vec3::Y);
    let side = |y: f32, z: f32| cast(&solids, vec3(0.0, y, z), Vec3::X);

    // Superstructure: stepped tiers on the stern deck.
    let tiers = match role {
        Role::Capital => 2 + c.pick(2, 3),
        Role::Gunship => 1 + (c.h[2] > 0.4) as usize,
        Role::Hauler | Role::Miner => 1,
        _ => 0,
    } + c.has(Motif::Stacked) as usize;
    let mut top = deck(0.0, z1 - l * 0.12);
    let mut tw = w * 0.42;
    let mut tl = (z1 - z0) * 0.32;
    let mut zc = z1 - tl * 0.55;
    for i in 0..tiers {
        let th = h * if i == 0 { 0.3 } else { 0.22 };
        let base = if i == 0 { deck(0.0, zc - tl * 0.5).y - th * 0.15 } else { top.y };
        let p = part(Shape::chamfered(tw, th, tl, th * 0.25).taper(0.85).at_xyz(0.0, base + th * 0.5, zc), c.pal.hull);
        body.push(if c.crewed() { p.layer(c.windows(1 + (i == 0) as u32, 0.25, 0.75, i as f32 * 3.1 + l)) } else { p });
        top = vec3(0.0, base + th, zc);
        tw *= 0.72;
        tl *= 0.72;
        zc += tl * 0.12;
    }
    // A T-bar bridge on the top tier.
    if tiers > 0 && c.crewed() {
        let (nw, nh) = (w * 0.06, h * 0.28);
        body.push(part(Shape::cuboid(nw, nh, tl * 0.4).at_xyz(0.0, top.y + nh * 0.5, top.z), c.pal.second));
        body.push(part(Shape::chamfered(tw * 1.5, h * 0.12, tl * 0.45, h * 0.03).at_xyz(0.0, top.y + nh + h * 0.04, top.z - tl * 0.05), c.pal.hull).layer(c.windows(1, 0.3, 0.7, 7.0)));
        if c.h[5] > 0.5 {
            body.extend([-1.0, 1.0].map(|s| part(Shape::sphere(24, h * 0.07).at_xyz(s * tw * 0.6, top.y + nh + h * 0.16, top.z), c.pal.second).smooth()));
        }
    }
    // Small craft: a cockpit up front instead.
    if c.small() || role == Role::Miner {
        let at = deck(0.0, z0 + (z1 - z0) * 0.32);
        body.push(canopy(at - Vec3::Y * h * 0.05, w * 0.2, h * 0.32, (z1 - z0) * 0.28, true));
    }

    // Transom: an engine block in the structural material, then the bells.
    let ez = if role == Role::Hauler { l * 0.5 - l * 0.08 } else { z1 };
    let (bw, bh) = (w * 0.7, (top_s - bot) * 0.62);
    let ey = bot + (top_s - bot) * 0.4;
    body.push(part(Shape::chamfered(bw, bh, l * 0.06, bh * 0.2).at_xyz(0.0, ey, ez + l * 0.025), c.pal.second));
    let (eng, mut glows) = if c.h[3] > 0.7 && !c.small() { slot(c, vec3(0.0, ey, ez + l * 0.05), bw * 0.8, bh * 0.28) } else { nozzle_row(c, vec3(0.0, ey, ez + l * 0.05), bw * 0.95, engine_count(c), bh * 0.42) };
    body.extend(eng);

    // Freighters: a cargo keel behind the bow, containers clamped either side.
    if role == Role::Hauler {
        let (k0, k1) = (z1 - l * 0.02, ez);
        let kh = (top_s - bot) * 0.55;
        body.push(part(Shape::cuboid(w * 0.3, kh, k1 - k0).at_xyz(0.0, ey, (k0 + k1) * 0.5), c.pal.second));
        let n = 3 + c.tier as usize;
        let cl = (k1 - k0) / n as f32;
        for i in 0..n {
            let z = k0 + cl * (i as f32 + 0.5);
            let crate_ = |x: f32| part(Shape::chamfered(w * 0.34, kh * 1.25, cl * 0.9, kh * 0.08).at_xyz(x, ey, z), if i % 3 == 1 { c.pal.trim } else { c.pal.hull }).layer(Layer::paint(Vec3::Y).facing(Facing::Side).band(0.75, 0.9));
            body.extend([crate_(-w * 0.34), crate_(w * 0.34)]);
        }
    }
    // Miners: a drill turret under the chin and hoppers on the flanks.
    if role == Role::Miner {
        let at = vec3(0.0, bot - h * 0.05, z0 + (z1 - z0) * 0.25);
        body.push(part(Shape::sphere(20, h * 0.3).scale(vec3(1.0, 0.7, 1.0)).at(at), c.pal.second).smooth());
        body.push(part(Shape::cone(8, h * 0.16, l * 0.2).at(at + vec3(0.0, -h * 0.05, -l * 0.12)), c.pal.metal).sharp());
        let s = side(ey, z1 - l * 0.2);
        body.extend([-1.0, 1.0].map(|k| part(Shape::chamfered(w * 0.16, h * 0.55, l * 0.3, h * 0.06).at_xyz(k * (s.x + w * 0.06), bot + h * 0.2, z1 - l * 0.22), Hazard)));
        glows.push(glow(Steady, at + vec3(0.0, -h * 0.05, -l * 0.23), vec3(1.0, 0.8, 0.45), 1.2));
    }

    // Weapons along the deck shoulders, belly turrets on double hulls.
    let mut m = Model::new().with_all(body);
    if c.small() {
        let s = side(bot + h * 0.1, z0 + (z1 - z0) * 0.55);
        let gun = |k: f32| part(Shape::cylinder(6, h * 0.06, l * 0.3).at_xyz(k * s.x * 0.7, bot + h * 0.02, z0 + (z1 - z0) * 0.35), c.pal.metal).sharp();
        m = m.with_all([gun(-1.0), gun(1.0)]);
    } else {
        let pairs = c.guns.div_ceil(2).max(1);
        for i in 0..pairs {
            let z = z0 + (z1 - z0) * (0.3 + 0.45 * i as f32 / pairs as f32);
            let x = (z - z0) / (z1 - z0) * hw * 0.42;
            m = m.symmetric(turret(c, Gun::Wedge, deck(x, z), 1.0, h * 0.14, 2));
            if double && i % 2 == 1 {
                let b = cast(&solids, vec3(x, bot + h * 0.1, z), Vec3::NEG_Y);
                m = m.symmetric(turret(c, Gun::Wedge, b, -1.0, h * 0.12, 2));
            }
        }
    }
    // Motifs: flank armour, a hammer prow, stern fins.
    if c.has(Motif::Armoured) || c.has(Motif::Monolith) {
        let n = 2 + c.tier as usize;
        let plates: Vec<Part> = (0..n)
            .map(|i| {
                let z = z0 + (z1 - z0) * (0.35 + 0.55 * (i as f32 + 0.5) / n as f32);
                let s = side(bot + (top_s - bot) * 0.3, z);
                part(Shape::chamfered(h * 0.08, h * 0.38, (z1 - z0) * 0.5 / n as f32, h * 0.03).at_xyz(s.x + h * 0.02, bot + (top_s - bot) * 0.28, z), c.pal.second).sharp()
            })
            .collect();
        m = m.symmetric(plates);
    }
    if c.has(Motif::Hammerhead) {
        let at = vec3(0.0, bot + h * 0.12, z0 + l * 0.05);
        m = m.with(part(Shape::chamfered(w * 0.75, h * 0.32, l * 0.08, h * 0.08).at(at), c.pal.second).layer(Layer::overlay(Hazard, Vec3::Z).band(0.0, 0.2).facing(Facing::Toward(Vec3::NEG_Z))));
    }
    if c.has(Motif::Winged) || role == Role::Fighter {
        let fin = |k: f32| {
            let a = vec3(k * hw * 0.78, top_s * 0.6, z1 - l * 0.18);
            let b = vec3(k * hw * 0.82, top_s * 0.6, z1);
            part(blade(a, b, a + vec3(k * w * 0.1, h * 0.55, l * 0.12), b + vec3(k * w * 0.1, h * 0.55, l * 0.02), h * 0.04), c.pal.hull).layer(Layer::paint(Vec3::Y).band(0.75, 1.0))
        };
        m = m.with_all([fin(-1.0), fin(1.0)]);
    }
    let m = with_glows(m, glows);
    lights(m, vec3(-hw * 0.95, bot + h * 0.2, z1 - l * 0.02), vec3(0.0, top_s + ridge, z1))
}

// ---- Lancer ---------------------------------------------------------------------------

/// Needles: a long lathe-turned spine, a collar, cruciform fins and one
/// great engine bell.
fn lancer(c: &Ctx, g: &mut Gen) -> Model {
    let l = c.len;
    let role = c.role;
    let rad = l * match role {
        Role::Fighter | Role::Courier => 0.11,
        Role::Gunship => 0.1,
        Role::Hauler | Role::Miner => 0.11,
        Role::Capital => 0.085,
    } * c.knob(g, 5, 0.85, 1.15)
        * if c.has(Motif::Sleek) { 0.85 } else { 1.0 };
    let prof = match c.pick(6, 3) {
        0 => Profile::Ngon(6),
        1 => Profile::Ngon(8),
        _ => Profile::Squircle(2.2),
    };
    let nose = c.knob(g, 0, 0.18, 0.32);
    // Radius profile nose to tail: a needle, a waist, the reactor, the bell mount.
    let stations = [(0.0, 0.05), (nose, 0.62), (0.42, 0.72), (0.64, 1.0), (0.84, 0.92), (0.92, 0.7)];
    let squash = if c.form() == Form::Spindle { 0.85 } else { 1.0 };
    let secs: Vec<Sec> = stations.iter().map(|&(t, k)| sec(-l * 0.5 + t * l, rad * 2.0 * k, rad * 2.0 * k * squash, 0.0)).collect();
    let band = c.pick(4, 3);
    let crewed = c.crewed();
    let soft = matches!(prof, Profile::Squircle(_));
    let mut body = chain(&secs, prof, 0.0, c.pal.hull, |i, p| {
        let p = if soft { p.soft() } else { p };
        match (i, band) {
            (1, 1) => p.layer(Layer::paint(Vec3::Z).band(0.15, 0.45).rows(2)),
            (0, 2) => p.layer(Layer::paint(Vec3::Z).band(0.75, 1.0)),
            (2, _) if crewed => p.layer(c.windows(2, 0.3, 0.7, 2.0)),
            (3, _) => p.layer(Layer::paint(Vec3::Y).facing(Facing::Side).band(0.46, 0.54)),
            _ => p,
        }
    });
    let solids = Solid::of_parts(&body);
    let mid = along(&secs, 0.55);

    // The collar: a flange or a hoop of segments.
    let collar_z = -l * 0.5 + l * 0.6;
    let cr = rad * 1.25;
    if c.h[2] < 0.5 {
        body.push(part(Shape::frustum(16, cr * 0.9, cr, l * 0.035).at_xyz(0.0, 0.0, collar_z), c.pal.second).round(cr * 0.05));
    } else {
        body.extend(hoop(12, rad * 1.05, cr * 1.05, l * 0.03, 0.0, collar_z, c.pal.second));
    }
    // The bell and its boosters.
    let tail = secs.last().unwrap().z;
    let (bell, gl) = nozzle(c, vec3(0.0, 0.0, tail), rad * 1.1);
    body.extend(bell);
    let mut glows = vec![gl];
    let boosters = [0usize, 2, 4][c.pick(3, 3)];
    for i in 0..boosters {
        let a = i as f32 / boosters as f32 * TAU + PI / 4.0;
        let at = vec3(a.cos(), a.sin(), 0.0) * rad * 1.35 + Vec3::Z * (tail - l * 0.06);
        body.push(part(Shape::capsule(12, rad * 0.28, l * 0.16).at(at - Vec3::Z * l * 0.06), c.pal.hull).soft());
        let (p, gl) = nozzle(c, at + Vec3::Z * l * 0.02, rad * 0.25);
        body.extend(p);
        glows.push(gl);
    }
    // Fins: three or four swept blades, tipped in trim.
    let fins = if c.h[1] < 0.5 { 3 } else { 4 };
    let sweep = c.knob(g, 7, 0.05, 0.2) * l;
    let span = rad * if role == Role::Fighter { 2.6 } else { 1.9 };
    for i in 0..fins {
        let a = i as f32 / fins as f32 * TAU + if fins == 4 { PI / 4.0 } else { FRAC_PI_2 };
        let d = vec3(a.cos(), a.sin(), 0.0);
        let (za, zb) = (-l * 0.5 + l * 0.66, -l * 0.5 + l * 0.9);
        let ra = cast(&solids, vec3(0.0, 0.0, za), d) - d * rad * 0.2;
        let rb = cast(&solids, vec3(0.0, 0.0, zb), d) - d * rad * 0.2;
        let ta = ra + d * span + Vec3::Z * sweep;
        let tb = rb + d * span * 0.95 + Vec3::Z * (sweep * 0.4);
        body.push(part(blade(ra, rb, ta, tb, rad * 0.09), c.pal.hull));
        body.push(part(blade(ta - d * span * 0.14, tb - d * span * 0.14, ta + d * span * 0.02, tb + d * span * 0.02, rad * 0.05), c.pal.trim));
    }
    // Cockpit for small craft.
    if c.small() {
        let at = cast(&solids, vec3(0.0, 0.0, -l * 0.5 + l * nose * 1.1), Vec3::Y);
        body.push(canopy(at - Vec3::Y * rad * 0.15, rad * 0.9, rad * 0.55, l * 0.2, false));
    }
    // Freighters: a ring of cargo canisters round the waist.
    if role == Role::Hauler {
        let n = 5 + c.tier as usize;
        let cr = rad * 0.55;
        let rows = 1 + c.tier.min(1) as usize;
        for row in 0..rows {
            let z = -l * 0.5 + l * (0.32 + 0.2 * row as f32);
            for i in 0..n {
                let a = i as f32 / n as f32 * TAU;
                let at = vec3(a.cos(), a.sin(), 0.0) * (rad * 0.75 + cr) + Vec3::Z * z;
                body.push(part(Shape::cylinder(12, cr, l * 0.18).at(at), if i % 2 == 0 { c.pal.second } else { c.pal.hull }).round(cr * 0.2));
            }
            body.extend(hoop(16, rad * 0.7, rad * 0.75 + cr * 2.1, l * 0.012, 0.0, z - l * 0.06, DarkPlate));
        }
    }
    // Miners: a drill for a nose and a pair of claws.
    if role == Role::Miner {
        let z = -l * 0.5;
        body.push(part(Shape::cone(10, rad * 0.55, l * 0.16).at_xyz(0.0, 0.0, z - l * 0.06), c.pal.metal).sharp());
        body.extend([-1.0, 1.0].map(|k| part(beam(vec3(k * rad * 0.5, -rad * 0.2, z + l * 0.15), vec3(k * rad * 1.3, -rad * 0.5, z - l * 0.08), rad * 0.12), c.pal.second).sharp()));
        glows.push(glow(Steady, vec3(0.0, 0.0, z - l * 0.15), vec3(1.0, 0.8, 0.45), 1.0));
    }
    // A great ring on ring-form hulls.
    let mut span_x = rad * 1.4;
    if c.form() == Form::Ring || c.has(Motif::Ringed) {
        let r_out = if c.form() == Form::Ring { rad * 3.2 } else { rad * 1.9 };
        let z = mid.z - l * 0.05;
        let ring_layer = Layer::windows(Vec3::Z).facing(Facing::Out).around(vec3(0.0, 0.0, z)).band(0.2, 0.8).rows(2).pitch(0.6);
        body.extend(hoop(16, r_out * 0.86, r_out, l * 0.05, 0.0, z, c.pal.hull).into_iter().map(|p| if crewed { p.layer(ring_layer) } else { p }));
        for i in 0..3 {
            let a = i as f32 / 3.0 * TAU + FRAC_PI_2;
            let d = vec3(a.cos(), a.sin(), 0.0);
            body.push(part(beam(d * rad * 0.6 + Vec3::Z * z, d * r_out * 0.88 + Vec3::Z * z, l * 0.012), c.pal.second).sharp());
        }
        span_x = span_x.max(r_out);
    }
    let mut m = Model::new().with_all(body);
    // Outrigger pods on spindles.
    if c.form() == Form::Spindle || c.has(Motif::Podded) {
        let x = rad * 2.4;
        let z = -l * 0.5 + l * 0.68;
        let pod = vec![
            part(Shape::capsule(20, rad * 0.45, l * 0.38).at_xyz(x, 0.0, z), c.pal.hull).soft().layer(Layer::paint(Vec3::Z).band(0.0, 0.18)),
            part(beam(vec3(rad * 0.6, 0.0, z), vec3(x, 0.0, z), rad * 0.12), c.pal.second).sharp(),
        ];
        let (p, gl) = nozzle(c, vec3(x, 0.0, z + l * 0.19), rad * 0.35);
        m = with_glows(m.symmetric(pod).symmetric(p), [gl, mirror(gl)]);
        span_x = span_x.max(x);
    }
    // Guns: blisters on the spine.
    let n = c.guns.min(8);
    for i in 0..n {
        let t = 0.3 + 0.4 * (i / 2) as f32 / n.div_ceil(2).max(1) as f32;
        let up = if i % 2 == 0 { 1.0 } else { -1.0 };
        let at = cast(&solids, vec3(0.0, 0.0, -l * 0.5 + l * t), Vec3::Y * up);
        m = m.with_all(turret(c, Gun::Blister, at, up, rad * 0.32, 1));
    }
    let m = with_glows(m, glows);
    lights(m, vec3(-span_x, 0.0, mid.z), vec3(0.0, rad, tail))
}

// ---- Frame ----------------------------------------------------------------------------

/// Working ships: a cab up front, an exposed keel or truss, modules clamped
/// along it, an engine block at the back. Hazard stripes for trim.
fn frame(c: &Ctx, g: &mut Gen) -> Model {
    let l = c.len;
    let role = c.role;
    let w = l * match role {
        Role::Fighter | Role::Courier => 0.42,
        Role::Hauler => 0.34,
        Role::Miner => 0.4,
        Role::Gunship => 0.36,
        Role::Capital => 0.3,
    } * c.knob(g, 6, 0.9, 1.1);
    let z0 = -l * 0.5;
    let cab_l = l * if c.small() { 0.34 } else { 0.18 };
    let cab_h = w * c.knob(g, 0, 0.55, 0.75);
    let cab_w = w * 0.78;
    let mut body = vec![];
    // The cab: a chamfered box, its face glazed.
    let cab = match c.pick(0, 3) {
        0 => Shape::chamfered(cab_w, cab_h, cab_l, cab_h * 0.18),
        1 => Shape::chamfered(cab_w, cab_h, cab_l, cab_h * 0.32).taper(0.82),
        _ => Shape::wedge(cab_w, cab_h, cab_l, cab_h * 0.55),
    };
    body.push(part(cab.at_xyz(0.0, 0.0, z0 + cab_l * 0.5), c.pal.hull).layer(Layer::windows(Vec3::Y).facing(Facing::Toward(Vec3::NEG_Z)).band(0.5, 0.82).rows(1 + c.small() as u32).pitch(cab_w * 0.18).glow(2.5)));
    body.push(part(Shape::cuboid(cab_w * 1.02, cab_h * 0.16, cab_l * 0.3).at_xyz(0.0, -cab_h * 0.38, z0 + cab_l * 0.15), c.pal.second).layer(Layer::overlay(Hazard, Vec3::Z).band(0.0, 0.5).facing(Facing::Toward(Vec3::NEG_Z))));
    // The back end: an engine block.
    let eng_l = l * 0.14;
    let tail = l * 0.5 - l * 0.06;
    let (ew, eh) = (w * 0.86, cab_h * 0.9);
    body.push(part(Shape::chamfered(ew, eh, eng_l, eh * 0.12).at_xyz(0.0, 0.0, tail - eng_l * 0.5), c.pal.hull).layer(Layer::paint(Vec3::Z).band(0.8, 1.0)));
    let grid = if c.h[3] < 0.5 { (2, 2) } else { (engine_count(c).max(2), 1) };
    let r = (ew / (grid.0 as f32 * 2.3)).min(eh / (grid.1 as f32 * 2.3));
    let mut glows = vec![];
    for j in 0..grid.1 {
        let y = (j as f32 - (grid.1 as f32 - 1.0) * 0.5) * r * 2.3;
        let (p, gl) = nozzle_row(c, vec3(0.0, y, tail), ew * 0.95, grid.0, r);
        body.extend(p);
        glows.extend(gl);
    }
    // The keel between: an open truss or a solid spine.
    let (k0, k1) = (z0 + cab_l, tail - eng_l);
    let kl = k1 - k0;
    let truss = c.has(Motif::Trussed) || (c.h[1] > 0.45 && !c.small());
    let kw = w * 0.42;
    let twin = c.form() == Form::Twin && !c.small();
    let keels: &[f32] = if twin { &[-0.6, 0.6] } else { &[0.0] };
    for &kx in keels {
        let x = kx * w;
        if truss {
            let r = (w * 0.035).max(0.05);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                body.push(part(beam(vec3(x + sx * kw * 0.5, sy * kw * 0.5, k0), vec3(x + sx * kw * 0.5, sy * kw * 0.5, k1), r), c.pal.second).sharp());
            }
            let bays = (kl / (kw * 1.1)).round().max(1.0) as usize;
            for b in 0..bays {
                let (za, zb) = (k0 + kl * b as f32 / bays as f32, k0 + kl * (b + 1) as f32 / bays as f32);
                for (s, sy) in [(-1.0, 1.0), (1.0, -1.0)] {
                    body.push(part(beam(vec3(x + s * kw * 0.5, sy * kw * 0.5, za), vec3(x + s * kw * 0.5, -sy * kw * 0.5, zb), r * 0.7), c.pal.second).sharp());
                }
                body.push(part(Shape::cuboid(kw + r * 2.0, kw + r * 2.0, r * 2.4).at_xyz(x, 0.0, za), c.pal.second).sharp());
            }
        } else {
            body.push(part(Shape::chamfered(kw, kw, kl, kw * 0.15).at_xyz(x, 0.0, (k0 + k1) * 0.5), c.pal.second));
        }
    }
    if twin {
        body.push(part(Shape::cuboid(w * 1.3, kw * 0.3, kl * 0.3).at_xyz(0.0, 0.0, (k0 + k1) * 0.5), c.pal.second));
    }
    // Modules clamped to the keel: containers, tanks, hoppers or gun decks.
    let tanks = c.has(Motif::Bulbous) || c.h[2] > 0.6;
    let n = ((kl / (w * 0.55)).round() as usize).clamp(1, 6);
    let ml = kl / n as f32;
    let stack = 1 + (c.has(Motif::Stacked) || role == Role::Capital) as usize;
    for i in 0..n {
        let z = k0 + ml * (i as f32 + 0.5);
        let alt = i % 3 == 2;
        for s in 0..stack {
            let y = s as f32 * w * 0.5;
            for &kx in keels {
                let x = kx * w;
                let size = w * 0.62;
                body.push(match role {
                    Role::Hauler | Role::Capital | Role::Courier if !tanks => part(Shape::chamfered(size, size * 0.8, ml * 0.88, size * 0.05).at_xyz(x, y, z), if alt { c.pal.trim } else { c.pal.hull }).layer(Layer::paint(Vec3::Y).facing(Facing::Side).band(0.1, 0.2)),
                    Role::Hauler | Role::Capital | Role::Courier => part(Shape::cylinder(12, size * 0.42, ml * 0.86).at_xyz(x, y, z), Brushed).round(size * 0.12),
                    Role::Miner => part(Shape::wedge(size, size * 0.7, ml * 0.88, size * 0.4).at_xyz(x, y - size * 0.1, z), Hazard),
                    _ => part(Shape::chamfered(size * 0.9, size * 0.5, ml * 0.88, size * 0.08).at_xyz(x, y, z), c.pal.hull),
                });
            }
        }
    }
    let mut body = c.greebles(body, 12, 0.6);
    let solids = Solid::of_parts(&body);

    // Small craft and miners: grab arms out front.
    if role == Role::Miner || (c.small() && c.h[5] < 0.5) {
        for k in [-1.0, 1.0] {
            let a = vec3(k * cab_w * 0.45, -cab_h * 0.25, z0 + cab_l * 0.4);
            let b = vec3(k * cab_w * 0.62, -cab_h * 0.4, z0 - l * 0.1);
            body.push(part(beam(a, b, w * 0.05), c.pal.second).sharp());
            body.push(part(Shape::gem(4, w * 0.07, l * 0.1, 0.3).at(b - Vec3::Z * l * 0.03), c.pal.metal).sharp());
        }
    }
    if role == Role::Miner {
        glows.push(glow(Steady, vec3(0.0, -cab_h * 0.4, z0 - l * 0.14), vec3(1.0, 0.8, 0.45), 1.2));
    }
    // A bridge pod on the cab of big ships.
    if c.crewed() {
        let at = cast(&solids, vec3(0.0, 0.0, z0 + cab_l * 0.6), Vec3::Y);
        body.push(part(Shape::chamfered(cab_w * 0.5, cab_h * 0.3, cab_l * 0.45, cab_h * 0.06).at(at + Vec3::Y * cab_h * 0.12), c.pal.hull).layer(c.windows(1, 0.35, 0.75, 4.0)));
    }
    let mut m = Model::new().with_all(body);
    // Guns on top of the modules.
    let pairs = c.guns.div_ceil(2).max(1);
    for i in 0..pairs {
        let z = k0 + kl * (0.2 + 0.6 * i as f32 / pairs as f32);
        let x = if twin { w * 0.6 } else { w * 0.18 };
        let at = cast(&solids, vec3(x, 0.0, z), Vec3::Y);
        let gun = turret(c, Gun::Box, at, 1.0, w * 0.1, 1 + (c.tier > 0) as usize);
        m = if twin || c.small() { m.symmetric(gun) } else { m.with_all(gun) };
    }
    let m = with_glows(m, glows);
    lights(m, vec3(-cab_w * 0.52, cab_h * 0.3, z0 + cab_l * 0.5), vec3(0.0, eh * 0.55, tail - eng_l * 0.5))
}

// ---- Seed ----------------------------------------------------------------------------

/// Grown hulls: a smooth seed-pod body, swept petals in the second colour,
/// bulbs on stalks, bioluminescent seams and a glowing heart for an engine.
fn seed(c: &Ctx, g: &mut Gen) -> Model {
    let l = c.len;
    let role = c.role;
    let fat = c.knob(g, 0, 0.3, 0.42) * if c.has(Motif::Sleek) { 0.8 } else { 1.0 } * if c.has(Motif::Bulbous) { 1.15 } else { 1.0 };
    let flat = if c.form() == Form::Disc { 0.45 } else { c.knob(g, 5, 0.7, 1.0) };
    let rad = l * fat * 0.5;
    let body_l = l * 0.82;
    let zc = -l * 0.06;
    let shell = Shape::teardrop(72, rad, body_l).scale(vec3(1.0, flat, 1.0)).at_xyz(0.0, 0.0, zc);
    let seam = Layer::strip(c.pal.lamp, Vec3::Y).facing(Facing::Side).band(0.492, 0.508).pitch((l * 0.03).max(0.3)).glow(1.8);
    let mut body = vec![part(shell, c.pal.hull).smooth().layer(seam)];
    let solids = Solid::of_parts(&body);
    let mut glows = vec![];
    // Petals: three to five leaves sweeping back from the shoulders.
    let petals = 3 + c.pick(1, 3);
    let sweep = c.knob(g, 2, 0.15, 0.45);
    let reach = rad * if c.small() { 1.6 } else { 1.15 };
    for i in 0..petals {
        let a = i as f32 / petals as f32 * TAU + FRAC_PI_2 + if petals % 2 == 0 { PI / petals as f32 } else { 0.0 };
        let d = vec3(a.cos(), a.sin() * flat, 0.0).normalize();
        let root = cast(&solids, vec3(0.0, 0.0, zc + body_l * 0.05), d) - d * rad * 0.12;
        let root_b = cast(&solids, vec3(0.0, 0.0, zc + body_l * 0.3), d) - d * rad * 0.12;
        let tip = root + d * reach + Vec3::Z * l * sweep;
        let side = d.cross(Vec3::Z).normalize_or_zero();
        let mid = (root + tip) * 0.5;
        let leaf = Shape::from_points([
            root,
            root_b,
            mid + side * rad * 0.22 + Vec3::Z * l * 0.02,
            mid - side * rad * 0.22 + Vec3::Z * l * 0.02,
            tip,
            mid + d * rad * 0.05 + Vec3::Z * l * 0.06,
            mid - d * rad * 0.06 + Vec3::Z * l * 0.04,
        ]);
        body.push(part(leaf, c.pal.second).soft());
        glows.push(glow(Steady, tip, c.pal.lamp_color, rad * 0.25));
    }
    // A glowing heart at the tail.
    let tail = zc + body_l * 0.5;
    body.push(part(Shape::sphere(32, rad * 0.32).scale(vec3(1.0, flat, 0.6)).at_xyz(0.0, 0.0, tail - rad * 0.05), Biolume).smooth());
    glows.push(glow(Engine, vec3(0.0, 0.0, tail + rad * 0.3), c.pal.lamp_color.lerp(c.pal.engine_color, 0.4), rad * 2.2));
    // Bulbs on stalks.
    let pods = match role {
        Role::Hauler => 3 + c.tier as usize,
        Role::Capital => 4,
        _ if c.form() == Form::Cluster => 1 + c.pick(3, 2),
        _ => 0,
    };
    for i in 0..pods {
        let t = (i as f32 + 0.5) / pods as f32;
        let a = if pods == 1 { -FRAC_PI_2 } else { (t - 0.5) * 2.2 };
        let d = vec3(a.cos(), -a.sin() * 0.6 - 0.25, 0.0).normalize();
        let z = zc + body_l * (0.25 - 0.5 * t) * 0.8;
        let surf = cast(&solids, vec3(0.0, 0.0, z), d);
        let pr = rad * if role == Role::Hauler { 0.55 } else { 0.42 };
        let centre = surf + d * pr * 1.15;
        let bulb = part(Shape::sphere(40, pr).scale(vec3(1.0, 0.85, 1.3)).at(centre), if i % 2 == 0 { c.pal.hull } else { c.pal.second })
            .smooth()
            .layer(Layer::strip(c.pal.lamp, Vec3::Y).facing(Facing::Side).band(0.49, 0.51).pitch(0.5).glow(1.8));
        let stalk = part(Shape::capsule(12, pr * 0.28, (centre - surf).length() * 2.0).rotate(Quat::from_rotation_arc(Vec3::Z, d)).at((surf + centre) * 0.5), c.pal.second).smooth();
        if pods > 1 && i % 2 == 1 {
            body.extend([bulb, stalk].map(Part::mirror_x));
        } else {
            body.extend([bulb, stalk]);
        }
    }
    // Crystal growths, or a crown of thorns.
    if c.has(Motif::Crystal) {
        for i in 0..4 {
            let a = FRAC_PI_2 + (i as f32 - 1.5) * 0.45;
            let d = vec3(a.cos(), a.sin(), 0.0);
            let at = cast(&solids, vec3(0.0, 0.0, zc - body_l * 0.05 + i as f32 * rad * 0.2), d);
            body.push(part(Shape::gem(5, rad * 0.12, rad * 0.9, 0.4).rotate(Quat::from_rotation_arc(Vec3::Z, (d + Vec3::Z * 0.4).normalize())).at(at), CrystalRock).sharp());
        }
        glows.push(glow(Steady, vec3(0.0, rad * flat * 1.1, zc), c.pal.lamp_color, rad * 0.9));
    } else if c.h[6] > 0.5 || c.has(Motif::Spined) {
        for i in 0..5 {
            let a = FRAC_PI_2 + (i as f32 - 2.0) * 0.5;
            let d = vec3(a.cos(), a.sin() * flat, 0.0).normalize();
            let at = cast(&solids, vec3(0.0, 0.0, zc - body_l * 0.25), d);
            body.push(part(Shape::cone(5, rad * 0.06, rad * 0.8).rotate(Quat::from_rotation_arc(Vec3::NEG_Z, (d * 0.5 - Vec3::Z).normalize())).at(at), c.pal.second).sharp());
        }
    }
    // An eye: a glazed blister forward.
    let at = cast(&solids, vec3(0.0, 0.0, zc - body_l * 0.22), Vec3::Y);
    body.push(part(Shape::sphere(24, rad * 0.2).scale(vec3(1.0, 0.6, 1.6)).at(at - Vec3::Y * rad * 0.05), Glass).smooth());
    let mut m = Model::new().with_all(body);
    // Weapons: blisters along the flanks.
    for i in 0..c.guns.min(6) {
        let a: f32 = if i % 2 == 0 { 0.35 } else { -0.35 };
        let d = vec3(a.cos(), a.sin() * flat, 0.0).normalize();
        let at = cast(&solids, vec3(0.0, 0.0, zc - body_l * (0.1 + 0.08 * (i / 2) as f32)), d);
        m = m.symmetric(turret(c, Gun::Blister, at, if a > 0.0 { 1.0 } else { -1.0 }, rad * 0.16, 1));
    }
    if c.has(Motif::Ringed) {
        m = m.with_all(hoop(20, rad * 1.15, rad * 1.3, l * 0.025, 0.0, zc + body_l * 0.15, c.pal.second).into_iter().map(Part::soft));
    }
    let m = with_glows(m, glows);
    lights(m, vec3(-rad * 0.98, 0.0, zc), vec3(0.0, rad * flat, tail))
}

// ---- Junker ----------------------------------------------------------------------------

/// Raiders: a hull welded to an engine too big for it, plates bolted on at
/// odd angles, a ram, spikes and warpaint.
fn junker(c: &Ctx, g: &mut Gen) -> Model {
    let l = c.len;
    let w = l * if c.small() { 0.34 } else { 0.3 } * c.knob(g, 7, 0.9, 1.15);
    let h = w * 0.62;
    let z0 = -l * 0.5;
    // The hull: a tapered box.
    let hull_l = l * 0.62;
    let hz = z0 + hull_l * 0.5 + l * 0.04;
    let tilt = g.range(-0.04, 0.04);
    let mut body = vec![part(Shape::chamfered(w, h, hull_l, h * 0.2).taper(c.knob(g, 2, 0.35, 0.7)).rot_z(tilt).at_xyz(0.0, 0.0, hz), c.pal.hull)];
    let solids = Solid::of_parts(&body);
    // The engine: oversized, often offset.
    let er = w * c.knob(g, 0, 0.38, 0.55);
    let el = l * 0.34;
    let off = if c.h[1] > 0.5 { vec3(g.range(-0.3, 0.3) * w, h * g.range(0.1, 0.35), 0.0) } else { Vec3::ZERO };
    let ez = z0 + hull_l + l * 0.04 + el * 0.4;
    let eng = vec3(off.x, off.y, ez);
    body.push(part(Shape::cylinder(10, er, el).at(eng), c.pal.second).round(er * 0.08));
    body.extend(hoop(10, er * 0.95, er * 1.12, el * 0.08, eng.y, ez - el * 0.25, c.pal.metal).into_iter().map(|p| p.map_shape(|s| s.at_xyz(eng.x, 0.0, 0.0))));
    let (p, gl) = nozzle(c, vec3(eng.x, eng.y, ez + el * 0.5), er * 0.95);
    body.extend(p);
    let mut glows = vec![gl];
    // A mismatched second engine on one side.
    if (c.h[1] > 0.3 && !c.small()) || c.has(Motif::Podded) {
        let side = if g.chance(0.5) { 1.0 } else { -1.0 };
        let at = vec3(side * (w * 0.5 + er * 0.5), -h * 0.2, z0 + hull_l * 0.75);
        body.push(part(Shape::cylinder(8, er * 0.5, l * 0.28).at(at), c.pal.hull).round(er * 0.06));
        body.push(part(beam(vec3(side * w * 0.3, -h * 0.2, at.z), at, er * 0.12), c.pal.second).sharp());
        let (p, gl) = nozzle(c, at + Vec3::Z * l * 0.14, er * 0.45);
        body.extend(p);
        glows.push(gl);
    }
    // Bolted plates at angles.
    let plates = 2 + c.pick(3, 4) + c.has(Motif::Armoured) as usize * 2;
    for i in 0..plates {
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let z = z0 + l * 0.04 + hull_l * g.range(0.3, 0.95);
        let y = g.range(-0.3, 0.3) * h;
        let at = cast(&solids, vec3(0.0, y, z), Vec3::X * side);
        let pl = Shape::cuboid(w * 0.06, h * g.range(0.4, 0.8), hull_l * g.range(0.15, 0.3)).rot_x(g.range(-0.25, 0.25)).rot_y(g.range(-0.15, 0.15) * side).at(at + Vec3::X * side * w * 0.02);
        body.push(part(pl, if i % 3 == 2 { c.pal.hull } else { c.pal.second }).sharp());
    }
    // The business end: a ram, a jaw or a dozer blade.
    match c.pick(2, 3) {
        0 => body.push(part(Shape::cone(4, h * 0.25, l * 0.2).rot_z(PI / 4.0).at_xyz(0.0, -h * 0.1, z0 - l * 0.03), c.pal.metal).sharp()),
        1 => body.extend([-1.0, 1.0].map(|k| part(Shape::gem(4, h * 0.12, l * 0.25, 0.7).rot_y(k * 0.12).at_xyz(k * w * 0.32, -h * 0.15, z0 - l * 0.02), c.pal.metal).sharp())),
        _ => body.push(part(Shape::wedge(w * 1.05, h * 0.5, l * 0.1, h * 0.05).at_xyz(0.0, -h * 0.22, z0 + l * 0.08), c.pal.second).layer(Layer::overlay(Hazard, Vec3::Z).band(0.0, 0.4).facing(Facing::Toward(Vec3::NEG_Z)))),
    }
    // Spikes along the spine.
    if c.has(Motif::Spined) || c.h[6] > 0.5 {
        let n = 3 + c.tier as usize;
        for i in 0..n {
            let z = z0 + l * 0.04 + hull_l * (0.25 + 0.6 * i as f32 / n as f32);
            let at = cast(&solids, vec3(0.0, 0.0, z), Vec3::Y);
            body.push(part(Shape::cone(4, h * 0.1, h * 0.7).rot_x(-FRAC_PI_2 + 0.5).at(at + vec3(0.0, h * 0.2, h * 0.15)), c.pal.metal).sharp());
        }
    }
    // A cockpit, off to one side if the builder felt like it.
    let cx = if c.h[4] > 0.6 { w * 0.22 } else { 0.0 };
    let at = cast(&solids, vec3(cx, 0.0, z0 + l * 0.04 + hull_l * 0.3), Vec3::Y);
    body.push(part(Shape::chamfered(w * 0.3, h * 0.3, hull_l * 0.25, h * 0.08).taper(0.6).at(at + Vec3::Y * h * 0.08), c.pal.second));
    body.push(part(Shape::cuboid(w * 0.26, h * 0.1, hull_l * 0.08).at(at + vec3(0.0, h * 0.14, -hull_l * 0.09)), Windows));
    // Crude wings.
    if c.has(Motif::Winged) || c.form() == Form::Delta {
        let mut wing = |k: f32| {
            let droop = g.range(-0.2, 0.1) * h;
            let a = vec3(k * w * 0.45, -h * 0.1, z0 + hull_l * 0.45);
            let b = vec3(k * w * 0.45, -h * 0.1, z0 + hull_l * 0.85);
            part(blade(a, b, a + vec3(k * w * 0.9, droop, l * 0.12), b + vec3(k * w * 0.85, droop, 0.0), h * 0.06), c.pal.hull).sharp()
        };
        let pair = [wing(-1.0), wing(1.0)];
        body.extend(pair);
    }
    // Twin form: a second hull alongside.
    if c.form() == Form::Twin {
        let x = w * 1.25;
        body.push(part(Shape::chamfered(w * 0.6, h * 0.8, hull_l * 0.85, h * 0.15).taper(0.5).at_xyz(x, -h * 0.05, hz + l * 0.05), c.pal.hull));
        body.push(part(Shape::cuboid(x, h * 0.2, hull_l * 0.25).at_xyz(x * 0.5, 0.0, hz + l * 0.02), c.pal.second));
        let (p, gl) = nozzle(c, vec3(x, -h * 0.05, hz + hull_l * 0.45), w * 0.22);
        body.extend(p);
        glows.push(gl);
    }
    let body = c.greebles(body, 13, 0.4);
    let mut m = Model::new().with_all(body);
    // Guns: boxy pods with long barrels hung under and over.
    for i in 0..c.guns.min(6) {
        let up = if i % 2 == 0 { 1.0 } else { -1.0 };
        let x = if c.h[1] > 0.5 { if i < 2 { w * 0.28 } else { -w * 0.3 } } else { 0.0 };
        let at = cast(&solids, vec3(x, 0.0, z0 + l * 0.04 + hull_l * (0.35 + 0.15 * (i / 2) as f32)), Vec3::Y * up);
        m = m.with_all(turret(c, Gun::Box, at, up, w * 0.12, 2));
    }
    let m = with_glows(m, glows);
    lights(m, vec3(-w * 0.55, 0.0, hz), vec3(eng.x, eng.y + er, ez))
}

// ---- Saucer ----------------------------------------------------------------------------

/// Discs: a saucer with a dome; bigger hulls hang a secondary hull and a
/// pair of nacelles off it.
fn saucer(c: &Ctx, g: &mut Gen) -> Model {
    let l = c.len;
    let role = c.role;
    let cruiser = matches!(role, Role::Gunship | Role::Capital | Role::Hauler) && (c.h[3] > 0.4 || role == Role::Capital) && c.form() != Form::Ring;
    let r = l * if cruiser { 0.27 } else { 0.47 } * c.knob(g, 0, 0.9, 1.08);
    let t = r * c.knob(g, 0, 0.22, 0.34);
    let zc = if cruiser { -l * 0.5 + r } else { 0.0 };
    let sides = if c.h[5] > 0.75 { 12 } else { 40 };
    let disc = part(Shape::lens(sides, r, t).at_xyz(0.0, 0.0, zc), c.pal.hull);
    let disc = if sides > 16 { disc.soft() } else { disc };
    let mut body = vec![disc];
    let solids = Solid::of_parts(&body);
    // Rim: a band of windows on crewed hulls, running lights on the rest.
    if c.crewed() || cruiser {
        body.extend((0..16).map(|i| {
            let a0 = i as f32 / 16.0 * TAU;
            part(Shape::ring_segment(r * 0.985, r * 1.02, t * 0.22, a0, a0 + TAU / 16.0 * 0.98).rot_x(FRAC_PI_2).at_xyz(0.0, 0.0, zc), c.pal.second)
                .layer(Layer::windows(Vec3::Y).around(vec3(0.0, 0.0, zc)).facing(Facing::Out).band(0.25, 0.75).rows(1).pitch(0.6).glow(2.4).seed(i as f32))
        }));
    } else {
        body.push(part(Shape::cylinder(sides.min(24), r * 0.99, t * 0.12).rot_x(FRAC_PI_2).at_xyz(0.0, 0.0, zc), c.pal.second).layer(Layer::strip(c.pal.lamp, Vec3::Y).around(vec3(0.0, 0.0, zc)).facing(Facing::Out).band(0.2, 0.8).pitch(1.4)));
    }
    // A dome: glass bubble, or a stepped bridge.
    let dome_r = r * if c.small() { 0.36 } else { 0.28 };
    if c.h[1] < 0.5 || c.small() {
        body.push(part(Shape::sphere(40, dome_r).scale(vec3(1.0, 0.55, 1.0)).at_xyz(0.0, t * 0.42, zc - r * 0.08), Glass).smooth());
        body.push(part(Shape::cylinder(24, dome_r * 1.12, t * 0.12).rot_x(FRAC_PI_2).at_xyz(0.0, t * 0.42, zc - r * 0.08), c.pal.trim).soft());
    } else {
        body.push(part(Shape::lens(24, dome_r * 1.6, t * 0.7).at_xyz(0.0, t * 0.4, zc), c.pal.hull).soft().layer(Layer::paint(Vec3::Y).band(0.0, 0.3)));
        body.push(part(Shape::sphere(24, dome_r * 0.55).scale(vec3(1.0, 0.5, 1.0)).at_xyz(0.0, t * 0.72, zc), c.pal.second).smooth());
    }
    // Belly: a sensor dome.
    body.push(part(Shape::sphere(24, dome_r * 0.7).scale(vec3(1.0, 0.5, 1.0)).at_xyz(0.0, -t * 0.4, zc), c.pal.second).smooth());
    let mut glows = vec![glow(Steady, vec3(0.0, -t * 0.62, zc), c.pal.lamp_color, dome_r * 0.6)];
    let mut span = r;
    let mut tail = zc + r;
    if cruiser {
        // Secondary hull below and behind, on a neck.
        let sr = r * 0.32;
        let sl = l * 0.5;
        let sz = zc + r * 0.55 + sl * 0.3;
        let sy = -t * 1.6;
        body.push(part(Shape::capsule(24, sr, sl).scale(vec3(1.0, 0.85, 1.0)).at_xyz(0.0, sy, sz), c.pal.hull).soft().layer(Layer::paint(Vec3::Z).band(0.0, 0.08)));
        body.push(part(Shape::chamfered(sr * 0.6, t * 1.4, r * 0.4, sr * 0.1).taper(0.6).rot_x(0.35).at_xyz(0.0, sy * 0.5, zc + r * 0.75), c.pal.hull));
        body.push(part(Shape::sphere(24, sr * 0.75).scale(vec3(1.0, 1.0, 0.5)).at_xyz(0.0, sy, sz - sl * 0.5 + sr * 0.2), Biolume).smooth());
        glows.push(glow(Steady, vec3(0.0, sy, sz - sl * 0.5), vec3(0.45, 0.75, 1.0), sr * 1.3));
        // Nacelles on swept pylons.
        let (nr, nl) = (r * 0.12, l * 0.48);
        let nx = r * 0.62;
        let ny = if c.h[4] > 0.5 { t * 1.4 } else { sy * 0.3 };
        let nz = sz + sl * 0.15;
        let nac = vec![
            part(Shape::capsule(20, nr, nl).at_xyz(nx, ny, nz), c.pal.hull).soft().layer(Layer::paint(Vec3::Y).facing(Facing::Side).band(0.4, 0.6)),
            part(Shape::sphere(20, nr * 0.85).scale(vec3(1.0, 1.0, 1.4)).at_xyz(nx, ny, nz - nl * 0.42), EngineCold).smooth(),
            part(blade(vec3(0.0, sy + sr * 0.5, nz - nl * 0.1), vec3(0.0, sy + sr * 0.5, nz + nl * 0.25), vec3(nx, ny, nz - nl * 0.05), vec3(nx, ny, nz + nl * 0.2), nr * 0.3), c.pal.hull),
        ];
        body.extend(nac.iter().cloned());
        body.extend(nac.into_iter().map(Part::mirror_x));
        glows.extend([-1.0, 1.0].map(|k| glow(Steady, vec3(k * nx, ny, nz - nl * 0.5), vec3(0.4, 0.7, 1.0), nr * 3.0)));
        glows.extend([-1.0, 1.0].map(|k| glow(Engine, vec3(k * nx, ny, nz + nl * 0.5 + nr), c.pal.engine_color, nr * 2.5)));
        span = span.max(nx + nr);
        tail = nz + nl * 0.5;
    } else {
        // Impulse engines at the trailing rim.
        let n = if c.small() { 2 } else { 2 + c.tier as usize };
        let (p, gl) = nozzle_row(c, vec3(0.0, 0.0, zc + r * 0.88), r * 0.9, n, t * 0.32);
        body.extend(p);
        glows.extend(gl);
    }
    // Ring-form: an outer ring on spokes.
    if c.form() == Form::Ring || c.has(Motif::Ringed) {
        let ro = r * 1.35;
        body.extend((0..20).map(|i| {
            let a0 = i as f32 / 20.0 * TAU;
            part(Shape::ring_segment(ro * 0.9, ro, t * 0.4, a0, a0 + TAU / 20.0 * 1.01).rot_x(FRAC_PI_2).at_xyz(0.0, 0.0, zc), c.pal.second)
        }));
        for i in 0..4 {
            let a = i as f32 / 4.0 * TAU + PI / 4.0;
            let d = vec3(a.cos(), 0.0, a.sin());
            body.push(part(beam(d * r * 0.95 + Vec3::Z * zc, d * ro * 0.92 + Vec3::Z * zc, t * 0.08), c.pal.second).sharp());
        }
        span = span.max(ro);
    }
    let mut m = Model::new().with_all(body);
    // Guns: domes on the upper and lower disc.
    let n = c.guns.min(8);
    for i in 0..n {
        let up = if i % 2 == 0 { 1.0 } else { -1.0 };
        let a = PI * (0.25 + 0.5 * ((i / 2) as f32 + 0.5) / n.div_ceil(2) as f32);
        let at = cast(&solids, vec3(a.cos() * r * 0.6, 0.0, zc - a.sin() * r * 0.6), Vec3::Y * up);
        m = m.with_all(turret(c, Gun::Dome, at, up, t * 0.22, 2));
    }
    let m = with_glows(m, glows);
    lights(m, vec3(-span, 0.0, zc), vec3(0.0, t * 0.6, tail))
}

// ---- Cathedral ----------------------------------------------------------------------

/// Gothic warships: tall, dark and pointed — a prow blade, spires, flying
/// buttresses and banks of gilded windows.
fn cathedral(c: &Ctx, g: &mut Gen) -> Model {
    let l = c.len;
    let role = c.role;
    let w = l * if c.small() { 0.24 } else { 0.22 } * c.knob(g, 4, 0.9, 1.1);
    let h = w * c.knob(g, 4, 1.15, 1.45);
    let prow = c.knob(g, 0, 0.18, 0.3);
    let stations = [(0.0, 0.08, 0.35), (prow, 0.7, 0.85), (0.45, 1.0, 1.0), (0.78, 1.0, 1.0), (0.9, 0.86, 0.9)];
    let secs: Vec<Sec> = stations.iter().map(|&(t, kw, kh)| sec(-l * 0.5 + t * l, w * kw, h * kh, h * (kh - 1.0) * 0.4)).collect();
    let rows = 2 + c.pick(3, 3) as u32 + c.tier as u32;
    let crewed = !c.small();
    let pitch = (l * 0.012).max(0.35);
    let mut body = chain(&secs, Profile::Arch, 0.0, c.pal.hull, |i, p| match i {
        0 => p.layer(Layer::paint(Vec3::Z).band(0.0, 0.2)),
        2 if crewed => p.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.2, 0.68).rows(rows).pitch(pitch).glow(2.6).seed(3.0)),
        1 | 3 if crewed => p.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.3, 0.6).rows(rows.saturating_sub(1).max(1)).pitch(pitch).glow(2.6).seed(i as f32)),
        _ => p,
    });
    let solids = Solid::of_parts(&body);
    let top = |z: f32| cast(&solids, vec3(0.0, 0.0, z), Vec3::Y);
    // The prow blade.
    let z0 = -l * 0.5;
    body.push(part(blade(vec3(0.0, -h * 0.35, z0 + l * 0.25), vec3(0.0, h * 0.25, z0 + l * 0.15), vec3(0.0, -h * 0.1, z0 - l * 0.08), vec3(0.0, -h * 0.05, z0 - l * 0.06), w * 0.08), c.pal.metal).sharp());
    // Gilt collars at the section joints.
    for &t in &[prow, 0.45] {
        let s = along(&secs, t / 0.9);
        let pts: Vec<Vec3> = outline(s.w * 1.04, s.h * 1.04, Profile::Arch).iter().flat_map(|q| [vec3(q.x, s.y + q.y, s.z - l * 0.008), vec3(q.x, s.y + q.y, s.z + l * 0.008)]).collect();
        body.push(part(Shape::from_points(pts), c.pal.metal).sharp());
    }
    // Spires: the tallest aft, like a nave and its tower.
    let spires = 1 + c.pick(1, 3) + (role == Role::Capital) as usize;
    let mut glows = vec![];
    for i in 0..spires {
        let at = top(-l * 0.5 + l * (0.82 - 0.2 * i as f32));
        let sh = h * if i == 0 { 0.9 } else { 0.55 } * if c.small() { 0.6 } else { 1.0 };
        let sw = w * 0.16;
        body.push(part(Shape::cylinder(6, sw * 0.5, sh).rot_x(FRAC_PI_2).at(at + Vec3::Y * sh * 0.45), c.pal.hull).sharp().layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.3, 0.85).rows(3).pitch(sw * 0.4).glow(2.6).seed(i as f32 + 9.0)));
        body.push(part(Shape::cone(6, sw * 0.62, sh * 0.6).rot_x(-FRAC_PI_2).at(at + Vec3::Y * (sh * 1.2)), c.pal.metal).sharp());
        glows.push(glow(Blink, at + Vec3::Y * sh * 1.52, c.pal.lamp_color, 0.9));
    }
    // Flying buttresses down the flanks.
    let n = 2 + c.pick(2, 3) + c.has(Motif::Armoured) as usize;
    let butt: Vec<Part> = (0..n)
        .map(|i| {
            let z = -l * 0.5 + l * (0.35 + 0.5 * (i as f32 + 0.5) / n as f32);
            let root = cast(&solids, vec3(0.0, h * 0.05, z), Vec3::X);
            let a = root + vec3(-w * 0.05, h * 0.25, -l * 0.04);
            let b = root + vec3(-w * 0.05, h * 0.25, l * 0.03);
            part(blade(a, b, root + vec3(w * 0.35, -h * 0.4, -l * 0.02), root + vec3(w * 0.35, -h * 0.4, l * 0.04), w * 0.04), c.pal.second).sharp()
        })
        .collect();
    // A crest of blades along the ridge.
    if c.has(Motif::Spined) || c.h[6] > 0.5 {
        for i in 0..5 {
            let at = top(-l * 0.5 + l * (0.2 + 0.08 * i as f32));
            body.push(part(blade(at - Vec3::Z * l * 0.02, at + Vec3::Z * l * 0.02, at + vec3(0.0, h * 0.25, l * 0.03), at + vec3(0.0, h * 0.2, l * 0.05), w * 0.03), c.pal.metal).sharp());
        }
    }
    // The engine bank: two rows of bells.
    let tail = *secs.last().unwrap();
    let rows_e = if c.small() { 1 } else { 2 };
    for j in 0..rows_e {
        let y = tail.y + (j as f32 - (rows_e as f32 - 1.0) * 0.5) * tail.h * 0.4;
        let (p, gl) = nozzle_row(c, vec3(0.0, y, tail.z), tail.w * 0.85, engine_count(c).min(5), tail.h * 0.18);
        body.extend(p);
        glows.extend(gl);
    }
    if c.small() {
        let at = top(-l * 0.5 + l * 0.3);
        body.push(part(Shape::gem(4, w * 0.16, l * 0.22, 0.6).scale(vec3(1.0, 0.5, 1.0)).at(at), Glass).sharp());
    }
    let mut m = Model::new().with_all(body).symmetric(butt);
    // Broadside batteries.
    let pairs = c.guns.div_ceil(2).max(1);
    for i in 0..pairs {
        let z = -l * 0.5 + l * (0.3 + 0.45 * i as f32 / pairs as f32);
        let at = cast(&solids, vec3(0.0, -h * 0.15, z), Vec3::X);
        m = m.symmetric([
            part(Shape::chamfered(w * 0.16, h * 0.14, l * 0.06, w * 0.03).at(at + Vec3::X * w * 0.05), c.pal.second),
            part(Shape::cylinder(6, w * 0.025, l * 0.1).at(at + vec3(w * 0.1, 0.0, -l * 0.07)), c.pal.metal).sharp(),
        ]);
    }
    let m = with_glows(m, glows);
    lights(m, vec3(-w * 0.55, 0.0, 0.0), vec3(0.0, tail.y + tail.h * 0.5, tail.z))
}

// ---- Deco ------------------------------------------------------------------------------

/// Streamliners: teardrop fuselages with chrome noses, a tall swept tail,
/// nacelles on short pylons, portholes and a double racing stripe.
fn deco(c: &Ctx, g: &mut Gen) -> Model {
    let l = c.len;
    let role = c.role;
    let plump = c.knob(g, 0, 0.17, 0.24) * if role == Role::Hauler { 1.25 } else { 1.0 } * if c.has(Motif::Sleek) { 0.85 } else { 1.0 };
    let r = l * plump * 0.5;
    let twin = c.form() == Form::Twin && !c.small();
    let fx = if twin { r * 1.6 } else { 0.0 };
    let xs: Vec<f32> = if twin { vec![fx, -fx] } else { vec![0.0] };
    let stations = [(0.0, 0.15), (0.08, 0.62), (0.2, 0.9), (0.42, 1.0), (0.68, 0.92), (0.88, 0.62), (1.0, 0.3)];
    let secs: Vec<Sec> = stations.iter().map(|&(t, k)| sec(-l * 0.5 + t * l * 0.92, r * 2.0 * k, r * 2.0 * k * 0.92, r * 0.1 * (t * PI).sin())).collect();
    let double = c.h[3] > 0.5;
    let crewed = c.crewed() || role == Role::Courier;
    let fuselage = |x: f32| {
        chain(&secs, Profile::Squircle(2.3), x, c.pal.hull, |i, p| {
            let p = p.soft();
            if crewed && i == 3 {
                p.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.55, 0.7).rows(1).pitch((r * 0.25).max(0.35)).glow(2.4).seed(x + 1.0))
            } else if i >= 1 {
                p.layer(Layer::paint(Vec3::Y).facing(Facing::Side).band(0.36, if double { 0.5 } else { 0.44 }).rows(1 + double as u32))
            } else {
                p
            }
        })
    };
    let mut body: Vec<Part> = xs.iter().flat_map(|&x| fuselage(x)).collect();
    let solids = Solid::of_parts(&body);
    let z0 = secs[0].z;
    // Chrome nose cone(s).
    for &x in &xs {
        body.push(part(Shape::sphere(24, r * 0.28).scale(vec3(1.0, 0.95, 1.6)).at_xyz(x, secs[1].y, z0 + l * 0.03), Chrome).smooth());
    }
    // The tail: a tall swept fin, or twin canted fins.
    let fin_h = r * c.knob(g, 1, 1.2, 2.2);
    let tail_t = secs[secs.len() - 2];
    let fin = |x: f32, lean: f32| {
        let a = cast(&solids, vec3(x, 0.0, tail_t.z - l * 0.2), Vec3::Y) - Vec3::Y * r * 0.1;
        let b = cast(&solids, vec3(x, 0.0, tail_t.z + l * 0.02), Vec3::Y) - Vec3::Y * r * 0.1;
        let up = vec3(lean, 1.0, 0.0).normalize() * fin_h;
        [
            part(blade(a, b, a + up + Vec3::Z * l * 0.16, b + up * 0.95 + Vec3::Z * l * 0.06, r * 0.07), c.pal.hull),
            part(blade(a + up * 0.82 + Vec3::Z * l * 0.13, b + up * 0.8 + Vec3::Z * l * 0.05, a + up * 1.02 + Vec3::Z * l * 0.165, b + up * 0.97 + Vec3::Z * l * 0.062, r * 0.05), c.pal.trim),
        ]
    };
    if c.h[7] < 0.5 || twin {
        for &x in &xs {
            body.extend(fin(x, 0.0));
        }
    } else {
        body.extend(fin(r * 0.35, 0.5));
        body.extend(fin(-r * 0.35, -0.5));
    }
    // Wings for the small and the elegant.
    let mut span = r + fx;
    if c.small() || c.has(Motif::Winged) || twin {
        let s = along(&secs, 0.55);
        let wspan = if twin { fx * 2.0 } else { r * c.knob(g, 6, 2.2, 3.2) };
        let wing = |k: f32| {
            let a = vec3(k * r * 0.3, s.y - r * 0.35, s.z - l * 0.12);
            let b = vec3(k * r * 0.3, s.y - r * 0.35, s.z + l * 0.1);
            let tip = vec3(k * wspan, s.y - r * 0.15, s.z + l * 0.08);
            let (lo, hi) = if k > 0.0 { (0.88, 1.0) } else { (0.0, 0.12) };
            part(blade(a, b, tip, tip + Vec3::Z * l * 0.06, r * 0.08), c.pal.hull).layer(Layer::paint(Vec3::X).band(lo, hi))
        };
        body.extend([wing(-1.0), wing(1.0)]);
        span = span.max(wspan);
    }
    // Nacelles on short pylons.
    let mut glows = vec![];
    if c.has(Motif::Podded) || c.form() == Form::Spindle || matches!(role, Role::Gunship | Role::Capital | Role::Hauler) {
        let nr = r * 0.38;
        let nl = l * 0.4;
        let s = along(&secs, 0.72);
        let x = fx + r * 1.35 + nr;
        let y = s.y - r * 0.3;
        let nac = vec![
            part(Shape::capsule(20, nr, nl).at_xyz(x, y, s.z), c.pal.hull).soft().layer(Layer::paint(Vec3::Z).band(0.0, 0.22)),
            part(Shape::sphere(16, nr * 0.55).scale(vec3(1.0, 1.0, 1.5)).at_xyz(x, y, s.z - nl * 0.48), Chrome).smooth(),
            part(blade(vec3(fx + r * 0.6, y + r * 0.15, s.z - nl * 0.2), vec3(fx + r * 0.6, y + r * 0.15, s.z + nl * 0.15), vec3(x, y, s.z - nl * 0.12), vec3(x, y, s.z + nl * 0.2), nr * 0.3), c.pal.hull),
        ];
        body.extend(nac.iter().cloned());
        body.extend(nac.into_iter().map(Part::mirror_x));
        for k in [-1.0, 1.0] {
            let (p, gl) = nozzle(c, vec3(k * x, y, s.z + nl * 0.45), nr * 0.75);
            body.extend(p);
            glows.push(gl);
        }
        span = span.max(x + nr);
    }
    // Main engine(s) in the tail cone.
    let tail = *secs.last().unwrap();
    for &x in &xs {
        let (p, gl) = nozzle(c, vec3(x, tail.y, tail.z - r * 0.15), r * 0.38);
        body.extend(p);
        glows.push(gl);
    }
    // A bubble cockpit.
    if !twin {
        let at = cast(&solids, vec3(0.0, 0.0, -l * 0.5 + l * 0.16), Vec3::Y);
        body.push(canopy(at - Vec3::Y * r * 0.12, r * 0.8, r * 0.55, l * 0.2, false));
    }
    // Freighters: a belly pod in the trim colour.
    if role == Role::Hauler {
        let s = along(&secs, 0.5);
        body.push(part(Shape::capsule(24, r * 0.85, l * 0.55).scale(vec3(1.2, 0.9, 1.0)).at_xyz(0.0, s.y - r * 1.25, s.z), c.pal.trim).soft().layer(Layer::paint(Vec3::Z).band(0.45, 0.55)));
    }
    if c.has(Motif::Ringed) {
        let s = along(&secs, 0.4);
        body.extend(hoop(20, r * 1.05, r * 1.18, l * 0.02, s.y, s.z, Chrome).into_iter().map(Part::soft));
    }
    let mut m = Model::new().with_all(body);
    for i in 0..c.guns.min(6) {
        let up = if i % 2 == 0 { 1.0 } else { -1.0 };
        let at = cast(&solids, vec3(fx, 0.0, -l * 0.5 + l * (0.3 + 0.12 * (i / 2) as f32)), Vec3::Y * up);
        m = m.with_all(turret(c, Gun::Dome, at, up, r * 0.22, 2));
    }
    let m = with_glows(m, glows);
    lights(m, vec3(-span, 0.0, 0.0), vec3(0.0, fin_h, tail_t.z + l * 0.1))
}

// ---- the model -----------------------------------------------------------------------------

/// How much a school bevels its edges, as a fraction of hull length.
fn bevel(school: School, round: f32) -> f32 {
    let k = match school {
        School::Wedge | School::Cathedral | School::Junker => 0.002,
        School::Frame => 0.004,
        School::Lancer | School::Saucer => 0.006,
        School::Seed | School::Deco => 0.01,
    };
    k * (0.6 + round * 2.0)
}

/// The model for a design. Pure and deterministic.
pub fn design(key: DesignKey) -> Model {
    let d = Design::of(key);
    let f = Faction::of(key.faction);
    let rng = Rng::new(mix64(key.seed as u64 ^ 0x5419_9e11 ^ (key.faction.0 as u64) << 40));
    let school = f.language.school;
    let len = 1.9 * d.hull.radius * f.language.slender.sqrt().min(1.08);
    let c = Ctx { d: d.clone(), role: key.role, tier: key.tier.min(2), h: f.language.habits, pal: palette(&f, &d), len, guns: d.hull.high as usize, rng };
    let mut g = c.gen(1);
    let m = match school {
        School::Wedge => wedge(&c, &mut g),
        School::Lancer => lancer(&c, &mut g),
        School::Frame => frame(&c, &mut g),
        School::Seed => seed(&c, &mut g),
        School::Junker => junker(&c, &mut g),
        School::Saucer => saucer(&c, &mut g),
        School::Cathedral => cathedral(&c, &mut g),
        School::Deco => deco(&c, &mut g),
    };
    m.rounded(len * bevel(school, f.language.round)).liveried(f.paint, f.trim)
}
