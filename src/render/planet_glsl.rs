//! GLSL for worlds: the one-off surface bake, the per-pixel body shader, the
//! atmosphere shell and the rings. GLSL ES 1.00, like everything else.
//!
//! A planet's surface is a pure function of direction, evaluated once on the
//! GPU into two equirectangular maps (2048×1024, full mip chain):
//!
//! * `surf`: rgb = albedo (sRGB), a = elevation;
//! * `aux`:  r = water (specular mask), g = cloud cover, b = emission
//!   (city lights, lava), a = roughness.
//!
//! The body shader then lights it per pixel — bump from elevation, sun glint
//! on water, drifting clouds and their shadows, night-side lights, scattering
//! at the limb, ring shadows — and adds procedural micro-detail when the
//! camera is close enough to outrun the texture.

// DECISION baked-planet-surfaces [deliberate]: A planet's surface is a pure function of direction and seed, baked once on the GPU into two 2048x1024 maps with full mips when you arrive in its system, then lit per pixel.
//   why: rich surfaces at the cost of one bake per system, with nothing stored.
/// Gradient noise, fbm, ridged multifractal, cells, domain rotation.
pub const NOISE: &str = r#"
vec3 hash33(vec3 p) {
    p = fract(p * vec3(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.xxy + p.yxx) * p.zyx);
}
float hash13(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
}
// Quintic-interpolated gradient noise in [-1, 1].
float gnoise(vec3 p) {
    vec3 i = floor(p);
    vec3 f = fract(p);
    vec3 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    vec3 e = vec3(1.0, 0.0, 0.0);
    float a = dot(hash33(i) * 2.0 - 1.0, f);
    float b = dot(hash33(i + e.xyy) * 2.0 - 1.0, f - e.xyy);
    float c = dot(hash33(i + e.yxy) * 2.0 - 1.0, f - e.yxy);
    float d = dot(hash33(i + e.xxy) * 2.0 - 1.0, f - e.xxy);
    float g = dot(hash33(i + e.yyx) * 2.0 - 1.0, f - e.yyx);
    float h = dot(hash33(i + e.xyx) * 2.0 - 1.0, f - e.xyx);
    float k = dot(hash33(i + e.yxx) * 2.0 - 1.0, f - e.yxx);
    float l = dot(hash33(i + e.xxx) * 2.0 - 1.0, f - e.xxx);
    return 1.6 * mix(mix(mix(a, b, u.x), mix(c, d, u.x), u.y), mix(mix(g, h, u.x), mix(k, l, u.x), u.y), u.z);
}
// Each octave is rotated so lattice artefacts never line up.
const mat3 ROT = mat3(0.00, 0.80, 0.60, -0.80, 0.36, -0.48, -0.60, -0.48, 0.64);
float fbm(vec3 p, int oct) {
    float s = 0.0;
    float a = 0.5;
    for (int i = 0; i < 12; i++) {
        if (i >= oct) break;
        s += a * gnoise(p);
        p = ROT * p * 2.02;
        a *= 0.5;
    }
    return s;
}
// Ridged multifractal: sharp crests, each octave weighted by the last.
float ridged(vec3 p, int oct) {
    float s = 0.0;
    float a = 0.5;
    float w = 1.0;
    for (int i = 0; i < 10; i++) {
        if (i >= oct) break;
        float r = 1.0 - abs(gnoise(p));
        r *= r * w;
        w = clamp(r * 2.0, 0.0, 1.0);
        s += a * r;
        p = ROT * p * 2.07;
        a *= 0.5;
    }
    return s;
}
// Distance to the nearest and second-nearest feature point.
vec2 cells(vec3 p) {
    vec3 i = floor(p);
    vec3 f = fract(p);
    float d1 = 8.0;
    float d2 = 8.0;
    for (int x = -1; x <= 1; x++)
    for (int y = -1; y <= 1; y++)
    for (int z = -1; z <= 1; z++) {
        vec3 o = vec3(float(x), float(y), float(z));
        vec3 r = o + hash33(i + o) - f;
        float d = dot(r, r);
        if (d < d1) { d2 = d1; d1 = d; } else if (d < d2) { d2 = d; }
    }
    return sqrt(vec2(d1, d2));
}
// Craters: a bowl, a raised rim, a little ejecta, in a fraction of cells.
float craters(vec3 p, float density) {
    vec3 i = floor(p);
    vec3 f = fract(p);
    float h = 0.0;
    for (int x = -1; x <= 1; x++)
    for (int y = -1; y <= 1; y++)
    for (int z = -1; z <= 1; z++) {
        vec3 o = vec3(float(x), float(y), float(z));
        vec3 s = hash33(i + o + 17.0);
        if (s.z > density) continue;
        float rr = 0.18 + 0.3 * s.y;
        float d = length(o + hash33(i + o) - f) / rr;
        float bowl = d < 1.0 ? (d * d - 1.0) * 0.8 : 0.0;
        float rim = exp(-(d - 1.0) * (d - 1.0) * 28.0) * 0.32;
        float ejecta = d > 1.0 ? exp(-(d - 1.0) * 3.0) * 0.06 : 0.0;
        h += (bowl + rim + ejecta) * (0.4 + s.x);
    }
    return h;
}
// Rotate `v` about unit axis `k` by angle `a` (Rodrigues).
vec3 rot_about(vec3 v, vec3 k, float a) {
    float c = cos(a);
    float s = sin(a);
    return v * c + cross(k, v) * s + k * dot(k, v) * (1.0 - c);
}
"#;

