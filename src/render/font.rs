//! The game's typeface, written as code: every glyph is a short vector path,
//! rasterized with analytic antialiasing at the exact size it is drawn, so
//! text is sharp at any resolution. Symbols (see `render::icons`) use the
//! same path language.
//!
//! Path language, one command per token (coordinates are `x,y`, y down):
//!
//! - `Mx,y` start a stroked subpath; a subpath of one point is a dot.
//! - `Fx,y` start a filled polygon.
//! - `Lx,y` line to; `Qcx,cy x,y` quadratic curve to; `Z` close.
//! - `Ocx,cy rx,ry` a stroked ellipse; `ocx,cy rx,ry` a filled one.
//!
//! Strokes have round caps and joins, so the whole face is one even weight.

use glam::Vec2;

// DECISION vector-font [deliberate]: All text is set in a monospaced, monoline vector face defined in code: squared-off letters with rounded corners, a slashed zero, uppercase only. Each glyph is rasterized with analytic antialiasing at the exact pixel size it is drawn.
//   why: sharp at any resolution, no font files, and the look (squared sci-fi caps) is ours to tune in one table.
//   note: monospaced because the HUD lines up table columns with padded strings.
//   alt: proportional spacing with real column layout; a lowercase set.

/// Letters are authored in a 4 x 6 box (stroke centrelines); this places it
/// in the 6 x 9 character cell (`ui::widgets::GLYPH_W` x `GLYPH_H`).
pub const LETTER_ORIGIN: Vec2 = Vec2::new(1.0, 1.5);
/// Half the stroke width, in cell units.
pub const HALF_STROKE: f32 = 0.4;

