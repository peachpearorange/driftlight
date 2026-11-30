//! Stars and planets. Their surfaces are drawn per pixel by the renderer
//! (`render::planets`), from maps baked on the GPU; the models here are only
//! low-poly stand-ins for tools and tests that want a mesh.

use crate::geom::Shape;
use crate::gfx::materials::Mat;
use crate::gfx::model::{part, Model};
use crate::sim::world::{Planet, PlanetKind, Star};
use glam::Vec3;

crate::tweaks! {
    /// How strong each planet kind's air is: rim light and shell glow, as a multiplier.
    pub struct AirTweaks {
        /// Air strength of terran and ocean worlds.
        terran: f32 = 1.0,
        /// Air strength of desert worlds.
        desert: f32 = 0.6,
        /// Air strength of ice worlds.
        ice: f32 = 0.5,
        /// Air strength of gas giants.
        gas: f32 = 0.7,
        /// Air strength of toxic worlds.
        toxic: f32 = 1.1,
        /// Air strength of ice giants.
        ice_giant: f32 = 0.9,
        /// Air strength of lava worlds.
        lava: f32 = 0.35,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        air: AirTweaks,
    }
}

/// Unit-radius stand-in sphere.
pub fn planet(p: &Planet) -> Model {
    let mat = match p.kind {
        PlanetKind::Gas | PlanetKind::Toxic | PlanetKind::IceGiant => Mat::PlanetGas,
        PlanetKind::Lava => Mat::PlanetLava,
        _ => Mat::PlanetRock,
    };
    Model::new().with(part(Shape::sphere(400, 1.0), mat).smooth())
}

// DECISION atmosphere-colours [inferred]: Each planet kind has its own air colour and strength: blue on terran and ocean worlds, amber on deserts and toxic worlds, pale blue on ice, red and faint on lava; barren worlds have none. (strengths: tweaks celestial.air)
/// Rim-light colour and strength of a planet's air, if it has any.
pub fn atmosphere(kind: PlanetKind) -> Option<(Vec3, f32)> {
    let t = crate::tweak::tweaks();
    let a = &t.celestial.air;
    match kind {
        PlanetKind::Terran | PlanetKind::Ocean => Some((Vec3::new(0.45, 0.68, 1.0), a.terran)),
        PlanetKind::Desert => Some((Vec3::new(1.0, 0.72, 0.48), a.desert)),
        PlanetKind::Ice => Some((Vec3::new(0.7, 0.88, 1.0), a.ice)),
        PlanetKind::Gas => Some((Vec3::new(0.85, 0.8, 0.7), a.gas)),
        PlanetKind::Toxic => Some((Vec3::new(1.0, 0.86, 0.5), a.toxic)),
        PlanetKind::IceGiant => Some((Vec3::new(0.55, 0.85, 1.0), a.ice_giant)),
        PlanetKind::Lava => Some((Vec3::new(1.0, 0.45, 0.25), a.lava)),
        PlanetKind::Barren => None,
    }
}

pub fn star(_s: &Star) -> Model {
    Model::new().with(part(Shape::sphere(400, 1.0), Mat::Star).smooth())
}
