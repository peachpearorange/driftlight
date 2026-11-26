//! The widget vocabulary: plain data the renderer knows how to draw.

use super::msg::Msg;
use glam::{Vec2, Vec4};

pub const GLYPH_W: f32 = 6.0;
pub const GLYPH_H: f32 = 9.0;

#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub w: f32,
    pub h: f32,
    /// Size of one font pixel on screen.
    pub s: f32,
}

impl Screen {
    pub fn new(w: f32, h: f32) -> Screen {
        Screen { w, h, s: (h / 330.0).floor().max(1.0) }
    }
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.w, self.h)
    }
    pub fn line(&self) -> f32 {
        GLYPH_H * self.s + 3.0 * self.s
    }
    pub fn text_w(&self, t: &str, scale: f32) -> f32 {
        t.chars().count() as f32 * GLYPH_W * self.s * scale
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.x + self.w && p.y < self.y + self.h
    }
    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
}

#[derive(Clone, Debug)]
pub enum Widget {
    Fill { r: Rect, c: Vec4 },
    Frame { r: Rect, c: Vec4 },
    Text { at: Vec2, text: String, c: Vec4, scale: f32 },
    Button { r: Rect, label: String, msg: Msg, enabled: bool },
    Line { a: Vec2, b: Vec2, c: Vec4, width: f32 },
}

pub const BG: Vec4 = Vec4::new(0.02, 0.035, 0.06, 0.82);
pub const EDGE: Vec4 = Vec4::new(0.3, 0.7, 0.85, 0.55);
pub const TEXT: Vec4 = Vec4::new(0.85, 0.92, 0.95, 1.0);
pub const DIM: Vec4 = Vec4::new(0.5, 0.6, 0.65, 1.0);
pub const ACCENT: Vec4 = Vec4::new(0.45, 0.9, 1.0, 1.0);
pub const GOOD: Vec4 = Vec4::new(0.5, 1.0, 0.6, 1.0);
pub const BAD: Vec4 = Vec4::new(1.0, 0.4, 0.35, 1.0);
pub const GOLD: Vec4 = Vec4::new(1.0, 0.85, 0.4, 1.0);

pub fn text(x: f32, y: f32, t: impl Into<String>, c: Vec4) -> Widget {
    Widget::Text { at: Vec2::new(x, y), text: t.into(), c, scale: 1.0 }
}

pub fn big(x: f32, y: f32, t: impl Into<String>, c: Vec4, scale: f32) -> Widget {
    Widget::Text { at: Vec2::new(x, y), text: t.into(), c, scale }
}

pub fn panel(r: Rect) -> [Widget; 2] {
    [Widget::Fill { r, c: BG }, Widget::Frame { r, c: EDGE }]
}

pub fn button(r: Rect, label: impl Into<String>, msg: Msg, enabled: bool) -> Widget {
    Widget::Button { r, label: label.into(), msg, enabled }
}

pub fn bar(r: Rect, frac: f32, c: Vec4) -> [Widget; 3] {
    [
        Widget::Fill { r, c: Vec4::new(0.0, 0.0, 0.0, 0.6) },
        Widget::Fill { r: Rect { w: r.w * frac.clamp(0.0, 1.0), ..r }, c },
        Widget::Frame { r, c: c * Vec4::new(1.0, 1.0, 1.0, 0.5) },
    ]
}

pub fn line(a: Vec2, b: Vec2, c: Vec4, width: f32) -> Widget {
    Widget::Line { a, b, c, width }
}

pub fn rgb(v: glam::Vec3) -> Vec4 {
    v.extend(1.0)
}

/// Topmost button under the pointer.
pub fn hit(widgets: &[Widget], p: Vec2) -> Option<&Msg> {
    widgets.iter().rev().find_map(|w| match w {
        Widget::Button { r, msg, enabled: true, .. } if r.contains(p) => Some(msg),
        _ => None,
    })
}

pub fn over_any(widgets: &[Widget], p: Vec2) -> bool {
    widgets.iter().any(|w| match w {
        Widget::Button { r, .. } => r.contains(p),
        _ => false,
    })
}