pub const BAKE_HEAD: &str = r#"#version 100
precision highp float;
varying vec2 v_uv;
uniform vec4 kind;
uniform vec4 seed;
uniform vec4 shape;
uniform vec4 pal0;
uniform vec4 pal1;
uniform vec4 pal2;
uniform vec4 pal3;
uniform vec4 pal4;
uniform vec4 pal5;
"#;

// DECISION planet-recipes [deliberate]: Each planet kind has its own recipe: terran and ocean worlds get warped continents, ridged ranges and biomes from temperature and moisture; deserts strata, dunes and canyons; ice worlds crossing fractures; lava worlds glowing crust cracks; barren worlds maria and craters; giants and toxic worlds banded clouds and a great storm.
/// `kind.x`: 0 terran, 1 ocean, 2 desert, 3 ice, 4 lava, 5 gas giant,
/// 6 barren, 7 toxic, 8 ice giant. `kind.y` = 0 bakes `surf`, 1 bakes `aux`.
/// `shape`: x sea level, y polar ice latitude, z cloud cover, w warp.
pub const BAKE_BODY: &str = r#"
const float PI = 3.14159265;

struct World { vec3 col; float h; float water; float cloud; float glow; float rough; };

// Storm cells: twist the domain around a few seeded centres.
vec3 cyclones(vec3 n, float strength, float count) {
    for (int i = 0; i < 6; i++) {
        if (float(i) >= count) break;
        vec3 c = normalize(hash33(seed.xyz + float(i) * 7.31) * 2.0 - 1.0);
        c.y *= 0.7;
        c = normalize(c);
        float d = distance(n, c);
        float r = 0.18 + 0.2 * hash13(seed.xyz + float(i));
        float k = max(1.0 - d / r, 0.0);
        n = rot_about(n, c, strength * k * k * (hash13(seed.zxy + float(i)) > 0.5 ? 1.0 : -1.0));
    }
    return n;
}

float cloud_field(vec3 n, float cover, float bandy) {
    vec3 q = cyclones(n, 5.0, 4.0);
    vec3 p = q * 2.2 + seed.zxy;
    vec3 w = vec3(fbm(p * 1.4, 4), fbm(p * 1.4 + 3.7, 4), fbm(p * 1.4 + 8.1, 4));
    // Stretched east-west: weather runs along latitude.
    vec3 s = vec3(1.0, 2.2, 1.0);
    float c = fbm((p + w * 0.9) * s, 7) * 0.9 + 0.5;
    float lat = abs(n.y);
    // Wet tropics, dry subtropics, stormy mid-latitudes.
    float belts = 0.12 * cos(lat * PI * 3.0) * bandy;
    float fine = fbm(p * 9.0 + w * 2.0, 4) * 0.12;
    return smoothstep(1.0 - cover, 1.0 - cover + 0.28, c + belts + fine) * 0.92;
}

