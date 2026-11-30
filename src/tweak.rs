//! Hand-tuned numbers: every constant worth a human's eye (drag, ranges,
//! planet sizes, the look, proc-gen proportions) lives in one table that the
//! in-game tweak panel edits and `tweaks.ron` stores.
//!
//! Each module declares its own group with [`tweaks!`](crate::tweaks), next to
//! the code that reads it, and [`Tweaks`] gathers the groups. Code reads a
//! value with `tweaks().flight.boost`.

// DECISION tweak-table [deliberate]: Tuning numbers live in one process-wide table, read anywhere with `tweaks()`, not in the `World`. The table is baked into the binary from `tweaks.ron`; native builds read the file again at start and write it back whenever the panel changes a value.
//   why: the player wants to set the numbers by hand, live, until they like the result. Proc gen and the renderer don't see the `World`, and the table is configuration, not game state.
//   alt: a field on `World`, threaded through every content and render function.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

/// One adjustable number.
pub trait Knob {
    fn get(&self) -> f32;
    fn set(&mut self, v: f32);
    fn integer(&self) -> bool;
}

/// A leaf the panel can show.
pub struct Entry<'a> {
    pub path: String,
    pub doc: &'static str,
    pub knob: &'a mut dyn Knob,
}

/// Something holding knobs: a number, or a group of them.
pub trait Tweak {
    fn walk(&mut self, path: &str, doc: &'static str, f: &mut dyn FnMut(Entry<'_>));
}

macro_rules! knobs {
    ($($t:ty: $integer:expr),*) => {$(
        impl Knob for $t {
            fn get(&self) -> f32 {
                *self as f32
            }
            fn set(&mut self, v: f32) {
                *self = if $integer { v.round() as $t } else { v as $t }
            }
            fn integer(&self) -> bool {
                $integer
            }
        }
        impl Tweak for $t {
            fn walk(&mut self, path: &str, doc: &'static str, f: &mut dyn FnMut(Entry<'_>)) {
                f(Entry { path: path.to_string(), doc, knob: self })
            }
        }
    )*};
}
knobs!(f32: false, u8: true, u16: true, u32: true, i32: true, usize: true);

pub fn join(path: &str, name: &str) -> String {
    if path.is_empty() { name.to_string() } else { format!("{path}.{name}") }
}

