//! Models: a collection of convex hulls, each with one material, optionally
//! riding a bone of a skeleton.
//!
//! Models are plain values assembled declaratively:
//!
//! ```ignore
//! Model::new()
//!     .with(part(Shape::cylinder(8, 1.0, 6.0).taper(0.4), Mat::Livery(k)))
//!     .symmetric([part(Shape::wedge(4.0, 0.3, 3.0, 0.1).at_xyz(2.5, 0.0, 1.0), Mat::Trim(k))])
//!     .liveried(paint, trim)
//! ```

use super::materials::Mat;
use crate::geom::Shape;
use glam::{Vec3, Vec4};
use std::rc::Rc;

/// A spatial colour field sampled per face: rgb tint and `a` = wetness
/// (0 = as authored, 1 = mirror-smooth). Lets one hull carry continents.
pub type Field = Rc<dyn Fn(Vec3) -> Vec4>;

// DECISION convex-parts [deliberate]: Every model is a list of convex hulls, each with one material and riding one bone. Shapes are point clouds whose surface is their convex hull.
//   why: one robust primitive composes into anything, models stay plain values, and convex parts make rigid skinning, bevels and ray casts simple.
#[derive(Clone)]
pub struct Part {
    pub shape: Shape,
    pub mat: Mat,
    pub bone: u8,
    pub field: Option<Field>,
    pub uv_scale: f32,
    /// Edge rounding radius (0 = model default, < 0 = sharp facets).
    pub round: f32,
    /// Shade with radial normals (for spheres and domes).
    pub smooth: bool,
    /// Shade with normals averaged across neighbouring faces (rocks).
    pub soft: bool,
    /// A second material confined to a band of the part (windows, trim, lights).
    pub layer: Option<Layer>,
    /// Atmosphere: rim-light colour and strength (planets).
    pub atmosphere: Option<(Vec3, f32)>,
    /// Paint colours (sRGB) for livery materials: (main, secondary).
    pub paint: Option<(Vec3, Vec3)>,
    /// Shade of the main paint on this part (colour blocking: a darker
    /// belly, a lighter deck).
    pub tone: f32,
    /// Rim this part's upward faces with a band of the secondary colour
    /// that follows each face's outline.
    pub accent: bool,
    /// A hand-built surface instead of the convex hull (concave things:
    /// rocks with craters). `shape` then holds its vertices.
    pub mesh: Option<Rc<Mesh>>,
}

/// An indexed triangle mesh with smooth normals and baked occlusion.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub verts: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub tris: Vec<[u32; 3]>,
    /// Per vertex: 1 open, lower in hollows.
    pub ao: Vec<f32>,
    /// Shade as procedural rock instead of the material's texture.
    pub rock: Option<RockLook>,
    /// Optional per-triangle material override (for single-manifold multi-material hulls).
    pub tri_mat: Vec<Mat>,
    /// Optional per-triangle flag: true when holistic hull windows are allowed on this face.
    pub tri_win: Vec<bool>,
}

// DECISION procedural-rock [deliberate]: Asteroids aren't textured at all: the shader works their surface out from 3D noise at each point of the model (grain, pits, bumps and ore veins), with as many octaves as the pixel can show, so there are no seams, no stretched texels and more detail the closer you get.
//   why: the player found the textured rocks awful up close: the texture tore along projection seams and its texels showed as blocks.
/// Colours and finish of a procedurally shaded rock.
#[derive(Clone, Copy, Debug, Default)]
pub struct RockLook {
    /// Rock and vein albedo (sRGB).
    pub base: Vec3,
    pub vein: Vec3,
    /// How much of the surface is vein, 0 to 1.
    pub veins: f32,
    /// Vein metalness, and its glow.
    pub metal: f32,
    pub emit: f32,
    /// Base roughness of the rock.
    pub rough: f32,
    pub seed: f32,
    /// Noise coordinates per model unit (1 for a unit-radius rock; a
    /// cluster of small rocks in metres uses about 1/size).
    pub noise: f32,
}

pub fn part(shape: Shape, mat: Mat) -> Part {
    Part { shape, mat, bone: 0, field: None, uv_scale: 1.0, round: 0.0, smooth: false, soft: false, layer: None, atmosphere: None, paint: None, tone: 1.0, accent: false, mesh: None }
}

// DECISION mesh-parts [deliberate]: Besides convex hulls, a part can carry its own indexed mesh (used for asteroids). It shades with its own smooth normals and occlusion, and shares vertices between triangles that project their texture the same way.
//   why: hulls can't be concave, so rocks were faceted potatoes with no craters or hollows; up close they looked bad.
pub fn mesh_part(mesh: Mesh, mat: Mat) -> Part {
    Part { mesh: Some(Rc::new(mesh.clone())), ..part(Shape::from_points(mesh.verts), mat) }
}

