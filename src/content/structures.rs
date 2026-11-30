//! Stations, gates, player facilities, asteroids.

use crate::geom::noise::fbm3;
use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, mesh_part, part, GlowKind::*, Mesh, Model, Part};
use crate::rng::Gen;
use crate::sim::data::{Commodity, FacilityKind, FactionId, StationKind};
use crate::sim::world::CacheKind;
use crate::tweak::Fresh;
use glam::{vec3, Vec3};
use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

crate::tweaks! {
    /// The jump gate: a plated ring, a turning inner halo, a shimmering core.
    pub struct GateTweaks {
        /// Plates around the outer ring.
        ring_plates: usize = 12,
        /// Outer ring's inner radius, m.
        ring_inner: f32 = 80.0,
        /// Outer ring's outer radius, m.
        ring_outer: f32 = 100.0,
        /// Outer ring's thickness, m.
        ring_thickness: f32 = 16.0,
        /// Share of each outer plate's arc that's filled (the rest is gap), 0-1.
        ring_fill: f32 = 0.94,
        /// Segments of the turning inner halo.
        halo_plates: usize = 8,
        /// Halo's inner radius, m.
        halo_inner: f32 = 62.0,
        /// Halo's outer radius, m.
        halo_outer: f32 = 72.0,
        /// Halo's thickness, m.
        halo_thickness: f32 = 6.0,
        /// Share of each halo segment's arc that's filled, 0-1.
        halo_fill: f32 = 0.7,
        /// Radius of the glowing core disc, m.
        core_radius: f32 = 60.0,
        /// Thickness of the core disc, m.
        core_thickness: f32 = 0.6,
        /// Pylons standing off the outer ring.
        pylons: usize = 4,
        /// Pylon size across the ring, m.
        pylon_width: f32 = 12.0,
        /// Pylon size out from the ring, m.
        pylon_height: f32 = 30.0,
        /// Pylon size along the gate's axis, m.
        pylon_depth: f32 = 22.0,
        /// Angle of the first pylon, radians.
        pylon_turn: f32 = 0.4,
        /// Pylon distance from the centre, m.
        pylon_distance: f32 = 104.0,
        /// Blinking lights around the rim.
        lights: usize = 4,
        /// Light distance from the centre, m.
        light_radius: f32 = 100.0,
        /// Light glow size, m.
        light_size: f32 = 8.0,
        /// Texture scale on the gate's materials.
        uv_scale: f32 = 0.5,
        /// Edge rounding radius, m.
        rounding: f32 = 2.0,
    }
}

crate::tweaks! {
    /// The acceleration gate: a compact spinning ring between two pods.
    pub struct AccelGateTweaks {
        /// Plates around the ring.
        ring_plates: usize = 10,
        /// Ring's inner radius, m.
        ring_inner: f32 = 34.0,
        /// Ring's outer radius, m.
        ring_outer: f32 = 44.0,
        /// Ring's thickness, m.
        ring_thickness: f32 = 9.0,
        /// Share of each plate's arc that's filled, 0-1.
        ring_fill: f32 = 0.9,
        /// Segments of the turning inner halo.
        halo_plates: usize = 6,
        /// Halo's inner radius, m.
        halo_inner: f32 = 27.0,
        /// Halo's outer radius, m.
        halo_outer: f32 = 31.0,
        /// Halo's thickness, m.
        halo_thickness: f32 = 4.0,
        /// Share of each halo segment's arc that's filled, 0-1.
        halo_fill: f32 = 0.6,
        /// Radius of the core disc, m.
        core_radius: f32 = 26.0,
        /// Thickness of the core disc, m.
        core_thickness: f32 = 0.4,
        /// Side pod width, m.
        pod_width: f32 = 8.0,
        /// Side pod height, m.
        pod_height: f32 = 20.0,
        /// Side pod depth, m.
        pod_depth: f32 = 14.0,
        /// Side pod edge chamfer, m.
        pod_bevel: f32 = 2.0,
        /// Side pod (and its blinker) distance from the centre, m.
        pod_distance: f32 = 50.0,
        /// Core glow size, m.
        core_glow: f32 = 30.0,
        /// Blinker height above each pod's centre, m.
        blink_height: f32 = 12.0,
        /// Blinker glow size, m.
        blink_size: f32 = 4.0,
        /// Texture scale on the gate's materials.
        uv_scale: f32 = 0.6,
        /// Edge rounding radius, m.
        rounding: f32 = 1.2,
    }
}

crate::tweaks! {
    /// A relic monolith: a crystal spire between brass fins on a plinth.
    pub struct RelicTweaks {
        /// Spire radius, m.
        radius: f32 = 6.0,
        /// Spire length, m.
        length: f32 = 30.0,
        /// Where the spire is widest along its length, 0-1.
        girdle: f32 = 0.5,
        /// Fin thickness, m.
        fin_width: f32 = 3.0,
        /// Fin height, m.
        fin_height: f32 = 22.0,
        /// Fin depth, m.
        fin_depth: f32 = 10.0,
        /// Fin distance either side of the spire, m.
        fin_spread: f32 = 8.0,
        /// How far the fins sit below the centre, m.
        fin_drop: f32 = 2.0,
        /// Plinth radius, m.
        base_radius: f32 = 10.0,
        /// Plinth height, m.
        base_height: f32 = 3.0,
        /// How far the plinth sits below the centre, m.
        base_drop: f32 = 14.0,
        /// Glow size, m.
        glow: f32 = 12.0,
    }
}

crate::tweaks! {
    /// A data core: a lit cube with an antenna.
    pub struct DataCacheTweaks {
        /// Cube size, m.
        size: f32 = 12.0,
        /// Cube edge chamfer, m.
        bevel: f32 = 2.0,
        /// Light strip's band start up the cube, 0-1.
        strip_lo: f32 = 0.3,
        /// Light strip's band end up the cube, 0-1.
        strip_hi: f32 = 0.7,
        /// Light strip pitch.
        strip_pitch: f32 = 1.2,
        /// Antenna radius, m.
        antenna_radius: f32 = 0.5,
        /// Antenna length, m.
        antenna_length: f32 = 14.0,
        /// Antenna centre height, m.
        antenna_height: f32 = 12.0,
        /// Beacon height, m.
        glow_height: f32 = 19.0,
        /// Beacon glow size, m.
        glow: f32 = 3.0,
    }
}