/// `(char, path)`, authored in the 4 x 6 letter box.
pub const GLYPHS: &[(char, &str)] = &[
    (' ', ""),
    ('!', "M2,0 L2,4 M2,6"),
    ('"', "M1.3,0 L1.3,1.6 M2.7,0 L2.7,1.6"),
    ('#', "M1.4,0.4 L1,5.6 M3,0.4 L2.6,5.6 M0,2 L4,2 M0,4 L4,4"),
    ('$', "M4,0.6 L1,0.6 Q0,0.6 0,1.6 L0,2 Q0,3 1,3 L3,3 Q4,3 4,4 L4,4.4 Q4,5.4 3,5.4 L0,5.4 M2,-0.4 L2,6.4"),
    ('%', "M3.8,0.2 L0.2,5.8 O0.9,1 0.7,0.8 O3.1,5 0.7,0.8"),
    ('&', "M4,6 L1.2,2.6 Q0.4,1.6 0.8,0.8 Q1.2,0 2,0 Q2.8,0 3.1,0.8 Q3.3,1.6 2.4,2.4 L0.8,3.6 Q0,4.3 0,5 Q0,6 1.2,6 L2.2,6 Q3.4,6 4,4.4"),
    ('\'', "M2,0 L2,1.6"),
    ('(', "M2.8,-0.2 Q1.2,1.4 1.2,3 Q1.2,4.6 2.8,6.2"),
    (')', "M1.2,-0.2 Q2.8,1.4 2.8,3 Q2.8,4.6 1.2,6.2"),
    ('*', "M2,1.2 L2,4.8 M0.5,2.1 L3.5,3.9 M0.5,3.9 L3.5,2.1"),
    ('+', "M2,1.4 L2,4.6 M0.4,3 L3.6,3"),
    (',', "M2,5.2 L1.4,6.8"),
    ('-', "M0.6,3 L3.4,3"),
    ('.', "M2,6"),
    ('/', "M3.6,0 L0.4,6"),
    ('0', "M1,0 L3,0 Q4,0 4,1 L4,5 Q4,6 3,6 L1,6 Q0,6 0,5 L0,1 Q0,0 1,0 M3.1,1.3 L0.9,4.7"),
    ('1', "M0.8,1.2 L2.2,0 L2.2,6 M0.8,6 L3.6,6"),
    ('2', "M0,1 Q0,0 1,0 L3,0 Q4,0 4,1 L4,2 Q4,3 3,3 L1,3 Q0,3 0,4 L0,6 L4,6"),
    ('3', "M0,0 L3,0 Q4,0 4,1 L4,2 Q4,3 3,3 L1.2,3 M3,3 Q4,3 4,4 L4,5 Q4,6 3,6 L0,6"),
    ('4', "M3,6 L3,0 L0,4.2 L4,4.2"),
    ('5', "M4,0 L0,0 L0,3 L3,3 Q4,3 4,4 L4,5 Q4,6 3,6 L0,6"),
    ('6', "M3.6,0 L1,0 Q0,0 0,1 L0,5 Q0,6 1,6 L3,6 Q4,6 4,5 L4,4 Q4,3 3,3 L0,3"),
    ('7', "M0,0 L4,0 L1.6,6"),
    ('8', "M1,0 L3,0 Q4,0 4,1 L4,2 Q4,3 3,3 L1,3 Q0,3 0,2 L0,1 Q0,0 1,0 M1,3 L3,3 Q4,3 4,4 L4,5 Q4,6 3,6 L1,6 Q0,6 0,5 L0,4 Q0,3 1,3"),
    ('9', "M0.4,6 L3,6 Q4,6 4,5 L4,1 Q4,0 3,0 L1,0 Q0,0 0,1 L0,2 Q0,3 1,3 L4,3"),
    (':', "M2,1.8 M2,5.4"),
    (';', "M2,1.8 M2,5.2 L1.4,6.8"),
    ('<', "M3.6,0.8 L0.4,3 L3.6,5.2"),
    ('=', "M0.4,2 L3.6,2 M0.4,4 L3.6,4"),
    ('>', "M0.4,0.8 L3.6,3 L0.4,5.2"),
    ('?', "M0,1 Q0,0 1,0 L3,0 Q4,0 4,1 L4,1.8 Q4,2.8 3,2.8 L2,2.8 L2,4 M2,6"),
    ('@', "M3,4 L3,2 L1.8,2 Q1,2 1,3 Q1,4 1.8,4 L4,4 L4,1 Q4,0 3,0 L1,0 Q0,0 0,1 L0,5 Q0,6 1,6 L3.6,6"),
    ('A', "M0,6 L0,1 Q0,0 1,0 L3,0 Q4,0 4,1 L4,6 M0,3.4 L4,3.4"),
    ('B', "M0,0 L3,0 Q4,0 4,1 L4,2 Q4,3 3,3 L0,3 M3,3 Q4,3 4,4 L4,5 Q4,6 3,6 L0,6 L0,0"),
    ('C', "M4,0 L1,0 Q0,0 0,1 L0,5 Q0,6 1,6 L4,6"),
    ('D', "M0,0 L3,0 Q4,0 4,1 L4,5 Q4,6 3,6 L0,6 Z"),
    ('E', "M4,0 L0,0 L0,6 L4,6 M0,3 L3,3"),
    ('F', "M4,0 L0,0 L0,6 M0,3 L3,3"),
    ('G', "M4,0 L1,0 Q0,0 0,1 L0,5 Q0,6 1,6 L3,6 Q4,6 4,5 L4,3.2 L2.2,3.2"),
    ('H', "M0,0 L0,6 M4,0 L4,6 M0,3 L4,3"),
    ('I', "M1,0 L3,0 M2,0 L2,6 M1,6 L3,6"),
    ('J', "M4,0 L4,5 Q4,6 3,6 L1,6 Q0,6 0,5 L0,4.2"),
    ('K', "M0,0 L0,6 M3.8,0 L1,3 L0,3 M1,3 L3.8,6"),
    ('L', "M0,0 L0,6 L4,6"),
    ('M', "M0,6 L0,0 L2,3 L4,0 L4,6"),
    ('N', "M0,6 L0,0 L4,6 L4,0"),
    ('O', "M1,0 L3,0 Q4,0 4,1 L4,5 Q4,6 3,6 L1,6 Q0,6 0,5 L0,1 Q0,0 1,0"),
    ('P', "M0,6 L0,0 L3,0 Q4,0 4,1 L4,2.2 Q4,3.2 3,3.2 L0,3.2"),
    ('Q', "M1,0 L3,0 Q4,0 4,1 L4,5 Q4,6 3,6 L1,6 Q0,6 0,5 L0,1 Q0,0 1,0 M2.6,4.6 L4,6.2"),
    ('R', "M0,6 L0,0 L3,0 Q4,0 4,1 L4,2.2 Q4,3.2 3,3.2 L0,3.2 M2.2,3.2 L4,6"),
    ('S', "M4,0 L1,0 Q0,0 0,1 L0,2 Q0,3 1,3 L3,3 Q4,3 4,4 L4,5 Q4,6 3,6 L0,6"),
    ('T', "M0,0 L4,0 M2,0 L2,6"),
    ('U', "M0,0 L0,5 Q0,6 1,6 L3,6 Q4,6 4,5 L4,0"),
    ('V', "M0,0 L2,6 L4,0"),
    ('W', "M0,0 L0.8,6 L2,2.4 L3.2,6 L4,0"),
    ('X', "M0,0 L4,6 M4,0 L0,6"),
    ('Y', "M0,0 L2,3 L4,0 M2,3 L2,6"),
    ('Z', "M0,0 L4,0 L0,6 L4,6"),
    ('[', "M2.8,-0.3 L1.3,-0.3 L1.3,6.3 L2.8,6.3"),
    ('\\', "M0.4,0 L3.6,6"),
    (']', "M1.2,-0.3 L2.7,-0.3 L2.7,6.3 L1.2,6.3"),
    ('^', "M0.6,2 L2,0.3 L3.4,2"),
    ('_', "M0,6.8 L4,6.8"),
    ('`', "M1.4,0 L2.4,1"),
    ('{', "M2.9,-0.3 Q1.9,-0.3 1.9,0.7 L1.9,2.2 Q1.9,3 1,3 Q1.9,3 1.9,3.8 L1.9,5.3 Q1.9,6.3 2.9,6.3"),
    ('|', "M2,-0.3 L2,6.3"),
    ('}', "M1.1,-0.3 Q2.1,-0.3 2.1,0.7 L2.1,2.2 Q2.1,3 3,3 Q2.1,3 2.1,3.8 L2.1,5.3 Q2.1,6.3 1.1,6.3"),
    ('~', "M0.3,3.4 Q1.15,2.2 2,3 Q2.85,3.8 3.7,2.6"),
];

