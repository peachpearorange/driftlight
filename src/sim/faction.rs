//! Factions are generated, not authored. Any `FactionId` names a faction:
//! `Faction::of(id)` grows its name, colours, temperament and *design
//! language* from the id alone, so there are as many factions as there are
//! ids. A galaxy simply picks which of them live in it.
//!
//! Id 0 is reserved for the independents (and the player).

use super::design::{Form, Motif, Role};
use crate::rng::{mix64, Gen};
use glam::Vec3;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct FactionId(pub u16);

pub const INDEPENDENT: FactionId = FactionId(0);

/// What a faction is *for*. Drives where it settles, what it builds and flies,
/// and whom it likes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ethos {
    /// Traders and financiers: hubs, farms, foundries; sleek liners.
    Mercantile,
    /// Miners and refiners: outposts and refineries; rugged workhorses.
    Industrial,
    /// A navy: shipyards and patrols; warships.
    Military,
    /// Raiders: dens; fast, mean, mismatched.
    Pirate,
    /// A communal or devotional polity: farms and labs; strange, organic hulls.
    Collective,
}

impl Ethos {
    pub const ALL: [Ethos; 5] = [Ethos::Mercantile, Ethos::Industrial, Ethos::Military, Ethos::Pirate, Ethos::Collective];
    pub fn name(self) -> &'static str {
        match self {
            Ethos::Mercantile => "Mercantile",
            Ethos::Industrial => "Industrial",
            Ethos::Military => "Military",
            Ethos::Pirate => "Pirate",
            Ethos::Collective => "Collective",
        }
    }
}

/// A faction's way of building ships: visual habits plus how strongly it
/// reaches for each hull form and motif. All knobs are tendencies in [0,1]
/// unless stated otherwise.
#[derive(Clone, Debug)]
pub struct Language {
    /// Polygon sides of hull cross-sections (3..=10).
    pub sides: usize,
    /// Cross-section squareness exponent (2 = ellipse, 6+ = rounded box).
    pub squircle: f32,
    /// Edge rounding as a fraction of hull width.
    pub round: f32,
    /// Length multiplier.
    pub slender: f32,
    /// Height / width.
    pub flat: f32,
    pub wings: f32,
    /// Wing sweep: aft travel per unit of span (negative = forward-swept).
    pub sweep: f32,
    pub nacelles: f32,
    pub fins: f32,
    pub greebles: f32,
    pub asym: f32,
    /// Hull segments that switch to the accent colour.
    pub banding: f32,
    /// Preference for bare metal over paint.
    pub metal: f32,
    pub hot_engines: bool,
    pub forms: Vec<(Form, f32)>,
    pub motifs: Vec<(Motif, f32)>,
}

#[derive(Clone, Debug)]
pub struct Faction {
    pub id: FactionId,
    pub name: Rc<str>,
    pub short: Rc<str>,
    pub ethos: Ethos,
    /// UI colour.
    pub color: Vec3,
    /// Livery: hull paint and trim (sRGB), and which baked paint pattern.
    pub paint: Vec3,
    pub trim: Vec3,
    pub pattern: u8,
    /// Running-light and weapon colour.
    pub lamp: Vec3,
    /// 0 = peaceable, 1 = belligerent.
    pub aggression: f32,
    pub language: Language,
    pub seed: u64,
}

thread_local! {
    static CACHE: RefCell<HashMap<FactionId, Rc<Faction>>> = RefCell::new(HashMap::new());
}

const ROOT_A: &[&str] = &["Aur", "Ves", "Kor", "Tal", "Sol", "Mir", "Dra", "Eld", "Nyx", "Qua", "Ise", "Rho", "Ath", "Bel", "Cyr", "Zan", "Hel", "Ul", "Pra", "Ost", "Var", "Ix", "Lum", "Sab", "Tor", "Ome", "Hal", "Cas", "Fen", "Gar"];
const ROOT_B: &[&str] = &["el", "ar", "on", "is", "ae", "or", "un", "ix", "an", "es", "ir", "ul", "ad", "eth", "os"];
const ROOT_C: &[&str] = &["ian", "ine", "ic", "an", "ese", "ari", "ite", "ish", "en", "ar", ""];

