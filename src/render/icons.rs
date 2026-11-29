//! Abstract symbols, written in the font's path language (see
//! `render::font`) in an 8 x 8 box, drawn in a 9 x 9 cell. Each symbol has
//! its own colour, multiplied by the widget's tint.

// DECISION abstract-symbols [deliberate]: Icons are abstract monoline symbols in the font's own vector path language, one colour each (commodities keep their identifying colours), multiplied by the widget's tint; faction emblems are white and tinted per faction.
//   why: they share the typeface's weight and stay sharp at any size, and colour does the identifying.
use crate::ui::widgets::Icon;
use glam::{Vec2, Vec4};

/// Cell size in UI units (the same as the old 9 x 9 icons).
pub const SIZE: f32 = 9.0;
/// Symbols are authored in an 8 x 8 box placed here in the cell.
pub const ORIGIN: Vec2 = Vec2::new(0.5, 0.5);

pub fn path(i: Icon) -> &'static str {
    use Icon::*;
    match i {
        Credits => "O4,4 3.3,3.3 M4,1.6 L4,6.4 M2.6,2.8 L5.4,2.8 M2.6,5.2 L5.4,5.2",
        Cargo => "M0.8,1.2 L7.2,1.2 L7.2,6.8 L0.8,6.8 Z M0.8,3.4 L7.2,3.4 M3,3.4 L3,5 L5,5 L5,3.4",
        Shield => "M4,0.4 L7.2,1.7 L7.2,4 Q7.2,6.4 4,7.7 Q0.8,6.4 0.8,4 L0.8,1.7 Z",
        Hull => "M4,0.3 L7.3,2.2 L7.3,5.8 L4,7.7 L0.7,5.8 L0.7,2.2 Z M4,2.6 L5.2,3.3 L5.2,4.7 L4,5.4 L2.8,4.7 L2.8,3.3 Z",
        Flux => "F4.9,0.2 L1.4,4.5 L3.7,4.5 L3.1,7.8 L6.6,3.5 L4.3,3.5 Z",
        Laser => "M0.4,4 L7.6,4 M0.4,1.6 L2.8,4 L0.4,6.4 M5.6,2.2 L7.6,2.2 M5.6,5.8 L7.6,5.8",
        Cannon => "o5.4,4 1.9,1.9 M0.4,4 L2.6,4 M0.4,2.2 L1.8,2.2 M0.4,5.8 L1.8,5.8",
        Missile => "F7.8,4 L5,1.4 L5,3 L1.6,3 L1.6,5 L5,5 L5,6.6 Z M0.2,2.6 L0.2,5.4",
        Boarding => "M4,0.4 L6.8,2.6 L6.8,6.8 L1.2,6.8 L1.2,2.6 Z M2.6,4.2 L5.4,4.2 M3,5.6 L5,5.6",
        Mining => "M1,7.2 L5.2,3 M2.6,1.2 Q6.8,1.2 6.8,5.4 M4,0.8 L7.2,4",
        Ore => "F2,1.4 L5.6,0.9 L7.4,3.8 L6.1,6.9 L2.3,7.3 L0.6,4.4 Z",
        Ice => "M4,0.3 L4,7.7 M0.8,2.2 L7.2,5.8 M7.2,2.2 L0.8,5.8 M3,1 L4,2 L5,1 M3,7 L4,6 L5,7",
        Crystal => "M4,0.2 L6.6,3 L4,7.8 L1.4,3 Z M1.4,3 L6.6,3 M4,0.2 L4,7.8",
        Alloy => "M2.2,2.4 L5.8,2.4 L7.4,6.2 L0.6,6.2 Z M1.4,4.3 L6.6,4.3",
        Fuel => "M4,0.4 Q7,3.8 7,5 Q7,7.6 4,7.6 Q1,7.6 1,5 Q1,3.8 4,0.4 M2.8,5 Q2.8,6.2 4,6.2",
        Food => "M1,7 Q1,1 7,1 Q7,7 1,7 M1,7 L4.6,3.4",
        Electronics => "M2,2 L6,2 L6,6 L2,6 Z o4,4 0.8,0.8 M3,2 L3,0.4 M5,2 L5,0.4 M3,6 L3,7.6 M5,6 L5,7.6 M2,3 L0.4,3 M2,5 L0.4,5 M6,3 L7.6,3 M6,5 L7.6,5",
        Munitions => "M1.8,7.2 L1.8,3 Q1.8,1.6 2.6,1 M4,7.2 L4,2.2 Q4,0.8 4.8,0.2 M6.2,7.2 L6.2,3 Q6.2,1.6 7,1",
        Biogel => "O4,4 3.3,3.3 M2.8,3 M5.2,3.6 M3.6,5.4 M5.2,5.6",
        Station => "O4,4 1.6,1.6 M0.3,4 L2.4,4 M5.6,4 L7.7,4 M4,0.3 L4,2.4 M4,5.6 L4,7.7 M0.3,2.8 L0.3,5.2 M7.7,2.8 L7.7,5.2",
        Gate => "O4,4 3.4,3.4 O4,4 1.4,1.4",
        Ship => "M4,0.4 L7.2,7.4 L4,5.6 L0.8,7.4 Z",
        Star => "F4,0 L4.9,3.1 L8,4 L4.9,4.9 L4,8 L3.1,4.9 L0,4 L3.1,3.1 Z",
        Planet => "O4,4 2.5,2.5 M0.2,6 Q2,4.6 4,4 Q6,3.4 7.8,2",
        Mission => "M1.4,7.8 L1.4,0.4 L7,2.4 L1.4,4.4",
        Crew => "O4,2.2 1.6,1.6 M0.9,7.6 Q0.9,4.8 4,4.8 Q7.1,4.8 7.1,7.6",
        Factory => "M0.6,7.4 L0.6,3.2 L3,4.6 L3,3.2 L5.4,4.6 L5.4,0.8 L7.4,0.8 L7.4,7.4 Z",
        Warning => "M4,0.5 L7.6,7.2 L0.4,7.2 Z M4,2.8 L4,4.8 M4,6.1",
        Skull => "M1.2,5 L1.2,3.6 Q1.2,0.7 4,0.7 Q6.8,0.7 6.8,3.6 L6.8,5 L5.4,5 L5.4,7.2 L2.6,7.2 L2.6,5 Z o2.9,3.4 0.8,0.8 o5.1,3.4 0.8,0.8",
        Route => "O1.4,6.6 1,1 O6.6,1.4 1,1 M2.4,5.6 L3.4,4.6 M4.6,3.4 L5.6,2.4",
        Rep => "M0.8,4 L4,1.2 L7.2,4 M0.8,7.2 L4,4.4 L7.2,7.2",
        Emblem => "O4,4 3.5,3.5 o4,4 2,2",
        ShieldBooster => "M4,0.4 L7.2,1.7 L7.2,4 Q7.2,6.4 4,7.7 Q0.8,6.4 0.8,4 L0.8,1.7 Z M4,2.4 L4,5.6 M2.4,4 L5.6,4",
        FluxCap => "M1.8,1.6 L6.2,1.6 L6.2,7.4 L1.8,7.4 Z M3,0.6 L5,0.6 F4.5,2.6 L2.8,4.8 L3.9,4.8 L3.5,6.6 L5.2,4.2 L4.1,4.2 Z",
        Afterburner => "M0.4,4 L2.6,4 M1,2.2 L3.2,2.2 M1,5.8 L3.2,5.8 F4,1 L7.6,4 L4,7 L4.9,4 Z",
        MiningLaser => "M0.6,0.6 L3.8,3.8 M1.8,0.6 L0.6,1.8 F4.6,3.4 L7.4,4.2 L7.2,7.2 L4.4,7.4 L3.6,5.2 Z",
        ArmorPlate => "M0.8,1 L7.2,1 L7.2,7 L0.8,7 Z M0.8,4 L7.2,4 M4,1 L4,4 M2.4,4 L2.4,7 M5.6,4 L5.6,7",
        HeatSink => "M0.8,7.2 L7.2,7.2 M1.6,7.2 L1.6,2.4 M3.2,7.2 L3.2,0.8 M4.8,7.2 L4.8,0.8 M6.4,7.2 L6.4,2.4",
        CargoExpander => "M2.4,2.4 L5.6,2.4 L5.6,5.6 L2.4,5.6 Z M0.5,0.5 L1.7,1.7 M0.5,0.5 L0.5,1.9 M0.5,0.5 L1.9,0.5 M7.5,7.5 L6.3,6.3 M7.5,7.5 L7.5,6.1 M7.5,7.5 L6.1,7.5 M7.5,0.5 L6.3,1.7 M0.5,7.5 L1.7,6.3",
        Gyro => "O4,4 3.3,3.3 O4,4 3.3,1.2 M4,0.7 L4,7.3",
        Nanofiber => "M0.6,2 Q2.3,0.6 4,2 Q5.7,3.4 7.4,2 M0.6,4 Q2.3,2.6 4,4 Q5.7,5.4 7.4,4 M0.6,6 Q2.3,4.6 4,6 Q5.7,7.4 7.4,6",
        PowerRelay => "O4,4 3.4,3.4 F4.6,1.4 L2.4,4.4 L3.8,4.4 L3.4,6.6 L5.6,3.6 L4.2,3.6 Z",
        Scanner => "M4,7.4 L4,4.6 M0.8,2.4 Q4,-0.2 7.2,2.4 M2.1,3.6 Q4,2 5.9,3.6 o4,4.6 0.7,0.7",
        Analyzer => "O3.2,3.2 2.5,2.5 M5,5 L7.4,7.4 M2,3.2 L4.4,3.2",
        Web => "M4,0.4 L4,7.6 M0.4,4 L7.6,4 M1.5,1.5 L6.5,6.5 M6.5,1.5 L1.5,6.5 M4,2.2 L5.3,2.7 L5.8,4 L5.3,5.3 L4,5.8 L2.7,5.3 L2.2,4 L2.7,2.7 Z",
        Disruptor => "O4,4 3.3,3.3 M1.7,1.7 L6.3,6.3",
        JumpDrive => "M0.6,7.4 L1.8,6.2 M2.8,5.2 L4,4 M5,3 L7.2,0.8 M4.6,0.8 L7.2,0.8 L7.2,3.4",
        RemoteRep => "O4,4 3.4,3.4 M4,2 L4,6 M2,4 L6,4",
        HullRep => "M0.8,7.2 L4,4 M4,4 Q3.4,1.4 5.8,0.8 L4.9,2.3 L5.7,3.1 L7.2,2.2 Q6.6,4.6 4,4",
    }
}

