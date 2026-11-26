//! Procedural ships, in the spirit of Limit Theory.
//!
//! A design is a pure function `(class, faction, variant) -> Model`:
//!
//! * the **class** fixes the role and size (a hauler grows cargo racks, a
//!   miner a drill, a capital a bridge tower and turret batteries);
//! * the **faction** fixes the *design language* — a [`Style`] of
//!   proportions, cross-sections, rounding and habits (wings or nacelles,
//!   exposed scaffolding, spikes, asymmetry) plus its procedural livery;
//! * the **variant** seeds everything else.
//!
//! Generation is a pipeline of *features*, each `Ctx -> Model -> Model`,
//! folded over an empty model. Every feature draws from its own forked
//! generator, so adding or tweaking one never reshuffles the others.

use crate::fp::{lerp, smoothstep};
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use super::greeble::{greeble_all, Greebles, Kit};
use crate::gfx::model::{glow, part, Facing, GlowKind::*, Layer, Model, Part};
use crate::rng::{mix64, Gen, Rng};
use crate::sim::data::{FactionId, ShipClass};
use glam::{vec3, Vec3};
use std::f32::consts::{PI, TAU};

// ---- design languages ---------------------------------------------------------------

/// A faction's way of building ships. All knobs are tendencies in [0,1]
/// unless stated otherwise.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Polygon sides of hull cross-sections (4 = slab, 8 = rounded).
    pub sides: usize,
    /// Edge rounding as a fraction of hull width.
    pub round: f32,
    /// Length multiplier.
    pub slender: f32,
    /// Height / width.
    pub flat: f32,
    pub wings: f32,
    /// Wing sweep: aft travel per unit of span.
    pub sweep: f32,
    pub nacelles: f32,
    pub fins: f32,
    pub spikes: f32,
    pub greebles: f32,
    /// Exposed scaffolding and bolted-on modules.
    pub struts: f32,
    pub asym: f32,
    /// Hull segments that switch to the accent colour.
    pub banding: f32,
    pub hot_engines: bool,
}

pub fn style(f: FactionId) -> Style {
    let base = Style {
        sides: 6, round: 0.12, slender: 1.0, flat: 0.6, wings: 0.5, sweep: 0.5, nacelles: 0.3, fins: 0.4, spikes: 0.0, greebles: 0.5, struts: 0.1, asym: 0.0,
        banding: 0.3, hot_engines: true,
    };
    match f.0 {
        // Aurelian Combine: sleek, rounded, pod-engined. Ivory and teal.
        1 => Style { sides: 8, round: 0.3, slender: 1.15, flat: 0.5, wings: 0.25, sweep: 0.3, nacelles: 0.85, fins: 0.15, greebles: 0.2, banding: 0.5, hot_engines: false, ..base },
        // Free Prospectors: slab-sided, scaffolded, patched together.
        2 => Style { sides: 4, round: 0.06, slender: 0.85, flat: 0.8, wings: 0.15, nacelles: 0.4, fins: 0.2, greebles: 0.9, struts: 0.85, asym: 0.45, banding: 0.4, ..base },
        // Vesper Navy: tall angular wedges, dorsal towers, crisp lines.
        3 => Style { sides: 6, round: 0.08, slender: 1.25, flat: 0.75, wings: 0.45, sweep: 0.15, nacelles: 0.2, fins: 0.7, greebles: 0.6, banding: 0.25, hot_engines: false, ..base },
        // Red Drift: predatory, spiked, forward blades, mismatched plates.
        4 => Style { sides: 5, round: 0.05, slender: 1.1, flat: 0.45, wings: 0.8, sweep: -0.35, nacelles: 0.25, fins: 0.8, spikes: 0.9, greebles: 0.4, struts: 0.3, asym: 0.25, banding: 0.35, ..base },
        _ => base,
    }
}

// ---- roles -----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Courier,
    Fighter,
    Hauler,
    Miner,
    Gunship,
    Capital,
}

#[derive(Clone, Copy, Debug)]
struct Spec {
    role: Role,
    length: f32,
    width: f32,
    /// Hull sections from nose to tail.
    sections: usize,
    turrets: usize,
}

