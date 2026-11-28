//! A pure, splittable random number generator.
//!
//! `Rng` is a `Copy` value: drawing a number returns the number *and* the next
//! generator, Haskell style. For dense generation code (procedural models,
//! textures) `Rng::run` offers an ST-monad flavoured escape hatch: mutation is
//! confined to a closure and the advanced generator is handed back.

// DECISION pure-rng [deliberate]: Randomness is a pure, splittable generator value: drawing returns the number and the next generator. Dense generation code uses a closure where mutation is confined and the advanced generator is handed back.
//   why: everything seeded is reproducible, and the world's randomness lives in the world value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rng(u64);

#[inline]
pub fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Stateless hash of a few integers to a float in [0,1). Used by noise.
#[inline]
pub fn hash01(seed: u64, a: i64, b: i64, c: i64) -> f32 {
    let h = mix64(seed ^ mix64(a as u64 ^ mix64(b as u64 ^ mix64(c as u64 ^ 0x9e37_79b9))));
    (h >> 40) as f32 / (1u64 << 24) as f32
}

impl Rng {
    pub const fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x2545_f491_4f6c_dd1d)
    }

    pub fn next_u64(self) -> (u64, Rng) {
        let s = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        (mix64(s), Rng(s))
    }

    pub fn f32(self) -> (f32, Rng) {
        let (x, r) = self.next_u64();
        ((x >> 40) as f32 / (1u64 << 24) as f32, r)
    }

    pub fn range(self, lo: f32, hi: f32) -> (f32, Rng) {
        let (x, r) = self.f32();
        (lo + (hi - lo) * x, r)
    }

    /// Two independent generators from one.
    pub fn split(self) -> (Rng, Rng) {
        let (a, r) = self.next_u64();
        (Rng(mix64(a ^ 0x5851_f42d_4c95_7f2d)), r)
    }

    /// A generator deterministically derived from this one and a key,
    /// without advancing this one. Handy for "the rng of entity #k".
    pub fn fork(self, key: u64) -> Rng {
        Rng(mix64(self.0 ^ mix64(key.wrapping_add(0x632b_e59b_d9b4_e019))))
    }

    /// Run a generation routine with a locally mutable generator.
    pub fn run<T>(self, f: impl FnOnce(&mut Gen) -> T) -> (T, Rng) {
        let mut g = Gen(self);
        let t = f(&mut g);
        (t, g.0)
    }
}

/// Locally-mutable view of an `Rng`, only obtainable through `Rng::run`
/// (or `Gen::seeded` for self-contained generation).
pub struct Gen(Rng);

impl Gen {
    pub fn seeded(seed: u64) -> Gen {
        Gen(Rng::new(seed))
    }
    pub fn f32(&mut self) -> f32 {
        let (x, r) = self.0.f32();
        self.0 = r;
        x
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }
    pub fn int(&mut self, lo: i32, hi_inclusive: i32) -> i32 {
        lo + ((self.f32() * (hi_inclusive - lo + 1) as f32) as i32).min(hi_inclusive - lo)
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f32() < p
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.int(0, xs.len() as i32 - 1) as usize]
    }
    pub fn u64(&mut self) -> u64 {
        let (x, r) = self.0.next_u64();
        self.0 = r;
        x
    }
    pub fn unit_vec3(&mut self) -> glam::Vec3 {
        let z = self.range(-1.0, 1.0);
        let a = self.range(0.0, std::f32::consts::TAU);
        let r = (1.0 - z * z).sqrt();
        glam::Vec3::new(r * a.cos(), r * a.sin(), z)
    }
    pub fn rng(&self) -> Rng {
        self.0
    }
}
