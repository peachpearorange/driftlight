//! The 3D maps: a star system (yours or any other) and the whole galaxy.
//!
//! Both use an orbit camera of their own (`MapView::shown`, eased toward
//! `MapView::cam` each frame). The system map is the real scene rendered
//! through it (see `render::map_scene`) with a hologram of orbits, labels
//! and courses drawn over it; the galaxy is all hologram. Drag to orbit,
//! right-drag to pan, wheel to zoom; click anything to select it, hold the
//! button on it for a radial menu.

use super::camera::{fov_y, map_camera, CamMats};
use super::msg::Msg;
use super::view::{bracket, clip, fmt_dist, stance_color};
use super::widgets::*;
use crate::fp::damp;
use crate::rng::hash01;
use crate::sim::combat::{hostile, hostile_to_player};
use crate::sim::world::*;
use glam::{Quat, Vec2, Vec3, Vec4};
use std::f32::consts::{PI, TAU};

// DECISION holographic-maps [deliberate]: The galaxy map is a 3D hologram drawn with UI widgets through its own orbit camera, over a near-opaque veil: glows for stars, stalks down to the reference plane for height, and a procedural spiral of dust round a distant core. The system map draws the same kind of hologram (orbits, range rings, stalks, labels, courses) over the real scene.
//   why: legible at any zoom, and the stalks make 3D positions readable.
// DECISION map-annotations [inferred]: The galaxy map marks systems with your contracts, hostile pirate space and battles, previews the route to the selected system and pulses along a plotted route; the system map shows orbits, stations, gates (with dashed lanes outward), found sites, your facilities, battles, and, in your own system only, traffic and your autopilot's course.
//   why: the map is where you plan, so it shows what matters for planning; other systems' traffic is out of sensor range.
const GRID: Vec4 = Vec4::new(0.3, 0.7, 0.9, 1.0);
const ROUTE_C: Vec4 = Vec4::new(0.8, 0.6, 1.0, 1.0);
const SITE_C: Vec4 = Vec4::new(0.85, 0.6, 1.0, 1.0);
const GATE_C: Vec4 = Vec4::new(0.75, 0.55, 1.0, 1.0);

// DECISION map-lod [deliberate]: On the system map nothing is drawn smaller than a few UI units across: the star 7, planets 4.5, stations 6, gates 4.5, ships 3 (radius). Closer in, everything is at true size. (tweaks: map.lod_*)
//   why: at system scale a station is a fraction of a pixel; exaggerating far things keeps them visible, and true size up close shows the real models.
// DECISION map-one-zoom [deliberate]: The system and galaxy maps are one continuous space: each system sits in the galaxy at a scale where its full zoom-out (7 times its extent) is exactly the galaxy's closest view (12 map units), so crossing between them converts the camera exactly, with no jump. Over the last stretch of zooming out of a system (2 to 7 extents) its overlay fades out as the galaxy's (and its veil) fades in, drawn through the same camera, and the system's real scene stays drawn under the galaxy. Zooming in on the galaxy draws the view toward the nearest system, which you then sink into. (tweaks: map.sys_out, map.gal_in, map.fade_from)
//   why: the player found the cut between the system and multi-system views jarring and asked for one view with smooth fades.
//   alt: two zooms joined by a cut at the limit (the previous scheme).
// DECISION map-zooms-out [deliberate]: The map is another camera on the same scene, not a separate screen: pressing M starts it exactly where the flight camera is and eases it out to about 12 km (tweak: map.open_dist), looking down on the spot your ship was at (which stays the map's focus; the ship flies on). Closing it resumes flight at once (the map's overlays go with it) while the camera blends back in to the chase camera over 0.9 s. Both cameras share one field of view.
//   why: the player asked for the map to feel like a viewing mode of the game, zooming out from the ship, rather than a cut to another screen.
crate::tweaks! {
    pub struct Tweaks {
        /// Smallest drawn star radius on the system map, UI units.
        lod_star: f32 = 7.0,
        /// Smallest drawn planet radius on the system map, UI units.
        lod_planet: f32 = 4.5,
        /// Smallest drawn station radius on the system map, UI units.
        lod_station: f32 = 6.0,
        /// Smallest drawn gate radius on the system map, UI units.
        lod_gate: f32 = 4.5,
        /// Smallest drawn ship radius on the system map, UI units.
        lod_ship: f32 = 3.0,
        /// The system map's farthest zoom, in extents of the system (where the galaxy takes over).
        sys_out: f32 = 7.0,
        /// The galaxy map's closest zoom, in map units.
        gal_in: f32 = 12.0,
        /// The galaxy starts fading in once zoomed out past this many system extents.
        fade_from: f32 = 2.0,
        /// The galaxy map's farthest zoom, in map units.
        gal_out: f32 = 520.0,
        /// The system map's closest zoom, m.
        sys_in: f32 = 120.0,
        /// How far out the map starts when opened from flight, m.
        open_dist: f32 = 12_000.0,
        /// How fast the shown map camera eases to where it's headed (per second).
        ease: f32 = 8.0,
        /// Zoom factor per wheel notch (below 1: each notch in goes this much closer).
        zoom_step: f32 = 0.85,
        /// Orbit turn per pixel dragged sideways, radians.
        orbit_yaw: f32 = 0.006,
        /// Orbit tilt per pixel dragged up or down, radians.
        orbit_pitch: f32 = 0.005,
        /// Pan and lift per pixel dragged, in camera distances.
        pan: f32 = 0.00156,
        /// Pitch of a system's overview camera, radians.
        system_pitch: f32 = 0.62,
        /// Distance of a system's overview camera, in system extents.
        system_dist: f32 = 2.3,
        /// A camera move swoops in from this many times as far...
        swoop_dist: f32 = 1.9,
        /// ...turned this far round, radians...
        swoop_yaw: f32 = 0.7,
        /// ...and this much higher, radians.
        swoop_pitch: f32 = 0.35,
        /// Galaxy camera distance when switching to it with the scope button, map units.
        galaxy_dist: f32 = 70.0,
        /// Zooming in on the galaxy drifts toward the nearest system within this many closest-zooms.
        drift_from: f32 = 4.0,
        /// Show on Map: zoom to see a ship, m.
        show_ship: f32 = 350.0,
        /// Show on Map: zoom to see a station, m.
        show_station: f32 = 1_400.0,
        /// Show on Map: zoom to see a gate, m.
        show_gate: f32 = 900.0,
        /// Show on Map: zoom to see anything else, m.
        show_other: f32 = 4_000.0,
        /// Show on Map: zoom to see a planet, in its radii.
        show_planet: f32 = 6.0,
        /// Show on Map: zoom to see a star, in its radii.
        show_star: f32 = 8.0,
        /// Home (C) zooms in to at least this close, m.
        home_dist: f32 = 25_000.0,
        /// Selection bracket pulse speed, radians per second.
        select_pulse: f32 = 5.0,
        /// Gate lanes march outward at this many dashes per second.
        lane_march: f32 = 0.5,
        /// Your autopilot course marches at this many dashes per second.
        course_march: f32 = 1.5,
        /// A previewed galaxy route marches at this many dashes per second.
        preview_march: f32 = 1.2,
        /// Pulses run along a plotted galaxy route at this many lanes per second.
        route_pulse: f32 = 0.35,
        /// Dust motes in the galaxy's spiral arms.
        dust: u32 = 1600,
    }
}

/// Screen pixels per world unit at `p`, through the map camera.
pub fn px_per_unit(cam: &CamMats, screen_h: f32, p: Vec3) -> f32 {
    screen_h / (2.0 * cam.depth(p).max(1e-3) * (fov_y() * 0.5).tan())
}

/// Drawn radius of something of radius `r`: at least `min` UI units on screen.
pub fn lod(r: f32, min: f32, s: f32, px_per_unit: f32) -> f32 {
    r.max(min * s / px_per_unit.max(1e-9))
}

// ---- camera ------------------------------------------------------------------------

