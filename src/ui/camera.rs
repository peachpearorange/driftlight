//! Camera math shared by the renderer and the HUD (for projecting markers).
//! Rendering is camera-relative: the eye sits at the origin, so far-flung
//! coordinates never lose float precision near the viewer.

use crate::sim::world::{MapCam, World};
use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};

// DECISION camera-relative [deliberate]: Rendering is camera-relative, with the eye at the origin, a 66-degree vertical field of view and a 400 km far plane (the near plane moves; see dynamic-near-plane). (tweaks: camera.fov_y, camera.far)
//   why: coordinates far from the origin keep their precision near the viewer.
// DECISION dynamic-near-plane [deliberate]: The flight camera's near plane sits at half the clearance to the nearest solid thing (your ship, other ships, stations, gates, rocks, planets), between 0.5 m and 80 m; inside an asteroid field, among the scenery rubble, it stays at 0.5 m. (tweaks: camera.near_*)
//   why: depth precision goes as 1/near; a fixed 0.5 m near plane against a 400 km far plane left surfaces a few centimetres apart z-fighting on a station a few hundred metres off.
crate::tweaks! {
    pub struct Tweaks {
        /// Vertical field of view, radians.
        fov_y: f32 = 1.15,
        /// Far plane in flight, m.
        far: f32 = 400_000.0,
        /// Closest the near plane comes, m (also its place in the showroom and asteroid fields).
        near_min: f32 = 0.5,
        /// Farthest the near plane goes, m.
        near_max: f32 = 80.0,
        /// The near plane sits at this share of the clearance to the nearest solid thing.
        near_share: f32 = 0.5,
        /// Map camera near plane, as a share of its distance.
        map_near_share: f32 = 0.01,
        /// Closest the map camera's near plane comes, m.
        map_near_min: f32 = 0.3,
    }
}

/// Vertical field of view, radians.
pub fn fov_y() -> f32 {
    crate::tweak::tweaks().camera.fov_y
}

#[derive(Clone, Copy, Debug)]
pub struct CamMats {
    pub eye: Vec3,
    /// Rotation-only view (camera-relative world → view).
    pub view: Mat4,
    pub proj: Mat4,
    pub view_proj: Mat4,
}

/// How far out the near plane can go without clipping anything.
fn near_plane(w: &World, eye: glam::Vec3) -> f32 {
    use crate::sim::world::{Mode, STATION_RADIUS};
    let tw = crate::tweak::tweaks();
    let k = &tw.camera;
    let here = w.here();
    let sys = w.sys(here);
    // Among an asteroid field's scenery rubble it stays close in.
    if w.view.showroom.is_some() || sys.fields.iter().any(|&f| w.galaxy.fields[f].center.distance(eye) < w.galaxy.fields[f].radius * 1.4 + 400.0) {
        k.near_min
    } else {
        let docked = matches!(w.view.mode, Mode::Docked { .. } | Mode::Dead { .. });
        let gap = |p: glam::Vec3, r: f32| p.distance(eye) - r;
        let ships = w.ships.values().filter(|s| s.system == here && !(docked && s.is_player())).map(|s| gap(s.body.pos, s.stats().radius * 1.6));
        let stations = w.stations.values().filter(|s| s.system == here).map(|s| gap(s.pos, STATION_RADIUS * 1.8));
        let gates = w.gates.values().filter(|g| g.system == here).map(|g| gap(g.pos, 140.0));
        let rocks = w.asteroids.values().filter(|a| a.system == here).map(|a| gap(a.pos, a.radius * 1.5));
        let misc = w.facilities.values().filter(|f| f.system == here).map(|f| gap(f.pos, 60.0)).chain(w.creatures.values().filter(|c| c.system == here).map(|c| gap(c.body.pos, 60.0)));
        let worlds = sys.planets.iter().map(|p| gap(p.pos(w.time), p.radius * 1.1)).chain(std::iter::once(gap(glam::Vec3::ZERO, sys.star.radius * 1.1)));
        let sites = w.sites.values().filter(|s| s.system == here).map(|s| gap(s.pos, 3_000.0));
        let clear = ships.chain(stations).chain(gates).chain(rocks).chain(misc).chain(worlds).chain(sites).fold(f32::MAX, f32::min);
        (clear * k.near_share).max(k.near_min).min(k.near_max)
    }
}

pub fn camera(w: &World, aspect: f32) -> CamMats {
    let c = w.view.cam;
    let view = Mat4::from_quat(c.rot.inverse());
    let proj = perspective_gl(fov_y(), aspect, near_plane(w, c.pos), crate::tweak::tweaks().camera.far);
    CamMats { eye: c.pos, view, proj, view_proj: proj * view }
}

/// Right-handed perspective with OpenGL's [-1, 1] clip depth.
pub fn perspective_gl(fov_y: f32, aspect: f32, n: f32, f: f32) -> Mat4 {
    let t = 1.0 / (fov_y * 0.5).tan();
    Mat4::from_cols_array(&[t / aspect, 0.0, 0.0, 0.0, 0.0, t, 0.0, 0.0, 0.0, 0.0, (f + n) / (n - f), -1.0, 0.0, 0.0, 2.0 * f * n / (n - f), 0.0])
}

/// The map's orbit camera, with the near plane scaled to its distance and
/// the far plane out past any system.
pub fn map_camera(c: &MapCam, aspect: f32) -> CamMats {
    let tw = crate::tweak::tweaks();
    let k = &tw.camera;
    let view = Mat4::from_quat(c.rot().inverse());
    let proj = perspective_gl(fov_y(), aspect, (c.dist * k.map_near_share).max(k.map_near_min), (c.dist * 40.0).max(400_000.0) + c.dist * 2.0);
    CamMats { eye: c.eye(), view, proj, view_proj: proj * view }
}

impl CamMats {
    /// Screen pixels → world-space direction of the ray through them.
    pub fn ray(&self, px: Vec2, screen: Vec2) -> Vec3 {
        let ndc = Vec2::new(px.x / screen.x * 2.0 - 1.0, 1.0 - px.y / screen.y * 2.0);
        let inv = self.proj.inverse();
        let p = inv * glam::Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
        let dir_view = (p.xyz() / p.w).normalize_or_zero();
        self.view.inverse().transform_vector3(dir_view).normalize_or_zero()
    }

    /// Depth of `p` along the view axis (positive in front).
    pub fn depth(&self, p: Vec3) -> f32 {
        -(self.view * (p - self.eye).extend(1.0)).z
    }

    /// World position → screen pixels (and whether it's in front).
    pub fn project(&self, p: Vec3, screen: Vec2) -> Option<Vec2> {
        let clip = self.view_proj * (p - self.eye).extend(1.0);
        if clip.w <= 0.01 {
            return None;
        }
        let ndc = clip.xyz() / clip.w;
        Some(Vec2::new((ndc.x * 0.5 + 0.5) * screen.x, (0.5 - ndc.y * 0.5) * screen.y))
    }

    /// Screen pixels per world unit at distance `d` (for marker sizing).
    pub fn pixels_per_unit(&self, d: f32, screen_h: f32) -> f32 {
        screen_h / (2.0 * d.max(1e-3) * (fov_y() * 0.5).tan())
    }
}
