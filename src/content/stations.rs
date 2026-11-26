//! Stations, built in the owning faction's school.
//!
//! A station is a *core* in the school's silhouette (a Wedge citadel, a
//! Lancer spire, a Frame lattice, a Seed bloom, a Saucer, a Cathedral, a Deco
//! tower; pirates squat in hollowed rocks), plus the *works* its trade needs:
//! tanks for a refinery, gantries for a yard, domes for a farm. Every core
//! keeps the docking arm along +Z and parks its rotating part on bone 1.
//! A faction's stations share one seed, so its space looks like its space.

use super::shipgen::{beam, blade, structure_palette};
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, Facing, GlowKind::*, Layer, Model, Part};
use crate::rng::Gen;
use crate::sim::data::{FactionId, StationKind};
use crate::sim::faction::School;
use glam::{vec3, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const AMBER: Vec3 = Vec3::new(1.0, 0.75, 0.35);
const RED: Vec3 = Vec3::new(1.0, 0.25, 0.2);
const CYAN: Vec3 = Vec3::new(0.4, 0.9, 1.0);

/// What a core builder may consult.
struct Site {
    paint: Mat,
    second: Mat,
    trim: Mat,
    metal: Mat,
    lamp: Mat,
    lamp_color: Vec3,
    kind: StationKind,
    /// Faction-wide habits.
    h: [f32; 8],
}

impl Site {
    fn windows(&self, rows: u32, lo: f32, hi: f32, seed: f32) -> Layer {
        Layer::windows(Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(lo, hi).rows(rows).pitch(1.3).glow(2.2).seed(seed)
    }
    fn strip(&self, lo: f32, hi: f32) -> Layer {
        Layer::strip(self.lamp, Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(lo, hi).pitch(5.0)
    }
    fn small(&self) -> bool {
        self.kind == StationKind::Outpost
    }
}

/// A vertical lathe: rings of radius `r` at height `y`, lofted pairwise.
fn lathe(n: usize, profile: &[(f32, f32)], mat: Mat, mut dress: impl FnMut(usize, Part) -> Part) -> Vec<Part> {
    profile
        .windows(2)
        .enumerate()
        .map(|(i, w)| {
            let ring = |(y, r): (f32, f32)| (0..n).map(move |k| {
                let a = (k as f32 + 0.5) / n as f32 * TAU;
                vec3(a.cos() * r, y, a.sin() * r)
            });
            dress(i, part(Shape::from_points(ring(w[0]).chain(ring(w[1])).collect::<Vec<_>>()), mat))
        })
        .collect()
}

/// A flat ring of `n` segments in the XZ plane.
fn ring_xz(n: usize, r_in: f32, r_out: f32, thick: f32, y: f32, mat: Mat) -> Vec<Part> {
    (0..n)
        .map(|i| {
            let a0 = i as f32 / n as f32 * TAU;
            let a1 = (i as f32 + 0.94) / n as f32 * TAU;
            part(Shape::ring_segment(r_in, r_out, thick, a0, a1).rot_x(FRAC_PI_2).at_xyz(0.0, y, 0.0), mat)
        })
        .collect()
}

fn around(n: usize, r: f32, y: f32, phase: f32) -> impl Iterator<Item = (f32, Vec3)> {
    (0..n).map(move |i| {
        let a = i as f32 / n as f32 * TAU + phase;
        (a, vec3(a.cos() * r, y, a.sin() * r))
    })
}

fn blinkers(m: Model, n: usize, r: f32, y: f32, color: Vec3) -> Model {
    around(n, r, y, 0.3).fold(m, |m, (_, p)| m.glow(glow(Blink, p, color, 4.0)))
}

// ---- cores --------------------------------------------------------------------------

/// Wedge: a stepped octagonal citadel with blade arms and a radar mast.
fn citadel(s: &Site) -> Model {
    let tiers = [(-22.0, 4.0, 64.0, 58.0), (4.0, 22.0, 46.0, 40.0), (22.0, 38.0, 32.0, 26.0), (38.0, 64.0, 15.0, 12.0)];
    let mut parts: Vec<Part> = tiers
        .iter()
        .enumerate()
        .flat_map(|(i, &(y0, y1, r0, r1))| lathe(8, &[(y0, r0), (y1, r1)], s.paint, |_, p| if i < 3 { p.layer(s.windows(4 - i as u32, 0.2, 0.8, i as f32)) } else { p }))
        .collect();
    parts.extend(lathe(8, &[(-70.0, 8.0), (-40.0, 38.0), (-22.0, 64.0)], s.second, |i, p| if i == 1 { p.layer(s.strip(0.5, 0.6)) } else { p }));
    // Blade arms out to the docking pylons.
    let arms = if s.h[0] < 0.5 { 3 } else { 4 };
    for (a, _) in around(arms, 0.0, 0.0, FRAC_PI_2 + PI / arms as f32) {
        let d = vec3(a.cos(), 0.0, a.sin());
        let side = d.cross(Vec3::Y);
        let (r0, r1) = (55.0, 118.0);
        parts.push(part(Shape::from_points([d * r0 + side * 10.0 + Vec3::Y * 2.0, d * r0 - side * 10.0 + Vec3::Y * 2.0, d * r0 + side * 10.0 - Vec3::Y * 12.0, d * r0 - side * 10.0 - Vec3::Y * 12.0, d * r1 + side * 3.0 - Vec3::Y * 2.0, d * r1 - side * 3.0 - Vec3::Y * 2.0, d * r1 - Vec3::Y * 8.0]), s.paint).layer(Layer::paint(Vec3::Y).band(0.75, 1.0)));
        parts.push(part(Shape::cylinder(8, 5.0, 26.0).rot_x(FRAC_PI_2).at(d * r1 + Vec3::Y * 6.0), s.second));
    }
    // The radar mast turns.
    let mast = vec![
        part(Shape::cylinder(6, 2.0, 30.0).rot_x(FRAC_PI_2).at_xyz(0.0, 78.0, 0.0), s.metal).on(1),
        part(Shape::cuboid(36.0, 3.0, 5.0).at_xyz(0.0, 92.0, 0.0), s.second).on(1),
        part(Shape::cuboid(30.0, 8.0, 1.0).at_xyz(0.0, 96.0, 2.5), s.metal).on(1),
    ];
    let m = Model::new().bone(0, Vec3::ZERO).with_all(super::greeble::greeble_all(parts, super::greeble::Greebles::new(1.8, 2.5, 31).facing(Facing::Toward(Vec3::Y)))).with_all(mast);
    m.glow(glow(Blink, vec3(0.0, 100.0, 0.0), RED, 6.0))
}

/// Lancer: a needle spire threaded through turning habitat rings.
fn spire(s: &Site) -> Model {
    let prof = [(-130.0, 2.0), (-105.0, 10.0), (-70.0, 13.0), (-20.0, 16.0), (40.0, 14.0), (90.0, 10.0), (130.0, 4.0), (165.0, 0.6)];
    let mut parts = lathe(12, &prof, s.paint, |i, p| match i {
        2 => p.layer(Layer::paint(Vec3::Y).band(0.35, 0.65).rows(2)),
        3 | 4 => p.layer(s.windows(10, 0.1, 0.9, i as f32)),
        _ => p,
    });
    parts.extend(lathe(16, &[(-140.0, 14.0), (-128.0, 9.0)], s.metal, |_, p| p));
    let rings: &[(f32, f32)] = if s.h[1] < 0.5 { &[(0.0, 92.0)] } else { &[(-30.0, 96.0), (60.0, 64.0)] };
    let mut turn = vec![];
    for (k, &(y, r)) in rings.iter().enumerate() {
        turn.extend(ring_xz(20, r - 16.0, r, 12.0, y, s.paint).into_iter().enumerate().map(|(i, p)| if i % 5 == 0 { p.layer(s.strip(0.4, 0.6)) } else { p.layer(s.windows(5, 0.15, 0.85, 10.0 + i as f32 + k as f32)) }));
        for (a, _) in around(3, 0.0, 0.0, k as f32) {
            let d = vec3(a.cos(), 0.0, a.sin());
            turn.push(part(beam(d * 14.0 + Vec3::Y * y, d * (r - 15.0) + Vec3::Y * y, 2.2), s.second));
        }
        turn.extend(ring_xz(12, 15.0, 22.0, 8.0, y, s.second));
    }
    let turn: Vec<Part> = turn.into_iter().map(|p| p.on(1)).collect();
    Model::new().bone(0, Vec3::ZERO).with_all(parts).with_all(turn).glow(glow(Blink, vec3(0.0, 168.0, 0.0), RED, 6.0)).glow(glow(Steady, vec3(0.0, -140.0, 0.0), s.lamp_color, 14.0))
}

/// Frame: an open lattice cube with modules clamped inside, a crane on top.
fn lattice(s: &Site, g: &mut Gen) -> Model {
    let (hx, hy, hz) = (62.0, 46.0, 62.0);
    let r = 2.4;
    let mut parts = vec![];
    // Edges of the cube and mid-span posts.
    for (a, b) in [((-1.0, -1.0), (1.0, -1.0)), ((-1.0, 1.0), (1.0, 1.0))] {
        for z in [-1.0, 1.0] {
            parts.push(part(beam(vec3(a.0 * hx, a.1 * hy, z * hz), vec3(b.0 * hx, b.1 * hy, z * hz), r), s.second));
            parts.push(part(beam(vec3(z * hx, a.1 * hy, a.0 * hz), vec3(z * hx, b.1 * hy, b.0 * hz), r), s.second));
        }
    }
    for x in [-1.0, 0.0, 1.0] {
        for z in [-1.0, 0.0, 1.0] {
            if x == 0.0 && z == 0.0 {
                continue;
            }
            parts.push(part(beam(vec3(x * hx, -hy, z * hz), vec3(x * hx, hy, z * hz), r), s.second));
        }
    }
    // Modules: containers and tanks in bays.
    for bx in [-1.0, 1.0] {
        for bz in [-1.0, 1.0] {
            for by in [-0.5, 0.5] {
                let at = vec3(bx * hx * 0.5, by * hy, bz * hz * 0.5);
                let p = if g.chance(0.4) {
                    part(Shape::cylinder(12, 16.0, 48.0).at(at), Brushed).round(4.0)
                } else {
                    part(Shape::chamfered(48.0, 34.0, 50.0, 2.0).at(at), if g.chance(0.25) { s.trim } else { s.paint }).layer(Layer::paint(Vec3::Y).facing(Facing::Side).band(0.1, 0.2))
                };
                parts.push(p);
            }
        }
    }
    // The control block, glazed, on the front face.
    parts.push(part(Shape::chamfered(60.0, 30.0, 30.0, 4.0).at_xyz(0.0, hy * 0.6, hz + 6.0), s.paint).layer(Layer::windows(Vec3::Y).facing(Facing::Toward(Vec3::Z)).band(0.45, 0.8).rows(2).pitch(1.6).glow(2.6)));
    parts.push(part(Shape::cuboid(64.0, 6.0, 8.0).at_xyz(0.0, hy * 0.6 - 18.0, hz + 18.0), s.second).layer(Layer::overlay(Hazard, Vec3::X).band(0.0, 1.0).facing(Facing::Any)));
    // A crane on the roof, turning.
    let crane = vec![
        part(Shape::cylinder(8, 5.0, 20.0).rot_x(FRAC_PI_2).at_xyz(0.0, hy + 10.0, 0.0), s.second).on(1),
        part(beam(vec3(-20.0, hy + 22.0, 0.0), vec3(90.0, hy + 22.0, 0.0), 2.6), Hazard).on(1),
        part(beam(vec3(80.0, hy + 22.0, 0.0), vec3(80.0, hy - 6.0, 0.0), 0.6), s.metal).on(1),
        part(Shape::cuboid(10.0, 10.0, 10.0).at_xyz(-22.0, hy + 22.0, 0.0), s.second).on(1),
    ];
    let parts = super::greeble::greeble_all(parts, super::greeble::Greebles::new(1.6, 2.0, 41).facing(Facing::Toward(Vec3::Y)));
    Model::new().bone(0, Vec3::ZERO).with_all(parts).with_all(crane).glow(glow(Blink, vec3(90.0, hy + 22.0, 0.0), AMBER, 5.0))
}

/// Seed: a great glowing bulb with satellite pods on stalks and petals.
fn bloom(s: &Site) -> Model {
    let seam = Layer::strip(s.lamp, Vec3::Y).facing(Facing::Side).band(0.48, 0.52).pitch(4.0).glow(3.0);
    let mut parts = vec![part(Shape::sphere(96, 52.0).scale(vec3(1.0, 1.25, 1.0)), s.paint).smooth().layer(seam)];
    let n = 5 + (s.h[1] * 3.0) as usize;
    for (a, p) in around(n, 74.0, 0.0, 0.2) {
        let y = (a * 3.0).sin() * 30.0;
        let at = p + Vec3::Y * y;
        let r = 18.0 + (a * 7.0).sin().abs() * 9.0;
        parts.push(part(Shape::sphere(48, r).scale(vec3(1.0, 1.2, 1.0)), if (a * 5.0).sin() > 0.0 { s.paint } else { s.trim }).smooth().layer(Layer::strip(s.lamp, Vec3::Y).facing(Facing::Side).band(0.47, 0.53).pitch(2.0).glow(2.5)).map_shape(|sh| sh.at(at)));
        parts.push(part(Shape::capsule(12, 4.0, 74.0).rotate(glam::Quat::from_rotation_arc(Vec3::Z, at.normalize())).at(at * 0.5), s.second).smooth());
    }
    // Petals underneath, swept down.
    let petals: Vec<Part> = around(6, 0.0, 0.0, 0.0)
        .map(|(a, _)| {
            let d = vec3(a.cos(), 0.0, a.sin());
            let root = d * 30.0 - Vec3::Y * 50.0;
            let tip = d * 95.0 - Vec3::Y * 120.0;
            let side = d.cross(Vec3::Y);
            part(Shape::from_points([root, root - Vec3::Y * 10.0, (root + tip) * 0.5 + side * 16.0, (root + tip) * 0.5 - side * 16.0, tip, (root + tip) * 0.5 + d * 4.0]), s.trim).soft().on(1)
        })
        .collect();
    let m = Model::new().bone(0, Vec3::ZERO).with_all(parts).with_all(petals).glow(glow(Steady, vec3(0.0, -66.0, 0.0), s.lamp_color, 26.0));
    m.glow(glow(Steady, vec3(0.0, 66.0, 0.0), s.lamp_color, 12.0))
}

/// Saucer: a great disc with a domed crown and a turning outer ring.
fn disc(s: &Site) -> Model {
    let mut parts = vec![part(Shape::lens(48, 92.0, 30.0), s.paint).soft()];
    parts.extend((0..24).map(|i| {
        let a0 = i as f32 / 24.0 * TAU;
        part(Shape::ring_segment(90.0, 94.0, 7.0, a0, a0 + TAU / 24.0 * 0.98).rot_x(FRAC_PI_2), s.second).layer(Layer::windows(Vec3::Y).around(Vec3::ZERO).facing(Facing::Out).band(0.2, 0.8).rows(1).pitch(1.6).glow(2.4).seed(i as f32))
    }));
    parts.push(part(Shape::lens(32, 46.0, 26.0).at_xyz(0.0, 14.0, 0.0), s.paint).soft().layer(Layer::paint(Vec3::Y).band(0.0, 0.25)));
    parts.push(part(Shape::sphere(40, 18.0).scale(vec3(1.0, 0.6, 1.0)).at_xyz(0.0, 26.0, 0.0), Glass).smooth());
    parts.extend(lathe(16, &[(-12.0, 30.0), (-40.0, 16.0), (-70.0, 10.0), (-84.0, 2.0)], s.second, |i, p| if i == 1 { p.layer(s.strip(0.4, 0.6)) } else { p }));
    let ring: Vec<Part> = ring_xz(28, 112.0, 124.0, 8.0, 0.0, s.paint)
        .into_iter()
        .enumerate()
        .map(|(i, p)| if i % 7 == 0 { p.layer(s.strip(0.3, 0.7)) } else { p })
        .chain(around(4, 0.0, 0.0, PI / 4.0).map(|(a, _)| {
            let d = vec3(a.cos(), 0.0, a.sin());
            part(beam(d * 92.0, d * 113.0, 2.0), s.second)
        }))
        .map(|p| p.on(1))
        .collect();
    Model::new().bone(0, Vec3::ZERO).with_all(parts).with_all(ring).glow(glow(Steady, vec3(0.0, -86.0, 0.0), s.lamp_color, 10.0))
}

/// Cathedral: a central tower and its lesser spires, buttressed and gilt.
fn minster(s: &Site) -> Model {
    let tall = |r: f32, y0: f32, y1: f32, seed: f32| -> Vec<Part> {
        let mut v = lathe(6, &[(y0, r * 1.25), (y0 + (y1 - y0) * 0.2, r), (y1, r * 0.85)], s.paint, |i, p| if i == 1 { p.layer(Layer::windows(Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(0.1, 0.92).rows(((y1 - y0) / 7.0) as u32).pitch(1.1).glow(2.8).seed(seed)) } else { p });
        v.extend(lathe(6, &[(y1, r * 1.05), (y1 + 4.0, r * 1.05)], s.metal, |_, p| p));
        v.extend(lathe(6, &[(y1 + 4.0, r * 0.9), (y1 + r * 4.5, 0.4)], s.paint, |_, p| p.layer(Layer::paint(Vec3::Y).band(0.0, 0.15))));
        v
    };
    let mut parts = tall(17.0, -40.0, 120.0, 1.0);
    parts.extend(lathe(8, &[(-90.0, 6.0), (-60.0, 40.0), (-40.0, 62.0), (-28.0, 62.0)], s.second, |i, p| if i == 2 { p.layer(s.windows(2, 0.2, 0.8, 5.0)) } else { p }));
    for (k, (a, p)) in around(4, 44.0, 0.0, PI / 4.0).enumerate() {
        let top = 60.0 + (k % 2) as f32 * 22.0;
        parts.extend(tall(9.0, -30.0, top, 3.0 + k as f32).into_iter().map(|q| q.map_shape(|sh| sh.at(p))));
        let d = vec3(a.cos(), 0.0, a.sin());
        // Buttress from the lesser spire down to the platform rim.
        parts.push(part(blade(p + Vec3::Y * (top * 0.6), p + Vec3::Y * (top * 0.45), d * 80.0 - Vec3::Y * 30.0, d * 78.0 - Vec3::Y * 36.0, 2.5), s.second));
        // Flying arch to the great tower.
        parts.push(part(beam(p + Vec3::Y * (top * 0.8), d * 16.0 + Vec3::Y * (top * 0.95 + 10.0), 2.0), s.metal));
    }
    let halo: Vec<Part> = ring_xz(16, 26.0, 30.0, 3.0, 132.0, s.metal).into_iter().map(|p| p.on(1)).collect();
    Model::new().bone(0, Vec3::ZERO).with_all(parts).with_all(halo).glow(glow(Steady, vec3(0.0, 120.0 + 17.0 * 4.5, 0.0), s.lamp_color, 8.0)).glow(glow(Steady, vec3(0.0, 132.0, 0.0), AMBER, 16.0))
}

/// Deco: a streamlined tower of rounded tiers on swept fins, a chrome
/// needle and a turning observation ring.
fn tower(s: &Site) -> Model {
    let prof = [(-90.0, 6.0), (-70.0, 30.0), (-30.0, 42.0), (10.0, 40.0), (40.0, 32.0), (60.0, 24.0), (90.0, 14.0), (110.0, 4.0)];
    let parts_main = lathe(24, &prof, s.paint, |i, p| {
        let p = p.soft();
        match i {
            2 | 4 => p.layer(Layer::paint(Vec3::Y).band(0.4, 0.62).rows(2)),
            3 => p.layer(s.windows(6, 0.1, 0.9, 3.0)),
            5 => p.layer(s.windows(3, 0.2, 0.8, 4.0)),
            _ => p,
        }
    });
    let mut parts = parts_main;
    parts.push(part(Shape::cylinder(8, 1.4, 60.0).rot_x(FRAC_PI_2).at_xyz(0.0, 135.0, 0.0), Chrome).sharp());
    parts.push(part(Shape::sphere(24, 4.0).at_xyz(0.0, 166.0, 0.0), Chrome).smooth());
    for (a, _) in around(if s.h[7] < 0.5 { 3 } else { 4 }, 0.0, 0.0, FRAC_PI_2) {
        let d = vec3(a.cos(), 0.0, a.sin());
        parts.push(part(blade(d * 30.0 - Vec3::Y * 20.0, d * 26.0 - Vec3::Y * 80.0, d * 100.0 - Vec3::Y * 70.0, d * 96.0 - Vec3::Y * 110.0, 4.0), s.paint).layer(Layer::paint(Vec3::Y).band(0.0, 0.18)));
    }
    let ring: Vec<Part> = ring_xz(32, 64.0, 74.0, 10.0, 25.0, s.second)
        .into_iter()
        .map(|p| p.layer(Layer::windows(Vec3::Y).around(Vec3::ZERO).facing(Facing::Out).band(0.25, 0.75).rows(2).pitch(1.4).glow(2.4)))
        .chain(around(4, 0.0, 0.0, 0.0).map(|(a, _)| {
            let d = vec3(a.cos(), 0.0, a.sin());
            part(beam(d * 38.0 + Vec3::Y * 25.0, d * 65.0 + Vec3::Y * 25.0, 1.6), Chrome)
        }))
        .map(|p| p.soft().on(1))
        .collect();
    Model::new().bone(0, Vec3::ZERO).with_all(parts).with_all(ring).glow(glow(Blink, vec3(0.0, 170.0, 0.0), RED, 5.0))
}

/// Pirates: a hollowed rock with scrap welded on.
fn den(s: &Site, g: &mut Gen) -> Model {
    let junk: Vec<Part> = (0..14)
        .map(|i| {
            let sz = vec3(g.range(10.0, 34.0), g.range(8.0, 22.0), g.range(10.0, 40.0));
            let p = g.unit_vec3() * g.range(10.0, 48.0);
            let mat = [s.second, DarkPlate, s.paint, s.second, s.paint, Hull][i % 6];
            let pt = part(Shape::cuboid(sz.x, sz.y, sz.z).rot_y(g.range(0.0, 3.0)).rot_x(g.range(-0.4, 0.4)).at(p), mat);
            if i % 3 == 0 { pt.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.25, 0.75).rows(3).pitch(1.4).seed(i as f32)) } else { pt }
        })
        .collect();
    let spikes: Vec<Part> = (0..8).map(|_| {
        let d = g.unit_vec3();
        part(Shape::cone(4, 3.0, g.range(20.0, 40.0)).rotate(glam::Quat::from_rotation_arc(Vec3::NEG_Z, d)).at(d * 48.0), s.metal).sharp()
    }).collect();
    let m = Model::new()
        .bone(0, Vec3::ZERO)
        .with(part(Shape::sphere(50, 28.0).jitter(g, 6.0), Rock))
        .with_all(super::greeble::greeble_all(junk, super::greeble::Greebles::new(1.5, 3.0, 17)))
        .with_all(spikes)
        .with(part(Shape::cuboid(12.0, 4.0, 4.0).at_xyz(0.0, 0.0, 60.0), Windows));
    blinkers(m, 6, 56.0, 0.0, RED)
}

// ---- works: what the station's trade adds -------------------------------------------------

fn works(s: &Site, g: &mut Gen) -> Vec<Part> {
    let low = -55.0;
    match s.kind {
        StationKind::Hub => around(3, 0.0, 0.0, 0.5)
            .flat_map(|(a, _)| {
                let d = vec3(a.cos(), 0.0, a.sin());
                [part(beam(d * 50.0 + Vec3::Y * low, d * 150.0 + Vec3::Y * low, 1.6), s.second), part(Shape::cuboid(70.0, 0.8, 24.0).rot_y(-a).at(d * 112.0 + Vec3::Y * low), Solar)]
            })
            .collect(),
        StationKind::Refinery => around(4, 105.0, low, 0.4)
            .flat_map(|(a, p)| {
                let d = vec3(a.cos(), 0.0, a.sin());
                [
                    part(Shape::sphere(40, 17.0).at(p), s.second).smooth().layer(Layer::paint(Vec3::Y).band(0.46, 0.54)),
                    part(beam(d * 40.0 + Vec3::Y * low, p - d * 16.0, 2.0), s.metal),
                    part(Shape::cylinder(8, 3.0, 26.0).rot_x(FRAC_PI_2).at(p + Vec3::Y * 26.0), Rust),
                    part(Shape::cylinder(8, 3.4, 1.5).rot_x(FRAC_PI_2).at(p + Vec3::Y * 39.0), EngineHot),
                ]
            })
            .collect(),
        StationKind::Shipyard => {
            let z0 = -100.0;
            (0..5)
                .flat_map(|i| {
                    let z = z0 - i as f32 * 18.0;
                    let pillar = |x: f32| part(Shape::cuboid(4.0, 70.0, 4.0).at_xyz(x, low + 20.0, z), Hull).layer(Layer::overlay(Hazard, Vec3::Y).band(0.0, 0.12).facing(Facing::Any));
                    [pillar(-36.0), pillar(36.0), part(Shape::cuboid(76.0, 3.0, 3.0).at_xyz(0.0, low + 55.0, z), s.second).layer(Layer::strip(s.lamp, Vec3::Y).facing(Facing::Side).band(0.4, 0.6).pitch(4.0))]
                })
                .chain([
                    part(beam(vec3(0.0, low + 40.0, -40.0), vec3(0.0, low + 40.0, z0), 3.0), s.second),
                    part(Shape::chamfered(22.0, 14.0, 60.0, 3.0).taper(0.5).at_xyz(0.0, low + 18.0, z0 - 36.0), Plate),
                ])
                .collect()
        }
        StationKind::Farm => around(6, 120.0, low + 10.0, 0.0)
            .flat_map(|(a, p)| {
                let d = vec3(a.cos(), 0.0, a.sin());
                [part(Shape::sphere(40, 18.0).scale(vec3(1.0, 0.6, 1.0)).at(p), Glass).smooth(), part(Shape::cylinder(16, 19.0, 4.0).rot_x(FRAC_PI_2).at(p - Vec3::Y * 2.0), s.second), part(beam(d * 50.0 + Vec3::Y * (low + 8.0), p - d * 18.0, 1.6), s.second)]
            })
            .collect(),
        StationKind::Foundry => around(3, 100.0, low, 0.9)
            .flat_map(|(a, p)| {
                let d = vec3(a.cos(), 0.0, a.sin());
                [
                    part(Shape::chamfered(32.0, 30.0, 32.0, 4.0).rot_y(-a).at(p), s.second),
                    part(Shape::cuboid(14.0, 4.0, 33.0).rot_y(-a).at(p + Vec3::Y * 10.0), EngineHot),
                    part(beam(d * 45.0 + Vec3::Y * low, p - d * 16.0, 3.0), s.second),
                ]
            })
            .collect(),
        StationKind::Outpost => {
            let n = 3;
            around(n, 46.0, -20.0, g.range(0.0, 1.0)).map(|(a, p)| part(Shape::chamfered(16.0, 14.0, 16.0, 2.0).rot_y(-a).at(p), s.paint).layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.2, 0.8).rows(3).pitch(1.3).seed(a))).collect()
        }
        StationKind::Den => vec![],
    }
}

