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
    /// The shared turret mount, in socket radii.
    pub struct MountTweaks {
        /// Armoured ring's radius at its top.
        ring_top: f32 = 0.92,
        /// Armoured ring's radius at its foot.
        ring_bottom: f32 = 0.97,
        /// How far the ring sinks into the hull pad.
        ring_sink: f32 = 0.1,
        /// Height of the ring's top (and the collar's foot).
        ring_height: f32 = 0.18,
        /// Slewing collar's radius at its top.
        collar_top: f32 = 0.76,
        /// Slewing collar's radius at its foot.
        collar_bottom: f32 = 0.8,
    }
}

crate::tweaks! {
    /// The plain hatch over an internal module's socket, in socket radii.
    pub struct HatchTweaks {
        /// Plate radius at its top.
        plate_top: f32 = 0.9,
        /// Plate radius at its foot.
        plate_bottom: f32 = 0.95,
        /// How far the plate sinks into the hull pad.
        sink: f32 = 0.1,
        /// Height of the plate's top.
        plate_height: f32 = 0.12,
        /// Boss radius at its top.
        boss_top: f32 = 0.5,
        /// Boss radius at its foot.
        boss_bottom: f32 = 0.55,
        /// Height of the boss's top.
        boss_height: f32 = 0.18,
    }
}

crate::tweaks! {
    /// Twin emitter turret: a compact housing with two short barrels.
    pub struct TwinEmitterTweaks {
        /// Housing width.
        housing_width: f32 = 1.1,
        /// Housing height.
        housing_height: f32 = 0.5,
        /// Housing length.
        housing_length: f32 = 1.2,
        /// Housing chamfer.
        housing_bevel: f32 = 0.18,
        /// Barrels' distance either side.
        barrel_spread: f32 = 0.26,
        /// Barrels' height above the deck.
        barrel_rise: f32 = 0.27,
        /// Barrel radius.
        barrel_radius: f32 = 0.09,
        /// Muzzle radius at the front.
        muzzle_front: f32 = 0.11,
        /// Muzzle radius at the back.
        muzzle_back: f32 = 0.15,
        /// Emitter tip radius.
        tip_radius: f32 = 0.08,
        /// Emitter glow size.
        glow: f32 = 0.25,
    }
}

crate::tweaks! {
    /// Lens turret: a squat housing behind a big focusing lens.
    pub struct LensTweaks {
        /// Housing width.
        housing_width: f32 = 1.35,
        /// Housing height.
        housing_height: f32 = 0.65,
        /// Housing length.
        housing_length: f32 = 1.3,
        /// Housing chamfer.
        housing_bevel: f32 = 0.3,
        /// Lens axis height above the deck.
        lens_rise: f32 = 0.48,
        /// Copper mounting ring radius.
        mount_radius: f32 = 0.47,
        /// Focusing cone's radius at the front.
        cone_front: f32 = 0.45,
        /// Focusing cone's radius at the back.
        cone_back: f32 = 0.37,
        /// Lens radius.
        lens_radius: f32 = 0.38,
        /// Lens glow size.
        glow: f32 = 0.55,
    }
}

crate::tweaks! {
    /// Rotary turret: a boxy housing, a cluster of barrels and an ammo drum.
    pub struct RotaryTweaks {
        /// Housing width and length.
        housing_width: f32 = 1.3,
        /// Housing height.
        housing_height: f32 = 0.72,
        /// Housing chamfer.
        housing_bevel: f32 = 0.12,
        /// Barrel axis height above the deck.
        barrel_rise: f32 = 0.36,
        /// Barrels in the cluster.
        barrels: usize = 4,
        /// Barrels' distance from the cluster's axis.
        cluster_radius: f32 = 0.15,
        /// Barrel radius.
        barrel_radius: f32 = 0.07,
        /// Cluster hub radius.
        hub_radius: f32 = 0.3,
        /// Muzzle ring radius.
        muzzle_radius: f32 = 0.26,
        /// Ammo drum radius.
        drum_radius: f32 = 0.3,
        /// Ammo drum length.
        drum_length: f32 = 0.32,
    }
}