fn spec(class: ShipClass) -> Spec {
    let r = class.stats().radius;
    let (role, length, width, sections, turrets) = match class {
        ShipClass::Wren => (Role::Courier, 1.9, 0.62, 4, 0),
        ShipClass::Kestrel => (Role::Fighter, 1.85, 0.5, 4, 0),
        ShipClass::Lancer => (Role::Gunship, 1.9, 0.48, 4, 2),
        ShipClass::Mule => (Role::Hauler, 1.85, 0.42, 6, 0),
        ShipClass::Atlas => (Role::Hauler, 1.9, 0.38, 8, 0),
        ShipClass::Prospector => (Role::Miner, 1.8, 0.55, 5, 0),
        ShipClass::Warden => (Role::Gunship, 1.85, 0.42, 5, 2),
        ShipClass::Sovereign => (Role::Capital, 1.9, 0.36, 7, 6),
    };
    Spec { role, length: length * r, width: width * r, sections, turrets }
}

// ---- the spine ---------------------------------------------------------------------------

/// One cross-section of the main hull.
#[derive(Clone, Copy, Debug)]
struct Section {
    z: f32,
    w: f32,
    h: f32,
    y: f32,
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

fn ring(s: &Section, sides: usize) -> impl Iterator<Item = Vec3> + '_ {
    let k = 1.0 / (PI / sides as f32).cos();
    (0..sides).map(move |i| {
        let a = TAU * i as f32 / sides as f32 + PI / sides as f32;
        vec3(a.cos() * s.w * 0.5 * k, s.y + a.sin() * s.h * 0.5 * k, s.z)
    })
}

/// Everything a feature may consult.
struct Ctx {
    st: Style,
    sp: Spec,
    spine: Vec<Section>,
    paint: Mat,
    accent: Mat,
    lamp: Mat,
    rng: Rng,
}

impl Ctx {
    /// A generator private to one feature.
    fn gen(&self, feature: u64) -> Gen {
        Gen::seeded(self.rng.fork(feature).next_u64().0)
    }
    fn tail(&self) -> &Section {
        self.spine.last().unwrap()
    }
    /// The hull section at (interpolated) position `t` ∈ [0,1] nose→tail.
    fn at(&self, t: f32) -> Section {
        let n = self.spine.len() - 1;
        let x = t.clamp(0.0, 1.0) * n as f32;
        let i = (x.floor() as usize).min(n - 1);
        let (a, b, f) = (self.spine[i], self.spine[i + 1], x - i as f32);
        Section { z: lerp(a.z, b.z, f), w: lerp(a.w, b.w, f), h: lerp(a.h, b.h, f), y: lerp(a.y, b.y, f) }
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
}

fn spine(g: &mut Gen, st: &Style, sp: &Spec) -> Vec<Section> {
    let n = sp.sections;
    let len = sp.length * st.slender.sqrt();
    let nose_w = g.range(0.15, 0.5);
    let nose_len = g.range(0.2, 0.45);
    let tail_w = g.range(0.6, 1.0);
    let bulge = g.range(-0.1, 0.25);
    let hump = g.range(-0.05, 0.12);
    let flat = st.flat * g.range(0.85, 1.2) * if sp.role == Role::Hauler { 1.3 } else { 1.0 };
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let w = sp.width * lerp(nose_w, 1.0, smoothstep(0.0, nose_len, t)) * lerp(1.0, tail_w, smoothstep(0.6, 1.0, t)) * (1.0 + bulge * (t * PI).sin()) * g.range(0.92, 1.08);
            let h = w * flat * g.range(0.9, 1.1);
            Section { z: (t - 0.45) * len, w, h, y: hump * sp.width * (t * PI).sin() }
        })
        .collect()
}

// ---- features ----------------------------------------------------------------------------

type Feature = fn(&Ctx, Model) -> Model;

