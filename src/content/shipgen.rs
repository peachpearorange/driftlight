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
//!    with the genome's facet count and squareness.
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

use super::greeble::{greeble_all, Greebles, Kit};
use crate::fp::{lerp, smoothstep};
use crate::geom::{convex_hull, Shape};
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, Facing, Glow, GlowKind::*, Layer, LayerKind, Model, Part, Wrap};
use crate::rng::{mix64, Gen, Rng};
use crate::sim::design::*;
use crate::sim::faction::Faction;
use glam::{vec2, vec3, Quat, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

// ---- palette -------------------------------------------------------------------------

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
    pub lamp: Mat,
    pub lamp_color: Vec3,
    pub engine: Mat,
    pub engine_color: Vec3,
}

/// A faction's materials, read off its genome like everything else.
pub(super) fn palette(f: &Faction, bare: bool) -> Palette {
    let g = f.language.genome;
    let x = |i| g.get(i);
    let structure = [Brushed, Titanium, Gunmetal, DarkPlate, Hull, Rust];
    let k = (x(ASYM) * 0.45 + x(SQUARE) * 0.35 + (1.0 - x(ROUND)) * 0.2).clamp(0.0, 0.999);
    let metals = [Chrome, Brushed, Gunmetal, Brass];
    let m = ((f.language.metal * 0.5 + (1.0 - x(FACETS)) * 0.5) * 3.999) as usize;
    let hot = f.language.hot_engines;
    Palette {
        hull: if bare { if x(ROUND) > 0.5 { Brushed } else { Titanium } } else { Livery(f.pattern) },
        second: structure[(k * structure.len() as f32) as usize],
        trim: Trim(f.pattern),
        metal: metals[m],
        lamp: super::structures::lamp(f.id),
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

/// The surface hit by a ray from `o` along `dir`: the farthest exit among
/// the solids containing `o`, or `o` itself.
fn cast(solids: &[Solid], o: Vec3, dir: Vec3) -> Vec3 {
    solids.iter().filter_map(|s| s.exit(o, dir)).max_by(|a, b| (*a - o).dot(dir).total_cmp(&(*b - o).dot(dir))).unwrap_or(o)
}

/// A fin: root chord `a`→`b`, tip chord `ta`→`tb`, `t` thick at the root.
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

/// The cross-section the genome draws: a superellipse sampled at `n` points.
/// Squareness runs from diamond through ellipse to box; few points facet it.
fn section_outline(gn: &Genome, w: f32, h: f32) -> Vec<Vec2> {
    let n = 4 + 2 * (gn.get(FACETS) * 6.0).round() as usize;
    let e = lerp(1.1, 7.0, gn.get(SQUARE).powf(1.4));
    // Faceted hulls sit on a flat rather than a point.
    let phase = PI / n as f32;
    (0..n)
        .map(|i| {
            let t = TAU * i as f32 / n as f32 + phase;
            let (c, s) = (t.cos(), t.sin());
            let k = 2.0 / e;
            vec2(w * 0.5 * c.signum() * c.abs().powf(k), h * 0.5 * s.signum() * s.abs().powf(k))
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

/// Width factor along a body, nose (t = 0) to tail (t = 1).
fn taper(gn: &Genome, t: f32) -> f32 {
    let nose = lerp(0.04, 0.85, gn.get(NOSE).powf(1.3));
    let tail = lerp(0.45, 1.0, gn.get(TAIL));
    let bulge = lerp(0.3, 0.7, gn.get(BULGE));
    if t < bulge {
        lerp(nose, 1.0, smoothstep(0.0, 1.0, (t / bulge).sqrt()))
    } else {
        lerp(1.0, tail, smoothstep(0.0, 1.0, (t - bulge) / (1.0 - bulge)))
    }
}

/// Where the lofted sections of a body sit.
const STATIONS: [f32; 6] = [0.0, 0.1, 0.3, 0.55, 0.82, 1.0];

/// A body's section at `t`: (local z, width, height).
fn body_section(n: &Node, gn: &Genome, t: f32) -> (f32, f32, f32) {
    let k = taper(gn, t);
    (-n.len * 0.5 + t * n.len, n.wid * k, n.hgt * k.powf(0.8))
}

// ---- the context ---------------------------------------------------------------------

struct Ctx {
    gn: Genome,
    pal: Palette,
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
        if self.station { 1.3 } else { (self.scale * 0.02).clamp(0.3, 0.7) }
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

/// Loft a body: five segments, seam collars between them, a paint band.
fn body(c: &Ctx, n: &Node, core: bool) -> (Vec<Part>, Vec<Solid>) {
    let rings: Vec<Vec<Vec3>> = STATIONS
        .iter()
        .map(|&t| {
            let (z, w, h) = body_section(n, &c.gn, t);
            section_outline(&c.gn, w.max(0.02), h.max(0.02)).into_iter().map(|p| n.at(vec3(p.x, p.y, z))).collect()
        })
        .collect();
    let smooth = c.x(FACETS) > 0.6 && c.x(ROUND) > 0.45;
    let big = core || n.len > c.scale * 0.35;
    let stripe = c.x(ROUND) > 0.5;
    let mut parts: Vec<Part> = rings
        .windows(2)
        .enumerate()
        .map(|(i, r)| {
            let p = part(Shape::from_points(r[0].iter().chain(&r[1]).copied().collect::<Vec<_>>()), c.pal.hull);
            let p = if smooth { p.soft() } else { p };
            match i {
                // A nose band in the trim colour...
                0 if !stripe => p.layer(Layer::paint(n.f).band(0.0, 0.55)),
                2 if big && c.crewed => p.layer(Layer::windows(n.u).facing(Facing::Side).band(0.42, 0.62).rows(1 + (n.hgt > c.scale * 0.2) as u32).pitch(c.window_pitch()).glow(2.2).seed(n.o.length())),
                // ...or a double racing stripe on rounder hulls.
                1..=3 if stripe => p.layer(Layer::paint(n.u).facing(Facing::Side).band(0.3, 0.42).rows(2)),
                _ => p,
            }
        })
        .collect();
    let solids: Vec<Solid> = parts.iter().map(|p| Solid::of(&p.shape)).collect();
    // Seam collars: a thin proud band at the joints, in the structural material.
    if big || c.x(DETAIL) > 0.5 {
        for (k, &t) in STATIONS.iter().enumerate().skip(2).take(3) {
            let (z, w, h) = body_section(n, &c.gn, t);
            let th = c.scale * 0.006;
            let ring: Vec<Vec3> = section_outline(&c.gn, w * 1.035 + th, h * 1.035 + th).into_iter().flat_map(|p| [n.at(vec3(p.x, p.y, z - th)), n.at(vec3(p.x, p.y, z + th))]).collect();
            let p = part(Shape::from_points(ring), if k == 3 && c.x(DETAIL) < 0.4 { c.pal.trim } else { c.pal.second });
            let p = if smooth { p.soft() } else { p.sharp() };
            // The aft collar of a big body carries a ring of running lights.
            parts.push(if k == 4 && big { p.layer(Layer::strip(c.pal.lamp, n.f).band(0.1, 0.9).pitch((c.scale * 0.03).max(0.4)).glow(3.0)) } else { p });
        }
    }
    (parts, solids)
}

/// A blade from its root out to the tip, chord running aft, tip in trim.
fn blade_part(c: &Ctx, n: &Node) -> Part {
    // The chord runs aft along the ship (down, on a station), square to the span.
    let back = if c.station { Vec3::NEG_Y } else { Vec3::Z };
    let aft = (back - n.f * back.dot(n.f)).normalize_or_zero();
    let aft = if aft == Vec3::ZERO { n.right() } else { aft };
    let root = n.o - n.f * n.len * 0.5;
    let sweep = n.len * lerp(0.05, 0.9, c.x(SWEEP));
    let tip_chord = lerp(0.25, 0.8, c.x(TAIL));
    let a = root - aft * n.wid * 0.5;
    let b = root + aft * n.wid * 0.5;
    let ta = root + n.f * n.len + aft * (sweep - n.wid * tip_chord * 0.5);
    let tb = ta + aft * n.wid * tip_chord;
    let p = part(blade(a, b, ta, tb, n.hgt * 0.5), c.pal.hull).layer(Layer::paint(n.f).band(0.82, 1.0));
    if c.x(ROUND) > 0.6 { p.soft() } else { p }
}

/// Engines on the aft cap of a body.
fn engines(c: &Ctx, n: &Node, count: usize) -> Piece {
    let (z, w, h) = body_section(n, &c.gn, 1.0);
    let (w, h) = (w.max(n.wid * 0.35), h.max(n.hgt * 0.35));
    let mut pc = Piece::default();
    let block = Shape::from_points(section_outline(&c.gn, w * 0.92, h * 0.92).into_iter().flat_map(|p| [n.at(vec3(p.x, p.y, z - n.len * 0.02)), n.at(vec3(p.x * 0.9, p.y * 0.9, z + n.len * 0.05))]).collect::<Vec<_>>());
    pc.parts.push(part(block, c.pal.second));
    let wide = w > h * 1.4;
    let r = if wide { (w / (count as f32 * 2.3)).min(h * 0.38) } else { (h / (count as f32 * 2.3)).min(w * 0.38) };
    let aft = -n.f;
    let q = Quat::from_rotation_arc(Vec3::Z, aft);
    for i in 0..count {
        let off = (i as f32 - (count as f32 - 1.0) * 0.5) * r * 2.3;
        let at = n.at(if wide { vec3(off, 0.0, z + n.len * 0.05) } else { vec3(0.0, off, z + n.len * 0.05) });
        let sides = if r > 1.0 { 16 } else { 10 };
        pc.parts.push(part(Shape::frustum(sides, r * 0.8, r, r * 1.1).rotate(q).at(at + aft * r * 0.5), c.pal.metal).round(r * 0.1));
        pc.parts.push(part(Shape::cylinder(sides, r * 0.78, r * 0.08).rotate(q).at(at + aft * r * 1.02), c.pal.engine));
        pc.glows.push(glow(Engine, at + aft * r * 1.4, c.pal.engine_color, r * 3.4));
    }
    pc
}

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
    let solids = match n.kind {
        Kind::Body => {
            let (parts, solids) = body(c, &n, core);
            pc.parts.extend(parts);
            // Bodies running fore-and-aft carry engines: the core and big pods.
            let aft_facing = !c.station && n.f.dot(Vec3::NEG_Z) > 0.9;
            if aft_facing && (core || n.len > c.scale * 0.3) {
                pc.add(engines(c, &n, if core { engine_count(c) } else { 1 }));
            }
            solids
        }
        Kind::Blade => {
            let p = blade_part(c, &n);
            let tip = n.o + n.f * n.len * 0.5;
            pc.glows.push(glow(Blink, tip, if tip.x < 0.0 { vec3(1.0, 0.2, 0.18) } else { vec3(0.2, 1.0, 0.4) }, 0.8 * (c.scale / 20.0).max(1.0)));
            let s = Solid::of(&p.shape);
            pc.parts.push(p);
            vec![s]
        }
    };
    let max_depth = 1 + (c.x(DEPTH) * 2.4) as u8 + c.station as u8;
    if n.depth >= max_depth || *budget == 0 {
        return pc;
    }
    // How many sites: the branch gene, thinning with depth.
    let base = (c.x(BRANCH) * 3.2 + 0.4).floor();
    let sites = (base * (1.0 - 0.4 * n.depth as f32)).round().max(if core { 1.0 } else { 0.0 }) as usize;
    let radial = core && c.x(SYM) > 0.62;
    let fold = if radial { 3 + (c.x(SYM) > 0.82) as usize + c.station as usize } else { 2 };
    for s in 0..sites {
        if *budget == 0 {
            break;
        }
        // Where: along the body, leaning aft with the sweep gene.
        let t = match n.kind {
            Kind::Body => lerp(0.25, 0.85, (g.f32() * 0.55 + c.x(SWEEP) * 0.45).clamp(0.0, 1.0)),
            Kind::Blade => 0.92,
        };
        // Around: sides mostly, the odd dorsal or ventral site.
        let theta = if radial { s as f32 * 0.6 } else { *g.pick(&[0.0, 0.0, 0.0, 0.5, -0.5, FRAC_PI_2, -FRAC_PI_2]) };
        let on_plane = !radial && (theta.abs() - FRAC_PI_2).abs() < 0.01;
        let blade = g.f32() < c.x(SPLAY).powf(0.8) && n.kind == Kind::Body;
        let (centre, out) = match n.kind {
            Kind::Body => {
                let (z, _, _) = body_section(&n, &c.gn, t);
                let o = n.at(vec3(0.0, 0.0, z));
                let d = (n.right() * theta.cos() + n.u * theta.sin()).normalize();
                (cast(&solids, o, d), d)
            }
            Kind::Blade => (n.o + n.f * n.len * 0.42, n.f),
        };
        let decay = lerp(0.3, 0.58, c.x(DECAY)) * g.range(0.85, 1.1);
        let child = if blade {
            // Blades stay slender: a modest chord, a span scaled to the body.
            // Dorsal and ventral blades scale with the body's height, side ones with its width.
            let reach = if out.dot(n.u).abs() > 0.7 { n.hgt * 1.2 } else { n.wid.max(n.hgt) };
            let span = reach * lerp(0.6, 1.4, c.x(DECAY)) * g.range(0.85, 1.15) * if c.small() { 1.5 } else { 1.0 };
            let chord = (n.len * decay * lerp(0.45, 0.7, 1.0 - c.x(SWEEP) * 0.5)).min(span * 1.3);
            let thick = chord * lerp(0.04, 0.09, c.x(SQUARE));
            let u = n.f.cross(out).normalize_or_zero();
            let u = if u == Vec3::ZERO { n.u } else if u.dot(n.u) < 0.0 { -u } else { u };
            Node { o: centre - out * n.wid * 0.04 + out * span * 0.5, f: out, u, len: span, wid: chord, hgt: thick, kind: Kind::Blade, depth: n.depth + 1 }
        } else {
            // Pods run parallel to the ship; blade tips carry them too.
            let ship_f = if c.station { Vec3::Y } else { Vec3::NEG_Z };
            let len = if n.kind == Kind::Blade { n.wid * 1.6 } else { n.len * decay };
            let elong = lerp(2.0, 6.0, c.x(ELONG));
            let wid = len / elong * g.range(0.9, 1.1);
            let hgt = wid * lerp(0.7, 1.0, c.x(FLAT));
            let stand = if c.x(SPREAD) > 0.45 { c.x(SPREAD) * n.wid.max(n.hgt) * 0.9 } else { 0.0 };
            let r = if out.dot(n.u).abs() > 0.7 { hgt } else { wid } * 0.5;
            let aft = -ship_f * n.len * c.x(SWEEP) * 0.15;
            Node { o: centre + out * (r * 0.55 + stand) + aft, f: ship_f, u: if c.station { Vec3::Z } else { Vec3::Y }, len, wid, hgt, kind: Kind::Body, depth: n.depth + 1 }
        };
        *budget = budget.saturating_sub(if radial { fold } else if on_plane { 1 } else { 2 });
        let mut sub = grow(c, g, child, budget);
        // Struts to children that stand off the hull.
        if child.kind == Kind::Body {
            let foot = centre - out * c.scale * 0.01;
            let head = child.o - out * child.wid.min(child.hgt) * 0.3;
            if foot.distance(head) > child.wid * 0.6 {
                let r = (child.wid * 0.1).max(c.scale * 0.006);
                for k in [-0.25, 0.25] {
                    let along = child.f * child.len * k;
                    sub.parts.push(part(beam(foot + along * 0.6, head + along, r), c.pal.second).sharp());
                }
            }
        }
        // Symmetry: radial copies round the core, or a mirror image.
        if radial {
            for k in 0..fold {
                let q = Quat::from_axis_angle(n.f, TAU * k as f32 / fold as f32);
                pc.add(sub.rotate(q, n.o));
            }
        } else if on_plane || n.o.x.abs() > 1e-3 {
            pc.add(sub);
        } else {
            // Lopsided builders sometimes leave the mirror image off.
            let lopsided = g.f32() < c.x(ASYM).powi(2) * 0.6;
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

/// A turret on a surface facing `up` (+1 top, -1 belly).
fn turret(c: &Ctx, style: Gun, at: Vec3, up: f32, r: f32) -> Vec<Part> {
    let base = match style {
        Gun::Dome => part(Shape::sphere(24, r).scale(vec3(1.0, 0.55, 1.0)).at(at), c.pal.second).smooth(),
        Gun::Box => part(Shape::chamfered(r * 1.7, r * 0.9, r * 1.9, r * 0.25).at(at + vec3(0.0, up * r * 0.4, 0.0)), c.pal.second),
        Gun::Wedge => part(Shape::wedge(r * 1.8, r * 0.8, r * 2.2, r * 0.3).at(at + vec3(0.0, up * r * 0.35, 0.0)), c.pal.second).sharp(),
    };
    let y = at.y + up * r * 0.4;
    let len = r * 2.6;
    let barrels = (0..2).map(|b| part(Shape::cylinder(6, r * 0.12, len).at_xyz(at.x + (b as f32 - 0.5) * r * 0.5, y, at.z - len * 0.5), c.pal.metal).sharp());
    std::iter::once(base).chain(barrels).collect()
}

/// Cockpit or bridge, guns, a ring, mining gear.
fn dress(c: &Ctx, core: &Node, pc: &mut Piece) {
    let core_parts: Vec<Solid> = pc.parts.iter().take(STATIONS.len() - 1).map(|p| Solid::of(&p.shape)).collect();
    let top = |t: f32, x: f32, up: f32| {
        let (z, _, _) = body_section(core, &c.gn, t);
        cast(&core_parts, core.at(vec3(x, 0.0, z)), core.u * up)
    };
    let l = c.scale;
    if c.small() {
        let at = top(0.28, 0.0, 1.0);
        let (_, w, _) = body_section(core, &c.gn, 0.28);
        let cw = (w * 0.45).min(l * 0.12);
        let can = part(Shape::teardrop(24, cw * 0.5, l * 0.22).scale(vec3(1.0, 0.7, 1.0)).at(at - core.u * cw * 0.1), Glass);
        pc.parts.push(if c.x(FACETS) < 0.4 { can.sharp() } else { can.smooth() });
    } else if !c.station {
        // A bridge: a stepped block in the hull's own section, glazed.
        let at = top(0.68, 0.0, 1.0);
        let (_, w, h) = body_section(core, &c.gn, 0.68);
        let (bw, bh, bl) = (w * 0.38, h * 0.32, l * 0.13);
        let tower = Shape::from_points(section_outline(&c.gn, bw, bh).into_iter().flat_map(|p| [vec3(p.x, p.y + bh * 0.5, -bl * 0.5), vec3(p.x * 0.8, p.y * 0.8 + bh * 0.4, bl * 0.5)]).collect::<Vec<_>>());
        pc.parts.push(part(tower.at(at - core.u * bh * 0.15), c.pal.hull).layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.45, 0.8).rows(1).pitch(c.window_pitch()).glow(2.4)));
        pc.parts.push(part(Shape::cylinder(6, l * 0.004 + 0.03, bh * 1.6).rot_x(FRAC_PI_2).at(at + core.u * bh * 1.4 + Vec3::Z * bl * 0.2), c.pal.metal).sharp());
        pc.glows.push(glow(Blink, at + core.u * bh * 2.2 + Vec3::Z * bl * 0.2, c.pal.lamp_color, 0.7));
    }
    // Guns along the dorsal and ventral lines.
    let style = if c.x(ROUND) > 0.55 { Gun::Dome } else if c.x(SQUARE) > 0.55 { Gun::Box } else { Gun::Wedge };
    let pairs = c.guns.div_ceil(2);
    for i in 0..pairs {
        let t = lerp(0.3, 0.6, (i as f32 + 0.5) / pairs.max(1) as f32);
        let (_, w, h) = body_section(core, &c.gn, t);
        let up = if i % 2 == 0 || c.small() { 1.0 } else { -1.0 };
        let r = (w.min(h) * 0.16).max(l * 0.012);
        let gun = turret(c, style, top(t, w * 0.22, up), up, r);
        pc.parts.extend(gun.iter().cloned());
        pc.parts.extend(gun.into_iter().map(Part::mirror_x));
    }
    // A field ring round the waist.
    if c.x(RING) > 0.62 && !c.small() {
        let (z, w, h) = body_section(core, &c.gn, 0.5);
        let ro = w.max(h) * lerp(0.75, 1.4, c.x(SPREAD));
        let ri = ro - l * 0.03;
        let centre = core.at(vec3(0.0, 0.0, z));
        let q = Quat::from_rotation_arc(Vec3::Z, core.f);
        for i in 0..20 {
            let a0 = i as f32 / 20.0 * TAU;
            let p = part(Shape::ring_segment(ri, ro, l * 0.035, a0, a0 + TAU / 20.0 * 1.01).rotate(q).at(centre), if i % 5 == 0 { c.pal.trim } else { c.pal.hull });
            pc.parts.push(if c.crewed { p.layer(Layer::windows(core.f).around(centre).facing(Facing::Out).band(0.25, 0.75).rows(1).pitch(c.window_pitch()).glow(2.2)) } else { p });
        }
        for k in 0..3 {
            let a = k as f32 / 3.0 * TAU + FRAC_PI_2;
            let d = q * vec3(a.cos(), a.sin(), 0.0);
            pc.parts.push(part(beam(centre + d * w.min(h) * 0.3, centre + d * ri, l * 0.008), c.pal.second).sharp());
        }
    }
    // Miners: a drill for a nose and claws either side.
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

/// Two scales of surface detail on the big painted bodies: plates and boxes
/// that read from across the room, and fine conduits, vents and blisters
/// that only resolve up close.
fn detail(c: &Ctx, parts: Vec<Part>) -> Vec<Part> {
    let amount = lerp(0.15, 1.0, c.x(DETAIL));
    let hosts: Vec<Part> = parts.iter().filter(|p| p.mat == c.pal.hull && p.layer.is_none_or(|l| l.kind != LayerKind::Windows)).take(10).cloned().collect();
    let k = hosts.len();
    let coarse = (c.scale * 0.03).max(0.14);
    let fine = coarse * 0.38;
    let seed = c.rng.fork(91).next_u64().0;
    let kit = Kit::Ship(c.pal.hull);
    let big = greeble_all(hosts.clone(), Greebles::new(coarse, 5.0 * amount / (coarse * coarse), seed).facing(Facing::Toward(Vec3::Y)).kit(kit));
    let small = greeble_all(hosts, Greebles::new(fine, 3.0 * amount / (fine * fine), seed ^ 7).facing(Facing::Side).kit(kit));
    // `greeble_all` hands back the hosts first; keep only the new bits.
    parts.into_iter().chain(big.into_iter().skip(k).take(160)).chain(small.into_iter().skip(k).take(220)).collect()
}

/// Grow a whole hull, its core `c.scale` long.
fn hull(c: &Ctx) -> Model {
    let l = c.scale;
    let elong = lerp(1.4, 5.5, c.x(ELONG).powf(1.2)) * if c.station { 0.6 } else { 1.0 };
    let wid = l / elong;
    let (f, u) = if c.station { (Vec3::Y, Vec3::Z) } else { (Vec3::NEG_Z, Vec3::Y) };
    let core = Node { o: Vec3::ZERO, f, u, len: l, wid, hgt: wid * lerp(0.28, 1.0, c.x(FLAT)), kind: Kind::Body, depth: 0 };
    let mut g = Gen::seeded(c.rng.fork(1).next_u64().0);
    let mut budget = if c.station { 40 } else { 26 };
    let mut pc = grow(c, &mut g, core, &mut budget);
    dress(c, &core, &mut pc);
    let m = Model::new().with_all(detail(c, pc.parts));
    pc.glows.into_iter().fold(m, Model::glow)
}

#[allow(clippy::too_many_arguments)]
fn context(gn: Genome, pal: Palette, role: Role, tier: u8, guns: usize, seed: u64, scale: f32, station: bool) -> Ctx {
    let crewed = station || matches!(role, Role::Capital | Role::Hauler) || (role == Role::Gunship && tier > 0);
    Ctx { gn, pal, role, scale, crewed, guns, rng: Rng::new(seed), station }
}

/// The model for a design. Pure and deterministic.
pub fn design(key: DesignKey) -> Model {
    let d = Design::of(key);
    let f = Faction::of(key.faction);
    let pal = palette(&f, d.has(Motif::Chrome) && f.language.metal > 0.35);
    let seed = mix64(key.seed as u64 ^ 0x5419_9e11 ^ (key.faction.0 as u64) << 40);
    // Grow once to measure, then again at the size that fits the hull radius.
    let guns = d.hull.high as usize;
    let first = hull(&context(d.genome, pal, key.role, key.tier, guns, seed, 2.0 * d.hull.radius, false));
    let k = (d.hull.radius * 1.05 / first.radius().max(0.1)).clamp(0.4, 1.6);
    let c = context(d.genome, pal, key.role, key.tier, guns, seed, 2.0 * d.hull.radius * k, false);
    let round = lerp(0.0015, 0.012, c.x(ROUND)) * c.scale;
    bevel_big(hull(&c), c.scale * 0.05).rounded(round).liveried(f.paint, f.trim)
}

/// A station's superstructure, grown by the same rule from the owner's
/// genome: upright, radial, deeper, standing off on struts. Unliveried.
pub(super) fn superstructure(f: &Faction, seed: u64, scale: f32) -> Model {
    let gn = f.language.genome.lean(&[(SYM, 0.95), (SPREAD, 0.6), (BRANCH, 0.75), (DEPTH, 0.6), (DECAY, 0.5), (ELONG, 0.35)], 0.55);
    let c = context(gn, palette(f, false), Role::Capital, 2, 0, seed, scale, true);
    bevel_big(hull(&c), scale * 0.04).rounded(lerp(0.003, 0.012, c.x(ROUND)) * scale)
}

/// Bevels only show on parts big enough to catch the light: keep the small
/// ones (struts, fittings) sharp and their triangle counts low.
fn bevel_big(m: Model, min: f32) -> Model {
    let parts = m
        .parts
        .into_iter()
        .map(|p| {
            if p.round != 0.0 {
                return p;
            }
            let c = p.shape.centroid();
            let r = p.shape.points.iter().map(|q| q.distance(c)).fold(0.0, f32::max);
            if r < min { p.sharp() } else { p }
        })
        .collect();
    Model { parts, ..m }
}

/// A faction's station palette: (paint, structure, trim, metal).
pub(super) fn structure_palette(f: &Faction) -> (Mat, Mat, Mat, Mat) {
    let p = palette(f, false);
    (p.hull, p.second, p.trim, p.metal)
}
