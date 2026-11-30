//! The widget vocabulary: plain data the renderer knows how to draw.

use super::msg::Msg;
use glam::{Vec2, Vec4};

/// A typical character's width (text is proportional: see `Screen::text_w`).
pub const GLYPH_W: f32 = 5.0;
pub const GLYPH_H: f32 = 9.0;

#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub w: f32,
    pub h: f32,
    /// One UI unit in screen pixels (a character cell is 6 x 9 units).
    pub s: f32,
    /// The pointer, for hover effects.
    pub mouse: Vec2,
}

impl Screen {
    pub fn new(w: f32, h: f32) -> Screen {
        Screen::scaled(w, h, 0)
    }
    // DECISION ui-scale [deliberate]: The UI is laid out in units of one 520th of the screen height, so it is the same size relative to the screen at any resolution; - and = step it by 12% each way. Glyphs are rasterized for that exact size rather than scaled.
    //   why: the vector font is sharp at any size, so there is no reason to snap the scale; 520 (was 330) keeps text and the HUD compact and out of the way.
    pub fn scaled(w: f32, h: f32, bias: i8) -> Screen {
        let s = (h / 520.0) * 1.12f32.powi(bias as i32);
        Screen { w, h, s: s.max(0.75), mouse: Vec2::splat(-1e4) }
    }
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.w, self.h)
    }
    pub fn line(&self) -> f32 {
        GLYPH_H * self.s + 3.0 * self.s
    }
    pub fn text_w(&self, t: &str, scale: f32) -> f32 {
        crate::render::font::width(t) * self.s * scale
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

/// Abstract symbols (see `render::icons`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Credits,
    Cargo,
    Shield,
    Hull,
    Flux,
    Laser,
    Cannon,
    Missile,
    Boarding,
    Mining,
    Ore,
    Ice,
    Crystal,
    Alloy,
    Fuel,
    Food,
    Electronics,
    Munitions,
    Biogel,
    Station,
    Gate,
    Ship,
    Star,
    Planet,
    Mission,
    Crew,
    Factory,
    Warning,
    Skull,
    Route,
    Rep,
    /// Monochrome faction roundel; tint it.
    Emblem,
    // One per module kind (see `module_icon`).
    ShieldBooster,
    FluxCap,
    Afterburner,
    MiningLaser,
    ArmorPlate,
    HeatSink,
    CargoExpander,
    Gyro,
    Nanofiber,
    PowerRelay,
    Scanner,
    Analyzer,
    Web,
    Disruptor,
    JumpDrive,
    RemoteRep,
    HullRep,
}

// DECISION module-icons [deliberate]: Every module kind has its own symbol (a plus on a shield for the booster, a cell for the capacitor, a jet for the afterburner, a web, a barred circle for the disruptor and so on), used on the hotbar and in the fitting lists.
//   why: the player asked for each module to have its own icon.
/// The symbol for a module kind.
pub fn module_icon(k: crate::sim::design::ModuleKind) -> Icon {
    use crate::sim::design::ModuleKind::*;
    match k {
        ShieldBooster => Icon::ShieldBooster,
        FluxCapacitor => Icon::FluxCap,
        Afterburner => Icon::Afterburner,
        MiningLaser => Icon::MiningLaser,
        ArmorPlate => Icon::ArmorPlate,
        HeatSink => Icon::HeatSink,
        CargoExpander => Icon::CargoExpander,
        Gyrostabilizer => Icon::Gyro,
        Nanofiber => Icon::Nanofiber,
        PowerRelay => Icon::PowerRelay,
        SurveyScanner => Icon::Scanner,
        Analyzer => Icon::Analyzer,
        StasisWebifier => Icon::Web,
        WarpDisruptor => Icon::Disruptor,
        MicroJumpDrive => Icon::JumpDrive,
        RemoteRepairer => Icon::RemoteRep,
        HullRepairer => Icon::HullRep,
    }
}

