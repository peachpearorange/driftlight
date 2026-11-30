//! Factions are generated, not authored. Any `FactionId` names a faction:
//! `Faction::of(id)` grows its name, colours, temperament and *design
//! language* from the id alone, so there are as many factions as there are
//! ids. A galaxy simply picks which of them live in it.
//!
//! Id 0 is reserved for the independents (and the player).

use super::design::{Genome, Role};

use crate::rng::{mix64, Gen};
use glam::Vec3;
use std::cell::RefCell;
use std::rc::Rc;

crate::tweaks! {
    /// The independents' fixed design language (genes 0-1) and temperament.
    pub struct IndependentTweaks {
        /// Gene: compact (0) to long (1).
        elong: f32 = 0.34,
        /// Gene: tall (0) to flat (1).
        flat: f32 = 0.36,
        /// Gene: how tapered the prow is.
        nose: f32 = 0.28,
        /// Gene: how solid the thruster stern is.
        tail: f32 = 0.70,
        /// Gene: where the mass bulges (fore 0, aft 1).
        bulge: f32 = 0.56,
        /// Gene: how faceted (chined) the hull is.
        facets: f32 = 0.42,
        /// Gene: how boxy.
        square: f32 = 0.46,
        /// Gene: how much it branches into wings and nacelles.
        branch: f32 = 0.52,
        /// Gene: depth of the part hierarchy.
        depth: f32 = 0.36,
        /// Gene: how fast appendages shrink down the hierarchy.
        decay: f32 = 0.48,
        /// Gene: how far parts spread from the spine.
        spread: f32 = 0.38,
        /// Gene: how splayed the wings are.
        splay: f32 = 0.62,
        /// Gene: aft sweep.
        sweep: f32 = 0.58,
        /// Gene: symmetry order (low is bilateral).
        sym: f32 = 0.22,
        /// Gene: surface detail.
        detail: f32 = 0.46,
        /// Gene: round (1) or crisp (0) edges.
        round: f32 = 0.26,
        /// Gene: rings.
        ring: f32 = 0.12,
        /// Gene: lopsidedness.
        asym: f32 = 0.14,
        /// Preference for bare metal over paint, 0-1.
        metal: f32 = 0.28,
        /// Belligerence, 0-1.
        aggression: f32 = 0.2,
    }
}

crate::tweaks! {
    /// How a faction's design language is drawn.
    pub struct LanguageTweaks {
        /// Least pull of a genome toward its ethos's taste, 0-1.
        lean_min: f32 = 0.3,
        /// Most pull of a genome toward its ethos's taste, 0-1.
        lean_max: f32 = 0.6,
        /// Most preference for bare metal (squared after drawing), 0-1.
        metal_max: f32 = 0.8,
        /// Chance of hot (bright) engines, 0-1.
        hot_engines: f32 = 0.5,
    }
}