crate::tweaks! {
    /// A strongbox: a hazard-striped chest with a lid.
    pub struct StrongboxTweaks {
        /// Box width, m.
        width: f32 = 16.0,
        /// Box height, m.
        height: f32 = 10.0,
        /// Box depth, m.
        depth: f32 = 12.0,
        /// Box edge chamfer, m.
        bevel: f32 = 2.0,
        /// Lid width, m.
        lid_width: f32 = 16.5,
        /// Lid thickness, m.
        lid_height: f32 = 2.0,
        /// Lid depth, m.
        lid_depth: f32 = 12.5,
        /// Lid centre height, m.
        lid_y: f32 = 2.0,
        /// Beacon height, m.
        glow_height: f32 = 7.0,
        /// Beacon glow size, m.
        glow: f32 = 2.5,
    }
}

crate::tweaks! {
    /// A derelict hulk: a jumble of plates and a tank.
    pub struct HulkTweaks {
        /// Hull plates in the jumble.
        plates: usize = 7,
        /// Smallest plate width, m.
        width_min: f32 = 8.0,
        /// Largest plate width, m.
        width_max: f32 = 26.0,
        /// Smallest plate thickness, m.
        height_min: f32 = 4.0,
        /// Largest plate thickness, m.
        height_max: f32 = 12.0,
        /// Shortest plate, m.
        length_min: f32 = 10.0,
        /// Longest plate, m.
        length_max: f32 = 40.0,
        /// Largest plate yaw either way, radians.
        yaw: f32 = 0.6,
        /// Largest plate roll either way, radians.
        roll: f32 = 0.4,
        /// Farthest a plate sits from the centre, m.
        scatter: f32 = 14.0,
        /// Tank radius, m.
        tank_radius: f32 = 7.0,
        /// Tank length, m.
        tank_length: f32 = 20.0,
        /// Tank yaw, radians.
        tank_turn: f32 = 0.7,
        /// Tank position across, m.
        tank_x: f32 = 10.0,
        /// Tank position up, m.
        tank_y: f32 = -4.0,
        /// Tank position along, m.
        tank_z: f32 = 12.0,
    }
}

crate::tweaks! {
    /// Things to crack open.
    pub struct CacheTweaks {
        relic: RelicTweaks,
        data: DataCacheTweaks,
        strongbox: StrongboxTweaks,
        hulk: HulkTweaks,
        /// Edge rounding radius, m.
        rounding: f32 = 0.6,
    }
}

crate::tweaks! {
    /// Player facilities: a base block and solar wing, plus what the facility does.
    pub struct FacilityTweaks {
        /// Base block width and depth, m.
        base_width: f32 = 14.0,
        /// Base block height, m.
        base_height: f32 = 6.0,
        /// Solar wing span, m.
        solar_span: f32 = 30.0,
        /// Solar wing thickness, m.
        solar_thickness: f32 = 0.6,
        /// Solar wing depth, m.
        solar_depth: f32 = 9.0,
        /// Solar wing height above the centre, m.
        solar_height: f32 = 4.0,
        /// Mining rig: drill shaft radius, m.
        drill_radius: f32 = 1.2,
        /// Mining rig: drill shaft length, m.
        drill_length: f32 = 26.0,
        /// Mining rig: drill shaft centre below the base, m.
        drill_drop: f32 = 14.0,
        /// Mining rig: drill bit radius, m.
        bit_radius: f32 = 3.0,
        /// Mining rig: drill bit length, m.
        bit_length: f32 = 6.0,
        /// Mining rig: drill bit below the base, m.
        bit_drop: f32 = 29.0,
        /// Ice harvester: tank radius, m.
        tank_radius: f32 = 6.0,
        /// Ice harvester: tank distance either side, m.
        tank_spread: f32 = 8.0,
        /// Ice harvester: tanks below the base, m.
        tank_drop: f32 = 6.0,
        /// Hydroponics: dome radius, m.
        dome_radius: f32 = 10.0,
        /// Hydroponics: dome height as a share of its radius.
        dome_squash: f32 = 0.6,
        /// Hydroponics: dome below the base, m.
        dome_drop: f32 = 5.0,
        /// Smelter: furnace block size, m.
        smelter_size: f32 = 10.0,
        /// Smelter: furnace block below the base, m.
        smelter_drop: f32 = 7.0,
        /// Smelter: glowing mouth width, m.
        mouth_width: f32 = 4.0,
        /// Smelter: glowing mouth height, m.
        mouth_height: f32 = 2.0,
        /// Smelter: glowing mouth depth, m.
        mouth_depth: f32 = 10.5,
        /// Smelter: glowing mouth below the base, m.
        mouth_drop: f32 = 4.0,
        /// Fab lab: block width and depth, m.
        fab_width: f32 = 12.0,
        /// Fab lab: block height, m.
        fab_height: f32 = 10.0,
        /// Fab lab: block below the base, m.
        fab_drop: f32 = 7.0,
        /// Beacon height, m.
        light_height: f32 = 8.0,
        /// Beacon glow size, m.
        light_size: f32 = 2.5,
        /// Edge rounding radius, m.
        rounding: f32 = 0.8,
    }
}

