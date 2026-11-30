//! Procedural ships, in the spirit of Limit Theory: one small growth rule,
//! no ship types.
//!
//! A design carries a **genome** of eighteen numbers in [0,1]
//! (`sim::design::Genome`): proportions, taper, how faceted and how square
//! its cross-sections are, how many things grow off a body and how big, how
//! far they stand off, whether they are pods or blades, how they sweep, the
//! symmetry, the detail. Every hull grows from those numbers by one rule:
//!
//! 1. **Body.** Loft a body along its axis through six sections whose widths
//!    follow the nose, bulge and tail genes; each section is a superellipse
//!    with the genome's facet count and squareness, narrower at the crown
//!    and keel, knife-edged at the prow and boxier aft unless the hull is
//!    round. Long spines arch, the sections tilted square to the curve. Big
//!    bodies are a dark chassis under a few long armour shells that shingle
//!    or part over trenches; the detail gene opens a truss bay.
//! 2. **Grow.** Pick sites on the body's surface (rays cast against the hull
//!    just built, so nothing floats). At each, attach a child — a smaller
//!    *pod* running alongside, or a *blade* reaching out and sweeping back —
//!    on struts if the spread gene says so, mirrored (or repeated radially)
//!    by the symmetry gene.
//! 3. **Recurse** on each child, smaller each level, while depth and budget
//!    last.
//! 4. **Dress** by function, not by type: aft-facing bodies get engines,
//!    the top of the core gets a cockpit or a bridge, weapons go on the
//!    dorsal and ventral lines, big bodies get windows, seams and two
//!    scales of surface detail.
//!
//! Needles, wedges, saucers, catamarans, trussed haulers and radial blooms
//! all fall out of the numbers. A faction's designs are small mutations of
//! one genome, so its fleet looks related; different factions look unlike.
//! The guidance toward good-looking results lives in the rule's constraints:
//! a clear size hierarchy (each level markedly smaller), strict symmetry,
//! children parallel or perpendicular to their parents, a 60/30/10 palette
//! (faction paint on bodies, one structural material on struts and
//! machinery, trim spent on nose bands, stripes and blade tips), and layered
//! detail that only resolves up close. Stations grow by the same rule,
//! upright and radial.