/// Declare a group of tweaks: a struct whose fields are numbers (with their
/// defaults) or nested groups (defaulting to their own defaults). Doc
/// comments show in the panel.
///
/// ```ignore
/// crate::tweaks! {
///     pub struct Tweaks {
///         /// Speed multiplier while boosting.
///         boost: f32 = 2.2,
///         craters: u32 = 6,
///         wing: WingTweaks,
///     }
/// }
/// ```
#[macro_export]
macro_rules! tweaks {
    ($(#[$m:meta])* $vis:vis struct $name:ident { $( $(#[doc = $doc:literal])* $field:ident : $ty:ty $(= $default:expr)? ),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq, ::serde::Serialize, ::serde::Deserialize)]
        #[serde(default)]
        $vis struct $name { $( $(#[doc = $doc])* pub $field: $ty ),* }
        impl Default for $name {
            fn default() -> Self {
                Self { $( $field: $crate::tweaks!(@default $($default)?) ),* }
            }
        }
        impl $crate::tweak::Tweak for $name {
            #[allow(unused_variables)]
            fn walk(&mut self, path: &str, _doc: &'static str, f: &mut dyn FnMut($crate::tweak::Entry<'_>)) {
                $( $crate::tweak::Tweak::walk(&mut self.$field, &$crate::tweak::join(path, stringify!($field)), concat!($($doc, "\n",)* ""), f); )*
            }
        }
    };
    (@default) => { Default::default() };
    (@default $e:expr) => { $e };
}

/// What has to be rebuilt when a group's numbers change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Regen {
    /// Read every frame or step: nothing.
    Live,
    /// Models, planet maps and other content caches are rebuilt (when you let go of the knob).
    Models,
    /// Only a newly generated galaxy shows them.
    Galaxy,
}

crate::tweaks! {
    /// Every group, by module.
    pub struct Tweaks {
        look: crate::render::Tweaks,
        camera: crate::ui::camera::Tweaks,
        world: crate::sim::world::Tweaks,
        step: crate::sim::step::Tweaks,
        flight: crate::sim::flight::Tweaks,
        ai: crate::sim::ai::Tweaks,
        nav: crate::sim::nav::Tweaks,
        combat: crate::sim::combat::Tweaks,
        modules: crate::sim::modules::Tweaks,
        tacs: crate::sim::tacs::Tweaks,
        boarding: crate::sim::boarding::Tweaks,
        salvage: crate::sim::salvage::Tweaks,
        economy: crate::sim::economy::Tweaks,
        fleets: crate::sim::fleets::Tweaks,
        sites: crate::sim::sites::Tweaks,
        spawn: crate::sim::spawn::Tweaks,
        missions: crate::sim::missions::Tweaks,
        life: crate::sim::life::Tweaks,
        industry: crate::sim::industry::Tweaks,
        shipyard: crate::sim::shipyard::Tweaks,
        workshop: crate::sim::workshop::Tweaks,
        crew: crate::sim::crew::Tweaks,
        design: crate::sim::design::Tweaks,
        faction: crate::sim::faction::Tweaks,
        galaxy: crate::sim::gen::Tweaks,
        content: crate::content::Tweaks,
        hullgen: crate::content::hullgen::Tweaks,
        shipgen: crate::content::shipgen::Tweaks,
        structures: crate::content::structures::Tweaks,
        stations: crate::content::stations::Tweaks,
        greeble: crate::content::greeble::Tweaks,
        fittings: crate::content::fittings::Tweaks,
        creatures: crate::content::creatures::Tweaks,
        celestial: crate::content::celestial::Tweaks,
        planets: crate::render::planets::Tweaks,
        map: crate::ui::map::Tweaks,
        hud: crate::ui::view::Tweaks,
        input: crate::ui::input::Tweaks,
        radial: crate::ui::radial::Tweaks,
    }
}

impl Tweaks {
    /// What changing a top-level group means; groups not listed are live.
    pub const REGEN: &[(&str, Regen)] = &[("design", Regen::Models), ("faction", Regen::Models), ("galaxy", Regen::Galaxy), ("hullgen", Regen::Models), ("shipgen", Regen::Models), ("structures", Regen::Models), ("stations", Regen::Models), ("greeble", Regen::Models), ("fittings", Regen::Models), ("creatures", Regen::Models), ("celestial", Regen::Models), ("planets", Regen::Models)];

    pub fn regen(path: &str) -> Regen {
        let top = path.split('.').next().unwrap_or("");
        Tweaks::REGEN.iter().find(|(g, _)| *g == top).map_or(Regen::Live, |&(_, r)| r)
    }
}

const BAKED: &str = include_str!("../tweaks.ron");
#[cfg(not(target_arch = "wasm32"))]
const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tweaks.ron");

fn parse(src: &str) -> Option<Tweaks> {
    ron::from_str(src).map_err(|e| eprintln!("tweaks.ron: {e}")).ok()
}

/// The file on disk (native) or the copy baked in at build time.
fn load() -> Tweaks {
    #[cfg(not(target_arch = "wasm32"))]
    let disk = std::fs::read_to_string(FILE).ok().and_then(|s| parse(&s));
    #[cfg(target_arch = "wasm32")]
    let disk = None;
    disk.or_else(|| parse(BAKED)).unwrap_or_default()
}

static TWEAKS: LazyLock<RwLock<Arc<Tweaks>>> = LazyLock::new(|| RwLock::new(Arc::new(load())));
/// Bumped whenever a `Regen::Models` change is committed.
static EPOCH: AtomicU32 = AtomicU32::new(0);
static MODELS_DIRTY: AtomicBool = AtomicBool::new(false);
static GALAXY_STALE: AtomicBool = AtomicBool::new(false);

/// The current numbers.
pub fn tweaks() -> Arc<Tweaks> {
    TWEAKS.read().expect("tweaks").clone()
}

/// Changes as often as content built from the tweaks goes stale: a cache of
/// such content keeps the epoch it was built in, and is dropped when it differs.
pub fn epoch() -> u32 {
    EPOCH.load(Ordering::Relaxed)
}

/// A memo of content built from tweaks: it empties itself when the epoch
/// moves on, so the content is rebuilt with the new numbers.
pub struct Fresh<K, V> {
    epoch: u32,
    map: std::collections::HashMap<K, V>,
}

impl<K: std::hash::Hash + Eq, V: Clone> Fresh<K, V> {
    pub fn new() -> Self {
        Fresh { epoch: epoch(), map: Default::default() }
    }

    pub fn get(&mut self, k: &K) -> Option<V> {
        if self.epoch != epoch() {
            self.map.clear();
            self.epoch = epoch();
        }
        self.map.get(k).cloned()
    }

    /// Store a value, made without holding the memo (so making it may use
    /// the memo too).
    pub fn put(&mut self, k: K, v: V) -> V {
        self.map.insert(k, v.clone());
        v
    }
}

impl<K: std::hash::Hash + Eq, V: Clone> Default for Fresh<K, V> {
    fn default() -> Self {
        Fresh::new()
    }
}

/// A tweak changed that only a new galaxy shows.
pub fn galaxy_stale() -> bool {
    GALAXY_STALE.load(Ordering::Relaxed)
}

/// A new galaxy is being made: it shows every tweak, and content built
/// from the old one is stale.
pub fn regenerated() {
    GALAXY_STALE.store(false, Ordering::Relaxed);
    EPOCH.fetch_add(1, Ordering::Relaxed);
}

/// One row of the panel: where a knob sits and its default.
pub struct Slot {
    pub path: String,
    pub doc: &'static str,
    pub default: f32,
    pub integer: bool,
}

/// Every knob, in declaration order (a knob's index is its place here).
pub fn layout() -> &'static [Slot] {
    static LAYOUT: LazyLock<Vec<Slot>> = LazyLock::new(|| {
        let mut v = vec![];
        Tweaks::default().walk("", "", &mut |e| v.push(Slot { path: e.path, doc: e.doc, default: e.knob.get(), integer: e.knob.integer() }));
        v
    });
    &LAYOUT
}

/// Current values, by knob index.
pub fn values() -> Vec<f32> {
    let mut v = Vec::with_capacity(layout().len());
    (*tweaks()).clone().walk("", "", &mut |e| v.push(e.knob.get()));
    v
}

/// Four significant figures, so the file stays readable.
fn tidy(v: f32) -> f32 {
    if v == 0.0 || !v.is_finite() {
        0.0
    } else {
        let m = 10f32.powi(3 - v.abs().log10().floor() as i32);
        (v * m).round() / m
    }
}

/// Set knob `i`. Live groups show it at once; others wait for `commit`.
pub fn set(i: usize, v: f32) {
    let mut t = (*tweaks()).clone();
    let mut n = 0;
    t.walk("", "", &mut |e| {
        if n == i {
            e.knob.set(tidy(v));
            match Tweaks::regen(&e.path) {
                Regen::Live => {}
                Regen::Models => MODELS_DIRTY.store(true, Ordering::Relaxed),
                Regen::Galaxy => GALAXY_STALE.store(true, Ordering::Relaxed),
            }
        }
        n += 1;
    });
    *TWEAKS.write().expect("tweaks") = Arc::new(t);
}

pub fn reset(i: usize) {
    layout().get(i).into_iter().for_each(|s| set(i, s.default))
}

/// Done adjusting: rebuild stale content and save the file (native only).
pub fn commit() {
    if MODELS_DIRTY.swap(false, Ordering::Relaxed) {
        EPOCH.fetch_add(1, Ordering::Relaxed);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let text = ron::ser::to_string_pretty(&*tweaks(), ron::ser::PrettyConfig::default()).expect("serialise tweaks");
        if let Err(e) = std::fs::write(FILE, text + "\n") {
            eprintln!("saving {FILE}: {e}")
        }
    }
}

/// Whether the panel can save (native builds write `tweaks.ron`).
pub const SAVES: bool = cfg!(not(target_arch = "wasm32"));