crate::tweaks! {
    /// Rail turret: a low wedge with two long rails and capacitor cans.
    pub struct RailsTweaks {
        /// Wedge width.
        wedge_width: f32 = 1.2,
        /// Wedge height.
        wedge_height: f32 = 0.36,
        /// Wedge length.
        wedge_length: f32 = 1.6,
        /// Wedge's nose height.
        wedge_nose: f32 = 0.18,
        /// Rails' distance either side.
        rail_spread: f32 = 0.2,
        /// Rails' height above the deck.
        rail_rise: f32 = 0.22,
        /// Rail width.
        rail_width: f32 = 0.12,
        /// Rail height.
        rail_height: f32 = 0.26,
        /// Rail length.
        rail_length: f32 = 2.3,
        /// Capacitor can radius.
        can_radius: f32 = 0.17,
        /// Capacitor cans' distance either side.
        can_spread: f32 = 0.36,
        /// Capacitor can height.
        can_height: f32 = 0.55,
        /// Cross-tie width.
        tie_width: f32 = 0.54,
        /// Muzzle glow size.
        glow: f32 = 0.3,
    }
}

crate::tweaks! {
    /// Missile launcher: a tilted box of tubes.
    pub struct LauncherTweaks {
        /// Box tilt up, radians.
        tilt: f32 = 0.25,
        /// Box centre above the deck.
        rise: f32 = 0.62,
        /// Box width.
        box_width: f32 = 1.5,
        /// Box height.
        box_height: f32 = 0.9,
        /// Box length.
        box_length: f32 = 1.3,
        /// Box chamfer.
        box_bevel: f32 = 0.1,
        /// Tube mouth radius.
        tube_radius: f32 = 0.16,
        /// Tube columns' spacing.
        tube_x: f32 = 0.45,
        /// Tube rows' distance either side of the middle.
        tube_y: f32 = 0.2,
        /// Pedestal radius at its top.
        pedestal_top: f32 = 0.35,
        /// Pedestal radius at its foot.
        pedestal_bottom: f32 = 0.4,
        /// Pedestal height.
        pedestal_height: f32 = 0.2,
        /// Ready light glow size.
        glow: f32 = 0.15,
    }
}

crate::tweaks! {
    /// Breacher cradle: side rails holding a small pod.
    pub struct CradleTweaks {
        /// Side rail width.
        rail_width: f32 = 0.16,
        /// Side rail height.
        rail_height: f32 = 0.42,
        /// Side rail length.
        rail_length: f32 = 1.7,
        /// Side rails' distance either side.
        rail_spread: f32 = 0.5,
        /// Clamp strut radius.
        strut_radius: f32 = 0.04,
        /// Pod axis height above the deck.
        pod_rise: f32 = 0.4,
        /// Pod radius.
        pod_radius: f32 = 0.3,
        /// Pod length.
        pod_length: f32 = 1.2,
        /// Pod nose radius.
        nose_radius: f32 = 0.29,
        /// Pod nose length.
        nose_length: f32 = 0.5,
        /// Pod bell radius at the front.
        bell_front: f32 = 0.2,
        /// Pod bell radius at the back.
        bell_back: f32 = 0.24,
        /// Pod bell length.
        bell_length: f32 = 0.2,
        /// Pod exhaust glow size.
        glow: f32 = 0.3,
    }
}

crate::tweaks! {
    /// Mining laser: a heavy emitter with three prongs round a crystal.
    pub struct MiningLaserTweaks {
        /// Barrel axis height above the deck.
        rise: f32 = 0.48,
        /// Pedestal radius at its top.
        pedestal_top: f32 = 0.5,
        /// Pedestal radius at its foot.
        pedestal_bottom: f32 = 0.65,
        /// Pedestal height.
        pedestal_height: f32 = 0.4,
        /// Emitter barrel radius at the front.
        barrel_front: f32 = 0.3,
        /// Emitter barrel radius at the back.
        barrel_back: f32 = 0.42,
        /// Emitter barrel length.
        barrel_length: f32 = 1.0,
        /// Copper collar radius.
        collar_radius: f32 = 0.48,
        /// Copper collar length.
        collar_length: f32 = 0.15,
        /// Prongs round the crystal.
        prongs: usize = 3,
        /// Prongs' distance out at their root.
        prong_root: f32 = 0.26,
        /// Prongs' distance out at their tip.
        prong_tip: f32 = 0.16,
        /// Prong radius.
        prong_radius: f32 = 0.05,
        /// Crystal radius.
        crystal_radius: f32 = 0.13,
        /// Crystal length.
        crystal_length: f32 = 0.5,
        /// Beam glow size.
        glow: f32 = 0.5,
    }
}