fn root(g: &mut Gen) -> String {
    let mid = if g.chance(0.6) { *g.pick(ROOT_B) } else { "" };
    format!("{}{}{}", g.pick(ROOT_A), mid, g.pick(ROOT_C))
}

fn title(ethos: Ethos, g: &mut Gen) -> String {
    let r = root(g);
    let colour = *g.pick(&["Red", "Black", "Iron", "Ashen", "Grey", "Crimson", "Pale", "Hollow", "Silent", "Broken"]);
    let nouns: &[&str] = match ethos {
        Ethos::Mercantile => &["Combine", "Syndicate", "Trade Compact", "Exchange", "Consortium", "Mercantile Guild", "Concern", "Holdings"],
        Ethos::Industrial => &["Prospectors", "Mining Union", "Workers' League", "Foundry Clans", "Drillers", "Extraction Co.", "Ore Cartel"],
        Ethos::Military => &["Navy", "Hegemony", "Directorate", "Legion", "Protectorate", "Home Fleet", "Admiralty", "Marches"],
        Ethos::Pirate => &["Drift", "Reavers", "Corsairs", "Raiders", "Jackals", "Wreckers", "Knives", "Flag"],
        Ethos::Collective => &["Choir", "Concord", "Assembly", "Lattice", "Synod", "Commune", "Bloom", "Covenant"],
    };
    let noun = *g.pick(nouns);
    match (ethos, g.int(0, 2)) {
        (Ethos::Pirate, 0) => format!("{colour} {noun}"),
        (Ethos::Military, 0) => format!("{r} {noun}"),
        (_, 1) => format!("{noun} of {r}"),
        _ => format!("{r} {noun}"),
    }
}

/// HSV → RGB, all in [0,1].
pub fn hsv(h: f32, s: f32, v: f32) -> Vec3 {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Vec3::new(r, g, b) + Vec3::splat(v - c)
}

fn language(ethos: Ethos, g: &mut Gen) -> Language {
    use Form::*;
    use Motif::*;
    let mut l = Language {
        sides: *g.pick(&[4, 5, 6, 6, 8, 8, 10]),
        squircle: g.range(2.0, 7.0),
        round: g.range(0.02, 0.3),
        slender: g.range(0.85, 1.3),
        flat: g.range(0.4, 0.85),
        wings: g.range(0.0, 0.8),
        sweep: g.range(-0.4, 0.7),
        nacelles: g.range(0.0, 0.9),
        fins: g.range(0.0, 0.9),
        greebles: g.range(0.2, 0.9),
        asym: if g.chance(0.25) { g.range(0.2, 0.6) } else { 0.0 },
        banding: g.range(0.1, 0.6),
        metal: g.range(0.0, 0.6),
        hot_engines: g.chance(0.5),
        forms: Form::ALL.iter().map(|&f| (f, g.range(0.05, 1.0).powi(2))).collect(),
        motifs: Motif::ALL.iter().map(|&m| (m, g.range(0.0, 1.0).powi(3))).collect(),
    };
    // Every faction has a signature: two forms and three motifs it loves.
    for _ in 0..2 {
        let i = g.int(0, l.forms.len() as i32 - 1) as usize;
        l.forms[i].1 += 2.5;
    }
    for _ in 0..3 {
        let i = g.int(0, l.motifs.len() as i32 - 1) as usize;
        l.motifs[i].1 += 1.5;
    }
    // ...and its temperament leans the dice.
    let lean = |l: &mut Language, f: &[Form], m: &[Motif], k: f32| {
        l.forms.iter_mut().filter(|(x, _)| f.contains(x)).for_each(|(_, w)| *w += k);
        l.motifs.iter_mut().filter(|(x, _)| m.contains(x)).for_each(|(_, w)| *w += k * 0.6);
    };
    match ethos {
        Ethos::Mercantile => {
            lean(&mut l, &[Spine, Disc, Spindle], &[Sleek, Chrome, Ringed], 1.0);
            l.round = l.round.max(0.12);
        }
        Ethos::Industrial => {
            lean(&mut l, &[Block, Spine, Spindle], &[Industrial, Trussed, Armoured, Stacked], 1.2);
            l.greebles = l.greebles.max(0.7);
        }
        Ethos::Military => {
            lean(&mut l, &[Spine, Delta, Block], &[Armoured, Spined, Monolith, Hammerhead], 1.2);
            l.asym *= 0.3;
        }
        Ethos::Pirate => {
            lean(&mut l, &[Spine, Twin, Delta], &[Spined, Asymmetric, Industrial, Winged], 1.2);
            l.asym = l.asym.max(0.3);
        }
        Ethos::Collective => {
            lean(&mut l, &[Cluster, Disc, Ring], &[Organic, Bulbous, Crystal, Ringed], 1.4);
            l.round = l.round.max(0.2);
        }
    }
    l
}