World terran(vec3 n, bool oceanic) {
    World o;
    vec3 p = n + seed.xyz;
    vec3 w = vec3(fbm(p * 1.2, 4), fbm(p * 1.2 + 5.2, 4), fbm(p * 1.2 + 9.7, 4));
    float cont = fbm(p * 1.15 + w * shape.w, 8);
    float sea = shape.x;
    float land = smoothstep(sea - 0.02, sea + 0.25, cont);
    float mtn = ridged(p * 2.6 + w * 0.8, 7);
    float e = cont + mtn * land * 0.42 + fbm(p * 30.0, 4) * 0.025;
    o.h = clamp(0.5 + (e - sea) * 1.4, 0.0, 1.0);
    o.cloud = cloud_field(n, shape.z, 1.0);
    o.glow = 0.0;
    o.rough = 0.9;
    float lat = abs(n.y) + fbm(p * 5.0, 3) * 0.07;
    if (e < sea) {
        float depth = sea - e;
        o.col = mix(pal1.rgb, pal0.rgb, smoothstep(0.0, 0.22, depth));
        o.col = mix(pal1.rgb * vec3(0.7, 1.25, 1.15), o.col, smoothstep(0.0, 0.03, depth));
        o.water = 1.0;
        o.rough = 0.1;
    } else {
        float alt = e - sea;
        float moist = fbm(p * 2.1 + 13.0, 6) * 1.1 + 0.5 - abs(lat - 0.3) * 0.6 + (oceanic ? 0.25 : 0.0);
        float temp = 1.0 - lat * 1.15 - alt * 1.6 + fbm(p * 3.0 + 2.0, 3) * 0.15;
        vec3 desert = pal2.rgb * (0.85 + 0.3 * fbm(p * 14.0, 3));
        vec3 jungle = pal3.rgb;
        vec3 forest = pal4.rgb;
        vec3 steppe = mix(pal2.rgb, pal4.rgb, 0.45) * 1.05;
        vec3 tundra = mix(vec3(0.42, 0.40, 0.33), pal4.rgb, 0.3);
        vec3 c = mix(desert, steppe, smoothstep(0.25, 0.45, moist));
        c = mix(c, mix(forest, jungle, smoothstep(0.55, 0.9, temp)), smoothstep(0.45, 0.65, moist));
        c = mix(tundra, c, smoothstep(0.12, 0.32, temp));
        // Bare rock on steep, high ground; snow above the line.
        float rock = smoothstep(0.18, 0.34, alt + mtn * 0.12);
        c = mix(c, pal5.rgb * (0.8 + 0.4 * fbm(p * 22.0, 3)), rock);
        float snow = max(smoothstep(0.08, -0.06, temp), smoothstep(0.34, 0.46, alt + mtn * 0.12));
        c = mix(c, vec3(0.92, 0.94, 0.97), snow);
        // Beaches.
        c = mix(vec3(0.78, 0.71, 0.52), c, smoothstep(0.0, 0.012, alt));
        o.col = c;
        o.water = 0.0;
        // DECISION city-lights [inferred]: City lights cluster on temperate coasts and plains, in metro regions, towns within them and a speckle of streets, showing on the night side.
        // City lights cluster on temperate coasts and plains.
        float coast = 1.0 - smoothstep(0.0, 0.12, alt);
        float people = smoothstep(0.15, 0.6, temp) * smoothstep(0.3, 0.6, moist + coast * 0.3) * (1.0 - rock);
        // Metro regions, then towns within them, then a speckle of streets.
        float metro = smoothstep(0.55, 0.85, fbm(p * 14.0, 3) + 0.5);
        float towns = smoothstep(0.5, 0.8, fbm(p * 60.0, 3) + 0.5);
        float streets = smoothstep(0.45, 0.75, gnoise(p * 400.0) * 0.5 + 0.5);
        o.glow = people * metro * towns * (0.35 + 0.65 * streets) * (0.5 + coast);
    }
    float cap = shape.y + fbm(p * 4.0 + 11.0, 4) * 0.12;
    float ice = smoothstep(cap, cap + 0.03, abs(n.y));
    o.col = mix(o.col, vec3(0.93, 0.96, 1.0) * (0.92 + 0.08 * fbm(p * 20.0, 3)), ice);
    o.water *= 1.0 - ice;
    o.rough = mix(o.rough, 0.45, ice);
    o.h = max(o.h, mix(o.h, 0.55, ice));
    o.glow *= 1.0 - ice;
    return o;
}

World desert(vec3 n) {
    World o;
    vec3 p = n + seed.xyz;
    vec3 w = vec3(fbm(p * 1.5, 4), fbm(p * 1.5 + 4.1, 4), fbm(p * 1.5 + 7.3, 4));
    float cont = fbm(p * 1.3 + w * shape.w, 7);
    // Canyons: the trough of a ridged field, cut into the plateaus.
    float canyon = pow(ridged(p * 3.2 + w, 6), 3.0);
    float dunes = sin(dot(n, normalize(vec3(1.0, 0.25, 0.4))) * 260.0 + fbm(p * 6.0, 4) * 18.0) * 0.5 + 0.5;
    float erg = smoothstep(0.0, 0.25, fbm(p * 2.4 + 21.0, 4));
    float e = cont - canyon * 0.35 + dunes * erg * 0.03 + fbm(p * 28.0, 4) * 0.03;
    o.h = clamp(0.5 + e * 1.3, 0.0, 1.0);
    float strata = sin(e * 60.0 + fbm(p * 8.0, 3) * 4.0) * 0.5 + 0.5;
    vec3 c = mix(pal0.rgb, pal1.rgb, smoothstep(-0.25, 0.3, cont));
    c = mix(c, pal2.rgb, strata * 0.35 * smoothstep(0.1, 0.4, canyon));
    c = mix(c, pal3.rgb, canyon * 0.8);
    c = mix(c, pal4.rgb * (0.9 + 0.2 * dunes), erg * 0.6);
    // Salt flats in the old sea beds.
    c = mix(c, pal5.rgb, smoothstep(-0.18, -0.3, cont) * 0.8);
    o.col = c * (0.9 + 0.2 * fbm(p * 40.0, 3));
    float cap = shape.y + fbm(p * 4.0, 3) * 0.08;
    float ice = smoothstep(cap, cap + 0.02, abs(n.y));
    o.col = mix(o.col, vec3(0.9, 0.9, 0.92), ice);
    o.water = 0.0;
    o.cloud = cloud_field(n, shape.z, 0.3) * 0.6;
    o.glow = 0.0;
    o.rough = 0.95;
    return o;
}