crate::tweaks! {
    /// Stasis webifier: a projector dish on a yoke.
    pub struct WebifierTweaks {
        /// Dish axis height above the deck.
        rise: f32 = 0.65,
        /// Yoke arm width.
        yoke_width: f32 = 0.12,
        /// Yoke arm height.
        yoke_height: f32 = 0.7,
        /// Yoke arm depth.
        yoke_depth: f32 = 0.3,
        /// Yoke arms' distance either side.
        yoke_spread: f32 = 0.7,
        /// Trunnion radius.
        axle_radius: f32 = 0.07,
        /// Trunnion length.
        axle_length: f32 = 1.4,
        /// Dish radius at the rim.
        dish_front: f32 = 0.6,
        /// Dish radius at the back.
        dish_back: f32 = 0.25,
        /// Dish depth.
        dish_depth: f32 = 0.25,
        /// Back housing radius.
        housing_radius: f32 = 0.25,
        /// Back housing length.
        housing_length: f32 = 0.3,
        /// Emitter spike radius.
        spike_radius: f32 = 0.08,
        /// Emitter spike length.
        spike_length: f32 = 0.6,
        /// Emitter bulb radius.
        bulb_radius: f32 = 0.08,
        /// Emitter glow size.
        glow: f32 = 0.4,
    }
}

crate::tweaks! {
    /// Warp disruptor: a coil tower.
    pub struct DisruptorTweaks {
        /// Base radius at its top.
        base_top: f32 = 0.35,
        /// Base radius at its foot.
        base_bottom: f32 = 0.5,
        /// Base height.
        base_height: f32 = 0.25,
        /// Rod radius.
        rod_radius: f32 = 0.06,
        /// Rod top above the deck.
        rod_height: f32 = 1.15,
        /// Bottom coil radius.
        coil_low: f32 = 0.62,
        /// Middle coil radius.
        coil_mid: f32 = 0.48,
        /// Top coil radius.
        coil_high: f32 = 0.32,
        /// Coil thickness.
        coil_thickness: f32 = 0.12,
        /// Node radius.
        node_radius: f32 = 0.12,
        /// Node height above the deck.
        node_height: f32 = 1.2,
        /// Node glow size.
        glow: f32 = 0.45,
    }
}

crate::tweaks! {
    /// Remote repairer: a jointed arm to an emitter head.
    pub struct RepairerTweaks {
        /// Shoulder block width and depth.
        shoulder_width: f32 = 0.6,
        /// Shoulder block height.
        shoulder_height: f32 = 0.5,
        /// Shoulder block chamfer.
        shoulder_bevel: f32 = 0.1,
        /// Upper arm radius.
        arm_radius: f32 = 0.1,
        /// Forearm radius.
        forearm_radius: f32 = 0.08,
        /// Brace radius.
        brace_radius: f32 = 0.04,
        /// Elbow joint radius.
        elbow_radius: f32 = 0.15,
        /// Head radius at the front.
        head_front: f32 = 0.2,
        /// Head radius at the back.
        head_back: f32 = 0.12,
        /// Head length.
        head_length: f32 = 0.35,
        /// Emitter lens radius.
        lens_radius: f32 = 0.17,
        /// Emitter glow size.
        glow: f32 = 0.45,
    }
}

crate::tweaks! {
    /// Survey scanner: a dish on a mast, feed on struts.
    pub struct ScannerTweaks {
        /// Dish tilt, radians.
        tilt: f32 = 0.9,
        /// Dish centre above the deck.
        dish_rise: f32 = 0.75,
        /// Mast top above the deck.
        mast_height: f32 = 0.7,
        /// Mast radius at its top.
        mast_top: f32 = 0.12,
        /// Mast radius at its foot.
        mast_bottom: f32 = 0.16,
        /// Dish radius at the rim.
        dish_radius: f32 = 0.72,
        /// Dish radius at the back.
        dish_back: f32 = 0.15,
        /// Dish depth.
        dish_depth: f32 = 0.22,
        /// Feed's distance in front of the dish.
        feed_distance: f32 = 0.6,
        /// Feed struts.
        struts: usize = 3,
        /// Where the struts meet the dish, out from its axis.
        strut_reach: f32 = 0.6,
        /// Strut radius.
        strut_radius: f32 = 0.025,
        /// Feed radius.
        feed_radius: f32 = 0.07,
        /// Feed glow size.
        glow: f32 = 0.2,
    }
}

