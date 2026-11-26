//! Models: a collection of convex hulls, each with one material, optionally
//! riding a bone of a skeleton.
//!
//! Models are plain values assembled declaratively:
//!
//! ```ignore
//! Model::new()
//!     .with(part(Shape::cylinder(8, 1.0, 6.0).taper(0.4), Mat::Paint(f)))
//!     .symmetric([part(Shape::wedge(4.0, 0.3, 3.0, 0.1).at_xyz(2.5, 0.0, 1.0), Mat::Accent(f))])
//! ```

use super::materials::Mat;
use crate::geom::Shape;
use glam::{Vec3, Vec4};
use std::rc::Rc;

/// A spatial colour field sampled per face: rgb tint and `a` = wetness
/// (0 = as authored, 1 = mirror-smooth). Lets one hull carry continents.
pub type Field = Rc<dyn Fn(Vec3) -> Vec4>;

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
}

pub fn part(shape: Shape, mat: Mat) -> Part {
    Part { shape, mat, bone: 0, field: None, uv_scale: 1.0, round: 0.0, smooth: false }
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
    pub fn mirror_x(self) -> Part {
        Part { shape: self.shape.mirror_x(), ..self }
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

#[derive(Clone)]
pub struct Model {
    pub parts: Vec<Part>,
    pub bones: Vec<Bone>,
    pub glows: Vec<Glow>,
}

impl Default for Model {
    fn default() -> Self {
        Model::new()
    }
}

impl Model {
    pub fn new() -> Model {
        Model { parts: vec![], bones: vec![Bone { parent: None, pivot: Vec3::ZERO }], glows: vec![] }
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

    pub fn radius(&self) -> f32 {
        self.parts.iter().flat_map(|p| p.shape.points.iter()).map(|p| p.length()).fold(0.0, f32::max)
    }
}