// DECISION genome-not-types [deliberate]: There are no ship types or hand-made hulls. Every hull grows from an 18-number genome by one rule (body, grow, recurse, dress), and stations grow by the same rule.
//   why: endless variety from one system; needles, saucers, catamarans and blooms all fall out of the numbers.
//   alt: hand-authored hull classes with procedural variation on top.
// DECISION beauty-by-constraint [deliberate]: Good looks come from the rule's constraints rather than from filtering results: a clear size hierarchy, strict symmetry, children parallel or perpendicular to their parents, a 60/30/10 palette, and detail that only resolves up close.
//   alt: generate freely and reject or score ugly hulls.
use super::greeble::{greeble_all, Greebles, Kit};
use crate::fp::{lerp, smoothstep};
use crate::geom::{convex_hull, Shape};
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, Facing, Glow, GlowKind::*, Layer, LayerKind, Model, Part, WindowStyle, WindowTint, Wrap};
use crate::rng::{Gen, Rng};
use crate::sim::design::*;
use crate::sim::faction::{Ethos, Faction};
use glam::{vec2, vec3, Quat, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

crate::tweaks! {
    /// How a faction's genome picks its materials.
    pub struct PaletteTweaks {
        /// Weight of the asymmetry gene in picking the structural material (0-1).
        structure_asym: f32 = 0.45,
        /// Weight of the squareness gene in picking the structural material (0-1).
        structure_square: f32 = 0.35,
        /// Weight of angularity (1 - roundness) in picking the structural material (0-1).
        structure_angular: f32 = 0.2,
        /// Weight of the faction's taste for metal in picking its metal (0-1).
        metal_taste: f32 = 0.5,
        /// Weight of smoothness (1 - facets gene) in picking the metal (0-1).
        metal_smooth: f32 = 0.5,
        /// Bare-metal hulls are brushed above this roundness gene, titanium below.
        brushed_above: f32 = 0.5,
    }
}

crate::tweaks! {
    /// How far a station's genome leans toward station habits.
    pub struct LeanTweaks {
        /// Symmetry gene the lean pulls toward (0-1).
        sym: f32 = 0.9,
        /// Branch gene the lean pulls toward (0-1).
        branch: f32 = 0.75,
        /// Depth gene the lean pulls toward (0-1).
        depth: f32 = 0.65,
        /// How far the faction's genome is pulled toward those (0 none, 1 all the way).
        amount: f32 = 0.3,
    }
}

crate::tweaks! {
    /// The core body's proportions.
    pub struct CoreTweaks {
        /// Length over width at the lowest elongation gene.
        elong_min: f32 = 1.4,
        /// Length over width at the highest elongation gene.
        elong_max: f32 = 5.2,
        /// Curve exponent applied to the elongation gene.
        elong_power: f32 = 1.2,
        /// Stations' elongation multiplier (squatter than ships).
        station_squat: f32 = 0.6,
        /// Height over width at the lowest flatness gene.
        flat_min: f32 = 0.28,
        /// Height over width at the highest flatness gene.
        flat_max: f32 = 1.45,
        /// Curve exponent applied to the flatness gene.
        flat_power: f32 = 1.5,
    }
}

crate::tweaks! {
    /// Cross-sections: superellipses from diamond through ellipse to box.
    pub struct SectionTweaks {
        /// Second lofted section of a station body (0 bow/top, 1 stern/bottom).
        loft_1: f32 = 0.08,
        /// Third lofted section.
        loft_2: f32 = 0.24,
        /// Fourth lofted section.
        loft_3: f32 = 0.44,
        /// Fifth lofted section.
        loft_4: f32 = 0.64,
        /// Sixth lofted section.
        loft_5: f32 = 0.84,
        /// Fewest points round a section.
        facets_min: usize = 4,
        /// Extra pairs of points at the highest facets gene.
        facet_steps: f32 = 6.0,
        /// Superellipse exponent at the lowest squareness gene (2 = ellipse, below = diamond).
        square_min: f32 = 1.1,
        /// Superellipse exponent at the highest squareness gene (above 2 = box).
        square_max: f32 = 7.0,
        /// Curve exponent applied to the squareness gene.
        square_power: f32 = 1.4,
        /// How much an angular (unround) hull's section changes along it (0-1).
        variation: f32 = 0.85,
        /// Where along the body (0 bow, 1 stern) the knife-edged prow has faded out.
        bow_end: f32 = 0.5,
        /// Where along the body the boxier stern starts.
        stern_start: f32 = 0.5,
        /// How much the prow sharpens toward a diamond (fraction of the exponent).
        prow_knife: f32 = 0.55,
        /// Superellipse exponent the stern squares off toward.
        stern_box: f32 = 5.0,
        /// How far the stern squares off toward that (0-1).
        stern_blend: f32 = 0.5,
        /// Smallest superellipse exponent (keeps sections convex).
        min_exponent: f32 = 1.05,
        /// Crown width (top, fraction of the waist) at the lowest squareness gene.
        crown_min: f32 = 0.55,
        /// Crown width at the highest squareness gene.
        crown_max: f32 = 0.95,
        /// Extra narrowing of the crown at the prow (fraction).
        crown_prow: f32 = 0.25,
        /// Keel width (bottom, fraction of the waist) at the lowest flatness gene.
        keel_min: f32 = 0.45,
        /// Keel width at the highest flatness gene.
        keel_max: f32 = 1.0,
        /// Extra narrowing of the keel at the prow (fraction).
        keel_prow: f32 = 0.35,
        /// Shoulder chine bulge on angular hulls (fraction of width).
        chine: f32 = 0.14,
        /// How much squareness softens the chine (0-1).
        chine_square: f32 = 0.4,
        /// Height of the chine (fraction of the half-height above or below the waist).
        shoulder_at: f32 = 0.35,
        /// How sharply the chine falls off away from that height.
        shoulder_sharpness: f32 = 2.5,
    }
}

crate::tweaks! {
    /// Width and height along a body, nose to tail.
    pub struct TaperTweaks {
        /// Nose width (fraction of the widest) at the lowest nose gene.
        nose_min: f32 = 0.06,
        /// Nose width at the highest nose gene.
        nose_max: f32 = 0.82,
        /// Curve exponent applied to the nose gene.
        nose_power: f32 = 1.3,
        /// Tail width (fraction of the widest) at the lowest tail gene.
        tail_min: f32 = 0.48,
        /// Tail width at the highest tail gene.
        tail_max: f32 = 0.96,
        /// Where the widest point sits (0 bow, 1 stern) at the lowest bulge gene.
        bulge_min: f32 = 0.32,
        /// Where the widest point sits at the highest bulge gene.
        bulge_max: f32 = 0.68,
        /// Round hulls: curve exponent of the swell from nose to widest point.
        smooth_fore_power: f32 = 0.55,
        /// Round hulls: curve exponent of the fall from widest point to tail.
        smooth_aft_power: f32 = 1.55,
        /// Elongation gene where a neck starts to pinch in.
        neck_elong_from: f32 = 0.45,
        /// Elongation gene where the neck is fully pinched.
        neck_elong_to: f32 = 0.88,
        /// Neck depth per unit of bulge gene off-centre (fraction of width).
        neck_depth: f32 = 0.9,
        /// Where the neck (and the armour shells' break) sits at the lowest bulge gene.
        neck_at_low_bulge: f32 = 0.62,
        /// Where the neck sits at the highest bulge gene.
        neck_at_high_bulge: f32 = 0.32,
        /// Neck length (fraction of the body).
        neck_width: f32 = 0.13,
        /// How far height swells ahead of or behind width (fraction of the body per unit flatness off-centre).
        profile_shift: f32 = 0.24,
        /// How much roundness damps that shift (0-1).
        profile_shift_round: f32 = 0.6,
        /// Exponent on the taper for height (below 1 keeps height fuller than width).
        height_power: f32 = 0.8,
    }
}

crate::tweaks! {
    /// Armour plating over a dark chassis on big bodies.
    pub struct PlatingTweaks {
        /// Bodies longer than this (fraction of the core) are big: plated, windowed.
        big_above: f32 = 0.35,
        /// Detail gene above which smaller bodies are plated too.
        plated_detail_above: f32 = 0.58,
        /// ...if they are longer than this (fraction of the core).
        plated_above: f32 = 0.24,
        /// Gap between shells at the lowest detail gene (fraction of body length).
        gap_min: f32 = 0.003,
        /// Gap between shells at the highest detail gene.
        gap_max: f32 = 0.009,
        /// Waist trench height at the lowest detail gene (fraction of body height).
        waist_min: f32 = 0.035,
        /// Waist trench height at the highest detail gene.
        waist_max: f32 = 0.08,
        /// Width over height above which a core's shells also split down the spine.
        spine_wide_ratio: f32 = 1.4,
        /// Spine trench half-width (fraction of the waist trench, times width).
        spine_width: f32 = 0.4,
        /// Square gene above which shells shingle (flared skirts) instead of parting over trenches.
        shingle_square_above: f32 = 0.52,
        /// Skirt flare at the lowest squareness gene (scale).
        lip_min: f32 = 1.025,
        /// Skirt flare at the highest squareness gene.
        lip_max: f32 = 1.06,
        /// How far a skirt runs over the next shell (fraction of body length).
        skirt_overlap: f32 = 0.04,
        /// Chassis size under the plates (fraction of the section).
        chassis: f32 = 0.88,
        /// How far chassis end caps sit inside the armour's (fraction of body length).
        cap_inset: f32 = 0.004,
        /// Darkest belly tone (1 = as bright as the top).
        belly_tone: f32 = 0.68,
        /// Decay gene where bellies start to darken.
        belly_decay_from: f32 = 0.35,
        /// Decay gene where bellies are darkest.
        belly_decay_to: f32 = 0.8,
        /// Detail gene above which shells break once more besides the neck.
        second_break_above: f32 = 0.5,
        /// Ribs bracing each trench segment.
        ribs: usize = 1,
        /// Detail gene above which there is one more rib.
        extra_rib_above: f32 = 0.5,
        /// Rib size (fraction of the section).
        rib_inset: f32 = 0.985,
        /// Rib half-thickness (fraction of body length).
        rib_thickness: f32 = 0.006,
        /// Spine ribs' thickness over the waist ribs' (keep above 1).
        spine_rib_thicker: f32 = 1.3,
    }
}

crate::tweaks! {
    /// The truss bay one aft segment of a big detailed body opens into.
    pub struct TrussTweaks {
        /// Body length above which a bay may open (fraction of the core).
        long_above: f32 = 0.5,
        /// Detail gene above which a bay opens.
        detail_above: f32 = 0.62,
        /// ...and asymmetry gene above which.
        asym_above: f32 = 0.38,
        /// Longerons' spread (fraction of the section).
        spread: f32 = 0.36,
        /// Longeron radius (fraction of the section's smaller side).
        longeron: f32 = 0.03,
        /// Smallest longeron radius (fraction of the core length).
        longeron_min: f32 = 0.003,
        /// Cross-brace radius (fraction of the longeron's).
        brace: f32 = 0.7,
        /// How far longerons run on into the chassis (in chassis cap insets).
        overlap: f32 = 4.0,
        /// Width over height above which the bay holds two tanks side by side.
        wide_ratio: f32 = 1.4,
        /// Side tanks' offset (fraction of the longerons' half-spread).
        tank_offset: f32 = 0.5,
        /// Tank radius (fraction of the room between longerons).
        tank_fill: f32 = 0.85,
        /// Tank length (fraction of the bay).
        tank_length: f32 = 0.9,
        /// Sides round a tank.
        tank_sides: usize = 12,
        /// Tank end band radius (over the tank's).
        cap_radius: f32 = 1.08,
        /// Tank end band length (fraction of the tank).
        cap_length: f32 = 0.05,
        /// Where the end bands sit (fraction of the tank's half-length).
        cap_at: f32 = 0.92,
    }
}

crate::tweaks! {
    /// Paint and window bands on armour shells.
    pub struct MarkingsTweaks {
        /// Roundness gene above which shells get a racing stripe rather than a bow collar.
        stripe_round_above: f32 = 0.35,
        /// Bow collar band start (0-1 along the shell's paint axis).
        collar_from: f32 = 0.8,
        /// Bow collar band end.
        collar_to: f32 = 0.9,
        /// Racing stripe band start (0 bottom, 1 top of the flank).
        stripe_from: f32 = 0.55,
        /// Racing stripe band end.
        stripe_to: f32 = 0.68,
        /// Window deck band start (0 bottom, 1 top of the upper shell).
        deck_from: f32 = 0.14,
        /// Window deck band end.
        deck_to: f32 = 0.34,
        /// Bodies taller than this (fraction of the core length) get two rows of windows.
        two_rows_above: f32 = 0.25,
        /// Window deck glow.
        deck_glow: f32 = 1.25,
        /// Station window pitch, metres.
        station_pitch: f32 = 0.9,
    }
}

crate::tweaks! {
    /// Blades: slender fins reaching out of a body.
    pub struct BladeTweaks {
        /// Where the thick spar runs (fraction of the chord from the leading edge).
        spar_at: f32 = 0.35,
        /// Tip thickness (fraction of the root's).
        tip_thickness: f32 = 0.38,
        /// Leading edge thickness (fraction of the spar's).
        leading_edge: f32 = 0.22,
        /// Trailing edge thickness (fraction of the spar's).
        trailing_edge: f32 = 0.3,
        /// Sweep at the lowest sweep gene (fraction of span; negative sweeps forward).
        sweep_min: f32 = -0.35,
        /// Sweep at the highest sweep gene.
        sweep_max: f32 = 0.9,
        /// Tip chord at the lowest tail gene (fraction of the root chord).
        tip_chord_min: f32 = 0.25,
        /// Tip chord at the highest tail gene.
        tip_chord_max: f32 = 0.8,
        /// Blade thickness (fraction of the node's height).
        thickness: f32 = 0.6,
        /// Station blades' tip paint band start (0 root, 1 tip).
        tip_band: f32 = 0.84,
        /// Where things perch on a blade (fraction of its span).
        perch: f32 = 0.92,
        /// Root fairing's reach out along the blade (fraction of span).
        fairing_reach: f32 = 0.24,
        /// Fairing's lead ahead of the leading edge (fraction of chord).
        fairing_lead: f32 = 0.22,
        /// Fairing's run past the trailing edge (fraction of chord).
        fairing_trail: f32 = 0.10,
        /// Fairing's sink into the body (fraction of span).
        fairing_sink: f32 = 0.08,
        /// Fairing's lead at its outer end (fraction of chord).
        fairing_tip_lead: f32 = 0.03,
        /// Fairing thickness (fraction of the node's height).
        fairing_thickness: f32 = 1.15,
        /// Up/down blades reach this far (fraction of the parent's smaller side).
        vertical_reach: f32 = 0.58,
        /// Side blades on radial hulls reach this far (fraction of the parent's larger side).
        radial_reach: f32 = 0.85,
        /// Span multiplier at the lowest decay gene.
        span_min: f32 = 0.6,
        /// Span multiplier at the highest decay gene.
        span_max: f32 = 1.28,
        /// Random span factor, low end.
        span_jitter_min: f32 = 0.88,
        /// Random span factor, high end.
        span_jitter_max: f32 = 1.12,
        /// Chord at full sweep (fraction of the parent's length times decay).
        chord_min: f32 = 0.48,
        /// Chord at no sweep.
        chord_max: f32 = 0.72,
        /// How much the sweep gene shortens the chord (0-1).
        chord_sweep: f32 = 0.5,
        /// Longest chord (fraction of span).
        chord_max_of_span: f32 = 1.4,
        /// Thickness at the lowest squareness gene (fraction of chord).
        thick_min: f32 = 0.058,
        /// Thickness at the highest squareness gene.
        thick_max: f32 = 0.115,
        /// How far a blade's root sinks into its parent (fraction of the parent's width).
        root_sink: f32 = 0.05,
    }
}

crate::tweaks! {
    /// Growth: how many children, where, and how much smaller.
    pub struct GrowthTweaks {
        /// Part budget for a station (each grown child spends 1 to 5).
        budget: usize = 40,
        /// Levels a station grows.
        depth: u8 = 2,
        /// Depth gene above which a station grows one level more.
        deeper_above: f32 = 0.55,
        /// Sites on the core per unit branch gene.
        sites_per_branch: f32 = 2.6,
        /// How much the site count thins per level down (0-1).
        thinning: f32 = 0.5,
        /// Earliest site along a body (0 top/bow, 1 bottom/stern).
        site_from: f32 = 0.28,
        /// Latest site along a body.
        site_to: f32 = 0.84,
        /// Weight of chance in where a site sits (0-1).
        site_jitter: f32 = 0.55,
        /// Weight of the sweep gene in where a site sits (0-1).
        site_sweep: f32 = 0.45,
        /// Tilt of the tilted growth directions, radians.
        tilt: f32 = 0.42,
        /// Exponent on the splay gene for the chance a child is a blade.
        blade_chance_power: f32 = 0.8,
        /// Child size (fraction of the parent) at the lowest decay gene.
        decay_min: f32 = 0.32,
        /// Child size at the highest decay gene.
        decay_max: f32 = 0.56,
        /// Random size factor, low end.
        decay_jitter_min: f32 = 0.85,
        /// Random size factor, high end.
        decay_jitter_max: f32 = 1.1,
        /// Fewest radial copies.
        folds: usize = 3,
        /// Symmetry gene above which there is one more radial copy.
        extra_fold_above: f32 = 0.84,
        /// Extra radial copies on stations.
        station_folds: usize = 1,
        /// Chance (times asymmetry gene squared) a child's mirror image is left off.
        lopsided: f32 = 0.6,
    }
}

crate::tweaks! {
    /// Pods: smaller bodies running alongside.
    pub struct PodTweaks {
        /// Pods on a blade: length (fraction of the blade's chord).
        tip_length: f32 = 0.88,
        /// Pods on a blade: longest (fraction of the core length).
        tip_length_max: f32 = 0.30,
        /// Length over width at the lowest elongation gene.
        elong_min: f32 = 1.8,
        /// Length over width at the highest elongation gene.
        elong_max: f32 = 3.0,
        /// Random width factor, low end.
        width_jitter_min: f32 = 0.92,
        /// Random width factor, high end.
        width_jitter_max: f32 = 1.08,
        /// Pods on a blade: widest (fraction of the blade's thickness).
        tip_width_max: f32 = 2.8,
        /// Widest pod (fraction of the parent's width).
        width_max: f32 = 0.72,
        /// Height over width at the lowest flatness gene.
        flat_min: f32 = 0.72,
        /// Height over width at the highest flatness gene.
        flat_max: f32 = 1.0,
        /// Spread gene above which pods stand off the hull.
        stand_above: f32 = 0.38,
        /// Spread gene where standing off would reach zero.
        stand_from: f32 = 0.24,
        /// Stand-off per unit spread gene (fraction of the parent's larger side).
        stand: f32 = 0.76,
        /// How far the sweep gene shifts pods aft (fraction of the parent's length).
        sweep_shift: f32 = 0.14,
        /// How far a pod's centre sits out from the surface (fraction of its half-size).
        seat: f32 = 0.45,
    }
}

crate::tweaks! {
    /// Pylons holding pods that stand off the hull.
    pub struct PylonTweaks {
        /// How far the foot sinks into the hull (fraction of the core length).
        foot_sink: f32 = 0.01,
        /// How far the head sinks into the pod (fraction of its smaller side).
        head_sink: f32 = 0.3,
        /// A pylon is added once the gap exceeds minus this (fraction of the pod's half-size).
        gap_tolerance: f32 = 0.1,
        /// ...or once foot and head are further apart than this (fraction of the pod's width).
        reach_above: f32 = 0.6,
        /// Root chord ahead of the foot (fraction of the pod's half-length).
        root_fore: f32 = 0.6,
        /// Root chord behind the foot.
        root_aft: f32 = 0.5,
        /// Tip chord ahead of the head.
        tip_fore: f32 = 0.45,
        /// Tip chord behind the head.
        tip_aft: f32 = 0.3,
        /// Thickness (fraction of the pod's smaller side).
        thickness: f32 = 0.12,
        /// Thinnest (fraction of the core length).
        thickness_min: f32 = 0.004,
    }
}

crate::tweaks! {
    /// Blinking nav lights on main blade tips.
    pub struct NavLightTweaks {
        /// Blades longer than this carry them (fraction of the core length).
        span_above: f32 = 0.12,
        /// ...if their tip is further out than this (fraction of the core length).
        outboard_above: f32 = 0.05,
        /// Light radius, metres (for hulls up to the reference length).
        radius: f32 = 0.3,
        /// Reference hull length, metres; longer hulls get bigger lights (square root).
        reference: f32 = 20.0,
    }
}

crate::tweaks! {
    /// Armoured arcs hugging the waist, on ring genes.
    pub struct RingTweaks {
        /// Ring gene above which they grow.
        ring_above: f32 = 0.62,
        /// Outer radius at the lowest spread gene (fraction of the core's larger side).
        outer_min: f32 = 0.6,
        /// Outer radius at the highest spread gene.
        outer_max: f32 = 0.82,
        /// Radial thickness (fraction of the core length).
        thickness: f32 = 0.045,
        /// Smallest inner radius (fraction of the core's larger side).
        inner_min: f32 = 0.53,
        /// Depth along the core at the lowest bulge gene (fraction of the core length).
        depth_min: f32 = 0.08,
        /// Depth at the highest bulge gene.
        depth_max: f32 = 0.16,
        /// Arcs on mirror-symmetric hulls.
        arcs: usize = 2,
        /// Fewest arcs on radial hulls.
        radial_arcs: usize = 3,
        /// Symmetry gene above which radial hulls get one more arc.
        extra_arc_above: f32 = 0.82,
        /// Arc extent at the lowest spread gene (fraction of its share of the circle).
        arc_min: f32 = 0.18,
        /// Arc extent at the highest spread gene.
        arc_max: f32 = 0.32,
        /// Segments per arc.
        segments: usize = 4,
        /// Window band start (0-1 across the arc's depth).
        window_from: f32 = 0.4,
        /// Window band end.
        window_to: f32 = 0.6,
        /// Window glow.
        window_glow: f32 = 1.1,
        /// Pylon foot out from the axis (fraction of the core's smaller side).
        pylon_foot: f32 = 0.3,
        /// Pylon head past the arc's inner face (fraction of the core length).
        pylon_clear: f32 = 0.005,
        /// Pylon root chord ahead (fraction of the arc's half-depth).
        pylon_root_fore: f32 = 1.2,
        /// Pylon root chord behind.
        pylon_root_aft: f32 = 1.1,
        /// Pylon tip chord either side.
        pylon_tip: f32 = 0.9,
        /// Pylon thickness (fraction of the core length).
        pylon_thickness: f32 = 0.01,
    }
}

crate::tweaks! {
    /// Two scales of surface detail on machinery and plating.
    pub struct DetailTweaks {
        /// Station detail amount multiplier.
        station_amount: f32 = 0.85,
        /// Amount at the lowest detail gene.
        amount_min: f32 = 0.16,
        /// Amount at the highest detail gene.
        amount_max: f32 = 0.95,
        /// Only parts thicker than this get detail (fraction of the core length).
        thick_above: f32 = 0.06,
        /// Most parts detailed.
        hosts: usize = 12,
        /// Coarse detail size (fraction of the core length).
        coarse: f32 = 0.028,
        /// Smallest coarse detail size, metres.
        coarse_min: f32 = 0.12,
        /// Fine detail size (fraction of the coarse).
        fine: f32 = 0.38,
        /// Coarse detail density (per square of its size, times amount).
        coarse_density: f32 = 4.5,
        /// Fine detail density.
        fine_density: f32 = 2.8,
        /// Most coarse pieces.
        coarse_max: usize = 100,
        /// Most fine pieces.
        fine_max: usize = 120,
    }
}

crate::tweaks! {
    /// Rounded edges, spent on the biggest parts first.
    pub struct BevelTweaks {
        /// Parts smaller than this stay sharp (fraction of the station's scale).
        min_size: f32 = 0.04,
        /// Bevel radius at the lowest roundness gene (fraction of scale).
        radius_min: f32 = 0.003,
        /// Bevel radius at the highest roundness gene.
        radius_max: f32 = 0.012,
        /// Triangle budget for bevels per superstructure.
        budget: usize = 14_000,
        /// Largest bevel (fraction of the part's thinnest extent).
        max_of_thickness: f32 = 0.07,
        /// Bevels smaller than this fraction of the full radius become sharp edges.
        sharp_below: f32 = 0.25,
    }
}

crate::tweaks! {
    /// Station superstructures grown from a faction's genome, and faction palettes.
    pub struct Tweaks {
        /// Symmetry gene above which a hull is radially symmetric.
        radial_above: f32 = 0.62,
        /// Roundness gene above which a hull is smooth (aerodynamic taper, soft-shaded blades).
        smooth_above: f32 = 0.48,
        palette: PaletteTweaks,
        lean: LeanTweaks,
        core: CoreTweaks,
        section: SectionTweaks,
        taper: TaperTweaks,
        plating: PlatingTweaks,
        truss: TrussTweaks,
        markings: MarkingsTweaks,
        blades: BladeTweaks,
        growth: GrowthTweaks,
        pods: PodTweaks,
        pylons: PylonTweaks,
        nav_lights: NavLightTweaks,
        rings: RingTweaks,
        detail: DetailTweaks,
        bevel: BevelTweaks,
    }
}

// ---- palette -------------------------------------------------------------------------

// DECISION palette-60-30-10 [deliberate]: A hull uses faction paint on the big masses, one structural material on struts and machinery, and trim only on small accents (nose bands, stripes, blade tips), plus metal fittings.
//   why: restraint reads as designed; more materials read as noise.
/// The few materials a hull may use.
#[derive(Clone, Copy, Debug)]
pub(super) struct Palette {
    /// The faction's paint: the big masses.
    pub hull: Mat,
    /// Structure: struts, recesses, engine blocks, machinery.
    pub second: Mat,
    /// The trim colour, for small accents only.
    pub trim: Mat,
    /// Nozzles, barrels, fittings.
    pub metal: Mat,
    pub lamp_color: Vec3,
    pub engine: Mat,
    pub engine_color: Vec3,
}

/// A faction's materials, read off its genome like everything else.
pub(super) fn palette(f: &Faction, bare: bool) -> Palette {
    let g = f.language.genome;
    let x = |i| g.get(i);
    let t = crate::tweak::tweaks();
    let tp = &t.shipgen.palette;
    // DECISION materials-from-genome [inferred]: A faction's structural material (brushed, titanium, gunmetal, dark plate, hull or rust) is picked from its asymmetry, squareness and roundness genes, and its metal (chrome, brushed, gunmetal, brass) from its metal taste and facet count.
    //   why: the materials should feel like part of the same design language as the shapes.
    // DECISION engine-glow-hot-cold [default]: Engines glow one of two colours, hot orange or cold cyan, set per faction.
    //   alt: a continuous range of engine colours.
    let structure = [Brushed, Titanium, Gunmetal, DarkPlate, Hull, Rust];
    let k = (x(ASYM) * tp.structure_asym + x(SQUARE) * tp.structure_square + (1.0 - x(ROUND)) * tp.structure_angular).clamp(0.0, 0.999);
    let metals = [Chrome, Brushed, Gunmetal, Brass];
    let m = ((f.language.metal * tp.metal_taste + (1.0 - x(FACETS)) * tp.metal_smooth) * 3.999) as usize;
    let hot = f.language.hot_engines;
    Palette {
        // DECISION bare-metal-hulls [inferred]: Designs with the Chrome motif (from factions with some taste for metal) go unpainted: brushed metal on round hulls, titanium on the rest.
        hull: if bare { if x(ROUND) > tp.brushed_above { Brushed } else { Titanium } } else { Livery(f.pattern) },
        second: structure[(k * structure.len() as f32) as usize],
        trim: Trim(f.pattern),
        metal: metals[m],
        lamp_color: f.lamp,
        engine: if hot { EngineHot } else { EngineCold },
        engine_color: if hot { vec3(1.0, 0.62, 0.28) } else { vec3(0.4, 0.82, 1.0) },
    }
}

// ---- geometry helpers ----------------------------------------------------------------

/// A convex part as planes, for placing things on its surface.
struct Solid(Vec<(Vec3, f32)>);

impl Solid {
    fn of(s: &Shape) -> Solid {
        let Some(h) = convex_hull(&s.points) else { return Solid(vec![]) };
        Solid(
            (0..h.tris.len())
                .map(|t| {
                    let n = h.normal(t);
                    (n, n.dot(h.verts[h.tris[t][0] as usize]))
                })
                .collect(),
        )
    }
    /// The far end of the stretch of the ray `o + t dir` (t >= 0) inside
    /// the solid, if it passes through at all.
    fn exit(&self, o: Vec3, dir: Vec3) -> Option<f32> {
        if self.0.is_empty() {
            return None;
        }
        let (mut t0, mut t1) = (0.0f32, f32::MAX);
        for (n, d) in &self.0 {
            let den = n.dot(dir);
            let num = d - n.dot(o);
            if den.abs() < 1e-6 {
                if num < -1e-4 {
                    return None;
                }
            } else if den > 0.0 {
                t1 = t1.min(num / den);
            } else {
                t0 = t0.max(num / den);
            }
        }
        (t0 <= t1 && t1 < f32::MAX).then_some(t1)
    }
}

/// The outer skin along a ray from `o`: the farthest exit among the solids
/// the ray passes through, or `o` itself.
fn cast(solids: &[Solid], o: Vec3, dir: Vec3) -> Vec3 {
    o + dir * solids.iter().filter_map(|s| s.exit(o, dir)).fold(0.0, f32::max)
}

/// Keep the part of a convex outline on the far side of the line
/// `p . axis = d` (Sutherland-Hodgman against one edge).
fn clip(poly: &[Vec2], axis: Vec2, d: f32) -> Vec<Vec2> {
    let mut out = vec![];
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (da, db) = (a.dot(axis) - d, b.dot(axis) - d);
        if da >= 0.0 {
            out.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            out.push(a + (b - a) * (da / (da - db)));
        }
    }
    out
}