crate::tweaks! {
    /// Faction colours: hues, paint and trim (HSV scalars, 0-1).
    pub struct LiveryTweaks {
        /// Chance a pirate leans red.
        pirate_red_chance: f32 = 0.6,
        /// Reddest pirate hue (negative wraps to magenta).
        pirate_hue_min: f32 = -0.04,
        /// Yellowest pirate hue.
        pirate_hue_max: f32 = 0.06,
        /// Chance a navy leans blue.
        navy_blue_chance: f32 = 0.5,
        /// Lowest navy hue.
        navy_hue_min: f32 = 0.55,
        /// Highest navy hue.
        navy_hue_max: f32 = 0.68,
        /// Saturation of the UI colour.
        ui_saturation: f32 = 0.65,
        /// Chance running lights share the faction hue.
        lamp_same_hue: f32 = 0.6,
        /// Saturation of running lights.
        lamp_saturation: f32 = 0.55,
        /// Chance a pirate's hull is dark.
        pirate_dark: f32 = 0.65,
        /// Chance a navy's hull is dark.
        navy_dark: f32 = 0.4,
        /// Chance anyone else's hull is dark.
        other_dark: f32 = 0.2,
        /// Least paint saturation (before the curve).
        paint_sat_min: f32 = 0.04,
        /// Most paint saturation (before the curve).
        paint_sat_max: f32 = 0.42,
        /// Curve on paint saturation (higher keeps most hulls duller).
        paint_sat_curve: f32 = 1.3,
        /// Extra paint saturation for industrial factions.
        industrial_sat: f32 = 0.12,
        /// Darkest dark paint.
        dark_value_min: f32 = 0.24,
        /// Lightest dark paint.
        dark_value_max: f32 = 0.38,
        /// Light paint saturation, share of the drawn saturation.
        light_sat: f32 = 0.6,
        /// Darkest light paint.
        light_value_min: f32 = 0.5,
        /// Lightest light paint.
        light_value_max: f32 = 0.74,
        /// Chance the trim shares the paint hue.
        trim_same_hue: f32 = 0.5,
        /// Chance otherwise that the trim is the complementary hue (else an amber accent).
        trim_complement: f32 = 0.5,
        /// Lowest amber accent hue.
        accent_hue_min: f32 = 0.06,
        /// Highest amber accent hue.
        accent_hue_max: f32 = 0.14,
        /// Least trim saturation on dark hulls.
        dark_trim_sat_min: f32 = 0.45,
        /// Most trim saturation on dark hulls.
        dark_trim_sat_max: f32 = 0.8,
        /// Darkest trim on dark hulls.
        dark_trim_value_min: f32 = 0.6,
        /// Lightest trim on dark hulls.
        dark_trim_value_max: f32 = 0.85,
        /// Least trim saturation on light hulls.
        light_trim_sat_min: f32 = 0.5,
        /// Most trim saturation on light hulls.
        light_trim_sat_max: f32 = 0.85,
        /// Darkest trim on light hulls.
        light_trim_value_min: f32 = 0.3,
        /// Lightest trim on light hulls.
        light_trim_value_max: f32 = 0.6,
    }
}

crate::tweaks! {
    /// Standing between NPC factions, -1 to 1.
    pub struct RelationTweaks {
        /// Everyone toward pirates.
        pirates: f32 = -1.0,
        /// Pirates toward other pirates.
        pirate_pirate: f32 = -0.2,
        /// Navy toward navy.
        navy_navy: f32 = -0.3,
        /// Navy and traders.
        navy_trader: f32 = 0.4,
        /// Industrial and traders.
        industrial_trader: f32 = 0.2,
        /// Collective and navy.
        collective_navy: f32 = -0.2,
        /// Width of the seeded rivalry or friendship (half each way).
        jitter: f32 = 0.6,
        /// Strongest standing either way (pirates aside).
        limit: f32 = 0.9,
    }
}

crate::tweaks! {
    pub struct Tweaks {
        /// Chance a name root has a middle syllable, 0-1.
        name_middle: f32 = 0.6,
        /// Least pirate belligerence, 0-1.
        pirate_aggression_min: f32 = 0.8,
        /// Most pirate belligerence, 0-1.
        pirate_aggression_max: f32 = 1.0,
        /// Least navy belligerence, 0-1.
        navy_aggression_min: f32 = 0.4,
        /// Most navy belligerence, 0-1.
        navy_aggression_max: f32 = 0.8,
        /// Least belligerence for everyone else, 0-1.
        other_aggression_min: f32 = 0.0,
        /// Most belligerence for everyone else, 0-1.
        other_aggression_max: f32 = 0.5,
        independent: IndependentTweaks,
        language: LanguageTweaks,
        livery: LiveryTweaks,
        relation: RelationTweaks,
    }
}

// DECISION factions-from-ids [deliberate]: Factions are generated, not authored: any 16-bit id grows a complete faction (name, colours, temperament, design language) from the id alone. A galaxy just picks which ones live in it.
//   why: 65,535 possible factions, and nothing about any of them has to be stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct FactionId(pub u16);