crate::tweaks! {
    /// Minable asteroids (unit radius): a stretched ball with lumps, ridges,
    /// craters, grit and cleavage faces.
    pub struct AsteroidTweaks {
        /// Icosphere subdivisions of the mesh (each level quadruples the triangles).
        detail: u32 = 4,
        /// Smallest fused-on lump, as a bulge height.
        lump_min: f32 = 0.25,
        /// Largest fused-on lump, as a bulge height.
        lump_max: f32 = 0.45,
        /// How tightly a lump is gathered round its direction (power).
        lump_falloff: i32 = 4,
        /// Fewest craters.
        craters_min: usize = 6,
        /// Craters vary by up to one less than this beyond the fewest.
        craters_spread: usize = 8,
        /// Smallest crater radius, radians of the ball.
        crater_min: f32 = 0.12,
        /// Largest crater radius, radians of the ball.
        crater_max: f32 = 0.5,
        /// Shallowest crater, as a share of its radius.
        crater_depth_min: f32 = 0.18,
        /// Deepest crater, as a share of its radius.
        crater_depth_max: f32 = 0.32,
        /// Where the crater rim peaks, in crater radii.
        rim_at: f32 = 1.05,
        /// Rim half-width, in crater radii.
        rim_width: f32 = 0.3,
        /// Rim height, as a share of the crater's depth.
        rim_height: f32 = 0.35,
        /// Least stretch across.
        stretch_min: f32 = 0.85,
        /// Most stretch across.
        stretch_max: f32 = 1.25,
        /// Least stretch up (flattening).
        flat_min: f32 = 0.6,
        /// Most stretch up.
        flat_max: f32 = 0.95,
        /// Fewest flat cleavage faces.
        cuts_min: usize = 3,
        /// Cleavage faces vary by up to one less than this beyond the fewest.
        cuts_spread: usize = 5,
        /// Deepest cut, as the plane's distance from the centre.
        cut_min: f32 = 0.78,
        /// Shallowest cut, as the plane's distance from the centre.
        cut_max: f32 = 0.97,
        /// How much grit roughens a cut face.
        cut_grit: f32 = 0.5,
        /// How worn a cut's edges are (soft-minimum width).
        cut_wear: f32 = 0.04,
        /// Broad shape noise frequency.
        base_scale: f32 = 1.3,
        /// Broad shape noise octaves.
        base_octaves: u32 = 3,
        /// Broad shape noise height.
        base_relief: f32 = 0.45,
        /// Ridged rubble noise frequency.
        ridge_scale: f32 = 3.2,
        /// Ridged rubble noise octaves.
        ridge_octaves: u32 = 3,
        /// Ridged rubble height.
        ridge_relief: f32 = 0.12,
        /// Fine grit noise frequency.
        grit_scale: f32 = 11.0,
        /// Fine grit noise octaves.
        grit_octaves: u32 = 2,
        /// Fine grit height.
        grit_relief: f32 = 0.035,
        /// How far below the mean surface a point is fully in shadow.
        hollow_depth: f32 = 0.15,
        /// Occlusion in crater floors, 0-1.
        crater_shade: f32 = 0.35,
        /// Occlusion in low ground, 0-1.
        low_shade: f32 = 0.3,
        /// Darkest occlusion, 0-1.
        shade_floor: f32 = 0.35,
    }
}

crate::tweaks! {
    /// Clusters of small scenery rocks in asteroid fields.
    pub struct DebrisTweaks {
        /// Rocks per cluster.
        pebbles: usize = 44,
        /// Chance a rock is a big one.
        big_chance: f32 = 0.12,
        /// Big rocks' size multiplier.
        big_scale: f32 = 2.2,
        /// Smallest rock radius, m.
        size_min: f32 = 0.8,
        /// Largest rock radius, m.
        size_max: f32 = 4.5,
        /// Nearest a rock sits to the cluster's centre, m.
        spread_min: f32 = 10.0,
        /// Farthest a rock sits from the cluster's centre, m.
        spread_max: f32 = 170.0,
        /// Cluster's height as a share of its width.
        spread_flat: f32 = 0.35,
        /// Least stretch across.
        stretch_min: f32 = 0.7,
        /// Most stretch across.
        stretch_max: f32 = 1.3,
        /// Least stretch up.
        flat_min: f32 = 0.5,
        /// Most stretch up.
        flat_max: f32 = 0.9,
        /// Icosphere subdivisions of a big rock.
        big_detail: u32 = 3,
        /// Icosphere subdivisions of a small rock.
        small_detail: u32 = 2,
        /// Lumpiness noise frequency (grows with the root of the size).
        noise_scale: f32 = 2.0,
        /// Lumpiness noise octaves.
        noise_octaves: u32 = 3,
        /// Lumpiness height, in rock radii.
        noise_relief: f32 = 0.8,
        /// Occlusion at the centre of a rock.
        ao_base: f32 = 0.55,
        /// Occlusion added per rock radius out.
        ao_reach: f32 = 0.45,
        /// Darkest occlusion.
        ao_floor: f32 = 0.4,
        /// Collision ball size as a share of a rock's mean radius.
        solid_fit: f32 = 0.9,
    }
}

crate::tweaks! {
    /// How the rock materials shade (colours stay in code).
    pub struct RockLookTweaks {
        /// Ore rock: vein amount, 0-1.
        ore_veins: f32 = 0.75,
        /// Ore rock: vein metalness, 0-1.
        ore_metal: f32 = 0.9,
        /// Ore rock: vein glow.
        ore_emit: f32 = 0.1,
        /// Ore rock: roughness, 0-1.
        ore_rough: f32 = 0.82,
        /// Ice: vein amount, 0-1.
        ice_veins: f32 = 0.6,
        /// Ice: vein metalness, 0-1.
        ice_metal: f32 = 0.0,
        /// Ice: vein glow.
        ice_emit: f32 = 0.0,
        /// Ice: roughness, 0-1.
        ice_rough: f32 = 0.32,
        /// Crystal: vein amount, 0-1.
        crystal_veins: f32 = 0.9,
        /// Crystal: vein metalness, 0-1.
        crystal_metal: f32 = 0.0,
        /// Crystal: vein glow.
        crystal_emit: f32 = 0.7,
        /// Crystal: roughness, 0-1.
        crystal_rough: f32 = 0.78,
        /// Plain rock: vein amount, 0-1.
        rock_veins: f32 = 0.35,
        /// Plain rock: vein metalness, 0-1.
        rock_metal: f32 = 0.0,
        /// Plain rock: vein glow.
        rock_emit: f32 = 0.0,
        /// Plain rock: roughness, 0-1.
        rock_rough: f32 = 0.88,
    }
}

