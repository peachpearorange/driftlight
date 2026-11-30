//! Procedural ships, in the spirit of Limit Theory: one small growth rule,
//! no ship types.
//!
//! A design carries a **genome** of eighteen numbers in [0,1]
//! (`sim::design::Genome`): proportions, taper, how faceted and how square
//! its cross-sections are, how many things grow off a body and how big, how
//! far they stand off, whether they are pods or blades, how they sweep, the
//! symmetry, the detail. Every hull grows from those numbers by one rule:
//!
//! 1. **Body.** Loft a body along its axis through six sections whose widths
//!    follow the nose, bulge and tail genes; each section is a superellipse
//!    with the genome's facet count and squareness, narrower at the crown
//!    and keel, knife-edged at the prow and boxier aft unless the hull is
//!    round. Long spines arch, the sections tilted square to the curve. Big
//!    bodies are a dark chassis under a few long armour shells that shingle
//!    or part over trenches; the detail gene opens a truss bay.
//! 2. **Grow.** Pick sites on the body's surface (rays cast against the hull
//!    just built, so nothing floats). At each, attach a child — a smaller
//!    *pod* running alongside, or a *blade* reaching out and sweeping back —
//!    on struts if the spread gene says so, mirrored (or repeated radially)
//!    by the symmetry gene.
//! 3. **Recurse** on each child, smaller each level, while depth and budget
//!    last.
//! 4. **Dress** by function, not by type: aft-facing bodies get engines,
//!    the top of the core gets a cockpit or a bridge, weapons go on the
//!    dorsal and ventral lines, big bodies get windows, seams and two
//!    scales of surface detail.
//!
//! Needles, wedges, saucers, catamarans, trussed haulers and radial blooms
//! all fall out of the numbers. A faction's designs are small mutations of
//! one genome, so its fleet looks related; different factions look unlike.
//! The guidance toward good-looking results lives in the rule's constraints:
//! a clear size hierarchy (each level markedly smaller), strict symmetry,
//! children parallel or perpendicular to their parents, a 60/30/10 palette
//! (faction paint on bodies, one structural material on struts and
//! machinery, trim spent on nose bands, stripes and blade tips), and layered
//! detail that only resolves up close. Stations grow by the same rule,
//! upright and radial.

// DECISION genome-not-types [deliberate]: There are no ship types or hand-made hulls. Every hull grows from an 18-number genome by one rule (body, grow, recurse, dress), and stations grow by the same rule.
//   why: endless variety from one system; needles, saucers, catamarans and blooms all fall out of the numbers.
//   alt: hand-authored hull classes with procedural variation on top.
// DECISION beauty-by-constraint [deliberate]: Good looks come from the rule's constraints rather than from filtering results: a clear size hierarchy, strict symmetry, children parallel or perpendicular to their parents, a 60/30/10 palette, and detail that only resolves up close.
//   alt: generate freely and reject or score ugly hulls.
use super::greeble::{greeble_all, Greebles, Kit};
use crate::fp::{lerp, smoothstep};
use crate::geom::{convex_hull, Shape};
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, Facing, Glow, GlowKind::*, Layer, LayerKind, Model, Part, WindowStyle, WindowTint, Wrap};
use crate::rng::{Gen, Rng};
use crate::sim::design::*;
use crate::sim::faction::{Ethos, Faction};
use glam::{vec2, vec3, Quat, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

crate::tweaks! {
    pub struct Tweaks {}
}

// ---- palette -------------------------------------------------------------------------

// DECISION palette-60-30-10 [deliberate]: A hull uses faction paint on the big masses, one structural material on struts and machinery, and trim only on small accents (nose bands, stripes, blade tips), plus metal fittings.
//   why: restraint reads as designed; more materials read as noise.
/// The few materials a hull may use.
#[derive(Clone, Copy, Debug)]
pub(super) struct Palette {
    /// The faction's paint: the big masses.
    pub hull: Mat,
    /// Structure: struts, recesses, engine blocks, machinery.
    pub second: Mat,
    /// The trim colour, for small accents only.
    pub trim: Mat,
    /// Nozzles, barrels, fittings.
    pub metal: Mat,
    pub lamp_color: Vec3,
    pub engine: Mat,
    pub engine_color: Vec3,
}

/// A faction's materials, read off its genome like everything else.
pub(super) fn palette(f: &Faction, bare: bool) -> Palette {
    let g = f.language.genome;
    let x = |i| g.get(i);
    // DECISION materials-from-genome [inferred]: A faction's structural material (brushed, titanium, gunmetal, dark plate, hull or rust) is picked from its asymmetry, squareness and roundness genes, and its metal (chrome, brushed, gunmetal, brass) from its metal taste and facet count.
    //   why: the materials should feel like part of the same design language as the shapes.
    // DECISION engine-glow-hot-cold [default]: Engines glow one of two colours, hot orange or cold cyan, set per faction.
    //   alt: a continuous range of engine colours.
    let structure = [Brushed, Titanium, Gunmetal, DarkPlate, Hull, Rust];
    let k = (x(ASYM) * 0.45 + x(SQUARE) * 0.35 + (1.0 - x(ROUND)) * 0.2).clamp(0.0, 0.999);
    let metals = [Chrome, Brushed, Gunmetal, Brass];
    let m = ((f.language.metal * 0.5 + (1.0 - x(FACETS)) * 0.5) * 3.999) as usize;
    let hot = f.language.hot_engines;
    Palette {
        // DECISION bare-metal-hulls [inferred]: Designs with the Chrome motif (from factions with some taste for metal) go unpainted: brushed metal on round hulls, titanium on the rest.
        hull: if bare { if x(ROUND) > 0.5 { Brushed } else { Titanium } } else { Livery(f.pattern) },
        second: structure[(k * structure.len() as f32) as usize],
        trim: Trim(f.pattern),
        metal: metals[m],
        lamp_color: f.lamp,
        engine: if hot { EngineHot } else { EngineCold },
        engine_color: if hot { vec3(1.0, 0.62, 0.28) } else { vec3(0.4, 0.82, 1.0) },
    }
}

// ---- geometry helpers ----------------------------------------------------------------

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
    /// The far end of the stretch of the ray `o + t dir` (t >= 0) inside
    /// the solid, if it passes through at all.
    fn exit(&self, o: Vec3, dir: Vec3) -> Option<f32> {
        if self.0.is_empty() {
            return None;
        }
        let (mut t0, mut t1) = (0.0f32, f32::MAX);
        for (n, d) in &self.0 {
            let den = n.dot(dir);
            let num = d - n.dot(o);
            if den.abs() < 1e-6 {
                if num < -1e-4 {
                    return None;
                }
            } else if den > 0.0 {
                t1 = t1.min(num / den);
            } else {
                t0 = t0.max(num / den);
            }
        }
        (t0 <= t1 && t1 < f32::MAX).then_some(t1)
    }
}

/// The outer skin along a ray from `o`: the farthest exit among the solids
/// the ray passes through, or `o` itself.
fn cast(solids: &[Solid], o: Vec3, dir: Vec3) -> Vec3 {
    o + dir * solids.iter().filter_map(|s| s.exit(o, dir)).fold(0.0, f32::max)
}

/// Keep the part of a convex outline on the far side of the line
/// `p . axis = d` (Sutherland-Hodgman against one edge).
fn clip(poly: &[Vec2], axis: Vec2, d: f32) -> Vec<Vec2> {
    let mut out = vec![];
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (da, db) = (a.dot(axis) - d, b.dot(axis) - d);
        if da >= 0.0 {
            out.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            out.push(a + (b - a) * (da / (da - db)));
        }
    }
    out
}

/// A chined airfoil fin: sharp leading edge `a`→`ta`, thick spar at 35% chord,
/// crisp tapered trailing edge `b`→`tb`, `t` thick at the root spar.
pub(super) fn blade(a: Vec3, b: Vec3, ta: Vec3, tb: Vec3, t: f32) -> Shape {
    let n = (b - a).cross(ta - a).normalize_or_zero();
    let n = if n == Vec3::ZERO { Vec3::X } else { n };
    let rm = a.lerp(b, 0.35);
    let tm = ta.lerp(tb, 0.35);
    let rt = t;
    let tt = t * 0.38;
    Shape::from_points([
        a + n * (rt * 0.22),
        a - n * (rt * 0.22),
        rm + n * rt,
        rm - n * rt,
        b + n * (rt * 0.3),
        b - n * (rt * 0.3),
        ta + n * (tt * 0.22),
        ta - n * (tt * 0.22),
        tm + n * tt,
        tm - n * tt,
        tb + n * (tt * 0.3),
        tb - n * (tt * 0.3),
    ])
}

/// A square-section beam between two points.
pub(super) fn beam(a: Vec3, b: Vec3, r: f32) -> Shape {
    let d = (b - a).normalize_or_zero();
    let u = d.any_orthonormal_vector() * r;
    let v = d.cross(u);
    Shape::from_points([a, b].into_iter().flat_map(|p| [p + u + v, p + u - v, p - u + v, p - u - v]))
}

/// The cross-section the genome draws at `t` along a body (0 = bow): a
/// superellipse sampled at `n` points. Squareness runs from diamond through
/// ellipse to box; few points facet it. Top and bottom differ, as on a real
/// hull: the crown narrows into a deck (more on rounder sections), the belly
/// into a keel (more on flatter ones). Unless the hull is round, the section
/// changes along it: a knife-edged prow opening into a boxier stern.
// DECISION section-shape [deliberate]: Cross-sections are superellipses: from diamond through ellipse to box by the squareness gene, with 4 to 16 facets. The crown narrows into a deck and the belly into a keel, and unless the hull is round the section runs from a knife-edged prow to a boxier stern.
//   why: top and bottom that differ, and a section that changes along the hull, read as a real vessel rather than an extrusion.
fn section_outline(gn: &Genome, w: f32, h: f32, t: f32) -> Vec<Vec2> {
    let n = 4 + 2 * (gn.get(FACETS) * 6.0).round() as usize;
    let e0 = lerp(1.1, 7.0, gn.get(SQUARE).powf(1.4));
    let ms = (1.0 - gn.get(ROUND)) * 0.85;
    let bow = 1.0 - smoothstep(0.0, 0.5, t);
    let stern = smoothstep(0.5, 1.0, t);
    let e = (e0 * (1.0 - 0.55 * ms * bow) + (5.0 - e0).max(0.0) * 0.5 * ms * stern).max(1.05);
    let crown = lerp(0.55, 0.95, gn.get(SQUARE)) * (1.0 - 0.25 * ms * bow);
    let keel = lerp(0.45, 1.0, gn.get(FLAT)) * (1.0 - 0.35 * ms * bow);
    // Faceted hulls sit on a flat rather than a point.
    let phase = PI / n as f32;
    let chine = (1.0 - gn.get(ROUND)) * (1.0 - gn.get(SQUARE) * 0.4) * 0.14;
    (0..n)
        .map(|i| {
            let a = TAU * i as f32 / n as f32 + phase;
            let (c, s) = (a.cos(), a.sin());
            let k = 2.0 / e;
            let y = s.signum() * s.abs().powf(k);
            let x = c.signum() * c.abs().powf(k);
            let narrow = lerp(1.0, if y > 0.0 { crown } else { keel }, y.abs());
            // Subtle bevelled hull chine along the shoulders of angular craft.
            let shoulder = 1.0 + chine * (1.0 - (y.abs() - 0.35).abs() * 2.5).max(0.0);
            vec2(w * 0.5 * x * narrow * shoulder, h * 0.5 * y)
        })
        .collect()
}

// ---- nodes ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A lofted body along `f`.
    Body,
    /// A blade reaching out along `f`, its chord running aft.
    Blade,
}

/// A piece of hull in its own frame: forward `f`, up `u`.
#[derive(Clone, Copy, Debug)]
struct Node {
    o: Vec3,
    f: Vec3,
    u: Vec3,
    len: f32,
    wid: f32,
    hgt: f32,
    kind: Kind,
    depth: u8,
}