World ice(vec3 n) {
    World o;
    vec3 p = n + seed.xyz;
    vec3 w = vec3(fbm(p * 1.8, 4), fbm(p * 1.8 + 6.1, 4), fbm(p * 1.8 + 2.3, 4));
    float base = fbm(p * 1.6 + w * shape.w, 7);
    // Lineae: long crossing fractures, tinted by upwelled salts.
    float l1 = 1.0 - smoothstep(0.0, 0.035, abs(gnoise(p * 3.0 + w * 1.5)));
    float l2 = 1.0 - smoothstep(0.0, 0.02, abs(gnoise(p * 7.0 + w * 2.5 + 4.0)));
    float lines = max(l1, l2 * 0.7);
    float cr = craters(p * 9.0, 0.12) * 0.5;
    float e = base * 0.6 + cr * 0.25 - lines * 0.08 + fbm(p * 30.0, 4) * 0.02;
    o.h = clamp(0.5 + e, 0.0, 1.0);
    vec3 c = mix(pal0.rgb, pal1.rgb, smoothstep(-0.3, 0.3, base));
    c = mix(c, pal2.rgb, lines * 0.85);
    c = mix(c, pal3.rgb, smoothstep(0.2, 0.0, base + 0.25) * 0.5);
    o.col = c * (0.92 + 0.12 * fbm(p * 50.0, 3));
    o.water = 0.35;
    o.cloud = cloud_field(n, shape.z, 0.2) * 0.5;
    o.glow = 0.0;
    o.rough = 0.35 + 0.4 * lines;
    return o;
}

World lava(vec3 n) {
    World o;
    vec3 p = n + seed.xyz;
    vec3 w = vec3(fbm(p * 1.7, 4), fbm(p * 1.7 + 3.3, 4), fbm(p * 1.7 + 8.8, 4));
    float cont = fbm(p * 1.4 + w * shape.w, 7);
    // Crust plates: cell borders crack open and glow.
    vec2 c1 = cells(p * 5.0 + w * 0.6);
    float crack = (1.0 - smoothstep(0.0, 0.045, c1.y - c1.x)) * smoothstep(-0.1, 0.2, fbm(p * 4.0 + 7.0, 3));
    vec2 c2 = cells(p * 17.0 + w);
    float fine = (1.0 - smoothstep(0.0, 0.035, c2.y - c2.x)) * smoothstep(0.0, 0.3, fbm(p * 6.0 + 3.0, 3));
    float sea = smoothstep(shape.x + 0.04, shape.x - 0.06, cont);
    float e = cont + ridged(p * 3.0, 5) * 0.2 - crack * 0.05;
    o.h = clamp(0.5 + e * 1.2, 0.0, 1.0);
    vec3 rock = mix(pal0.rgb, pal1.rgb, fbm(p * 12.0, 4) * 0.8 + 0.5);
    float heat = clamp(sea + crack * 0.8 + fine * 0.4 * (1.0 - sea), 0.0, 1.0);
    vec3 molten = mix(pal2.rgb, pal3.rgb, smoothstep(0.5, 1.0, heat + fbm(p * 9.0, 3) * 0.3));
    o.col = mix(rock, molten, smoothstep(0.25, 0.7, heat));
    o.glow = smoothstep(0.25, 1.0, heat) * (0.6 + 0.4 * fbm(p * 20.0, 3));
    o.water = sea * 0.3;
    o.cloud = smoothstep(0.35, 0.8, fbm(p * 3.0 + w * 2.0, 6) + 0.3) * shape.z;
    o.rough = 0.85;
    return o;
}