/// A chined airfoil fin: sharp leading edge `a`→`ta`, thick spar at 35% chord
/// (tweak: shipgen.blades.spar_at), crisp tapered trailing edge `b`→`tb`,
/// `t` thick at the root spar.
fn blade(bt: &BladeTweaks, a: Vec3, b: Vec3, ta: Vec3, tb: Vec3, t: f32) -> Shape {
    let n = (b - a).cross(ta - a).normalize_or_zero();
    let n = if n == Vec3::ZERO { Vec3::X } else { n };
    let rm = a.lerp(b, bt.spar_at);
    let tm = ta.lerp(tb, bt.spar_at);
    let rt = t;
    let tt = t * bt.tip_thickness;
    Shape::from_points([
        a + n * (rt * bt.leading_edge),
        a - n * (rt * bt.leading_edge),
        rm + n * rt,
        rm - n * rt,
        b + n * (rt * bt.trailing_edge),
        b - n * (rt * bt.trailing_edge),
        ta + n * (tt * bt.leading_edge),
        ta - n * (tt * bt.leading_edge),
        tm + n * tt,
        tm - n * tt,
        tb + n * (tt * bt.trailing_edge),
        tb - n * (tt * bt.trailing_edge),
    ])
}

/// A square-section beam between two points.
pub(super) fn beam(a: Vec3, b: Vec3, r: f32) -> Shape {
    let d = (b - a).normalize_or_zero();
    let u = d.any_orthonormal_vector() * r;
    let v = d.cross(u);
    Shape::from_points([a, b].into_iter().flat_map(|p| [p + u + v, p + u - v, p - u + v, p - u - v]))
}

/// The cross-section the genome draws at `t` along a body (0 = bow): a
/// superellipse sampled at `n` points. Squareness runs from diamond through
/// ellipse to box; few points facet it. Top and bottom differ, as on a real
/// hull: the crown narrows into a deck (more on rounder sections), the belly
/// into a keel (more on flatter ones). Unless the hull is round, the section
/// changes along it: a knife-edged prow opening into a boxier stern.
// DECISION section-shape [deliberate]: Cross-sections are superellipses: from diamond through ellipse to box by the squareness gene, with 4 to 16 facets (tweak: shipgen.section). The crown narrows into a deck and the belly into a keel, and unless the hull is round the section runs from a knife-edged prow to a boxier stern.
//   why: top and bottom that differ, and a section that changes along the hull, read as a real vessel rather than an extrusion.
fn section_outline(c: &Ctx, w: f32, h: f32, t: f32) -> Vec<Vec2> {
    let st = &c.tw.section;
    let gn = &c.gn;
    let n = st.facets_min + 2 * (gn.get(FACETS) * st.facet_steps).round() as usize;
    let e0 = lerp(st.square_min, st.square_max, gn.get(SQUARE).powf(st.square_power));
    let ms = (1.0 - gn.get(ROUND)) * st.variation;
    let bow = 1.0 - smoothstep(0.0, st.bow_end, t);
    let stern = smoothstep(st.stern_start, 1.0, t);
    let e = (e0 * (1.0 - st.prow_knife * ms * bow) + (st.stern_box - e0).max(0.0) * st.stern_blend * ms * stern).max(st.min_exponent);
    let crown = lerp(st.crown_min, st.crown_max, gn.get(SQUARE)) * (1.0 - st.crown_prow * ms * bow);
    let keel = lerp(st.keel_min, st.keel_max, gn.get(FLAT)) * (1.0 - st.keel_prow * ms * bow);
    // Faceted hulls sit on a flat rather than a point.
    let phase = PI / n as f32;
    let chine = (1.0 - gn.get(ROUND)) * (1.0 - gn.get(SQUARE) * st.chine_square) * st.chine;
    (0..n)
        .map(|i| {
            let a = TAU * i as f32 / n as f32 + phase;
            let (c, s) = (a.cos(), a.sin());
            let k = 2.0 / e;
            let y = s.signum() * s.abs().powf(k);
            let x = c.signum() * c.abs().powf(k);
            let narrow = lerp(1.0, if y > 0.0 { crown } else { keel }, y.abs());
            // Subtle bevelled hull chine along the shoulders of angular craft.
            let shoulder = 1.0 + chine * (1.0 - (y.abs() - st.shoulder_at).abs() * st.shoulder_sharpness).max(0.0);
            vec2(w * 0.5 * x * narrow * shoulder, h * 0.5 * y)
        })
        .collect()
}

// ---- nodes ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A lofted body along `f`.
    Body,
    /// A blade reaching out along `f`, its chord running aft.
    Blade,
}

/// A piece of hull in its own frame: forward `f`, up `u`.
#[derive(Clone, Copy, Debug)]
struct Node {
    o: Vec3,
    f: Vec3,
    u: Vec3,
    len: f32,
    wid: f32,
    hgt: f32,
    kind: Kind,
    depth: u8,
}

impl Node {
    fn right(&self) -> Vec3 {
        self.f.cross(self.u)
    }
    /// Local (x right, y up, z aft) → model space.
    fn at(&self, p: Vec3) -> Vec3 {
        self.o + self.right() * p.x + self.u * p.y - self.f * p.z
    }
    fn mirror(self) -> Node {
        let m = |v: Vec3| v * vec3(-1.0, 1.0, 1.0);
        Node { o: m(self.o), f: m(self.f), u: m(self.u), ..self }
    }
    fn rotate(self, q: Quat, pivot: Vec3) -> Node {
        Node { o: pivot + q * (self.o - pivot), f: q * self.f, u: q * self.u, ..self }
    }
}

// DECISION taper-and-neck [deliberate]: Width along a body follows the nose, bulge and tail genes, and long hulls pinch in at a neck between the prow and a broad stern, more so the further the bulge sits from the middle.
/// Width factor along a body, nose (t = 0) to tail (t = 1). Long hulls
/// pinch in at a neck between a prow and a broad stern, more the further
/// the bulge gene sits from the middle.
fn taper(c: &Ctx, t: f32) -> f32 {
    let tt = &c.tw.taper;
    let gn = &c.gn;
    let nose = lerp(tt.nose_min, tt.nose_max, gn.get(NOSE).powf(tt.nose_power));
    let tail = lerp(tt.tail_min, tt.tail_max, gn.get(TAIL));
    let bulge = lerp(tt.bulge_min, tt.bulge_max, gn.get(BULGE));
    // Smooth/rounded hulls use a strictly convex aerodynamic profile so the
    // entire fuselage lofts as one continuous, seamless curved body.
    if gn.get(ROUND) > c.tw.smooth_above {
        if t < bulge {
            lerp(nose, 1.0, (t / bulge).clamp(0.0, 1.0).powf(tt.smooth_fore_power))
        } else {
            let u = ((t - bulge) / (1.0 - bulge).max(1e-4)).clamp(0.0, 1.0);
            lerp(1.0, tail, u.powf(tt.smooth_aft_power))
        }
    } else {
        let k = if t < bulge {
            lerp(nose, 1.0, smoothstep(0.0, 1.0, (t / bulge).sqrt()))
        } else {
            lerp(1.0, tail, smoothstep(0.0, 1.0, (t - bulge) / (1.0 - bulge)))
        };
        let amp = smoothstep(tt.neck_elong_from, tt.neck_elong_to, gn.get(ELONG)) * (gn.get(BULGE) - 0.5).abs() * tt.neck_depth;
        let at = lerp(tt.neck_at_low_bulge, tt.neck_at_high_bulge, gn.get(BULGE));
        k * (1.0 - amp * (-((t - at) / tt.neck_width).powi(2)).exp())
    }
}

/// Where the lofted sections of a ship's body sit (stations': shipgen.section.loft_*).
const STATIONS: [f32; 7] = [0.0, 0.08, 0.24, 0.44, 0.64, 0.84, 1.0];
const STATIONS_SMOOTH: [f32; 9] = [0.0, 0.05, 0.14, 0.27, 0.44, 0.62, 0.78, 0.90, 1.0];

// DECISION profile-offset [deliberate]: Height swells a little ahead of or behind width along the body.
//   why: so the side profile and the plan view don't simply scale together.
/// A body's section at `t`: (local z, width, height).
/// Height swells a little ahead of or behind width, so the profile and
/// the plan view don't simply scale together.
fn body_section(c: &Ctx, n: &Node, t: f32) -> (f32, f32, f32) {
    let tt = &c.tw.taper;
    let k = taper(c, t);
    let shift = (c.x(FLAT) - 0.5) * tt.profile_shift * (1.0 - tt.profile_shift_round * c.x(ROUND));
    let kh = taper(c, (t + shift).clamp(0.0, 1.0));
    (-n.len * 0.5 + t * n.len, n.wid * k, n.hgt * kh.powf(tt.height_power))
}

// DECISION sheer-and-rake [deliberate]: A ship's core has a sheer line: blunt bows ride up like a ship's, fine ones droop like a beak, and long hulls arch or sag along their length. The bow is raked forward or back by the sweep gene. Pods, stations and radial hulls stay straight.
/// The sheer of a ship's core: how far its centreline rises or droops at
/// `t`. Blunt bows ride up like a ship's; fine ones droop like a beak. Long
/// hulls also arch along their whole length, humped or swaybacked.
fn sheer(c: &Ctx, n: &Node, t: f32) -> f32 {
    if n.depth > 0 || c.station || c.x(SYM) > 0.62 {
        return 0.0;
    }
    let s = lerp(-0.3, 0.26, c.x(NOSE)) * (1.0 - 0.6 * c.x(ROUND));
    let arch = smoothstep(0.45, 0.9, c.x(ELONG)) * lerp(-1.0, 1.0, c.x(BULGE)) * n.len * 0.06 * (1.0 - 0.5 * c.x(ROUND));
    n.hgt * s * ((1.0 - t).powi(2) - 0.2) + arch * (4.0 * t * (1.0 - t) - 0.5)
}

/// The spine's slope at `t` (rise per unit run aft).
fn sheer_slope(c: &Ctx, n: &Node, t: f32) -> f32 {
    let (a, b) = ((t - 0.02).max(0.0), (t + 0.02).min(1.0));
    ((sheer(c, n, b) - sheer(c, n, a)) / (n.len * (b - a)).max(1e-4)).clamp(-0.5, 0.5)
}

/// A point of a body's section outline at `t`, in model space: carried by
/// the sheer, square to the curving spine, and raked at the bow (the top
/// runs forward or back).
fn on_body(c: &Ctx, n: &Node, t: f32, p: Vec2, z: f32) -> Vec3 {
    let rake = if t == 0.0 && n.depth == 0 && !c.station { lerp(-0.4, 0.5, c.x(SWEEP)) * (1.0 - 0.65 * c.x(ROUND)) } else { 0.0 };
    let room = n.len * (STATIONS[1] - STATIONS[0]) * 0.7;
    let tilt = -p.y * sheer_slope(c, n, t);
    n.at(vec3(p.x, p.y + sheer(c, n, t), z + tilt + (p.y * rake).clamp(-room, room)))
}

// ---- the context ---------------------------------------------------------------------

struct Ctx {
    gn: Genome,
    pal: Palette,
    ethos: Ethos,
    role: Role,
    /// The core's length: the whole hull's scale.
    scale: f32,
    crewed: bool,
    guns: usize,
    rng: Rng,
    /// Stations grow upward and radially.
    station: bool,
    /// The numbers, read once per hull.
    tw: Tweaks,
}

impl Ctx {
    fn x(&self, i: usize) -> f32 {
        self.gn.get(i)
    }
    fn small(&self) -> bool {
        matches!(self.role, Role::Fighter | Role::Courier) && !self.station
    }
    fn window_pitch(&self) -> f32 {
        if self.station { self.tw.markings.station_pitch } else { (self.scale * 0.011).clamp(0.14, 0.36) }
    }
    fn window_tint(&self) -> WindowTint {
        if self.station {
            WindowTint::Mixed
        } else {
            match self.ethos {
                Ethos::Pirate | Ethos::Industrial => WindowTint::Amber,
                Ethos::Mercantile => WindowTint::WarmWhite,
                Ethos::Military => if self.pal.engine == EngineHot { WindowTint::Amber } else { WindowTint::Cyan },
                Ethos::Collective => WindowTint::Cyan,
            }
        }
    }
    fn hull_window_style(&self) -> WindowStyle {
        if self.station {
            WindowStyle::Porthole
        } else {
            match self.ethos {
                Ethos::Pirate | Ethos::Industrial => WindowStyle::Slit,
                Ethos::Mercantile | Ethos::Collective if self.x(ROUND) > 0.45 => WindowStyle::Tall,
                _ => WindowStyle::Porthole,
            }
        }
    }
    fn bridge_window_style(&self) -> WindowStyle {
        match self.ethos {
            Ethos::Pirate | Ethos::Industrial => WindowStyle::Slit,
            _ => WindowStyle::Panoramic,
        }
    }
}

/// What growth produces: parts, lights and the nodes themselves (copied
/// under symmetry along with everything else).
#[derive(Default, Clone)]
struct Piece {
    parts: Vec<Part>,
    glows: Vec<Glow>,
    nodes: Vec<Node>,
}

impl Piece {
    fn add(&mut self, p: Piece) {
        self.parts.extend(p.parts);
        self.glows.extend(p.glows);
        self.nodes.extend(p.nodes);
    }
    fn mirror(&self) -> Piece {
        Piece {
            parts: self.parts.iter().cloned().map(Part::mirror_x).collect(),
            glows: self.glows.iter().map(|g| Glow { pos: g.pos * vec3(-1.0, 1.0, 1.0), ..*g }).collect(),
            nodes: self.nodes.iter().map(|n| n.mirror()).collect(),
        }
    }
    fn rotate(&self, q: Quat, pivot: Vec3) -> Piece {
        let rp = |p: Vec3| pivot + q * (p - pivot);
        Piece {
            parts: self.parts.iter().cloned().map(|p| rotate_part(p, q, pivot)).collect(),
            glows: self.glows.iter().map(|g| Glow { pos: rp(g.pos), ..*g }).collect(),
            nodes: self.nodes.iter().map(|n| n.rotate(q, pivot)).collect(),
        }
    }
}

fn rotate_part(p: Part, q: Quat, pivot: Vec3) -> Part {
    let layer = p.layer.map(|l| Layer {
        axis: q * l.axis,
        facing: match l.facing {
            Facing::Toward(d) => Facing::Toward(q * d),
            f => f,
        },
        wrap: match l.wrap {
            Wrap::Around(o) => Wrap::Around(pivot + q * (o - pivot)),
            w => w,
        },
        ..l
    });
    Part { layer, ..p.map_shape(|s| s.map(|v| pivot + q * (v - pivot))) }
}