fn system_cam(sys: &StarSystem, yaw: f32) -> MapCam {
    let tw = crate::tweak::tweaks();
    MapCam { yaw, pitch: tw.map.system_pitch, dist: sys.extent() * tw.map.system_dist, focus: Vec3::ZERO, roll: 0.0 }
}

/// Start a camera move from further out and higher up, so the view swoops in.
fn swoop(c: MapCam) -> MapCam {
    let tw = crate::tweak::tweaks();
    let k = &tw.map;
    MapCam { dist: c.dist * k.swoop_dist, yaw: c.yaw - k.swoop_yaw, pitch: (c.pitch + k.swoop_pitch).min(1.5), ..c }
}

fn zoom_range(w: &World, mv: &MapView) -> (f32, f32) {
    let tw = crate::tweak::tweaks();
    match mv.scope {
        MapScope::System => (tw.map.sys_in, w.sys(mv.sys).extent() * tw.map.sys_out),
        MapScope::Galaxy => (tw.map.gal_in, tw.map.gal_out),
    }
}

/// Metres per galaxy-map unit round system `sys`.
fn gal_scale(w: &World, sys: SysId) -> f32 {
    let tw = crate::tweak::tweaks();
    w.sys(sys).extent() * tw.map.sys_out / tw.map.gal_in
}

/// A system-map camera (metres, round `sys`) as the galaxy camera seeing the same.
fn to_galaxy(w: &World, sys: SysId, c: MapCam) -> MapCam {
    MapCam { focus: w.sys(sys).map3() + c.focus / gal_scale(w, sys), dist: c.dist / gal_scale(w, sys), ..c }
}

/// A galaxy camera as the system-map camera (metres, round `sys`) seeing the same.
fn to_system(w: &World, sys: SysId, c: MapCam) -> MapCam {
    MapCam { focus: (c.focus - w.sys(sys).map3()) * gal_scale(w, sys), dist: c.dist * gal_scale(w, sys), ..c }
}

/// The map's camera as now shown, in the system map's metres (for drawing
/// the system's real scene in either scope).
pub fn system_view(w: &World) -> MapCam {
    let mv = &w.view.map;
    match mv.scope {
        MapScope::System => mv.shown,
        MapScope::Galaxy => to_system(w, mv.sys, mv.shown),
    }
}

/// The map's camera as now shown, in galaxy units.
fn galaxy_view(w: &World) -> MapCam {
    let mv = &w.view.map;
    match mv.scope {
        MapScope::System => to_galaxy(w, mv.sys, mv.shown),
        MapScope::Galaxy => mv.shown,
    }
}