impl Faction {
    /// The faction behind `id`. Pure: the same id always yields the same
    /// faction. Memoized per thread.
    pub fn of(id: FactionId) -> Rc<Faction> {
        if let Some(f) = CACHE.with(|c| c.borrow().get(&id).cloned()) {
            return f;
        }
        let f = Rc::new(Faction::generate(id));
        CACHE.with(|c| c.borrow_mut().insert(id, f.clone()));
        f
    }

    fn generate(id: FactionId) -> Faction {
        let seed = mix64(0xfac7_1095 ^ id.0 as u64);
        let mut g = Gen::seeded(seed);
        let ethos = Faction::ethos_of(id);
        if id == INDEPENDENT {
            let mut lang = language(Ethos::Mercantile, &mut g);
            lang.forms.iter_mut().for_each(|(f, w)| *w = if matches!(f, Form::Spine | Form::Block) { 1.0 } else { 0.15 });
            lang.motifs.iter_mut().for_each(|(_, w)| *w = 0.3);
            return Faction {
                id,
                name: "Independent".into(),
                short: "IND".into(),
                ethos,
                color: Vec3::new(0.8, 0.8, 0.8),
                paint: Vec3::new(0.85, 0.82, 0.77),
                trim: Vec3::new(0.23, 0.48, 0.84),
                pattern: 0,
                lamp: Vec3::new(0.5, 1.0, 0.6),
                aggression: 0.2,
                language: lang,
                seed,
            };
        }
        let name = title(ethos, &mut g);
        let short: String = name.split(|c: char| !c.is_alphabetic()).filter(|w| w.len() > 2 && *w != "of").flat_map(|w| w.chars().next()).take(3).collect::<String>().to_uppercase();
        let short = if short.len() < 3 { name.chars().filter(|c| c.is_alphabetic()).take(3).collect::<String>().to_uppercase() } else { short };
        // Colour: a hue of its own; temperament picks saturation and value.
        let hue = match ethos {
            Ethos::Pirate if g.chance(0.6) => g.range(-0.04, 0.06),
            Ethos::Military if g.chance(0.5) => g.range(0.55, 0.68),
            _ => g.f32(),
        };
        // Paint reads as paint on metal: mostly muted, the odd bold scheme.
        let (s, v) = match ethos {
            Ethos::Pirate => (g.range(0.45, 0.8), g.range(0.3, 0.55)),
            Ethos::Military => (g.range(0.15, 0.45), g.range(0.3, 0.55)),
            Ethos::Industrial => (g.range(0.45, 0.75), g.range(0.55, 0.8)),
            Ethos::Mercantile => (g.range(0.1, 0.5), g.range(0.5, 0.82)),
            Ethos::Collective => (g.range(0.15, 0.55), g.range(0.45, 0.8)),
        };
        let paint = hsv(hue, s, v);
        let trim = match g.int(0, 4) {
            0 => hsv(hue + 0.5, s * 0.45, 0.85 - v * 0.4),
            1 | 2 => Vec3::splat(if v > 0.55 { g.range(0.12, 0.25) } else { g.range(0.75, 0.88) }),
            3 => hsv(hue + g.range(-0.08, 0.08), s * 0.5, (v + 0.3).min(0.92)),
            _ => hsv(g.f32(), g.range(0.25, 0.6), g.range(0.5, 0.85)),
        };
        let color = hsv(hue, (s + 0.15).min(0.8), 1.0);
        let lamp = hsv(if g.chance(0.5) { hue } else { g.f32() }, 0.55, 1.0);
        Faction {
            id,
            name: name.into(),
            short: short.into(),
            ethos,
            color,
            paint,
            trim,
            pattern: g.int(1, crate::gfx::materials::LIVERY_PATTERNS as i32 - 1) as u8,
            lamp,
            aggression: match ethos {
                Ethos::Pirate => g.range(0.8, 1.0),
                Ethos::Military => g.range(0.4, 0.8),
                _ => g.range(0.0, 0.5),
            },
            language: language(ethos, &mut g),
            seed,
        }
    }