impl Icon {
    pub const ALL: &'static [Icon] = &[
        Icon::Credits, Icon::Cargo, Icon::Shield, Icon::Hull, Icon::Flux, Icon::Laser, Icon::Cannon, Icon::Missile, Icon::Boarding, Icon::Mining, Icon::Ore, Icon::Ice,
        Icon::Crystal, Icon::Alloy, Icon::Fuel, Icon::Food, Icon::Electronics, Icon::Munitions, Icon::Biogel, Icon::Station, Icon::Gate, Icon::Ship,
        Icon::Star, Icon::Planet, Icon::Mission, Icon::Crew, Icon::Factory, Icon::Warning, Icon::Skull, Icon::Route, Icon::Rep, Icon::Emblem,
        Icon::ShieldBooster, Icon::FluxCap, Icon::Afterburner, Icon::MiningLaser, Icon::ArmorPlate, Icon::HeatSink, Icon::CargoExpander, Icon::Gyro, Icon::Nanofiber, Icon::PowerRelay, Icon::Scanner, Icon::Analyzer, Icon::Web, Icon::Disruptor, Icon::JumpDrive, Icon::RemoteRep, Icon::HullRep,
    ];

    pub fn commodity(c: crate::sim::data::Commodity) -> Icon {
        use crate::sim::data::Commodity::*;
        match c {
            Ore => Icon::Ore,
            Ice => Icon::Ice,
            Crystal => Icon::Crystal,
            Alloy => Icon::Alloy,
            Fuel => Icon::Fuel,
            Food => Icon::Food,
            Electronics => Icon::Electronics,
            Munitions => Icon::Munitions,
            Biogel => Icon::Biogel,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Widget {
    Fill { r: Rect, c: Vec4 },
    /// Vertical gradient fill.
    Grad { r: Rect, top: Vec4, bottom: Vec4 },
    Frame { r: Rect, c: Vec4 },
    /// Text with a vertical colour gradient from `c` (top) to `c2` (bottom).
    Text { at: Vec2, text: String, c: Vec4, c2: Vec4, scale: f32 },
    Icon { at: Vec2, icon: Icon, tint: Vec4, scale: f32 },
    Button { r: Rect, label: String, msg: Msg, enabled: bool },
    Line { a: Vec2, b: Vec2, c: Vec4, width: f32 },
    /// A filled disc shaded from `inner` at the centre to `outer` at the rim
    /// (glows, halos, dots).
    Disc { at: Vec2, r: f32, inner: Vec4, outer: Vec4 },
    /// A lit sphere: `light` is the view-space direction toward the light
    /// (x right, y up, z toward the viewer).
    Ball { at: Vec2, r: f32, c: Vec4, light: glam::Vec3 },
    /// An invisible click target (sends `msg` on a click, not a drag).
    Hot { r: Rect, msg: Msg },
    /// A round invisible click target (a model on screen).
    HotRound { at: Vec2, r: f32, msg: Msg },
    /// An invisible drag target for tweak knob `index`.
    Knob { r: Rect, index: u32 },
    /// An invisible patch of interface: clicks on it don't reach the world.
    Blocker { r: Rect },
    /// A filled annular sector (angles in radians, clockwise from +x on
    /// screen), shaded from `inner` to `outer` across the ring.
    Arc { at: Vec2, r0: f32, r1: f32, a0: f32, a1: f32, inner: Vec4, outer: Vec4 },
}

pub const BG: Vec4 = Vec4::new(0.02, 0.035, 0.06, 0.82);
pub const EDGE: Vec4 = Vec4::new(0.3, 0.7, 0.85, 0.55);
pub const TEXT: Vec4 = Vec4::new(0.85, 0.92, 0.95, 1.0);
pub const DIM: Vec4 = Vec4::new(0.5, 0.6, 0.65, 1.0);
pub const ACCENT: Vec4 = Vec4::new(0.45, 0.9, 1.0, 1.0);
pub const GOOD: Vec4 = Vec4::new(0.5, 1.0, 0.6, 1.0);
pub const BAD: Vec4 = Vec4::new(1.0, 0.4, 0.35, 1.0);
pub const GOLD: Vec4 = Vec4::new(1.0, 0.85, 0.4, 1.0);

// DECISION gradient-text [inferred]: Text and panels are drawn with a vertical gradient, a lit top fading to a deeper base.
/// The house gradient for a text colour: a lit top fading to a deeper base.
pub fn shade(c: Vec4) -> (Vec4, Vec4) {
    let top = c.lerp(Vec4::ONE, 0.35).with_w(c.w);
    let bottom = (c * Vec4::new(0.72, 0.78, 0.9, 1.0)).with_w(c.w);
    (top, bottom)
}

pub fn text(x: f32, y: f32, t: impl Into<String>, c: Vec4) -> Widget {
    let (c, c2) = shade(c);
    Widget::Text { at: Vec2::new(x, y), text: t.into(), c, c2, scale: 1.0 }
}

/// Width of one table column cell, in UI units (text is proportional, so
/// tables lay out in fixed cells rather than padded strings).
pub const CELL: f32 = 6.0;

/// One table row at (x, y): column `i` is `spec[i].0` cells wide, its text
/// right-aligned when `spec[i].1`.
pub fn row(sc: &Screen, x: f32, y: f32, spec: &[(f32, bool)], cells: &[String], c: Vec4) -> Vec<Widget> {
    let mut at = x;
    let mut v = vec![];
    for (&(w, right), t) in spec.iter().zip(cells) {
        let cw = w * CELL * sc.s;
        let tx = if right { at + cw - sc.text_w(t, 1.0) - CELL * 0.5 * sc.s } else { at };
        v.push(text(tx, y, t.clone(), c));
        at += cw;
    }
    v
}

pub fn big(x: f32, y: f32, t: impl Into<String>, c: Vec4, scale: f32) -> Widget {
    let (c, c2) = shade(c);
    Widget::Text { at: Vec2::new(x, y), text: t.into(), c, c2, scale }
}

/// Display text in two explicit colours, top to bottom.
pub fn fancy(x: f32, y: f32, t: impl Into<String>, top: Vec4, bottom: Vec4, scale: f32) -> Widget {
    Widget::Text { at: Vec2::new(x, y), text: t.into(), c: top, c2: bottom, scale }
}

pub fn icon(x: f32, y: f32, icon: Icon) -> Widget {
    Widget::Icon { at: Vec2::new(x, y), icon, tint: Vec4::ONE, scale: 1.0 }
}

pub fn emblem(x: f32, y: f32, c: Vec4) -> Widget {
    Widget::Icon { at: Vec2::new(x, y), icon: Icon::Emblem, tint: c, scale: 1.0 }
}

/// An icon followed by text, vertically centred on the text line.
pub fn labelled(x: f32, y: f32, s: f32, i: Icon, t: impl Into<String>, c: Vec4) -> [Widget; 2] {
    [icon(x, y - s, i), text(x + 11.0 * s, y, t, c)]
}

pub const BG_TOP: Vec4 = Vec4::new(0.05, 0.09, 0.14, 0.86);
pub const BG_BOTTOM: Vec4 = Vec4::new(0.01, 0.02, 0.04, 0.9);

pub fn panel(r: Rect) -> [Widget; 3] {
    [Widget::Grad { r, top: BG_TOP, bottom: BG_BOTTOM }, Widget::Frame { r, c: EDGE }, Widget::Grad { r: Rect { h: 2.0, ..r }, top: Vec4::new(0.6, 0.95, 1.0, 0.9), bottom: EDGE }]
}

pub fn button(r: Rect, label: impl Into<String>, msg: Msg, enabled: bool) -> Widget {
    Widget::Button { r, label: label.into(), msg, enabled }
}

pub fn bar(r: Rect, frac: f32, c: Vec4) -> [Widget; 3] {
    [
        Widget::Fill { r, c: Vec4::new(0.0, 0.0, 0.0, 0.6) },
        Widget::Grad { r: Rect { w: r.w * frac.clamp(0.0, 1.0), ..r }, top: c.lerp(Vec4::ONE, 0.45).with_w(c.w), bottom: (c * 0.6).with_w(c.w) },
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

/// Topmost click target under the pointer (for clicks that aren't drags).
pub fn hot(widgets: &[Widget], p: Vec2) -> Option<&Msg> {
    widgets.iter().rev().find_map(|w| match w {
        Widget::Hot { r, msg } if r.contains(p) => Some(msg),
        Widget::HotRound { at, r, msg } if at.distance(p) < *r => Some(msg),
        _ => None,
    })
}

pub fn disc(at: Vec2, r: f32, inner: Vec4, outer: Vec4) -> Widget {
    Widget::Disc { at, r, inner, outer }
}

/// A soft glow: bright centre fading to nothing.
pub fn glow(at: Vec2, r: f32, c: Vec4) -> Widget {
    Widget::Disc { at, r, inner: c, outer: c.with_w(0.0) }
}

/// The tweak knob under the pointer.
pub fn knob(widgets: &[Widget], p: Vec2) -> Option<u32> {
    widgets.iter().rev().find_map(|w| match w {
        Widget::Knob { r, index } if r.contains(p) => Some(*index),
        _ => None,
    })
}

pub fn over_any(widgets: &[Widget], p: Vec2) -> bool {
    widgets.iter().any(|w| match w {
        Widget::Button { r, .. } | Widget::Blocker { r } => r.contains(p),
        _ => false,
    })
}
