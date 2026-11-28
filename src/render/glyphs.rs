//! The UI atlas: every glyph and symbol rasterized at each pixel size the
//! current frame needs, shelf-packed into one alpha texture (white ink),
//! plus a solid block for flat fills. Rebuilt only when a new size appears
//! (in practice, when the window is resized).

use super::{font, icons};
use crate::ui::widgets::{Icon, GLYPH_H};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Icon(Icon),
}

#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub struct GlyphAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub scales: BTreeSet<u32>,
    slots: HashMap<(u32, Key), Slot>,
}

/// Pixels-per-unit, quantized to 1/16 px so nearby sizes share a raster.
pub fn quant(k: f32) -> u32 {
    (k * 16.0).round().max(16.0) as u32
}

const WIDTH: u32 = 1024;
/// The solid block for fills lives at the atlas origin.
pub const SOLID: (f32, f32) = (2.0, 2.0);

impl GlyphAtlas {
    pub fn get(&self, k: f32, key: Key) -> Option<Slot> {
        self.slots.get(&(quant(k), key)).copied()
    }

    pub fn build(scales: BTreeSet<u32>) -> GlyphAtlas {
        let letter = |c: char, adv: f32| (font::parse(font::path(c), font::LETTER_ORIGIN), adv + 0.5, GLYPH_H + font::DESCENT);
        let shapes: Vec<(Key, (Vec<font::Prim>, f32, f32))> = font::FACE
            .iter()
            .map(|&(c, adv, _)| (Key::Char(c), letter(c, adv)))
            .chain(Icon::ALL.iter().map(|&i| (Key::Icon(i), (font::parse(icons::path(i), icons::ORIGIN), icons::SIZE, icons::SIZE))))
            .collect();
        let mut bitmaps = vec![];
        for &q in &scales {
            let k = q as f32 / 16.0;
            for (key, (prims, w, h)) in &shapes {
                bitmaps.push(((q, *key), font::raster(prims, *w, *h, k, font::HALF_STROKE)));
            }
        }
        // Shelf packing; the first shelf starts after the 4 x 4 solid block.
        let (mut x, mut y, mut shelf) = (4u32, 0u32, 4u32);
        let mut slots = HashMap::new();
        for (key, (w, h, _)) in &bitmaps {
            if x + w > WIDTH {
                (x, y, shelf) = (0, y + shelf, 0);
            }
            slots.insert(*key, Slot { x, y, w: *w, h: *h });
            x += w;
            shelf = shelf.max(*h);
        }
        let height = (y + shelf).max(4).next_power_of_two();
        let mut rgba = vec![0u8; (WIDTH * height * 4) as usize];
        let mut put = |x: u32, y: u32, a: u8| {
            let o = ((y * WIDTH + x) * 4) as usize;
            rgba[o..o + 4].copy_from_slice(&[255, 255, 255, a]);
        };
        for i in 0..16 {
            put(i % 4, i / 4, 255);
        }
        for (key, (w, _, px)) in &bitmaps {
            let s = slots[key];
            for (i, &a) in px.iter().enumerate() {
                put(s.x + i as u32 % w, s.y + i as u32 / w, a);
            }
        }
        GlyphAtlas { width: WIDTH, height, rgba, scales, slots }
    }
}
