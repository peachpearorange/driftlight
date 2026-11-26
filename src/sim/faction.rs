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

/// A school of ship design: the silhouette family every hull a faction
/// builds belongs to. Factions of one school still differ in proportions,
/// details and paint, but you can tell a Wedge fleet from a Seed swarm at a
/// glance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum School {
    /// Angular arrowheads with stepped superstructure and a row of engines.
    Wedge,
    /// Long needles: a slim spine, a collar, cruciform fins, one great bell.
    Lancer,
    /// Exposed truss with a cab up front and modules clamped along it.
    Frame,
    /// Grown, not built: smooth ovoids, swept petals, glowing seams.
    Seed,
    /// Scrap welded to an oversized engine; plates, rams and spikes.
    Junker,
    /// Discs and rings, the odd saucer-and-nacelles cruiser.
    Saucer,
    /// Tall, dark, pointed: a prow blade, spires and gilded windows.
    Cathedral,
    /// Streamliners: teardrop fuselages, tall fins, chrome and racing stripes.
    Deco,
}

impl School {
    pub const ALL: [School; 8] = [School::Wedge, School::Lancer, School::Frame, School::Seed, School::Junker, School::Saucer, School::Cathedral, School::Deco];
    pub fn name(self) -> &'static str {
        match self {
            School::Wedge => "Wedge",
            School::Lancer => "Lancer",
            School::Frame => "Frame",
            School::Seed => "Seed",
            School::Junker => "Junker",
            School::Saucer => "Saucer",
            School::Cathedral => "Cathedral",
            School::Deco => "Deco",
        }
    }
    /// Which hull forms the school builds, and how often.
    pub fn forms(self) -> &'static [(Form, f32)] {
        use Form::*;
        match self {
            School::Wedge => &[(Delta, 3.0), (Block, 1.2), (Spine, 1.0)],
            School::Lancer => &[(Spine, 3.0), (Spindle, 1.5), (Ring, 1.0)],
            School::Frame => &[(Block, 2.0), (Spindle, 2.0), (Spine, 1.0), (Twin, 1.0)],
            School::Seed => &[(Cluster, 2.5), (Spindle, 1.2), (Disc, 1.0)],
            School::Junker => &[(Spine, 2.0), (Twin, 1.5), (Delta, 1.0)],
            School::Saucer => &[(Disc, 3.0), (Ring, 1.5)],
            School::Cathedral => &[(Spine, 2.0), (Block, 1.5), (Delta, 1.0)],
            School::Deco => &[(Spine, 2.0), (Spindle, 1.5), (Twin, 1.0)],
        }
    }
    /// Which motifs belong to the school's vocabulary, and how strongly.
    pub fn motifs(self) -> &'static [(Motif, f32)] {
        use Motif::*;
        match self {
            School::Wedge => &[(Armoured, 1.5), (Hammerhead, 0.8), (Stacked, 1.2), (Monolith, 1.0), (Winged, 0.4), (Ceramic, 0.6), (Spined, 0.4)],
            School::Lancer => &[(Sleek, 1.6), (Ringed, 1.0), (Podded, 0.8), (Chrome, 0.7), (Winged, 0.5), (Ceramic, 0.5)],
            School::Frame => &[(Industrial, 1.6), (Trussed, 1.4), (Stacked, 0.8), (Bulbous, 0.9), (Armoured, 0.6), (Podded, 0.6), (Asymmetric, 0.3)],
            School::Seed => &[(Organic, 2.0), (Bulbous, 1.0), (Crystal, 0.8), (Sleek, 0.6), (Ringed, 0.5), (Podded, 0.6)],
            School::Junker => &[(Spined, 1.4), (Asymmetric, 1.4), (Industrial, 0.8), (Armoured, 0.8), (Winged, 0.6), (Podded, 0.7), (Hammerhead, 0.4)],
            School::Saucer => &[(Ringed, 1.4), (Chrome, 0.9), (Sleek, 0.7), (Bulbous, 0.6), (Crystal, 0.5), (Podded, 0.9)],
            School::Cathedral => &[(Spined, 1.4), (Armoured, 1.0), (Monolith, 1.0), (Stacked, 0.8), (Hammerhead, 0.7), (Crystal, 0.4)],
            School::Deco => &[(Sleek, 1.4), (Chrome, 1.2), (Winged, 1.0), (Podded, 1.0), (Ringed, 0.4)],
        }
    }
}

