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
    /// The turning habitat ring.
    pub struct HabitatTweaks {
        /// Sections around the ring.
        sections: usize = 24,
        /// Ring's radial depth, m.
        depth: f32 = 14.0,
        /// Ring's thickness, m.
        thickness: f32 = 11.0,
        /// Every this many sections carries a light strip instead of windows.
        strip_every: usize = 6,
        /// Window rows on a section.
        window_rows: u32 = 4,
        /// Windows' band start across the section, 0-1.
        window_lo: f32 = 0.15,
        /// Windows' band end across the section, 0-1.
        window_hi: f32 = 0.85,
        /// Light strip's band start, 0-1.
        strip_lo: f32 = 0.4,
        /// Light strip's band end, 0-1.
        strip_hi: f32 = 0.6,
        /// A structural frame girdles the ring every this many sections.
        frame_every: usize = 3,
        /// Frame's inner edge, in from the ring's outer edge, m.
        frame_inner: f32 = 15.0,
        /// Frame's reach past the ring's outer edge, m.
        frame_outer: f32 = 1.2,
        /// Frame's thickness, m.
        frame_thickness: f32 = 13.0,
        /// Frame's half-width, radians of the ring.
        frame_width: f32 = 0.012,
        /// Spokes to the hub.
        spokes: usize = 4,
        /// Angle of the first spoke, radians.
        spoke_phase: f32 = 0.3,
        /// How far short of the ring's outer edge the spokes stop, m.
        spoke_inset: f32 = 12.0,
        /// Spoke radius, m.
        spoke_radius: f32 = 2.4,
        /// Ring radius as a share of the superstructure's radius.
        size: f32 = 0.75,
        /// Smallest ring radius, m.
        size_min: f32 = 60.0,
        /// Largest ring radius, m.
        size_max: f32 = 120.0,
        /// A ring grows when the owner's ring gene is above this, 0-1.
        ring_gene: f32 = 0.35,
        /// ...or its symmetry gene is below this, 0-1.
        symmetry_gene: f32 = 0.5,
    }
}

crate::tweaks! {
    /// Pirate dens: a hollowed rock with scrap welded on.
    pub struct DenTweaks {
        /// Rock radius, m.
        rock_radius: f32 = 28.0,
        /// Rock's lumpiness, m.
        rock_jitter: f32 = 5.0,
        /// Scrap boxes welded on.
        junk: usize = 14,
        /// Narrowest scrap box, m.
        junk_width_min: f32 = 12.0,
        /// Widest scrap box, m.
        junk_width_max: f32 = 34.0,
        /// Lowest scrap box, m.
        junk_height_min: f32 = 10.0,
        /// Tallest scrap box, m.
        junk_height_max: f32 = 22.0,
        /// Shortest scrap box, m.
        junk_length_min: f32 = 12.0,
        /// Longest scrap box, m.
        junk_length_max: f32 = 40.0,
        /// Nearest a scrap box sits to the centre, m.
        junk_near: f32 = 8.0,
        /// Farthest a scrap box sits from the centre, m.
        junk_far: f32 = 24.0,
        /// Largest scrap box yaw, radians.
        junk_yaw: f32 = 3.0,
        /// Largest scrap box tilt either way, radians.
        junk_tilt: f32 = 0.4,
        /// Scrap windows' band start, 0-1.
        window_lo: f32 = 0.25,
        /// Scrap windows' band end, 0-1.
        window_hi: f32 = 0.75,
        /// Scrap window rows.
        window_rows: u32 = 3,
        /// Scrap window pitch.
        window_pitch: f32 = 1.4,
        /// Greeble size on the scrap, m.
        greeble_size: f32 = 1.5,
        /// Greebles per 100 m² of scrap.
        greeble_density: f32 = 3.0,
        /// Spikes.
        spikes: usize = 8,
        /// Spike base radius, m.
        spike_radius: f32 = 3.5,
        /// Shortest spike, m.
        spike_min: f32 = 22.0,
        /// Longest spike, m.
        spike_max: f32 = 42.0,
        /// Spikes' distance from the centre, m.
        spike_distance: f32 = 24.0,
        /// Dock width, m.
        dock_width: f32 = 10.0,
        /// Dock height, m.
        dock_height: f32 = 6.0,
        /// Dock length, m.
        dock_length: f32 = 42.0,
        /// Dock centre ahead of the rock's, m.
        dock_ahead: f32 = 22.0,
        /// Lit cabin width, m.
        cabin_width: f32 = 12.0,
        /// Lit cabin height and depth, m.
        cabin_height: f32 = 5.0,
        /// Lit cabin ahead of the rock's centre, m.
        cabin_ahead: f32 = 44.0,
        /// Red blinkers around the den.
        blinkers: usize = 6,
        /// Red blinkers' distance from the centre, m.
        blinker_radius: f32 = 56.0,
    }
}

