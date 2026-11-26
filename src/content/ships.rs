//! Ship designs. Each is a declarative list of convex parts in faction livery.
//! Conventions: -Z is the nose, +Y up. Units ≈ metres.

use crate::geom::Shape;
use crate::gfx::materials::Mat::{self, *};
use crate::gfx::model::{glow, part, GlowKind::*, Model};
use crate::sim::data::ShipClass;
use glam::{vec2, vec3, Vec3};

const HOT: Vec3 = Vec3::new(1.0, 0.65, 0.3);
const COLD: Vec3 = Vec3::new(0.4, 0.85, 1.0);
const PORT: Vec3 = Vec3::new(1.0, 0.2, 0.2);
const STARBOARD: Vec3 = Vec3::new(0.2, 1.0, 0.4);

fn nav_lights(m: Model, x: f32, y: f32, z: f32) -> Model {
    m.glow(glow(Blink, vec3(-x, y, z), PORT, 0.9)).glow(glow(Blink, vec3(x, y, z), STARBOARD, 0.9))
}

pub fn ship(class: ShipClass, f: u8) -> Model {
    let (paint, accent) = (Mat::Paint(f), Mat::Accent(f));
    match class {
        ShipClass::Wren => Model::new()
            .with(part(Shape::cylinder(8, 1.1, 6.0).taper(0.35).scale(vec3(1.0, 0.8, 1.0)), paint))
            .with(part(Shape::sphere(24, 0.9).scale(vec3(0.75, 0.55, 1.5)).at_xyz(0.0, 0.55, -1.4), Glass))
            .with(part(Shape::cuboid(2.6, 1.2, 1.8).at_xyz(0.0, 0.0, 3.0), DarkPlate))
            .with(part(Shape::frustum(8, 0.55, 0.7, 0.8).at_xyz(0.0, 0.0, 4.2), Chrome))
            .with(part(Shape::cylinder(8, 0.48, 0.15).at_xyz(0.0, 0.0, 4.62), EngineHot))
            .symmetric([
                part(Shape::wedge(3.0, 0.25, 2.4, 0.08).shear(vec2(-0.25, 0.0)).at_xyz(2.1, -0.2, 1.6), accent),
                part(Shape::cuboid(0.3, 0.9, 1.4).taper(0.4).at_xyz(3.5, 0.2, 2.2), paint),
            ])
            .glow(glow(Engine, vec3(0.0, 0.0, 4.9), HOT, 2.2))
            .pipe_lights(3.6, 0.6, 2.4),

        ShipClass::Kestrel => Model::new()
            .with(part(Shape::cone(6, 0.75, 3.5).at_xyz(0.0, 0.0, -4.6), paint))
            .with(part(Shape::cuboid(1.8, 1.0, 5.5).taper(0.55).at_xyz(0.0, 0.0, -0.2), paint))
            .with(part(Shape::sphere(24, 0.7).scale(vec3(0.8, 0.6, 1.8)).at_xyz(0.0, 0.55, -1.6), Glass))
            .with(part(Shape::cuboid(2.2, 1.1, 2.0).at_xyz(0.0, 0.0, 3.2), DarkPlate))
            .symmetric([
                part(Shape::wedge(4.5, 0.2, 3.2, 0.05).shear(vec2(-0.6, 0.0)).at_xyz(2.6, -0.1, 1.6), accent),
                part(Shape::cuboid(0.18, 1.6, 1.8).taper(0.3).shear(vec2(0.0, -0.3)).at_xyz(1.1, 1.0, 3.0), paint),
                part(Shape::cylinder(6, 0.12, 2.6).at_xyz(4.3, -0.15, 0.1), Chrome),
                part(Shape::cylinder(8, 0.55, 1.6).at_xyz(0.75, 0.0, 4.4), Grille),
                part(Shape::cylinder(8, 0.45, 0.12).at_xyz(0.75, 0.0, 5.25), EngineCold),
            ])
            .glows_symmetric([glow(Engine, vec3(0.75, 0.0, 5.5), COLD, 1.7)])
            .pipe_lights(4.6, 0.0, 1.2),

        ShipClass::Mule => Model::new()
            .with(part(Shape::wedge(4.0, 3.0, 4.0, 1.6).at_xyz(0.0, 0.4, -9.0), paint))
            .with(part(Shape::cuboid(3.4, 0.9, 1.6).taper(0.8).at_xyz(0.0, 1.3, -10.3), Glass))
            .with(part(Shape::cuboid(1.6, 1.6, 15.0).at_xyz(0.0, 0.0, -0.5), DarkPlate))
            .with_all((0..3).flat_map(|i| {
                let z = -4.5 + i as f32 * 4.3;
                [part(Shape::cuboid(3.4, 3.0, 3.8).at_xyz(-2.5, 0.0, z), if i == 1 { Hazard } else { accent }), part(Shape::cuboid(3.4, 3.0, 3.8).at_xyz(2.5, 0.0, z), if i == 1 { accent } else { Rust })]
            }))
            .with(part(Shape::cuboid(5.0, 3.6, 2.5).at_xyz(0.0, 0.0, 8.0), paint))
            .symmetric([
                part(Shape::frustum(8, 0.9, 1.2, 1.6).at_xyz(1.4, 0.8, 9.8), Chrome),
                part(Shape::frustum(8, 0.9, 1.2, 1.6).at_xyz(1.4, -0.8, 9.8), Chrome),
                part(Shape::cylinder(8, 0.8, 0.15).at_xyz(1.4, 0.8, 10.65), EngineHot),
                part(Shape::cylinder(8, 0.8, 0.15).at_xyz(1.4, -0.8, 10.65), EngineHot),
            ])
            .glows_symmetric([glow(Engine, vec3(1.4, 0.8, 11.0), HOT, 2.6), glow(Engine, vec3(1.4, -0.8, 11.0), HOT, 2.6)])
            .pipe_lights(4.3, 1.6, -4.0),

        ShipClass::Prospector => Model::new()
            .with(part(Shape::cone(8, 1.3, 3.0).at_xyz(0.0, -0.3, -8.2), Chrome))
            .with(part(Shape::frustum(8, 2.2, 3.0, 3.0).at_xyz(0.0, -0.3, -5.5), Rust))
            .with(part(Shape::cuboid(4.4, 3.2, 8.0).taper(0.75).at_xyz(0.0, 0.2, -0.5), paint))
            .with(part(Shape::cuboid(3.0, 1.0, 2.0).at_xyz(0.0, 2.1, -3.0), Glass))
            .with(part(Shape::sphere(30, 1.2).scale(vec3(1.0, 0.5, 1.0)).at_xyz(0.0, 2.0, 1.5), GoldFoil))
            .symmetric([
                part(Shape::cuboid(2.0, 2.4, 5.0).at_xyz(3.3, -0.4, 0.5), Hazard),
                part(Shape::cuboid(0.6, 0.6, 3.6).at_xyz(2.6, 1.5, -3.5), accent),
                part(Shape::frustum(8, 0.9, 1.1, 1.6).at_xyz(1.4, 0.0, 4.2), DarkPlate),
                part(Shape::cylinder(8, 0.75, 0.15).at_xyz(1.4, 0.0, 5.05), EngineHot),
            ])
            .glows_symmetric([glow(Engine, vec3(1.4, 0.0, 5.4), HOT, 2.3)])
            .glow(glow(Steady, vec3(0.0, -0.3, -9.8), Vec3::new(1.0, 0.8, 0.4), 1.2))
            .pipe_lights(4.4, 0.6, 0.0),

        ShipClass::Warden => Model::new()
            .with(part(Shape::wedge(3.0, 2.0, 6.0, 0.6).at_xyz(0.0, 0.0, -9.0), paint))
            .with(part(Shape::cuboid(4.0, 2.6, 12.0).taper(0.6).at_xyz(0.0, 0.0, 0.0), paint))
            .with(part(Shape::cuboid(2.0, 1.2, 3.0).taper(0.6).at_xyz(0.0, 1.8, -1.5), Glass))
            .with(part(Shape::cuboid(2.6, 0.8, 5.0).at_xyz(0.0, 1.6, 2.5), DarkPlate))
            .with(part(Shape::cuboid(6.0, 3.0, 3.0).at_xyz(0.0, 0.0, 7.0), DarkPlate))
            .symmetric([
                part(Shape::wedge(6.0, 0.5, 6.0, 0.15).shear(vec2(-0.5, 0.0)).at_xyz(4.5, -0.5, 3.0), accent),
                part(Shape::cuboid(1.2, 1.0, 2.0).at_xyz(3.0, 0.9, -2.5), DarkPlate),
                part(Shape::cylinder(6, 0.2, 3.0).at_xyz(3.0, 0.9, -4.8), Chrome),
                part(Shape::cylinder(6, 0.2, 3.0).at_xyz(7.0, -0.5, -0.5), Chrome),
                part(Shape::cuboid(0.3, 3.0, 3.0).taper(0.3).shear(vec2(0.0, -0.4)).at_xyz(2.2, 2.4, 6.5), paint),
                part(Shape::frustum(8, 1.1, 1.4, 1.8).at_xyz(1.7, 0.0, 9.3), Chrome),
                part(Shape::cylinder(8, 1.0, 0.15).at_xyz(1.7, 0.0, 10.25), EngineCold),
            ])
            .glows_symmetric([glow(Engine, vec3(1.7, 0.0, 10.6), COLD, 3.2)])
            .pipe_lights(7.5, -0.5, 3.0),

        ShipClass::Sovereign => Model::new()
            .with(part(Shape::wedge(6.0, 4.0, 10.0, 1.0).at_xyz(0.0, 0.0, -18.0), paint))
            .with(part(Shape::cuboid(8.0, 5.0, 22.0).taper(0.7).at_xyz(0.0, 0.0, -2.0), paint))
            .with(part(Shape::cuboid(7.6, 1.5, 18.0).taper(0.75).at_xyz(0.0, 3.2, -1.0), Windows))
            .with(part(Shape::cuboid(4.0, 3.0, 5.0).taper(0.8).at_xyz(0.0, 5.0, 4.0), DarkPlate))
            .with(part(Shape::cuboid(4.4, 1.2, 2.0).at_xyz(0.0, 6.8, 3.2), Glass))
            .with(part(Shape::cylinder(6, 0.12, 5.0).rot_x(-1.5708).at_xyz(0.0, 9.5, 5.0), Chrome))
            .with(part(Shape::cuboid(12.0, 6.0, 8.0).at_xyz(0.0, 0.0, 13.0), DarkPlate))
            .with(part(Shape::cuboid(5.0, 2.0, 7.0).at_xyz(0.0, -3.5, 5.0), Hazard))
            .symmetric([
                part(Shape::cuboid(3.0, 4.0, 16.0).taper(0.8).at_xyz(6.0, -0.5, 2.0), accent),
                part(Shape::cuboid(10.0, 0.2, 4.0).at_xyz(12.5, 1.0, 8.0), Solar),
                part(Shape::cylinder(6, 0.25, 6.0).rot_y(1.5708).at_xyz(9.0, 1.0, 8.0), Plate),
                part(Shape::cuboid(2.0, 1.6, 2.6).at_xyz(4.6, 3.0, -9.0), DarkPlate),
                part(Shape::cylinder(6, 0.3, 4.0).at_xyz(4.6, 3.2, -11.5), Chrome),
                part(Shape::frustum(8, 1.6, 2.0, 2.4).at_xyz(3.2, 1.6, 18.0), Chrome),
                part(Shape::frustum(8, 1.6, 2.0, 2.4).at_xyz(3.2, -1.6, 18.0), Chrome),
                part(Shape::cylinder(8, 1.5, 0.2).at_xyz(3.2, 1.6, 19.25), EngineCold),
                part(Shape::cylinder(8, 1.5, 0.2).at_xyz(3.2, -1.6, 19.25), EngineCold),
            ])
            .glows_symmetric([glow(Engine, vec3(3.2, 1.6, 19.7), COLD, 4.5), glow(Engine, vec3(3.2, -1.6, 19.7), COLD, 4.5)])
            .glow(glow(Blink, vec3(0.0, 12.0, 5.0), Vec3::new(1.0, 0.9, 0.6), 1.5))
            .pipe_lights(17.5, 1.0, 8.0),
    }
}

trait Lights {
    fn pipe_lights(self, x: f32, y: f32, z: f32) -> Self;
}
impl Lights for Model {
    fn pipe_lights(self, x: f32, y: f32, z: f32) -> Model {
        nav_lights(self, x, y, z)
    }
}
