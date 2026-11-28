//! The game's typeface, written as code: every glyph is a short vector path,
//! rasterized with analytic antialiasing at the exact size it is drawn, so
//! text is sharp at any resolution. Symbols (see `render::icons`) use the
//! same path language.
//!
//! Path language, one command per token (coordinates are `x,y`, y down):
//!
//! - `Mx,y` start a stroked subpath; a subpath of one point is a dot.
//! - `Fx,y` start a filled polygon; `Nx,y` start another ring of it.
//! - `Lx,y` line to; `Qcx,cy x,y` quadratic curve to; `Z` close.
//! - `Ocx,cy rx,ry` a stroked ellipse; `ocx,cy rx,ry` a filled one.
//!
//! Strokes have round caps and joins, so the whole face is one even weight.

use glam::Vec2;

// DECISION vector-font [deliberate]: Text is set in Inter SemiBold, proportionally spaced, upper and lower case, converted at build time from the font's outlines into this module's path language (see `render::face`), and rasterized with analytic antialiasing at the exact pixel size it's drawn. Symbols stay hand-written paths.
//   why: the player found the monospaced squared caps hard to read; a proportional face with lowercase reads far better at HUD sizes, and keeping it as path data keeps the no-font-files, sharp-at-any-size pipeline.
//   alt: the hand-drawn monospaced caps (the previous face); a runtime TrueType rasterizer.

/// Paths are authored in place in the glyph cell.
pub const LETTER_ORIGIN: Vec2 = Vec2::ZERO;
/// Half the stroke width, in cell units (for stroked paths: icons).
pub const HALF_STROKE: f32 = 0.4;
/// How far below the cell a descender can reach, in cell units.
pub const DESCENT: f32 = 1.8;

pub use super::face::FACE;

/// The glyph drawn for `c`: unknowns as `?`.
pub fn glyph(c: char) -> char {
    if FACE.iter().any(|(g, _, _)| *g == c) {
        c
    } else {
        '?'
    }
}

pub fn path(c: char) -> &'static str {
    FACE.iter().find(|(g, _, _)| *g == glyph(c)).map_or("", |(_, _, p)| p)
}

/// How far the pen moves after `c`, in cell units.
pub fn advance(c: char) -> f32 {
    FACE.iter().find(|(g, _, _)| *g == glyph(c)).map_or(3.0, |(_, a, _)| *a)
}

/// Width of a run of text, in cell units.
pub fn width(t: &str) -> f32 {
    t.chars().map(advance).sum()
}

/// A parsed, flattened path.
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    /// A polyline with round caps and joins; one point is a dot.
    Stroke(Vec<Vec2>),
    /// Closed rings filled together, even-odd (so counters are holes).
    Fill(Vec<Vec<Vec2>>),
}