crate::tweaks! {
    /// Trade hubs: solar arrays on booms.
    pub struct HubTweaks {
        /// Solar booms.
        arms: usize = 3,
        /// Angle of the first boom, radians.
        phase: f32 = 0.5,
        /// Boom length, m.
        reach: f32 = 150.0,
        /// Boom radius, m.
        beam_radius: f32 = 2.0,
        /// Solar panel length, m.
        panel_length: f32 = 70.0,
        /// Solar panel thickness, m.
        panel_thickness: f32 = 0.8,
        /// Solar panel width, m.
        panel_width: f32 = 24.0,
        /// Solar panel distance out, m.
        panel_distance: f32 = 112.0,
    }
}

crate::tweaks! {
    /// Refineries: spherical tanks with smoke stacks.
    pub struct RefineryTweaks {
        /// Tanks.
        tanks: usize = 4,
        /// Tanks' distance out, m.
        ring: f32 = 105.0,
        /// Angle of the first tank, radians.
        phase: f32 = 0.4,
        /// Tank radius, m.
        tank_radius: f32 = 17.0,
        /// Paint band start up the tank, 0-1.
        band_lo: f32 = 0.46,
        /// Paint band end up the tank, 0-1.
        band_hi: f32 = 0.54,
        /// Pipe's stop short of the tank's centre, m.
        pipe_inset: f32 = 14.0,
        /// Pipe radius, m.
        pipe_radius: f32 = 2.2,
        /// Stack radius, m.
        stack_radius: f32 = 3.0,
        /// Stack length, m.
        stack_length: f32 = 26.0,
        /// Stack centre above the tank's, m.
        stack_height: f32 = 26.0,
        /// Flare radius, m.
        flare_radius: f32 = 3.4,
        /// Flare thickness, m.
        flare_thickness: f32 = 1.5,
        /// Flare height above the tank's centre, m.
        flare_height: f32 = 39.0,
    }
}