impl Node {
    fn right(&self) -> Vec3 {
        self.f.cross(self.u)
    }
    /// Local (x right, y up, z aft) → model space.
    fn at(&self, p: Vec3) -> Vec3 {
        self.o + self.right() * p.x + self.u * p.y - self.f * p.z
    }
    fn mirror(self) -> Node {
        let m = |v: Vec3| v * vec3(-1.0, 1.0, 1.0);
        Node { o: m(self.o), f: m(self.f), u: m(self.u), ..self }
    }
    fn rotate(self, q: Quat, pivot: Vec3) -> Node {
        Node { o: pivot + q * (self.o - pivot), f: q * self.f, u: q * self.u, ..self }
    }
}

// DECISION taper-and-neck [deliberate]: Width along a body follows the nose, bulge and tail genes, and long hulls pinch in at a neck between the prow and a broad stern, more so the further the bulge sits from the middle.
/// Width factor along a body, nose (t = 0) to tail (t = 1). Long hulls
/// pinch in at a neck between a prow and a broad stern, more the further
/// the bulge gene sits from the middle.
fn taper(gn: &Genome, t: f32) -> f32 {
    let nose = lerp(0.06, 0.82, gn.get(NOSE).powf(1.3));
    let tail = lerp(0.48, 0.96, gn.get(TAIL));
    let bulge = lerp(0.32, 0.68, gn.get(BULGE));
    // Smooth/rounded hulls use a strictly convex aerodynamic profile so the
    // entire fuselage lofts as one continuous, seamless curved body.
    if gn.get(ROUND) > 0.48 {
        if t < bulge {
            lerp(nose, 1.0, (t / bulge).clamp(0.0, 1.0).powf(0.55))
        } else {
            let u = ((t - bulge) / (1.0 - bulge).max(1e-4)).clamp(0.0, 1.0);
            lerp(1.0, tail, u.powf(1.55))
        }
    } else {
        let k = if t < bulge {
            lerp(nose, 1.0, smoothstep(0.0, 1.0, (t / bulge).sqrt()))
        } else {
            lerp(1.0, tail, smoothstep(0.0, 1.0, (t - bulge) / (1.0 - bulge)))
        };
        let amp = smoothstep(0.45, 0.88, gn.get(ELONG)) * (gn.get(BULGE) - 0.5).abs() * 0.9;
        let at = lerp(0.62, 0.32, gn.get(BULGE));
        k * (1.0 - amp * (-((t - at) / 0.13).powi(2)).exp())
    }
}

/// Where the lofted sections of a body sit.
const STATIONS: [f32; 7] = [0.0, 0.08, 0.24, 0.44, 0.64, 0.84, 1.0];
const STATIONS_SMOOTH: [f32; 9] = [0.0, 0.05, 0.14, 0.27, 0.44, 0.62, 0.78, 0.90, 1.0];

// DECISION profile-offset [deliberate]: Height swells a little ahead of or behind width along the body.
//   why: so the side profile and the plan view don't simply scale together.
/// A body's section at `t`: (local z, width, height).
/// Height swells a little ahead of or behind width, so the profile and
/// the plan view don't simply scale together.
fn body_section(n: &Node, gn: &Genome, t: f32) -> (f32, f32, f32) {
    let k = taper(gn, t);
    let shift = (gn.get(FLAT) - 0.5) * 0.24 * (1.0 - 0.6 * gn.get(ROUND));
    let kh = taper(gn, (t + shift).clamp(0.0, 1.0));
    (-n.len * 0.5 + t * n.len, n.wid * k, n.hgt * kh.powf(0.8))
}

// DECISION sheer-and-rake [deliberate]: A ship's core has a sheer line: blunt bows ride up like a ship's, fine ones droop like a beak, and long hulls arch or sag along their length. The bow is raked forward or back by the sweep gene. Pods, stations and radial hulls stay straight.
/// The sheer of a ship's core: how far its centreline rises or droops at
/// `t`. Blunt bows ride up like a ship's; fine ones droop like a beak. Long
/// hulls also arch along their whole length, humped or swaybacked.
fn sheer(c: &Ctx, n: &Node, t: f32) -> f32 {
    if n.depth > 0 || c.station || c.x(SYM) > 0.62 {
        return 0.0;
    }
    let s = lerp(-0.3, 0.26, c.x(NOSE)) * (1.0 - 0.6 * c.x(ROUND));
    let arch = smoothstep(0.45, 0.9, c.x(ELONG)) * lerp(-1.0, 1.0, c.x(BULGE)) * n.len * 0.06 * (1.0 - 0.5 * c.x(ROUND));
    n.hgt * s * ((1.0 - t).powi(2) - 0.2) + arch * (4.0 * t * (1.0 - t) - 0.5)
}

/// The spine's slope at `t` (rise per unit run aft).
fn sheer_slope(c: &Ctx, n: &Node, t: f32) -> f32 {
    let (a, b) = ((t - 0.02).max(0.0), (t + 0.02).min(1.0));
    ((sheer(c, n, b) - sheer(c, n, a)) / (n.len * (b - a)).max(1e-4)).clamp(-0.5, 0.5)
}

/// A point of a body's section outline at `t`, in model space: carried by
/// the sheer, square to the curving spine, and raked at the bow (the top
/// runs forward or back).
fn on_body(c: &Ctx, n: &Node, t: f32, p: Vec2, z: f32) -> Vec3 {
    let rake = if t == 0.0 && n.depth == 0 && !c.station { lerp(-0.4, 0.5, c.x(SWEEP)) * (1.0 - 0.65 * c.x(ROUND)) } else { 0.0 };
    let room = n.len * (STATIONS[1] - STATIONS[0]) * 0.7;
    let tilt = -p.y * sheer_slope(c, n, t);
    n.at(vec3(p.x, p.y + sheer(c, n, t), z + tilt + (p.y * rake).clamp(-room, room)))
}

// ---- the context ---------------------------------------------------------------------

struct Ctx {
    gn: Genome,
    pal: Palette,
    ethos: Ethos,
    role: Role,
    /// The core's length: the whole hull's scale.
    scale: f32,
    crewed: bool,
    guns: usize,
    rng: Rng,
    /// Stations grow upward and radially.
    station: bool,
}

impl Ctx {
    fn x(&self, i: usize) -> f32 {
        self.gn.get(i)
    }
    fn small(&self) -> bool {
        matches!(self.role, Role::Fighter | Role::Courier) && !self.station
    }
    fn window_pitch(&self) -> f32 {
        if self.station { 0.9 } else { (self.scale * 0.011).clamp(0.14, 0.36) }
    }
    fn window_tint(&self) -> WindowTint {
        if self.station {
            WindowTint::Mixed
        } else {
            match self.ethos {
                Ethos::Pirate | Ethos::Industrial => WindowTint::Amber,
                Ethos::Mercantile => WindowTint::WarmWhite,
                Ethos::Military => if self.pal.engine == EngineHot { WindowTint::Amber } else { WindowTint::Cyan },
                Ethos::Collective => WindowTint::Cyan,
            }
        }
    }
    fn hull_window_style(&self) -> WindowStyle {
        if self.station {
            WindowStyle::Porthole
        } else {
            match self.ethos {
                Ethos::Pirate | Ethos::Industrial => WindowStyle::Slit,
                Ethos::Mercantile | Ethos::Collective if self.x(ROUND) > 0.45 => WindowStyle::Tall,
                _ => WindowStyle::Porthole,
            }
        }
    }
    fn bridge_window_style(&self) -> WindowStyle {
        match self.ethos {
            Ethos::Pirate | Ethos::Industrial => WindowStyle::Slit,
            _ => WindowStyle::Panoramic,
        }
    }
}

/// What growth produces: parts, lights and the nodes themselves (copied
/// under symmetry along with everything else).
#[derive(Default, Clone)]
struct Piece {
    parts: Vec<Part>,
    glows: Vec<Glow>,
    nodes: Vec<Node>,
}

impl Piece {
    fn add(&mut self, p: Piece) {
        self.parts.extend(p.parts);
        self.glows.extend(p.glows);
        self.nodes.extend(p.nodes);
    }
    fn mirror(&self) -> Piece {
        Piece {
            parts: self.parts.iter().cloned().map(Part::mirror_x).collect(),
            glows: self.glows.iter().map(|g| Glow { pos: g.pos * vec3(-1.0, 1.0, 1.0), ..*g }).collect(),
            nodes: self.nodes.iter().map(|n| n.mirror()).collect(),
        }
    }
    fn rotate(&self, q: Quat, pivot: Vec3) -> Piece {
        let rp = |p: Vec3| pivot + q * (p - pivot);
        Piece {
            parts: self.parts.iter().cloned().map(|p| rotate_part(p, q, pivot)).collect(),
            glows: self.glows.iter().map(|g| Glow { pos: rp(g.pos), ..*g }).collect(),
            nodes: self.nodes.iter().map(|n| n.rotate(q, pivot)).collect(),
        }
    }
}

fn rotate_part(p: Part, q: Quat, pivot: Vec3) -> Part {
    let layer = p.layer.map(|l| Layer {
        axis: q * l.axis,
        facing: match l.facing {
            Facing::Toward(d) => Facing::Toward(q * d),
            f => f,
        },
        wrap: match l.wrap {
            Wrap::Around(o) => Wrap::Around(pivot + q * (o - pivot)),
            w => w,
        },
        ..l
    });
    Part { layer, ..p.map_shape(|s| s.map(|v| pivot + q * (v - pivot))) }
}

// ---- growing -------------------------------------------------------------------------

