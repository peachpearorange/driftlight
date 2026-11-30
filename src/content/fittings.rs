//! Fittings drawn on hull sockets: high-slot weapons, and the mid-slot
//! modules that work from the surface. Each is built in its own space at a
//! unit footprint (+Y up off the hull, -Z forward, base on y = 0) and scaled
//! onto a `Socket` by the renderer.

use super::shipgen::beam;
use crate::geom::Shape;
use crate::gfx::materials::Mat::*;
use crate::gfx::model::{glow, part, GlowKind::*, Model, Part};
use crate::sim::data::{Turret, WeaponKind};
use crate::sim::design::ModuleKind;
use glam::{vec3, Quat, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

crate::tweaks! {
    pub struct Tweaks {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fitting {
    Weapon(WeaponKind),
    Module(ModuleKind),
}

/// What a fitting looks like: weapons by their turret, modules by kind.
#[derive(Clone, Copy)]
enum Look {
    Weapon(Turret),
    Module(ModuleKind),
}

/// Modules that sit on a utility socket; the rest live inside the hull.
pub fn on_surface(m: ModuleKind) -> bool {
    matches!(
        m,
        ModuleKind::MiningLaser
            | ModuleKind::StasisWebifier
            | ModuleKind::WarpDisruptor
            | ModuleKind::RemoteRepairer
            | ModuleKind::SurveyScanner
            | ModuleKind::Analyzer
    )
}

/// Glow colours, one per kind of emitter.
const PULSE: Vec3 = Vec3::new(0.45, 0.9, 1.0);
const BEAM: Vec3 = Vec3::new(1.0, 0.78, 0.32);
const RAIL: Vec3 = Vec3::new(0.65, 0.8, 1.0);
const READY: Vec3 = Vec3::new(1.0, 0.25, 0.2);
const BREACHER: Vec3 = Vec3::new(0.45, 0.95, 0.65);
const MINING: Vec3 = Vec3::new(1.0, 0.58, 0.2);
const WEB: Vec3 = Vec3::new(0.35, 0.6, 1.0);
const DISRUPT: Vec3 = Vec3::new(1.0, 0.2, 0.25);
const REPAIR: Vec3 = Vec3::new(0.35, 1.0, 0.45);
const SCAN: Vec3 = Vec3::new(0.75, 0.9, 1.0);
const BEACON: Vec3 = Vec3::new(1.0, 0.7, 0.3);

/// Where every fitting's upper works start: the top of the turret ring.
const DECK: f32 = 0.3;

/// An upright prism from `y0` to `y1`, radius `r_top` at the top and
/// `r_bottom` at the bottom.
fn post(n: usize, r_top: f32, r_bottom: f32, y0: f32, y1: f32) -> Shape {
    Shape::frustum(n, r_top, r_bottom, y1 - y0).rot_x(FRAC_PI_2).at_xyz(0.0, (y0 + y1) * 0.5, 0.0)
}

/// A prism along Z whose back end sits at `back`, running `len` forward.
fn barrel(n: usize, r: f32, back: Vec3, len: f32) -> Shape {
    Shape::cylinder(n, r, len).at(back - Vec3::Z * len * 0.5)
}

/// The shared mount: an armoured ring seated into the hull pad, and a
/// slewing collar on top of it.
fn ring() -> [Part; 2] {
    [
        part(post(10, 0.92, 0.97, -0.1, 0.18), DarkPlate).sharp(),
        part(post(12, 0.76, 0.8, 0.18, DECK), Gunmetal),
    ]
}

pub fn model(f: Fitting) -> Model {
    let mount = Model::new().with_all(ring());
    let f = match f {
        Fitting::Weapon(k) => Look::Weapon(k.stats().turret),
        Fitting::Module(m) => Look::Module(m),
    };
    match f {
        // Compact turret, twin short barrels with emitter tips.
        Look::Weapon(Turret::TwinEmitter) => mount
            .with(part(Shape::chamfered(1.1, 0.5, 1.2, 0.18).at_xyz(0.0, DECK + 0.25, 0.05), Gunmetal))
            .with(part(Shape::cuboid(0.4, 0.12, 0.35).at_xyz(0.0, DECK + 0.55, 0.25), Glass))
            .symmetric([
                part(barrel(6, 0.09, vec3(0.26, DECK + 0.27, -0.5), 1.2), Brushed).sharp(),
                part(Shape::frustum(6, 0.11, 0.15, 0.22).at_xyz(0.26, DECK + 0.27, -1.81), Chrome),
                part(barrel(6, 0.08, vec3(0.26, DECK + 0.27, -1.92), 0.06), LampCyan),
            ])
            .glows_symmetric([glow(Steady, vec3(0.26, DECK + 0.27, -2.0), PULSE, 0.25)]),
        // Squat housing behind a single big focusing lens.
        Look::Weapon(Turret::Lens) => mount
            .with(part(Shape::chamfered(1.35, 0.65, 1.3, 0.3).at_xyz(0.0, DECK + 0.32, 0.1), Gunmetal))
            .with(part(barrel(12, 0.47, vec3(0.0, DECK + 0.48, -0.45), 0.14), Copper))
            .with(part(Shape::frustum(12, 0.45, 0.37, 0.55).at_xyz(0.0, DECK + 0.48, -0.86), Brass))
            .with(part(barrel(12, 0.38, vec3(0.0, DECK + 0.48, -1.13), 0.06), Glass).sharp())
            .glow(glow(Steady, vec3(0.0, DECK + 0.48, -1.22), BEAM, 0.55)),
        // Boxy turret with a rotary cluster of four barrels and an ammo drum.
        Look::Weapon(Turret::Rotary) => mount
            .with(part(Shape::chamfered(1.3, 0.72, 1.3, 0.12).at_xyz(0.0, DECK + 0.36, 0.05), Gunmetal))
            .with(part(barrel(8, 0.3, vec3(0.0, DECK + 0.36, -0.6), 0.35), Brushed))
            .with_all((0..4).map(|i| {
                let a = (i as f32 + 0.5) / 4.0 * TAU;
                part(barrel(6, 0.07, vec3(a.cos() * 0.15, DECK + 0.36 + a.sin() * 0.15, -0.95), 1.0), Gunmetal).sharp()
            }))
            .with(part(barrel(8, 0.26, vec3(0.0, DECK + 0.36, -1.7), 0.1), Brushed))
            .with(part(Shape::cylinder(8, 0.3, 0.32).rot_y(FRAC_PI_2).at_xyz(0.78, DECK + 0.32, 0.15), Brass)),
        // Low wedge turret with two long parallel rails and capacitor cans.
        Look::Weapon(Turret::Rails) => mount
            .with(part(Shape::wedge(1.2, 0.36, 1.6, 0.18).at_xyz(0.0, DECK + 0.18, 0.1), Gunmetal).sharp())
            .symmetric([
                part(Shape::cuboid(0.12, 0.26, 2.3).at_xyz(0.2, DECK + 0.22, -1.35), Titanium).sharp(),
                part(post(8, 0.17, 0.17, DECK, DECK + 0.55).at_xyz(0.36, 0.0, 0.55), Copper),
            ])
            .with_all([-0.8, -1.5, -2.2].map(|z| part(Shape::cuboid(0.54, 0.07, 0.12).at_xyz(0.0, DECK + 0.38, z), Copper).sharp()))
            .glow(glow(Steady, vec3(0.0, DECK + 0.22, -2.45), RAIL, 0.3)),
        // A launcher box tilted up, its face a grid of tube mouths.
        Look::Weapon(Turret::Launcher) => {
            let tilt = 0.25;
            let centre = vec3(0.0, DECK + 0.62, 0.0);
            let box_parts = [part(Shape::chamfered(1.5, 0.9, 1.3, 0.1), Gunmetal)].into_iter().chain(
                [-0.45, 0.0, 0.45]
                    .into_iter()
                    .flat_map(|x| [-0.2, 0.2].map(|y| part(barrel(8, 0.16, vec3(x, y, -0.62), 0.08), Carbon).sharp())),
            );
            mount
                .with(part(post(8, 0.35, 0.4, DECK, DECK + 0.2), Gunmetal))
                .with_all(box_parts.map(|p| p.map_shape(|s| s.rot_x(tilt).at(centre))))
                .glow(glow(Steady, Quat::from_rotation_x(tilt) * vec3(0.55, 0.47, 0.45) + centre, READY, 0.15))
        }
        // A launch cradle holding a small breacher pod.
        Look::Weapon(Turret::Cradle) => mount
            .symmetric([
                part(Shape::cuboid(0.16, 0.42, 1.7).at_xyz(0.5, DECK + 0.21, -0.1), Gunmetal),
                part(beam(vec3(0.45, DECK + 0.3, -0.45), vec3(0.25, DECK + 0.45, -0.45), 0.04), Brushed).sharp(),
                part(beam(vec3(0.45, DECK + 0.3, 0.35), vec3(0.25, DECK + 0.45, 0.35), 0.04), Brushed).sharp(),
            ])
            .with(part(Shape::cylinder(8, 0.3, 1.2).at_xyz(0.0, DECK + 0.4, -0.05), DarkPlate))
            .with(part(Shape::cone(8, 0.29, 0.5).at_xyz(0.0, DECK + 0.4, -0.9), Hazard))
            .with(part(Shape::frustum(8, 0.2, 0.24, 0.2).at_xyz(0.0, DECK + 0.4, 0.65), Gunmetal))
            .glow(glow(Steady, vec3(0.0, DECK + 0.4, 0.77), BREACHER, 0.3)),
        // Heavy emitter barrel ending in three prongs round an amber crystal.
        Look::Module(ModuleKind::MiningLaser) => {
            let y = DECK + 0.48;
            mount
                .with(part(post(8, 0.5, 0.65, DECK, DECK + 0.4), Gunmetal))
                .with(part(Shape::frustum(8, 0.3, 0.42, 1.0).at_xyz(0.0, y, -0.4), Brushed))
                .with(part(barrel(8, 0.48, vec3(0.0, y, -0.05), 0.15), Copper))
                .with_all((0..3).map(|i| {
                    let a = FRAC_PI_2 + i as f32 / 3.0 * TAU;
                    let d = vec3(a.cos(), a.sin(), 0.0);
                    part(beam(vec3(0.0, y, -0.85) + d * 0.26, vec3(0.0, y, -1.7) + d * 0.16, 0.05), Titanium).sharp()
                }))
                .with(part(Shape::gem(6, 0.13, 0.5, 0.5).at_xyz(0.0, y, -1.2), LampAmber))
                .glow(glow(Steady, vec3(0.0, y, -1.5), MINING, 0.5))
        }
        // A forward-facing projector dish on a yoke, with a blue emitter spike.
        Look::Module(ModuleKind::StasisWebifier) => {
            let y = DECK + 0.65;
            mount
                .symmetric([part(Shape::cuboid(0.12, 0.7, 0.3).at_xyz(0.7, DECK + 0.35, 0.0), Gunmetal)])
                .with(part(Shape::cylinder(8, 0.07, 1.4).rot_y(FRAC_PI_2).at_xyz(0.0, y, 0.0), Chrome))
                .with(part(Shape::frustum(12, 0.6, 0.25, 0.25).at_xyz(0.0, y, -0.15), Brushed))
                .with(part(barrel(8, 0.25, vec3(0.0, y, 0.25), 0.3), Gunmetal))
                .with(part(Shape::cone(6, 0.08, 0.6).at_xyz(0.0, y, -0.55), Chrome).sharp())
                .with(part(Shape::sphere(12, 0.08).at_xyz(0.0, y, -0.85), LampCyan).smooth())
                .glow(glow(Steady, vec3(0.0, y, -0.88), WEB, 0.4))
        }
        // A coil tower: stacked discs on a rod, red node on top.
        Look::Module(ModuleKind::WarpDisruptor) => mount
            .with(part(post(8, 0.35, 0.5, DECK, DECK + 0.25), Gunmetal))
            .with(part(post(6, 0.06, 0.06, DECK + 0.25, DECK + 1.15), Chrome))
            .with_all([(0.62, 0.5), (0.48, 0.78), (0.32, 1.02)].map(|(r, y)| part(Shape::lens(12, r, 0.12).at_xyz(0.0, DECK + y, 0.0), Copper)))
            .with(part(Shape::sphere(16, 0.12).at_xyz(0.0, DECK + 1.2, 0.0), LampRed).smooth())
            .glow(glow(Steady, vec3(0.0, DECK + 1.2, 0.0), DISRUPT, 0.45)),
        // A jointed arm reaching forward to a green-lit emitter head.
        Look::Module(ModuleKind::RemoteRepairer) => {
            let (shoulder, elbow, wrist) = (vec3(0.0, DECK + 0.3, 0.0), vec3(0.0, DECK + 1.0, -0.5), vec3(0.0, DECK + 0.8, -1.25));
            mount
                .with(part(Shape::chamfered(0.6, 0.5, 0.6, 0.1).at_xyz(0.0, DECK + 0.25, 0.0), Gunmetal))
                .with(part(beam(shoulder, elbow, 0.1), Brushed))
                .symmetric([part(beam(vec3(0.2, DECK + 0.2, 0.1), vec3(0.12, DECK + 0.7, -0.35), 0.04), Chrome).sharp()])
                .with(part(Shape::sphere(16, 0.15).at(elbow), Chrome).smooth())
                .with(part(beam(elbow, wrist, 0.08), Brushed))
                .with(part(Shape::frustum(8, 0.2, 0.12, 0.35).at(wrist - Vec3::Z * 0.15), Brass))
                .with(part(barrel(8, 0.17, wrist - Vec3::Z * 0.32, 0.04), Glass).sharp())
                .glow(glow(Steady, wrist - Vec3::Z * 0.4, REPAIR, 0.45))
        }
        // A dish antenna on a mast, tipped up and forward, feed on struts.
        Look::Module(ModuleKind::SurveyScanner) => {
            let tilt = 0.9;
            let q = Quat::from_rotation_x(tilt);
            let centre = vec3(0.0, DECK + 0.75, 0.0);
            let focus = centre + q * vec3(0.0, 0.0, -0.6);
            mount
                .with(part(post(8, 0.12, 0.16, DECK, DECK + 0.7), Brushed))
                .with(part(Shape::frustum(14, 0.72, 0.15, 0.22).rot_x(tilt).at(centre), Brushed))
                .with_all((0..3).map(|i| {
                    let a = FRAC_PI_2 + i as f32 / 3.0 * TAU;
                    part(beam(centre + q * vec3(a.cos() * 0.6, a.sin() * 0.6, -0.11), focus, 0.025), Chrome).sharp()
                }))
                .with(part(Shape::sphere(12, 0.07).at(focus), LampWhite).smooth())
                .glow(glow(Steady, focus, SCAN, 0.2))
        }
        // An instrument box under a mast of crossbars and whips, beacon on top.
        Look::Module(ModuleKind::Analyzer) => mount
            .with(part(Shape::chamfered(0.7, 0.45, 0.7, 0.1).at_xyz(0.0, DECK + 0.22, 0.05), Gunmetal))
            .with(part(Shape::sphere(16, 0.2).scale(vec3(1.0, 0.8, 1.0)).at_xyz(0.0, DECK + 0.25, -0.32), Glass).smooth())
            .with(part(post(6, 0.06, 0.08, DECK + 0.45, DECK + 1.8), Brushed))
            .with_all([(1.0, 1.0), (0.7, 1.4)].map(|(w, y)| part(Shape::cuboid(w, 0.05, 0.05).at_xyz(0.0, DECK + y, 0.0), Brushed).sharp()))
            .symmetric([
                part(post(4, 0.02, 0.02, DECK + 1.0, DECK + 1.45).at_xyz(0.5, 0.0, 0.0), Chrome).sharp(),
                part(post(4, 0.02, 0.02, DECK + 1.4, DECK + 1.7).at_xyz(0.35, 0.0, 0.0), Chrome).sharp(),
            ])
            .with(part(Shape::sphere(12, 0.08).at_xyz(0.0, DECK + 1.85, 0.0), LampAmber).smooth())
            .glow(glow(Blink, vec3(0.0, DECK + 1.85, 0.0), BEACON, 0.3)),
        // Internal modules: a plain hatch over the socket.
        Look::Module(_) => Model::new()
            .with(part(post(10, 0.9, 0.95, -0.1, 0.12), DarkPlate).sharp())
            .with(part(post(10, 0.5, 0.55, 0.12, 0.18), Gunmetal)),
    }
    .rounded(0.03)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fittings_fit_their_socket() {
        let fittings = WeaponKind::ALL
            .into_iter()
            .map(Fitting::Weapon)
            .chain(ModuleKind::ALL.into_iter().filter(|&m| on_surface(m)).map(Fitting::Module))
            .chain([Fitting::Module(ModuleKind::ArmorPlate)]);
        fittings.for_each(|f| {
            let m = model(f);
            let points: Vec<Vec3> = m.parts.iter().flat_map(|p| p.shape.points.iter().copied()).collect();
            assert!(!m.parts.is_empty() && m.parts.len() <= 20, "{f:?}: {} parts", m.parts.len());
            points.iter().for_each(|p| {
                assert!(p.x.abs() <= 3.0 && p.z.abs() <= 3.0 && (-0.2..=2.5).contains(&p.y), "{f:?}: point {p} out of bounds")
            });
            let footprint = points.iter().filter(|p| p.y < 0.2).map(|p| p.x.hypot(p.z)).fold(0.0, f32::max);
            assert!((0.85..=1.05).contains(&footprint), "{f:?}: footprint {footprint}");
            let bottom = points.iter().map(|p| p.y).fold(f32::MAX, f32::min);
            assert!((-0.15..=-0.05).contains(&bottom), "{f:?}: base at {bottom}");
        })
    }
}