crate::tweaks! {
    /// Torn-off hull scrap, about a metre across.
    pub struct ScrapTweaks {
        /// Corner points of the jagged plate.
        points: usize = 12,
        /// Thinnest plate, as a share of its width.
        thin_min: f32 = 0.15,
        /// Thickest plate, as a share of its width.
        thin_max: f32 = 0.35,
        /// Least plate depth, as a share of its width.
        deep_min: f32 = 0.6,
        /// Most plate depth, as a share of its width.
        deep_max: f32 = 0.9,
        /// Innermost a plate corner sits, as a share of the extent.
        jag_min: f32 = 0.5,
        /// Outermost a plate corner sits, as a share of the extent.
        jag_max: f32 = 1.0,
        /// Frame strut thickness, m.
        strut_width: f32 = 0.12,
        /// Shortest frame strut, m.
        strut_min: f32 = 1.2,
        /// Longest frame strut, m.
        strut_max: f32 = 1.8,
        /// Strut's largest yaw either way, radians.
        strut_yaw: f32 = 0.8,
        /// Strut's largest pitch either way, radians.
        strut_pitch: f32 = 0.4,
        /// Strut's largest offset across, m.
        strut_shift: f32 = 0.3,
        /// Strut's height above the plate, m.
        strut_lift: f32 = 0.1,
        /// Edge rounding radius, m.
        rounding: f32 = 0.04,
    }
}

crate::tweaks! {
    /// A jettisoned cargo pod.
    pub struct PodTweaks {
        /// Canister radius, m.
        radius: f32 = 1.6,
        /// Canister length, m.
        length: f32 = 4.0,
        /// End cap radius, m.
        cap_radius: f32 = 1.75,
        /// End cap thickness, m.
        cap_thickness: f32 = 0.6,
        /// End caps' distance from the middle, m.
        cap_offset: f32 = 1.6,
        /// Beacon distance from the middle, m.
        beacon_height: f32 = 2.3,
        /// Beacon glow size, m.
        beacon_size: f32 = 1.6,
        /// Edge rounding radius, m.
        rounding: f32 = 0.4,
    }
}

crate::tweaks! {
    /// A droid breacher pod.
    pub struct BoardingPodTweaks {
        /// Hull radius, m.
        radius: f32 = 1.4,
        /// Hull length, m.
        length: f32 = 4.6,
        /// Cutter nose radius, m.
        nose_radius: f32 = 1.35,
        /// Cutter nose length, m.
        nose_length: f32 = 2.2,
        /// Cutter nose position forward (-Z), m.
        nose_z: f32 = -3.3,
        /// Thruster radius, m.
        thruster_radius: f32 = 1.0,
        /// Thruster length, m.
        thruster_length: f32 = 1.0,
        /// Thruster position aft, m.
        thruster_z: f32 = 2.5,
        /// Horizontal fin span, m.
        fin_span: f32 = 3.4,
        /// Vertical fin height, m.
        fin_height: f32 = 2.6,
        /// Fin thickness, m.
        fin_thickness: f32 = 0.22,
        /// Fin chord, m.
        fin_chord: f32 = 1.6,
        /// Fin position aft, m.
        fin_z: f32 = 1.1,
        /// Exhaust glow position aft, m.
        glow_z: f32 = 3.1,
        /// Exhaust glow size, m.
        glow_size: f32 = 2.4,
        /// Edge rounding radius, m.
        rounding: f32 = 0.25,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        gate: GateTweaks,
        accel_gate: AccelGateTweaks,
        cache: CacheTweaks,
        facility: FacilityTweaks,
        asteroid: AsteroidTweaks,
        debris: DebrisTweaks,
        rock: RockLookTweaks,
        scrap: ScrapTweaks,
        pod: PodTweaks,
        boarding_pod: BoardingPodTweaks,
    }
}

// DECISION lamp-palette [default]: A faction's running-light colour is snapped to one of four lamp materials (white, amber, red, cyan) for station lights.
/// The lamp material closest to a faction's running-light colour.
pub fn lamp(f: FactionId) -> Mat {
    let c = f.get().lamp;
    let (mx, mn) = (c.max_element(), c.min_element());
    if mx - mn < 0.25 {
        LampWhite
    } else if c.x >= c.y && c.x >= c.z {
        if c.y > c.x * 0.55 { LampAmber } else { LampRed }
    } else if c.y > c.z * 1.2 && c.x > c.z {
        LampAmber
    } else {
        LampCyan
    }
}

pub fn station(kind: StationKind, f: FactionId) -> Model {
    super::stations::station(kind, f)
}

trait PipeModel: Sized {
    fn pipe(self, f: impl FnOnce(Self) -> Self) -> Self {
        f(self)
    }
}
impl PipeModel for Model {}

// DECISION fixed-props [inferred]: Gates, acceleration gates, caches, facilities and cargo pods are hand-built props, the same in every galaxy.
//   why: they're interface landmarks and should read the same everywhere.
pub fn gate() -> Model {
    let t = crate::tweak::tweaks();
    let k = &t.structures.gate;
    Model::new()
        .bone(0, Vec3::ZERO)
        .with_all((0..k.ring_plates).map(|i| {
            let a0 = i as f32 / k.ring_plates as f32 * TAU;
            part(Shape::ring_segment(k.ring_inner, k.ring_outer, k.ring_thickness, a0, a0 + TAU / k.ring_plates as f32 * k.ring_fill), if i % 3 == 0 { Hazard } else { DarkPlate })
        }))
        .with_all((0..k.halo_plates).map(|i| {
            let a0 = i as f32 / k.halo_plates as f32 * TAU;
            part(Shape::ring_segment(k.halo_inner, k.halo_outer, k.halo_thickness, a0, a0 + TAU / k.halo_plates as f32 * k.halo_fill), Chrome).on(1)
        }))
        .with(part(Shape::cylinder(24, k.core_radius, k.core_thickness), GateCore))
        .with_all((0..k.pylons).map(|i| {
            let a = i as f32 / k.pylons as f32 * TAU + k.pylon_turn;
            part(Shape::cuboid(k.pylon_width, k.pylon_height, k.pylon_depth).rot_z(a).at(vec3(a.sin(), -a.cos(), 0.0) * -k.pylon_distance), Plate)
        }))
        .pipe(|m| (0..k.lights).fold(m, |m, i| {
            let a = i as f32 / k.lights as f32 * TAU;
            m.glow(glow(Blink, vec3(a.cos(), a.sin(), 0.0) * k.light_radius, Vec3::new(0.7, 0.5, 1.0), k.light_size))
        }))
}