/// Docking arm along +Z with a lit approach.
fn dock(s: &Site, scale: f32) -> Model {
    Model::new()
        .with(part(Shape::cuboid(8.0, 8.0, 70.0).at_xyz(0.0, -6.0, 80.0 * scale + 10.0), Hull).layer(Layer::strip(s.lamp, Vec3::Y).facing(Facing::Side).band(0.15, 0.3).pitch(3.0)))
        .with(part(Shape::cuboid(16.0, 14.0, 10.0).at_xyz(0.0, -6.0, 80.0 * scale + 48.0), s.second).layer(Layer::overlay(Hazard, Vec3::Z).band(0.55, 1.0).facing(Facing::Any)))
        .glow(glow(Steady, vec3(0.0, -6.0, 80.0 * scale + 55.0), CYAN, 8.0))
}

/// The station model for a kind and owner.
pub fn station(kind: StationKind, f: FactionId) -> Model {
    let fac = f.get();
    let (paint, second, trim, metal) = structure_palette(&fac);
    let s = Site { paint, second, trim, metal, lamp: super::structures::lamp(f), lamp_color: fac.lamp, kind, h: fac.language.habits };
    let mut g = Gen::seeded(fac.seed ^ 0x57a7);
    let school = fac.language.school;
    let core = match (kind, school) {
        (StationKind::Den, _) | (_, School::Junker) => den(&s, &mut g),
        (_, School::Wedge) => citadel(&s),
        (_, School::Lancer) => spire(&s),
        (_, School::Frame) => lattice(&s, &mut g),
        (_, School::Seed) => bloom(&s),
        (_, School::Saucer) => disc(&s),
        (_, School::Cathedral) => minster(&s),
        (_, School::Deco) => tower(&s),
    };
    // Outposts are the same school at two-thirds scale.
    let k = if s.small() { 0.62 } else { 1.0 };
    let core = if k < 1.0 { Model { parts: core.parts.into_iter().map(|p| p.map_shape(|sh| sh.scale_all(k))).collect(), glows: core.glows.into_iter().map(|gl| crate::gfx::model::Glow { pos: gl.pos * k, size: gl.size * k, ..gl }).collect(), ..core } } else { core };
    let d = if kind == StationKind::Den { Model::new() } else { dock(&s, k) };
    let m = Model { parts: core.parts.into_iter().chain(works(&s, &mut g)).chain(d.parts).collect(), glows: core.glows.into_iter().chain(d.glows).collect(), ..core };
    blinkers(m, 6, 100.0 * k, -50.0 * k, AMBER).liveried(fac.paint, fac.trim)
}