// DECISION armour-shells [deliberate]: Big bodies are a dark chassis under a few long armour shells, each running unbroken over several sections and meeting at the neck (and once more on detailed hulls). Square genomes shingle the shells, each skirt flaring over the next; others part them over a trench where the chassis shows, braced by ribs. Shells split at the waist, and down the spine on wide hulls.
//   why: a few long plates read as big and armoured; a slice per section reads as a model kit.
// DECISION plated-bodies [default]: Plating applies to the core and to bodies over 35% of the core's length, or over 20% on detailed genomes. Smaller bodies are a single skin.
// DECISION truss-bay [deliberate]: On detailed, somewhat asymmetric genomes, one aft segment of the core opens into a truss bay: four X-braced longerons round one or two long tanks.
// DECISION forked-bow [deliberate]: A wide, spread core may fork at the bow into two prongs (three on very spread genomes), deep enough on very spread ones to leave daylight through the slot.
// DECISION keel-fin [deliberate]: Deep cores grow a stepped armoured keel fin along the belly.
/// Loft a body. Small ones are one skin; big ones are a dark chassis
/// wrapped in armour. The armour is a few long shells, not a slice per
/// station: each runs unbroken over several stations, and they meet at the
/// neck and (on detailed hulls) once more. Square genomes shingle them, the
/// forward shell's skirt flaring over the next; others part them over a
/// trench where the chassis shows. Each shell is split along the waist (and
/// down the spine on wide hulls), the trenches braced by ribs. The detail
/// gene opens one aft segment into a truss bay round its tanks. A wide,
/// spread core may fork at the bow into two prongs, deep enough on very
/// spread ones to leave daylight through the slot; a deep core grows a keel.
fn body(c: &Ctx, n: &Node, core: bool) -> (Vec<Part>, Vec<Solid>) {
    let smooth = c.x(ROUND) > 0.48 && !c.station;
    let t_of = |z: f32| ((z + n.len * 0.5) / n.len).clamp(0.0, 1.0);
    let loft = |rings: &[(Vec<Vec2>, f32)]| -> Shape { Shape::from_points(rings.iter().flat_map(|(r, z)| r.iter().map(move |p| on_body(c, n, t_of(*z), *p, *z))).collect::<Vec<_>>()) };
    let outline = |t: f32, w: f32, h: f32| section_outline(&c.gn, w.max(0.02), h.max(0.02), t);
    // Ships loft as one unified, sculpted fuselage (smooth or crisp-chined) so
    // the hull reads as a single engineered spacecraft rather than chopped-up
    // overlapping bricks.
    if !c.station {
        let stations: &[f32] = if smooth { &STATIONS_SMOOTH } else { &STATIONS };
        let rings: Vec<(Vec<Vec2>, f32)> = stations
            .iter()
            .map(|&t| {
                let (z, w, h) = body_section(n, &c.gn, t);
                (outline(t, w, h), z)
            })
            .collect();
        let mut p = part(loft(&rings), c.pal.hull);
        if smooth {
            p = p.soft();
        }
        let s = Solid::of(&p.shape);
        let mut parts = vec![p];
        // Clean structural dorsal spine / mantle on larger angular hulls for layered depth.
        if core && !smooth && !c.small() {
            let mantle_rings: Vec<(Vec<Vec2>, f32)> = [0.22, 0.45, 0.72, 0.88]
                .iter()
                .map(|&t| {
                    let (z, w, h) = body_section(n, &c.gn, t);
                    let o = outline(t, w * 0.68, h * 1.06);
                    let top = clip(&o, vec2(0.0, 1.0), h * 0.12);
                    (if top.len() >= 3 { top } else { o }, z)
                })
                .collect();
            parts.push(part(loft(&mantle_rings), c.pal.hull).sharp());
        }
        return (parts, vec![s]);
    }
    let big = core || n.len > c.scale * 0.35;
    let plated = big || (c.x(DETAIL) > 0.58 && n.len > c.scale * 0.24);
    let stripe = c.x(ROUND) > 0.35;
    let gap = if plated { n.len * lerp(0.003, 0.009, c.x(DETAIL)) } else { 0.0 };
    let waist = lerp(0.035, 0.08, c.x(DETAIL));
    let spine = plated && core && n.wid > n.hgt * 1.4 && !c.small();
    let bare = (plated && big && !c.small() && n.len > c.scale * 0.5 && c.x(DETAIL) > 0.62 && c.x(ASYM) > 0.38).then_some(4);
    let ship_core = core && !c.station && c.x(SYM) <= 0.62;
    let fork = ship_core && c.x(FLAT) < 0.55 && c.x(SPREAD) > 0.55 && !c.small();
    let prongs = if c.x(SPREAD) > 0.75 { 3 } else { 2 };
    let shingle = plated && c.x(SQUARE) > 0.52 && !c.small();
    let lip = lerp(1.025, 1.06, c.x(SQUARE));
    let over = n.len * 0.04;
    let inner = 0.88;
    let section = |t: f32| {
        let (z, w, h) = body_section(n, &c.gn, t);
        // Forked bows hold their width out to the tips; only the height tapers.
        if fork && t < STATIONS[prongs] { (z, body_section(n, &c.gn, STATIONS[prongs]).1, h) } else { (z, w, h) }
    };
    let fork_gap = |w: f32| w * lerp(0.14, 0.28, c.x(SPREAD));
    let belly = lerp(1.0, 0.68, smoothstep(0.35, 0.8, c.x(DECAY)));
    let mut parts = vec![];
    let mut solids = vec![];
    let mut push = |p: Part, solid: bool, parts: &mut Vec<Part>| {
        if solid {
            solids.push(Solid::of(&p.shape));
        }
        parts.push(p);
    };
    let last_seg = STATIONS.len() - 2;

    // The chassis, segment by segment: one continuous dark core under the
    // plates (between the prongs of a fork, a thin cross-deck with daylight
    // above and below it), or, in the bare segment, a truss bay.
    // DECISION chassis-ends-inset [deliberate]: Where the chassis ends (bow, stern, either side of a truss bay) its end cap sits 0.4% of the body's length inside the armour's, never in the same plane; where the cross-section changes, only the later segment's cap is inset, so the two overlap slightly rather than leave a gap (and the truss bay's longerons run on into the chassis).
    //   why: coplanar caps z-fought (visibly on stations, whose bodies are 170 m long).
    let drawn = |i: usize| plated && !(fork && i < prongs && i == 0) && bare != Some(i);
    let pronged_at = |i: usize| fork && i < prongs;
    let inset = n.len * 0.004;
    for i in 0..=last_seg {
        let (t0, t1) = (STATIONS[i], STATIONS[i + 1]);
        let ((z0, w0, h0), (z1, w1, h1)) = (section(t0), section(t1));
        let pronged = fork && i < prongs;
        if !plated || (pronged && i == 0) {
            continue;
        }
        if bare == Some(i) {
            // The bay's longerons run on into the chassis either side (whose
            // caps are inset), so the truss is joined to it.
            parts.extend(truss_bay(c, n, (t0, z0 - inset * 4.0, w0, h0), (t1, z1 + inset * 4.0, w1, h1)));
            continue;
        }
        let joined = |j: usize| drawn(j) && pronged_at(j) == pronged;
        let z0 = if i > 0 && joined(i - 1) { z0 } else { z0 + inset };
        // Where a different chassis follows, only its start cap is inset: the
        // two overlap a little instead of leaving daylight between them.
        let z1 = if i < last_seg && drawn(i + 1) { z1 } else { z1 - inset };
        let (kw, kh) = if pronged { ((fork_gap(w0) * 2.4 / w0).min(inner), 0.32) } else { (inner, inner) };
        let chassis = part(loft(&[(outline(t0, w0 * kw, h0 * kh), z0), (outline(t1, w1 * kw, h1 * kh), z1)]), c.pal.second).sharp();
        push(chassis, false, &mut parts);
        // Ribs bracing the waist trench (and the spine's), in bare metal.
        if !pronged && i > 0 && i < last_seg {
            let ribs = 1 + (c.x(DETAIL) > 0.5) as usize;
            for r in 0..ribs {
                let f = (r as f32 + 1.0) / (ribs as f32 + 1.0);
                let (t, z) = (lerp(t0, t1, f), lerp(z0, z1, f));
                let (w, h) = (lerp(w0, w1, f) * 0.985, lerp(h0, h1, f) * 0.985);
                let o = outline(t, w, h);
                let d = h * waist * 0.5;
                let band = clip(&clip(&o, vec2(0.0, 1.0), -d), vec2(0.0, -1.0), -d);
                let th = n.len * 0.006;
                if band.len() >= 3 {
                    parts.push(part(loft(&[(band.clone(), z - th), (band, z + th)]), c.pal.metal).sharp());
                }
                if spine {
                    let dx = w * waist * 0.4;
                    let ridge = clip(&clip(&clip(&o, vec2(1.0, 0.0), -dx), vec2(-1.0, 0.0), -dx), vec2(0.0, 1.0), 0.0);
                    if ridge.len() >= 3 {
                        // A touch thicker than the band it crosses, so their faces never share a plane.
                        parts.push(part(loft(&[(ridge.clone(), z - th * 1.3), (ridge, z + th * 1.3)]), c.pal.metal).sharp());
                    }
                }
            }
        }
    }

    // Where the long shells meet: at the neck, once more on detailed hulls,
    // where the prongs end, and either side of the truss bay.
    let neck = lerp(0.62, 0.32, c.x(BULGE));
    let near = |x: f32| (2..=4).min_by(|&a, &b| (STATIONS[a] - x).abs().total_cmp(&(STATIONS[b] - x).abs())).unwrap();
    let mut breaks: Vec<usize> = vec![near(neck)];
    if plated && c.x(DETAIL) > 0.5 {
        breaks.push(if near(neck) <= 3 { 5 } else { 2 });
    }
    if fork {
        breaks.push(prongs);
    }
    if let Some(b) = bare {
        breaks.extend([b, b + 1]);
    }
    breaks.sort_unstable();
    breaks.dedup();
    let mut bounds = vec![0];
    bounds.extend(breaks.iter().copied().filter(|&b| b > 0 && b <= last_seg));
    bounds.push(last_seg + 1);

    for g in 0..bounds.len() - 1 {
        let (i0, i1) = (bounds[g], bounds[g + 1]);
        if bare == Some(i0) {
            continue;
        }
        let first = i0 == 0;
        let last = i1 == last_seg + 1;
        let pronged = fork && i1 <= prongs;
        // Ring by ring: (t, z, scale). Shingled shells end in a flared skirt
        // over the next; parted ones stop short of a trench.
        let mut rings: Vec<(f32, f32, f32)> = (i0..=i1).map(|k| (STATIONS[k], section(STATIONS[k]).0, 1.0)).collect();
        let skirt = shingle && !last && bare != Some(i1);
        if !first && !(shingle && bare != Some(i0 - 1)) {
            rings[0].1 += gap;
        }
        if skirt {
            let (t, z) = (STATIONS[i1], section(STATIONS[i1]).0);
            let z2 = z + over;
            let w2 = section(t_of(z2)).1.max(section(t).1);
            let k2 = w2 / section(t).1.max(1e-4);
            rings.last_mut().unwrap().2 = lip;
            rings.push((t_of(z2), z2, lip * k2));
        } else if !last {
            rings.last_mut().unwrap().1 -= gap;
        }
        // Split each ring the same way so the pieces line up.
        let pieces = |t: f32, k: f32| -> Vec<(Vec<Vec2>, bool)> {
            let (_, w, h) = section(t);
            let (w, h) = (w * k, h * k);
            let o = outline(t, w, h);
            let halves: Vec<Vec<Vec2>> = if pronged { [1.0, -1.0].iter().map(|&x| clip(&o, vec2(x, 0.0), fork_gap(w / k))).collect() } else { vec![o] };
            let mut out = vec![];
            for o in halves {
                if !plated {
                    out.push((o, true));
                    continue;
                }
                for up in [1.0, -1.0] {
                    let side = clip(&o, vec2(0.0, up), h * waist * 0.5);
                    if spine && up > 0.0 && !pronged {
                        for x in [1.0, -1.0] {
                            out.push((clip(&side, vec2(x, 0.0), w * waist * 0.4), true));
                        }
                    } else {
                        out.push((side, up > 0.0));
                    }
                }
            }
            out
        };
        let split: Vec<Vec<(Vec<Vec2>, bool)>> = rings.iter().map(|&(t, _, k)| pieces(t, k)).collect();
        let windows = big && c.crewed && (i0..i1).any(|k| (2..=4).contains(&k));
        for j in 0..split[0].len() {
            let ring_j: Vec<(Vec<Vec2>, f32)> = split.iter().zip(&rings).filter(|(sp, _)| sp[j].0.len() >= 3).map(|(sp, r)| (sp[j].0.clone(), r.1)).collect();
            if ring_j.len() < 2 {
                continue;
            }
            let top = split[0][j].1;
            let p = part(loft(&ring_j), c.pal.hull).tone(if top || !plated { 1.0 } else { belly });
            let p = if first && !stripe {
                // A collar in the trim colour just behind the bow...
                p.layer(Layer::paint(n.f).band(0.8, 0.9))
            } else if windows && top {
                // ...a deck of small windows just above the waist...
                p.layer(
                    Layer::windows(n.u)
                        .facing(Facing::Side)
                        .band(0.14, 0.34)
                        .rows(1 + (n.hgt > c.scale * 0.25) as u32)
                        .pitch(c.window_pitch())
                        .glow(1.25)
                        .win_style(c.hull_window_style())
                        .win_tint(c.window_tint())
                        .seed(n.o.length() + g as f32),
                )
            } else if core && c.small() && top && !first && (c.role == Role::Courier || c.x(DETAIL) > 0.5) {
                // Sparse aft cabin viewport slits integrated cleanly into the hull flank
                // (2-3 purposeful viewports, not a dense airliner row).
                p.layer(
                    Layer::windows(n.u)
                        .facing(Facing::Side)
                        .band(0.32, 0.54)
                        .rows(1)
                        .pitch((c.scale * 0.068).max(0.45))
                        .glow(1.35)
                        .win_style(WindowStyle::Slit)
                        .win_tint(c.window_tint())
                        .seed(n.o.length() + g as f32 + 17.0),
                )
            } else if stripe && top && !first {
                // ...or a racing stripe along the upper flank.
                p.layer(Layer::paint(n.u).facing(Facing::Side).band(0.55, 0.68))
            } else {
                p
            };
            push(p, true, &mut parts);
        }
    }
    // A keel under deep cores: a stepped armoured fin along the belly.
    if ship_core && c.x(FLAT) > 0.62 && !c.small() && !fork {
        let solids_now: Vec<Solid> = parts.iter().filter(|p| p.mat == c.pal.hull).map(|p| Solid::of(&p.shape)).collect();
        let belly = |t: f32| {
            let (z, _, _) = body_section(n, &c.gn, t);
            cast(&solids_now, n.at(vec3(0.0, sheer(c, n, t), z)), -n.u)
        };
        let (_, w, h) = body_section(n, &c.gn, 0.5);
        let depth = h * lerp(0.24, 0.42, c.x(SQUARE));
        let (a, b) = (belly(0.22) + n.u * h * 0.05, belly(0.86) + n.u * h * 0.05);
        let (ta, tb) = (a.lerp(b, 0.25) - n.u * depth, b - n.u * depth * 0.8);
        parts.push(part(blade(a, b, ta, tb, w * 0.1), c.pal.hull).layer(Layer::paint(-n.u).band(0.8, 1.0)));
        parts.push(part(blade(a.lerp(b, 0.1), b, a.lerp(b, 0.3) - n.u * depth * 0.45, b - n.u * depth * 0.4, w * 0.14), c.pal.second).sharp());
    }
    (parts, solids)
}

