//! Multi-colour 9×9 pixel icons, drawn as palette strings.
//!
//! Palette: `.` clear, `k` outline, `w` white, `s` silver, `d` dark grey,
//! `y` yellow, `Y` amber, `o` orange, `r` red, `R` dark red, `g` green,
//! `G` dark green, `c` cyan, `b` blue, `B` navy, `p` purple, `P` pink,
//! `n` brown, `t` tan. Monochrome emblems use `w` and are tinted at draw time.

// DECISION pixel-icons [inferred]: Icons are hand-drawn 9x9 pixel pictograms in a fixed 19-colour palette, written as strings in the code; monochrome emblems are tinted per faction.
use crate::ui::widgets::Icon;

pub const SIZE: u32 = 9;
pub const CELL: u32 = 10;
pub const PER_ROW: u32 = 9;

fn colour(c: char) -> Option<[u8; 4]> {
    let rgb = match c {
        'k' => 0x0b0e14,
        'w' => 0xf4f6fa,
        's' => 0xa9b3bf,
        'd' => 0x4b5563,
        'y' => 0xffd84a,
        'Y' => 0xd49a1e,
        'o' => 0xff8a2a,
        'r' => 0xff4a3d,
        'R' => 0x9e1c1c,
        'g' => 0x6be36b,
        'G' => 0x2e8a43,
        'c' => 0x5fe6ff,
        'b' => 0x3d8bff,
        'B' => 0x22397a,
        'p' => 0xb46bff,
        'P' => 0xff7ae0,
        'n' => 0x8a5a32,
        't' => 0xd9b98a,
        _ => return None,
    };
    Some([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255])
}