/// Parse a path, offset by `origin`. Malformed tokens are skipped (the
/// table is checked by a test).
pub fn parse(src: &str, origin: Vec2) -> Vec<Prim> {
    fn pt(s: &str) -> Option<Vec2> {
        let (x, y) = s.split_once(',')?;
        Some(Vec2::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
    }
    fn ellipse(c: Vec2, r: Vec2) -> Vec<Vec2> {
        (0..=48).map(|i| c + r * Vec2::from_angle(i as f32 / 48.0 * std::f32::consts::TAU)).collect()
    }
    let mut out = vec![];
    // The subpath being drawn, and (for a fill) its finished rings.
    let mut cur: Vec<Vec2> = vec![];
    let mut rings: Vec<Vec<Vec2>> = vec![];
    let mut fill = false;
    let flush = |cur: &mut Vec<Vec2>, rings: &mut Vec<Vec<Vec2>>, fill: bool, out: &mut Vec<Prim>| {
        if fill {
            if !cur.is_empty() {
                rings.push(std::mem::take(cur));
            }
            if !rings.is_empty() {
                out.push(Prim::Fill(std::mem::take(rings)));
            }
        } else if !cur.is_empty() {
            out.push(Prim::Stroke(std::mem::take(cur)));
        }
    };
    let mut toks = src.split_whitespace();
    while let Some(t) = toks.next() {
        let (cmd, rest) = t.split_at(1);
        match cmd {
            "M" | "F" => {
                flush(&mut cur, &mut rings, fill, &mut out);
                fill = cmd == "F";
                cur.extend(pt(rest).map(|p| p + origin));
            }
            "N" if fill => {
                if !cur.is_empty() {
                    rings.push(std::mem::take(&mut cur));
                }
                cur.extend(pt(rest).map(|p| p + origin));
            }
            "L" => cur.extend(pt(rest).map(|p| p + origin)),
            "Q" => {
                let (Some(c), Some(e), Some(&a)) = (pt(rest), toks.next().and_then(pt), cur.last()) else { continue };
                let (c, e) = (c + origin, e + origin);
                // Few segments for small curves (text), more for big ones.
                let n = ((a.distance(c) + c.distance(e)) * 2.0).ceil().clamp(2.0, 10.0) as usize;
                cur.extend((1..=n).map(|i| {
                    let t = i as f32 / n as f32;
                    a * (1.0 - t) * (1.0 - t) + c * 2.0 * t * (1.0 - t) + e * t * t
                }));
            }
            "Z" => {
                if let Some(&first) = cur.first() {
                    cur.push(first);
                }
                if fill {
                    rings.push(std::mem::take(&mut cur));
                } else {
                    flush(&mut cur, &mut rings, fill, &mut out);
                }
            }
            "O" | "o" => {
                flush(&mut cur, &mut rings, fill, &mut out);
                if let (Some(c), Some(r)) = (pt(rest), toks.next().and_then(pt)) {
                    let pts = ellipse(c + origin, r);
                    out.push(if cmd == "o" { Prim::Fill(vec![pts]) } else { Prim::Stroke(pts) });
                }
            }
            _ => {}
        }
    }
    flush(&mut cur, &mut rings, fill, &mut out);
    out
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

/// Coverage in [0, 1] of the pixel centred at `p` (cell units), for
/// `k` pixels per unit: a one-pixel box filter on the exact distance.
pub fn coverage(prims: &[Prim], p: Vec2, k: f32, half: f32) -> f32 {
    prims.iter().fold(0.0f32, |acc, prim| {
        let c = match prim {
            Prim::Stroke(pts) if pts.len() == 1 => 0.5 - (p.distance(pts[0]) - half) * k,
            Prim::Stroke(pts) => {
                let d = pts.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min);
                0.5 - (d - half) * k
            }
            Prim::Fill(rings) => {
                let mut inside = false;
                let mut d = f32::MAX;
                for pts in rings {
                    let n = pts.len();
                    for i in 0..n {
                        let (a, b) = (pts[i], pts[(i + 1) % n]);
                        d = d.min(seg_dist(p, a, b));
                        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                            inside = !inside;
                        }
                    }
                }
                0.5 + if inside { d } else { -d } * k
            }
        };
        acc.max(c.clamp(0.0, 1.0))
    })
}

/// Rasterize `prims` covering a `w` x `h` unit box at `k` pixels per unit,
/// with a one-pixel margin all round. Returns (width, height, alpha).
pub fn raster(prims: &[Prim], w: f32, h: f32, k: f32, half: f32) -> (u32, u32, Vec<u8>) {
    let (pw, ph) = ((w * k).ceil() as u32 + 2, (h * k).ceil() as u32 + 2);
    let px = (0..pw * ph)
        .map(|i| {
            let p = Vec2::new((i % pw) as f32 - 0.5, (i / pw) as f32 - 0.5) / k;
            (coverage(prims, p, k, half) * 255.0 + 0.5) as u8
        })
        .collect();
    (pw, ph, px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_parses_and_inks() {
        for &(c, adv, src) in FACE {
            let prims = parse(src, LETTER_ORIGIN);
            let toks = src.split_whitespace().count();
            assert_eq!(prims.is_empty(), toks == 0, "glyph {c:?}");
            for p in &prims {
                let pts: Vec<Vec2> = match p {
                    Prim::Stroke(v) => v.clone(),
                    Prim::Fill(v) => v.concat(),
                };
                for q in pts {
                    assert!(q.x >= -0.5 && q.x <= adv + 0.5 && q.y >= -0.6 && q.y <= crate::ui::widgets::GLYPH_H + DESCENT, "glyph {c:?} leaves its box at {q}");
                }
            }
        }
        // Proportional: an i is narrower than an m.
        assert!(advance('i') < advance('m') * 0.5);
    }

    #[test]
    fn coverage_is_antialiased() {
        let line = parse("M0,0 L10,0", Vec2::ZERO);
        assert_eq!(coverage(&line, Vec2::new(5.0, 0.0), 4.0, 0.5), 1.0);
        assert_eq!(coverage(&line, Vec2::new(5.0, 3.0), 4.0, 0.5), 0.0);
        let edge = coverage(&line, Vec2::new(5.0, 0.5), 4.0, 0.5);
        assert!((edge - 0.5).abs() < 1e-4);
    }
}