World barren(vec3 n) {
    World o;
    vec3 p = n + seed.xyz;
    float base = fbm(p * 1.3, 6);
    // Maria: old lava plains, darker and smoother.
    float mare = smoothstep(0.0, -0.18, base + fbm(p * 3.0, 4) * 0.12);
    float cr = craters(p * 4.0, 0.5) * 0.9 + craters(p * 11.0, 0.45) * 0.45 + craters(p * 31.0, 0.4) * 0.18 + craters(p * 83.0, 0.35) * 0.07;
    cr *= 1.0 - mare * 0.6;
    float e = base * 0.4 + cr * 0.22 + fbm(p * 40.0, 3) * 0.015;
    o.h = clamp(0.5 + e, 0.0, 1.0);
    vec3 c = mix(pal0.rgb, pal1.rgb, smoothstep(-0.4, 0.4, base + fbm(p * 7.0, 4) * 0.3));
    c = mix(c, pal2.rgb, mare);
    // Fresh craters have bright rims and rays.
    c *= 0.85 + 0.5 * clamp(cr, -0.2, 0.6);
    o.col = c * (0.9 + 0.15 * fbm(p * 60.0, 3));
    o.water = 0.0;
    o.cloud = 0.0;
    o.glow = 0.0;
    o.rough = 0.98;
    return o;
}

// Gas and ice giants, and the toxic cloud deck of a runaway greenhouse.
World giant(vec3 n, float contrast, float storms) {
    World o;
    vec3 q = cyclones(n, 3.0, storms);
    vec3 p = q + seed.xyz;
    float turb = fbm(p * vec3(2.0, 7.0, 2.0) + fbm(p * 3.0, 4) * 1.5, 7);
    float lat = q.y + turb * 0.07 * shape.w + fbm(p * 18.0, 4) * 0.012;
    float zone = sin(lat * (6.0 + 5.0 * seed.w) + sin(lat * 2.7) * 1.5) * 0.5 + 0.5;
    float belt = sin(lat * 19.0 + 1.3 + seed.w * 4.0) * 0.5 + 0.5;
    float fil = fbm(p * vec3(4.0, 30.0, 4.0) + turb, 6) * 0.5 + 0.5;
    vec3 c = mix(pal0.rgb, pal1.rgb, smoothstep(0.2, 0.8, zone));
    c = mix(c, pal2.rgb, smoothstep(0.55, 0.95, belt) * 0.7 * contrast);
    c = mix(c, pal3.rgb, smoothstep(0.75, 1.0, zone) * 0.6);
    c *= mix(1.0, 0.8 + 0.4 * fil, contrast);
    // The great storm: an oval vortex with a pale collar.
    vec3 sc = normalize(vec3(cos(seed.w * 6.0), -0.35 + 0.2 * seed.w, sin(seed.w * 6.0)));
    vec3 d = n - sc;
    float ov = length(vec2(length(d.xz) / 0.17, d.y / 0.09));
    float swirl = fbm(rot_about(n, sc, (1.0 - min(ov, 1.0)) * 8.0) * 12.0, 4);
    c = mix(c, pal4.rgb, smoothstep(1.4, 1.0, ov) * 0.6);
    c = mix(c, pal5.rgb * (0.9 + 0.3 * swirl), smoothstep(1.0, 0.6, ov) * contrast);
    o.col = c;
    o.h = 0.5 + turb * 0.1;
    o.water = 0.0;
    o.cloud = 0.0;
    o.glow = 0.0;
    o.rough = 0.8;
    return o;
}

void main() {
    float phi = (v_uv.x - 0.5) * 2.0 * PI;
    float th = v_uv.y * PI;
    vec3 n = vec3(cos(phi) * sin(th), cos(th), sin(phi) * sin(th));
    int k = int(kind.x + 0.5);
    World o;
    if (k == 0) o = terran(n, false);
    else if (k == 1) o = terran(n, true);
    else if (k == 2) o = desert(n);
    else if (k == 3) o = ice(n);
    else if (k == 4) o = lava(n);
    else if (k == 5) o = giant(n, 1.0, 4.0);
    else if (k == 7) o = giant(n, 0.35, 2.0);
    else if (k == 8) o = giant(n, 0.45, 1.0);
    else o = barren(n);
    if (kind.y < 0.5) {
        gl_FragColor = vec4(clamp(o.col, 0.0, 1.0), o.h);
    } else {
        gl_FragColor = vec4(o.water, o.cloud, o.glow, o.rough);
    }
}
"#;

pub const BODY_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec2 in_uv;
uniform mat4 view_proj;
uniform mat4 model;
varying highp vec3 v_obj;
varying highp vec3 v_pos;
varying highp vec2 v_uv;
void main() {
    vec4 wp = model * vec4(in_pos, 1.0);
    v_obj = in_pos;
    v_pos = wp.xyz;
    v_uv = in_uv;
    gl_Position = view_proj * wp;
}
"#;