/// Lofted hull segments between consecutive sections, banded in livery.
fn hull(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(1);
    let band = g.int(1, c.spine.len() as i32 - 2) as usize;
    let alt: [Mat; 3] = [c.accent, DarkPlate, if c.st.struts > 0.5 { Rust } else { Plate }];
    let parts = c.spine.windows(2).enumerate().map(|(i, s)| {
        let mat = if i == band || (i > 0 && g.chance(c.st.banding * 0.4)) { *g.pick(&alt[..if c.st.struts > 0.5 { 3 } else { 2 }]) } else { c.paint };
        // A slight gap between segments reads as structural seams.
        let gap = (s[1].z - s[0].z) * 0.02;
        let a = Section { z: s[0].z + gap, ..s[0] };
        let b = Section { z: s[1].z - gap, ..s[1] };
        let p = part(Shape::from_points(ring(&a, c.st.sides).chain(ring(&b, c.st.sides))), mat);
        // Big hulls are crewed: rows of windows along the flanks. Elsewhere
        // a faction light strip runs down the side of the banded segment.
        let crewed = matches!(c.sp.role, Role::Capital | Role::Hauler) || (c.sp.role == Role::Gunship && c.sp.length > 20.0);
        let rows = if c.sp.role == Role::Capital { 3 } else { 1 };
        if crewed && i % 2 == 1 && i + 1 < c.spine.len() - 1 {
            p.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.3, 0.7).rows(rows).pitch((c.sp.width * 0.04).max(0.35)).glow(2.0).seed(i as f32 * 3.7 + c.sp.length))
        } else if i == band {
            p.layer(Layer::strip(c.lamp, Vec3::Y).facing(Facing::Side).band(0.46, 0.54).pitch((c.sp.length * 0.05).max(0.6)).glow(3.0))
        } else {
            p
        }
    });
    // Surface detail scaled to the hull: armour plates, blisters, conduits.
    let size = (c.sp.width * 0.07).max(0.12);
    let density = 100.0 * 0.1 * (0.6 + c.st.greebles) / (size * size);
    let kit = Greebles::new(size, density, c.rng.fork(11).next_u64().0).axis(Vec3::Z).facing(Facing::Side).band(0.04, 0.96).kit(Kit::Ship(c.paint));
    m.with_all(greeble_all(parts.collect(), kit))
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
            m.with(part(Shape::cuboid(w, h, l).taper(0.7).at_xyz(0.0, base + h * 0.5, s.z), c.paint))
                .with(part(Shape::cuboid(w * 1.15, h * 0.35, l * 0.5).taper(0.8).at_xyz(0.0, base + h * 1.1, s.z - l * 0.15), Windows))
                .with(part(Shape::cuboid(w * 0.9, h * 0.22, l * 0.25).at_xyz(0.0, base + h * 1.1, s.z - l * 0.45), Glass))
                .with(part(Shape::cylinder(6, 0.08 * w, h * 1.4).rot_x(-PI / 2.0).at_xyz(0.0, base + h * 1.8, s.z + l * 0.2), Chrome).sharp())
        }
        _ => {
            let t = g.range(0.15, 0.35);
            let s = c.at(t);
            let w = s.w * g.range(0.4, 0.6);
            let l = c.sp.length * g.range(0.18, 0.28);
            m.with(part(Shape::sphere(40, 1.0).scale(vec3(w * 0.5, s.h * 0.35, l * 0.5)).at_xyz(0.0, s.top() - s.h * 0.1, s.z), Glass).smooth())
        }
    }
}