// ---- growing -------------------------------------------------------------------------

// DECISION armour-shells [deliberate]: Big bodies are a dark chassis under a few long armour shells, each running unbroken over several sections and meeting at the neck (and once more on detailed hulls). Square genomes shingle the shells, each skirt flaring over the next; others part them over a trench where the chassis shows, braced by ribs. Shells split at the waist, and down the spine on wide hulls.
//   why: a few long plates read as big and armoured; a slice per section reads as a model kit.
// DECISION plated-bodies [default]: Plating applies to the core and to bodies over 35% of the core's length, or over 20% on detailed genomes (tweak: shipgen.plating.big_above, plated_above). Smaller bodies are a single skin.
// DECISION truss-bay [deliberate]: On detailed, somewhat asymmetric genomes, one aft segment of the core opens into a truss bay: four X-braced longerons round one or two long tanks.
// DECISION forked-bow [deliberate]: A wide, spread core may fork at the bow into two prongs (three on very spread genomes), deep enough on very spread ones to leave daylight through the slot.
// DECISION keel-fin [deliberate]: Deep cores grow a stepped armoured keel fin along the belly.
/// Loft a body. Small ones are one skin; big ones are a dark chassis
/// wrapped in armour. The armour is a few long shells, not a slice per
/// station: each runs unbroken over several stations, and they meet at the
/// neck and (on detailed hulls) once more. Square genomes shingle them, the
/// forward shell's skirt flaring over the next; others part them over a
/// trench where the chassis shows. Each shell is split along the waist (and
/// down the spine on wide hulls), the trenches braced by ribs. The detail
/// gene opens one aft segment into a truss bay round its tanks. A wide,
/// spread core may fork at the bow into two prongs, deep enough on very
/// spread ones to leave daylight through the slot; a deep core grows a keel.
fn body(c: &Ctx, n: &Node, core: bool) -> (Vec<Part>, Vec<Solid>) {
    let smooth = c.x(ROUND) > 0.48 && !c.station;
    let t_of = |z: f32| ((z + n.len * 0.5) / n.len).clamp(0.0, 1.0);
    let loft = |rings: &[(Vec<Vec2>, f32)]| -> Shape { Shape::from_points(rings.iter().flat_map(|(r, z)| r.iter().map(move |p| on_body(c, n, t_of(*z), *p, *z))).collect::<Vec<_>>()) };
    let outline = |t: f32, w: f32, h: f32| section_outline(c, w.max(0.02), h.max(0.02), t);
    // Ships loft as one unified, sculpted fuselage (smooth or crisp-chined) so
    // the hull reads as a single engineered spacecraft rather than chopped-up
    // overlapping bricks.
    if !c.station {
        let stations: &[f32] = if smooth { &STATIONS_SMOOTH } else { &STATIONS };
        let rings: Vec<(Vec<Vec2>, f32)> = stations
            .iter()
            .map(|&t| {
                let (z, w, h) = body_section(c, n, t);
                (outline(t, w, h), z)
            })
            .collect();
        let mut p = part(loft(&rings), c.pal.hull);
        if smooth {
            p = p.soft();
        }
        let s = Solid::of(&p.shape);
        let mut parts = vec![p];
        // Clean structural dorsal spine / mantle on larger angular hulls for layered depth.
        if core && !smooth && !c.small() {
            let mantle_rings: Vec<(Vec<Vec2>, f32)> = [0.22, 0.45, 0.72, 0.88]
                .iter()
                .map(|&t| {
                    let (z, w, h) = body_section(c, n, t);
                    let o = outline(t, w * 0.68, h * 1.06);
                    let top = clip(&o, vec2(0.0, 1.0), h * 0.12);
                    (if top.len() >= 3 { top } else { o }, z)
                })
                .collect();
            parts.push(part(loft(&mantle_rings), c.pal.hull).sharp());
        }
        return (parts, vec![s]);
    }
    let tp = &c.tw.plating;
    let tm = &c.tw.markings;
    let ts = &c.tw.section;
    let secs = [0.0, ts.loft_1, ts.loft_2, ts.loft_3, ts.loft_4, ts.loft_5, 1.0];
    let big = core || n.len > c.scale * tp.big_above;
    let plated = big || (c.x(DETAIL) > tp.plated_detail_above && n.len > c.scale * tp.plated_above);
    let stripe = c.x(ROUND) > tm.stripe_round_above;
    let gap = if plated { n.len * lerp(tp.gap_min, tp.gap_max, c.x(DETAIL)) } else { 0.0 };
    let waist = lerp(tp.waist_min, tp.waist_max, c.x(DETAIL));
    let spine = plated && core && n.wid > n.hgt * tp.spine_wide_ratio && !c.small();
    let tr = &c.tw.truss;
    let bare = (plated && big && !c.small() && n.len > c.scale * tr.long_above && c.x(DETAIL) > tr.detail_above && c.x(ASYM) > tr.asym_above).then_some(4);
    let ship_core = core && !c.station && c.x(SYM) <= 0.62;
    let fork = ship_core && c.x(FLAT) < 0.55 && c.x(SPREAD) > 0.55 && !c.small();
    let prongs = if c.x(SPREAD) > 0.75 { 3 } else { 2 };
    let shingle = plated && c.x(SQUARE) > tp.shingle_square_above && !c.small();
    let lip = lerp(tp.lip_min, tp.lip_max, c.x(SQUARE));
    let over = n.len * tp.skirt_overlap;
    let inner = tp.chassis;
    let section = |t: f32| {
        let (z, w, h) = body_section(c, n, t);
        // Forked bows hold their width out to the tips; only the height tapers.
        if fork && t < secs[prongs] { (z, body_section(c, n, secs[prongs]).1, h) } else { (z, w, h) }
    };
    let fork_gap = |w: f32| w * lerp(0.14, 0.28, c.x(SPREAD));
    let belly = lerp(1.0, tp.belly_tone, smoothstep(tp.belly_decay_from, tp.belly_decay_to, c.x(DECAY)));
    let mut parts = vec![];
    let mut solids = vec![];
    let mut push = |p: Part, solid: bool, parts: &mut Vec<Part>| {
        if solid {
            solids.push(Solid::of(&p.shape));
        }
        parts.push(p);
    };
    let last_seg = secs.len() - 2;

    // The chassis, segment by segment: one continuous dark core under the
    // plates (between the prongs of a fork, a thin cross-deck with daylight
    // above and below it), or, in the bare segment, a truss bay.
    // DECISION chassis-ends-inset [deliberate]: Where the chassis ends (bow, stern, either side of a truss bay) its end cap sits 0.4% of the body's length (tweak: shipgen.plating.cap_inset) inside the armour's, never in the same plane; where the cross-section changes, only the later segment's cap is inset, so the two overlap slightly rather than leave a gap (and the truss bay's longerons run on into the chassis).
    //   why: coplanar caps z-fought (visibly on stations, whose bodies are 170 m long).
    let drawn = |i: usize| plated && !(fork && i < prongs && i == 0) && bare != Some(i);
    let pronged_at = |i: usize| fork && i < prongs;
    let inset = n.len * tp.cap_inset;
    for i in 0..=last_seg {
        let (t0, t1) = (secs[i], secs[i + 1]);
        let ((z0, w0, h0), (z1, w1, h1)) = (section(t0), section(t1));
        let pronged = fork && i < prongs;
        if !plated || (pronged && i == 0) {
            continue;
        }
        if bare == Some(i) {
            // The bay's longerons run on into the chassis either side (whose
            // caps are inset), so the truss is joined to it.
            parts.extend(truss_bay(c, n, (t0, z0 - inset * tr.overlap, w0, h0), (t1, z1 + inset * tr.overlap, w1, h1)));
            continue;
        }
        let joined = |j: usize| drawn(j) && pronged_at(j) == pronged;
        let z0 = if i > 0 && joined(i - 1) { z0 } else { z0 + inset };
        // Where a different chassis follows, only its start cap is inset: the
        // two overlap a little instead of leaving daylight between them.
        let z1 = if i < last_seg && drawn(i + 1) { z1 } else { z1 - inset };
        let (kw, kh) = if pronged { ((fork_gap(w0) * 2.4 / w0).min(inner), 0.32) } else { (inner, inner) };
        let chassis = part(loft(&[(outline(t0, w0 * kw, h0 * kh), z0), (outline(t1, w1 * kw, h1 * kh), z1)]), c.pal.second).sharp();
        push(chassis, false, &mut parts);
        // Ribs bracing the waist trench (and the spine's), in bare metal.
        if !pronged && i > 0 && i < last_seg {
            let ribs = tp.ribs + (c.x(DETAIL) > tp.extra_rib_above) as usize;
            for r in 0..ribs {
                let f = (r as f32 + 1.0) / (ribs as f32 + 1.0);
                let (t, z) = (lerp(t0, t1, f), lerp(z0, z1, f));
                let (w, h) = (lerp(w0, w1, f) * tp.rib_inset, lerp(h0, h1, f) * tp.rib_inset);
                let o = outline(t, w, h);
                let d = h * waist * 0.5;
                let band = clip(&clip(&o, vec2(0.0, 1.0), -d), vec2(0.0, -1.0), -d);
                let th = n.len * tp.rib_thickness;
                if band.len() >= 3 {
                    parts.push(part(loft(&[(band.clone(), z - th), (band, z + th)]), c.pal.metal).sharp());
                }
                if spine {
                    let dx = w * waist * tp.spine_width;
                    let ridge = clip(&clip(&clip(&o, vec2(1.0, 0.0), -dx), vec2(-1.0, 0.0), -dx), vec2(0.0, 1.0), 0.0);
                    if ridge.len() >= 3 {
                        // A touch thicker than the band it crosses, so their faces never share a plane.
                        parts.push(part(loft(&[(ridge.clone(), z - th * tp.spine_rib_thicker), (ridge, z + th * tp.spine_rib_thicker)]), c.pal.metal).sharp());
                    }
                }
            }
        }
    }

    // Where the long shells meet: at the neck, once more on detailed hulls,
    // where the prongs end, and either side of the truss bay.
    let neck = lerp(c.tw.taper.neck_at_low_bulge, c.tw.taper.neck_at_high_bulge, c.x(BULGE));
    let near = |x: f32| (2..=4).min_by(|&a, &b| (secs[a] - x).abs().total_cmp(&(secs[b] - x).abs())).unwrap();
    let mut breaks: Vec<usize> = vec![near(neck)];
    if plated && c.x(DETAIL) > tp.second_break_above {
        breaks.push(if near(neck) <= 3 { 5 } else { 2 });
    }
    if fork {
        breaks.push(prongs);
    }
    if let Some(b) = bare {
        breaks.extend([b, b + 1]);
    }
    breaks.sort_unstable();
    breaks.dedup();
    let mut bounds = vec![0];
    bounds.extend(breaks.iter().copied().filter(|&b| b > 0 && b <= last_seg));
    bounds.push(last_seg + 1);

    for g in 0..bounds.len() - 1 {
        let (i0, i1) = (bounds[g], bounds[g + 1]);
        if bare == Some(i0) {
            continue;
        }
        let first = i0 == 0;
        let last = i1 == last_seg + 1;
        let pronged = fork && i1 <= prongs;
        // Ring by ring: (t, z, scale). Shingled shells end in a flared skirt
        // over the next; parted ones stop short of a trench.
        let mut rings: Vec<(f32, f32, f32)> = (i0..=i1).map(|k| (secs[k], section(secs[k]).0, 1.0)).collect();
        let skirt = shingle && !last && bare != Some(i1);
        if !first && !(shingle && bare != Some(i0 - 1)) {
            rings[0].1 += gap;
        }
        if skirt {
            let (t, z) = (secs[i1], section(secs[i1]).0);
            let z2 = z + over;
            let w2 = section(t_of(z2)).1.max(section(t).1);
            let k2 = w2 / section(t).1.max(1e-4);
            rings.last_mut().unwrap().2 = lip;
            rings.push((t_of(z2), z2, lip * k2));
        } else if !last {
            rings.last_mut().unwrap().1 -= gap;
        }
        // Split each ring the same way so the pieces line up.
        let pieces = |t: f32, k: f32| -> Vec<(Vec<Vec2>, bool)> {
            let (_, w, h) = section(t);
            let (w, h) = (w * k, h * k);
            let o = outline(t, w, h);
            let halves: Vec<Vec<Vec2>> = if pronged { [1.0, -1.0].iter().map(|&x| clip(&o, vec2(x, 0.0), fork_gap(w / k))).collect() } else { vec![o] };
            let mut out = vec![];
            for o in halves {
                if !plated {
                    out.push((o, true));
                    continue;
                }
                for up in [1.0, -1.0] {
                    let side = clip(&o, vec2(0.0, up), h * waist * 0.5);
                    if spine && up > 0.0 && !pronged {
                        for x in [1.0, -1.0] {
                            out.push((clip(&side, vec2(x, 0.0), w * waist * tp.spine_width), true));
                        }
                    } else {
                        out.push((side, up > 0.0));
                    }
                }
            }
            out
        };
        let split: Vec<Vec<(Vec<Vec2>, bool)>> = rings.iter().map(|&(t, _, k)| pieces(t, k)).collect();
        let windows = big && c.crewed && (i0..i1).any(|k| (2..=4).contains(&k));
        for j in 0..split[0].len() {
            let ring_j: Vec<(Vec<Vec2>, f32)> = split.iter().zip(&rings).filter(|(sp, _)| sp[j].0.len() >= 3).map(|(sp, r)| (sp[j].0.clone(), r.1)).collect();
            if ring_j.len() < 2 {
                continue;
            }
            let top = split[0][j].1;
            let p = part(loft(&ring_j), c.pal.hull).tone(if top || !plated { 1.0 } else { belly });
            let p = if first && !stripe {
                // A collar in the trim colour just behind the bow...
                p.layer(Layer::paint(n.f).band(tm.collar_from, tm.collar_to))
            } else if windows && top {
                // ...a deck of small windows just above the waist...
                p.layer(
                    Layer::windows(n.u)
                        .facing(Facing::Side)
                        .band(tm.deck_from, tm.deck_to)
                        .rows(1 + (n.hgt > c.scale * tm.two_rows_above) as u32)
                        .pitch(c.window_pitch())
                        .glow(tm.deck_glow)
                        .win_style(c.hull_window_style())
                        .win_tint(c.window_tint())
                        .seed(n.o.length() + g as f32),
                )
            } else if core && c.small() && top && !first && (c.role == Role::Courier || c.x(DETAIL) > 0.5) {
                // Sparse aft cabin viewport slits integrated cleanly into the hull flank
                // (2-3 purposeful viewports, not a dense airliner row).
                p.layer(
                    Layer::windows(n.u)
                        .facing(Facing::Side)
                        .band(0.32, 0.54)
                        .rows(1)
                        .pitch((c.scale * 0.068).max(0.45))
                        .glow(1.35)
                        .win_style(WindowStyle::Slit)
                        .win_tint(c.window_tint())
                        .seed(n.o.length() + g as f32 + 17.0),
                )
            } else if stripe && top && !first {
                // ...or a racing stripe along the upper flank.
                p.layer(Layer::paint(n.u).facing(Facing::Side).band(tm.stripe_from, tm.stripe_to))
            } else {
                p
            };
            push(p, true, &mut parts);
        }
    }
    // A keel under deep cores: a stepped armoured fin along the belly.
    if ship_core && c.x(FLAT) > 0.62 && !c.small() && !fork {
        let solids_now: Vec<Solid> = parts.iter().filter(|p| p.mat == c.pal.hull).map(|p| Solid::of(&p.shape)).collect();
        let belly = |t: f32| {
            let (z, _, _) = body_section(c, n, t);
            cast(&solids_now, n.at(vec3(0.0, sheer(c, n, t), z)), -n.u)
        };
        let (_, w, h) = body_section(c, n, 0.5);
        let depth = h * lerp(0.24, 0.42, c.x(SQUARE));
        let (a, b) = (belly(0.22) + n.u * h * 0.05, belly(0.86) + n.u * h * 0.05);
        let (ta, tb) = (a.lerp(b, 0.25) - n.u * depth, b - n.u * depth * 0.8);
        parts.push(part(blade(&c.tw.blades, a, b, ta, tb, w * 0.1), c.pal.hull).layer(Layer::paint(-n.u).band(0.8, 1.0)));
        parts.push(part(blade(&c.tw.blades, a.lerp(b, 0.1), b, a.lerp(b, 0.3) - n.u * depth * 0.45, b - n.u * depth * 0.4, w * 0.14), c.pal.second).sharp());
    }
    (parts, solids)
}