/// An open bay between two sections (t, z, w, h): four longerons, X-braced
/// on every side, round one or two long tanks (side by side on wide hulls).
/// The tanks are soft-shaded machinery, so detail clusters on them.
fn truss_bay(c: &Ctx, n: &Node, a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> Vec<Part> {
    let k = 0.36;
    let corner = |s: (f32, f32, f32, f32), x: f32, y: f32| on_body(c, n, s.0, vec2(x * s.2 * k, y * s.3 * k), s.1);
    let r = (a.2.min(a.3) * 0.03).max(c.scale * 0.003);
    let mut out = vec![];
    let cs = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    for (x, y) in cs {
        out.push(part(beam(corner(a, x, y), corner(b, x, y), r), c.pal.second).sharp());
    }
    for i in 0..4 {
        let ((x0, y0), (x1, y1)) = (cs[i], cs[(i + 1) % 4]);
        out.push(part(beam(corner(a, x0, y0), corner(b, x1, y1), r * 0.7), c.pal.metal).sharp());
        out.push(part(beam(corner(a, x1, y1), corner(b, x0, y0), r * 0.7), c.pal.metal).sharp());
    }
    let wide = a.2 > a.3 * 1.4;
    let tanks: &[f32] = if wide { &[-0.5, 0.5] } else { &[0.0] };
    let rad = if wide { (a.2 * k * 0.5).min(a.3 * k) } else { a.2.min(a.3) * k } * 0.85;
    let len = (b.1 - a.1).abs() * 0.9;
    for &x in tanks {
        let mid = on_body(c, n, (a.0 + b.0) * 0.5, vec2(x * a.2 * k, 0.0), (a.1 + b.1) * 0.5);
        let q = Quat::from_rotation_arc(Vec3::Z, n.f);
        out.push(part(Shape::cylinder(12, rad, len).rotate(q).at(mid), c.pal.second).soft());
        for e in [-0.5, 0.5] {
            out.push(part(Shape::cylinder(12, rad * 1.08, len * 0.05).rotate(q).at(mid + n.f * len * e * 0.92), c.pal.metal).sharp());
        }
    }
    out
}

// DECISION blade-shape [deliberate]: Blades are slender fins with a trim tip, seated in a fairing of structural material. Low sweep genes sweep them forward like pincers. On blade-heavy genomes side blades crank at an elbow into a gull (up) or inverted gull (down), with a knuckle over the joint.
/// A blade from its root out to the tip, chord running aft, tip in trim,
/// seated in a fairing of the structural material. Low sweep genes sweep it
/// forward like a pincer; on blade-heavy genomes a side blade cranks at an
/// elbow partway out (up into a gull or down), the joint in a knuckle.
fn blade_part(c: &Ctx, n: &Node) -> (Vec<Part>, Vec3, (Vec3, Vec3)) {
    // The chord runs aft along the ship (down, on a station), square to the span.
    let back = if c.station { Vec3::NEG_Y } else { Vec3::Z };
    let aft = (back - n.f * back.dot(n.f)).normalize_or_zero();
    let aft = if aft == Vec3::ZERO { n.right() } else { aft };
    let root = n.o - n.f * n.len * 0.5;
    let sweep = n.len * lerp(-0.35, 0.9, c.x(SWEEP));
    let tip_chord = lerp(0.25, 0.8, c.x(TAIL));
    let a = root - aft * n.wid * 0.5;
    let b = root + aft * n.wid * 0.5;
    let ta = root + n.f * n.len + aft * (sweep - n.wid * tip_chord * 0.5);
    let tb = ta + aft * n.wid * tip_chord;
    let side = !c.station && n.f.y.abs() < 0.6;
    let crank = if side && n.len > n.wid * 0.7 { smoothstep(0.55, 0.88, c.x(SPLAY)) } else { 0.0 };
    let wing = |a: Vec3, b: Vec3, ta: Vec3, tb: Vec3, th: f32, band: Option<(f32, f32)>| {
        let p = part(blade(a, b, ta, tb, th), c.pal.hull);
        let p = match band {
            Some((lo, hi)) if c.station => p.layer(Layer::paint(n.f).band(lo, hi)),
            _ => p,
        };
        if c.x(ROUND) > 0.48 { p.soft() } else { p }
    };
    let mut out = vec![];
    let tip = if crank > 0.0 {
        // Bend the outer panel about the chord line at the elbow.
        let k = 0.5;
        let (ea, eb) = (a.lerp(ta, k), b.lerp(tb, k));
        let angle = crank * 0.42 * if c.x(FLAT) > 0.5 { 1.0 } else { -1.0 } * n.f.x.signum();
        let q = Quat::from_axis_angle((eb - ea).normalize_or_zero(), angle);
        let bend = |p: Vec3| ea + q * (p - ea);
        let (ta2, tb2) = (bend(ta), bend(tb));
        out.push(wing(a, b, ea, eb, n.hgt * 0.6, None));
        out.push(wing(ea, eb, ta2, tb2, n.hgt * 0.6 * 0.6, Some((0.72, 1.0))));
        // The knuckle: a sleek metallic joint collar over the wing elbow.
        let (ka, kb) = (ea - aft * n.wid * 0.03, eb + aft * n.wid * 0.02);
        let span = (ta - a).normalize_or_zero() * n.len * 0.032;
        out.push(part(blade(ka - span, kb - span, ka + span, kb + span, n.hgt * 0.72), c.pal.hull).sharp());
        let (elbow, end) = ((ea + eb) * 0.5, (ta2 + tb2) * 0.5);
        (end + n.f * n.hgt, (elbow.lerp(end, (0.92 - k) / (1.0 - k)), (end - elbow).normalize_or(n.f)))
    } else {
        out.push(wing(a, b, ta, tb, n.hgt * 0.6, Some((0.84, 1.0))));
        let (start, end) = ((a + b) * 0.5, (ta + tb) * 0.5);
        (end + n.f * n.hgt, (start.lerp(end, 0.92), (end - start).normalize_or(n.f)))
    };
    let (tip, perch) = tip;
    // The root strake / shoulder fairing: sleek low-profile root blend into the fuselage.
    let reach = 0.24;
    let fa = a - aft * n.wid * 0.22 - n.f * n.len * 0.08;
    let fb = b + aft * n.wid * 0.10 - n.f * n.len * 0.08;
    let (fta, ftb) = (a.lerp(ta, reach), b.lerp(tb, reach));
    out.push(part(blade(fa, fb, fta - aft * n.wid * 0.03, ftb, n.hgt * 1.15), c.pal.hull).sharp());
    // Canted wingtip stabilizer / winglet on swept angular primary wings.
    if !c.station && side && n.depth == 1 && crank == 0.0 && c.x(ROUND) < 0.5 && c.x(SWEEP) > 0.35 && n.len > c.scale * 0.18 {
        let up_dir = (Vec3::Y * if c.x(FLAT) > 0.5 { 1.0 } else { -1.0 } + n.f * 0.3).normalize();
        let wl = (n.len * 0.24).min(n.wid * 0.65);
        let wta = ta + up_dir * wl + aft * (wl * 0.35);
        let wtb = tb + up_dir * wl * 0.85 + aft * (wl * 0.12);
        out.push(part(blade(ta, tb, wta, wtb, n.hgt * 0.45), c.pal.hull).sharp());
    }
    (out, tip, perch)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Nozzle {
    /// Wide elongated rectangular slot duct with diffuser vanes (EVE Caldari/Minmatar style).
    Slot,
    /// Elongated smooth elliptical/oval thruster bell.
    Oval,
    /// Classic sculpted round rocket bell.
    Bell,
    /// Chamfered hexagonal armoured nozzle.
    Hex,
    /// Axis-aligned rectangular armoured duct with vectoring vanes (never rotated 45°).
    Box,
}

fn nozzle_style(c: &Ctx, core: bool) -> Nozzle {
    let pick = (c.rng.fork(41).next_u64().0 % 10) as usize;
    if c.x(ROUND) > 0.52 {
        match pick % 3 {
            0 => Nozzle::Oval,
            _ => Nozzle::Bell,
        }
    } else if c.small() && core {
        // Small ships get rich thruster variety including elongated EVE-style slots and ovals.
        match pick % 5 {
            0 => Nozzle::Slot,
            1 => Nozzle::Oval,
            2 => Nozzle::Bell,
            3 => Nozzle::Hex,
            _ => Nozzle::Box,
        }
    } else if c.x(SQUARE) > 0.62 {
        match pick % 3 {
            0 => Nozzle::Slot,
            1 => Nozzle::Box,
            _ => Nozzle::Hex,
        }
    } else {
        match pick % 4 {
            0 => Nozzle::Bell,
            1 => Nozzle::Hex,
            2 => Nozzle::Oval,
            _ => Nozzle::Slot,
        }
    }
}

// DECISION engine-style [deliberate]: Engines come in five architectures (elongated slot ducts, elongated oval bells, round bells, hexagonal armoured nozzles, and axis-aligned box ducts), set into a structural aft block with recessed glowing cores.
/// Engines on the aft cap of a body: varied thruster architectures (elongated
/// slots, ovals, round bells, hex ducts, axis-aligned boxes) seated in an aft
/// structural block with recessed plasma cores.
fn engines(c: &Ctx, n: &Node, count: usize) -> Piece {
    let (z, w, h) = body_section(n, &c.gn, 1.0);
    let (w, h) = (w.max(n.wid * 0.38), h.max(n.hgt * 0.38));
    let y = sheer(c, n, 1.0);
    let at_ = |p: Vec3| n.at(p + vec3(0.0, y, 0.0));
    let mut pc = Piece::default();
    let block = Shape::from_points(section_outline(&c.gn, w * 0.92, h * 0.92, 1.0).into_iter().flat_map(|p| [at_(vec3(p.x * 0.97, p.y * 0.97, z - n.len * 0.07)), at_(vec3(p.x * 0.9, p.y * 0.9, z + n.len * 0.05))]).collect::<Vec<_>>());
    pc.parts.push(part(block, c.pal.second));
    let style = nozzle_style(c, n.depth == 0);
    let wide = w >= h * 1.15;
    let aft = -n.f;
    let q = Quat::from_rotation_arc(Vec3::Z, aft);
    let r = if wide { (w / (count as f32 * 2.3)).min(h * 0.36) } else { (h / (count as f32 * 2.3)).min(w * 0.36) };
    let r = r.min(n.len * 0.14);

    match style {
        Nozzle::Slot => {
            // Elongated rectangular thruster slot (1 wide slot on small/single-engine ships,
            // or a pair of elongated slots).
            let slots = if count > 2 { 2 } else { 1 };
            let sw = if wide { (w * 0.78 / slots as f32).min(r * 4.2) } else { (w * 0.62).min(r * 2.2) };
            let sh = if wide { (h * 0.44).min(r * 1.35) } else { (h * 0.74 / slots as f32).min(r * 3.8) };
            let d = (sw.min(sh) * 0.95).max(r * 0.7);
            for i in 0..slots {
                let off = (i as f32 - (slots as f32 - 1.0) * 0.5) * (if wide { sw * 1.12 } else { sh * 1.12 });
                let at = at_(if wide { vec3(off, 0.0, z + n.len * 0.04) } else { vec3(0.0, off, z + n.len * 0.04) });
                let ch = sw.min(sh) * 0.16;
                pc.parts.push(part(Shape::chamfered(sw * 1.06, sh * 1.06, d * 0.42, ch).rotate(q).at(at + aft * d * 0.14), c.pal.second).sharp());
                pc.parts.push(part(Shape::chamfered(sw * 0.96, sh * 0.96, d * 0.85, ch * 0.9).taper(1.06).rotate(q).at(at + aft * d * 0.52), c.pal.second).sharp());
                pc.parts.push(part(Shape::cuboid(sw * 0.82, sh * 0.72, d * 0.16).rotate(q).at(at + aft * d * 0.84), DarkPlate).sharp());
                pc.parts.push(part(Shape::cuboid(sw * 0.74, sh * 0.58, d * 0.08).rotate(q).at(at + aft * d * 0.91), c.pal.engine));
                // Crisp metallic diffuser vanes across the elongated slot.
                let vanes = 2;
                for v in 0..vanes {
                    let f = (v as f32 + 1.0) / (vanes as f32 + 1.0) - 0.5;
                    let (vw, vh, dp) = if sw >= sh {
                        (sw * 0.04, sh * 0.76, n.right() * sw * 0.72 * f)
                    } else {
                        (sw * 0.76, sh * 0.04, n.u * sh * 0.72 * f)
                    };
                    pc.parts.push(part(Shape::cuboid(vw, vh, d * 0.36).rotate(q).at(at + aft * d * 0.82 + dp), c.pal.metal).sharp());
                }
                // Twin side-by-side plumes along the elongated slot so exhaust matches its width.
                let gr = sw.min(sh) * 0.64;
                let span = (sw - sh).abs() * 0.28;
                let dir = if sw >= sh { n.right() } else { n.u };
                for s in [-1.0, 1.0] {
                    pc.glows.push(glow(Engine, at + aft * d * 1.0 + dir * span * s, c.pal.engine_color, gr));
                }
            }
        }
        Nozzle::Oval => {
            // Smooth elongated elliptical thruster bells.
            let n_eng = count.min(2);
            let (sx, sy) = if wide { (1.55, 0.76) } else { (0.76, 1.55) };
            let rr = (r * 0.96).min(if wide { w / (n_eng as f32 * 2.1 * sx) } else { h / (n_eng as f32 * 2.1 * sy) });
            let scale = vec3(sx, sy, 1.0);
            for i in 0..n_eng {
                let off = (i as f32 - (n_eng as f32 - 1.0) * 0.5) * rr * 2.2 * if wide { sx } else { sy };
                let at = at_(if wide { vec3(off, 0.0, z + n.len * 0.04) } else { vec3(0.0, off, z + n.len * 0.04) });
                pc.parts.push(part(Shape::cylinder(16, rr * 1.08, rr * 0.34).scale(scale).rotate(q).at(at + aft * rr * 0.14), c.pal.second).soft());
                pc.parts.push(part(Shape::frustum(16, rr * 1.0, rr * 0.84, rr * 0.82).scale(scale).rotate(q).at(at + aft * rr * 0.52), c.pal.metal).soft());
                // Seat dark throat & glowing plasma core cleanly at the nozzle lip (outside the solid frustum).
                pc.parts.push(part(Shape::cylinder(16, rr * 0.74, rr * 0.10).scale(scale).rotate(q).at(at + aft * rr * 0.95), DarkPlate).sharp());
                pc.parts.push(part(Shape::cylinder(16, rr * 0.62, rr * 0.06).scale(scale).rotate(q).at(at + aft * rr * 1.01), c.pal.engine));
                let span = rr * (sx - sy).abs() * 0.32;
                let dir = if wide { n.right() } else { n.u };
                for s in [-1.0, 1.0] {
                    pc.glows.push(glow(Engine, at + aft * rr * 1.08 + dir * span * s, c.pal.engine_color, rr * 0.92));
                }
            }
        }
        Nozzle::Bell | Nozzle::Hex | Nozzle::Box => {
            let sides = match style {
                Nozzle::Box => 4,
                Nozzle::Hex => 6,
                _ => if r > 1.0 { 16 } else { 12 },
            };
            let rr = if style == Nozzle::Box { r * 1.04 } else { r };
            for i in 0..count {
                let off = (i as f32 - (count as f32 - 1.0) * 0.5) * r * 2.35;
                let at = at_(if wide { vec3(off, 0.0, z + n.len * 0.04) } else { vec3(0.0, off, z + n.len * 0.04) });
                // Structural mount collar seated into the engine block.
                pc.parts.push(part(Shape::cylinder(sides, rr * 1.06, r * 0.32).rotate(q).at(at + aft * r * 0.12), c.pal.second).sharp());
                // Converging thruster shroud (NOTE: frustum(4,..) is already axis-aligned, never rotated 45°!).
                let shroud_mat = if style == Nozzle::Bell { c.pal.metal } else { c.pal.second };
                let shroud = part(Shape::frustum(sides, rr * 0.98, rr * 0.82, r * 0.78).rotate(q).at(at + aft * r * 0.50), shroud_mat);
                pc.parts.push(if style == Nozzle::Bell { shroud.soft() } else { shroud.round(r * 0.07) });
                // Dark throat & glowing plasma core cleanly exposed at the nozzle mouth.
                pc.parts.push(part(Shape::cylinder(sides, rr * 0.72, r * 0.10).rotate(q).at(at + aft * r * 0.90), DarkPlate).sharp());
                pc.parts.push(part(Shape::cylinder(sides, rr * 0.58, r * 0.06).rotate(q).at(at + aft * r * 0.96), c.pal.engine));
                if style == Nozzle::Box {
                    for v in [-0.26, 0.26] {
                        let d = n.u * rr * 0.52 * v;
                        pc.parts.push(part(Shape::cuboid(rr * 1.15, r * 0.055, r * 0.22).rotate(q).at(at + aft * r * 0.94 + d), c.pal.metal).sharp());
                    }
                }
                pc.glows.push(glow(Engine, at + aft * r * 1.04, c.pal.engine_color, r * 1.08));
            }
        }
    }
    // Cowls: top and bottom over a row of engines, port and starboard over a stack.
    if n.len > c.scale * 0.32 && count > 1 && c.x(ROUND) <= 0.48 {
        let reach = r * 1.5;
        for side in [-1.0, 1.0] {
            let (p, th) = if wide { (vec3(0.0, side * (h * 0.46), 0.0), h * 0.08) } else { (vec3(side * (w * 0.46), 0.0, 0.0), w * 0.08) };
            let span = if wide { vec3(w * 0.44, 0.0, 0.0) } else { vec3(0.0, h * 0.44, 0.0) };
            let thick = if wide { vec3(0.0, th, 0.0) } else { vec3(th, 0.0, 0.0) };
            let pts: Vec<Vec3> = [z - n.len * 0.08, z + reach]
                .iter()
                .flat_map(|&zz| {
                    let k = if zz > z { 0.85 } else { 1.0 };
                    [p + span * k + thick, p + span * k - thick, p - span * k + thick, p - span * k - thick].map(|q| at_(q + vec3(0.0, 0.0, zz)))
                })
                .collect();
            pc.parts.push(part(Shape::from_points(pts), c.pal.hull));
        }
    }
    pc
}

// DECISION engine-count-by-role [default]: Fighters and couriers get 1 or 2 engines, gunships and miners 2, haulers 2 or 3, capitals 3 or 4, with a gene deciding the odd one.
fn engine_count(c: &Ctx) -> usize {
    match c.role {
        Role::Fighter | Role::Courier => 1 + (c.x(DETAIL) > 0.5) as usize,
        Role::Gunship | Role::Miner => 2,
        Role::Hauler => 2 + (c.x(SQUARE) > 0.5) as usize,
        Role::Capital => 3 + (c.x(DEPTH) > 0.5) as usize,
    }
}

/// One node and everything that grows from it.
fn grow(c: &Ctx, g: &mut Gen, n: Node, budget: &mut usize) -> Piece {
    let mut pc = Piece::default();
    pc.nodes.push(n);
    let core = n.depth == 0;
    // Where things perch on a blade: near its real tip (swept and cranked).
    let mut perch = (n.o + n.f * n.len * 0.42, n.f);
    let solids = match n.kind {
        Kind::Body => {
            let (parts, solids) = body(c, &n, core);
            pc.parts.extend(parts);
            // Bodies running fore-and-aft carry engines: the core and substantial aft-reaching nacelles
            // (skip forward pods whose exhaust would fire into wings or hull behind them).
            let aft_facing = !c.station && n.f.dot(Vec3::NEG_Z) > 0.9;
            let clear_aft = core || (n.depth == 1 && n.len > c.scale * 0.34 && n.o.z + n.len * 0.4 > c.scale * 0.05);
            if aft_facing && clear_aft {
                pc.add(engines(c, &n, if core { engine_count(c) } else { 1 }));
                // Forward intake collar on outboard engine nacelles so they read as propulsion pods.
                if !core {
                    let (z0, w0, h0) = body_section(&n, &c.gn, 0.06);
                    let front = n.at(vec3(0.0, 0.0, z0));
                    let q = Quat::from_rotation_arc(Vec3::Z, n.f);
                    let rad = w0.min(h0).max(n.wid * 0.24) * 0.46;
                    pc.parts.push(part(Shape::cylinder(8, rad * 1.12, n.len * 0.06).rotate(q).at(front), c.pal.second).sharp());
                    pc.parts.push(part(Shape::cylinder(8, rad * 0.86, n.len * 0.04).rotate(q).at(front + n.f * n.len * 0.025), Grille).sharp());
                }
            }
            solids
        }
        Kind::Blade => {
            let (ps, tip, on_tip) = blade_part(c, &n);
            perch = on_tip;
            // DECISION nav-lights [deliberate]: Main wingtips carry blinking nav lights, red to port and green to starboard.
            //   why: a real-world convention that makes scale and orientation readable at a glance.
            // Nav lights on the main wingtips only, red to port, green to starboard.
            if n.depth == 1 && n.len > c.scale * 0.12 && tip.x.abs() > c.scale * 0.05 {
                pc.glows.push(glow(Blink, tip, if tip.x < 0.0 { vec3(1.0, 0.2, 0.18) } else { vec3(0.2, 1.0, 0.4) }, 0.3 * (c.scale / 20.0).max(1.0).sqrt()));
            }
            let s = Solid::of(&ps[0].shape);
            pc.parts.extend(ps);
            vec![s]
        }
    };
    // DECISION growth-limits [default]: Ships keep a single clean architectural tier (depth 1) so sub-components never stack or collide; stations grow deeper.
    let max_depth = if c.station { 2 + (c.x(DEPTH) > 0.55) as u8 } else { 1 };
    // Wings and fins on ships always end clean: never jam pods onto wingtips.
    let clean_end = n.kind == Kind::Blade && !c.station;
    if n.depth >= max_depth || *budget == 0 || clean_end {
        return pc;
    }
    // DECISION branch-sites [inferred]: The branch gene sets how many things grow off a body, thinning by 50% each level down. The core always grows at least one.
    let base = (c.x(BRANCH) * 2.6 + 0.5).floor();
    let sites = if n.kind == Kind::Blade {
        1
    } else if !c.station {
        // Ships get 1 primary lateral pair (wings or nacelles), plus at most 1 well-separated secondary feature on larger/branched hulls.
        if c.x(BRANCH) > 0.58 && !c.small() { 2 } else { 1 }
    } else {
        (base * (1.0 - 0.5 * n.depth as f32)).round().max(if core { 1.0 } else { 0.0 }) as usize
    };
    let radial = core && c.x(SYM) > 0.62;
    let fold = if radial { 3 + (c.x(SYM) > 0.84) as usize + c.station as usize } else { 2 };
    let sites = if radial && !c.station { 1 } else { sites };
    let primary_blade = g.f32() < c.x(SPLAY).powf(0.8);
    for s in 0..sites {
        if *budget == 0 {
            break;
        }
        // Well-separated longitudinal stations so primary wings/nacelles and secondary fins never overlap.
        let t = match n.kind {
            Kind::Body if !c.station && s == 0 => lerp(0.46, 0.72, c.x(SWEEP)),
            Kind::Body if !c.station => if primary_blade { 0.24 } else { lerp(0.68, 0.82, c.x(SWEEP)) },
            Kind::Body => lerp(0.28, 0.84, (g.f32() * 0.55 + c.x(SWEEP) * 0.45).clamp(0.0, 1.0)),
            Kind::Blade => 0.92,
        };
        let theta = if radial {
            let phase = if fold == 3 { FRAC_PI_2 } else if fold == 4 { PI * 0.25 } else { 0.0 };
            phase + s as f32 * (PI / fold as f32)
        } else if !c.station && core && s == 0 {
            *g.pick(&[0.0, 0.0, 0.0, 0.14, -0.14])
        } else if !c.station && core {
            // Secondary site on a ship: clean ventral fin or forward canards, never overlapping primary wings.
            if primary_blade { 0.0 } else { -FRAC_PI_2 }
        } else {
            *g.pick(&[0.0, 0.0, 0.42, -0.42, FRAC_PI_2, -FRAC_PI_2])
        };
        let on_plane = !radial && (theta.abs() - FRAC_PI_2).abs() < 0.01;
        let is_blade = if !c.station && core {
            if s == 0 { primary_blade } else { true }
        } else {
            g.f32() < c.x(SPLAY).powf(0.8) && n.kind == Kind::Body
        };
        let (centre, out) = match n.kind {
            Kind::Body => {
                let (z, _, _) = body_section(&n, &c.gn, t);
                let o = n.at(vec3(0.0, sheer(c, &n, t), z));
                let d = (n.right() * theta.cos() + n.u * theta.sin()).normalize();
                (cast(&solids, o, d), d)
            }
            // DECISION tip-perches [deliberate]: Pods on a blade sit at 92% of its real span, following its sweep and any crank, not where an unswept blade's tip would be.
            //   why: on swept wings the old spot was well ahead of the wing, so tip pods floated free of it.
            Kind::Blade => perch,
        };
        let decay = lerp(0.32, 0.56, c.x(DECAY)) * g.range(0.85, 1.1);
        let child = if is_blade {
            // DECISION blade-proportions [inferred]: Blade span scales with the body (its height for dorsal and ventral blades, its width for side ones) and the decay gene. Small ships get 1.4x longer spans.
            //   why: fighters read better with prominent wings.
            // Dorsal and ventral fins stay sleek and compact; side wings scale cleanly with width.
            let vertical = out.dot(n.u).abs() > 0.7;
            let reach = if vertical { n.hgt.min(n.wid) * 0.58 } else { n.wid.max(n.hgt) * if radial { 0.85 } else { 1.0 } };
            let min_span = if core && !vertical && !c.station { n.wid * if c.small() { 0.82 } else { 0.52 } } else { 0.0 };
            let span = (reach * lerp(0.6, 1.28, c.x(DECAY)) * g.range(0.88, 1.12) * if c.small() && !vertical { 1.42 } else { 1.0 }).max(min_span);
            let chord = (n.len * decay * lerp(0.48, 0.72, 1.0 - c.x(SWEEP) * 0.5)).min(span * 1.4);
            let thick = chord * lerp(0.058, 0.115, c.x(SQUARE));
            let u = n.f.cross(out).normalize_or_zero();
            let u = if u == Vec3::ZERO { n.u } else if u.dot(n.u) < 0.0 { -u } else { u };
            Node { o: centre - out * n.wid * 0.05 + out * span * 0.5, f: out, u, len: span, wid: chord, hgt: thick, kind: Kind::Blade, depth: n.depth + 1 }
        } else {
            // DECISION pods-parallel [deliberate]: Pods always run parallel to the ship. On spread genomes they stand off the hull, joined by a pylon.
            // Pods run parallel to the ship; blade tips carry compact, muscular pods (never skinny needles).
            let ship_f = if c.station { Vec3::Y } else { Vec3::NEG_Z };
            let len = if n.kind == Kind::Blade { (n.wid * 0.88).min(c.scale * 0.30) } else { (n.len * decay).max(if core && s == 0 && !c.station { n.len * 0.42 } else { 0.0 }) };
            let elong = lerp(1.8, 3.0, c.x(ELONG));
            let wid = (len / elong * g.range(0.92, 1.08)).min(if n.kind == Kind::Blade { n.hgt * 2.8 } else { n.wid * 0.72 });
            let hgt = wid * lerp(0.72, 1.0, c.x(FLAT));
            let min_stand = if core && s == 0 && !c.station { n.wid * if c.small() { 0.30 } else { 0.22 } } else { 0.0 };
            let stand = if n.kind == Kind::Blade {
                0.0
            } else if c.x(SPREAD) > 0.38 {
                ((c.x(SPREAD) - 0.24) * n.wid.max(n.hgt) * 0.76).max(min_stand)
            } else {
                min_stand
            };
            let r = if out.dot(n.u).abs() > 0.7 { hgt } else { wid } * 0.5;
            // DECISION mandibles [deliberate]: On low-sweep cores, forward pods thrust out past the bow like mandibles, toed in slightly.
            // Low-sweep cores thrust their forward pods out past the bow
            // like mandibles, toed in a touch.
            let mandible = core && !c.station && n.kind == Kind::Body && c.x(SWEEP) < 0.35 && t < 0.55 && out.y.abs() < 0.7;
            let (len, shift) = if mandible { (len * 1.15, ship_f * n.len * (0.35 - c.x(SWEEP)) * 0.9) } else { (len, -ship_f * n.len * c.x(SWEEP) * 0.14) };
            let up = if c.station { Vec3::Z } else { Vec3::Y };
            let f = if mandible { Quat::from_axis_angle(up, 0.06 * out.x.signum()) * ship_f } else { ship_f };
            let depth = if n.kind == Kind::Blade { max_depth } else { n.depth + 1 };
            Node { o: centre + out * (r * 0.45 + stand) + shift, f, u: up, len, wid, hgt, kind: Kind::Body, depth }
        };
        *budget = budget.saturating_sub(if radial { fold } else if on_plane { 1 } else { 2 });
        let mut sub = grow(c, g, child, budget);
        // DECISION pylons [deliberate]: Children that stand off the hull are held by one deep, tapered web of structure, its root chord longer than its tip.
        // A pylon to children that stand off the hull: one deep, tapered web
        // in the structural material, its root chord longer than its tip.
        // DECISION pylon-on-any-gap [deliberate]: A pod gets a pylon whenever its near side stands clear of the surface it grows from, however small the gap.
        //   why: pods that stood off by less than about one pod width used to get no pylon and floated beside the hull.
        if child.kind == Kind::Body {
            let foot = centre - out * c.scale * 0.01;
            let head = child.o - out * child.wid.min(child.hgt) * 0.3;
            let reach = if out.dot(child.u).abs() > 0.7 { child.hgt } else { child.wid } * 0.5;
            let gap = (child.o - centre).dot(out) - reach;
            if gap > -reach * 0.1 || foot.distance(head) > child.wid * 0.6 {
                let along = child.f * child.len * 0.5;
                let thick = (child.wid.min(child.hgt) * 0.12).max(c.scale * 0.004);
                let web = blade(foot - along * 0.6, foot + along * 0.5, head - along * 0.45, head + along * 0.3, thick);
                sub.parts.push(part(web, c.pal.second).sharp());
            }
        }
        // DECISION symmetry [deliberate]: Hulls are mirror-symmetric, or radially symmetric (3 to 5 fold) when the symmetry gene is above 0.62.
        // Symmetry: radial copies round the core, or a mirror image.
        if radial {
            for k in 0..fold {
                let q = Quat::from_axis_angle(n.f, TAU * k as f32 / fold as f32);
                pc.add(sub.rotate(q, n.o));
            }
        } else if on_plane || n.o.x.abs() > 1e-3 {
            pc.add(sub);
        } else {
            // DECISION lopsided-never-core [deliberate]: Asymmetric genomes sometimes leave off a mirror image, but never on the core.
            //   why: a missing main wing reads as damage.
            // Lopsided builders sometimes leave the mirror image off, but
            // never on the core: a missing main wing reads as damage.
            let lopsided = g.f32() < c.x(ASYM).powi(2) * 0.6 && !core;
            let mirror = sub.mirror();
            pc.add(sub);
            if !lopsided {
                pc.add(mirror);
            }
        }
    }
    pc
}

// ---- dressing ------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Gun {
    Dome,
    Box,
    Wedge,
}

/// A turret on a surface facing `up` (+1 top, -1 belly): seated on an armoured
/// barbette ring so it looks bolted into a weapon deck rather than floating.
fn turret(c: &Ctx, style: Gun, at: Vec3, up: f32, r: f32) -> Vec<Part> {
    let barbette = part(Shape::cylinder(8, r * 1.12, r * 0.28).rot_x(FRAC_PI_2).at(at + vec3(0.0, up * r * 0.06, 0.0)), DarkPlate).sharp();
    let base = match style {
        Gun::Dome => part(Shape::sphere(24, r).scale(vec3(1.0, 0.55, 1.0)).at(at + vec3(0.0, up * r * 0.14, 0.0)), c.pal.second).smooth(),
        Gun::Box => part(Shape::chamfered(r * 1.65, r * 0.85, r * 1.9, r * 0.24).at(at + vec3(0.0, up * r * 0.42, 0.0)), c.pal.second),
        Gun::Wedge => part(Shape::wedge(r * 1.75, r * 0.78, r * 2.15, r * 0.28).at(at + vec3(0.0, up * r * 0.36, 0.0)), c.pal.second).sharp(),
    };
    let y = at.y + up * r * 0.44;
    let len = r * 2.6;
    let barrels = (0..2).map(|b| part(Shape::cylinder(6, r * 0.12, len).at_xyz(at.x + (b as f32 - 0.5) * r * 0.52, y, at.z - len * 0.52), c.pal.metal).sharp());
    [barbette, base].into_iter().chain(barrels).collect()
}

/// A short glazed loft in the hull's own section: a canopy or a bridge
/// citadel, sitting on `at` and running aft `len`.
fn canopy(c: &Ctx, core: &Node, at: Vec3, w: f32, h: f32, len: f32, mat: Mat) -> Part {
    let o = section_outline(&c.gn, w, h, 0.5);
    let rings = [(0.0, 0.25, 0.3), (0.4, 1.0, 1.0), (1.0, 0.75, 0.7)];
    let pts: Vec<Vec3> = rings.iter().flat_map(|&(t, sw, sh)| o.iter().map(move |p| (t, sw, sh, *p))).map(|(t, sw, sh, p)| at + core.right() * p.x * sw + core.u * (p.y * sh + h * 0.12) - core.f * (t - 0.4) * len).collect();
    part(Shape::from_points(pts), mat)
}

/// Cockpit or bridge, guns, a ring, mining gear — seated on the actual emergent hull solids.
fn dress(c: &Ctx, core: &Node, pc: &mut Piece) {
    let core_parts: Vec<Solid> = pc.parts.iter().filter(|p| p.mat == c.pal.hull).map(|p| Solid::of(&p.shape)).collect();
    let hit = |t: f32, x: f32, up: f32| -> Option<Vec3> {
        let (z, _, _) = body_section(core, &c.gn, t);
        let o = core.at(vec3(x, sheer(c, core, t), z));
        let dir = core.u * up;
        core_parts.iter().filter_map(|s| s.exit(o, dir)).reduce(f32::max).map(|d| o + dir * d)
    };
    let top = |t: f32, x: f32, up: f32| {
        let (z, _, _) = body_section(core, &c.gn, t);
        cast(&core_parts, core.at(vec3(x, sheer(c, core, t), z)), core.u * up)
    };
    let l = c.scale;
    let wtint = c.window_tint();
    let bilateral = !c.station && c.x(SYM) <= 0.62;
    // DECISION cockpit-or-bridge [deliberate]: Fighters and couriers get a cockpit matching their hull's character (armoured Rifter-style slit visor, multi-pane fighter canopy, or sleek glass blister) plus secondary cheek/cabin/nose windows in multiple places. Larger ships get a terraced command bridge plus prow/flank viewports.
    if c.small() {
        let t_cockpit = lerp(0.24, 0.34, c.x(SWEEP) * 0.5);
        let at = top(t_cockpit, 0.0, 1.0);
        let (_, w, h) = body_section(core, &c.gn, t_cockpit);
        let (cw, ch) = ((w * 0.52).min(l * 0.16), (h * 0.58).min(l * 0.095));
        let clen = l * lerp(0.24, 0.34, 1.0 - c.x(SQUARE) * 0.4);
        let armored_slit = c.x(SQUARE) > 0.54 || matches!(c.ethos, Ethos::Industrial | Ethos::Pirate);
        let bubble = !armored_slit && c.x(ROUND) > 0.52;
        if armored_slit {
            // Low-slung armoured Rifter-style cockpit: sloped armoured fairing, recessed glowing
            // slit visor, and a tight overhanging armoured brow (never a tall boxy brick).
            pc.parts.push(canopy(c, core, at - core.u * ch * 0.22, cw * 1.12, ch * 0.62, clen * 0.98, c.pal.hull).sharp());
            let visor = canopy(c, core, at + core.u * ch * 0.06 + core.f * clen * 0.04, cw * 0.96, ch * 0.58, clen * 0.68, c.pal.second)
                .sharp()
                .layer(
                    Layer::windows(core.u)
                        .facing(Facing::Any)
                        .band(0.24, 0.78)
                        .rows(1)
                        .pitch((cw * 0.34).max(0.14))
                        .glow(1.75)
                        .win_style(WindowStyle::Slit)
                        .win_tint(wtint)
                        .seed(l + 3.0),
                );
            pc.parts.push(visor);
            // Tight armoured brow cap.
            pc.parts.push(canopy(c, core, at + core.u * ch * 0.36 - core.f * clen * 0.04, cw * 0.92, ch * 0.24, clen * 0.76, c.pal.second).sharp());
        } else if bubble {
            // Sleek Mercantile / Collective panoramic glass blister in a metallic collar.
            pc.parts.push(canopy(c, core, at - core.u * ch * 0.22, cw * 1.16, ch * 0.72, clen * 1.08, c.pal.metal).soft());
            pc.parts.push(canopy(c, core, at + core.u * ch * 0.08, cw * 0.96, ch * 1.04, clen * 0.88, Glass).soft());
        } else {
            // Sleek multi-pane fighter canopy: sculpted coaming with glowing instrument slit,
            // faceted reflective glass, and dark metallic dorsal canopy ribs.
            pc.parts.push(
                canopy(c, core, at - core.u * ch * 0.14, cw * 1.22, ch * 0.82, clen * 1.02, c.pal.second)
                    .sharp()
                    .layer(
                        Layer::windows(core.u)
                            .facing(Facing::Any)
                            .band(0.42, 0.76)
                            .rows(1)
                            .pitch((cw * 0.32).max(0.14))
                            .glow(1.5)
                            .win_style(WindowStyle::Slit)
                            .win_tint(wtint)
                            .seed(l + 7.0),
                    ),
            );
            let glass = canopy(c, core, at + core.u * ch * 0.14, cw * 1.02, ch * 1.06, clen * 0.82, Glass);
            pc.parts.push(if c.x(FACETS) < 0.45 { glass.sharp() } else { glass.soft() });
            // Metallic canopy frame arch over the mid-glass.
            pc.parts.push(part(Shape::cuboid(cw * 0.96, ch * 0.12, clen * 0.08).at(at + core.u * ch * 0.52 - core.f * clen * 0.05), c.pal.metal).sharp());
        }
        // Aft dorsal spine fairing trailing smoothly out of the cockpit.
        let rear = at - core.f * clen * 0.62;
        pc.parts.push(part(blade(rear - core.f * l * 0.08, rear + core.f * l * 0.14, rear - core.f * l * 0.05 + core.u * ch * 0.55, rear + core.f * l * 0.04 + core.u * ch * 0.55, cw * 0.22), c.pal.hull).sharp());
        // Forward nose observation window on blunt-nosed Couriers (only when there is hull at the centreline prow).
        if c.role == Role::Courier && c.x(NOSE) > 0.4 && hit(0.06, 0.0, 1.0).is_some() {
            let (zn, wn, hn) = body_section(core, &c.gn, 0.04);
            let nose_at = core.at(vec3(0.0, sheer(c, core, 0.04) + hn * 0.08, zn));
            let obs = part(Shape::chamfered((wn * 0.56).max(l * 0.06), (hn * 0.42).max(l * 0.036), l * 0.08, l * 0.008).at(nose_at), c.pal.second)
                .sharp()
                .layer(
                    Layer::windows(core.u)
                        .facing(Facing::Toward(core.f))
                        .band(0.24, 0.76)
                        .rows(1)
                        .pitch((wn * 0.24).max(0.14))
                        .glow(1.5)
                        .win_style(WindowStyle::Panoramic)
                        .win_tint(wtint)
                        .seed(l + 43.0),
                );
            pc.parts.push(obs);
        }
    } else if !c.station {
        // Terraced command citadel: broad armoured base housing, stepped structural neck,
        // wide overhanging command deck with glowing viewport slit, and an asymmetric sensor mast.
        let tb = if c.role == Role::Hauler {
            lerp(0.18, 0.34, c.x(BULGE))
        } else {
            lerp(0.32, 0.72, c.x(SWEEP) * 0.65 + c.x(BULGE) * 0.35)
        };
        let off = if c.x(ASYM) > 0.55 { (c.x(ASYM) - 0.55) * 0.45 } else { 0.0 };
        let (_, w, h) = body_section(core, &c.gn, tb);
        let at = top(tb, w * off, 1.0);
        let (bw, bh, bl) = (w * lerp(0.38, 0.56, c.x(FLAT)), (h * lerp(0.28, 0.44, 0.5 * c.x(SQUARE) + 0.5 * c.x(FLAT))).min(l * 0.095), l * lerp(0.16, 0.25, c.x(ELONG)));
        // Lower terraced base housing seated flush into the dorsal hull.
        pc.parts.push(canopy(c, core, at - core.u * bh * 0.28, bw * 1.05, bh * 0.72, bl * 1.15, c.pal.hull).sharp());
        // Recessed structural pedestal neck.
        pc.parts.push(canopy(c, core, at + core.u * bh * 0.1, bw * 0.72, bh * 0.78, bl * 0.82, c.pal.second).sharp());
        // Overhanging command deck with lit viewport strip.
        let deck = at + core.u * bh * 0.52 + core.f * bl * 0.06;
        pc.parts.push(
            canopy(c, core, deck, bw * 1.14, bh * 0.7, bl * 0.94, c.pal.hull).layer(
                Layer::windows(Vec3::Y)
                    .facing(Facing::Side)
                    .band(0.42, 0.68)
                    .rows(1)
                    .pitch(c.window_pitch())
                    .glow(1.5)
                    .win_style(c.bridge_window_style())
                    .win_tint(wtint),
            ),
        );
        // Compact armoured roof cap + off-centre comms/sensor tower (no symmetrical "cat ears").
        let roof = deck + core.u * bh * 0.36 - core.f * bl * 0.08;
        pc.parts.push(part(Shape::chamfered(bw * 0.72, bh * 0.16, bl * 0.46, bh * 0.04).at(roof), c.pal.second).sharp());
        let mast_foot = roof + core.right() * bw * 0.22 - core.f * bl * 0.06;
        let mast_r = (l * 0.0035).max(0.025);
        pc.parts.push(part(beam(mast_foot, mast_foot + core.u * bh * 0.65, mast_r), c.pal.metal).sharp());
        pc.parts.push(part(Shape::cuboid(bw * 0.38, bh * 0.06, bl * 0.08).at(mast_foot + core.u * bh * 0.45), c.pal.second).sharp());
        pc.glows.push(glow(Blink, mast_foot + core.u * bh * 0.7, c.pal.lamp_color, 0.22 * (l / 40.0).max(1.0).sqrt()));
    }
    // Raked aft dorsal vertical stabilizer fin on angular fighters, couriers & gunships.
    if let Some((a0, b0)) = (bilateral && c.x(ROUND) < 0.48 && matches!(c.role, Role::Fighter | Role::Courier | Role::Gunship))
        .then(|| hit(0.66, 0.0, 1.0).zip(hit(0.92, 0.0, 1.0)))
        .flatten()
    {
        let (_, w, h) = body_section(core, &c.gn, 0.78);
        let fin_h = (h * lerp(0.45, 0.85, c.x(SPLAY))).min(l * 0.14);
        let a = a0 - core.u * fin_h * 0.12;
        let b = b0 - core.u * fin_h * 0.12;
        let ta = a.lerp(b, 0.55) + core.u * fin_h;
        let tb = b - core.f * l * 0.05 + core.u * fin_h * 0.88;
        pc.parts.push(part(blade(a, b, ta, tb, (w * 0.08).max(l * 0.012)), c.pal.hull).sharp());
    }
    // DECISION turrets [inferred]: Turrets come in mirrored pairs along the middle of the hull, alternating top and bottom (all on top for small ships). Their style follows the hull: domes on round genomes, boxes on square ones, wedges otherwise.
    // Guns along the dorsal and ventral lines.
    let style = if c.x(ROUND) > 0.55 { Gun::Dome } else if c.x(SQUARE) > 0.55 { Gun::Box } else { Gun::Wedge };
    let pairs = c.guns.div_ceil(2);
    for i in 0..pairs {
        let t = lerp(0.3, 0.6, (i as f32 + 0.5) / pairs.max(1) as f32);
        let (_, w, h) = body_section(core, &c.gn, t);
        let up = if i % 2 == 0 || c.small() { 1.0 } else { -1.0 };
        let r = (w.min(h) * 0.16).max(l * 0.012);
        if let Some(pos) = hit(t, w * 0.22, up).or_else(|| hit(t, w * 0.42, up)) {
            let gun = turret(c, style, pos, up, r);
            pc.parts.extend(gun.iter().cloned());
            pc.parts.extend(gun.into_iter().map(Part::mirror_x));
        }
    }
    // DECISION rings [deliberate]: The ring gene grows armoured arcs close round the waist, each held by a pylon: two at the flanks, or one per fold on radial hulls. They are lit with windows on crewed hulls.
    //   why: arcs hugging the hull look like structure; floating hoops read as decoration.
    // Ring genes on a ship grow armoured arcs hugging the waist, each held
    // by a deep pylon: two at the flanks, or one per fold on radial hulls.
    if c.x(RING) > 0.62 && !c.small() {
        let (z, w, h) = body_section(core, &c.gn, 0.5);
        // Close round the hull, like cowls, not floating hoops.
        let ro = w.max(h) * lerp(0.6, 0.82, c.x(SPREAD));
        let ri = (ro - l * 0.045).max(w.max(h) * 0.53);
        let depth = l * lerp(0.08, 0.16, c.x(BULGE));
        let centre = core.at(vec3(0.0, sheer(c, core, 0.5), z));
        let q = Quat::from_rotation_arc(Vec3::Z, core.f);
        let arcs = if c.x(SYM) > 0.62 { 3 + (c.x(SYM) > 0.82) as usize } else { 2 };
        let half = (TAU / arcs as f32) * lerp(0.18, 0.32, c.x(SPREAD));
        let segs = 4;
        for k in 0..arcs {
            let mid = TAU * k as f32 / arcs as f32 + if arcs == 2 { 0.0 } else { FRAC_PI_2 };
            for i in 0..segs {
                let a0 = mid - half + 2.0 * half * i as f32 / segs as f32;
                let p = part(Shape::ring_segment(ri, ro, depth, a0, a0 + 2.0 * half / segs as f32 * 1.01).rotate(q).at(centre), c.pal.hull);
                pc.parts.push(if c.crewed { p.layer(Layer::windows(core.f).around(centre).facing(Facing::Out).band(0.4, 0.6).rows(1).pitch(c.window_pitch()).glow(1.1)) } else { p });
            }
            let d = q * vec3(mid.cos(), mid.sin(), 0.0);
            let foot = centre + d * w.min(h) * 0.3;
            let head = centre + d * (ri + l * 0.005);
            let a = core.f * depth * 0.5;
            pc.parts.push(part(blade(foot - a * 1.2, foot + a * 1.1, head - a * 0.9, head + a * 0.9, l * 0.01), c.pal.second).sharp());
        }
    }
    // Haulers: modular freight containers strapped in structural racks along the flanks,
    // plus an industrial forward nose cab viewport so haulers read as piloted bulk freighters.
    if c.role == Role::Hauler && !c.station {
        let racks = 2 + (c.x(ELONG) > 0.55) as usize;
        for i in 0..racks {
            let t = lerp(0.28, 0.72, (i as f32 + 0.5) / racks as f32);
            let (z, w, h) = body_section(core, &c.gn, t);
            let cy = sheer(c, core, t) - h * 0.1;
            let cl = (l * 0.36 / racks as f32).min(l * 0.16);
            let cw = (w * 0.36).max(l * 0.05);
            let ch = (h * 0.52).max(l * 0.055);
            for side in [-1.0, 1.0] {
                let anchor = cast(&core_parts, core.at(vec3(0.0, cy, z)), core.right() * side);
                let pod = anchor + core.right() * side * cw * 0.42;
                let container = part(Shape::chamfered(cw, ch, cl, cw * 0.14).at(pod), c.pal.hull);
                let strap = part(Shape::cuboid(cw * 1.08, ch * 1.08, cl * 0.14).at(pod), c.pal.second).sharp();
                pc.parts.extend([container, strap]);
            }
        }
        if hit(0.06, 0.0, 1.0).is_some() {
            let (zn, wn, hn) = body_section(core, &c.gn, 0.06);
            let cab_at = core.at(vec3(0.0, sheer(c, core, 0.06) + hn * 0.16, zn));
            let cab = part(Shape::chamfered((wn * 0.68).max(l * 0.08), (hn * 0.36).max(l * 0.04), l * 0.1, l * 0.01).at(cab_at), c.pal.second)
                .sharp()
                .layer(
                    Layer::windows(core.u)
                        .facing(Facing::Side)
                        .band(0.28, 0.72)
                        .rows(1)
                        .pitch((wn * 0.22).max(0.2))
                        .glow(1.5)
                        .win_style(WindowStyle::Slit)
                        .win_tint(wtint)
                        .seed(l + 61.0),
                );
            pc.parts.push(cab);
        }
    }
    // DECISION miner-dress [deliberate]: Miners are the only role with role-specific parts: a drill for a nose and a claw either side.
    // Miners: a drill for a nose, claws either side, and a lit industrial work-cab.
    if c.role == Role::Miner && !c.station {
        let nose = core.at(vec3(0.0, 0.0, -core.len * 0.5));
        let (_, w, _) = body_section(core, &c.gn, 0.1);
        let r = (w * 0.35).max(l * 0.03);
        pc.parts.push(part(Shape::cone(10, r, l * 0.16).at(nose - Vec3::Z * l * 0.05), c.pal.metal).sharp());
        for k in [-1.0, 1.0] {
            let a = nose + vec3(k * w * 0.4, -r * 0.3, l * 0.12);
            let b = nose + vec3(k * w * 0.75, -r * 0.5, -l * 0.05);
            pc.parts.push(part(beam(a, b, r * 0.22), c.pal.second).sharp());
            pc.parts.push(part(Shape::gem(4, r * 0.3, l * 0.07, 0.3).at(b - Vec3::Z * l * 0.02), c.pal.metal).sharp());
        }
        pc.glows.push(glow(Steady, nose - Vec3::Z * l * 0.14, vec3(1.0, 0.8, 0.45), 1.2));
    }
}

// DECISION detail-clustering [deliberate]: Surface detail comes in two scales, clustered on machinery and on the aft half and top of the plated bodies. Forward armour stays clean.
//   why: big smooth plate reads against busy machinery; detail everywhere is noise.
/// Two scales of surface detail, in the hull's own palette, clustered
/// where the machinery is and mirrored on bilateral ships so detail reads
/// as engineered architecture rather than random scatter.
fn detail(c: &Ctx, parts: Vec<Part>) -> Vec<Part> {
    // Ships rely on the hull-wide aerospace plating shader rather than scattered
    // greeble boxes (which used to land awkwardly on wings and sleek armour).
    // Stations and heavy capitals keep subtle structural machinery greebles.
    if !c.station && !matches!(c.role, Role::Capital | Role::Hauler) {
        return parts;
    }
    let scale_k = if c.station { 0.85 } else { 0.35 };
    let amount = lerp(0.16, 0.95, c.x(DETAIL)) * scale_k;
    let hull_axis = if c.station { Vec3::NEG_Y } else { Vec3::Z };
    let machinery = |p: &&Part| p.mat == c.pal.second && p.soft;
    let aft = |p: &Part| c.station || p.shape.centroid().z > -c.scale * 0.10;
    // Never greeble thin blades/wings: only thick structural bodies.
    let thick_enough = |p: &Part| {
        let (lo, hi) = p.shape.points.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &q| (a.min(q), b.max(q)));
        (hi - lo).min_element() > c.scale * 0.06
    };
    let armour = |p: &&Part| p.mat == c.pal.hull && !p.soft && aft(p) && thick_enough(p) && p.layer.is_none_or(|l| l.kind != LayerKind::Windows);
    let hosts: Vec<Part> = parts.iter().filter(|p| machinery(p) || armour(p)).take(12).cloned().collect();
    let k = hosts.len();
    let coarse = (c.scale * 0.028).max(0.12);
    let fine = coarse * 0.38;
    let seed = c.rng.fork(91).next_u64().0;
    let kit = Kit::Ship(c.pal.hull, c.pal.second, c.pal.metal);
    let big = greeble_all(hosts.clone(), Greebles::new(coarse, 4.5 * amount / (coarse * coarse), seed).facing(Facing::Toward(Vec3::Y)).kit(kit));
    let small = greeble_all(hosts, Greebles::new(fine, 2.8 * amount / (fine * fine), seed ^ 7).facing(Facing::Side).axis(hull_axis).kit(kit));
    let added: Vec<Part> = big.into_iter().skip(k).take(100).chain(small.into_iter().skip(k).take(120)).collect();
    let bilateral = !c.station && c.x(SYM) <= 0.62;
    if bilateral {
        let right: Vec<Part> = added.into_iter().filter(|p| p.shape.centroid().x >= -c.scale * 0.005).collect();
        let mirrored: Vec<Part> = right.iter().filter(|p| p.shape.centroid().x > c.scale * 0.01).cloned().map(Part::mirror_x).collect();
        parts.into_iter().chain(right).chain(mirrored).collect()
    } else {
        parts.into_iter().chain(added).collect()
    }
}