/// A wing pair: a thin swept slab from the hull side out to the tip,
/// optionally carrying tip pods, guns or fins.
fn wings(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(3);
    let want = match c.sp.role {
        Role::Fighter => 0.35 + c.st.wings,
        Role::Courier | Role::Gunship => c.st.wings,
        Role::Miner => c.st.wings * 0.3,
        _ => c.st.wings * 0.15,
    };
    if !g.chance(want) {
        return m;
    }
    let s = c.at(g.range(0.45, 0.7));
    let span = c.sp.width * g.range(0.9, 1.8);
    let chord = c.sp.length * g.range(0.22, 0.4);
    let taper = g.range(0.25, 0.7);
    let sweep = (c.st.sweep + g.range(-0.2, 0.2)) * span;
    let dihedral = g.range(-0.25, 0.25) * span;
    let thick = (s.h * 0.18).max(0.15);
    let (x0, y0, z0) = (s.w * 0.35, s.y - s.h * g.range(0.0, 0.3), s.z - chord * 0.4);
    let tip = vec3(x0 + span, y0 + dihedral, z0 + sweep);
    let wing = Shape::from_points([
        vec3(x0, y0 - thick, z0),
        vec3(x0, y0 + thick, z0),
        vec3(x0, y0 - thick, z0 + chord),
        vec3(x0, y0 + thick, z0 + chord),
        tip + vec3(0.0, -thick * 0.4, 0.0),
        tip + vec3(0.0, thick * 0.4, 0.0),
        tip + vec3(0.0, -thick * 0.4, chord * taper),
        tip + vec3(0.0, thick * 0.4, chord * taper),
    ]);
    let mat = if g.chance(0.5) { c.accent } else { c.paint };
    let mut parts = vec![part(wing, mat)];
    let tip_c = tip + vec3(0.0, 0.0, chord * taper * 0.5);
    match g.int(0, 2) {
        0 => parts.push(part(Shape::cylinder(6, thick * 1.1, chord * taper * 1.6).at(tip_c - vec3(0.0, 0.0, chord * 0.3)), Chrome)),
        1 => parts.push(part(Shape::cuboid(thick * 0.8, span * 0.35, chord * taper).taper(0.5).at(tip_c + vec3(0.0, span * 0.15, 0.0)), c.paint)),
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
    let s = c.at(g.range(0.55, 0.8));
    let r = c.sp.width * g.range(0.14, 0.22);
    let len = c.sp.length * g.range(0.3, 0.5);
    let x = s.w * 0.5 + r * g.range(1.2, 2.2);
    let y = s.y + s.h * g.range(-0.3, 0.3);
    let z = s.z + len * 0.1;
    let sides = if c.st.sides >= 6 { 10 } else { 6 };
    let pod = part(Shape::frustum(sides, r * 0.7, r, len).at_xyz(x, y, z), c.paint).round(r * 0.4);
    let cap = part(Shape::cone(sides, r * 0.7, r * 1.2).at_xyz(x, y, z - len * 0.5 - r * 0.6), c.accent);
    let strut = part(Shape::cuboid(x - s.w * 0.3, r * 0.4, len * 0.35).at_xyz((x + s.w * 0.3) * 0.5, y, z), DarkPlate);
    let nozzle = part(Shape::frustum(sides, r * 0.85, r * 0.75, r * 0.6).at_xyz(x, y, z + len * 0.5 + r * 0.3), Chrome);
    let fire = part(Shape::cylinder(sides, r * 0.65, 0.1).at_xyz(x, y, z + len * 0.5 + r * 0.62), c.engine_mat());
    m.symmetric([pod, cap, strut, nozzle, fire]).glows_symmetric([glow(Engine, vec3(x, y, z + len * 0.5 + r * 0.9), c.engine_color(), r * 3.2)])
}

/// The main engine block and nozzles at the tail.
fn engines(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(5);
    let t = *c.tail();
    let n = match c.sp.role {
        Role::Capital => g.int(2, 4),
        Role::Hauler | Role::Gunship => g.int(1, 3),
        _ => g.int(1, 2),
    } as usize;
    let r = (t.w / (n as f32 * 2.0 + 0.5)).min(t.h * 0.42);
    let block_l = r * g.range(1.2, 2.0);
    let block = part(Shape::cuboid(t.w * 0.95, t.h * 0.85, block_l).taper(1.1).at_xyz(0.0, t.y, t.z + block_l * 0.4), DarkPlate);
    let rows: &[f32] = if t.h > 4.5 * r { &[-1.0, 1.0] } else { &[0.0] };
    let spots: Vec<Vec3> = rows
        .iter()
        .flat_map(|&row| (0..n).map(move |i| vec3((i as f32 - (n as f32 - 1.0) * 0.5) * r * 2.2, t.y + row * r * 1.1, t.z + block_l * 0.9)))
        .collect();
    let parts = spots.iter().flat_map(|p| {
        [
            part(Shape::frustum(10, r * 0.9, r, r * 1.2).at(*p + vec3(0.0, 0.0, r * 0.3)), Chrome).round(r * 0.15),
            part(Shape::cylinder(10, r * 0.82, 0.1).at(*p + vec3(0.0, 0.0, r * 0.92)), c.engine_mat()),
        ]
    });
    spots
        .iter()
        .fold(m.with(block).with_all(parts.collect::<Vec<_>>()), |m, p| m.glow(glow(Engine, *p + vec3(0.0, 0.0, r * 1.3), c.engine_color(), r * 3.5)))
}

/// Vertical and ventral fins; Drift ships grow forward-raked spikes.
fn fins(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(6);
    let mut m = m;
    if g.chance(c.st.fins) {
        let s = c.at(g.range(0.7, 0.9));
        let hgt = s.h * g.range(0.7, 1.4);
        let l = c.sp.length * g.range(0.12, 0.25);
        let rake = g.range(0.2, 0.8);
        let fin = Shape::cuboid(s.w * 0.08 + 0.1, hgt, l).taper(0.3).shear(glam::vec2(0.0, -rake)).at_xyz(0.0, s.top() + hgt * 0.4, s.z);
        let twin = g.chance(0.5);
        let fin = part(fin, if g.chance(0.5) { c.accent } else { c.paint });
        m = if twin { m.symmetric([fin.map_shape(|sh| sh.rot_z(-0.35).at_xyz(s.w * 0.3, 0.0, 0.0))]) } else { m.with(fin) };
        m = m.glow(glow(Blink, vec3(0.0, s.top() + hgt * 0.9, s.z + l * 0.3), vec3(1.0, 0.95, 0.8), 0.7));
    }
    if g.chance(c.st.spikes) {
        let k = g.int(1, 3);
        let spikes: Vec<Part> = (0..k)
            .map(|i| {
                let s = c.at(0.2 + 0.2 * i as f32 + g.range(0.0, 0.1));
                let l = c.sp.length * g.range(0.15, 0.3);
                part(Shape::cone(4, s.h * 0.15 + 0.1, l).rot_y(g.range(0.2, 0.6)).at_xyz(s.w * 0.45, s.y + s.h * g.range(-0.3, 0.3), s.z), c.accent).sharp()
            })
            .collect();
        m = m.symmetric(spikes);
    }
    m
}

/// Small detail boxes, vents and sensor pods over the hull.
fn greebles(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(7);
    let n = (c.st.greebles * (4.0 + c.sp.length * 0.5)) as usize;
    let mats = [DarkPlate, Plate, Grille, Chrome, c.accent];
    let parts: Vec<Part> = (0..n)
        .flat_map(|_| {
            let s = c.at(g.range(0.15, 0.9));
            let size = s.w * g.range(0.08, 0.2);
            let (x, y) = if g.chance(0.6) { (g.range(0.0, s.w * 0.3), s.top()) } else { (s.w * 0.5, s.y + g.range(-0.3, 0.3) * s.h) };
            let shape = Shape::cuboid(size * g.range(0.6, 1.4), size * g.range(0.4, 0.9), size * g.range(1.0, 3.0)).at_xyz(x, y, s.z + g.range(-1.0, 1.0) * size);
            let p = part(shape, *g.pick(&mats));
            if x.abs() < 0.2 { vec![p] } else { c.pair(&mut g, p) }
        })
        .collect();
    m.with_all(parts)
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
    let mut parts = vec![rail(a.y + tank_r), rail(a.y - tank_r)];
    parts.extend(tanks);
    parts.extend(braces);
    let both = !g.chance(c.st.asym);
    if both { m.symmetric(parts) } else { m.with_all(parts) }
}

/// Role equipment: cargo racks, drills, turrets, sponsons.
fn equipment(c: &Ctx, m: Model) -> Model {
    let mut g = c.gen(9);
    match c.sp.role {
        Role::Hauler => {
            let (a, b) = (c.at(0.25), c.at(0.75));
            let n = g.int(3, 5);
            let cw = c.max_w() * g.range(0.3, 0.45);
            let ch = c.at(0.5).h * g.range(0.55, 0.8);
            let cl = (b.z - a.z) / n as f32 * 0.9;
            let x = c.at(0.5).w * 0.5 + cw * 0.5 + 0.1;
            let pal = [c.accent, Hazard, Rust, Plate, c.paint, Solar];
            let boxes: Vec<Part> = (0..n)
                .flat_map(|i| {
                    let z = a.z + (i as f32 + 0.5) * (b.z - a.z) / n as f32;
                    let y = c.at(0.5).y;
                    let l = *g.pick(&pal[..5]);
                    let r = *g.pick(&pal[..5]);
                    let stacked = g.chance(0.4);
                    let mut v = vec![part(Shape::cuboid(cw, ch, cl).at_xyz(-x, y, z), l), part(Shape::cuboid(cw, ch, cl).at_xyz(x, y, z), r)];
                    if stacked {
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
            m.with(part(Shape::frustum(8, r * 0.9, r * 1.2, l * 0.4).at_xyz(0.0, s.y, s.z - l * 0.1), DarkPlate))
                .with(part(Shape::cone(8, r * 0.8, l).at_xyz(0.0, s.y, s.z - l * 0.75), Chrome).sharp())
                .symmetric([
                    part(Shape::cuboid(c.max_w() * 0.35, c.at(0.5).h * 0.8, c.sp.length * 0.3).at_xyz(c.at(0.55).w * 0.5 + c.max_w() * 0.15, c.at(0.55).y, c.at(0.55).z), Hazard),
                    part(Shape::cuboid(r * 0.5, r * 0.5, l * 0.9).at_xyz(c.at(0.2).w * 0.5, s.y + r, s.z), c.accent),
                ])
                .glow(glow(Steady, vec3(0.0, s.y, s.z - l * 1.25), vec3(1.0, 0.8, 0.4), 1.2))
        }
        Role::Gunship | Role::Capital => {
            let pairs = c.sp.turrets.div_ceil(2).max(1);
            let r = c.at(0.5).w * if c.sp.role == Role::Capital { 0.12 } else { 0.16 };
            let ts: Vec<Part> = (0..pairs)
                .flat_map(|i| {
                    let s = c.at(0.12 + 0.5 * i as f32 / pairs as f32);
                    let top = i % 2 == 0 || c.sp.role == Role::Gunship;
                    let (y, sgn) = if top { (s.top(), 1.0) } else { (s.bottom(), -1.0) };
                    let x = s.w * 0.28;
                    [
                        part(Shape::sphere(20, r).scale(vec3(1.0, 0.55, 1.0)).at_xyz(x, y + sgn * r * 0.2, s.z), DarkPlate).smooth(),
                        part(Shape::cylinder(6, r * 0.18, r * 2.6).at_xyz(x, y + sgn * r * 0.45, s.z - r * 1.4), Chrome).sharp(),
                    ]
                })
                .collect();
            let m = m.symmetric(ts);
            if c.sp.role == Role::Capital {
                let s = c.at(0.5);
                let sw = s.w * g.range(0.25, 0.4);
                m.symmetric([
                    part(Shape::cuboid(sw, s.h * 0.6, c.sp.length * 0.45).taper(0.7).at_xyz(s.w * 0.5 + sw * 0.4, s.y - s.h * 0.1, s.z), c.accent),
                    part(Shape::cuboid(sw * 0.3, s.h * 0.4, c.sp.length * 0.3).at_xyz(s.w * 0.5 + sw * 0.95, s.y - s.h * 0.1, s.z), Windows),
                ])
                .with(part(Shape::cuboid(s.w * 0.5, s.h * 0.3, c.sp.length * 0.2).at_xyz(0.0, s.bottom(), c.at(0.35).z), Grille))
            } else {
                m
            }
        }
        _ => m,
    }
}

/// Navigation lights at the widest point.
fn lights(c: &Ctx, m: Model) -> Model {
    let s = c.spine.iter().max_by(|a, b| a.w.total_cmp(&b.w)).unwrap();
    m.glow(glow(Blink, vec3(-s.w * 0.55, s.y, s.z), vec3(1.0, 0.2, 0.2), 0.8)).glow(glow(Blink, vec3(s.w * 0.55, s.y, s.z), vec3(0.2, 1.0, 0.4), 0.8))
}

const FEATURES: [Feature; 10] = [hull, bridge, wings, nacelles, engines, fins, struts, greebles, equipment, lights];

pub use crate::sim::data::HULL_VARIANTS as VARIANTS;

/// The ship design for `(class, faction, variant)`. Pure and deterministic.
pub fn design(class: ShipClass, faction: FactionId, variant: u8) -> Model {
    let st = style(faction);
    let sp = spec(class);
    let seed = mix64((class as u64) << 16 | (faction.0 as u64) << 8 | variant as u64);
    let rng = Rng::new(seed);
    let spine = spine(&mut Gen::seeded(rng.fork(0).next_u64().0), &st, &sp);
    let ctx = Ctx { st, sp, spine, paint: Paint(faction.0), accent: Accent(faction.0), lamp: super::structures::lamp(faction.0), rng };
    // Modest bevels: heavy rounding with smooth shading reads as moulded plastic.
    let round = ctx.st.round * ctx.sp.width * 0.55;
    FEATURES.iter().fold(Model::new(), |m, f| f(&ctx, m)).rounded(round)
}