pub const BODY_HEAD: &str = r#"#version 100
precision highp float;
varying highp vec3 v_obj;
varying highp vec3 v_pos;
varying highp vec2 v_uv;
uniform sampler2D surf_tex;
uniform sampler2D aux_tex;
uniform sampler2D ring_tex;
uniform sampler2D env_lo;
uniform mat4 model;
uniform vec4 light_pos;
uniform vec4 light_color;
uniform vec4 params;
uniform vec4 atmo;
uniform vec4 glowc;
uniform vec4 ring;
uniform vec4 ring_n;
uniform vec4 extra;
"#;

/// `params`: x time, y cloud shadow darkness, z radians per screen pixel, w relief.
/// `ring`: x inner, y outer (radii), z has rings, w cloud drift.
/// `ring_n`: xyz ring plane normal, w air haze over the disc.
/// `extra`: x radius, y 1 = star, z star brightness, w gas-band drift.
pub const BODY_BODY: &str = r#"
const float PI = 3.14159265;

vec2 equi(vec3 d) {
    return vec2(atan(d.z, d.x) * (0.5 / PI) + 0.5, acos(clamp(d.y, -1.0, 1.0)) / PI);
}

vec3 obj_dir(vec3 v) {
    mat3 m = mat3(model[0].xyz, model[1].xyz, model[2].xyz);
    return normalize(vec3(dot(m[0], v), dot(m[1], v), dot(m[2], v)));
}

float ring_shadow(vec3 P, vec3 L, vec3 C, float R) {
    if (ring.z < 0.5) return 1.0;
    vec3 N = ring_n.xyz;
    float dn = dot(L, N);
    if (abs(dn) < 1e-4) return 1.0;
    float t = -dot(P - C, N) / dn;
    if (t <= 0.0) return 1.0;
    float r = length(P + L * t - C) / R;
    float u = (r - ring.x) / (ring.y - ring.x);
    if (u < 0.0 || u > 1.0) return 1.0;
    return 1.0 - texture2D(ring_tex, vec2(u, 0.5)).a * 0.85;
}

void star_main() {
    vec3 n = normalize(v_obj);
    float t = params.x;
    vec3 Ng = normalize(mat3(model[0].xyz, model[1].xyz, model[2].xyz) * n);
    vec3 V = normalize(-v_pos);
    float mu = max(dot(Ng, V), 0.0);
    // DECISION living-star [inferred]: The star's surface boils slowly with granulation and supergranules, sunspots, bright faculae near the limb, and limb darkening.
    // Granulation: convection cells that boil slowly, supergranules over them.
    vec2 c = cells(n * 70.0 + vec3(0.0, t * 0.02, t * 0.015));
    float gran = smoothstep(0.0, 0.5, c.y - c.x);
    float sup = fbm(n * 9.0 + vec3(t * 0.004), 4) * 0.5 + 0.5;
    float spots = smoothstep(0.62, 0.7, fbm(n * 4.0 + 31.0, 4) + 0.5);
    float limb = 0.35 + 0.65 * pow(mu, 0.45);
    vec3 col = pow(light_color.rgb, vec3(1.6));
    vec3 hot = mix(col, vec3(1.0), 0.35);
    vec3 c2 = mix(col * 0.55, hot, gran * 0.75 + 0.25) * (0.8 + 0.4 * sup);
    c2 *= 1.0 - spots * 0.75;
    // Faculae: bright filigree near the limb.
    c2 += hot * smoothstep(0.55, 0.8, fbm(n * 30.0, 3) + 0.5) * (1.0 - mu) * 0.6;
    gl_FragColor = vec4(c2 * limb * extra.z, 1.0);
}