/// An acceleration gate: a compact ring that flings ships into deadspace.
pub fn accel_gate() -> Model {
    let t = crate::tweak::tweaks();
    let k = &t.structures.accel_gate;
    let cyan = Vec3::new(0.4, 0.9, 1.0);
    Model::new()
        .bone(0, Vec3::ZERO)
        .with_all((0..k.ring_plates).map(|i| {
            let a0 = i as f32 / k.ring_plates as f32 * TAU;
            part(Shape::ring_segment(k.ring_inner, k.ring_outer, k.ring_thickness, a0, a0 + TAU / k.ring_plates as f32 * k.ring_fill), if i % 2 == 0 { Hazard } else { Gunmetal })
        }))
        .with_all((0..k.halo_plates).map(|i| {
            let a0 = i as f32 / k.halo_plates as f32 * TAU;
            part(Shape::ring_segment(k.halo_inner, k.halo_outer, k.halo_thickness, a0, a0 + TAU / k.halo_plates as f32 * k.halo_fill), Chrome).on(1)
        }))
        .with(part(Shape::cylinder(20, k.core_radius, k.core_thickness), EngineCold))
        .with_all([-1.0, 1.0].map(|s| part(Shape::chamfered(k.pod_width, k.pod_height, k.pod_depth, k.pod_bevel).at_xyz(s * k.pod_distance, 0.0, 0.0), DarkPlate)))
        .glow(glow(Steady, Vec3::ZERO, cyan, k.core_glow))
        .glow(glow(Blink, Vec3::new(k.pod_distance, k.blink_height, 0.0), cyan, k.blink_size))
        .glow(glow(Blink, Vec3::new(-k.pod_distance, k.blink_height, 0.0), cyan, k.blink_size))
}

/// Things to crack open: relic monoliths, data cores, strongboxes, hulks.
pub fn cache(kind: CacheKind) -> Model {
    let t = crate::tweak::tweaks();
    let c = &t.structures.cache;
    match kind {
        CacheKind::Relic => {
            let r = &c.relic;
            Model::new()
                .with(part(Shape::gem(6, r.radius, r.length, r.girdle).rot_x(FRAC_PI_2), CrystalRock).sharp())
                .with_all([-1.0, 1.0].map(|k| part(Shape::cuboid(r.fin_width, r.fin_height, r.fin_depth).at_xyz(k * r.fin_spread, -r.fin_drop, 0.0), Brass)))
                .with(part(Shape::cylinder(8, r.base_radius, r.base_height).rot_x(FRAC_PI_2).at_xyz(0.0, -r.base_drop, 0.0), Gunmetal))
                .glow(glow(Steady, Vec3::ZERO, Vec3::new(0.7, 0.5, 1.0), r.glow))
        }
        CacheKind::Data => {
            let d = &c.data;
            Model::new()
                .with(part(Shape::chamfered(d.size, d.size, d.size, d.bevel), DarkPlate).layer(crate::gfx::model::Layer::strip(LampCyan, Vec3::Y).facing(crate::gfx::model::Facing::Side).band(d.strip_lo, d.strip_hi).pitch(d.strip_pitch)))
                .with(part(Shape::cylinder(6, d.antenna_radius, d.antenna_length).rot_x(FRAC_PI_2).at_xyz(0.0, d.antenna_height, 0.0), Chrome))
                .glow(glow(Blink, Vec3::new(0.0, d.glow_height, 0.0), Vec3::new(0.4, 0.9, 1.0), d.glow))
        }
        CacheKind::Strongbox => {
            let b = &c.strongbox;
            Model::new()
                .with(part(Shape::chamfered(b.width, b.height, b.depth, b.bevel), Hazard))
                .with(part(Shape::cuboid(b.lid_width, b.lid_height, b.lid_depth).at_xyz(0.0, b.lid_y, 0.0), DarkPlate))
                .glow(glow(Blink, Vec3::new(0.0, b.glow_height, 0.0), Vec3::new(1.0, 0.8, 0.3), b.glow))
        }
        CacheKind::Hulk => {
            let h = &c.hulk;
            let mut g = Gen::seeded(77);
            Model::new()
                .with_all((0..h.plates).map(|i| {
                    let s = vec3(g.range(h.width_min, h.width_max), g.range(h.height_min, h.height_max), g.range(h.length_min, h.length_max));
                    part(Shape::cuboid(s.x, s.y, s.z).rot_y(g.range(-h.yaw, h.yaw)).rot_z(g.range(-h.roll, h.roll)).at(g.unit_vec3() * g.range(0.0, h.scatter)), [Hull, Rust, DarkPlate][i % 3])
                }))
                .with(part(Shape::cylinder(10, h.tank_radius, h.tank_length).rot_y(h.tank_turn).at_xyz(h.tank_x, h.tank_y, h.tank_z), Rust))
        }
    }
}

pub fn facility(kind: FacilityKind) -> Model {
    let t = crate::tweak::tweaks();
    let k = &t.structures.facility;
    let base = Model::new().with(part(Shape::cuboid(k.base_width, k.base_height, k.base_width), Plate)).with(part(Shape::cuboid(k.solar_span, k.solar_thickness, k.solar_depth).at_xyz(0.0, k.solar_height, 0.0), Solar));
    match kind {
        FacilityKind::MiningRig => base
            .with(part(Shape::cylinder(6, k.drill_radius, k.drill_length).rot_x(FRAC_PI_2).at_xyz(0.0, -k.drill_drop, 0.0), Hazard))
            .with(part(Shape::cone(6, k.bit_radius, k.bit_length).rot_x(-FRAC_PI_2).at_xyz(0.0, -k.bit_drop, 0.0), Chrome)),
        FacilityKind::IceHarvester => base.with_all([-k.tank_spread, k.tank_spread].map(|x| part(Shape::sphere(24, k.tank_radius).at_xyz(x, -k.tank_drop, 0.0), Chrome))),
        FacilityKind::Hydroponics => base.with(part(Shape::sphere(40, k.dome_radius).scale(vec3(1.0, k.dome_squash, 1.0)).at_xyz(0.0, -k.dome_drop, 0.0), Glass)),
        FacilityKind::Smelter => base
            .with(part(Shape::cuboid(k.smelter_size, k.smelter_size, k.smelter_size).at_xyz(0.0, -k.smelter_drop, 0.0), Rust))
            .with(part(Shape::cuboid(k.mouth_width, k.mouth_height, k.mouth_depth).at_xyz(0.0, -k.mouth_drop, 0.0), EngineHot)),
        FacilityKind::FabLab => base.with(part(Shape::cuboid(k.fab_width, k.fab_height, k.fab_width).at_xyz(0.0, -k.fab_drop, 0.0), Windows)),
    }
    .glow(glow(Blink, vec3(0.0, k.light_height, 0.0), Vec3::new(0.4, 1.0, 0.6), k.light_size))
}