/// An open bay between two sections (t, z, w, h): four longerons, X-braced
/// on every side, round one or two long tanks (side by side on wide hulls).
/// The tanks are soft-shaded machinery, so detail clusters on them.
fn truss_bay(c: &Ctx, n: &Node, a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> Vec<Part> {
    let tr = &c.tw.truss;
    let k = tr.spread;
    let corner = |s: (f32, f32, f32, f32), x: f32, y: f32| on_body(c, n, s.0, vec2(x * s.2 * k, y * s.3 * k), s.1);
    let r = (a.2.min(a.3) * tr.longeron).max(c.scale * tr.longeron_min);
    let mut out = vec![];
    let cs = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    for (x, y) in cs {
        out.push(part(beam(corner(a, x, y), corner(b, x, y), r), c.pal.second).sharp());
    }
    for i in 0..4 {
        let ((x0, y0), (x1, y1)) = (cs[i], cs[(i + 1) % 4]);
        out.push(part(beam(corner(a, x0, y0), corner(b, x1, y1), r * tr.brace), c.pal.metal).sharp());
        out.push(part(beam(corner(a, x1, y1), corner(b, x0, y0), r * tr.brace), c.pal.metal).sharp());
    }
    let wide = a.2 > a.3 * tr.wide_ratio;
    let tanks: &[f32] = if wide { &[-tr.tank_offset, tr.tank_offset] } else { &[0.0] };
    let rad = if wide { (a.2 * k * 0.5).min(a.3 * k) } else { a.2.min(a.3) * k } * tr.tank_fill;
    let len = (b.1 - a.1).abs() * tr.tank_length;
    for &x in tanks {
        let mid = on_body(c, n, (a.0 + b.0) * 0.5, vec2(x * a.2 * k, 0.0), (a.1 + b.1) * 0.5);
        let q = Quat::from_rotation_arc(Vec3::Z, n.f);
        out.push(part(Shape::cylinder(tr.tank_sides, rad, len).rotate(q).at(mid), c.pal.second).soft());
        for e in [-0.5, 0.5] {
            out.push(part(Shape::cylinder(tr.tank_sides, rad * tr.cap_radius, len * tr.cap_length).rotate(q).at(mid + n.f * len * e * tr.cap_at), c.pal.metal).sharp());
        }
    }
    out
}

// DECISION blade-shape [deliberate]: Blades are slender fins with a trim tip, seated in a fairing of structural material. Low sweep genes sweep them forward like pincers. On blade-heavy genomes side blades crank at an elbow into a gull (up) or inverted gull (down), with a knuckle over the joint.
/// A blade from its root out to the tip, chord running aft, tip in trim,
/// seated in a fairing of the structural material. Low sweep genes sweep it
/// forward like a pincer; on blade-heavy genomes a side blade cranks at an
/// elbow partway out (up into a gull or down), the joint in a knuckle.
fn blade_part(c: &Ctx, n: &Node) -> (Vec<Part>, Vec3, (Vec3, Vec3)) {
    // The chord runs aft along the ship (down, on a station), square to the span.
    let back = if c.station { Vec3::NEG_Y } else { Vec3::Z };
    let aft = (back - n.f * back.dot(n.f)).normalize_or_zero();
    let aft = if aft == Vec3::ZERO { n.right() } else { aft };
    let root = n.o - n.f * n.len * 0.5;
    let bt = &c.tw.blades;
    let sweep = n.len * lerp(bt.sweep_min, bt.sweep_max, c.x(SWEEP));
    let tip_chord = lerp(bt.tip_chord_min, bt.tip_chord_max, c.x(TAIL));
    let a = root - aft * n.wid * 0.5;
    let b = root + aft * n.wid * 0.5;
    let ta = root + n.f * n.len + aft * (sweep - n.wid * tip_chord * 0.5);
    let tb = ta + aft * n.wid * tip_chord;
    let side = !c.station && n.f.y.abs() < 0.6;
    let crank = if side && n.len > n.wid * 0.7 { smoothstep(0.55, 0.88, c.x(SPLAY)) } else { 0.0 };
    let wing = |a: Vec3, b: Vec3, ta: Vec3, tb: Vec3, th: f32, band: Option<(f32, f32)>| {
        let p = part(blade(&c.tw.blades, a, b, ta, tb, th), c.pal.hull);
        let p = match band {
            Some((lo, hi)) if c.station => p.layer(Layer::paint(n.f).band(lo, hi)),
            _ => p,
        };
        if c.x(ROUND) > c.tw.smooth_above { p.soft() } else { p }
    };
    let mut out = vec![];
    let tip = if crank > 0.0 {
        // Bend the outer panel about the chord line at the elbow.
        let k = 0.5;
        let (ea, eb) = (a.lerp(ta, k), b.lerp(tb, k));
        let angle = crank * 0.42 * if c.x(FLAT) > 0.5 { 1.0 } else { -1.0 } * n.f.x.signum();
        let q = Quat::from_axis_angle((eb - ea).normalize_or_zero(), angle);
        let bend = |p: Vec3| ea + q * (p - ea);
        let (ta2, tb2) = (bend(ta), bend(tb));
        out.push(wing(a, b, ea, eb, n.hgt * 0.6, None));
        out.push(wing(ea, eb, ta2, tb2, n.hgt * 0.6 * 0.6, Some((0.72, 1.0))));
        // The knuckle: a sleek metallic joint collar over the wing elbow.
        let (ka, kb) = (ea - aft * n.wid * 0.03, eb + aft * n.wid * 0.02);
        let span = (ta - a).normalize_or_zero() * n.len * 0.032;
        out.push(part(blade(&c.tw.blades, ka - span, kb - span, ka + span, kb + span, n.hgt * 0.72), c.pal.hull).sharp());
        let (elbow, end) = ((ea + eb) * 0.5, (ta2 + tb2) * 0.5);
        (end + n.f * n.hgt, (elbow.lerp(end, (0.92 - k) / (1.0 - k)), (end - elbow).normalize_or(n.f)))
    } else {
        out.push(wing(a, b, ta, tb, n.hgt * bt.thickness, Some((bt.tip_band, 1.0))));
        let (start, end) = ((a + b) * 0.5, (ta + tb) * 0.5);
        (end + n.f * n.hgt, (start.lerp(end, bt.perch), (end - start).normalize_or(n.f)))
    };
    let (tip, perch) = tip;
    // The root strake / shoulder fairing: sleek low-profile root blend into the fuselage.
    let reach = bt.fairing_reach;
    let fa = a - aft * n.wid * bt.fairing_lead - n.f * n.len * bt.fairing_sink;
    let fb = b + aft * n.wid * bt.fairing_trail - n.f * n.len * bt.fairing_sink;
    let (fta, ftb) = (a.lerp(ta, reach), b.lerp(tb, reach));
    out.push(part(blade(bt, fa, fb, fta - aft * n.wid * bt.fairing_tip_lead, ftb, n.hgt * bt.fairing_thickness), c.pal.hull).sharp());
    // Canted wingtip stabilizer / winglet on swept angular primary wings.
    if !c.station && side && n.depth == 1 && crank == 0.0 && c.x(ROUND) < 0.5 && c.x(SWEEP) > 0.35 && n.len > c.scale * 0.18 {
        let up_dir = (Vec3::Y * if c.x(FLAT) > 0.5 { 1.0 } else { -1.0 } + n.f * 0.3).normalize();
        let wl = (n.len * 0.24).min(n.wid * 0.65);
        let wta = ta + up_dir * wl + aft * (wl * 0.35);
        let wtb = tb + up_dir * wl * 0.85 + aft * (wl * 0.12);
        out.push(part(blade(&c.tw.blades, ta, tb, wta, wtb, n.hgt * 0.45), c.pal.hull).sharp());
    }
    (out, tip, perch)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Nozzle {
    /// Wide elongated rectangular slot duct with diffuser vanes (EVE Caldari/Minmatar style).
    Slot,
    /// Elongated smooth elliptical/oval thruster bell.
    Oval,
    /// Classic sculpted round rocket bell.
    Bell,
    /// Chamfered hexagonal armoured nozzle.
    Hex,
    /// Axis-aligned rectangular armoured duct with vectoring vanes (never rotated 45°).
    Box,
}

fn nozzle_style(c: &Ctx, core: bool) -> Nozzle {
    let pick = (c.rng.fork(41).next_u64().0 % 10) as usize;
    if c.x(ROUND) > 0.52 {
        match pick % 3 {
            0 => Nozzle::Oval,
            _ => Nozzle::Bell,
        }
    } else if c.small() && core {
        // Small ships get rich thruster variety including elongated EVE-style slots and ovals.
        match pick % 5 {
            0 => Nozzle::Slot,
            1 => Nozzle::Oval,
            2 => Nozzle::Bell,
            3 => Nozzle::Hex,
            _ => Nozzle::Box,
        }
    } else if c.x(SQUARE) > 0.62 {
        match pick % 3 {
            0 => Nozzle::Slot,
            1 => Nozzle::Box,
            _ => Nozzle::Hex,
        }
    } else {
        match pick % 4 {
            0 => Nozzle::Bell,
            1 => Nozzle::Hex,
            2 => Nozzle::Oval,
            _ => Nozzle::Slot,
        }
    }
}

// DECISION engine-style [deliberate]: Engines come in five architectures (elongated slot ducts, elongated oval bells, round bells, hexagonal armoured nozzles, and axis-aligned box ducts), set into a structural aft block with recessed glowing cores.
/// Engines on the aft cap of a body: varied thruster architectures (elongated
/// slots, ovals, round bells, hex ducts, axis-aligned boxes) seated in an aft
/// structural block with recessed plasma cores.
fn engines(c: &Ctx, n: &Node, count: usize) -> Piece {
    let (z, w, h) = body_section(c, n, 1.0);
    let (w, h) = (w.max(n.wid * 0.38), h.max(n.hgt * 0.38));
    let y = sheer(c, n, 1.0);
    let at_ = |p: Vec3| n.at(p + vec3(0.0, y, 0.0));
    let mut pc = Piece::default();
    let block = Shape::from_points(section_outline(c, w * 0.92, h * 0.92, 1.0).into_iter().flat_map(|p| [at_(vec3(p.x * 0.97, p.y * 0.97, z - n.len * 0.07)), at_(vec3(p.x * 0.9, p.y * 0.9, z + n.len * 0.05))]).collect::<Vec<_>>());
    pc.parts.push(part(block, c.pal.second));
    let style = nozzle_style(c, n.depth == 0);
    let wide = w >= h * 1.15;
    let aft = -n.f;
    let q = Quat::from_rotation_arc(Vec3::Z, aft);
    let r = if wide { (w / (count as f32 * 2.3)).min(h * 0.36) } else { (h / (count as f32 * 2.3)).min(w * 0.36) };
    let r = r.min(n.len * 0.14);

    match style {
        Nozzle::Slot => {
            // Elongated rectangular thruster slot (1 wide slot on small/single-engine ships,
            // or a pair of elongated slots).
            let slots = if count > 2 { 2 } else { 1 };
            let sw = if wide { (w * 0.78 / slots as f32).min(r * 4.2) } else { (w * 0.62).min(r * 2.2) };
            let sh = if wide { (h * 0.44).min(r * 1.35) } else { (h * 0.74 / slots as f32).min(r * 3.8) };
            let d = (sw.min(sh) * 0.95).max(r * 0.7);
            for i in 0..slots {
                let off = (i as f32 - (slots as f32 - 1.0) * 0.5) * (if wide { sw * 1.12 } else { sh * 1.12 });
                let at = at_(if wide { vec3(off, 0.0, z + n.len * 0.04) } else { vec3(0.0, off, z + n.len * 0.04) });
                let ch = sw.min(sh) * 0.16;
                pc.parts.push(part(Shape::chamfered(sw * 1.06, sh * 1.06, d * 0.42, ch).rotate(q).at(at + aft * d * 0.14), c.pal.second).sharp());
                pc.parts.push(part(Shape::chamfered(sw * 0.96, sh * 0.96, d * 0.85, ch * 0.9).taper(1.06).rotate(q).at(at + aft * d * 0.52), c.pal.second).sharp());
                pc.parts.push(part(Shape::cuboid(sw * 0.82, sh * 0.72, d * 0.16).rotate(q).at(at + aft * d * 0.84), DarkPlate).sharp());
                pc.parts.push(part(Shape::cuboid(sw * 0.74, sh * 0.58, d * 0.08).rotate(q).at(at + aft * d * 0.91), c.pal.engine));
                // Crisp metallic diffuser vanes across the elongated slot.
                let vanes = 2;
                for v in 0..vanes {
                    let f = (v as f32 + 1.0) / (vanes as f32 + 1.0) - 0.5;
                    let (vw, vh, dp) = if sw >= sh {
                        (sw * 0.04, sh * 0.76, n.right() * sw * 0.72 * f)
                    } else {
                        (sw * 0.76, sh * 0.04, n.u * sh * 0.72 * f)
                    };
                    pc.parts.push(part(Shape::cuboid(vw, vh, d * 0.36).rotate(q).at(at + aft * d * 0.82 + dp), c.pal.metal).sharp());
                }
                // Twin side-by-side plumes along the elongated slot so exhaust matches its width.
                let gr = sw.min(sh) * 0.64;
                let span = (sw - sh).abs() * 0.28;
                let dir = if sw >= sh { n.right() } else { n.u };
                for s in [-1.0, 1.0] {
                    pc.glows.push(glow(Engine, at + aft * d * 1.0 + dir * span * s, c.pal.engine_color, gr));
                }
            }
        }
        Nozzle::Oval => {
            // Smooth elongated elliptical thruster bells.
            let n_eng = count.min(2);
            let (sx, sy) = if wide { (1.55, 0.76) } else { (0.76, 1.55) };
            let rr = (r * 0.96).min(if wide { w / (n_eng as f32 * 2.1 * sx) } else { h / (n_eng as f32 * 2.1 * sy) });
            let scale = vec3(sx, sy, 1.0);
            for i in 0..n_eng {
                let off = (i as f32 - (n_eng as f32 - 1.0) * 0.5) * rr * 2.2 * if wide { sx } else { sy };
                let at = at_(if wide { vec3(off, 0.0, z + n.len * 0.04) } else { vec3(0.0, off, z + n.len * 0.04) });
                pc.parts.push(part(Shape::cylinder(16, rr * 1.08, rr * 0.34).scale(scale).rotate(q).at(at + aft * rr * 0.14), c.pal.second).soft());
                pc.parts.push(part(Shape::frustum(16, rr * 1.0, rr * 0.84, rr * 0.82).scale(scale).rotate(q).at(at + aft * rr * 0.52), c.pal.metal).soft());
                // Seat dark throat & glowing plasma core cleanly at the nozzle lip (outside the solid frustum).
                pc.parts.push(part(Shape::cylinder(16, rr * 0.74, rr * 0.10).scale(scale).rotate(q).at(at + aft * rr * 0.95), DarkPlate).sharp());
                pc.parts.push(part(Shape::cylinder(16, rr * 0.62, rr * 0.06).scale(scale).rotate(q).at(at + aft * rr * 1.01), c.pal.engine));
                let span = rr * (sx - sy).abs() * 0.32;
                let dir = if wide { n.right() } else { n.u };
                for s in [-1.0, 1.0] {
                    pc.glows.push(glow(Engine, at + aft * rr * 1.08 + dir * span * s, c.pal.engine_color, rr * 0.92));
                }
            }
        }
        Nozzle::Bell | Nozzle::Hex | Nozzle::Box => {
            let sides = match style {
                Nozzle::Box => 4,
                Nozzle::Hex => 6,
                _ => if r > 1.0 { 16 } else { 12 },
            };
            let rr = if style == Nozzle::Box { r * 1.04 } else { r };
            for i in 0..count {
                let off = (i as f32 - (count as f32 - 1.0) * 0.5) * r * 2.35;
                let at = at_(if wide { vec3(off, 0.0, z + n.len * 0.04) } else { vec3(0.0, off, z + n.len * 0.04) });
                // Structural mount collar seated into the engine block.
                pc.parts.push(part(Shape::cylinder(sides, rr * 1.06, r * 0.32).rotate(q).at(at + aft * r * 0.12), c.pal.second).sharp());
                // Converging thruster shroud (NOTE: frustum(4,..) is already axis-aligned, never rotated 45°!).
                let shroud_mat = if style == Nozzle::Bell { c.pal.metal } else { c.pal.second };
                let shroud = part(Shape::frustum(sides, rr * 0.98, rr * 0.82, r * 0.78).rotate(q).at(at + aft * r * 0.50), shroud_mat);
                pc.parts.push(if style == Nozzle::Bell { shroud.soft() } else { shroud.round(r * 0.07) });
                // Dark throat & glowing plasma core cleanly exposed at the nozzle mouth.
                pc.parts.push(part(Shape::cylinder(sides, rr * 0.72, r * 0.10).rotate(q).at(at + aft * r * 0.90), DarkPlate).sharp());
                pc.parts.push(part(Shape::cylinder(sides, rr * 0.58, r * 0.06).rotate(q).at(at + aft * r * 0.96), c.pal.engine));
                if style == Nozzle::Box {
                    for v in [-0.26, 0.26] {
                        let d = n.u * rr * 0.52 * v;
                        pc.parts.push(part(Shape::cuboid(rr * 1.15, r * 0.055, r * 0.22).rotate(q).at(at + aft * r * 0.94 + d), c.pal.metal).sharp());
                    }
                }
                pc.glows.push(glow(Engine, at + aft * r * 1.04, c.pal.engine_color, r * 1.08));
            }
        }
    }
    // Cowls: top and bottom over a row of engines, port and starboard over a stack.
    if n.len > c.scale * 0.32 && count > 1 && c.x(ROUND) <= 0.48 {
        let reach = r * 1.5;
        for side in [-1.0, 1.0] {
            let (p, th) = if wide { (vec3(0.0, side * (h * 0.46), 0.0), h * 0.08) } else { (vec3(side * (w * 0.46), 0.0, 0.0), w * 0.08) };
            let span = if wide { vec3(w * 0.44, 0.0, 0.0) } else { vec3(0.0, h * 0.44, 0.0) };
            let thick = if wide { vec3(0.0, th, 0.0) } else { vec3(th, 0.0, 0.0) };
            let pts: Vec<Vec3> = [z - n.len * 0.08, z + reach]
                .iter()
                .flat_map(|&zz| {
                    let k = if zz > z { 0.85 } else { 1.0 };
                    [p + span * k + thick, p + span * k - thick, p - span * k + thick, p - span * k - thick].map(|q| at_(q + vec3(0.0, 0.0, zz)))
                })
                .collect();
            pc.parts.push(part(Shape::from_points(pts), c.pal.hull));
        }
    }
    pc
}

// DECISION engine-count-by-role [default]: Fighters and couriers get 1 or 2 engines, gunships and miners 2, haulers 2 or 3, capitals 3 or 4, with a gene deciding the odd one.
fn engine_count(c: &Ctx) -> usize {
    match c.role {
        Role::Fighter | Role::Courier => 1 + (c.x(DETAIL) > 0.5) as usize,
        Role::Gunship | Role::Miner => 2,
        Role::Hauler => 2 + (c.x(SQUARE) > 0.5) as usize,
        Role::Capital => 3 + (c.x(DEPTH) > 0.5) as usize,
    }
}

/// One node and everything that grows from it.
fn grow(c: &Ctx, g: &mut Gen, n: Node, budget: &mut usize) -> Piece {
    let mut pc = Piece::default();
    pc.nodes.push(n);
    let core = n.depth == 0;
    // Where things perch on a blade: near its real tip (swept and cranked).
    let mut perch = (n.o + n.f * n.len * 0.42, n.f);
    let solids = match n.kind {
        Kind::Body => {
            let (parts, solids) = body(c, &n, core);
            pc.parts.extend(parts);
            // Bodies running fore-and-aft carry engines: the core and substantial aft-reaching nacelles
            // (skip forward pods whose exhaust would fire into wings or hull behind them).
            let aft_facing = !c.station && n.f.dot(Vec3::NEG_Z) > 0.9;
            let clear_aft = core || (n.depth == 1 && n.len > c.scale * 0.34 && n.o.z + n.len * 0.4 > c.scale * 0.05);
            if aft_facing && clear_aft {
                pc.add(engines(c, &n, if core { engine_count(c) } else { 1 }));
                // Forward intake collar on outboard engine nacelles so they read as propulsion pods.
                if !core {
                    let (z0, w0, h0) = body_section(c, &n, 0.06);
                    let front = n.at(vec3(0.0, 0.0, z0));
                    let q = Quat::from_rotation_arc(Vec3::Z, n.f);
                    let rad = w0.min(h0).max(n.wid * 0.24) * 0.46;
                    pc.parts.push(part(Shape::cylinder(8, rad * 1.12, n.len * 0.06).rotate(q).at(front), c.pal.second).sharp());
                    pc.parts.push(part(Shape::cylinder(8, rad * 0.86, n.len * 0.04).rotate(q).at(front + n.f * n.len * 0.025), Grille).sharp());
                }
            }
            solids
        }
        Kind::Blade => {
            let (ps, tip, on_tip) = blade_part(c, &n);
            perch = on_tip;
            // DECISION nav-lights [deliberate]: Main wingtips carry blinking nav lights, red to port and green to starboard.
            //   why: a real-world convention that makes scale and orientation readable at a glance.
            // Nav lights on the main wingtips only, red to port, green to starboard.
            let tn = &c.tw.nav_lights;
            if n.depth == 1 && n.len > c.scale * tn.span_above && tip.x.abs() > c.scale * tn.outboard_above {
                pc.glows.push(glow(Blink, tip, if tip.x < 0.0 { vec3(1.0, 0.2, 0.18) } else { vec3(0.2, 1.0, 0.4) }, tn.radius * (c.scale / tn.reference).max(1.0).sqrt()));
            }
            let s = Solid::of(&ps[0].shape);
            pc.parts.extend(ps);
            vec![s]
        }
    };
    // DECISION growth-limits [default]: Ships keep a single clean architectural tier (depth 1) so sub-components never stack or collide; stations grow deeper.
    let tg = &c.tw.growth;
    let max_depth = if c.station { tg.depth + (c.x(DEPTH) > tg.deeper_above) as u8 } else { 1 };
    // Wings and fins on ships always end clean: never jam pods onto wingtips.
    let clean_end = n.kind == Kind::Blade && !c.station;
    if n.depth >= max_depth || *budget == 0 || clean_end {
        return pc;
    }
    // DECISION branch-sites [inferred]: The branch gene sets how many things grow off a body, thinning by 50% each level down (tweak: shipgen.growth.thinning). The core always grows at least one.
    let base = (c.x(BRANCH) * tg.sites_per_branch + 0.5).floor();
    let sites = if n.kind == Kind::Blade {
        1
    } else if !c.station {
        // Ships get 1 primary lateral pair (wings or nacelles), plus at most 1 well-separated secondary feature on larger/branched hulls.
        if c.x(BRANCH) > 0.58 && !c.small() { 2 } else { 1 }
    } else {
        (base * (1.0 - tg.thinning * n.depth as f32)).round().max(if core { 1.0 } else { 0.0 }) as usize
    };
    let radial = core && c.x(SYM) > c.tw.radial_above;
    let fold = if radial { tg.folds + (c.x(SYM) > tg.extra_fold_above) as usize + c.station as usize * tg.station_folds } else { 2 };
    let sites = if radial && !c.station { 1 } else { sites };
    let primary_blade = g.f32() < c.x(SPLAY).powf(tg.blade_chance_power);
    for s in 0..sites {
        if *budget == 0 {
            break;
        }
        // Well-separated longitudinal stations so primary wings/nacelles and secondary fins never overlap.
        let t = match n.kind {
            Kind::Body if !c.station && s == 0 => lerp(0.46, 0.72, c.x(SWEEP)),
            Kind::Body if !c.station => if primary_blade { 0.24 } else { lerp(0.68, 0.82, c.x(SWEEP)) },
            Kind::Body => lerp(tg.site_from, tg.site_to, (g.f32() * tg.site_jitter + c.x(SWEEP) * tg.site_sweep).clamp(0.0, 1.0)),
            Kind::Blade => 0.92,
        };
        let theta = if radial {
            let phase = if fold == 3 { FRAC_PI_2 } else if fold == 4 { PI * 0.25 } else { 0.0 };
            phase + s as f32 * (PI / fold as f32)
        } else if !c.station && core && s == 0 {
            *g.pick(&[0.0, 0.0, 0.0, 0.14, -0.14])
        } else if !c.station && core {
            // Secondary site on a ship: clean ventral fin or forward canards, never overlapping primary wings.
            if primary_blade { 0.0 } else { -FRAC_PI_2 }
        } else {
            *g.pick(&[0.0, 0.0, tg.tilt, -tg.tilt, FRAC_PI_2, -FRAC_PI_2])
        };
        let on_plane = !radial && (theta.abs() - FRAC_PI_2).abs() < 0.01;
        let is_blade = if !c.station && core {
            if s == 0 { primary_blade } else { true }
        } else {
            g.f32() < c.x(SPLAY).powf(tg.blade_chance_power) && n.kind == Kind::Body
        };
        let (centre, out) = match n.kind {
            Kind::Body => {
                let (z, _, _) = body_section(c, &n, t);
                let o = n.at(vec3(0.0, sheer(c, &n, t), z));
                let d = (n.right() * theta.cos() + n.u * theta.sin()).normalize();
                (cast(&solids, o, d), d)
            }
            // DECISION tip-perches [deliberate]: Pods on a blade sit at 92% of its real span (tweak: shipgen.blades.perch), following its sweep and any crank, not where an unswept blade's tip would be.
            //   why: on swept wings the old spot was well ahead of the wing, so tip pods floated free of it.
            Kind::Blade => perch,
        };
        let decay = lerp(tg.decay_min, tg.decay_max, c.x(DECAY)) * g.range(tg.decay_jitter_min, tg.decay_jitter_max);
        let child = if is_blade {
            // DECISION blade-proportions [inferred]: Blade span scales with the body (its height for dorsal and ventral blades, its width for side ones) and the decay gene. Small ships get 1.4x longer spans.
            //   why: fighters read better with prominent wings.
            // Dorsal and ventral fins stay sleek and compact; side wings scale cleanly with width.
            let vertical = out.dot(n.u).abs() > 0.7;
            let bt = &c.tw.blades;
            let reach = if vertical { n.hgt.min(n.wid) * bt.vertical_reach } else { n.wid.max(n.hgt) * if radial { bt.radial_reach } else { 1.0 } };
            let min_span = if core && !vertical && !c.station { n.wid * if c.small() { 0.82 } else { 0.52 } } else { 0.0 };
            let span = (reach * lerp(bt.span_min, bt.span_max, c.x(DECAY)) * g.range(bt.span_jitter_min, bt.span_jitter_max) * if c.small() && !vertical { 1.42 } else { 1.0 }).max(min_span);
            let chord = (n.len * decay * lerp(bt.chord_min, bt.chord_max, 1.0 - c.x(SWEEP) * bt.chord_sweep)).min(span * bt.chord_max_of_span);
            let thick = chord * lerp(bt.thick_min, bt.thick_max, c.x(SQUARE));
            let u = n.f.cross(out).normalize_or_zero();
            let u = if u == Vec3::ZERO { n.u } else if u.dot(n.u) < 0.0 { -u } else { u };
            Node { o: centre - out * n.wid * bt.root_sink + out * span * 0.5, f: out, u, len: span, wid: chord, hgt: thick, kind: Kind::Blade, depth: n.depth + 1 }
        } else {
            // DECISION pods-parallel [deliberate]: Pods always run parallel to the ship. On spread genomes they stand off the hull, joined by a pylon.
            // Pods run parallel to the ship; blade tips carry compact, muscular pods (never skinny needles).
            let ship_f = if c.station { Vec3::Y } else { Vec3::NEG_Z };
            let tp = &c.tw.pods;
            let len = if n.kind == Kind::Blade { (n.wid * tp.tip_length).min(c.scale * tp.tip_length_max) } else { (n.len * decay).max(if core && s == 0 && !c.station { n.len * 0.42 } else { 0.0 }) };
            let elong = lerp(tp.elong_min, tp.elong_max, c.x(ELONG));
            let wid = (len / elong * g.range(tp.width_jitter_min, tp.width_jitter_max)).min(if n.kind == Kind::Blade { n.hgt * tp.tip_width_max } else { n.wid * tp.width_max });
            let hgt = wid * lerp(tp.flat_min, tp.flat_max, c.x(FLAT));
            let min_stand = if core && s == 0 && !c.station { n.wid * if c.small() { 0.30 } else { 0.22 } } else { 0.0 };
            let stand = if n.kind == Kind::Blade {
                0.0
            } else if c.x(SPREAD) > tp.stand_above {
                ((c.x(SPREAD) - tp.stand_from) * n.wid.max(n.hgt) * tp.stand).max(min_stand)
            } else {
                min_stand
            };
            let r = if out.dot(n.u).abs() > 0.7 { hgt } else { wid } * 0.5;
            // DECISION mandibles [deliberate]: On low-sweep cores, forward pods thrust out past the bow like mandibles, toed in slightly.
            // Low-sweep cores thrust their forward pods out past the bow
            // like mandibles, toed in a touch.
            let mandible = core && !c.station && n.kind == Kind::Body && c.x(SWEEP) < 0.35 && t < 0.55 && out.y.abs() < 0.7;
            let (len, shift) = if mandible { (len * 1.15, ship_f * n.len * (0.35 - c.x(SWEEP)) * 0.9) } else { (len, -ship_f * n.len * c.x(SWEEP) * tp.sweep_shift) };
            let up = if c.station { Vec3::Z } else { Vec3::Y };
            let f = if mandible { Quat::from_axis_angle(up, 0.06 * out.x.signum()) * ship_f } else { ship_f };
            let depth = if n.kind == Kind::Blade { max_depth } else { n.depth + 1 };
            Node { o: centre + out * (r * tp.seat + stand) + shift, f, u: up, len, wid, hgt, kind: Kind::Body, depth }
        };
        *budget = budget.saturating_sub(if radial { fold } else if on_plane { 1 } else { 2 });
        let mut sub = grow(c, g, child, budget);
        // DECISION pylons [deliberate]: Children that stand off the hull are held by one deep, tapered web of structure, its root chord longer than its tip.
        // A pylon to children that stand off the hull: one deep, tapered web
        // in the structural material, its root chord longer than its tip.
        // DECISION pylon-on-any-gap [deliberate]: A pod gets a pylon whenever its near side stands clear of the surface it grows from, however small the gap.
        //   why: pods that stood off by less than about one pod width used to get no pylon and floated beside the hull.
        if child.kind == Kind::Body {
            let tp = &c.tw.pylons;
            let foot = centre - out * c.scale * tp.foot_sink;
            let head = child.o - out * child.wid.min(child.hgt) * tp.head_sink;
            let reach = if out.dot(child.u).abs() > 0.7 { child.hgt } else { child.wid } * 0.5;
            let gap = (child.o - centre).dot(out) - reach;
            if gap > -reach * tp.gap_tolerance || foot.distance(head) > child.wid * tp.reach_above {
                let along = child.f * child.len * 0.5;
                let thick = (child.wid.min(child.hgt) * tp.thickness).max(c.scale * tp.thickness_min);
                let web = blade(&c.tw.blades, foot - along * tp.root_fore, foot + along * tp.root_aft, head - along * tp.tip_fore, head + along * tp.tip_aft, thick);
                sub.parts.push(part(web, c.pal.second).sharp());
            }
        }
        // DECISION symmetry [deliberate]: Hulls are mirror-symmetric, or radially symmetric (3 to 5 fold) when the symmetry gene is above 0.62 (tweak: shipgen.radial_above, shipgen.growth.folds).
        // Symmetry: radial copies round the core, or a mirror image.
        if radial {
            for k in 0..fold {
                let q = Quat::from_axis_angle(n.f, TAU * k as f32 / fold as f32);
                pc.add(sub.rotate(q, n.o));
            }
        } else if on_plane || n.o.x.abs() > 1e-3 {
            pc.add(sub);
        } else {
            // DECISION lopsided-never-core [deliberate]: Asymmetric genomes sometimes leave off a mirror image, but never on the core.
            //   why: a missing main wing reads as damage.
            // Lopsided builders sometimes leave the mirror image off, but
            // never on the core: a missing main wing reads as damage.
            let lopsided = g.f32() < c.x(ASYM).powi(2) * tg.lopsided && !core;
            let mirror = sub.mirror();
            pc.add(sub);
            if !lopsided {
                pc.add(mirror);
            }
        }
    }
    pc
}

// ---- dressing ------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Gun {
    Dome,
    Box,
    Wedge,
}

/// A turret on a surface facing `up` (+1 top, -1 belly): seated on an armoured
/// barbette ring so it looks bolted into a weapon deck rather than floating.
fn turret(c: &Ctx, style: Gun, at: Vec3, up: f32, r: f32) -> Vec<Part> {
    let barbette = part(Shape::cylinder(8, r * 1.12, r * 0.28).rot_x(FRAC_PI_2).at(at + vec3(0.0, up * r * 0.06, 0.0)), DarkPlate).sharp();
    let base = match style {
        Gun::Dome => part(Shape::sphere(24, r).scale(vec3(1.0, 0.55, 1.0)).at(at + vec3(0.0, up * r * 0.14, 0.0)), c.pal.second).smooth(),
        Gun::Box => part(Shape::chamfered(r * 1.65, r * 0.85, r * 1.9, r * 0.24).at(at + vec3(0.0, up * r * 0.42, 0.0)), c.pal.second),
        Gun::Wedge => part(Shape::wedge(r * 1.75, r * 0.78, r * 2.15, r * 0.28).at(at + vec3(0.0, up * r * 0.36, 0.0)), c.pal.second).sharp(),
    };
    let y = at.y + up * r * 0.44;
    let len = r * 2.6;
    let barrels = (0..2).map(|b| part(Shape::cylinder(6, r * 0.12, len).at_xyz(at.x + (b as f32 - 0.5) * r * 0.52, y, at.z - len * 0.52), c.pal.metal).sharp());
    [barbette, base].into_iter().chain(barrels).collect()
}

/// A short glazed loft in the hull's own section: a canopy or a bridge
/// citadel, sitting on `at` and running aft `len`.
fn canopy(c: &Ctx, core: &Node, at: Vec3, w: f32, h: f32, len: f32, mat: Mat) -> Part {
    let o = section_outline(c, w, h, 0.5);
    let rings = [(0.0, 0.25, 0.3), (0.4, 1.0, 1.0), (1.0, 0.75, 0.7)];
    let pts: Vec<Vec3> = rings.iter().flat_map(|&(t, sw, sh)| o.iter().map(move |p| (t, sw, sh, *p))).map(|(t, sw, sh, p)| at + core.right() * p.x * sw + core.u * (p.y * sh + h * 0.12) - core.f * (t - 0.4) * len).collect();
    part(Shape::from_points(pts), mat)
}

/// Cockpit or bridge, guns, a ring, mining gear — seated on the actual emergent hull solids.
fn dress(c: &Ctx, core: &Node, pc: &mut Piece) {
    let core_parts: Vec<Solid> = pc.parts.iter().filter(|p| p.mat == c.pal.hull).map(|p| Solid::of(&p.shape)).collect();
    let hit = |t: f32, x: f32, up: f32| -> Option<Vec3> {
        let (z, _, _) = body_section(c, core, t);
        let o = core.at(vec3(x, sheer(c, core, t), z));
        let dir = core.u * up;
        core_parts.iter().filter_map(|s| s.exit(o, dir)).reduce(f32::max).map(|d| o + dir * d)
    };
    let top = |t: f32, x: f32, up: f32| {
        let (z, _, _) = body_section(c, core, t);
        cast(&core_parts, core.at(vec3(x, sheer(c, core, t), z)), core.u * up)
    };
    let l = c.scale;
    let wtint = c.window_tint();
    let bilateral = !c.station && c.x(SYM) <= 0.62;
    // DECISION cockpit-or-bridge [deliberate]: Fighters and couriers get a cockpit matching their hull's character (armoured Rifter-style slit visor, multi-pane fighter canopy, or sleek glass blister) plus secondary cheek/cabin/nose windows in multiple places. Larger ships get a terraced command bridge plus prow/flank viewports.
    if c.small() {
        let t_cockpit = lerp(0.24, 0.34, c.x(SWEEP) * 0.5);
        let at = top(t_cockpit, 0.0, 1.0);
        let (_, w, h) = body_section(c, core, t_cockpit);
        let (cw, ch) = ((w * 0.52).min(l * 0.16), (h * 0.58).min(l * 0.095));
        let clen = l * lerp(0.24, 0.34, 1.0 - c.x(SQUARE) * 0.4);
        let armored_slit = c.x(SQUARE) > 0.54 || matches!(c.ethos, Ethos::Industrial | Ethos::Pirate);
        let bubble = !armored_slit && c.x(ROUND) > 0.52;
        if armored_slit {
            // Low-slung armoured Rifter-style cockpit: sloped armoured fairing, recessed glowing
            // slit visor, and a tight overhanging armoured brow (never a tall boxy brick).
            pc.parts.push(canopy(c, core, at - core.u * ch * 0.22, cw * 1.12, ch * 0.62, clen * 0.98, c.pal.hull).sharp());
            let visor = canopy(c, core, at + core.u * ch * 0.06 + core.f * clen * 0.04, cw * 0.96, ch * 0.58, clen * 0.68, c.pal.second)
                .sharp()
                .layer(
                    Layer::windows(core.u)
                        .facing(Facing::Any)
                        .band(0.24, 0.78)
                        .rows(1)
                        .pitch((cw * 0.34).max(0.14))
                        .glow(1.75)
                        .win_style(WindowStyle::Slit)
                        .win_tint(wtint)
                        .seed(l + 3.0),
                );
            pc.parts.push(visor);
            // Tight armoured brow cap.
            pc.parts.push(canopy(c, core, at + core.u * ch * 0.36 - core.f * clen * 0.04, cw * 0.92, ch * 0.24, clen * 0.76, c.pal.second).sharp());
        } else if bubble {
            // Sleek Mercantile / Collective panoramic glass blister in a metallic collar.
            pc.parts.push(canopy(c, core, at - core.u * ch * 0.22, cw * 1.16, ch * 0.72, clen * 1.08, c.pal.metal).soft());
            pc.parts.push(canopy(c, core, at + core.u * ch * 0.08, cw * 0.96, ch * 1.04, clen * 0.88, Glass).soft());
        } else {
            // Sleek multi-pane fighter canopy: sculpted coaming with glowing instrument slit,
            // faceted reflective glass, and dark metallic dorsal canopy ribs.
            pc.parts.push(
                canopy(c, core, at - core.u * ch * 0.14, cw * 1.22, ch * 0.82, clen * 1.02, c.pal.second)
                    .sharp()
                    .layer(
                        Layer::windows(core.u)
                            .facing(Facing::Any)
                            .band(0.42, 0.76)
                            .rows(1)
                            .pitch((cw * 0.32).max(0.14))
                            .glow(1.5)
                            .win_style(WindowStyle::Slit)
                            .win_tint(wtint)
                            .seed(l + 7.0),
                    ),
            );
            let glass = canopy(c, core, at + core.u * ch * 0.14, cw * 1.02, ch * 1.06, clen * 0.82, Glass);
            pc.parts.push(if c.x(FACETS) < 0.45 { glass.sharp() } else { glass.soft() });
            // Metallic canopy frame arch over the mid-glass.
            pc.parts.push(part(Shape::cuboid(cw * 0.96, ch * 0.12, clen * 0.08).at(at + core.u * ch * 0.52 - core.f * clen * 0.05), c.pal.metal).sharp());
        }
        // Aft dorsal spine fairing trailing smoothly out of the cockpit.
        let rear = at - core.f * clen * 0.62;
        pc.parts.push(part(blade(&c.tw.blades, rear - core.f * l * 0.08, rear + core.f * l * 0.14, rear - core.f * l * 0.05 + core.u * ch * 0.55, rear + core.f * l * 0.04 + core.u * ch * 0.55, cw * 0.22), c.pal.hull).sharp());
        // Forward nose observation window on blunt-nosed Couriers (only when there is hull at the centreline prow).
        if c.role == Role::Courier && c.x(NOSE) > 0.4 && hit(0.06, 0.0, 1.0).is_some() {
            let (zn, wn, hn) = body_section(c, core, 0.04);
            let nose_at = core.at(vec3(0.0, sheer(c, core, 0.04) + hn * 0.08, zn));
            let obs = part(Shape::chamfered((wn * 0.56).max(l * 0.06), (hn * 0.42).max(l * 0.036), l * 0.08, l * 0.008).at(nose_at), c.pal.second)
                .sharp()
                .layer(
                    Layer::windows(core.u)
                        .facing(Facing::Toward(core.f))
                        .band(0.24, 0.76)
                        .rows(1)
                        .pitch((wn * 0.24).max(0.14))
                        .glow(1.5)
                        .win_style(WindowStyle::Panoramic)
                        .win_tint(wtint)
                        .seed(l + 43.0),
                );
            pc.parts.push(obs);
        }
    } else if !c.station {
        // Terraced command citadel: broad armoured base housing, stepped structural neck,
        // wide overhanging command deck with glowing viewport slit, and an asymmetric sensor mast.
        let tb = if c.role == Role::Hauler {
            lerp(0.18, 0.34, c.x(BULGE))
        } else {
            lerp(0.32, 0.72, c.x(SWEEP) * 0.65 + c.x(BULGE) * 0.35)
        };
        let off = if c.x(ASYM) > 0.55 { (c.x(ASYM) - 0.55) * 0.45 } else { 0.0 };
        let (_, w, h) = body_section(c, core, tb);
        let at = top(tb, w * off, 1.0);
        let (bw, bh, bl) = (w * lerp(0.38, 0.56, c.x(FLAT)), (h * lerp(0.28, 0.44, 0.5 * c.x(SQUARE) + 0.5 * c.x(FLAT))).min(l * 0.095), l * lerp(0.16, 0.25, c.x(ELONG)));
        // Lower terraced base housing seated flush into the dorsal hull.
        pc.parts.push(canopy(c, core, at - core.u * bh * 0.28, bw * 1.05, bh * 0.72, bl * 1.15, c.pal.hull).sharp());
        // Recessed structural pedestal neck.
        pc.parts.push(canopy(c, core, at + core.u * bh * 0.1, bw * 0.72, bh * 0.78, bl * 0.82, c.pal.second).sharp());
        // Overhanging command deck with lit viewport strip.
        let deck = at + core.u * bh * 0.52 + core.f * bl * 0.06;
        pc.parts.push(
            canopy(c, core, deck, bw * 1.14, bh * 0.7, bl * 0.94, c.pal.hull).layer(
                Layer::windows(Vec3::Y)
                    .facing(Facing::Side)
                    .band(0.42, 0.68)
                    .rows(1)
                    .pitch(c.window_pitch())
                    .glow(1.5)
                    .win_style(c.bridge_window_style())
                    .win_tint(wtint),
            ),
        );
        // Compact armoured roof cap + off-centre comms/sensor tower (no symmetrical "cat ears").
        let roof = deck + core.u * bh * 0.36 - core.f * bl * 0.08;
        pc.parts.push(part(Shape::chamfered(bw * 0.72, bh * 0.16, bl * 0.46, bh * 0.04).at(roof), c.pal.second).sharp());
        let mast_foot = roof + core.right() * bw * 0.22 - core.f * bl * 0.06;
        let mast_r = (l * 0.0035).max(0.025);
        pc.parts.push(part(beam(mast_foot, mast_foot + core.u * bh * 0.65, mast_r), c.pal.metal).sharp());
        pc.parts.push(part(Shape::cuboid(bw * 0.38, bh * 0.06, bl * 0.08).at(mast_foot + core.u * bh * 0.45), c.pal.second).sharp());
        pc.glows.push(glow(Blink, mast_foot + core.u * bh * 0.7, c.pal.lamp_color, 0.22 * (l / 40.0).max(1.0).sqrt()));
    }
    // Raked aft dorsal vertical stabilizer fin on angular fighters, couriers & gunships.
    if let Some((a0, b0)) = (bilateral && c.x(ROUND) < 0.48 && matches!(c.role, Role::Fighter | Role::Courier | Role::Gunship))
        .then(|| hit(0.66, 0.0, 1.0).zip(hit(0.92, 0.0, 1.0)))
        .flatten()
    {
        let (_, w, h) = body_section(c, core, 0.78);
        let fin_h = (h * lerp(0.45, 0.85, c.x(SPLAY))).min(l * 0.14);
        let a = a0 - core.u * fin_h * 0.12;
        let b = b0 - core.u * fin_h * 0.12;
        let ta = a.lerp(b, 0.55) + core.u * fin_h;
        let tb = b - core.f * l * 0.05 + core.u * fin_h * 0.88;
        pc.parts.push(part(blade(&c.tw.blades, a, b, ta, tb, (w * 0.08).max(l * 0.012)), c.pal.hull).sharp());
    }
    // DECISION turrets [inferred]: Turrets come in mirrored pairs along the middle of the hull, alternating top and bottom (all on top for small ships). Their style follows the hull: domes on round genomes, boxes on square ones, wedges otherwise.
    // Guns along the dorsal and ventral lines.
    let style = if c.x(ROUND) > 0.55 { Gun::Dome } else if c.x(SQUARE) > 0.55 { Gun::Box } else { Gun::Wedge };
    let pairs = c.guns.div_ceil(2);
    for i in 0..pairs {
        let t = lerp(0.3, 0.6, (i as f32 + 0.5) / pairs.max(1) as f32);
        let (_, w, h) = body_section(c, core, t);
        let up = if i % 2 == 0 || c.small() { 1.0 } else { -1.0 };
        let r = (w.min(h) * 0.16).max(l * 0.012);
        if let Some(pos) = hit(t, w * 0.22, up).or_else(|| hit(t, w * 0.42, up)) {
            let gun = turret(c, style, pos, up, r);
            pc.parts.extend(gun.iter().cloned());
            pc.parts.extend(gun.into_iter().map(Part::mirror_x));
        }
    }
    // DECISION rings [deliberate]: The ring gene grows armoured arcs close round the waist, each held by a pylon: two at the flanks, or one per fold on radial hulls. They are lit with windows on crewed hulls.
    //   why: arcs hugging the hull look like structure; floating hoops read as decoration.
    // Ring genes on a ship grow armoured arcs hugging the waist, each held
    // by a deep pylon: two at the flanks, or one per fold on radial hulls.
    let tr = &c.tw.rings;
    if c.x(RING) > tr.ring_above && !c.small() {
        let (z, w, h) = body_section(c, core, 0.5);
        // Close round the hull, like cowls, not floating hoops.
        let ro = w.max(h) * lerp(tr.outer_min, tr.outer_max, c.x(SPREAD));
        let ri = (ro - l * tr.thickness).max(w.max(h) * tr.inner_min);
        let depth = l * lerp(tr.depth_min, tr.depth_max, c.x(BULGE));
        let centre = core.at(vec3(0.0, sheer(c, core, 0.5), z));
        let q = Quat::from_rotation_arc(Vec3::Z, core.f);
        let radial = c.x(SYM) > c.tw.radial_above;
        let arcs = if radial { tr.radial_arcs + (c.x(SYM) > tr.extra_arc_above) as usize } else { tr.arcs };
        let half = (TAU / arcs as f32) * lerp(tr.arc_min, tr.arc_max, c.x(SPREAD));
        let segs = tr.segments;
        for k in 0..arcs {
            let mid = TAU * k as f32 / arcs as f32 + if radial { FRAC_PI_2 } else { 0.0 };
            for i in 0..segs {
                let a0 = mid - half + 2.0 * half * i as f32 / segs as f32;
                let p = part(Shape::ring_segment(ri, ro, depth, a0, a0 + 2.0 * half / segs as f32 * 1.01).rotate(q).at(centre), c.pal.hull);
                pc.parts.push(if c.crewed { p.layer(Layer::windows(core.f).around(centre).facing(Facing::Out).band(tr.window_from, tr.window_to).rows(1).pitch(c.window_pitch()).glow(tr.window_glow)) } else { p });
            }
            let d = q * vec3(mid.cos(), mid.sin(), 0.0);
            let foot = centre + d * w.min(h) * tr.pylon_foot;
            let head = centre + d * (ri + l * tr.pylon_clear);
            let a = core.f * depth * 0.5;
            pc.parts.push(part(blade(&c.tw.blades, foot - a * tr.pylon_root_fore, foot + a * tr.pylon_root_aft, head - a * tr.pylon_tip, head + a * tr.pylon_tip, l * tr.pylon_thickness), c.pal.second).sharp());
        }
    }
    // Haulers: modular freight containers strapped in structural racks along the flanks,
    // plus an industrial forward nose cab viewport so haulers read as piloted bulk freighters.
    if c.role == Role::Hauler && !c.station {
        let racks = 2 + (c.x(ELONG) > 0.55) as usize;
        for i in 0..racks {
            let t = lerp(0.28, 0.72, (i as f32 + 0.5) / racks as f32);
            let (z, w, h) = body_section(c, core, t);
            let cy = sheer(c, core, t) - h * 0.1;
            let cl = (l * 0.36 / racks as f32).min(l * 0.16);
            let cw = (w * 0.36).max(l * 0.05);
            let ch = (h * 0.52).max(l * 0.055);
            for side in [-1.0, 1.0] {
                let anchor = cast(&core_parts, core.at(vec3(0.0, cy, z)), core.right() * side);
                let pod = anchor + core.right() * side * cw * 0.42;
                let container = part(Shape::chamfered(cw, ch, cl, cw * 0.14).at(pod), c.pal.hull);
                let strap = part(Shape::cuboid(cw * 1.08, ch * 1.08, cl * 0.14).at(pod), c.pal.second).sharp();
                pc.parts.extend([container, strap]);
            }
        }
        if hit(0.06, 0.0, 1.0).is_some() {
            let (zn, wn, hn) = body_section(c, core, 0.06);
            let cab_at = core.at(vec3(0.0, sheer(c, core, 0.06) + hn * 0.16, zn));
            let cab = part(Shape::chamfered((wn * 0.68).max(l * 0.08), (hn * 0.36).max(l * 0.04), l * 0.1, l * 0.01).at(cab_at), c.pal.second)
                .sharp()
                .layer(
                    Layer::windows(core.u)
                        .facing(Facing::Side)
                        .band(0.28, 0.72)
                        .rows(1)
                        .pitch((wn * 0.22).max(0.2))
                        .glow(1.5)
                        .win_style(WindowStyle::Slit)
                        .win_tint(wtint)
                        .seed(l + 61.0),
                );
            pc.parts.push(cab);
        }
    }
    // DECISION miner-dress [deliberate]: Miners are the only role with role-specific parts: a drill for a nose and a claw either side.
    // Miners: a drill for a nose, claws either side, and a lit industrial work-cab.
    if c.role == Role::Miner && !c.station {
        let nose = core.at(vec3(0.0, 0.0, -core.len * 0.5));
        let (_, w, _) = body_section(c, core, 0.1);
        let r = (w * 0.35).max(l * 0.03);
        pc.parts.push(part(Shape::cone(10, r, l * 0.16).at(nose - Vec3::Z * l * 0.05), c.pal.metal).sharp());
        for k in [-1.0, 1.0] {
            let a = nose + vec3(k * w * 0.4, -r * 0.3, l * 0.12);
            let b = nose + vec3(k * w * 0.75, -r * 0.5, -l * 0.05);
            pc.parts.push(part(beam(a, b, r * 0.22), c.pal.second).sharp());
            pc.parts.push(part(Shape::gem(4, r * 0.3, l * 0.07, 0.3).at(b - Vec3::Z * l * 0.02), c.pal.metal).sharp());
        }
        pc.glows.push(glow(Steady, nose - Vec3::Z * l * 0.14, vec3(1.0, 0.8, 0.45), 1.2));
    }
}

// DECISION detail-clustering [deliberate]: Surface detail comes in two scales, clustered on machinery and on the aft half and top of the plated bodies. Forward armour stays clean.
//   why: big smooth plate reads against busy machinery; detail everywhere is noise.
/// Two scales of surface detail, in the hull's own palette, clustered
/// where the machinery is and mirrored on bilateral ships so detail reads
/// as engineered architecture rather than random scatter.
fn detail(c: &Ctx, parts: Vec<Part>) -> Vec<Part> {
    // Ships rely on the hull-wide aerospace plating shader rather than scattered
    // greeble boxes (which used to land awkwardly on wings and sleek armour).
    // Stations and heavy capitals keep subtle structural machinery greebles.
    if !c.station && !matches!(c.role, Role::Capital | Role::Hauler) {
        return parts;
    }
    let td = &c.tw.detail;
    let scale_k = if c.station { td.station_amount } else { 0.35 };
    let amount = lerp(td.amount_min, td.amount_max, c.x(DETAIL)) * scale_k;
    let hull_axis = if c.station { Vec3::NEG_Y } else { Vec3::Z };
    let machinery = |p: &&Part| p.mat == c.pal.second && p.soft;
    let aft = |p: &Part| c.station || p.shape.centroid().z > -c.scale * 0.10;
    // Never greeble thin blades/wings: only thick structural bodies.
    let thick_enough = |p: &Part| {
        let (lo, hi) = p.shape.points.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &q| (a.min(q), b.max(q)));
        (hi - lo).min_element() > c.scale * td.thick_above
    };
    let armour = |p: &&Part| p.mat == c.pal.hull && !p.soft && aft(p) && thick_enough(p) && p.layer.is_none_or(|l| l.kind != LayerKind::Windows);
    let hosts: Vec<Part> = parts.iter().filter(|p| machinery(p) || armour(p)).take(td.hosts).cloned().collect();
    let k = hosts.len();
    let coarse = (c.scale * td.coarse).max(td.coarse_min);
    let fine = coarse * td.fine;
    let seed = c.rng.fork(91).next_u64().0;
    let kit = Kit::Ship(c.pal.hull, c.pal.second, c.pal.metal);
    let big = greeble_all(hosts.clone(), Greebles::new(coarse, td.coarse_density * amount / (coarse * coarse), seed).facing(Facing::Toward(Vec3::Y)).kit(kit));
    let small = greeble_all(hosts, Greebles::new(fine, td.fine_density * amount / (fine * fine), seed ^ 7).facing(Facing::Side).axis(hull_axis).kit(kit));
    let added: Vec<Part> = big.into_iter().skip(k).take(td.coarse_max).chain(small.into_iter().skip(k).take(td.fine_max)).collect();
    let bilateral = !c.station && c.x(SYM) <= 0.62;
    if bilateral {
        let right: Vec<Part> = added.into_iter().filter(|p| p.shape.centroid().x >= -c.scale * 0.005).collect();
        let mirrored: Vec<Part> = right.iter().filter(|p| p.shape.centroid().x > c.scale * 0.01).cloned().map(Part::mirror_x).collect();
        parts.into_iter().chain(right).chain(mirrored).collect()
    } else {
        parts.into_iter().chain(added).collect()
    }
}