void main() {
    if (extra.y > 0.5) { star_main(); return; }
    float t = params.x;
    float R = extra.x;
    vec3 C = model[3].xyz;
    vec3 n = normalize(v_obj);
    mat3 m = mat3(model[0].xyz, model[1].xyz, model[2].xyz);
    vec3 Ng = normalize(m * n);
    vec3 V = normalize(-v_pos);
    vec3 L = normalize(light_pos.xyz - v_pos);
    float dist = length(v_pos);
    // DECISION planet-micro-relief [deliberate]: Up close, where the camera outruns the baked map, procedural micro-relief fades in.
    //   why: planets stay detailed at any distance.
    // Footprint of one screen pixel in surface radians.
    float pix = params.z * dist / R / max(dot(Ng, V), 0.15);
    float texel = 2.0 * PI / 2048.0;
    vec2 uv = v_uv;
    if (extra.w != 0.0) {
        // Zonal winds: bands drift at their own speed.
        float lat = uv.y * PI;
        uv.x += t * extra.w * (sin(lat * 7.0) * 0.6 + cos(lat * 3.0) * 0.4);
    }
    // Towards the poles the map's columns crowd together; undo the mip
    // inflation that causes (the GPU sizes its footprint by the u axis).
    float bias = log2(max(sin(v_uv.y * PI), 0.03));
    vec4 S = texture2D(surf_tex, uv, bias);
    vec4 A = texture2D(aux_tex, uv, bias);

    // Tangent frame of the equirect map.
    float phi = (v_uv.x - 0.5) * 2.0 * PI;
    float th = v_uv.y * PI;
    float st = max(sin(th), 0.04);
    vec3 east = vec3(-sin(phi), 0.0, cos(phi));
    vec3 south = vec3(cos(phi) * cos(th), -sin(th), sin(phi) * cos(th));
    float off = max(1.0, pix / texel);
    vec2 du = vec2(off / 2048.0, 0.0);
    vec2 dv = vec2(0.0, off / 1024.0);
    float hu = texture2D(surf_tex, uv + du, bias).a - S.a;
    float hv = texture2D(surf_tex, uv + dv, bias).a - S.a;
    vec3 grad = east * hu / (off * texel * st) + south * hv / (off * PI / 1024.0);

    // Close up, procedural detail takes over from the texture.
    vec3 albedo = pow(S.rgb, vec3(2.2)) * 0.8;
    float rough = A.a;
    float water = A.r;
    if (pix < texel * 1.5 && extra.w == 0.0) {
        float f0 = 700.0;
        for (int i = 0; i < 4; i++) {
            float f = f0 * pow(2.6, float(i));
            float fade = clamp(1.6 - pix * f * 3.0, 0.0, 1.0) * (1.0 - water * 0.8);
            if (fade <= 0.0) break;
            vec3 q = n * f + float(i) * 13.7;
            float e = 0.35 / f;
            float h0 = gnoise(q);
            float hx = gnoise(q + vec3(0.35, 0.0, 0.0));
            float hy = gnoise(q + vec3(0.0, 0.35, 0.0));
            float hz = gnoise(q + vec3(0.0, 0.0, 0.35));
            vec3 g = (vec3(hx, hy, hz) - h0) / e;
            grad += (g - n * dot(g, n)) * fade * 0.0009 * (1.0 + float(i) * 0.4);
            albedo *= 1.0 + h0 * 0.12 * fade;
        }
    }
    vec3 N = normalize(Ng - (m * (grad * params.w)) / R);

    float NdL = dot(N, L);
    float gl = dot(Ng, L);
    // The terminator is softened a touch by the air.
    float term = smoothstep(-0.06, 0.12, gl);
    float sh = ring_shadow(v_pos, L, C, R);

    // Clouds drift over the ground and shadow it.
    vec3 Lo = obj_dir(L);
    vec2 cuv = vec2(v_uv.x + t * ring.w, v_uv.y);
    vec2 sun_t = vec2(dot(Lo, east) / st / (2.0 * PI), dot(Lo, south) / PI) * 0.006;
    float cloud = texture2D(aux_tex, cuv, bias).g;
    float cshadow = texture2D(aux_tex, cuv - sun_t, bias).g;

    vec3 H = normalize(L + V);
    float NdH = max(dot(N, H), 0.0);
    float NdV = max(dot(N, V), 0.001);
    float r = mix(rough, 0.09, water);
    float a2 = r * r * r * r;
    float dd = NdH * NdH * (a2 - 1.0) + 1.0;
    float D = a2 / (PI * dd * dd);
    float F = 0.02 + 0.98 * pow(1.0 - max(dot(H, V), 0.0), 5.0);
    float spec = D * F * 0.25 * mix(0.15, 1.0, water) / max(NdV, 0.2);
    vec3 sun = light_color.rgb * sh * term;
    vec3 ground = (albedo / PI * max(NdL, 0.0) + spec * max(NdL, 0.0)) * sun * (1.0 - cshadow * params.y);
    vec3 amb = texture2D(env_lo, equi(N)).rgb * albedo * 0.18;
    vec3 col = ground + amb;

    // Cloud deck: bright, soft-lit, translucent at the edges.
    vec3 cl = vec3(0.82, 0.84, 0.88) * (light_color.rgb * (max(gl, 0.0) * 0.85 + 0.15 * term) * sh / PI) + amb * 1.2;
    col = mix(col, cl, cloud);

    // Night side: city lights and anything molten.
    float night = 1.0 - smoothstep(-0.15, 0.05, gl);
    float lights = A.b * mix(night, 1.0, glowc.a);
    vec3 glow_col = mix(glowc.rgb, albedo * 2.5 + vec3(0.3, 0.05, 0.0), glowc.a);
    col += glow_col * lights * (1.0 - cloud * 0.7) * extra.z;

    // Air: in-scattered light thickens towards the limb on the day side.
    if (atmo.w > 0.0) {
        float mu = max(dot(Ng, V), 0.0);
        float limb = pow(1.0 - mu, 3.0);
        float day = smoothstep(-0.25, 0.4, gl);
        vec3 sky = atmo.rgb * atmo.rgb;
        col = col * (1.0 - limb * 0.5 * atmo.w * day) + sky * light_color.rgb * atmo.w * (0.004 + ring_n.w * limb) * day * sh;
    }
    gl_FragColor = vec4(col, 1.0);
}
"#;