// ---- layered materials ------------------------------------------------------------

/// How a layer paints its band.
// DECISION placement-layers [deliberate]: A part can carry one layer: a second material (overlay, lit windows, light strip or trim paint) confined by a rule: an axis, a band along it, which faces qualify, and whether spacing runs straight or around an axis.
//   why: windows land on walls and trim on bands without hand-placing them, and panes keep their pitch around rings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayerKind {
    /// The layer material replaces the base inside the band.
    Overlay,
    /// Procedural rows of window panes, lit in clusters that flicker slowly.
    Windows,
    /// A dashed emissive line (dash period = `pitch`).
    Strip,
    /// Livery parts only: the band takes the part's secondary paint — a
    /// stripe, a nose band or a two-tone belly. `rows` > 1 splits it into
    /// that many stripes.
    Paint,
}

/// Which faces of a part a layer may land on, judged per face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Facing {
    Any,
    /// Faces running along the band axis (walls, not end caps).
    Side,
    /// End caps (faces looking along the axis).
    Caps,
    /// Faces looking away from the axis line.
    Out,
    /// Faces looking towards the axis line (the inside of a ring).
    In,
    /// Faces looking within 60° of a model-space direction.
    Toward(Vec3),
}

impl Facing {
    /// Does a face with normal `n` at `centre` qualify? `axis` and `origin`
    /// define the axis line that "out" and "in" are measured from.
    pub fn accepts(self, n: Vec3, centre: Vec3, axis: Vec3, origin: Vec3) -> bool {
        let out = || {
            let d = centre - origin;
            n.dot((d - axis * d.dot(axis)).normalize_or_zero())
        };
        match self {
            Facing::Any => true,
            Facing::Side => n.dot(axis).abs() < 0.5,
            Facing::Caps => n.dot(axis).abs() >= 0.5,
            Facing::Out => out() > 0.5,
            Facing::In => out() < -0.5,
            Facing::Toward(d) => n.dot(d.normalize_or_zero()) > 0.5,
        }
    }
}

/// How the along-band coordinate is measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wrap {
    /// Straight across each face.
    Planar,
    /// Arc length around the axis through this model-space point — panes
    /// keep a constant pitch all the way round a cylinder or ring.
    Around(Vec3),
}

/// Visual style for procedural window layers (`LayerKind::Windows`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowStyle {
    /// Classic spaced cabin / deck portholes.
    Porthole = 0,
    /// Wide horizontal armoured slit viewports with heavy mullions (Rifter / gunship).
    Slit = 1,
    /// Continuous multi-pane command bridge strip.
    Panoramic = 2,
    /// Tall narrow observation windows (liners / organic hulls).
    Tall = 3,
}

/// Interior illumination palette for procedural windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowTint {
    /// Warm amber and cool white mix (stations, capitals).
    Mixed = 0,
    /// Warm industrial amber/orange (pirate, industrial, Rifter-style).
    Amber = 1,
    /// Crisp warm-white / gold (mercantile, civic).
    WarmWhite = 2,
    /// Hi-tech cyan / ice-blue (military, collective).
    Cyan = 3,
}

/// A placement rule plus a material: "rows of windows on the outer wall,
/// in the middle 60% of its height, away from the seams".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub kind: LayerKind,
    pub mat: Mat,
    /// Band axis in model space; `band` is measured along it across the part.
    pub axis: Vec3,
    /// (lo, hi) as fractions of the part's extent along `axis`.
    pub band: (f32, f32),
    pub rows: u32,
    /// Window / dash spacing in model units.
    pub pitch: f32,
    pub facing: Facing,
    pub wrap: Wrap,
    /// Emission strength (HDR).
    pub glow: f32,
    pub seed: f32,
    pub win_style: WindowStyle,
    pub win_tint: WindowTint,
}