crate::tweaks! {
    /// Analyzer: an instrument box under a mast of crossbars and whips.
    pub struct AnalyzerTweaks {
        /// Box width and depth.
        box_width: f32 = 0.7,
        /// Box height.
        box_height: f32 = 0.45,
        /// Box chamfer.
        box_bevel: f32 = 0.1,
        /// Sensor dome radius.
        dome_radius: f32 = 0.2,
        /// Sensor dome height as a share of its radius.
        dome_squash: f32 = 0.8,
        /// Mast radius at its top.
        mast_top: f32 = 0.06,
        /// Mast radius at its foot.
        mast_bottom: f32 = 0.08,
        /// Mast top above the deck.
        mast_height: f32 = 1.8,
        /// Lower crossbar width.
        bar_low: f32 = 1.0,
        /// Upper crossbar width.
        bar_high: f32 = 0.7,
        /// Crossbar thickness.
        bar_thickness: f32 = 0.05,
        /// Whip radius.
        whip_radius: f32 = 0.02,
        /// Beacon radius.
        beacon_radius: f32 = 0.08,
        /// Beacon height above the deck.
        beacon_height: f32 = 1.85,
        /// Beacon glow size.
        glow: f32 = 0.3,
    }
}

crate::tweaks! {
    /// Fittings, in socket radii (+Y up off the hull, -Z forward).
    pub struct Tweaks {
        /// Where every fitting's upper works start: the top of the turret ring.
        deck: f32 = 0.3,
        /// Edge rounding radius.
        rounding: f32 = 0.03,
        mount: MountTweaks,
        hatch: HatchTweaks,
        twin_emitter: TwinEmitterTweaks,
        lens: LensTweaks,
        rotary: RotaryTweaks,
        rails: RailsTweaks,
        launcher: LauncherTweaks,
        cradle: CradleTweaks,
        mining_laser: MiningLaserTweaks,
        webifier: WebifierTweaks,
        disruptor: DisruptorTweaks,
        repairer: RepairerTweaks,
        scanner: ScannerTweaks,
        analyzer: AnalyzerTweaks,
    }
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
fn ring(deck: f32, k: &MountTweaks) -> [Part; 2] {
    [
        part(post(10, k.ring_top, k.ring_bottom, -k.ring_sink, k.ring_height), DarkPlate).sharp(),
        part(post(12, k.collar_top, k.collar_bottom, k.ring_height, deck), Gunmetal),
    ]
}

pub fn model(f: Fitting) -> Model {
    let tw = crate::tweak::tweaks();
    let t = &tw.fittings;
    let deck = t.deck;
    let mount = Model::new().with_all(ring(deck, &t.mount));
    let f = match f {
        Fitting::Weapon(k) => Look::Weapon(k.stats().turret),
        Fitting::Module(m) => Look::Module(m),
    };
    match f {
        // Compact turret, twin short barrels with emitter tips.
        Look::Weapon(Turret::TwinEmitter) => {
            let k = &t.twin_emitter;
            let (x, y) = (k.barrel_spread, deck + k.barrel_rise);
            mount
                .with(part(Shape::chamfered(k.housing_width, k.housing_height, k.housing_length, k.housing_bevel).at_xyz(0.0, deck + 0.25, 0.05), Gunmetal))
                .with(part(Shape::cuboid(0.4, 0.12, 0.35).at_xyz(0.0, deck + 0.55, 0.25), Glass))
                .symmetric([
                    part(barrel(6, k.barrel_radius, vec3(x, y, -0.5), 1.2), Brushed).sharp(),
                    part(Shape::frustum(6, k.muzzle_front, k.muzzle_back, 0.22).at_xyz(x, y, -1.81), Chrome),
                    part(barrel(6, k.tip_radius, vec3(x, y, -1.92), 0.06), LampCyan),
                ])
                .glows_symmetric([glow(Steady, vec3(x, y, -2.0), PULSE, k.glow)])
        }
        // Squat housing behind a single big focusing lens.
        Look::Weapon(Turret::Lens) => {
            let k = &t.lens;
            let y = deck + k.lens_rise;
            mount
                .with(part(Shape::chamfered(k.housing_width, k.housing_height, k.housing_length, k.housing_bevel).at_xyz(0.0, deck + 0.32, 0.1), Gunmetal))
                .with(part(barrel(12, k.mount_radius, vec3(0.0, y, -0.45), 0.14), Copper))
                .with(part(Shape::frustum(12, k.cone_front, k.cone_back, 0.55).at_xyz(0.0, y, -0.86), Brass))
                .with(part(barrel(12, k.lens_radius, vec3(0.0, y, -1.13), 0.06), Glass).sharp())
                .glow(glow(Steady, vec3(0.0, y, -1.22), BEAM, k.glow))
        }
        // Boxy turret with a rotary cluster of barrels and an ammo drum.
        Look::Weapon(Turret::Rotary) => {
            let k = &t.rotary;
            let y = deck + k.barrel_rise;
            mount
                .with(part(Shape::chamfered(k.housing_width, k.housing_height, k.housing_width, k.housing_bevel).at_xyz(0.0, y, 0.05), Gunmetal))
                .with(part(barrel(8, k.hub_radius, vec3(0.0, y, -0.6), 0.35), Brushed))
                .with_all((0..k.barrels).map(|i| {
                    let a = (i as f32 + 0.5) / k.barrels as f32 * TAU;
                    part(barrel(6, k.barrel_radius, vec3(a.cos() * k.cluster_radius, y + a.sin() * k.cluster_radius, -0.95), 1.0), Gunmetal).sharp()
                }))
                .with(part(barrel(8, k.muzzle_radius, vec3(0.0, y, -1.7), 0.1), Brushed))
                .with(part(Shape::cylinder(8, k.drum_radius, k.drum_length).rot_y(FRAC_PI_2).at_xyz(0.78, deck + 0.32, 0.15), Brass))
        }
        // Low wedge turret with two long parallel rails and capacitor cans.
        Look::Weapon(Turret::Rails) => {
            let k = &t.rails;
            let y = deck + k.rail_rise;
            mount
                .with(part(Shape::wedge(k.wedge_width, k.wedge_height, k.wedge_length, k.wedge_nose).at_xyz(0.0, deck + 0.18, 0.1), Gunmetal).sharp())
                .symmetric([
                    part(Shape::cuboid(k.rail_width, k.rail_height, k.rail_length).at_xyz(k.rail_spread, y, -1.35), Titanium).sharp(),
                    part(post(8, k.can_radius, k.can_radius, deck, deck + k.can_height).at_xyz(k.can_spread, 0.0, 0.55), Copper),
                ])
                .with_all([-0.8, -1.5, -2.2].map(|z| part(Shape::cuboid(k.tie_width, 0.07, 0.12).at_xyz(0.0, deck + 0.38, z), Copper).sharp()))
                .glow(glow(Steady, vec3(0.0, y, -2.45), RAIL, k.glow))
        }
        // A launcher box tilted up, its face a grid of tube mouths.
        Look::Weapon(Turret::Launcher) => {
            let k = &t.launcher;
            let tilt = k.tilt;
            let centre = vec3(0.0, deck + k.rise, 0.0);
            let box_parts = [part(Shape::chamfered(k.box_width, k.box_height, k.box_length, k.box_bevel), Gunmetal)].into_iter().chain(
                [-k.tube_x, 0.0, k.tube_x]
                    .into_iter()
                    .flat_map(|x| [-k.tube_y, k.tube_y].map(|y| part(barrel(8, k.tube_radius, vec3(x, y, -0.62), 0.08), Carbon).sharp())),
            );
            mount
                .with(part(post(8, k.pedestal_top, k.pedestal_bottom, deck, deck + k.pedestal_height), Gunmetal))
                .with_all(box_parts.map(|p| p.map_shape(|s| s.rot_x(tilt).at(centre))))
                .glow(glow(Steady, Quat::from_rotation_x(tilt) * vec3(0.55, 0.47, 0.45) + centre, READY, k.glow))
        }
        // A launch cradle holding a small breacher pod.
        Look::Weapon(Turret::Cradle) => {
            let k = &t.cradle;
            let y = deck + k.pod_rise;
            mount
                .symmetric([
                    part(Shape::cuboid(k.rail_width, k.rail_height, k.rail_length).at_xyz(k.rail_spread, deck + 0.21, -0.1), Gunmetal),
                    part(beam(vec3(0.45, deck + 0.3, -0.45), vec3(0.25, deck + 0.45, -0.45), k.strut_radius), Brushed).sharp(),
                    part(beam(vec3(0.45, deck + 0.3, 0.35), vec3(0.25, deck + 0.45, 0.35), k.strut_radius), Brushed).sharp(),
                ])
                .with(part(Shape::cylinder(8, k.pod_radius, k.pod_length).at_xyz(0.0, y, -0.05), DarkPlate))
                .with(part(Shape::cone(8, k.nose_radius, k.nose_length).at_xyz(0.0, y, -0.9), Hazard))
                .with(part(Shape::frustum(8, k.bell_front, k.bell_back, k.bell_length).at_xyz(0.0, y, 0.65), Gunmetal))
                .glow(glow(Steady, vec3(0.0, y, 0.77), BREACHER, k.glow))
        }
        // Heavy emitter barrel ending in prongs round an amber crystal.
        Look::Module(ModuleKind::MiningLaser) => {
            let k = &t.mining_laser;
            let y = deck + k.rise;
            mount
                .with(part(post(8, k.pedestal_top, k.pedestal_bottom, deck, deck + k.pedestal_height), Gunmetal))
                .with(part(Shape::frustum(8, k.barrel_front, k.barrel_back, k.barrel_length).at_xyz(0.0, y, -0.4), Brushed))
                .with(part(barrel(8, k.collar_radius, vec3(0.0, y, -0.05), k.collar_length), Copper))
                .with_all((0..k.prongs).map(|i| {
                    let a = FRAC_PI_2 + i as f32 / k.prongs as f32 * TAU;
                    let d = vec3(a.cos(), a.sin(), 0.0);
                    part(beam(vec3(0.0, y, -0.85) + d * k.prong_root, vec3(0.0, y, -1.7) + d * k.prong_tip, k.prong_radius), Titanium).sharp()
                }))
                .with(part(Shape::gem(6, k.crystal_radius, k.crystal_length, 0.5).at_xyz(0.0, y, -1.2), LampAmber))
                .glow(glow(Steady, vec3(0.0, y, -1.5), MINING, k.glow))
        }
        // A forward-facing projector dish on a yoke, with a blue emitter spike.
        Look::Module(ModuleKind::StasisWebifier) => {
            let k = &t.webifier;
            let y = deck + k.rise;
            mount
                .symmetric([part(Shape::cuboid(k.yoke_width, k.yoke_height, k.yoke_depth).at_xyz(k.yoke_spread, deck + 0.35, 0.0), Gunmetal)])
                .with(part(Shape::cylinder(8, k.axle_radius, k.axle_length).rot_y(FRAC_PI_2).at_xyz(0.0, y, 0.0), Chrome))
                .with(part(Shape::frustum(12, k.dish_front, k.dish_back, k.dish_depth).at_xyz(0.0, y, -0.15), Brushed))
                .with(part(barrel(8, k.housing_radius, vec3(0.0, y, 0.25), k.housing_length), Gunmetal))
                .with(part(Shape::cone(6, k.spike_radius, k.spike_length).at_xyz(0.0, y, -0.55), Chrome).sharp())
                .with(part(Shape::sphere(12, k.bulb_radius).at_xyz(0.0, y, -0.85), LampCyan).smooth())
                .glow(glow(Steady, vec3(0.0, y, -0.88), WEB, k.glow))
        }
        // A coil tower: stacked discs on a rod, red node on top.
        Look::Module(ModuleKind::WarpDisruptor) => {
            let k = &t.disruptor;
            mount
                .with(part(post(8, k.base_top, k.base_bottom, deck, deck + k.base_height), Gunmetal))
                .with(part(post(6, k.rod_radius, k.rod_radius, deck + k.base_height, deck + k.rod_height), Chrome))
                .with_all([(k.coil_low, 0.5), (k.coil_mid, 0.78), (k.coil_high, 1.02)].map(|(r, y)| part(Shape::lens(12, r, k.coil_thickness).at_xyz(0.0, deck + y, 0.0), Copper)))
                .with(part(Shape::sphere(16, k.node_radius).at_xyz(0.0, deck + k.node_height, 0.0), LampRed).smooth())
                .glow(glow(Steady, vec3(0.0, deck + k.node_height, 0.0), DISRUPT, k.glow))
        }
        // A jointed arm reaching forward to a green-lit emitter head.
        Look::Module(ModuleKind::RemoteRepairer) => {
            let k = &t.repairer;
            let (shoulder, elbow, wrist) = (vec3(0.0, deck + 0.3, 0.0), vec3(0.0, deck + 1.0, -0.5), vec3(0.0, deck + 0.8, -1.25));
            mount
                .with(part(Shape::chamfered(k.shoulder_width, k.shoulder_height, k.shoulder_width, k.shoulder_bevel).at_xyz(0.0, deck + 0.25, 0.0), Gunmetal))
                .with(part(beam(shoulder, elbow, k.arm_radius), Brushed))
                .symmetric([part(beam(vec3(0.2, deck + 0.2, 0.1), vec3(0.12, deck + 0.7, -0.35), k.brace_radius), Chrome).sharp()])
                .with(part(Shape::sphere(16, k.elbow_radius).at(elbow), Chrome).smooth())
                .with(part(beam(elbow, wrist, k.forearm_radius), Brushed))
                .with(part(Shape::frustum(8, k.head_front, k.head_back, k.head_length).at(wrist - Vec3::Z * 0.15), Brass))
                .with(part(barrel(8, k.lens_radius, wrist - Vec3::Z * 0.32, 0.04), Glass).sharp())
                .glow(glow(Steady, wrist - Vec3::Z * 0.4, REPAIR, k.glow))
        }
        // A dish antenna on a mast, tipped up and forward, feed on struts.
        Look::Module(ModuleKind::SurveyScanner) => {
            let k = &t.scanner;
            let tilt = k.tilt;
            let q = Quat::from_rotation_x(tilt);
            let centre = vec3(0.0, deck + k.dish_rise, 0.0);
            let focus = centre + q * vec3(0.0, 0.0, -k.feed_distance);
            mount
                .with(part(post(8, k.mast_top, k.mast_bottom, deck, deck + k.mast_height), Brushed))
                .with(part(Shape::frustum(14, k.dish_radius, k.dish_back, k.dish_depth).rot_x(tilt).at(centre), Brushed))
                .with_all((0..k.struts).map(|i| {
                    let a = FRAC_PI_2 + i as f32 / k.struts as f32 * TAU;
                    part(beam(centre + q * vec3(a.cos() * k.strut_reach, a.sin() * k.strut_reach, -0.11), focus, k.strut_radius), Chrome).sharp()
                }))
                .with(part(Shape::sphere(12, k.feed_radius).at(focus), LampWhite).smooth())
                .glow(glow(Steady, focus, SCAN, k.glow))
        }
        // An instrument box under a mast of crossbars and whips, beacon on top.
        Look::Module(ModuleKind::Analyzer) => {
            let k = &t.analyzer;
            mount
                .with(part(Shape::chamfered(k.box_width, k.box_height, k.box_width, k.box_bevel).at_xyz(0.0, deck + 0.22, 0.05), Gunmetal))
                .with(part(Shape::sphere(16, k.dome_radius).scale(vec3(1.0, k.dome_squash, 1.0)).at_xyz(0.0, deck + 0.25, -0.32), Glass).smooth())
                .with(part(post(6, k.mast_top, k.mast_bottom, deck + 0.45, deck + k.mast_height), Brushed))
                .with_all([(k.bar_low, 1.0), (k.bar_high, 1.4)].map(|(w, y)| part(Shape::cuboid(w, k.bar_thickness, k.bar_thickness).at_xyz(0.0, deck + y, 0.0), Brushed).sharp()))
                .symmetric([
                    part(post(4, k.whip_radius, k.whip_radius, deck + 1.0, deck + 1.45).at_xyz(0.5, 0.0, 0.0), Chrome).sharp(),
                    part(post(4, k.whip_radius, k.whip_radius, deck + 1.4, deck + 1.7).at_xyz(0.35, 0.0, 0.0), Chrome).sharp(),
                ])
                .with(part(Shape::sphere(12, k.beacon_radius).at_xyz(0.0, deck + k.beacon_height, 0.0), LampAmber).smooth())
                .glow(glow(Blink, vec3(0.0, deck + k.beacon_height, 0.0), BEACON, k.glow))
        }
        // Internal modules: a plain hatch over the socket.
        Look::Module(_) => {
            let k = &t.hatch;
            Model::new()
                .with(part(post(10, k.plate_top, k.plate_bottom, -k.sink, k.plate_height), DarkPlate).sharp())
                .with(part(post(10, k.boss_top, k.boss_bottom, k.plate_height, k.boss_height), Gunmetal))
        }
    }
    .rounded(t.rounding)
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