/// The glyph drawn for `c`: lowercase sets as uppercase, unknowns as `?`.
pub fn glyph(c: char) -> char {
    let c = c.to_ascii_uppercase();
    if GLYPHS.iter().any(|(g, _)| *g == c) {
        c
    } else {
        '?'
    }
}

pub fn path(c: char) -> &'static str {
    GLYPHS.iter().find(|(g, _)| *g == glyph(c)).map_or("", |(_, p)| p)
}

/// A parsed, flattened path.
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    /// A polyline with round caps and joins; one point is a dot.
    Stroke(Vec<Vec2>),
    /// A closed polygon, filled even-odd.
    Fill(Vec<Vec2>),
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
    let mut cur: Vec<Vec2> = vec![];
    let mut fill = false;
    let flush = |cur: &mut Vec<Vec2>, fill: bool, out: &mut Vec<Prim>| {
        if !cur.is_empty() {
            let pts = std::mem::take(cur);
            out.push(if fill { Prim::Fill(pts) } else { Prim::Stroke(pts) });
        }
    };
    let mut toks = src.split_whitespace();
    while let Some(t) = toks.next() {
        let (cmd, rest) = t.split_at(1);
        match cmd {
            "M" | "F" => {
                flush(&mut cur, fill, &mut out);
                fill = cmd == "F";
                cur.extend(pt(rest).map(|p| p + origin));
            }
            "L" => cur.extend(pt(rest).map(|p| p + origin)),
            "Q" => {
                let (Some(c), Some(e), Some(&a)) = (pt(rest), toks.next().and_then(pt), cur.last()) else { continue };
                let (c, e) = (c + origin, e + origin);
                cur.extend((1..=10).map(|i| {
                    let t = i as f32 / 10.0;
                    a * (1.0 - t) * (1.0 - t) + c * 2.0 * t * (1.0 - t) + e * t * t
                }));
            }
            "Z" => {
                if let Some(&first) = cur.first() {
                    cur.push(first);
                }
                flush(&mut cur, fill, &mut out);
            }
            "O" | "o" => {
                flush(&mut cur, fill, &mut out);
                if let (Some(c), Some(r)) = (pt(rest), toks.next().and_then(pt)) {
                    let pts = ellipse(c + origin, r);
                    out.push(if cmd == "o" { Prim::Fill(pts) } else { Prim::Stroke(pts) });
                }
            }
            _ => {}
        }
    }
    flush(&mut cur, fill, &mut out);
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
            Prim::Fill(pts) => {
                let n = pts.len();
                let mut inside = false;
                let mut d = f32::MAX;
                for i in 0..n {
                    let (a, b) = (pts[i], pts[(i + 1) % n]);
                    d = d.min(seg_dist(p, a, b));
                    if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                        inside = !inside;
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
        for &(c, src) in GLYPHS {
            let prims = parse(src, LETTER_ORIGIN);
            let toks = src.split_whitespace().count();
            assert_eq!(prims.is_empty(), toks == 0, "glyph {c:?}");
            for p in &prims {
                let pts = match p {
                    Prim::Stroke(v) | Prim::Fill(v) => v,
                };
                for q in pts {
                    assert!(q.x >= 0.4 && q.x <= 5.6 && q.y >= 0.4 && q.y <= 8.6, "glyph {c:?} leaves its cell at {q}");
                }
            }
        }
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