// DECISION asteroid-shapes [deliberate]: Asteroids are real meshes, not hulls: a sphere subdivided to 5,120 triangles, pushed out into one to three fused lumps, with ridged noise for rubbly relief, 6 to 13 craters (bowls with raised rims) and fine grit, then stretched. Hollows bake darker occlusion. Rock, ore rock, ice or crystal by what they hold. (Tweaks: structures.asteroid.)
//   why: the player found the rocks ugly up close; convex hulls of noisy points had no craters or hollows, only big flat facets.
//   alt: noise-displaced convex hulls (the previous rocks).
/// Unit-radius asteroid.
/// An asteroid's shape, as a height over the unit sphere: a few lumps,
/// craters, ridges and flat cleavage faces on a stretched ball.
pub struct RockForm {
    seed: u64,
    lumps: Vec<(Vec3, f32)>,
    craters: Vec<(Vec3, f32, f32)>,
    stretch: Vec3,
    cuts: Vec<(Vec3, f32)>,
    /// The farthest point, so the model fits a unit sphere.
    reach: f32,
    /// The numbers it was shaped with.
    shape: AsteroidTweaks,
}

impl RockForm {
    fn new(variant: u8, k: &AsteroidTweaks) -> RockForm {
        let mut g = Gen::seeded(variant as u64 * 7 + 1);
        let seed = variant as u64;
        // Extra lumps fused on, as bulges toward their directions.
        let lumps: Vec<(Vec3, f32)> = (0..(variant % 3) as usize).map(|_| (g.unit_vec3(), g.range(k.lump_min, k.lump_max))).collect();
        let craters: Vec<(Vec3, f32, f32)> = (0..k.craters_min + (variant as usize * 5) % k.craters_spread.max(1))
            .map(|_| {
                let a = g.range(k.crater_min, k.crater_max);
                (g.unit_vec3(), a, a * g.range(k.crater_depth_min, k.crater_depth_max))
            })
            .collect();
        let stretch = vec3(g.range(k.stretch_min, k.stretch_max), g.range(k.flat_min, k.flat_max), g.range(k.stretch_min, k.stretch_max));
        // A few flat cleavage faces, so it reads as broken rock, not a lump.
        let cuts: Vec<(Vec3, f32)> = (0..k.cuts_min + (variant as usize * 3) % k.cuts_spread.max(1)).map(|_| (g.unit_vec3(), g.range(k.cut_min, k.cut_max))).collect();
        let f = RockForm { seed, lumps, craters, stretch, cuts, reach: 1.0, shape: k.clone() };
        let reach = icosphere(k.detail).0.iter().map(|&n| f.point(n).length()).fold(0.0f32, f32::max);
        RockForm { reach, ..f }
    }

    /// Height at a direction, and how hollow it is there.
    fn height(&self, n: Vec3) -> (f32, f32) {
        let (seed, k) = (self.seed, &self.shape);
        let base = (fbm3(n * k.base_scale, k.base_octaves, seed) - 0.5) * k.base_relief;
        let bulge: f32 = self.lumps.iter().map(|&(d, w)| w * n.dot(d).max(0.0).powi(k.lump_falloff)).sum();
        let ridged = {
            let r = 1.0 - (fbm3(n * k.ridge_scale, k.ridge_octaves, seed + 7) * 2.0 - 1.0).abs();
            r * r * k.ridge_relief
        };
        let grit = (fbm3(n * k.grit_scale, k.grit_octaves, seed + 13) - 0.5) * k.grit_relief;
        let mut crater = 0.0;
        let mut hollow = 0.0f32;
        for &(c, a, depth) in &self.craters {
            let t = n.dot(c).clamp(-1.0, 1.0).acos() / a;
            if t < 1.0 {
                crater += depth * (t * t - 1.0);
                hollow = hollow.max(1.0 - t * t);
            }
            let rim = 1.0 - ((t - k.rim_at) / k.rim_width).powi(2);
            if rim > 0.0 {
                crater += depth * k.rim_height * rim;
            }
        }
        let h = 1.0 + base + bulge + ridged + grit + crater;
        // Cleaved: no further out along each cut's normal than its plane
        // (a soft minimum, so the edges are worn rather than knife-sharp).
        let h = self.cuts.iter().fold(h, |h, &(d, c)| {
            let along = n.dot(d);
            if along <= 0.05 {
                return h;
            }
            let lim = c / along + grit * k.cut_grit;
            let s = k.cut_wear;
            let t = ((lim - h) / s * 0.5 + 0.5).clamp(0.0, 1.0);
            lim + (h - lim) * t - s * t * (1.0 - t)
        });
        (h, hollow)
    }

    /// The surface point over unit direction `n` (before fitting the unit
    /// sphere).
    fn point(&self, n: Vec3) -> Vec3 {
        n * self.height(n).0 * self.stretch
    }

    /// How far the surface is from the centre along local direction `d`, in
    /// units of the rock's radius (at most 1).
    pub fn surface(&self, d: Vec3) -> f32 {
        // The stretch is linear, so the sphere direction under `d` is `d`
        // un-stretched.
        let n = (d / self.stretch).normalize_or(Vec3::Y);
        self.point(n).length() / self.reach
    }
}

thread_local! {
    static FORMS: RefCell<Fresh<u8, Rc<RockForm>>> = RefCell::new(Fresh::new());
}