// DECISION independents [inferred]: Faction 0 is the independents, who include the player: neutral to everyone, with fixed colours.
pub const INDEPENDENT: FactionId = FactionId(0);

// DECISION five-ethoses [deliberate]: Every faction has one of five temperaments (mercantile, industrial, military, pirate, collective), which decides where it settles, what it builds and flies, how belligerent it is, and whom it likes.
//   why: one value drives behaviour, looks and politics, so they stay consistent.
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

/// A faction's way of building ships: a genome every hull it builds grows
/// from (see `design::Genome`), plus a few finishing preferences.
#[derive(Clone, Debug)]
pub struct Language {
    pub genome: Genome,
    /// Preference for bare metal over paint, [0,1].
    pub metal: f32,
    pub hot_engines: bool,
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
    static CACHE: RefCell<crate::tweak::Fresh<FactionId, Rc<Faction>>> = RefCell::new(crate::tweak::Fresh::new());
}

const ROOT_A: &[&str] = &["Aur", "Ves", "Kor", "Tal", "Sol", "Mir", "Dra", "Eld", "Nyx", "Qua", "Ise", "Rho", "Ath", "Bel", "Cyr", "Zan", "Hel", "Ul", "Pra", "Ost", "Var", "Ix", "Lum", "Sab", "Tor", "Ome", "Hal", "Cas", "Fen", "Gar"];
const ROOT_B: &[&str] = &["el", "ar", "on", "is", "ae", "or", "un", "ix", "an", "es", "ir", "ul", "ad", "eth", "os"];
const ROOT_C: &[&str] = &["ian", "ine", "ic", "an", "ese", "ari", "ite", "ish", "en", "ar", ""];

fn root(g: &mut Gen) -> String {
    let mid = if g.chance(crate::tweak::tweaks().faction.name_middle) { *g.pick(ROOT_B) } else { "" };
    format!("{}{}{}", g.pick(ROOT_A), mid, g.pick(ROOT_C))
}

// DECISION faction-names [inferred]: Faction names combine a made-up root with a noun that fits the ethos ("Mercantile Guild of Iseen", "Vesar Admiralty"); pirates sometimes get a colour instead ("Ashen Knives").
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
    use super::design::*;
    // DECISION temperament-leans-genome [deliberate]: A faction's genome is random, pulled 30-60% toward its ethos's taste: navies toward sharp flat hulls, traders toward smooth long ones, miners toward boxy sprawl, raiders toward lopsided junk, collectives toward round radial growths. (tweaks: faction.language)
    //   why: you can often guess a faction's temperament from its ships, but not always.
    // Temperaments lean the dice, softly: navies like sharp flat hulls,
    // traders smooth long ones, miners boxy sprawl, raiders lopsided junk,
    // collectives round radial growths. Everything else is chance.
    let prior: &[(usize, f32)] = match ethos {
        Ethos::Military => &[(NOSE, 0.1), (FLAT, 0.3), (ROUND, 0.1), (FACETS, 0.35), (SYM, 0.2), (ASYM, 0.0)],
        Ethos::Mercantile => &[(ROUND, 0.75), (FACETS, 0.8), (ELONG, 0.65), (DETAIL, 0.25), (SQUARE, 0.35)],
        Ethos::Industrial => &[(SQUARE, 0.85), (DETAIL, 0.85), (SPREAD, 0.6), (BRANCH, 0.6), (ROUND, 0.2)],
        Ethos::Pirate => &[(ASYM, 0.85), (DETAIL, 0.7), (SYM, 0.15), (SWEEP, 0.7), (ROUND, 0.1)],
        Ethos::Collective => &[(ROUND, 0.85), (FACETS, 0.85), (SYM, 0.75), (BRANCH, 0.65), (SPLAY, 0.6)],
    };
    let LanguageTweaks { lean_min, lean_max, metal_max, hot_engines } = crate::tweak::tweaks().faction.language;
    Language { genome: Genome::random(g).lean(prior, g.range(lean_min, lean_max)), metal: g.range(0.0, metal_max).powi(2), hot_engines: g.chance(hot_engines) }
}