/// Grow a whole hull, its core `c.scale` long.
fn hull(c: &Ctx) -> Model {
    let l = c.scale;
    // DECISION core-proportions [inferred]: The core is 1.4 to 5.5 times as long as it is wide (stations squatter), and from 0.28 to 1.6 times as tall as it is wide: flat genomes lie low, deep ones stand tall.
    let mut elong = lerp(1.4, 5.2, c.x(ELONG).powf(1.2)) * if c.station { 0.6 } else { 1.0 };
    let mut flat = lerp(0.28, 1.45, c.x(FLAT).powf(1.5));
    if !c.station {
        // Short/wide hulls read as sleek saucers or flying wings, never tall chopped-off walls.
        if elong < 2.2 {
            flat = flat.min(lerp(0.36, 0.72, (elong - 1.4) / 0.8));
        }
        match c.role {
            Role::Hauler => {
                elong = elong.clamp(1.9, 3.2);
                flat = flat.max(0.56);
            }
            Role::Courier => {
                elong = elong.clamp(1.65, 2.55);
                flat = flat.clamp(0.32, 0.56);
            }
            Role::Fighter => {
                elong = elong.clamp(1.70, 2.75);
                flat = flat.clamp(0.28, 0.54);
            }
            Role::Gunship => {
                elong = elong.clamp(1.85, 3.2);
                flat = flat.clamp(0.36, 0.68);
            }
            Role::Capital => {
                elong = elong.clamp(2.2, 4.4);
            }
            _ => {}
        }
    }
    let wid = l / elong;
    let (f, u) = if c.station { (Vec3::Y, Vec3::Z) } else { (Vec3::NEG_Z, Vec3::Y) };
    let mut g = Gen::seeded(c.rng.fork(1).next_u64().0);
    let mut budget = if c.station { 40 } else { 24 };
    // Flat genomes lie low; deep ones stand taller than they are wide.
    let core = Node { o: Vec3::ZERO, f, u, len: l, wid, hgt: wid * flat, kind: Kind::Body, depth: 0 };
    let mut pc = grow(c, &mut g, core, &mut budget);
    dress(c, &core, &mut pc);
    let m = Model::new().with_all(detail(c, pc.parts));
    pc.glows.into_iter().fold(m, Model::glow)
}