crate::tweaks! {
    /// Shipyards: a row of gantry arches over a hull being built.
    pub struct ShipyardTweaks {
        /// Gantry arches.
        arches: usize = 5,
        /// First arch's distance aft, m.
        start: f32 = 100.0,
        /// Spacing between arches, m.
        spacing: f32 = 18.0,
        /// Top beams' height above the works level, m.
        top: f32 = 55.0,
        /// Bottom beams' depth below the works level, m.
        bottom: f32 = 12.0,
        /// Pillars' distance either side, m.
        half_span: f32 = 36.0,
        /// Pillar width, m.
        pillar_width: f32 = 4.0,
        /// Pillar height, m.
        pillar_height: f32 = 70.0,
        /// Pillar centre above the works level, m.
        pillar_rise: f32 = 20.0,
        /// Hazard stripe band at the pillar's foot, 0-1.
        hazard: f32 = 0.12,
        /// Cross-beam span, m.
        beam_span: f32 = 76.0,
        /// Top cross-beam thickness, m.
        top_beam: f32 = 3.0,
        /// Bottom cross-beam thickness, m.
        bottom_beam: f32 = 2.5,
        /// Top beam light strip's band start, 0-1.
        strip_lo: f32 = 0.4,
        /// Top beam light strip's band end, 0-1.
        strip_hi: f32 = 0.6,
        /// Top beam light strip pitch.
        strip_pitch: f32 = 4.0,
        /// Dorsal spine radius, m.
        spine_radius: f32 = 3.4,
        /// Top rail radius, m.
        top_rail: f32 = 2.0,
        /// Bottom rail radius, m.
        bottom_rail: f32 = 1.8,
        /// Cradle strut radius, m.
        cradle_radius: f32 = 2.2,
        /// Cradle (and hull) height above the works level, m.
        cradle_rise: f32 = 18.0,
        /// Front cradle strut, aft of the first arch, m.
        cradle_fore: f32 = 18.0,
        /// Back cradle strut, aft of the first arch, m.
        cradle_aft: f32 = 54.0,
        /// Hull under construction: width, m.
        hull_width: f32 = 22.0,
        /// Hull under construction: height, m.
        hull_height: f32 = 14.0,
        /// Hull under construction: length, m.
        hull_length: f32 = 60.0,
        /// Hull under construction: edge chamfer, m.
        hull_bevel: f32 = 3.0,
        /// Hull under construction: nose taper, 0-1.
        hull_taper: f32 = 0.5,
        /// Hull under construction: centre aft of the first arch, m.
        hull_aft: f32 = 36.0,
    }
}

crate::tweaks! {
    /// Farms: glass domes on collars.
    pub struct FarmTweaks {
        /// Domes.
        domes: usize = 6,
        /// Domes' distance out, m.
        ring: f32 = 120.0,
        /// Domes' height above the works level, m.
        rise: f32 = 10.0,
        /// Angle of the first dome, radians.
        phase: f32 = 0.0,
        /// Dome radius, m.
        dome_radius: f32 = 18.0,
        /// Dome height as a share of its radius.
        dome_squash: f32 = 0.6,
        /// Collar radius, m.
        collar_radius: f32 = 19.0,
        /// Collar thickness, m.
        collar_thickness: f32 = 4.0,
        /// Collar's drop below the dome's centre, m.
        collar_drop: f32 = 2.0,
        /// Boom's start above the works level, m.
        beam_rise: f32 = 8.0,
        /// Boom's stop short of the dome's centre, m.
        beam_inset: f32 = 16.0,
        /// Boom radius, m.
        beam_radius: f32 = 2.0,
    }
}

crate::tweaks! {
    /// Foundries: furnace blocks with glowing mouths.
    pub struct FoundryTweaks {
        /// Furnaces.
        furnaces: usize = 3,
        /// Furnaces' distance out, m.
        ring: f32 = 100.0,
        /// Angle of the first furnace, radians.
        phase: f32 = 0.9,
        /// Furnace width and depth, m.
        size: f32 = 32.0,
        /// Furnace height, m.
        height: f32 = 30.0,
        /// Furnace edge chamfer, m.
        bevel: f32 = 4.0,
        /// Glowing mouth width, m.
        mouth_width: f32 = 14.0,
        /// Glowing mouth height, m.
        mouth_height: f32 = 4.0,
        /// Glowing mouth length, m.
        mouth_length: f32 = 33.0,
        /// Glowing mouth height above the furnace's centre, m.
        mouth_rise: f32 = 10.0,
        /// Boom's stop short of the furnace's centre, m.
        beam_inset: f32 = 14.0,
        /// Boom radius, m.
        beam_radius: f32 = 3.0,
    }
}