impl Layer {
    fn new(kind: LayerKind, mat: Mat, axis: Vec3) -> Layer {
        Layer {
            kind,
            mat,
            axis: axis.normalize_or_zero(),
            band: (0.0, 1.0),
            rows: 1,
            pitch: 4.0,
            facing: Facing::Side,
            wrap: Wrap::Planar,
            glow: 3.0,
            seed: 0.0,
            win_style: WindowStyle::Porthole,
            win_tint: WindowTint::Mixed,
        }
    }
    pub fn windows(axis: Vec3) -> Layer {
        Layer::new(LayerKind::Windows, Mat::Plate, axis)
    }
    pub fn overlay(mat: Mat, axis: Vec3) -> Layer {
        Layer { glow: 0.0, ..Layer::new(LayerKind::Overlay, mat, axis) }
    }
    /// A band in the part's trim colour (see [`LayerKind::Paint`]).
    pub fn paint(axis: Vec3) -> Layer {
        Layer { glow: 0.0, facing: Facing::Any, ..Layer::new(LayerKind::Paint, Mat::Plate, axis) }
    }
    pub fn strip(mat: Mat, axis: Vec3) -> Layer {
        Layer { pitch: 6.0, glow: 4.0, ..Layer::new(LayerKind::Strip, mat, axis) }
    }
    pub fn band(self, lo: f32, hi: f32) -> Layer {
        Layer { band: (lo, hi), ..self }
    }
    pub fn rows(self, rows: u32) -> Layer {
        Layer { rows, ..self }
    }
    pub fn pitch(self, pitch: f32) -> Layer {
        Layer { pitch, ..self }
    }
    pub fn facing(self, facing: Facing) -> Layer {
        Layer { facing, ..self }
    }
    pub fn around(self, origin: Vec3) -> Layer {
        Layer { wrap: Wrap::Around(origin), ..self }
    }
    pub fn glow(self, glow: f32) -> Layer {
        Layer { glow, ..self }
    }
    pub fn seed(self, seed: f32) -> Layer {
        Layer { seed, ..self }
    }
    pub fn win_style(self, win_style: WindowStyle) -> Layer {
        Layer { win_style, ..self }
    }
    pub fn win_tint(self, win_tint: WindowTint) -> Layer {
        Layer { win_tint, ..self }
    }
    pub fn mirror_x(self) -> Layer {
        let m = |v: Vec3| v * Vec3::new(-1.0, 1.0, 1.0);
        let facing = if let Facing::Toward(d) = self.facing { Facing::Toward(m(d)) } else { self.facing };
        let wrap = if let Wrap::Around(o) = self.wrap { Wrap::Around(m(o)) } else { self.wrap };
        Layer { axis: m(self.axis), facing, wrap, ..self }
    }
}

