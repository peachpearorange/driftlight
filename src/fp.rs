//! Small functional vocabulary shared across the crate.
//!
//! The simulation is written as `World -> World` transformations. These
//! helpers make that style pleasant in Rust: piping, Clojure-style `update`
//! on persistent maps, and a few numeric combinators.

use im::OrdMap;

/// `x.pipe(f)` is `f(x)`: lets a chain of transformations read top-to-bottom.
pub trait Pipe: Sized {
    #[inline]
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }

    /// Apply `f` only when `cond` holds.
    #[inline]
    fn pipe_if(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond {
            f(self)
        } else {
            self
        }
    }

    /// Apply `f` when the option is `Some`, threading the payload in.
    #[inline]
    fn pipe_some<T>(self, opt: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        match opt {
            Some(t) => f(self, t),
            None => self,
        }
    }

    /// Fold an iterator into `self` (`reduce` with the accumulator first).
    #[inline]
    fn fold_in<T>(self, items: impl IntoIterator<Item = T>, f: impl FnMut(Self, T) -> Self) -> Self {
        items.into_iter().fold(self, f)
    }
}
impl<T> Pipe for T {}

/// Clojure's `update`: replace the value at `k` with `f(value)`, if present.
pub fn update<K: Ord + Clone, V: Clone>(m: OrdMap<K, V>, k: &K, f: impl FnOnce(V) -> V) -> OrdMap<K, V> {
    match m.get(k).cloned() {
        Some(v) => m.update(k.clone(), f(v)),
        None => m,
    }
}

/// Map over every value (keys preserved). Builds a fresh persistent map.
pub fn map_vals<K: Ord + Clone, V: Clone>(m: OrdMap<K, V>, mut f: impl FnMut(&K, V) -> V) -> OrdMap<K, V> {
    m.into_iter().map(|(k, v)| { let v = f(&k, v); (k, v) }).collect()
}

/// Keep only the entries satisfying `pred`.
pub fn filter_vals<K: Ord + Clone, V: Clone>(m: OrdMap<K, V>, mut pred: impl FnMut(&K, &V) -> bool) -> OrdMap<K, V> {
    m.into_iter().filter(|(k, v)| pred(k, v)).collect()
}

/// The element minimizing `key`, for floats.
pub fn min_by_f32<T>(items: impl IntoIterator<Item = T>, mut key: impl FnMut(&T) -> f32) -> Option<T> {
    items
        .into_iter()
        .map(|t| (key(&t), t))
        .fold(None, |best: Option<(f32, T)>, (k, t)| match best {
            Some((bk, _)) if bk <= k => best,
            _ => Some((k, t)),
        })
        .map(|(_, t)| t)
}

/// The element maximizing `key`, for floats.
pub fn max_by_f32<T>(items: impl IntoIterator<Item = T>, mut key: impl FnMut(&T) -> f32) -> Option<T> {
    min_by_f32(items, |t| -key(t))
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Move `x` toward `target` by at most `step`.
#[inline]
pub fn approach(x: f32, target: f32, step: f32) -> f32 {
    if x < target { (x + step).min(target) } else { (x - step).max(target) }
}

/// Frame-rate independent exponential smoothing factor.
#[inline]
pub fn damp(rate: f32, dt: f32) -> f32 {
    1.0 - (-rate * dt).exp()
}