#[allow(clippy::too_many_arguments)]
fn context(gn: Genome, pal: Palette, ethos: Ethos, role: Role, _tier: u8, guns: usize, seed: u64, scale: f32, station: bool) -> Ctx {
    // DECISION crewed-ships [inferred]: Stations, capitals, haulers, miners and gunships carry hull deck windows; fighters and couriers carry cockpit + cheek/cabin viewports via `dress()`.
    let crewed = station || matches!(role, Role::Capital | Role::Hauler | Role::Miner | Role::Gunship);
    Ctx { gn, pal, ethos, role, scale, crewed, guns, rng: Rng::new(seed), station }
}

/// A station's superstructure, grown by the same rule from the owner's
/// genome: upright, radial, deeper, standing off on struts. Unliveried.
pub(super) fn superstructure(f: &Faction, seed: u64, scale: f32) -> Model {
    // DECISION station-lean [deliberate]: Stations use the owning faction's genome leaned 30% toward more symmetry, branching and depth, so they look like that faction's ships grown upright.
    // Only a light lean toward station habits: the faction's own symmetry,
    // proportions, squareness and blades still shape the silhouette.
    let gn = f.language.genome.lean(&[(SYM, 0.9), (BRANCH, 0.75), (DEPTH, 0.65)], 0.3);
    let c = context(gn, palette(f, false), f.ethos, Role::Capital, 2, 0, seed, scale, true);
    bevel_big(hull(&c), scale * 0.04, lerp(0.003, 0.012, c.x(ROUND)) * scale)
}