pub fn art(i: Icon) -> &'static str {
    use Icon::*;
    match i {
        Credits => "..kkkkk..|.kyyyyyk.|kyyYkYyyk|kyYyyyYyk|kyyYYYyyk|kyYyyyYyk|kyyYkYyyk|.kyyyyyk.|..kkkkk..",
        Cargo => "kkkkkkkkk|knnnnnnnk|kntnnntnk|knntnntnk|knnntnnnk|knntnntnk|kntnnntnk|knnnnnnnk|kkkkkkkkk",
        Shield => ".kkkkkkk.|kccccccck|kcwccccck|kcwccccck|kccccccck|.kccccck.|.kccccck.|..kccck..|...kkk...",
        Hull => "kkkkkkkkk|ksssssssk|ksdsssdsk|ksssssssk|kdddddddk|ksssssssk|ksdsssdsk|ksssssssk|kkkkkkkkk",
        Flux => "....kk...|...kpk...|..kpPk...|.kpPPkkk.|kpPPPPPpk|.kkkPPpk.|...kPpk..|...kpk...|...kk....",
        Laser => ".........|kk.......|kckk.....|kcwckkkkk|kcwwwwwwc|kcwckkkkk|kckk.....|kk.......|.........",
        Cannon => ".........|.........|kkkkk....|ksssskkkk|kddddsssk|ksssskkkk|kkkkk....|.........|.........",
        Missile => ".........|.k.......|korkkkkk.|kossssswk|korsssswk|kossssswk|korkkkkk.|.k.......|.........",
        Mining => "......kk.|.....kyk.|....kyk..|...kyk...|..kkk....|.kssk....|kssk.....|ksk......|kk.......",
        Ore => "...kkk...|..kndnk..|.kndYdnk.|kndddndnk|kdnYdddnk|kndddYnk.|.kndndk..|..kkkk...|.........",
        Ice => "....k....|...kwk...|..kcwck..|.kcwccck.|kccwcbcck|.kcbccck.|..kcbck..|...kck...|....k....",
        Crystal => "...k.k...|..kpkPk..|..kpkPk..|.kpPkPPk.|.kpPkpPk.|kpPPkpPPk|kpPkkkPPk|.kkk.kkk.|.........",
        Alloy => ".........|.........|..kkkkkk.|.kssswsk.|kssswssk.|kdddddk..|kkkkkkk..|.........|.........",
        Fuel => "..kkkkk..|..kdddk..|.kooooook|.korrrrok|.koryyrok|.korrrrok|.kooooook|.kkkkkkk.|.........",
        Food => "....kk...|...kGk...|..kkkkk..|.kgggggk.|kgGgggGgk|kgggGgggk|.kgggggk.|..kkkkk..|.........",
        Electronics => ".k.k.k.k.|kkkkkkkkk|kGGGGGGGk|kGykkyGGk|kGkGGkGGk|kGykkyGyk|kGGGGGGGk|kkkkkkkkk|.k.k.k.k.",
        Munitions => "..k...k..|.kYk.kYk.|.kyk.kyk.|.kYk.kYk.|.kYk.kYk.|.kYk.kYk.|.kdk.kdk.|.kkk.kkk.|.........",
        Biogel => "....k....|...kck...|..kcPck..|.kcPccck.|kccccPcck|kcPcccPck|.kccPcck.|..kkkkk..|.........",
        Station => "....k....|...kck...|.kkkskkk.|kssswsssk|kdskkksdk|kssswsssk|.kkkskkk.|...kck...|....k....",
        Gate => "..kkkkk..|.kpdddpk.|kpk...kpk|kd.kck.dk|kd.kck.dk|kd.kck.dk|kpk...kpk|.kpdddpk.|..kkkkk..",
        Ship => "....k....|...kwk...|...kck...|..kswsk..|.kssssk..|ksskssskk|kdk.k.kdk|kok...kok|.k.....k.",
        Star => "....y....|...yyy...|.y.ywy.y.|..ywwwy..|yywwwwwyy|..ywwwy..|.y.ywy.y.|...yyy...|....y....",
        Planet => "...kkk...|.kkbbbkk.|kbbgbbbbk|kbgggbbbk|kbbgbbgbk|kbbbbbggk|.kkbbbkk.|...kkk...|.........",
        Mission => ".kkkkkk..|.kwwwwwk.|.kwkkwwkk|.kwwwwwyk|.kwkkkwyk|.kwwwwwyk|.kwkkwwk.|.kwwwwwk.|.kkkkkkk.",
        Crew => "...kkk...|..ktttk..|..ktttk..|...kkk...|.kkbbbkk.|kbbbbbbbk|kbbbbbbbk|kbbbbbbbk|kkkkkkkkk",
        Factory => ".........|.k....kk.|.kk...kk.|.kdk..kk.|.kddkkskk|kssssssk.|ksysysyk.|kssssssk.|kkkkkkkk.",
        Warning => "....k....|...kyk...|...kyk...|..kykyk..|..kykyk..|.kyykyyk.|.kyyyyyk.|kyyykyyyk|kkkkkkkkk",
        Skull => ".kkkkkkk.|kwwwwwwwk|kwkkwkkwk|kwkkwkkwk|kwwwkwwwk|.kwwwwwk.|.kwkwkwk.|..kkkkk..|.........",
        Route => "kk.......|kgk......|.kgkkkk..|..kggggk.|.....kgk.|....kgk..|...kgk...|..kgggk..|..kkkkk..",
        Rep => "....k....|...kyk...|kkkkykkkk|kyyyyyyyk|.kyyyyyk.|..kyyyk..|.kyykyyk.|.kyk.kyk.|.kk...kk.",
        Emblem => "...www...|..wwwww..|.ww.w.ww.|www.w.www|wwwwwwwww|www.w.www|.ww.w.ww.|..wwwww..|...www...",
    }
}

/// Atlas rows appended below the font: (x, y) of the icon's top-left.
pub fn cell(i: Icon, base_y: u32) -> (u32, u32) {
    let k = i as u32;
    ((k % PER_ROW) * CELL, base_y + (k / PER_ROW) * CELL)
}

pub fn rows() -> u32 {
    (Icon::ALL.len() as u32).div_ceil(PER_ROW)
}

/// Paint every icon into an RGBA buffer of width `w`, starting at row `base_y`.
pub fn paint(px: &mut [u8], w: u32, base_y: u32) {
    for &i in Icon::ALL {
        let (x0, y0) = cell(i, base_y);
        for (y, row) in art(i).split('|').enumerate() {
            for (x, ch) in row.chars().take(SIZE as usize).enumerate() {
                if let Some(c) = colour(ch) {
                    let o = (((y0 + y as u32) * w + x0 + x as u32) * 4) as usize;
                    px[o..o + 4].copy_from_slice(&c);
                }
            }
        }
    }
}