/// A thin shell around the planet: glow where the view ray grazes the air.
pub const ATMO_HEAD: &str = r#"#version 100
precision highp float;
varying highp vec3 v_obj;
varying highp vec3 v_pos;
varying highp vec2 v_uv;
uniform mat4 model;
uniform vec4 light_pos;
uniform vec4 light_color;
uniform vec4 atmo;
uniform vec4 extra;
"#;

/// `extra`: x planet radius, y shell radius (in planet radii), z glow
/// brightness, w density scale height (fraction of the shell's thickness).
pub const ATMO_BODY: &str = r#"
void main() {
    vec3 C = model[3].xyz;
    float R = extra.x;
    float top = extra.y;
    vec3 d = normalize(v_pos);
    float tca = dot(C, d);
    vec3 closest = d * tca - C;
    float b = length(closest) / R;
    if (b > top || tca < 0.0) discard;
    float H = top - 1.0;
    // Path length through the shell, weighted by an exponential falloff.
    float chord = sqrt(max(top * top - b * b, 0.0));
    float dens = exp(-max(b - 1.0, 0.0) / (H * extra.w));
    float depth = chord * dens;
    vec3 L = normalize(light_pos.xyz - C);
    float day = smoothstep(-0.35, 0.3, dot(normalize(closest), L));
    float phase = 1.0 + 2.5 * pow(max(dot(d, L), 0.0), 6.0);
    vec3 sky = atmo.rgb * atmo.rgb;
    vec3 col = sky * light_color.rgb * depth * day * phase * atmo.w * extra.z;
    gl_FragColor = vec4(col, 1.0);
}
"#;

pub const RING_HEAD: &str = r#"#version 100
precision highp float;
varying highp vec3 v_obj;
varying highp vec3 v_pos;
varying highp vec2 v_uv;
uniform sampler2D ring_tex;
uniform mat4 model;
uniform vec4 light_pos;
uniform vec4 light_color;
uniform vec4 ring;
uniform vec4 extra;
"#;

/// Rings: many small ice and rock lanes. Lit from either face (the far face
/// glows with forward-scattered light), shadowed by the planet.
/// `ring`: x inner, y outer (annulus frame), z brightness. `extra`: x planet radius.
pub const RING_BODY: &str = r#"
void main() {
    float r = length(v_obj.xz);
    float u = (r - ring.x) / (ring.y - ring.x);
    if (u < 0.0 || u > 1.0) discard;
    vec4 T = texture2D(ring_tex, vec2(u, 0.5));
    float a = T.a;
    if (a < 0.003) discard;
    vec3 C = model[3].xyz;
    float R = extra.x;
    vec3 N = normalize(mat3(model[0].xyz, model[1].xyz, model[2].xyz) * vec3(0.0, 1.0, 0.0));
    vec3 L = normalize(light_pos.xyz - v_pos);
    vec3 V = normalize(-v_pos);
    // Planet shadow: does the ray to the sun hit the globe?
    vec3 oc = v_pos - C;
    float bq = dot(oc, L);
    float cq = dot(oc, oc) - R * R;
    float disc = bq * bq - cq;
    float lit = (disc > 0.0 && -bq - sqrt(disc) > 0.0) ? 0.04 : 1.0;
    float ndl = dot(N, L);
    float ndv = dot(N, V);
    bool front = ndl * ndv > 0.0;
    vec3 alb = pow(T.rgb, vec3(2.2));
    float through = pow(max(dot(-V, L), 0.0), 4.0);
    float k = front ? (0.25 + 0.75 * abs(ndl)) : (a * (1.0 - a) * 1.6 + through * 0.8) * 0.6;
    vec3 col = alb * light_color.rgb * k * lit * ring.z + alb * 0.002;
    gl_FragColor = vec4(col * a, a);
}
"#;