// DECISION bevel-budget [deliberate]: Rounded edges are spent on the biggest parts first, within a fixed budget of about 14,000 triangles per hull. Small parts stay sharp, and stubby blocks get a chamfer rather than a cushion.
//   why: bevels only show on parts big enough to catch the light.
/// Bevels only show on parts big enough to catch the light, and a rounded
/// hull costs about 35 triangles per corner. Spend a fixed budget on the
/// biggest parts first; the rest, and anything smaller than `min`, stay
/// sharp. Each bevel is at most a small fraction of its part's thinnest
/// extent, so stubby blocks get a crisp chamfer, not a cushion.
fn bevel_big(m: Model, min: f32, round: f32) -> Model {
    const BUDGET: usize = 14_000;
    let size = |p: &Part| {
        let c = p.shape.centroid();
        p.shape.points.iter().map(|q| q.distance(c)).fold(0.0, f32::max)
    };
    let mut order: Vec<(usize, f32)> = m.parts.iter().enumerate().filter(|(_, p)| p.round == 0.0).map(|(i, p)| (i, size(p))).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut spent = 0;
    let mut keep = vec![false; m.parts.len()];
    for (i, r) in order {
        let cost = 35 * m.parts[i].shape.points.len().min(16);
        if r >= min && spent + cost <= BUDGET {
            spent += cost;
            keep[i] = true;
        }
    }
    let thin = |p: &Part| {
        let (lo, hi) = p.shape.points.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &q| (a.min(q), b.max(q)));
        (hi - lo).min_element()
    };
    let parts = m
        .parts
        .into_iter()
        .enumerate()
        .map(|(i, p)| match (p.round == 0.0, keep[i]) {
            (true, true) => {
                let r = round.min(thin(&p) * 0.07);
                if r < round * 0.25 { p.sharp() } else { p.round(r) }
            }
            (true, false) => p.sharp(),
            _ => p,
        })
        .collect();
    Model { parts, ..m }
}

/// A faction's station palette: (paint, structure, trim, metal).
pub(super) fn structure_palette(f: &Faction) -> (Mat, Mat, Mat, Mat) {
    let p = palette(f, false);
    (p.hull, p.second, p.trim, p.metal)
}
