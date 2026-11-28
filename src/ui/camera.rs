//! Camera math shared by the renderer and the HUD (for projecting markers).
//! Rendering is camera-relative: the eye sits at the origin, so far-flung
//! coordinates never lose float precision near the viewer.

use crate::sim::world::{MapCam, World};
use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};

// DECISION camera-relative [deliberate]: Rendering is camera-relative, with the eye at the origin, a 66-degree vertical field of view and a 400 km far plane.
//   why: coordinates far from the origin keep their precision near the viewer.
pub const FOV_Y: f32 = 1.15;
pub const NEAR: f32 = 0.5;
pub const FAR: f32 = 400_000.0;

#[derive(Clone, Copy, Debug)]
pub struct CamMats {
    pub eye: Vec3,
    /// Rotation-only view (camera-relative world → view).
    pub view: Mat4,
    pub proj: Mat4,
    pub view_proj: Mat4,
}

pub fn camera(w: &World, aspect: f32) -> CamMats {
    let c = w.view.cam;
    let view = Mat4::from_quat(c.rot.inverse());
    let proj = perspective_gl(FOV_Y, aspect, NEAR, FAR);
    CamMats { eye: c.pos, view, proj, view_proj: proj * view }
}

/// Right-handed perspective with OpenGL's [-1, 1] clip depth.
pub fn perspective_gl(fov_y: f32, aspect: f32, n: f32, f: f32) -> Mat4 {
    let t = 1.0 / (fov_y * 0.5).tan();
    Mat4::from_cols_array(&[t / aspect, 0.0, 0.0, 0.0, 0.0, t, 0.0, 0.0, 0.0, 0.0, (f + n) / (n - f), -1.0, 0.0, 0.0, 2.0 * f * n / (n - f), 0.0])
}

/// The map's orbit camera, with near and far planes scaled to its distance.
pub fn map_camera(c: &MapCam, aspect: f32) -> CamMats {
    let view = Mat4::from_quat(c.rot().inverse());
    let proj = perspective_gl(FOV_Y * 0.8, aspect, c.dist * 0.01, c.dist * 40.0);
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
        screen_h / (2.0 * d.max(1e-3) * (FOV_Y * 0.5).tan())
    }
}