    /// The temperament behind an id, without generating the rest.
    pub fn ethos_of(id: FactionId) -> Ethos {
        if id == INDEPENDENT {
            return Ethos::Mercantile;
        }
        Ethos::ALL[(mix64(0xe7_405 ^ id.0 as u64) % Ethos::ALL.len() as u64) as usize]
    }

    /// The `k`-th faction id with the given ethos, scanning from `start`.
    pub fn find(ethos: Ethos, start: u16, k: usize) -> FactionId {
        (start.max(1)..=u16::MAX).chain(1..start.max(1)).map(FactionId).filter(|&f| Faction::ethos_of(f) == ethos).nth(k).unwrap_or(FactionId(1))
    }

    /// Which roles this faction builds hulls for.
    pub fn builds(&self, role: Role) -> bool {
        match (self.ethos, role) {
            (Ethos::Pirate, Role::Hauler | Role::Capital) => false,
            (Ethos::Industrial, Role::Capital) => false,
            _ => true,
        }
    }
}

impl FactionId {
    pub fn get(self) -> Rc<Faction> {
        Faction::of(self)
    }
    pub fn name(self) -> Rc<str> {
        self.get().name.clone()
    }
    pub fn short(self) -> Rc<str> {
        self.get().short.clone()
    }
    pub fn color(self) -> Vec3 {
        self.get().color
    }
    pub fn ethos(self) -> Ethos {
        Faction::ethos_of(self)
    }
    pub fn is_pirate(self) -> bool {
        self.ethos() == Ethos::Pirate && self != INDEPENDENT
    }
    /// Standing between NPC factions, in [-1, 1]. Symmetric and pure:
    /// temperaments set the baseline, a seeded rivalry or friendship the rest.
    pub fn relation(self, other: FactionId) -> f32 {
        if self == other {
            return 1.0;
        }
        if self == INDEPENDENT || other == INDEPENDENT {
            return 0.0;
        }
        let (a, b) = if self.0 < other.0 { (self, other) } else { (other, self) };
        let (ea, eb) = (a.ethos(), b.ethos());
        use Ethos::*;
        let base = match (ea, eb) {
            (Pirate, Pirate) => -0.2,
            (Pirate, _) | (_, Pirate) => return -1.0,
            (Military, Military) => -0.3,
            (Military, Mercantile) | (Mercantile, Military) => 0.4,
            (Industrial, Mercantile) | (Mercantile, Industrial) => 0.2,
            (Collective, Military) | (Military, Collective) => -0.2,
            _ => 0.0,
        };
        let jitter = ((mix64((a.0 as u64) << 16 | b.0 as u64) >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.6;
        (base + jitter).clamp(-0.9, 0.9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factions_are_pure_and_varied() {
        let a = Faction::of(FactionId(42));
        let b = Faction::generate(FactionId(42));
        assert_eq!(a.name, b.name);
        let names: std::collections::HashSet<String> = (1..200).map(|i| FactionId(i).name().to_string()).collect();
        assert!(names.len() > 150, "only {} distinct names", names.len());
        for e in Ethos::ALL {
            let f = Faction::find(e, 1000, 2);
            assert_eq!(f.ethos(), e);
        }
    }

    #[test]
    fn relations_are_symmetric_and_pirates_are_hated() {
        let p = Faction::find(Ethos::Pirate, 1, 0);
        let m = Faction::find(Ethos::Military, 1, 0);
        assert_eq!(p.relation(m), -1.0);
        for i in 1..60 {
            for j in 1..60 {
                assert_eq!(FactionId(i).relation(FactionId(j)), FactionId(j).relation(FactionId(i)));
            }
        }
    }
}