/// Grow a whole hull, its core `c.scale` long.
fn hull(c: &Ctx) -> Model {
    let l = c.scale;
    // DECISION core-proportions [inferred]: The core is 1.4 to 5.5 times as long as it is wide (tweak: shipgen.core) (stations squatter), and from 0.28 to 1.6 times as tall as it is wide: flat genomes lie low, deep ones stand tall.
    let tc = &c.tw.core;
    let mut elong = lerp(tc.elong_min, tc.elong_max, c.x(ELONG).powf(tc.elong_power)) * if c.station { tc.station_squat } else { 1.0 };
    let mut flat = lerp(tc.flat_min, tc.flat_max, c.x(FLAT).powf(tc.flat_power));
    if !c.station {
        // Short/wide hulls read as sleek saucers or flying wings, never tall chopped-off walls.
        if elong < 2.2 {
            flat = flat.min(lerp(0.36, 0.72, (elong - 1.4) / 0.8));
        }
        match c.role {
            Role::Hauler => {
                elong = elong.clamp(1.9, 3.2);
                flat = flat.max(0.56);
            }
            Role::Courier => {
                elong = elong.clamp(1.65, 2.55);
                flat = flat.clamp(0.32, 0.56);
            }
            Role::Fighter => {
                elong = elong.clamp(1.70, 2.75);
                flat = flat.clamp(0.28, 0.54);
            }
            Role::Gunship => {
                elong = elong.clamp(1.85, 3.2);
                flat = flat.clamp(0.36, 0.68);
            }
            Role::Capital => {
                elong = elong.clamp(2.2, 4.4);
            }
            _ => {}
        }
    }
    let wid = l / elong;
    let (f, u) = if c.station { (Vec3::Y, Vec3::Z) } else { (Vec3::NEG_Z, Vec3::Y) };
    let mut g = Gen::seeded(c.rng.fork(1).next_u64().0);
    let mut budget = if c.station { c.tw.growth.budget } else { 24 };
    // Flat genomes lie low; deep ones stand taller than they are wide.
    let core = Node { o: Vec3::ZERO, f, u, len: l, wid, hgt: wid * flat, kind: Kind::Body, depth: 0 };
    let mut pc = grow(c, &mut g, core, &mut budget);
    dress(c, &core, &mut pc);
    let m = Model::new().with_all(detail(c, pc.parts));
    pc.glows.into_iter().fold(m, Model::glow)
}