// DECISION muted-paint-bright-trim [deliberate]: Hull paint is muted and mid-to-dark, like painted armour; saturation is spent on the trim, which covers only small areas. Light hulls get deep trim, dark hulls bright trim. Pirates are most often dark, then navies. (tweaks: faction.livery)
//   why: big areas of saturated colour look toy-like.
/// Paint and trim (sRGB): a dominant hull colour and a contrasting trim,
/// light hulls with deep trim or dark hulls with bright trim.
fn colours(l: &LiveryTweaks, ethos: Ethos, hue: f32, g: &mut Gen) -> (Vec3, Vec3) {
    let dark = g.chance(match ethos {
        Ethos::Pirate => l.pirate_dark,
        Ethos::Military => l.navy_dark,
        _ => l.other_dark,
    });
    // Hull paint is grounded: muted and mid-to-dark, like painted armour.
    // Saturation is spent on the trim, which only covers small areas.
    let sat = g.range(l.paint_sat_min, l.paint_sat_max).powf(l.paint_sat_curve) + if ethos == Ethos::Industrial { l.industrial_sat } else { 0.0 };
    let paint = if dark { hsv(hue, sat, g.range(l.dark_value_min, l.dark_value_max)) } else { hsv(hue, sat * l.light_sat, g.range(l.light_value_min, l.light_value_max)) };
    let trim_hue = if g.chance(l.trim_same_hue) { hue } else if g.chance(l.trim_complement) { hue + 0.5 } else { g.range(l.accent_hue_min, l.accent_hue_max) };
    let trim = if dark { hsv(trim_hue, g.range(l.dark_trim_sat_min, l.dark_trim_sat_max), g.range(l.dark_trim_value_min, l.dark_trim_value_max)) } else { hsv(trim_hue, g.range(l.light_trim_sat_min, l.light_trim_sat_max), g.range(l.light_trim_value_min, l.light_trim_value_max)) };
    (paint, trim)
}

impl Faction {
    /// The faction behind `id`. Pure: the same id always yields the same
    /// faction. Memoized per thread.
    pub fn of(id: FactionId) -> Rc<Faction> {
        CACHE.with(|c| c.borrow_mut().get(&id)).unwrap_or_else(|| {
            let f = Rc::new(Faction::generate(id));
            CACHE.with(|c| c.borrow_mut().put(id, f))
        })
    }