/// The shape of asteroid `variant`, built once per tweak epoch.
pub fn rock_form(variant: u8) -> Rc<RockForm> {
    let v = variant % 16;
    FORMS.with(|f| f.borrow_mut().get(&v)).unwrap_or_else(|| {
        let form = Rc::new(RockForm::new(v, &crate::tweak::tweaks().structures.asteroid));
        FORMS.with(|f| f.borrow_mut().put(v, form))
    })
}

pub fn asteroid(variant: u8, ore: Commodity) -> Model {
    let t = crate::tweak::tweaks();
    let k = &t.structures.asteroid;
    let mat = match ore {
        Commodity::Ice => IceRock,
        Commodity::Crystal => CrystalRock,
        _ if variant % 2 == 0 => OreRock,
        _ => Rock,
    };
    let form = rock_form(variant);
    let (verts, tris) = icosphere(k.detail);
    let shaped: Vec<(Vec3, f32)> = verts.iter().map(|&n| (form.point(n), form.height(n).1)).collect();
    let pos: Vec<Vec3> = shaped.iter().map(|(p, _)| *p / form.reach).collect();
    // Smooth normals, area-weighted.
    let mut normals = vec![Vec3::ZERO; pos.len()];
    for t in &tris {
        let [a, b, c] = t.map(|i| pos[i as usize]);
        let n = (b - a).cross(c - a);
        for &i in t {
            normals[i as usize] += n;
        }
    }
    let normals: Vec<Vec3> = normals.into_iter().map(|n| n.normalize_or_zero()).collect();
    // Hollows: crater floors and anything sunk below its neighbours.
    let mean = pos.iter().map(|p| p.length()).sum::<f32>() / pos.len() as f32;
    let ao: Vec<f32> = shaped.iter().zip(&pos).map(|((_, hollow), p)| {
        let low = ((mean - p.length()) / k.hollow_depth).clamp(0.0, 1.0);
        (1.0 - k.crater_shade * hollow - k.low_shade * low).clamp(k.shade_floor, 1.0)
    }).collect();
    let look = rock_look(mat, variant as f32 * 0.37 + 0.11, 1.0, &t.structures.rock);
    let mesh = Mesh { verts: pos, normals, tris, ao, rock: Some(look), ..Default::default() };
    Model::new().with(mesh_part(mesh, mat))
}