#[allow(clippy::too_many_arguments)]
fn context(gn: Genome, pal: Palette, ethos: Ethos, role: Role, _tier: u8, guns: usize, seed: u64, scale: f32, station: bool) -> Ctx {
    // DECISION crewed-ships [inferred]: Stations, capitals, haulers, miners and gunships carry hull deck windows; fighters and couriers carry cockpit + cheek/cabin viewports via `dress()`.
    let crewed = station || matches!(role, Role::Capital | Role::Hauler | Role::Miner | Role::Gunship);
    Ctx { gn, pal, ethos, role, scale, crewed, guns, rng: Rng::new(seed), station, tw: crate::tweak::tweaks().shipgen.clone() }
}

/// A station's superstructure, grown by the same rule from the owner's
/// genome: upright, radial, deeper, standing off on struts. Unliveried.
pub(super) fn superstructure(f: &Faction, seed: u64, scale: f32) -> Model {
    // DECISION station-lean [deliberate]: Stations use the owning faction's genome leaned 30% (tweak: shipgen.lean) toward more symmetry, branching and depth, so they look like that faction's ships grown upright.
    // Only a light lean toward station habits: the faction's own symmetry,
    // proportions, squareness and blades still shape the silhouette.
    let tl = &crate::tweak::tweaks().shipgen.lean;
    let gn = f.language.genome.lean(&[(SYM, tl.sym), (BRANCH, tl.branch), (DEPTH, tl.depth)], tl.amount);
    let c = context(gn, palette(f, false), f.ethos, Role::Capital, 2, 0, seed, scale, true);
    let tb = &c.tw.bevel;
    bevel_big(hull(&c), tb, scale * tb.min_size, lerp(tb.radius_min, tb.radius_max, c.x(ROUND)) * scale)
}