crate::tweaks! {
    /// Outposts: a few lit modules on booms.
    pub struct OutpostTweaks {
        /// Modules.
        modules: usize = 3,
        /// Modules' distance out, m.
        ring: f32 = 46.0,
        /// Boom radius, m.
        beam_radius: f32 = 2.0,
        /// Module width and depth, m.
        width: f32 = 16.0,
        /// Module height, m.
        height: f32 = 14.0,
        /// Module edge chamfer, m.
        bevel: f32 = 2.0,
        /// Windows' band start, 0-1.
        window_lo: f32 = 0.2,
        /// Windows' band end, 0-1.
        window_hi: f32 = 0.8,
        /// Window rows.
        window_rows: u32 = 3,
        /// Window pitch.
        window_pitch: f32 = 1.3,
    }
}

crate::tweaks! {
    /// The docking arm along +Z.
    pub struct DockTweaks {
        /// Arm length per unit of station scale, m.
        reach: f32 = 80.0,
        /// Arm length on top of that, m.
        base: f32 = 45.0,
        /// Arm width and height, m.
        width: f32 = 8.0,
        /// Arm's drop below the centre, m.
        drop: f32 = 6.0,
        /// Approach strip's band start, 0-1.
        strip_lo: f32 = 0.15,
        /// Approach strip's band end, 0-1.
        strip_hi: f32 = 0.3,
        /// Approach strip pitch.
        strip_pitch: f32 = 3.0,
        /// Collar width, m.
        collar_width: f32 = 16.0,
        /// Collar height, m.
        collar_height: f32 = 14.0,
        /// Collar depth, m.
        collar_depth: f32 = 10.0,
        /// Collar position past the scaled reach, m.
        collar_at: f32 = 48.0,
        /// Hazard stripes' band start along the collar, 0-1.
        hazard_lo: f32 = 0.55,
        /// Approach light position past the scaled reach, m.
        light_at: f32 = 55.0,
        /// Approach light glow size, m.
        light_size: f32 = 8.0,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        habitat: HabitatTweaks,
        den: DenTweaks,
        hub: HubTweaks,
        refinery: RefineryTweaks,
        shipyard: ShipyardTweaks,
        farm: FarmTweaks,
        foundry: FoundryTweaks,
        outpost: OutpostTweaks,
        dock: DockTweaks,
        /// Outposts' size relative to other stations.
        outpost_scale: f32 = 0.62,
        /// Superstructure size, m.
        superstructure: f32 = 170.0,
        /// Central spine radius, m (scaled with the station).
        spine_radius: f32 = 8.0,
        /// Central spine height, m (scaled).
        spine_height: f32 = 84.0,
        /// Central spine's drop below the centre, m (scaled).
        spine_drop: f32 = 24.0,
        /// Works' level below the centre, m (scaled).
        works_drop: f32 = 55.0,
        /// Amber blinkers around the station.
        blinkers: usize = 6,
        /// Amber blinkers' distance out, m (scaled).
        blinker_radius: f32 = 100.0,
        /// Amber blinkers' drop below the centre, m (scaled).
        blinker_drop: f32 = 50.0,
        /// Angle of the first blinker, radians.
        blinker_phase: f32 = 0.3,
        /// Blinker glow size, m.
        blinker_size: f32 = 4.0,
        /// Window pitch on hull windows.
        window_pitch: f32 = 1.1,
        /// Window glow strength.
        window_glow: f32 = 1.3,
        /// Light strip pitch.
        strip_pitch: f32 = 5.0,
        /// Texture scale on station materials.
        uv_scale: f32 = 0.4,
        /// Edge rounding radius, m.
        rounding: f32 = 2.5,
    }
}

const AMBER: Vec3 = Vec3::new(1.0, 0.75, 0.35);
const RED: Vec3 = Vec3::new(1.0, 0.25, 0.2);
const CYAN: Vec3 = Vec3::new(0.4, 0.9, 1.0);

/// What a core builder may consult.
struct Site<'a> {
    paint: Mat,
    second: Mat,
    metal: Mat,
    lamp: Mat,
    kind: StationKind,
    /// The numbers it's built with.
    t: &'a Tweaks,
}

