//! Small functional vocabulary shared across the crate.
//!
//! The simulation is written as `World -> World` transformations that take
//! the world by ownership. These helpers make that style pleasant in Rust:
//! piping, Clojure-style `update`, consuming edits on std collections, and a
//! few numeric combinators.

use std::collections::{BTreeMap, BTreeSet};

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

/// Consuming edits: each takes the collection by value, changes it in
/// place and hands it back, so edits chain in ownership-passing style.
pub trait MapExt<K, V>: Sized {
    /// With `k` set to `v`.
    fn update(self, k: K, v: V) -> Self;
    /// With `k` removed.
    fn without(self, k: &K) -> Self;
    /// With `k` set to `f(old value, if any)`.
    fn upsert(self, k: K, f: impl FnOnce(Option<V>) -> V) -> Self;
}

impl<K: Ord, V> MapExt<K, V> for BTreeMap<K, V> {
    fn upsert(mut self, k: K, f: impl FnOnce(Option<V>) -> V) -> Self {
        let old = self.remove(&k);
        self.insert(k, f(old));
        self
    }
    fn update(mut self, k: K, v: V) -> Self {
        self.insert(k, v);
        self
    }
    fn without(mut self, k: &K) -> Self {
        self.remove(k);
        self
    }
}

pub trait SetExt<T>: Sized {
    /// With `t` added.
    fn update(self, t: T) -> Self;
    /// With `t` removed.
    fn without(self, t: &T) -> Self;
}

impl<T: Ord> SetExt<T> for BTreeSet<T> {
    fn update(mut self, t: T) -> Self {
        self.insert(t);
        self
    }
    fn without(mut self, t: &T) -> Self {
        self.remove(t);
        self
    }
}

pub trait VecExt<T>: Sized {
    /// With element `i` replaced by `t`.
    fn update(self, i: usize, t: T) -> Self;
    /// With `t` appended.
    fn pushed(self, t: T) -> Self;
}

impl<T> VecExt<T> for Vec<T> {
    fn update(mut self, i: usize, t: T) -> Self {
        self[i] = t;
        self
    }
    fn pushed(mut self, t: T) -> Self {
        self.push(t);
        self
    }
}

/// Clojure's `update`: replace the value at `k` with `f(value)`, if present.
pub fn update<K: Ord, V>(mut m: BTreeMap<K, V>, k: &K, f: impl FnOnce(V) -> V) -> BTreeMap<K, V> {
    if let Some((k, v)) = m.remove_entry(k) {
        m.insert(k, f(v));
    }
    m
}

/// Map over every value (keys preserved).
pub fn map_vals<K: Ord, V>(m: BTreeMap<K, V>, mut f: impl FnMut(&K, V) -> V) -> BTreeMap<K, V> {
    m.into_iter().map(|(k, v)| { let v = f(&k, v); (k, v) }).collect()
}

/// Keep only the entries satisfying `pred`.
pub fn filter_vals<K: Ord, V>(mut m: BTreeMap<K, V>, mut pred: impl FnMut(&K, &V) -> bool) -> BTreeMap<K, V> {
    m.retain(|k, v| pred(k, v));
    m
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