    fn generate(id: FactionId) -> Faction {
        let seed = mix64(0xfac7_1095 ^ id.0 as u64);
        let mut g = Gen::seeded(seed);
        let ethos = Faction::ethos_of(id);
        let t = crate::tweak::tweaks();
        let ft = &t.faction;
        if id == INDEPENDENT {
            // Balanced aerospace courier/frontier language: crisp chined hull,
            // compact heroic proportions, clean wings/nacelles (no boxy pencil look).
            let IndependentTweaks { elong, flat, nose, tail, bulge, facets, square, branch, depth, decay, spread, splay, sweep, sym, detail, round, ring, asym, metal, aggression } = ft.independent;
            let lang = Language {
                genome: Genome([elong, flat, nose, tail, bulge, facets, square, branch, depth, decay, spread, splay, sweep, sym, detail, round, ring, asym]),
                metal,
                hot_engines: false,
            };
            return Faction {
                id,
                name: "Independent".into(),
                short: "IND".into(),
                ethos,
                color: Vec3::new(0.8, 0.8, 0.8),
                paint: Vec3::new(0.76, 0.78, 0.81),
                trim: Vec3::new(0.20, 0.48, 0.86),
                pattern: 3,
                lamp: Vec3::new(0.45, 0.92, 1.0),
                aggression,
                language: lang,
                seed,
            };
        }
        let name = title(ethos, &mut g);
        let short: String = name.split(|c: char| !c.is_alphabetic()).filter(|w| w.len() > 2 && *w != "of").flat_map(|w| w.chars().next()).take(3).collect::<String>().to_uppercase();
        let short = if short.len() < 3 { name.chars().filter(|c| c.is_alphabetic()).take(3).collect::<String>().to_uppercase() } else { short };
        // Colour: a hue of its own; temperament decides how it is worn.
        // DECISION ethos-hues [inferred]: Pirates lean toward red hues and navies toward blue; everyone else picks freely. (tweaks: faction.livery)
        let l = &ft.livery;
        let hue = match ethos {
            Ethos::Pirate if g.chance(l.pirate_red_chance) => g.range(l.pirate_hue_min, l.pirate_hue_max),
            Ethos::Military if g.chance(l.navy_blue_chance) => g.range(l.navy_hue_min, l.navy_hue_max),
            _ => g.f32(),
        };
        let (paint, trim) = colours(l, ethos, hue, &mut g);
        let color = hsv(hue, l.ui_saturation, 1.0);
        let lamp = hsv(if g.chance(l.lamp_same_hue) { hue } else { g.f32() }, l.lamp_saturation, 1.0);
        // DECISION ethos-liveries [inferred]: Each ethos picks its livery from a few that fit: battered plate for raiders, workhorse grime for miners, navy plate for militaries, clean finishes for traders and collectives.
        // Liveries: clean paint for most, battered for raiders and miners.
        let pattern = match ethos {
            Ethos::Pirate => *g.pick(&[2u8, 8]),
            Ethos::Industrial => *g.pick(&[5u8, 11, 0]),
            Ethos::Military => *g.pick(&[3u8, 9, 4]),
            Ethos::Mercantile => *g.pick(&[1u8, 7, 4, 10]),
            Ethos::Collective => *g.pick(&[6u8, 1, 10]),
        };
        Faction {
            id,
            name: name.into(),
            short: short.into(),
            ethos,
            color,
            paint,
            trim,
            pattern,
            lamp,
            // DECISION aggression [default]: Pirates are the most belligerent (0.8 to 1), militaries next (0.4 to 0.8), everyone else 0 to 0.5. (tweaks: faction.*_aggression_*)
            aggression: match ethos {
                Ethos::Pirate => g.range(ft.pirate_aggression_min, ft.pirate_aggression_max),
                Ethos::Military => g.range(ft.navy_aggression_min, ft.navy_aggression_max),
                _ => g.range(ft.other_aggression_min, ft.other_aggression_max),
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

    // DECISION who-builds-what [inferred]: Pirates build no haulers or capitals, and industrial factions no capitals; everyone else builds every role.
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
    // DECISION faction-relations [deliberate]: Relations between factions are fixed, symmetric and computed from the pair: everyone hates pirates (pirates mildly dislike each other), navies distrust navies, navies and traders get along, then a seeded rivalry or friendship of up to 0.3 either way. (tweaks: faction.relation)
    //   why: politics that are consistent and need no storage, with some surprises.
    //   alt: relations that drift over time with wars and events.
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
        let RelationTweaks { pirates, pirate_pirate, navy_navy, navy_trader, industrial_trader, collective_navy, jitter, limit } = crate::tweak::tweaks().faction.relation;
        use Ethos::*;
        let base = match (ea, eb) {
            (Pirate, Pirate) => pirate_pirate,
            (Pirate, _) | (_, Pirate) => return pirates,
            (Military, Military) => navy_navy,
            (Military, Mercantile) | (Mercantile, Military) => navy_trader,
            (Industrial, Mercantile) | (Mercantile, Industrial) => industrial_trader,
            (Collective, Military) | (Military, Collective) => collective_navy,
            _ => 0.0,
        };
        let jitter = ((mix64((a.0 as u64) << 16 | b.0 as u64) >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * jitter;
        (base + jitter).clamp(-limit, limit)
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