/// The symbol's own colour (linear UI colour, multiplied by the tint).
pub fn colour(i: Icon) -> Vec4 {
    use Icon::*;
    let hex = |c: u32| Vec4::new(((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0);
    hex(match i {
        Credits | Rep => 0xffd84a,
        Cargo => 0xd9b98a,
        Shield | Laser | Ice => 0x5fe6ff,
        Hull | Cannon | Alloy | Station | Factory => 0xc4ccd6,
        Flux | Crystal | Gate => 0xc58bff,
        Missile | Fuel => 0xff9a3c,
        Boarding => 0x5cf29c,
        Mining | Warning | Star => 0xffd84a,
        Ore => 0xd49a5e,
        Food | Route => 0x6be36b,
        Electronics => 0x7fe0a0,
        Munitions => 0xe8b04a,
        Biogel => 0xff8ae6,
        Planet | Crew => 0x6aa8ff,
        Ship | Mission | Skull | Emblem => 0xf4f6fa,
        ShieldBooster => 0x5fe6ff,
        FluxCap => 0xc58bff,
        Afterburner => 0xff9a3c,
        MiningLaser => 0xffd84a,
        ArmorPlate => 0xc4ccd6,
        HeatSink => 0xff6a4a,
        CargoExpander => 0xd9b98a,
        Gyro => 0x9fb8d8,
        Nanofiber => 0x6be36b,
        PowerRelay => 0xffd84a,
        Scanner => 0x7fe0a0,
        Analyzer => 0x8fd0ff,
        Web => 0x9fd8ff,
        Disruptor => 0xff5a4a,
        JumpDrive => 0xc58bff,
        RemoteRep => 0x6be36b,
        HullRep => 0xc4ccd6,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::font::{parse, Prim};

    #[test]
    fn every_symbol_parses_inside_its_cell() {
        for &i in Icon::ALL {
            let prims = parse(path(i), ORIGIN);
            assert!(!prims.is_empty(), "{i:?}");
            for p in &prims {
                let v: Vec<glam::Vec2> = match p {
                    Prim::Stroke(v) => v.clone(),
                    Prim::Fill(v) => v.concat(),
                };
                for q in v {
                    assert!(q.x >= 0.3 && q.x <= 8.7 && q.y >= 0.3 && q.y <= 8.7, "{i:?} leaves its cell at {q}");
                }
            }
        }
    }
}