/// A faction's way of building ships: visual habits plus how strongly it
/// reaches for each hull form and motif. All knobs are tendencies in [0,1]
/// unless stated otherwise.
#[derive(Clone, Debug)]
pub struct Language {
    /// The silhouette family.
    pub school: School,
    /// Faction-wide habits the school's builder reads (each in [0,1]): the
    /// same knobs give every hull of a faction its family resemblance.
    pub habits: [f32; 8],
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

/// Which school a faction of this temperament tends to build in.
fn school_for(ethos: Ethos, g: &mut Gen) -> School {
    use School::*;
    let table: &[(School, f32)] = match ethos {
        Ethos::Military => &[(Wedge, 3.0), (Cathedral, 2.0), (Lancer, 1.5), (Frame, 0.4)],
        Ethos::Mercantile => &[(Deco, 3.0), (Lancer, 2.0), (Saucer, 1.5), (Wedge, 0.5)],
        Ethos::Industrial => &[(Frame, 4.0), (Wedge, 0.8), (Lancer, 0.6)],
        Ethos::Pirate => &[(Junker, 5.0), (Frame, 0.4)],
        Ethos::Collective => &[(Seed, 3.0), (Saucer, 2.0), (Cathedral, 1.0)],
    };
    let total: f32 = table.iter().map(|t| t.1).sum();
    let mut r = g.range(0.0, total);
    for &(s, w) in table {
        if r < w {
            return s;
        }
        r -= w;
    }
    table[0].0
}

fn language(ethos: Ethos, school: School, g: &mut Gen) -> Language {
    let mut l = Language {
        school,
        habits: [0.0; 8].map(|_| g.f32()),
        sides: *g.pick(&[4, 6, 6, 8, 8, 10, 12]),
        squircle: g.range(2.2, 6.0),
        round: g.range(0.02, 0.2),
        slender: g.range(0.9, 1.2),
        flat: g.range(0.45, 0.8),
        wings: g.range(0.0, 0.6),
        sweep: g.range(0.1, 0.7),
        nacelles: g.range(0.0, 0.7),
        fins: g.range(0.2, 0.9),
        greebles: g.range(0.2, 0.7),
        asym: 0.0,
        banding: g.range(0.1, 0.5),
        metal: g.range(0.0, 0.4),
        hot_engines: g.chance(0.5),
        // Forms and motifs come from the school, each weight nudged so two
        // factions of one school still lean differently.
        forms: school.forms().iter().map(|&(f, w)| (f, w * g.range(0.5, 1.5))).collect(),
        motifs: school.motifs().iter().map(|&(m, w)| (m, w * g.range(0.3, 1.7))).collect(),
    };
    match school {
        School::Seed | School::Deco => l.round = l.round.max(0.15),
        School::Junker => l.asym = g.range(0.3, 0.7),
        School::Cathedral | School::Wedge => l.round = l.round.min(0.06),
        _ => {}
    }
    if ethos == Ethos::Military {
        l.asym = 0.0;
    }
    l
}

/// Paint and trim (sRGB) in the school's manner: a dominant hull colour, a
/// secondary for stripes and trim. Hue is the faction's own.
fn colours(school: School, ethos: Ethos, hue: f32, g: &mut Gen) -> (Vec3, Vec3) {
    let comp = hue + 0.5;
    match school {
        // Navy greys and off-whites; the faction hue lives in the trim.
        School::Wedge => (
            if g.chance(0.5) { hsv(hue, g.range(0.04, 0.12), g.range(0.62, 0.8)) } else { hsv(hue, g.range(0.1, 0.25), g.range(0.32, 0.45)) },
            hsv(hue, g.range(0.55, 0.8), g.range(0.6, 0.85)),
        ),
        // White or silver needles with a coloured band.
        School::Lancer => (hsv(hue, g.range(0.0, 0.08), g.range(0.78, 0.9)), hsv(hue, g.range(0.6, 0.85), g.range(0.55, 0.8))),
        // Safety yellow, orange or white workhorses with dark trim.
        School::Frame => {
            let h = if g.chance(0.6) { g.range(0.08, 0.15) } else { hue };
            (hsv(h, g.range(0.6, 0.85), g.range(0.7, 0.88)), hsv(h, g.range(0.1, 0.3), g.range(0.16, 0.26)))
        }
        // Living colours: deep, slightly iridescent hues.
        School::Seed => (hsv(hue, g.range(0.35, 0.6), g.range(0.45, 0.7)), hsv(hue + g.range(-0.12, 0.12), g.range(0.3, 0.6), g.range(0.75, 0.92))),
        // Rust, oxblood or black, with bone or hazard warpaint.
        School::Junker => (
            hsv(g.range(-0.03, 0.06), g.range(0.45, 0.8), g.range(0.22, 0.42)),
            if g.chance(0.5) { hsv(0.12, g.range(0.15, 0.35), g.range(0.78, 0.9)) } else { hsv(g.range(0.1, 0.15), 0.85, 0.85) },
        ),
        // Pale hulls with a cool trim.
        School::Saucer => (hsv(hue, g.range(0.05, 0.15), g.range(0.75, 0.88)), hsv(comp, g.range(0.4, 0.65), g.range(0.45, 0.7))),
        // Dark lacquer with gilt or blood-red trim.
        School::Cathedral => (
            hsv(hue, g.range(0.2, 0.5), g.range(0.14, 0.26)),
            if g.chance(0.6) { hsv(0.11, g.range(0.55, 0.75), g.range(0.7, 0.85)) } else { hsv(0.99, 0.75, 0.6) },
        ),
        // Cream, mint or sky hulls with a bold stripe.
        School::Deco => (
            hsv(hue, g.range(0.1, 0.28), g.range(0.82, 0.93)),
            hsv(if ethos == Ethos::Mercantile && g.chance(0.4) { 0.0 } else { comp }, g.range(0.6, 0.85), g.range(0.55, 0.75)),
        ),
    }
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
            let lang = language(Ethos::Industrial, School::Frame, &mut g);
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
        // Colour: a hue of its own; the school decides how it is worn.
        let hue = match ethos {
            Ethos::Pirate if g.chance(0.6) => g.range(-0.04, 0.06),
            Ethos::Military if g.chance(0.5) => g.range(0.55, 0.68),
            _ => g.f32(),
        };
        let school = school_for(ethos, &mut g);
        let (paint, trim) = colours(school, ethos, hue, &mut g);
        let color = hsv(hue, 0.65, 1.0);
        let lamp = hsv(if g.chance(0.6) { hue } else { g.f32() }, 0.55, 1.0);
        // Liveries: clean paint for most, battered for raiders and miners.
        let pattern = match school {
            School::Junker => *g.pick(&[2u8, 8]),
            School::Frame => *g.pick(&[5u8, 11]),
            School::Wedge | School::Cathedral => *g.pick(&[3u8, 9]),
            School::Deco | School::Saucer => *g.pick(&[1u8, 7]),
            School::Lancer => *g.pick(&[4u8, 10]),
            School::Seed => *g.pick(&[6u8, 1]),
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
            aggression: match ethos {
                Ethos::Pirate => g.range(0.8, 1.0),
                Ethos::Military => g.range(0.4, 0.8),
                _ => g.range(0.0, 0.5),
            },
            language: language(ethos, school, &mut g),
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