/// How far the view has risen from the system into the galaxy: 0 all
/// system, 1 all galaxy.
pub fn galaxy_blend(w: &World) -> f32 {
    let tw = crate::tweak::tweaks();
    let d = system_view(w).dist / w.sys(w.view.map.sys).extent();
    let from = tw.map.fade_from.ln();
    let t = ((d.ln() - from) / (tw.map.sys_out.ln() - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Open the map on the system you're in: the camera pulls back from your
/// ship to look down on where it is.
pub fn open(w: World) -> World {
    let here = w.here();
    let sel = w.view.target.map(MapSel::Object);
    let Some(me) = w.player_ship().cloned() else {
        let cam = system_cam(w.sys(here), w.view.map.cam.yaw);
        let map = MapView { scope: MapScope::System, sys: here, cam, shown: swoop(cam), sel, follow: false, closing: None };
        return w.with_view(|v| View { mode: Mode::Map, map, ..v });
    };
    // From wherever the flight camera is (even halfway back from the map).
    let shown = MapCam::seeing(&w.view.cam, w.view.cam.pos.distance(me.body.pos).max(1.0), w.view.map.cam.yaw);
    let cam = MapCam { focus: me.body.pos, dist: crate::tweak::tweaks().map.open_dist, pitch: shown.pitch.max(0.5), roll: 0.0, ..shown };
    let map = MapView { scope: MapScope::System, sys: here, cam, shown, sel, follow: false, closing: None };
    w.with_view(|v| View { mode: Mode::Map, map, ..v })
}

/// Leave the map: flight resumes at once, its camera blending in from
/// the map's view when that's your own system (else it cuts straight back).
pub fn close(w: World) -> World {
    let mv = w.view.map;
    let blend = (mv.scope == MapScope::System && mv.sys == w.here() && w.player_ship().is_some()).then_some((mv.shown, 0.0));
    w.with_view(|v| View { mode: Mode::Flight, map: MapView { closing: blend, follow: false, ..mv }, ..v })
}

fn show_system(w: &World, mv: MapView, sys: SysId) -> MapView {
    let cam = system_cam(w.sys(sys), mv.cam.yaw);
    let sel = if sys == w.here() { w.view.target.map(MapSel::Object) } else { Some(MapSel::Star(sys)) };
    MapView { scope: MapScope::System, sys, cam, shown: swoop(cam), sel, follow: false, closing: None }
}

/// Where a selection sits in the current map's space.
fn sel_pos(w: &World, mv: &MapView, sel: MapSel) -> Option<Vec3> {
    match (mv.scope, sel) {
        (MapScope::Galaxy, MapSel::System(s)) => Some(w.sys(s).map3()),
        (MapScope::System, MapSel::Star(_)) => Some(Vec3::ZERO),
        (MapScope::System, MapSel::Object(t)) if w.target_system(t) == Some(mv.sys) => w.target_pos(t),
        _ => None,
    }
}

/// Centre on the selection and zoom in close enough to see it (Show on Map).
pub fn focus_close(w: World) -> World {
    let w = update(w, Msg::MapFocus);
    let mv = w.view.map;
    let c = mv.cam;
    let tw = crate::tweak::tweaks();
    let k = &tw.map;
    let dist = match (mv.scope, mv.sel) {
        (MapScope::Galaxy, _) => c.dist.min(60.0),
        (_, Some(MapSel::Star(s))) => w.sys(s).star.radius * k.show_star,
        (_, Some(MapSel::Object(t))) => match t {
            Target::Planet(..) => w.target_radius(t) * k.show_planet,
            Target::Ship(_) => k.show_ship,
            Target::Station(_) => k.show_station,
            Target::Gate(_) => k.show_gate,
            _ => k.show_other,
        },
        _ => c.dist.min(22_000.0),
    };
    w.with_view(|v| View { map: MapView { cam: MapCam { dist, ..c }, ..mv }, ..v })
}

pub fn update(w: World, msg: Msg) -> World {
    let mv = w.view.map;
    let c = mv.cam;
    let tw = crate::tweak::tweaks();
    let k = &tw.map;
    let mv = match msg {
        // The scope buttons glide there through the one zoom.
        Msg::MapScope(MapScope::Galaxy) if mv.scope != MapScope::Galaxy => {
            let cam = MapCam { focus: w.sys(mv.sys).map3(), dist: k.galaxy_dist, pitch: c.pitch.max(0.6), roll: 0.0, ..c };
            MapView { scope: MapScope::Galaxy, cam, shown: to_galaxy(&w, mv.sys, mv.shown), sel: Some(MapSel::System(mv.sys)), follow: false, ..mv }
        }
        Msg::MapScope(MapScope::System) if mv.scope != MapScope::System => {
            let sys = match mv.sel {
                Some(MapSel::System(s)) => s,
                _ => mv.sys,
            };
            MapView { shown: to_system(&w, sys, mv.shown), ..show_system(&w, mv, sys) }
        }
        // Already in the system but risen most of the way out: back down.
        Msg::MapScope(MapScope::System) => MapView { cam: MapCam { yaw: c.yaw, ..system_cam(w.sys(mv.sys), c.yaw) }, follow: false, ..mv },
        Msg::MapShow(sys) => show_system(&w, mv, sys),
        Msg::MapSelect(sel) => MapView { sel, follow: mv.follow && sel == mv.sel, ..mv },
        // DECISION map-centre [deliberate]: Centre View puts the selection (your own ship included) in the middle of the map and keeps it there as it moves, at the zoom you already had; only Show on Map, from flight, also zooms in to see the thing.
        //   why: the player found your own ship had a separate Follow while Centre View on it didn't follow, and didn't want centring to change the zoom.
        Msg::MapFocus => match mv.sel.and_then(|s| sel_pos(&w, &mv, s)) {
            Some(p) => MapView { cam: MapCam { focus: p, ..c }, follow: true, ..mv },
            None => mv,
        },
        Msg::MapHome => match mv.scope {
            MapScope::System if mv.sys == w.here() => {
                let p = w.player_ship().map_or(Vec3::ZERO, |s| s.body.pos);
                MapView { cam: MapCam { focus: p, dist: c.dist.min(k.home_dist), ..c }, ..mv }
            }
            MapScope::System => show_system(&w, mv, w.here()),
            MapScope::Galaxy => MapView { cam: MapCam { focus: w.sys(w.here()).map3(), ..c }, ..mv },
        },
        Msg::MapOrbit(d) => MapView { cam: MapCam { yaw: c.yaw - d.x * k.orbit_yaw, pitch: (c.pitch + d.y * k.orbit_pitch).clamp(-1.3, 1.53), ..c }, ..mv },
        Msg::MapPan(d) => {
            let flat = Quat::from_rotation_y(c.yaw);
            let per = c.dist * k.pan;
            let focus = c.focus + (flat * Vec3::NEG_X * d.x + flat * Vec3::NEG_Z * d.y) * per;
            MapView { cam: MapCam { focus, ..c }, follow: false, ..mv }
        }
        // DECISION map-lift [deliberate]: The map's focus can be raised or lowered off the system plane (shift-drag or middle-drag up and down, or Space and X), at a rate that scales with the zoom like panning does. A stalk with its height in kilometres ties the focus to the plane.
        //   why: the player asked to move the focus off the plane nicely; panning only slides it across the plane.
        Msg::MapLift(d) => MapView { cam: MapCam { focus: c.focus + Vec3::Y * d * (c.dist * k.pan), ..c }, follow: false, ..mv },
        Msg::MapZoom(n) => {
            let (lo, hi) = zoom_range(&w, &mv);
            let want = c.dist * k.zoom_step.powf(n);
            match mv.scope {
                // Out past the whole system: carry on up into the galaxy.
                MapScope::System if want > hi * 1.001 => MapView {
                    scope: MapScope::Galaxy,
                    cam: MapCam { dist: want / gal_scale(&w, mv.sys), ..to_galaxy(&w, mv.sys, c) },
                    shown: to_galaxy(&w, mv.sys, mv.shown),
                    sel: Some(MapSel::System(mv.sys)),
                    follow: false,
                    ..mv
                },
                // In past the galaxy's closest: down into the nearest system.
                MapScope::Galaxy if want < lo * 0.999 => {
                    let sys = nearest_system(&w, &mv, c.focus);
                    let cam = MapCam { dist: want * gal_scale(&w, sys), ..to_system(&w, sys, c) };
                    let sel = (sys == w.here()).then_some(w.view.target.map(MapSel::Object)).flatten().or(Some(MapSel::Star(sys)));
                    MapView { scope: MapScope::System, sys, cam, shown: to_system(&w, sys, mv.shown), sel, follow: false, ..mv }
                }
                // Closing in on the galaxy: drift toward the system ahead.
                MapScope::Galaxy if n > 0.0 && want < lo * k.drift_from => {
                    let sys = nearest_system(&w, &mv, c.focus);
                    let pull = (1.0 - want / (lo * k.drift_from)).clamp(0.0, 1.0) * 0.5 + 0.15;
                    MapView { cam: MapCam { dist: want.max(lo), focus: c.focus.lerp(w.sys(sys).map3(), pull), ..c }, sys, ..mv }
                }
                _ => MapView { cam: MapCam { dist: want.clamp(lo, hi), ..c }, ..mv },
            }
        }
        _ => mv,
    };
    w.with_view(|v| View { map: mv, ..v })
}

/// The system the galaxy view is closing in on: the selected one if it's
/// near the middle, else the nearest to `focus`.
fn nearest_system(w: &World, mv: &MapView, focus: Vec3) -> SysId {
    match mv.sel {
        Some(MapSel::System(s)) if w.sys(s).map3().distance(focus) < 6.0 => s,
        _ => w.galaxy.systems.iter().min_by(|a, b| a.map3().distance(focus).total_cmp(&b.map3().distance(focus))).map_or(mv.sys, |s| s.id),
    }
}

/// Ease the map camera toward where it's headed (runs every frame).
pub fn animate(w: World, dt: f32) -> World {
    if w.view.mode != Mode::Map {
        return w;
    }
    let mv = w.view.map;
    // Keep a followed selection (a ship, a planet on its orbit) centred.
    let cam = match (mv.follow, mv.sel.and_then(|s| sel_pos(&w, &mv, s))) {
        (true, Some(p)) => MapCam { focus: p, ..mv.cam },
        _ => mv.cam,
    };
    // Carry the view along with the target's own motion, then ease as usual.
    let moved = cam.focus - mv.cam.focus;
    let shown = MapCam { focus: mv.shown.focus + moved, ..mv.shown }.lerp(cam, damp(crate::tweak::tweaks().map.ease, dt));
    w.with_view(|v| View { map: MapView { cam, shown, ..mv }, ..v })
}

// ---- drawing helpers ---------------------------------------------------------------

struct Pen<'a> {
    cam: &'a CamMats,
    sc: &'a Screen,
    out: Vec<Widget>,
}

impl Pen<'_> {
    fn at(&self, p: Vec3) -> Option<Vec2> {
        self.cam.project(p, self.sc.size())
    }

    /// Pixels per world unit at `p`.
    fn scale_at(&self, p: Vec3) -> f32 {
        self.sc.h / (2.0 * self.cam.depth(p).max(1e-3) * (fov_y() * 0.5).tan())
    }

    fn seg(&mut self, a: Vec3, b: Vec3, c: Vec4, width: f32) {
        if let (Some(pa), Some(pb)) = (self.at(a), self.at(b)) {
            self.out.push(line(pa, pb, c, width));
        }
    }

    /// A circle in 3D: centre, radius, and the rotation of its plane (the
    /// XZ plane by default).
    fn circle(&mut self, centre: Vec3, r: f32, q: Quat, c: Vec4, width: f32, n: usize) {
        let pts: Vec<Vec3> = (0..=n).map(|i| centre + q * Vec3::new((i as f32 / n as f32 * TAU).cos() * r, 0.0, (i as f32 / n as f32 * TAU).sin() * r)).collect();
        for p in pts.windows(2) {
            self.seg(p[0], p[1], c, width);
        }
    }

    /// Dashes along a segment, marching with `phase` (in dash lengths).
    fn dashes(&mut self, a: Vec3, b: Vec3, c: Vec4, width: f32, n: usize, phase: f32) {
        for i in 0..n {
            let t0 = ((i as f32 + phase.fract()) / n as f32).min(1.0);
            let t1 = ((i as f32 + phase.fract() + 0.5) / n as f32).min(1.0);
            self.seg(a.lerp(b, t0), a.lerp(b, t1), c, width);
        }
    }

    /// The thin line down to the reference plane, and a ring where it lands:
    /// it reads height at a glance.
    fn stalk(&mut self, p: Vec3, c: Vec4, foot: f32) {
        let base = Vec3::new(p.x, 0.0, p.z);
        self.seg(p, base, c * Vec4::new(1.0, 1.0, 1.0, 0.35), self.sc.s);
        if foot > 0.0 {
            // A few pixels across however close you are.
            let r = foot.min(5.0 * self.sc.s / self.scale_at(base));
            self.circle(base, r, Quat::IDENTITY, c * Vec4::new(1.0, 1.0, 1.0, 0.45), self.sc.s, 16);
        }
    }

    fn label(&mut self, p: Vec2, t: impl Into<String>, c: Vec4) {
        self.out.push(text(p.x, p.y, t, c));
    }

    fn centred(&mut self, p: Vec2, t: impl Into<String>, c: Vec4) {
        let t = t.into();
        let x = p.x - self.sc.text_w(&t, 1.0) * 0.5;
        self.out.push(text(x, p.y, t, c));
    }
}

/// Something you can click on the map.
struct Pick {
    pos: Vec2,
    depth: f32,
    r: f32,
    sel: MapSel,
}

fn hot_rect(p: &Pick) -> Rect {
    Rect::new(p.pos.x - p.r, p.pos.y - p.r, p.r * 2.0, p.r * 2.0)
}

fn fade(c: Vec4, a: f32) -> Vec4 {
    c * Vec4::new(1.0, 1.0, 1.0, a)
}

/// The camera's right, in the world.
fn sys_right(cam: &CamMats) -> Vec3 {
    cam.view.inverse().transform_vector3(Vec3::X)
}

/// Widgets with their colours faded by `a`.
fn fade_all(ws: Vec<Widget>, a: f32) -> Vec<Widget> {
    let f = |c: Vec4| c * Vec4::new(1.0, 1.0, 1.0, a);
    ws.into_iter()
        .map(|wd| match wd {
            Widget::Fill { r, c } => Widget::Fill { r, c: f(c) },
            Widget::Grad { r, top, bottom } => Widget::Grad { r, top: f(top), bottom: f(bottom) },
            Widget::Frame { r, c } => Widget::Frame { r, c: f(c) },
            Widget::Text { at, text, c, c2, scale } => Widget::Text { at, text, c: f(c), c2: f(c2), scale },
            Widget::Icon { at, icon, tint, scale } => Widget::Icon { at, icon, tint: f(tint), scale },
            Widget::Line { a: p, b, c, width } => Widget::Line { a: p, b, c: f(c), width },
            Widget::Disc { at, r, inner, outer } => Widget::Disc { at, r, inner: f(inner), outer: f(outer) },
            Widget::Ball { at, r, c, light } => Widget::Ball { at, r, c: f(c), light },
            Widget::Arc { at, r0, r1, a0, a1, inner, outer } => Widget::Arc { at, r0, r1, a0, a1, inner: f(inner), outer: f(outer) },
            other => other,
        })
        .collect()
}

/// A round number near `x` (1, 2 or 5 times a power of ten).
fn nice(x: f32) -> f32 {
    let p = 10f32.powf(x.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * p).find(|v| *v >= x).unwrap_or(10.0 * p)
}

fn fmt_km(d: f32) -> String {
    let km = d / 1000.0;
    if d >= 1000.0 && (km - km.round()).abs() > 0.01 && km < 100.0 { format!("{:.1}KM", km) } else if d >= 1000.0 { format!("{:.0}KM", km) } else { format!("{:.0}M", d) }
}

// ---- the screen ----------------------------------------------------------------------

pub fn view(w: &World, sc: &Screen) -> Vec<Widget> {
    let mv = &w.view.map;
    let g = galaxy_blend(w);
    let sys_view = system_view(w);
    let sys_cam = map_camera(&sys_view, sc.w / sc.h);
    let gal_cam = map_camera(&galaxy_view(w), sc.w / sc.h);
    let full = Rect::new(0.0, 0.0, sc.w, sc.h);
    let mut out = vec![];
    // The galaxy's veil thickens as the view rises out of the system:
    // nearly opaque, so the system below only glimmers through.
    if g > 0.0 {
        out.push(Widget::Grad { r: full, top: Vec4::new(0.012, 0.022, 0.05, 0.955 * g), bottom: Vec4::new(0.0, 0.006, 0.018, 0.975 * g) });
    }
    // Both layers through the same view, each faded by its share.
    let mut sys_picks = vec![];
    let mut gal_picks = vec![];
    if g < 1.0 {
        let mut pen = Pen { cam: &sys_cam, sc, out: vec![] };
        sys_picks = system(w, &mut pen, mv.sys);
        focus_marker(&mut pen, sys_view.focus);
        out.extend(fade_all(pen.out, 1.0 - g));
    }
    if g > 0.0 {
        let mut pen = Pen { cam: &gal_cam, sc, out: vec![] };
        gal_picks = galaxy(w, &mut pen);
        out.extend(fade_all(pen.out, g));
    }
    let (cam, picks) = if g < 0.5 { (&sys_cam, sys_picks) } else { (&gal_cam, gal_picks) };
    let mut pen = Pen { cam, sc, out };
    let hover = picks.iter().filter(|p| hot_rect(p).contains(sc.mouse)).min_by(|a, b| a.depth.total_cmp(&b.depth)).map(|p| p.sel);
    let s = sc.s;
    let select_pulse = crate::tweak::tweaks().map.select_pulse;
    // Selection and hover brackets.
    for p in &picks {
        let pulse = 1.0 + 0.15 * (w.time as f32 * select_pulse).sin();
        if Some(p.sel) == mv.sel {
            pen.out.extend(bracket(p.pos, (p.r * 0.8 + 3.0 * s) * pulse, ACCENT, s));
        } else if Some(p.sel) == hover {
            pen.out.extend(bracket(p.pos, p.r * 0.8 + 2.0 * s, fade(TEXT, 0.7), s));
        }
    }
    // Click targets, far first, so the nearest wins.
    let mut picks = picks;
    picks.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    pen.out.extend(picks.iter().map(|p| Widget::Hot { r: hot_rect(p), msg: Msg::MapSelect(Some(p.sel)) }));
    let mut v = pen.out;
    v.extend(chrome(w, sc));
    v.extend(sel_panel(w, sc));
    if w.view.help {
        v.extend(help(sc));
    }
    v
}

// DECISION map-focus-marker [deliberate]: The system map always marks its focus point: a reticle, range rings at round distances in the focus's own horizontal plane (labelled, each set fading in and out smoothly as the zoom changes, never popping at a threshold), and a stalk down to the system plane with the height.
//   why: the player asked for scale and distance indicators at the focused point, so the view always centres on something visible and distances read at a glance.
fn focus_marker(pen: &mut Pen, f: Vec3) {
    let s = pen.sc.s;
    let ppu = pen.scale_at(f);
    if ppu <= 0.0 {
        return;
    }
    let c = Vec4::new(0.55, 0.95, 1.0, 1.0);
    // Rings at round distances (1, 2, 5 x 10^n), each fading in and out by
    // its own size on screen: zooming out, the innermost goes first, and
    // new ones grow in from the edge.
    let right = sys_right(pen.cam);
    let along = Vec3::new(right.x, 0.0, right.z).normalize_or(Vec3::X);
    let smooth = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let raw = pen.sc.h * 0.11 / ppu;
    let lo = 10f32.powf((pen.sc.h * 0.02 / ppu).log10().floor());
    let rings: Vec<(f32, f32)> = (0..7)
        .flat_map(|d| [1.0, 2.0, 5.0].map(|m| lo * 10f32.powi(d) * m))
        .filter_map(|r| {
            let px = r * ppu;
            let a = 0.34 * smooth(14.0 * s, 40.0 * s, px) * (1.0 - smooth(pen.sc.h * 0.52, pen.sc.h * 0.98, px));
            (a > 0.005).then_some((r, a))
        })
        .collect();
    for &(r, a) in &rings {
        pen.circle(f, r, Quat::IDENTITY, fade(c, a), s * 0.9, 96);
        if a > 0.04 {
            if let Some(p) = pen.at(f + along * r) {
                pen.label(p + Vec2::new(2.0 * s, -9.0 * s), fmt_km(r), fade(c, (a * 2.2).min(0.75)));
            }
        }
    }
    let step = nice(raw);
    // Cross hairs through the focus, in its plane.
    let arm = step * 0.35;
    pen.seg(f - Vec3::X * arm, f + Vec3::X * arm, fade(c, 0.7), s);
    pen.seg(f - Vec3::Z * arm, f + Vec3::Z * arm, fade(c, 0.7), s);
    if let Some(p) = pen.at(f) {
        pen.out.push(disc(p, 1.8 * s, fade(c, 0.95), fade(c, 0.5)));
    }
    // Height off the system plane.
    if f.y.abs() > step * 0.05 {
        let base = Vec3::new(f.x, 0.0, f.z);
        pen.dashes(f, base, fade(c, 0.5), s, 12, 0.0);
        pen.circle(base, step * 0.25, Quat::IDENTITY, fade(c, 0.4), s, 24);
        if let Some(p) = pen.at(f.lerp(base, 0.5)) {
            pen.label(p + Vec2::new(3.0 * s, -4.0 * s), format!("{}{}", if f.y > 0.0 { "+" } else { "-" }, fmt_km(f.y.abs())), fade(c, 0.85));
        }
    }
}

/// Title, scope tabs and the control hints.
fn chrome(w: &World, sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let mv = &w.view.map;
    // What it reads as: the galaxy once the view is more than half risen into it.
    let scope = if galaxy_blend(w) >= 0.5 { MapScope::Galaxy } else { MapScope::System };
    let mut v = vec![];
    let r = Rect::new(8.0 * s, 8.0 * s, 190.0 * s, l * 3.0 + 6.0 * s);
    v.extend(panel(r));
    let title = match scope {
        MapScope::System => format!("{} SYSTEM", w.sys(mv.sys).name),
        MapScope::Galaxy => "THE GALAXY".to_string(),
    };
    v.extend(labelled(r.x + 4.0 * s, r.y + 4.0 * s, s, if scope == MapScope::System { Icon::Star } else { Icon::Route }, title, ACCENT));
    let sub = match scope {
        MapScope::System if mv.sys == w.here() => "YOU ARE HERE".to_string(),
        MapScope::System => match w.galaxy.route(w.here(), mv.sys) {
            Some(r) => format!("{} JUMP{} AWAY", r.len(), if r.len() == 1 { "" } else { "S" }),
            None => "NO ROUTE".to_string(),
        },
        MapScope::Galaxy => format!("{} SYSTEMS  {} FACTIONS", w.galaxy.systems.len(), w.galaxy.factions.len()),
    };
    v.push(text(r.x + 15.0 * s, r.y + 4.0 * s + l, sub, DIM));
    let bw = 60.0 * s;
    let by = r.y + 4.0 * s + 2.0 * l - s;
    v.push(button(Rect::new(r.x + 4.0 * s, by, bw, l), "SYSTEM", Msg::MapScope(MapScope::System), scope != MapScope::System));
    v.push(button(Rect::new(r.x + 8.0 * s + bw, by, bw, l), "GALAXY", Msg::MapScope(MapScope::Galaxy), scope != MapScope::Galaxy));
    v.push(button(Rect::new(r.x + 12.0 * s + 2.0 * bw, by, 50.0 * s, l), "CLOSE", Msg::ToggleMap, true));
    if scope == MapScope::Galaxy {
        // Faction legend.
        let n = w.galaxy.factions.len() as f32;
        let lr = Rect::new(8.0 * s, sc.h - l * (n + 1.0) - 14.0 * s, 170.0 * s, l * (n + 1.0) + 4.0 * s);
        v.extend(panel(lr));
        v.push(text(lr.x + 4.0 * s, lr.y + 3.0 * s, "FACTIONS", DIM));
        for (i, &f) in w.galaxy.factions.iter().enumerate() {
            let y = lr.y + 3.0 * s + l * (i + 1) as f32;
            v.push(emblem(lr.x + 4.0 * s, y - s, rgb(f.color())));
            v.push(text(lr.x + 15.0 * s, y, format!("{} {:+.0}", clip(&f.name(), 20), w.player.standing(f)), rgb(f.color())));
        }
    }
    v
}

// ---- the system ----------------------------------------------------------------------

fn system(w: &World, pen: &mut Pen, sid: SysId) -> Vec<Pick> {
    let sys = w.sys(sid);
    let s = pen.sc.s;
    let t = w.time as f32;
    let extent = sys.extent();
    let mut picks = vec![];
    let here = sid == w.here();
    let tw = crate::tweak::tweaks();
    let k = &tw.map;

    // The ecliptic: faint range rings and spokes (the focus marker's rings
    // carry the distances).
    let step = nice(extent / 5.0);
    let mut r = step;
    while r <= extent + step * 0.5 {
        pen.circle(Vec3::ZERO, r, Quat::IDENTITY, fade(GRID, 0.09), s, 96);
        r += step;
    }
    for i in 0..12 {
        let a = i as f32 / 12.0 * TAU;
        let d = Vec3::new(a.cos(), 0.0, a.sin());
        pen.seg(d * sys.star.radius * 2.0, d * (r - step), fade(GRID, 0.06), s);
    }

    // DECISION gate-lanes [deliberate]: On the system map each gate's dashed lane points exactly along the galaxy map's line to its neighbour, height included, so zooming out carries it into that line.
    //   why: the player saw the system map's lanes (drawn flat, out from the star) point other ways than the galaxy map's lines.
    // Lanes out: each gate points a dashed line toward its neighbour.
    for g in w.gates.values().filter(|g| g.system == sid) {
        let out = (w.sys(g.to).map3() - w.sys(sid).map3()).normalize_or_zero();
        pen.dashes(g.pos, g.pos + out * extent * 0.35, fade(GATE_C, 0.35), s, 6, t * k.lane_march);
    }

    // Asteroid fields: the rocks themselves, and a ring round each field.
    for (k, &fi) in w.sys(sid).fields.iter().enumerate() {
        let f = &w.galaxy.fields[fi];
        pen.circle(f.center, f.radius * 1.3, Quat::IDENTITY, fade(Vec4::new(0.8, 0.7, 0.55, 1.0), 0.25), s, 32);
        if let Some(p) = pen.at(f.center + Vec3::Y * f.radius * 1.4) {
            pen.centred(p, &format!("ASTEROID FIELD {}", (b'A' + k as u8) as char), fade(Vec4::new(0.85, 0.75, 0.6, 1.0), 0.75));
        }
        if let Some(p) = pen.at(f.center) {
            let r = (f.radius * px_per_unit(pen.cam, pen.sc.h, f.center)).clamp(8.0 * s, 40.0 * s);
            picks.push(Pick { pos: p, depth: pen.cam.depth(f.center), r, sel: MapSel::Object(Target::Field(fi as u16)) });
        }
    }
    for a in w.asteroids.values().filter(|a| a.system == sid) {
        if let Some(p) = pen.at(a.pos) {
            pen.out.push(Widget::Fill { r: Rect::new(p.x - s * 0.5, p.y - s * 0.5, s.max(1.0), s.max(1.0)), c: Vec4::new(0.75, 0.65, 0.55, 0.8) });
        }
    }

    // The star.
    let sc_star = sys.star.color;
    if let Some(p) = pen.at(Vec3::ZERO) {
        // The star itself is rendered; this is the label and a soft halo.
        let rs = sys.star.radius.max(k.lod_star * s / pen.scale_at(Vec3::ZERO)) * pen.scale_at(Vec3::ZERO);
        let c = rgb(sc_star);
        let flicker = 1.0 + 0.04 * (t * 3.1).sin();
        pen.out.push(glow(p, rs * 5.0 * flicker, fade(c, 0.07)));
        pen.centred(p + Vec2::new(0.0, rs + 4.0 * s), sys.star.class.to_uppercase(), fade(c.lerp(Vec4::ONE, 0.4), 0.85));
        picks.push(Pick { pos: p, depth: pen.cam.depth(Vec3::ZERO), r: rs.max(8.0 * s), sel: MapSel::Star(sid) });
    }

    // Planets: orbits, lit globes, rings.
    for (i, pl) in sys.planets.iter().enumerate() {
        let tint = rgb(pl.kind.tint());
        let q = Quat::from_rotation_x(pl.incline);
        pen.circle(Vec3::ZERO, pl.orbit, q, fade(tint.lerp(GRID, 0.5), 0.3), s, 128);
        let pos = pl.pos(w.time);
        pen.stalk(pos, tint, 0.0);
        let Some(p) = pen.at(pos) else { continue };
        // The globe is rendered (at least map.lod_planet across); label under it.
        let rp = lod(pl.radius, k.lod_planet, s, pen.scale_at(pos)) * pen.scale_at(pos);
        let target = Target::Planet(sid, i as u8);
        let col = if w.view.target == Some(target) { ACCENT } else { fade(tint.lerp(Vec4::ONE, 0.5), 0.9) };
        pen.centred(p + Vec2::new(0.0, rp + 3.0 * s), pl.name.to_uppercase(), col);
        pen.centred(p + Vec2::new(0.0, rp + 3.0 * s + pen.sc.line()), pl.kind.name().to_uppercase(), fade(DIM, 0.7));
        picks.push(Pick { pos: p, depth: pen.cam.depth(pos), r: rp.max(7.0 * s), sel: MapSel::Object(target) });
    }

    // Sites you've found.
    for site in w.sites.values().filter(|x| x.system == sid && x.found() && x.cleared == 0) {
        pen.stalk(site.pos, SITE_C, 300.0);
        let Some(p) = pen.at(site.pos) else { continue };
        let k = 4.0 * s;
        for (a, b) in [(Vec2::new(0.0, -k), Vec2::new(k, 0.0)), (Vec2::new(k, 0.0), Vec2::new(0.0, k)), (Vec2::new(0.0, k), Vec2::new(-k, 0.0)), (Vec2::new(-k, 0.0), Vec2::new(0.0, -k))] {
            pen.out.push(line(p + a, p + b, SITE_C, s));
        }
        pen.label(p + Vec2::new(k + 3.0 * s, -3.0 * s), site.name.to_uppercase(), fade(SITE_C, 0.85));
        picks.push(Pick { pos: p, depth: pen.cam.depth(site.pos), r: 7.0 * s, sel: MapSel::Object(Target::Site(site.id)) });
    }

    // Gates.
    for g in w.gates.values().filter(|g| g.system == sid) {
        pen.stalk(g.pos, GATE_C, 400.0);
        let Some(p) = pen.at(g.pos) else { continue };
        pen.out.push(glow(p, 9.0 * s, fade(GATE_C, 0.12)));
        let on_route = w.view.route.first() == Some(&g.to) && here;
        pen.label(p + Vec2::new(7.0 * s, -3.0 * s), format!("> {}", w.sys(g.to).name), if on_route { ROUTE_C } else { fade(GATE_C, 0.85) });
        picks.push(Pick { pos: p, depth: pen.cam.depth(g.pos), r: 7.0 * s, sel: MapSel::Object(Target::Gate(g.id)) });
    }

    // Stations and your facilities.
    for st in w.stations.values().filter(|st| st.system == sid) {
        let c = rgb(st.faction.color());
        pen.stalk(st.pos, c, 400.0);
        let Some(p) = pen.at(st.pos) else { continue };
        pen.out.push(glow(p, 10.0 * s, fade(c, 0.12)));
        let col = if hostile_to_player(w, st.faction) { BAD } else { c.lerp(Vec4::ONE, 0.35) };
        pen.label(p + Vec2::new(7.0 * s, -3.0 * s), st.name.to_uppercase(), col);
        pen.label(p + Vec2::new(7.0 * s, -3.0 * s + pen.sc.line()), st.kind.name().to_uppercase(), fade(DIM, 0.7));
        picks.push(Pick { pos: p, depth: pen.cam.depth(st.pos), r: 7.0 * s, sel: MapSel::Object(Target::Station(st.id)) });
    }
    for f in w.facilities.values().filter(|f| f.system == sid) {
        let Some(p) = pen.at(f.pos) else { continue };
        pen.out.push(Widget::Icon { at: p - Vec2::splat(4.5 * s), icon: Icon::Factory, tint: Vec4::ONE, scale: 1.0 });
        picks.push(Pick { pos: p, depth: pen.cam.depth(f.pos), r: 6.0 * s, sel: MapSel::Object(Target::Facility(f.id)) });
    }
    for b in w.battles.values().filter(|b| b.system == sid) {
        if let Some(p) = pen.at(b.pos) {
            let k = 1.0 + 0.3 * (t * 4.0).sin().abs();
            pen.out.push(glow(p, 16.0 * s * k, Vec4::new(1.0, 0.5, 0.2, 0.25)));
            pen.out.extend(labelled(p.x - 4.0 * s, p.y + 8.0 * s, s, Icon::Warning, "BATTLE", Vec4::new(1.0, 0.7, 0.35, 1.0)));
        }
    }

    // Traffic: only your own system is on your scope.
    if here {
        if let Some(me) = w.player_ship() {
            for o in w.ships.values().filter(|o| o.system == sid && o.id != me.id) {
                let Some(p) = pen.at(o.body.pos) else { continue };
                // The ship is rendered; a stance-coloured ring says whose it is.
                let c = stance_color(w, me, Target::Ship(o.id));
                let k = if hostile(w, me, o) { 5.5 } else { 4.5 } * s;
                pen.out.extend(ring(p, k, fade(c, 0.75), s * 0.8));
                if o.legend.is_some() {
                    pen.label(p + Vec2::new(3.0 * s, -10.0 * s), "*", GOLD);
                }
                picks.push(Pick { pos: p, depth: pen.cam.depth(o.body.pos), r: 5.0 * s, sel: MapSel::Object(Target::Ship(o.id)) });
            }
            for c in w.creatures.values().filter(|c| c.system == sid) {
                if let Some(p) = pen.at(c.body.pos) {
                    pen.out.push(disc(p, 1.5 * s, Vec4::new(0.5, 1.0, 1.0, 0.9), Vec4::new(0.5, 1.0, 1.0, 0.3)));
                }
            }
            course(w, pen, me);
            // You.
            pen.stalk(me.body.pos, ACCENT, 250.0);
            if let Some(p) = pen.at(me.body.pos) {
                let pulse = 1.0 + 0.25 * (t * 3.0).sin();
                pen.out.push(glow(p, 12.0 * s * pulse, fade(ACCENT, 0.35)));
                if let Some(q) = pen.at(me.body.pos + me.body.vel * 30.0 + me.body.forward() * 10.0) {
                    let d = (q - p).normalize_or_zero();
                    let tip = p + d * 9.0 * s;
                    pen.out.push(line(p, tip, ACCENT, s));
                    pen.out.push(line(tip, tip - d * 3.0 * s + d.perp() * 2.5 * s, ACCENT, s));
                    pen.out.push(line(tip, tip - d * 3.0 * s - d.perp() * 2.5 * s, ACCENT, s));
                }
                pen.out.extend(ring(p, 5.5 * s, ACCENT, s));
                pen.label(p + Vec2::new(7.0 * s, 4.0 * s), "YOU", ACCENT);
                picks.push(Pick { pos: p, depth: pen.cam.depth(me.body.pos), r: 8.0 * s, sel: MapSel::Object(Target::Ship(me.id)) });
            }
        }
    }
    picks
}

/// Where the autopilot is taking you: a marching dashed line.
fn course(w: &World, pen: &mut Pen, me: &Ship) {
    let s = pen.sc.s;
    let t = w.time as f32;
    let from = me.body.pos;
    if !w.view.autopilot {
        if let Some(p) = w.view.target.filter(|t| w.target_system(*t) == Some(me.system)).and_then(|t| w.target_pos(t)) {
            pen.seg(from, p, fade(ACCENT, 0.2), s);
        }
        return;
    }
    let dest = match w.view.heading {
        Some(dir) => Some(from + dir * w.sys(me.system).extent() * 0.4),
        None => crate::sim::step::autopilot_goal(w).map(|(sys, pos, _)| if sys == me.system { pos } else { crate::sim::ai::waypoint(w, me.system, sys, pos).0 }),
    };
    if let Some(d) = dest {
        let n = ((d - from).length() / 1500.0).clamp(4.0, 60.0) as usize;
        pen.dashes(from, d, Vec4::new(0.4, 1.0, 0.75, 0.9), s * 1.5, n, t * crate::tweak::tweaks().map.course_march);
        if let Some(p) = pen.at(d) {
            pen.out.push(glow(p, 6.0 * s, Vec4::new(0.4, 1.0, 0.75, 0.5)));
        }
    }
}

// ---- the galaxy ----------------------------------------------------------------------

/// The galactic core, off beyond the charted systems.
const CORE: Vec3 = Vec3::new(-150.0, -8.0, 110.0);

fn galaxy(w: &World, pen: &mut Pen) -> Vec<Pick> {
    let s = pen.sc.s;
    let t = w.time as f32;
    let here = w.here();
    let tw = crate::tweak::tweaks();
    let mk = &tw.map;
    let seed = w.galaxy.systems.iter().fold(0u64, |h, x| h.wrapping_mul(31).wrapping_add(x.name.len() as u64 + (x.map.x * 100.0) as u64));

    // Two spiral arms of dust and old stars round a bright core.
    if let Some(q) = pen.at(CORE) {
        let k = pen.scale_at(CORE);
        pen.out.push(glow(q, (90.0 * k).clamp(20.0, 900.0), Vec4::new(1.0, 0.8, 0.55, 0.16)));
        pen.out.push(glow(q, (30.0 * k).clamp(8.0, 300.0), Vec4::new(1.0, 0.9, 0.7, 0.35)));
    }
    for i in 0..mk.dust as i64 {
        let h = |k: i64| hash01(seed, i, k, 7);
        let arm = (i % 2) as f32 * PI;
        let rr = 6.0 + h(0).powf(0.7) * 260.0;
        let a = arm + rr * 0.022 + (h(1) - 0.5) * (0.9 - rr / 400.0);
        let thick = 6.0 * (1.0 - rr / 300.0).max(0.15);
        let p = CORE + Vec3::new(a.cos() * rr, (h(2) - 0.5) * thick, a.sin() * rr);
        let Some(q) = pen.at(p) else { continue };
        if q.x < 0.0 || q.y < 0.0 || q.x > pen.sc.w || q.y > pen.sc.h {
            continue;
        }
        let warm = (1.0 - rr / 120.0).clamp(0.0, 1.0);
        let c = Vec4::new(0.55, 0.7, 1.0, 1.0).lerp(Vec4::new(1.0, 0.85, 0.6, 1.0), warm);
        // Every so often a wisp of glowing gas along the arm.
        if i % 9 == 0 {
            let gas = Vec4::new(0.45, 0.35, 0.9, 1.0).lerp(Vec4::new(1.0, 0.6, 0.45, 1.0), warm);
            pen.out.push(glow(q, (14.0 * pen.scale_at(p)).clamp(6.0, 160.0), fade(gas, 0.05)));
        }
        let k = if h(3) > 0.9 { 2.0 } else { 1.0 } * s.min(2.0).max(1.5);
        let tw = 0.7 + 0.3 * (t * (1.0 + h(4) * 2.0) + h(5) * TAU).sin();
        pen.out.push(Widget::Fill { r: Rect::new(q.x.floor(), q.y.floor(), k, k), c: fade(c, (0.3 + 0.5 * h(6)) * tw) });
    }

    // The galactic plane.
    for i in -8..=8 {
        let x = i as f32 * 10.0;
        let a = if i % 5 == 0 { 0.1 } else { 0.045 };
        pen.seg(Vec3::new(x, 0.0, -80.0), Vec3::new(x, 0.0, 80.0), fade(GRID, a), s);
        pen.seg(Vec3::new(-80.0, 0.0, x), Vec3::new(80.0, 0.0, x), fade(GRID, a), s);
    }

    // Lanes, with traffic pulses along the plotted route.
    let route: Vec<SysId> = std::iter::once(here).chain(w.view.route.iter().copied()).collect();
    let preview = match w.view.map.sel {
        Some(MapSel::System(to)) if to != here && w.view.route.is_empty() => w.galaxy.route(here, to).map(|r| std::iter::once(here).chain(r).collect::<Vec<_>>()),
        _ => None,
    };
    for sys in &w.galaxy.systems {
        for &o in &sys.lanes {
            if o.0 < sys.id.0 {
                continue;
            }
            let (a, b) = (sys.map3(), w.sys(o).map3());
            let on = |r: &[SysId]| r.windows(2).any(|p| (p[0] == sys.id && p[1] == o) || (p[1] == sys.id && p[0] == o));
            if on(&route) {
                pen.seg(a, b, ROUTE_C, 2.0 * s);
            } else if preview.as_deref().is_some_and(on) {
                pen.dashes(a, b, fade(ACCENT, 0.8), s, 8, t * mk.preview_march);
            } else {
                pen.seg(a, b, fade(Vec4::new(0.45, 0.6, 0.75, 1.0), 0.5), s);
            }
        }
    }
    for (k, p) in route.windows(2).enumerate() {
        let (a, b) = (w.sys(p[0]).map3(), w.sys(p[1]).map3());
        for j in 0..3 {
            let f = ((t * mk.route_pulse + j as f32 / 3.0 + k as f32 * 0.17) % 1.0).abs();
            if let Some(q) = pen.at(a.lerp(b, f)) {
                pen.out.push(glow(q, 4.0 * s, fade(ROUTE_C, 0.8)));
            }
        }
    }

    // The systems.
    let missions: Vec<SysId> = w
        .player
        .missions
        .iter()
        .filter_map(|m| match m.kind {
            MissionKind::Bounty { system, .. } => Some(system),
            MissionKind::Deliver { to, .. } | MissionKind::Procure { to, .. } => w.stations.get(&to).map(|s| s.system),
        })
        .collect();
    let mut picks = vec![];
    for sys in &w.galaxy.systems {
        let pos = sys.map3();
        let fc = rgb(sys.owner.color());
        pen.stalk(pos, fc, 0.0);
        pen.circle(Vec3::new(pos.x, 0.0, pos.z), 2.4, Quat::IDENTITY, fade(fc, 0.6), s, 24);
        let Some(p) = pen.at(pos) else { continue };
        let c = rgb(sys.star.color);
        let rs = (sys.star.radius / 2200.0 * 0.6 * pen.scale_at(pos)).clamp(2.5 * s, 14.0 * s);
        pen.out.push(glow(p, rs * 5.0, fade(c, 0.18)));
        pen.out.push(glow(p, rs * 2.2, fade(c, 0.45)));
        pen.out.push(disc(p, rs, Vec4::ONE, c));
        if sys.id == here {
            let k = (t * 1.2).fract();
            pen.out.extend(ring(p, rs * 2.0 + k * 14.0 * s, fade(ACCENT, 1.0 - k), s));
        }
        let l = pen.sc.line();
        let name_c = if sys.id == here { ACCENT } else { TEXT };
        let mut y = p.y + rs + 4.0 * s;
        pen.centred(Vec2::new(p.x, y), sys.name.to_uppercase(), name_c);
        y += l;
        pen.out.push(emblem(p.x - pen.sc.text_w(&sys.owner.short(), 1.0) * 0.5 - 11.0 * s, y - s, fc));
        pen.centred(Vec2::new(p.x, y), sys.owner.short().to_uppercase(), fade(fc.lerp(Vec4::ONE, 0.3), 0.9));
        // Flags above the star.
        let mut flags: Vec<(Icon, Vec4)> = vec![];
        if missions.contains(&sys.id) {
            flags.push((Icon::Mission, GOLD));
        }
        if sys.owner.is_pirate() && hostile_to_player(w, sys.owner) {
            flags.push((Icon::Skull, BAD));
        }
        if w.battles.values().any(|b| b.system == sys.id) {
            flags.push((Icon::Warning, Vec4::new(1.0, 0.7, 0.35, 1.0)));
        }
        let n = flags.len() as f32;
        for (i, (ic, tint)) in flags.into_iter().enumerate() {
            let x = p.x - n * 5.5 * s + i as f32 * 11.0 * s;
            pen.out.push(Widget::Icon { at: Vec2::new(x, p.y - rs - 12.0 * s), icon: ic, tint, scale: 1.0 });
        }
        picks.push(Pick { pos: p, depth: pen.cam.depth(pos), r: (rs + 4.0 * s).max(9.0 * s), sel: MapSel::System(sys.id) });
    }
    picks
}

fn ring(c: Vec2, r: f32, col: Vec4, s: f32) -> Vec<Widget> {
    let n = 32;
    (0..n)
        .map(|i| {
            let a0 = i as f32 / n as f32 * TAU;
            let a1 = (i + 1) as f32 / n as f32 * TAU;
            line(c + Vec2::new(a0.cos(), a0.sin()) * r, c + Vec2::new(a1.cos(), a1.sin()) * r, col, s)
        })
        .collect()
}

// ---- the selection panel ---------------------------------------------------------------

fn sel_panel(w: &World, sc: &Screen) -> Vec<Widget> {
    let Some(sel) = w.view.map.sel else { return vec![] };
    let s = sc.s;
    let l = sc.line();
    let mut rows: Vec<(String, Vec4)> = vec![];
    let mut buttons: Vec<(String, Msg, bool)> = vec![];
    let me = w.player_ship();
    let here = w.here();
    let title: (String, Vec4);
    match sel {
        MapSel::System(id) => {
            let sys = w.sys(id);
            title = (format!("{} SYSTEM", sys.name), ACCENT);
            rows.push((sys.star.class.to_uppercase(), rgb(sys.star.color)));
            rows.push((format!("{} {:+.0}", clip(&sys.owner.name(), 22), w.player.standing(sys.owner)), rgb(sys.owner.color())));
            let jumps = if id == here { "YOU ARE HERE".to_string() } else { w.galaxy.route(here, id).map_or("NO ROUTE".into(), |r| format!("{} JUMP{}", r.len(), if r.len() == 1 { "" } else { "S" })) };
            rows.push((jumps, if id == here { ACCENT } else { TEXT }));
            rows.push((format!("{} PLANET{}", sys.planets.len(), if sys.planets.len() == 1 { "" } else { "S" }), DIM));
            for st in w.stations.values().filter(|st| st.system == id) {
                rows.push((format!("{} {}", clip(&st.name, 12), st.kind.name()).to_uppercase(), if hostile_to_player(w, st.faction) { BAD } else { rgb(st.faction.color()) }));
            }
            if sys.owner.is_pirate() && hostile_to_player(w, sys.owner) {
                rows.push(("PIRATES: THEY SHOOT FIRST".into(), BAD));
            }
            if let Some(f) = sys.fauna {
                rows.push((format!("FAUNA: {}", if f == CreatureKind::LumenRay { "LUMEN RAYS" } else { "VOID EELS" }), Vec4::new(0.5, 1.0, 1.0, 0.9)));
            }
            if id != here {
                buttons.push(("PLOT ROUTE".into(), Msg::PlotRoute(id), true));
            }
            buttons.push(("VIEW SYSTEM".into(), Msg::MapShow(id), true));
        }
        MapSel::Star(id) => {
            let sys = w.sys(id);
            title = (format!("{} (STAR)", sys.name), rgb(sys.star.color));
            rows.push((sys.star.class.to_uppercase(), DIM));
            rows.push((format!("RADIUS {}", fmt_km(sys.star.radius)), DIM));
            rows.push((format!("{} PLANETS  {} STATIONS", sys.planets.len(), w.stations.values().filter(|s| s.system == id).count()), DIM));
            if id != here {
                buttons.push(("PLOT ROUTE".into(), Msg::PlotRoute(id), true));
            }
        }
        MapSel::Object(t) => {
            let col = me.map_or(TEXT, |m| stance_color(w, m, t));
            title = (clip(&w.target_name(t), 28), col);
            let sys = w.target_system(t);
            if let (Some(m), Some(p)) = (me, w.target_pos(t)) {
                if sys == Some(m.system) {
                    rows.push((format!("RANGE {}", fmt_dist(p.distance(m.body.pos))), DIM));
                } else if let Some(sid) = sys {
                    let n = w.galaxy.route(here, sid).map_or(0, |r| r.len());
                    rows.push((format!("{} SYSTEM, {} JUMP{}", w.sys(sid).name, n, if n == 1 { "" } else { "S" }), DIM));
                }
            }
            match t {
                Target::Station(id) => {
                    if let Some(st) = w.stations.get(&id) {
                        rows.push((st.faction.name().to_uppercase(), rgb(st.faction.color())));
                        rows.push((format!("STANDING {:+.0}", w.player.standing(st.faction)), DIM));
                    }
                }
                Target::Planet(sid, i) => {
                    if let Some(pl) = w.planet(sid, i) {
                        rows.push((format!("ORBIT {}  RADIUS {}", fmt_km(pl.orbit), fmt_km(pl.radius)), DIM));
                        if pl.ring {
                            rows.push(("RINGED".into(), DIM));
                        }
                    }
                }
                Target::Gate(id) => {
                    if let Some(g) = w.gates.get(&id) {
                        rows.push((format!("LEADS TO {}", w.sys(g.to).name).to_uppercase(), GATE_C));
                    }
                }
                Target::Ship(id) => {
                    if let (Some(o), Some(m)) = (w.ships.get(&id), me) {
                        rows.push((format!("{} {}", o.faction.short(), if hostile(w, m, o) { "HOSTILE" } else { "" }), stance_color(w, m, t)));
                        rows.push((format!("{} M/S", o.body.vel.length() as i32), DIM));
                    }
                }
                _ => {}
            }
            let fight = match t {
                Target::Ship(id) => me.zip(w.ships.get(&id)).is_some_and(|(m, o)| hostile(w, m, o)),
                _ => false,
            };
            buttons.push(("APPROACH".into(), Msg::Approach(t), true));
            if fight {
                buttons.push(("ATTACK".into(), Msg::Engage(t), true));
            }
            buttons.push(("SET TARGET".into(), Msg::SetTarget(t), w.view.target != Some(t)));
        }
    }
    buttons.push(("CENTRE VIEW".into(), Msg::MapFocus, true));
    let pw = 180.0 * s;
    let h = l * (rows.len() as f32 + 1.0) + (l + 3.0 * s) * buttons.len() as f32 + 10.0 * s;
    let r = Rect::new(sc.w - pw - 8.0 * s, 8.0 * s, pw, h);
    let mut v: Vec<Widget> = panel(r).into();
    v.push(text(r.x + 4.0 * s, r.y + 4.0 * s, title.0, title.1));
    for (i, (t, c)) in rows.iter().enumerate() {
        v.push(text(r.x + 4.0 * s, r.y + 4.0 * s + l * (i + 1) as f32, t.clone(), *c));
    }
    let y0 = r.y + 8.0 * s + l * (rows.len() + 1) as f32;
    for (i, (label, msg, on)) in buttons.into_iter().enumerate() {
        v.push(button(Rect::new(r.x + 4.0 * s, y0 + (l + 3.0 * s) * i as f32, r.w - 8.0 * s, l + s), label, msg, on));
    }
    v
}

fn help(sc: &Screen) -> Vec<Widget> {
    let s = sc.s;
    let l = sc.line();
    let lines = [
        "LMB DRAG    ORBIT THE VIEW",
        "RMB DRAG    PAN  (OR WASD/ARROWS)",
        "SHIFT DRAG  RAISE / LOWER THE FOCUS",
        "MMB DRAG    (OR SPACE / X)",
        "WHEEL       ZOOM",
        "CLICK       SELECT",
        "PRESS       RADIAL MENU OF COMMANDS",
        "DBL-CLICK   CENTRE ON IT",
        "TAB         SYSTEM / GALAXY",
        "F           CENTRE ON SELECTION",
        "C           CENTRE ON YOU",
        "M / ESC     BACK TO FLIGHT",
        "- / =       UI SCALE  H HELP",
    ];
    let r = Rect::new(8.0 * s, 8.0 * s + l * 3.0 + 16.0 * s, 170.0 * s, l * lines.len() as f32 + 6.0 * s);
    let mut v: Vec<Widget> = panel(r).into();
    v.extend(lines.iter().enumerate().map(|(i, t)| text(r.x + 4.0 * s, r.y + 3.0 * s + l * i as f32, *t, DIM)));
    v
}