impl Part {
    pub fn on(self, bone: u8) -> Part {
        Part { bone, ..self }
    }
    pub fn field(self, f: impl Fn(Vec3) -> Vec4 + 'static) -> Part {
        Part { field: Some(Rc::new(f)), ..self }
    }
    pub fn uv(self, s: f32) -> Part {
        Part { uv_scale: s, ..self }
    }
    pub fn round(self, r: f32) -> Part {
        Part { round: r, ..self }
    }
    /// Keep facets sharp even when the model is rounded wholesale.
    pub fn sharp(self) -> Part {
        Part { round: -1.0, ..self }
    }
    /// Smooth radial shading, no bevel.
    pub fn smooth(self) -> Part {
        Part { round: -1.0, smooth: true, ..self }
    }
    /// Faceted geometry, soft shading: each corner takes the area-weighted
    /// average of the faces that meet there.
    pub fn soft(self) -> Part {
        Part { round: -1.0, soft: true, ..self }
    }
    pub fn mirror_x(self) -> Part {
        Part { shape: self.shape.mirror_x(), layer: self.layer.map(Layer::mirror_x), ..self }
    }
    pub fn atmosphere(self, colour: Vec3, strength: f32) -> Part {
        Part { atmosphere: Some((colour, strength)), ..self }
    }
    /// Explicit paint colours for a livery part.
    pub fn paint(self, main: Vec3, second: Vec3) -> Part {
        Part { paint: Some((main, second)), ..self }
    }
    pub fn tone(self, tone: f32) -> Part {
        Part { tone, ..self }
    }
    pub fn accent(self) -> Part {
        Part { accent: true, ..self }
    }
    pub fn layer(self, l: Layer) -> Part {
        Part { layer: Some(l), ..self }
    }
    pub fn map_shape(self, f: impl FnOnce(Shape) -> Shape) -> Part {
        Part { shape: f(self.shape), ..self }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bone {
    pub parent: Option<u8>,
    /// Rest-pose pivot in model space.
    pub pivot: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlowKind {
    /// Scales with throttle.
    Engine,
    /// Navigation light, blinks.
    Blink,
    Steady,
}

#[derive(Clone, Copy, Debug)]
pub struct Glow {
    pub pos: Vec3,
    pub color: Vec3,
    pub size: f32,
    pub bone: u8,
    pub kind: GlowKind,
}

pub fn glow(kind: GlowKind, pos: Vec3, color: Vec3, size: f32) -> Glow {
    Glow { pos, color, size, bone: 0, kind }
}

/// Whole-ship holistic surface design metadata: plating, livery, and
/// geometry-aware windows co-designed in unified ship space.
#[derive(Clone, Copy, Debug)]
pub struct ShipHull {
    pub seed: u64,
    pub win_style: WindowStyle,
    pub win_tint: WindowTint,
    pub crewed: bool,
}

/// What a hull socket takes: a high-slot weapon, or a mid-slot module that
/// works from the surface (mining laser, projector, scanner).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketKind {
    Weapon,
    Utility,
}

/// A hardpoint on the hull: where a fitting sits, which way is up off the
/// hull, which way it faces at rest, and how big a footprint it has.
#[derive(Clone, Copy, Debug)]
pub struct Socket {
    pub kind: SocketKind,
    pub pos: Vec3,
    pub up: Vec3,
    pub fwd: Vec3,
    /// Footprint radius: a fitting built at unit radius is scaled by this.
    pub size: f32,
}

impl Socket {
    /// Model matrix taking a fitting's own space (+Y up, -Z forward, unit
    /// footprint) onto this socket.
    pub fn xform(&self) -> glam::Mat4 {
        let up = self.up.normalize_or(Vec3::Y);
        let fwd = (self.fwd - up * self.fwd.dot(up)).normalize_or(up.any_orthonormal_vector());
        let right = up.cross(-fwd);
        glam::Mat4::from_cols(
            (right * self.size).extend(0.0),
            (up * self.size).extend(0.0),
            (-fwd * self.size).extend(0.0),
            self.pos.extend(1.0),
        )
    }
}

#[derive(Clone)]
pub struct Model {
    pub parts: Vec<Part>,
    pub bones: Vec<Bone>,
    pub glows: Vec<Glow>,
    /// When set, the model is textured and windowed holistically as one ship hull.
    pub ship_hull: Option<ShipHull>,
    /// Hardpoints for fittings drawn as their own models.
    pub sockets: Vec<Socket>,
}

impl Default for Model {
    fn default() -> Self {
        Model::new()
    }
}

impl Model {
    pub fn new() -> Model {
        Model { parts: vec![], bones: vec![Bone { parent: None, pivot: Vec3::ZERO }], glows: vec![], ship_hull: None, sockets: vec![] }
    }

    pub fn holistic_ship(self, hull: ShipHull) -> Model {
        Model { ship_hull: Some(hull), ..self }
    }

    pub fn sockets(self, sockets: Vec<Socket>) -> Model {
        Model { sockets, ..self }
    }

    pub fn with(mut self, p: Part) -> Model {
        self.parts.push(p);
        self
    }

    pub fn with_all(mut self, ps: impl IntoIterator<Item = Part>) -> Model {
        self.parts.extend(ps);
        self
    }

    /// Add parts together with their mirror images across X.
    pub fn symmetric(self, ps: impl IntoIterator<Item = Part>) -> Model {
        let ps: Vec<Part> = ps.into_iter().collect();
        let mirrored: Vec<Part> = ps.iter().cloned().map(Part::mirror_x).collect();
        self.with_all(ps).with_all(mirrored)
    }

    /// Append a bone; its index is `bones.len()` before the call.
    pub fn bone(mut self, parent: u8, pivot: Vec3) -> Model {
        assert!((parent as usize) < self.bones.len(), "bones must be added parent-first");
        self.bones.push(Bone { parent: Some(parent), pivot });
        self
    }

    pub fn glow(mut self, g: Glow) -> Model {
        self.glows.push(g);
        self
    }

    pub fn glows_symmetric(self, gs: impl IntoIterator<Item = Glow>) -> Model {
        gs.into_iter().fold(self, |m, g| {
            let mirrored = Glow { pos: g.pos * Vec3::new(-1.0, 1.0, 1.0), ..g };
            m.glow(g).glow(mirrored)
        })
    }

    /// Scale texel density on every part (big structures want bigger panels).
    pub fn uv_scale(self, k: f32) -> Model {
        Model { parts: self.parts.into_iter().map(|p| Part { uv_scale: p.uv_scale * k, ..p }).collect(), ..self }
    }

    /// Round every part that has no explicit rounding of its own.
    pub fn rounded(self, r: f32) -> Model {
        Model { parts: self.parts.into_iter().map(|p| if p.round == 0.0 { Part { round: r, ..p } } else { p }).collect(), ..self }
    }

    /// Give every livery part its colours: `Livery` parts wear `paint` with
    /// `trim` motifs, `Trim` parts the reverse. Parts painted already keep
    /// their own.
    pub fn liveried(self, paint: Vec3, trim: Vec3) -> Model {
        let parts = self
            .parts
            .into_iter()
            .map(|p| match (p.mat, p.paint) {
                (Mat::Livery(_), None) => Part { paint: Some((paint * p.tone, trim)), ..p },
                (Mat::Trim(_), None) => Part { paint: Some((trim, paint)), ..p },
                (_, None) if p.mesh.as_ref().is_some_and(|m| !m.tri_mat.is_empty()) => {
                    Part { paint: Some((paint * p.tone, trim)), ..p }
                }
                _ => p,
            })
            .collect();
        Model { parts, ..self }
    }

    pub fn radius(&self) -> f32 {
        self.parts.iter().flat_map(|p| p.shape.points.iter()).map(|p| p.length()).fold(0.0, f32::max)
    }
}
