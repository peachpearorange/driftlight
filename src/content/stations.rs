//! Stations, grown from the owning faction's genome.
//!
//! The superstructure grows by the same rule as the faction's ships
//! (`shipgen::superstructure`): upright, radial, a level deeper, on struts.
//! On top of it go a turning habitat ring (bone 1) if the genes run that
//! way, the *works* the station's trade needs (tanks for a refinery,
//! gantries for a yard, domes for a farm) and a docking arm along +Z.
//! Pirates squat in hollowed rocks instead.

use super::shipgen::{beam, structure_palette};
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, Facing, GlowKind::*, Layer, Model, Part};
use crate::rng::Gen;
use crate::sim::data::{FactionId, StationKind};
use glam::{vec3, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

crate::tweaks! {
    pub struct Tweaks {}
}

const AMBER: Vec3 = Vec3::new(1.0, 0.75, 0.35);
const RED: Vec3 = Vec3::new(1.0, 0.25, 0.2);
const CYAN: Vec3 = Vec3::new(0.4, 0.9, 1.0);

/// What a core builder may consult.
struct Site {
    paint: Mat,
    second: Mat,
    metal: Mat,
    lamp: Mat,
    kind: StationKind,
}

impl Site {
    fn windows(&self, rows: u32, lo: f32, hi: f32, seed: f32) -> Layer {
        Layer::windows(Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(lo, hi).rows(rows).pitch(1.1).glow(1.3).seed(seed)
    }
    fn strip(&self, lo: f32, hi: f32) -> Layer {
        Layer::strip(self.lamp, Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(lo, hi).pitch(5.0)
    }
    fn small(&self) -> bool {
        self.kind == StationKind::Outpost
    }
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

// ---- the superstructure ---------------------------------------------------------------

// DECISION habitat-rings [inferred]: Stations get a turning habitat ring, sized to the superstructure and lined with windows and light strips, when the owner's genome has a ring gene above 0.35 or low symmetry.
/// A habitat ring that turns (bone 1), sized to the superstructure: one
/// continuous crisp-edged hull, its sections butted end to end, girdled by
/// structural frames every few sections.
fn habitat(s: &Site, r: f32, y: f32) -> Vec<Part> {
    let n = 24;
    let mut v: Vec<Part> = (0..n)
        .map(|i| {
            let (a0, a1) = (i as f32 / n as f32 * TAU, (i as f32 + 1.0) / n as f32 * TAU);
            // Alternate sections stand a few cm proud: neighbours' hulls overlap
            // a sliver at the inner rim and mustn't share its plane.
            let k = (i % 2) as f32 * 0.06;
            let p = part(Shape::ring_segment(r - 14.0 - k, r + k, 11.0 + k * 2.0, a0, a1).rot_x(FRAC_PI_2).at_xyz(0.0, y, 0.0), s.paint).sharp();
            if i % 6 == 0 { p.layer(s.strip(0.4, 0.6)) } else { p.layer(s.windows(4, 0.15, 0.85, 10.0 + i as f32)) }
        })
        .collect();
    v.extend((0..n / 3).map(|i| {
        let a = (i * 3) as f32 / n as f32 * TAU;
        part(Shape::ring_segment(r - 15.0, r + 1.2, 13.0, a - 0.012, a + 0.012).rot_x(FRAC_PI_2).at_xyz(0.0, y, 0.0), s.second).sharp()
    }));
    v.extend(around(4, 0.0, 0.0, 0.3).map(|(a, _)| {
        let d = vec3(a.cos(), 0.0, a.sin());
        part(beam(Vec3::Y * y, d * (r - 12.0) + Vec3::Y * y, 2.4), s.second)
    }));
    v.into_iter().map(|p| p.on(1)).collect()
}

// DECISION pirate-dens [deliberate]: Pirate dens aren't grown like other stations: they're a hollowed rock with scrap boxes and spikes welded on, ringed by red blinkers.
//   why: raiders squat; they don't build.
/// Pirates: a hollowed rock with scrap welded on.
fn den(s: &Site, g: &mut Gen) -> Model {
    let junk: Vec<Part> = (0..14)
        .map(|i| {
            let sz = vec3(g.range(12.0, 34.0), g.range(10.0, 22.0), g.range(12.0, 40.0));
            let p = g.unit_vec3() * g.range(8.0, 24.0);
            let mat = [s.second, DarkPlate, s.paint, s.second, s.paint, Hull][i % 6];
            let pt = part(Shape::cuboid(sz.x, sz.y, sz.z).rot_y(g.range(0.0, 3.0)).rot_x(g.range(-0.4, 0.4)).at(p), mat);
            if i % 3 == 0 { pt.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.25, 0.75).rows(3).pitch(1.4).seed(i as f32)) } else { pt }
        })
        .collect();
    let spikes: Vec<Part> = (0..8).map(|_| {
        let d = g.unit_vec3();
        part(Shape::cone(4, 3.5, g.range(22.0, 42.0)).rotate(glam::Quat::from_rotation_arc(Vec3::NEG_Z, d)).at(d * 24.0), s.metal).sharp()
    }).collect();
    let m = Model::new()
        .bone(0, Vec3::ZERO)
        .with(part(Shape::sphere(50, 28.0).jitter(g, 5.0), Rock))
        .with_all(super::greeble::greeble_all(junk, super::greeble::Greebles::new(1.5, 3.0, 17)))
        .with_all(spikes)
        .with(part(Shape::cuboid(10.0, 6.0, 42.0).at_xyz(0.0, 0.0, 22.0), s.second))
        .with(part(Shape::cuboid(12.0, 5.0, 5.0).at_xyz(0.0, 0.0, 44.0), Windows));
    blinkers(m, 6, 56.0, 0.0, RED)
}

// ---- works: what the station's trade adds -------------------------------------------------

// DECISION station-works [deliberate]: Under the superstructure, each station kind adds the works its trade needs: solar arrays for hubs, tanks for refineries, gantries for shipyards, glass domes for farms, glowing furnaces for foundries, lit modules for outposts.
//   why: you can tell what a station does from its silhouette.
fn works(s: &Site, g: &mut Gen, scale: f32) -> Vec<Part> {
    let low = -55.0 * scale;
    match s.kind {
        StationKind::Hub => around(3, 0.0, 0.0, 0.5)
            .flat_map(|(a, _)| {
                let d = vec3(a.cos(), 0.0, a.sin());
                [part(beam(Vec3::Y * low, d * 150.0 + Vec3::Y * low, 2.0), s.second), part(Shape::cuboid(70.0, 0.8, 24.0).rot_y(-a).at(d * 112.0 + Vec3::Y * low), Solar)]
            })
            .collect(),
        StationKind::Refinery => around(4, 105.0, low, 0.4)
            .flat_map(|(a, p)| {
                let d = vec3(a.cos(), 0.0, a.sin());
                [
                    part(Shape::sphere(40, 17.0).at(p), s.second).smooth().layer(Layer::paint(Vec3::Y).band(0.46, 0.54)),
                    part(beam(Vec3::Y * low, p - d * 14.0, 2.2), s.metal),
                    part(Shape::cylinder(8, 3.0, 26.0).rot_x(FRAC_PI_2).at(p + Vec3::Y * 26.0), Rust),
                    part(Shape::cylinder(8, 3.4, 1.5).rot_x(FRAC_PI_2).at(p + Vec3::Y * 39.0), EngineHot),
                ]
            })
            .collect(),
        StationKind::Shipyard => {
            let z0 = -100.0;
            let z_end = z0 - 4.0 * 18.0;
            let y_top = low + 55.0;
            let y_bot = low - 12.0;
            (0..5)
                .flat_map(|i| {
                    let z = z0 - i as f32 * 18.0;
                    let pillar = |x: f32| part(Shape::cuboid(4.0, 70.0, 4.0).at_xyz(x, low + 20.0, z), Hull).layer(Layer::overlay(Hazard, Vec3::Y).band(0.0, 0.12).facing(Facing::Any));
                    [
                        pillar(-36.0),
                        pillar(36.0),
                        part(Shape::cuboid(76.0, 3.0, 3.0).at_xyz(0.0, y_top, z), s.second).layer(Layer::strip(s.lamp, Vec3::Y).facing(Facing::Side).band(0.4, 0.6).pitch(4.0)),
                        part(Shape::cuboid(76.0, 2.5, 2.5).at_xyz(0.0, y_bot, z), s.second),
                    ]
                })
                .chain([
                    // Main dorsal spine anchoring the entire gantry solidly to the station core.
                    part(beam(vec3(0.0, y_top, 0.0), vec3(0.0, y_top, z_end), 3.4), s.second),
                    // Longitudinal top and bottom rails tying all five gantry arches together.
                    part(beam(vec3(-36.0, y_top, z0), vec3(-36.0, y_top, z_end), 2.0), s.second),
                    part(beam(vec3(36.0, y_top, z0), vec3(36.0, y_top, z_end), 2.0), s.second),
                    part(beam(vec3(-36.0, y_bot, z0), vec3(-36.0, y_bot, z_end), 1.8), s.second),
                    part(beam(vec3(36.0, y_bot, z0), vec3(36.0, y_bot, z_end), 1.8), s.second),
                    // Cradle struts holding the hull under construction.
                    part(beam(vec3(0.0, y_bot, z0 - 18.0), vec3(0.0, low + 18.0, z0 - 18.0), 2.2), s.metal),
                    part(beam(vec3(0.0, y_bot, z0 - 54.0), vec3(0.0, low + 18.0, z0 - 54.0), 2.2), s.metal),
                    part(Shape::chamfered(22.0, 14.0, 60.0, 3.0).taper(0.5).at_xyz(0.0, low + 18.0, z0 - 36.0), Plate),
                ])
                .collect()
        }
        StationKind::Farm => around(6, 120.0, low + 10.0, 0.0)
            .flat_map(|(a, p)| {
                let d = vec3(a.cos(), 0.0, a.sin());
                [part(Shape::sphere(40, 18.0).scale(vec3(1.0, 0.6, 1.0)).at(p), Glass).smooth(), part(Shape::cylinder(16, 19.0, 4.0).rot_x(FRAC_PI_2).at(p - Vec3::Y * 2.0), s.second), part(beam(Vec3::Y * (low + 8.0), p - d * 16.0, 2.0), s.second)]
            })
            .collect(),
        StationKind::Foundry => around(3, 100.0, low, 0.9)
            .flat_map(|(a, p)| {
                let d = vec3(a.cos(), 0.0, a.sin());
                [
                    part(Shape::chamfered(32.0, 30.0, 32.0, 4.0).rot_y(-a).at(p), s.second),
                    part(Shape::cuboid(14.0, 4.0, 33.0).rot_y(-a).at(p + Vec3::Y * 10.0), EngineHot),
                    part(beam(Vec3::Y * low, p - d * 14.0, 3.0), s.second),
                ]
            })
            .collect(),
        StationKind::Outpost => {
            let n = 3;
            around(n, 46.0, low, g.range(0.0, 1.0))
                .flat_map(|(a, p)| {
                    [
                        part(beam(Vec3::Y * low, p, 2.0), s.second),
                        part(Shape::chamfered(16.0, 14.0, 16.0, 2.0).rot_y(-a).at(p), s.paint).layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(0.2, 0.8).rows(3).pitch(1.3).seed(a)),
                    ]
                })
                .collect()
        }
        StationKind::Den => vec![],
    }
}

// DECISION docking-arm [inferred]: Every station except a den has a docking arm with a lit approach strip and a hazard-striped collar.
/// Docking arm along +Z with a lit approach, anchored solidly into the station core.
fn dock(s: &Site, scale: f32) -> Model {
    let tip = 80.0 * scale + 45.0;
    Model::new()
        .with(part(Shape::cuboid(8.0, 8.0, tip).at_xyz(0.0, -6.0, tip * 0.5), Hull).layer(Layer::strip(s.lamp, Vec3::Y).facing(Facing::Side).band(0.15, 0.3).pitch(3.0)))
        .with(part(Shape::cuboid(16.0, 14.0, 10.0).at_xyz(0.0, -6.0, 80.0 * scale + 48.0), s.second).layer(Layer::overlay(Hazard, Vec3::Z).band(0.55, 1.0).facing(Facing::Any)))
        .glow(glow(Steady, vec3(0.0, -6.0, 80.0 * scale + 55.0), CYAN, 8.0))
}

/// The station model for a kind and owner: a superstructure grown from the
/// owner's genome (the same rule as its ships, upright and radial), a turning
/// habitat ring if its genes run that way, the works its trade needs, and a
/// docking arm.
pub fn station(kind: StationKind, f: FactionId) -> Model {
    let fac = f.get();
    let (paint, second, _trim, metal) = structure_palette(&fac);
    let s = Site { paint, second, metal, lamp: super::structures::lamp(f), kind };
    let mut g = Gen::seeded(fac.seed ^ 0x57a7);
    let k = if s.small() { 0.62 } else { 1.0 };
    let core = if kind == StationKind::Den {
        den(&s, &mut g)
    } else {
        let m = super::shipgen::superstructure(&fac, fac.seed ^ kind as u64, 170.0 * k);
        let r = m.radius();
        let ring = fac.language.genome.get(crate::sim::design::RING) > 0.35 || fac.language.genome.get(crate::sim::design::SYM) < 0.5;
        let hab = if ring { habitat(&s, (r * 0.75).clamp(60.0, 120.0) * k.sqrt(), 0.0) } else { vec![] };
        // Central vertical spine tying the superstructure, habitat ring, docking arm and lower works into one contiguous structure.
        let spine_h = 84.0 * k;
        let spine = part(Shape::cylinder(12, 8.0 * k, spine_h).rot_x(FRAC_PI_2).at_xyz(0.0, -24.0 * k, 0.0), s.second);
        Model { parts: m.parts.into_iter().chain(std::iter::once(spine)).chain(hab).collect(), ..Model::new().bone(0, Vec3::ZERO) }.pipe_glows(m.glows)
    };
    let d = if kind == StationKind::Den { Model::new() } else { dock(&s, k) };
    let m = Model { parts: core.parts.into_iter().chain(works(&s, &mut g, k)).chain(d.parts).collect(), glows: core.glows.into_iter().chain(d.glows).collect(), ..core };
    blinkers(m, 6, 100.0 * k, -50.0 * k, AMBER).liveried(fac.paint, fac.trim)
}

trait PipeGlows {
    fn pipe_glows(self, g: Vec<crate::gfx::model::Glow>) -> Self;
}
impl PipeGlows for Model {
    fn pipe_glows(self, g: Vec<crate::gfx::model::Glow>) -> Model {
        g.into_iter().fold(self, Model::glow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_are_contiguous() {
        let kinds = [
            StationKind::Hub,
            StationKind::Refinery,
            StationKind::Shipyard,
            StationKind::Farm,
            StationKind::Foundry,
            StationKind::Outpost,
            StationKind::Den,
        ];
        let factions = [FactionId(0), FactionId(1), FactionId(7), FactionId(13), FactionId(42), FactionId(99)];
        for &f in &factions {
            for &k in &kinds {
                let m = station(k, f);
                let boxes: Vec<(Vec3, Vec3)> = m
                    .parts
                    .iter()
                    .map(|p| {
                        p.shape.points.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &q| (lo.min(q), hi.max(q)))
                    })
                    .collect();
                let n = boxes.len();
                assert!(n > 0, "{k:?} for {f:?} has no parts");
                let mut seen = vec![false; n];
                let mut stack = vec![0usize];
                seen[0] = true;
                while let Some(i) = stack.pop() {
                    let (a0, a1) = boxes[i];
                    for j in 0..n {
                        if !seen[j] {
                            let (b0, b1) = boxes[j];
                            if a0.x <= b1.x + 0.5 && a1.x + 0.5 >= b0.x && a0.y <= b1.y + 0.5 && a1.y + 0.5 >= b0.y && a0.z <= b1.z + 0.5 && a1.z + 0.5 >= b0.z {
                                seen[j] = true;
                                stack.push(j);
                            }
                        }
                    }
                }
                let isolated = seen.iter().filter(|&&s| !s).count();
                assert_eq!(isolated, 0, "{k:?} for {f:?} has {isolated}/{n} disconnected parts");
            }
        }
    }
}