// DECISION bevel-budget [deliberate]: Rounded edges are spent on the biggest parts first, within a fixed budget of about 14,000 triangles per hull (tweak: shipgen.bevel.budget). Small parts stay sharp, and stubby blocks get a chamfer rather than a cushion.
//   why: bevels only show on parts big enough to catch the light.
/// Bevels only show on parts big enough to catch the light, and a rounded
/// hull costs about 35 triangles per corner. Spend a fixed budget on the
/// biggest parts first; the rest, and anything smaller than `min`, stay
/// sharp. Each bevel is at most a small fraction of its part's thinnest
/// extent, so stubby blocks get a crisp chamfer, not a cushion.
fn bevel_big(m: Model, tb: &BevelTweaks, min: f32, round: f32) -> Model {
    let size = |p: &Part| {
        let c = p.shape.centroid();
        p.shape.points.iter().map(|q| q.distance(c)).fold(0.0, f32::max)
    };
    let mut order: Vec<(usize, f32)> = m.parts.iter().enumerate().filter(|(_, p)| p.round == 0.0).map(|(i, p)| (i, size(p))).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut spent = 0;
    let mut keep = vec![false; m.parts.len()];
    for (i, r) in order {
        let cost = 35 * m.parts[i].shape.points.len().min(16);
        if r >= min && spent + cost <= tb.budget {
            spent += cost;
            keep[i] = true;
        }
    }
    let thin = |p: &Part| {
        let (lo, hi) = p.shape.points.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &q| (a.min(q), b.max(q)));
        (hi - lo).min_element()
    };
    let parts = m
        .parts
        .into_iter()
        .enumerate()
        .map(|(i, p)| match (p.round == 0.0, keep[i]) {
            (true, true) => {
                let r = round.min(thin(&p) * tb.max_of_thickness);
                if r < round * tb.sharp_below { p.sharp() } else { p.round(r) }
            }
            (true, false) => p.sharp(),
            _ => p,
        })
        .collect();
    Model { parts, ..m }
}

/// A faction's station palette: (paint, structure, trim, metal).
pub(super) fn structure_palette(f: &Faction) -> (Mat, Mat, Mat, Mat) {
    let p = palette(f, false);
    (p.hull, p.second, p.trim, p.metal)
}