impl Site<'_> {
    fn windows(&self, rows: u32, lo: f32, hi: f32, seed: f32) -> Layer {
        Layer::windows(Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(lo, hi).rows(rows).pitch(self.t.window_pitch).glow(self.t.window_glow).seed(seed)
    }
    fn strip(&self, lo: f32, hi: f32) -> Layer {
        Layer::strip(self.lamp, Vec3::Y).around(Vec3::ZERO).facing(Facing::Side).band(lo, hi).pitch(self.t.strip_pitch)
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

fn blinkers(s: &Site, m: Model, n: usize, r: f32, y: f32, color: Vec3) -> Model {
    around(n, r, y, s.t.blinker_phase).fold(m, |m, (_, p)| m.glow(glow(Blink, p, color, s.t.blinker_size)))
}

// ---- the superstructure ---------------------------------------------------------------

// DECISION habitat-rings [inferred]: Stations get a turning habitat ring, sized to the superstructure and lined with windows and light strips, when the owner's genome has a ring gene above 0.35 or low symmetry. (Tweaks: stations.habitat.)
/// A habitat ring that turns (bone 1), sized to the superstructure: one
/// continuous crisp-edged hull, its sections butted end to end, girdled by
/// structural frames every few sections.
fn habitat(s: &Site, r: f32, y: f32) -> Vec<Part> {
    let h = &s.t.habitat;
    let n = h.sections;
    let every = h.frame_every.max(1);
    let mut v: Vec<Part> = (0..n)
        .map(|i| {
            let (a0, a1) = (i as f32 / n as f32 * TAU, (i as f32 + 1.0) / n as f32 * TAU);
            // Alternate sections stand a few cm proud: neighbours' hulls overlap
            // a sliver at the inner rim and mustn't share its plane.
            let k = (i % 2) as f32 * 0.06;
            let p = part(Shape::ring_segment(r - h.depth - k, r + k, h.thickness + k * 2.0, a0, a1).rot_x(FRAC_PI_2).at_xyz(0.0, y, 0.0), s.paint).sharp();
            if i % h.strip_every.max(1) == 0 { p.layer(s.strip(h.strip_lo, h.strip_hi)) } else { p.layer(s.windows(h.window_rows, h.window_lo, h.window_hi, 10.0 + i as f32)) }
        })
        .collect();
    v.extend((0..n / every).map(|i| {
        let a = (i * every) as f32 / n as f32 * TAU;
        part(Shape::ring_segment(r - h.frame_inner, r + h.frame_outer, h.frame_thickness, a - h.frame_width, a + h.frame_width).rot_x(FRAC_PI_2).at_xyz(0.0, y, 0.0), s.second).sharp()
    }));
    v.extend(around(h.spokes, 0.0, 0.0, h.spoke_phase).map(|(a, _)| {
        let d = vec3(a.cos(), 0.0, a.sin());
        part(beam(Vec3::Y * y, d * (r - h.spoke_inset) + Vec3::Y * y, h.spoke_radius), s.second)
    }));
    v.into_iter().map(|p| p.on(1)).collect()
}

// DECISION pirate-dens [deliberate]: Pirate dens aren't grown like other stations: they're a hollowed rock with scrap boxes and spikes welded on, ringed by red blinkers.
//   why: raiders squat; they don't build.
/// Pirates: a hollowed rock with scrap welded on.
fn den(s: &Site, g: &mut Gen) -> Model {
    let k = &s.t.den;
    let junk: Vec<Part> = (0..k.junk)
        .map(|i| {
            let sz = vec3(g.range(k.junk_width_min, k.junk_width_max), g.range(k.junk_height_min, k.junk_height_max), g.range(k.junk_length_min, k.junk_length_max));
            let p = g.unit_vec3() * g.range(k.junk_near, k.junk_far);
            let mat = [s.second, DarkPlate, s.paint, s.second, s.paint, Hull][i % 6];
            let pt = part(Shape::cuboid(sz.x, sz.y, sz.z).rot_y(g.range(0.0, k.junk_yaw)).rot_x(g.range(-k.junk_tilt, k.junk_tilt)).at(p), mat);
            if i % 3 == 0 { pt.layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(k.window_lo, k.window_hi).rows(k.window_rows).pitch(k.window_pitch).seed(i as f32)) } else { pt }
        })
        .collect();
    let spikes: Vec<Part> = (0..k.spikes).map(|_| {
        let d = g.unit_vec3();
        part(Shape::cone(4, k.spike_radius, g.range(k.spike_min, k.spike_max)).rotate(glam::Quat::from_rotation_arc(Vec3::NEG_Z, d)).at(d * k.spike_distance), s.metal).sharp()
    }).collect();
    let m = Model::new()
        .bone(0, Vec3::ZERO)
        .with(part(Shape::sphere(50, k.rock_radius).jitter(g, k.rock_jitter), Rock))
        .with_all(super::greeble::greeble_all(junk, super::greeble::Greebles::new(k.greeble_size, k.greeble_density, 17)))
        .with_all(spikes)
        .with(part(Shape::cuboid(k.dock_width, k.dock_height, k.dock_length).at_xyz(0.0, 0.0, k.dock_ahead), s.second))
        .with(part(Shape::cuboid(k.cabin_width, k.cabin_height, k.cabin_height).at_xyz(0.0, 0.0, k.cabin_ahead), Windows));
    blinkers(s, m, k.blinkers, k.blinker_radius, 0.0, RED)
}

// ---- works: what the station's trade adds -------------------------------------------------

// DECISION station-works [deliberate]: Under the superstructure, each station kind adds the works its trade needs: solar arrays for hubs, tanks for refineries, gantries for shipyards, glass domes for farms, glowing furnaces for foundries, lit modules for outposts.
//   why: you can tell what a station does from its silhouette.
fn works(s: &Site, g: &mut Gen, scale: f32) -> Vec<Part> {
    let low = -s.t.works_drop * scale;
    match s.kind {
        StationKind::Hub => {
            let k = &s.t.hub;
            around(k.arms, 0.0, 0.0, k.phase)
                .flat_map(|(a, _)| {
                    let d = vec3(a.cos(), 0.0, a.sin());
                    [part(beam(Vec3::Y * low, d * k.reach + Vec3::Y * low, k.beam_radius), s.second), part(Shape::cuboid(k.panel_length, k.panel_thickness, k.panel_width).rot_y(-a).at(d * k.panel_distance + Vec3::Y * low), Solar)]
                })
                .collect()
        }
        StationKind::Refinery => {
            let k = &s.t.refinery;
            around(k.tanks, k.ring, low, k.phase)
                .flat_map(|(a, p)| {
                    let d = vec3(a.cos(), 0.0, a.sin());
                    [
                        part(Shape::sphere(40, k.tank_radius).at(p), s.second).smooth().layer(Layer::paint(Vec3::Y).band(k.band_lo, k.band_hi)),
                        part(beam(Vec3::Y * low, p - d * k.pipe_inset, k.pipe_radius), s.metal),
                        part(Shape::cylinder(8, k.stack_radius, k.stack_length).rot_x(FRAC_PI_2).at(p + Vec3::Y * k.stack_height), Rust),
                        part(Shape::cylinder(8, k.flare_radius, k.flare_thickness).rot_x(FRAC_PI_2).at(p + Vec3::Y * k.flare_height), EngineHot),
                    ]
                })
                .collect()
        }
        StationKind::Shipyard => {
            let k = &s.t.shipyard;
            let z0 = -k.start;
            let z_end = z0 - (k.arches - 1) as f32 * k.spacing;
            let y_top = low + k.top;
            let y_bot = low - k.bottom;
            let x = k.half_span;
            (0..k.arches)
                .flat_map(|i| {
                    let z = z0 - i as f32 * k.spacing;
                    let pillar = |x: f32| part(Shape::cuboid(k.pillar_width, k.pillar_height, k.pillar_width).at_xyz(x, low + k.pillar_rise, z), Hull).layer(Layer::overlay(Hazard, Vec3::Y).band(0.0, k.hazard).facing(Facing::Any));
                    [
                        pillar(-x),
                        pillar(x),
                        part(Shape::cuboid(k.beam_span, k.top_beam, k.top_beam).at_xyz(0.0, y_top, z), s.second).layer(Layer::strip(s.lamp, Vec3::Y).facing(Facing::Side).band(k.strip_lo, k.strip_hi).pitch(k.strip_pitch)),
                        part(Shape::cuboid(k.beam_span, k.bottom_beam, k.bottom_beam).at_xyz(0.0, y_bot, z), s.second),
                    ]
                })
                .chain([
                    // Main dorsal spine anchoring the entire gantry solidly to the station core.
                    part(beam(vec3(0.0, y_top, 0.0), vec3(0.0, y_top, z_end), k.spine_radius), s.second),
                    // Longitudinal top and bottom rails tying all the gantry arches together.
                    part(beam(vec3(-x, y_top, z0), vec3(-x, y_top, z_end), k.top_rail), s.second),
                    part(beam(vec3(x, y_top, z0), vec3(x, y_top, z_end), k.top_rail), s.second),
                    part(beam(vec3(-x, y_bot, z0), vec3(-x, y_bot, z_end), k.bottom_rail), s.second),
                    part(beam(vec3(x, y_bot, z0), vec3(x, y_bot, z_end), k.bottom_rail), s.second),
                    // Cradle struts holding the hull under construction.
                    part(beam(vec3(0.0, y_bot, z0 - k.cradle_fore), vec3(0.0, low + k.cradle_rise, z0 - k.cradle_fore), k.cradle_radius), s.metal),
                    part(beam(vec3(0.0, y_bot, z0 - k.cradle_aft), vec3(0.0, low + k.cradle_rise, z0 - k.cradle_aft), k.cradle_radius), s.metal),
                    part(Shape::chamfered(k.hull_width, k.hull_height, k.hull_length, k.hull_bevel).taper(k.hull_taper).at_xyz(0.0, low + k.cradle_rise, z0 - k.hull_aft), Plate),
                ])
                .collect()
        }
        StationKind::Farm => {
            let k = &s.t.farm;
            around(k.domes, k.ring, low + k.rise, k.phase)
                .flat_map(|(a, p)| {
                    let d = vec3(a.cos(), 0.0, a.sin());
                    [
                        part(Shape::sphere(40, k.dome_radius).scale(vec3(1.0, k.dome_squash, 1.0)).at(p), Glass).smooth(),
                        part(Shape::cylinder(16, k.collar_radius, k.collar_thickness).rot_x(FRAC_PI_2).at(p - Vec3::Y * k.collar_drop), s.second),
                        part(beam(Vec3::Y * (low + k.beam_rise), p - d * k.beam_inset, k.beam_radius), s.second),
                    ]
                })
                .collect()
        }
        StationKind::Foundry => {
            let k = &s.t.foundry;
            around(k.furnaces, k.ring, low, k.phase)
                .flat_map(|(a, p)| {
                    let d = vec3(a.cos(), 0.0, a.sin());
                    [
                        part(Shape::chamfered(k.size, k.height, k.size, k.bevel).rot_y(-a).at(p), s.second),
                        part(Shape::cuboid(k.mouth_width, k.mouth_height, k.mouth_length).rot_y(-a).at(p + Vec3::Y * k.mouth_rise), EngineHot),
                        part(beam(Vec3::Y * low, p - d * k.beam_inset, k.beam_radius), s.second),
                    ]
                })
                .collect()
        }
        StationKind::Outpost => {
            let k = &s.t.outpost;
            around(k.modules, k.ring, low, g.range(0.0, 1.0))
                .flat_map(|(a, p)| {
                    [
                        part(beam(Vec3::Y * low, p, k.beam_radius), s.second),
                        part(Shape::chamfered(k.width, k.height, k.width, k.bevel).rot_y(-a).at(p), s.paint).layer(Layer::windows(Vec3::Y).facing(Facing::Side).band(k.window_lo, k.window_hi).rows(k.window_rows).pitch(k.window_pitch).seed(a)),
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
    let k = &s.t.dock;
    let tip = k.reach * scale + k.base;
    Model::new()
        .with(part(Shape::cuboid(k.width, k.width, tip).at_xyz(0.0, -k.drop, tip * 0.5), Hull).layer(Layer::strip(s.lamp, Vec3::Y).facing(Facing::Side).band(k.strip_lo, k.strip_hi).pitch(k.strip_pitch)))
        .with(part(Shape::cuboid(k.collar_width, k.collar_height, k.collar_depth).at_xyz(0.0, -k.drop, k.reach * scale + k.collar_at), s.second).layer(Layer::overlay(Hazard, Vec3::Z).band(k.hazard_lo, 1.0).facing(Facing::Any)))
        .glow(glow(Steady, vec3(0.0, -k.drop, k.reach * scale + k.light_at), CYAN, k.light_size))
}

trait PipeGlows {
    fn pipe_glows(self, g: Vec<crate::gfx::model::Glow>) -> Self;
}
impl PipeGlows for Model {
    fn pipe_glows(self, g: Vec<crate::gfx::model::Glow>) -> Model {
        g.into_iter().fold(self, Model::glow)
    }
}

/// The station model for a kind and owner: a superstructure grown from the
/// owner's genome (the same rule as its ships, upright and radial), a turning
/// habitat ring if its genes run that way, the works its trade needs, and a
/// docking arm.
pub fn station(kind: StationKind, f: FactionId) -> Model {
    let tw = crate::tweak::tweaks();
    let t = &tw.stations;
    let fac = f.get();
    let (paint, second, _trim, metal) = structure_palette(&fac);
    let s = Site { paint, second, metal, lamp: super::structures::lamp(f), kind, t };
    let mut g = Gen::seeded(fac.seed ^ 0x57a7);
    let k = if s.small() { t.outpost_scale } else { 1.0 };
    let core = if kind == StationKind::Den {
        den(&s, &mut g)
    } else {
        let m = super::shipgen::superstructure(&fac, fac.seed ^ kind as u64, t.superstructure * k);
        let r = m.radius();
        let h = &t.habitat;
        let ring = fac.language.genome.get(crate::sim::design::RING) > h.ring_gene || fac.language.genome.get(crate::sim::design::SYM) < h.symmetry_gene;
        let hab = if ring { habitat(&s, (r * h.size).clamp(h.size_min, h.size_max) * k.sqrt(), 0.0) } else { vec![] };
        // Central vertical spine tying the superstructure, habitat ring, docking arm and lower works into one contiguous structure.
        let spine_h = t.spine_height * k;
        let spine = part(Shape::cylinder(12, t.spine_radius * k, spine_h).rot_x(FRAC_PI_2).at_xyz(0.0, -t.spine_drop * k, 0.0), s.second);
        Model { parts: m.parts.into_iter().chain(std::iter::once(spine)).chain(hab).collect(), ..Model::new().bone(0, Vec3::ZERO) }.pipe_glows(m.glows)
    };
    let d = if kind == StationKind::Den { Model::new() } else { dock(&s, k) };
    let m = Model { parts: core.parts.into_iter().chain(works(&s, &mut g, k)).chain(d.parts).collect(), glows: core.glows.into_iter().chain(d.glows).collect(), ..core };
    blinkers(&s, m, t.blinkers, t.blinker_radius * k, -t.blinker_drop * k, AMBER).liveried(fac.paint, fac.trim)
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