/// How each rock material shades, as procedural rock.
fn rock_look(mat: Mat, seed: f32, noise: f32, k: &RockLookTweaks) -> crate::gfx::model::RockLook {
    use crate::gfx::model::RockLook;
    let hex = |c: u32| vec3(((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0);
    match mat {
        OreRock => RockLook { base: hex(0x5a524b), vein: hex(0xd9b46e), veins: k.ore_veins, metal: k.ore_metal, emit: k.ore_emit, rough: k.ore_rough, seed, noise },
        IceRock => RockLook { base: hex(0xaecbdb), vein: hex(0x3f7393), veins: k.ice_veins, metal: k.ice_metal, emit: k.ice_emit, rough: k.ice_rough, seed, noise },
        CrystalRock => RockLook { base: hex(0x423b48), vein: hex(0xb46ae6), veins: k.crystal_veins, metal: k.crystal_metal, emit: k.crystal_emit, rough: k.crystal_rough, seed, noise },
        _ => RockLook { base: hex(0x645a51), vein: hex(0x463e37), veins: k.rock_veins, metal: k.rock_metal, emit: k.rock_emit, rough: k.rock_rough, seed, noise },
    }
}

/// A unit icosphere subdivided `level` times: (vertices, triangles).
fn icosphere(level: u32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let mut v: Vec<Vec3> = [(-1.0, t, 0.0), (1.0, t, 0.0), (-1.0, -t, 0.0), (1.0, -t, 0.0), (0.0, -1.0, t), (0.0, 1.0, t), (0.0, -1.0, -t), (0.0, 1.0, -t), (t, 0.0, -1.0), (t, 0.0, 1.0), (-t, 0.0, -1.0), (-t, 0.0, 1.0)]
        .iter()
        .map(|&(x, y, z)| vec3(x, y, z).normalize())
        .collect();
    let mut f: Vec<[u32; 3]> = vec![
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    for _ in 0..level {
        let mut mid: std::collections::HashMap<(u32, u32), u32> = std::collections::HashMap::new();
        let mut split = |a: u32, b: u32, v: &mut Vec<Vec3>| *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
            v.push(((v[a as usize] + v[b as usize]) * 0.5).normalize());
            v.len() as u32 - 1
        });
        f = f.iter().flat_map(|&[a, b, c]| {
            let (ab, bc, ca) = (split(a, b, &mut v), split(b, c, &mut v), split(c, a, &mut v));
            [[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]
        }).collect();
    }
    (v, f)
}

// DECISION debris-scenery [deliberate]: Asteroid fields are filled out with clusters of 44 small rocks (tweak: structures.debris.pebbles) baked into one model each; they're scenery only and can't be mined.
//   why: a dense field without a draw call per pebble.
/// A drifting cluster of small rocks and gravel, baked as one model so an
/// asteroid field can be dense without a draw call per pebble. Purely
/// scenery: the minable asteroids are separate.
/// One rock of a debris cluster: where it sits, its size and shape.
#[derive(Clone, Copy, Debug)]
pub struct Pebble {
    pub at: Vec3,
    pub r: f32,
    stretch: Vec3,
    turn: f32,
    big: bool,
    mat: Mat,
    seed: u64,
    /// Collision ball size as a share of its mean radius.
    fit: f32,
}

impl Pebble {
    /// The radius of a ball that roughly fills it, for bumping into.
    pub fn solid(&self) -> f32 {
        self.r * (self.stretch.x + self.stretch.y + self.stretch.z) / 3.0 * self.fit
    }
}

thread_local! {
    static LAYOUTS: RefCell<Fresh<u8, Vec<Pebble>>> = RefCell::new(Fresh::new());
}

/// The rocks of debris cluster `variant` (in the cluster's own frame), laid
/// out once per tweak epoch.
pub fn debris_layout(variant: u8) -> Vec<Pebble> {
    let v = variant % 4;
    LAYOUTS.with(|l| l.borrow_mut().get(&v)).unwrap_or_else(|| {
        let t = crate::tweak::tweaks();
        let k = &t.structures.debris;
        let mut g = Gen::seeded(v as u64 * 31 + 5);
        let seed = 1000 + v as u64 * 17;
        let layout = (0..k.pebbles)
            .map(|i| {
                let big = g.chance(k.big_chance);
                let r = g.range(k.size_min, k.size_max) * if big { k.big_scale } else { 1.0 };
                let at = g.unit_vec3() * g.range(k.spread_min, k.spread_max) * vec3(1.0, k.spread_flat, 1.0);
                let stretch = vec3(g.range(k.stretch_min, k.stretch_max), g.range(k.flat_min, k.flat_max), g.range(k.stretch_min, k.stretch_max));
                let mat = *g.pick(&[Rock, Rock, Rock, OreRock, IceRock]);
                Pebble { at, r, stretch, turn: g.range(0.0, 6.0), big, mat, seed: seed + i as u64, fit: k.solid_fit }
            })
            .collect();
        LAYOUTS.with(|l| l.borrow_mut().put(v, layout))
    })
}

pub fn debris(variant: u8) -> Model {
    let t = crate::tweak::tweaks();
    let k = &t.structures.debris;
    let rocks: Vec<Part> = debris_layout(variant)
        .iter()
        .map(|p| {
            let (verts, tris) = icosphere(if p.big { k.big_detail } else { k.small_detail });
            let s = p.seed;
            let rot = glam::Quat::from_rotation_y(p.turn);
            let local: Vec<Vec3> = verts.iter().map(|&n| n * (1.0 + (fbm3(n * k.noise_scale * p.r.sqrt(), k.noise_octaves, s) - 0.5) * k.noise_relief) * p.stretch).collect();
            let pos: Vec<Vec3> = local.iter().map(|&q| p.at + rot * (q * p.r)).collect();
            let mut normals = vec![Vec3::ZERO; pos.len()];
            for t in &tris {
                let [a, b, c] = t.map(|i| pos[i as usize]);
                let n = (b - a).cross(c - a);
                for &i in t {
                    normals[i as usize] += n;
                }
            }
            let normals: Vec<Vec3> = normals.into_iter().map(|n| n.normalize_or_zero()).collect();
            let ao = local.iter().map(|q| (k.ao_base + k.ao_reach * q.length()).clamp(k.ao_floor, 1.0)).collect();
            let look = rock_look(p.mat, (s % 97) as f32 * 0.37, 1.0 / p.r.max(0.5), &t.structures.rock);
            mesh_part(Mesh { verts: pos, normals, tris, ao, rock: Some(look), ..Default::default() }, p.mat)
        })
        .collect();
    Model::new().with_all(rocks)
}

/// A torn-off piece of hull about a metre across: a jagged bit of plating,
/// sometimes with a length of frame still attached.
pub fn scrap(variant: u8) -> Model {
    let t = crate::tweak::tweaks();
    let k = &t.structures.scrap;
    let mut g = Gen::seeded(0x5c4a_9 + variant as u64 * 7);
    let flat = vec3(1.0, g.range(k.thin_min, k.thin_max), g.range(k.deep_min, k.deep_max));
    let plate = Shape::from_points((0..k.points).map(|_| g.unit_vec3() * flat * g.range(k.jag_min, k.jag_max)));
    let mat = *g.pick(&[DarkPlate, Gunmetal, Plate, Carbon]);
    let mut m = Model::new().with(part(plate, mat));
    if variant % 2 == 0 {
        let strut = Shape::cuboid(k.strut_width, k.strut_width, g.range(k.strut_min, k.strut_max)).rot_y(g.range(-k.strut_yaw, k.strut_yaw)).rot_x(g.range(-k.strut_pitch, k.strut_pitch)).at_xyz(g.range(-k.strut_shift, k.strut_shift), k.strut_lift, 0.0);
        m = m.with(part(strut, Gunmetal));
    }
    m
}

/// A jettisoned cargo pod: hazard-striped canister with a beacon.
pub fn pod() -> Model {
    let t = crate::tweak::tweaks();
    let k = &t.structures.pod;
    Model::new()
        .with(part(Shape::cylinder(8, k.radius, k.length).rot_x(std::f32::consts::FRAC_PI_2), Hazard))
        .with(part(Shape::cylinder(8, k.cap_radius, k.cap_thickness).rot_x(std::f32::consts::FRAC_PI_2).at_xyz(0.0, k.cap_offset, 0.0), DarkPlate))
        .with(part(Shape::cylinder(8, k.cap_radius, k.cap_thickness).rot_x(std::f32::consts::FRAC_PI_2).at_xyz(0.0, -k.cap_offset, 0.0), DarkPlate))
        .glow(glow(Blink, Vec3::new(0.0, k.beacon_height, 0.0), Vec3::new(1.0, 0.8, 0.3), k.beacon_size))
        .rounded(k.rounding)
}

/// A launchable droid breacher craft: armored hull, pointed hull-cutter nose,
/// stabilizer fins and thruster bell (oriented along -Z).
pub fn boarding_pod() -> Model {
    let t = crate::tweak::tweaks();
    let k = &t.structures.boarding_pod;
    Model::new()
        .with(part(Shape::cylinder(8, k.radius, k.length).rot_x(std::f32::consts::FRAC_PI_2), DarkPlate))
        .with(part(Shape::cone(8, k.nose_radius, k.nose_length).rot_x(-std::f32::consts::FRAC_PI_2).at_xyz(0.0, 0.0, k.nose_z), Hazard))
        .with(part(Shape::cylinder(8, k.thruster_radius, k.thruster_length).rot_x(std::f32::consts::FRAC_PI_2).at_xyz(0.0, 0.0, k.thruster_z), Gunmetal))
        .with(part(Shape::cuboid(k.fin_span, k.fin_thickness, k.fin_chord).at_xyz(0.0, 0.0, k.fin_z), Gunmetal))
        .with(part(Shape::cuboid(k.fin_thickness, k.fin_height, k.fin_chord).at_xyz(0.0, 0.0, k.fin_z), Gunmetal))
        .glow(glow(Engine, Vec3::new(0.0, 0.0, k.glow_z), Vec3::new(0.45, 0.95, 0.65), k.glow_size))
        .rounded(k.rounding)
}
