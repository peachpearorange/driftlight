//! GLSL ES 1.00 shaders (WebGL-compatible).
//!
//! The scene renders in linear HDR into a half-float target. Everything after
//! that — bloom, exposure, tonemapping, grading — happens in `COMPOSITE_FS`.

// DECISION glsl-es-1 [deliberate]: Every shader is GLSL ES 1.00 and depth is packed into RGBA8 for shadows, so the game runs on any WebGL2 target.
//   why: browser first; no feature that some WebGL2 drivers lack.
/// Shared noise used by the sky bake and the window pattern.
const NOISE: &str = r#"
float hash13(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
}
vec3 hash33(vec3 p) {
    p = fract(p * vec3(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.xxy + p.yxx) * p.zyx);
}
float noise3(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(mix(hash13(i), hash13(i + vec3(1,0,0)), f.x), mix(hash13(i + vec3(0,1,0)), hash13(i + vec3(1,1,0)), f.x), f.y),
               mix(mix(hash13(i + vec3(0,0,1)), hash13(i + vec3(1,0,1)), f.x), mix(hash13(i + vec3(0,1,1)), hash13(i + vec3(1,1,1)), f.x), f.y), f.z);
}
"#;

fn with_noise(head: &str, body: &str) -> String {
    format!("{head}{NOISE}{body}")
}

pub const MESH_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec3 in_normal;
attribute vec2 in_uv;
attribute vec4 in_tint;
attribute vec4 in_tint2;
attribute vec4 in_misc;
attribute vec4 in_frame;
attribute vec4 in_layer;
attribute vec4 in_mask;
attribute vec4 in_band;
attribute vec4 in_edge;
attribute vec4 in_cells;
attribute vec4 in_tan;
uniform mat4 view_proj;
uniform mat4 bones[16];
uniform mat4 shadow_mat;
uniform vec4 params;
uniform vec4 params2;
varying highp vec3 v_pos;
varying vec3 v_normal;
varying vec4 v_t;
varying highp vec4 v_uv;
varying vec4 v_tint;
varying vec4 v_tint2;
varying vec4 v_misc;
varying vec4 v_shadow;
varying vec4 v_layer;
varying highp vec4 v_mask;
varying vec4 v_band;
varying vec4 v_atmo;
varying highp vec4 v_edge;
varying vec4 v_cells;
void main() {
    mat4 b = bones[int(in_misc.w + 0.5)];
    vec4 wp = b * vec4(in_pos, 1.0);
    mat3 m = mat3(b[0].xyz, b[1].xyz, b[2].xyz);
    float sc = max(length(b[0].xyz), 1e-6);
    // Texture tangent; the bitangent is N x T with the stored sign.
    v_t = vec4(m * in_tan.xyz / sc, in_tan.w);
    v_pos = wp.xyz;
    v_normal = m * in_normal / sc;
    // Mip level from the texel footprint on screen, widened at grazing angles.
    float dist = length(wp.xyz);
    float ndv = abs(dot(normalize(v_normal), wp.xyz / max(dist, 1e-4)));
    float pix = dist * params.w / sqrt(max(ndv, 0.08));
    v_uv = vec4(in_uv, log2(max(in_frame.y / sc * pix, 1e-4)), in_frame.x);
    v_edge = in_edge;
    v_cells = in_cells;
    v_tint = in_tint;
    v_tint2 = in_tint2;
    v_misc = vec4(in_misc.xyz, in_mask.w);
    // Normal offset keeps lit faces out of their own shadow.
    vec3 nn = normalize(v_normal);
    v_shadow = shadow_mat * vec4(wp.xyz + nn * params2.w, 1.0);
    v_layer = in_layer;
    // w: one screen pixel in the mask's (model) units.
    v_mask = vec4(in_mask.xyz, pix / sc);
    v_band = in_band;
    if (in_layer.w > 4.5) {
        // The mask is in noise units: so is the pixel.
        v_mask.w *= in_band.z;
        // Procedural rock: hand the shader the model's axes in the world,
        // so its noise gradient (in model space) can bump the surface.
        v_t = vec4(m[0].xyz / sc, 1.0);
        v_edge = vec4(m[1].xyz / sc, 0.0);
    }
    float pk = in_frame.w;
    float r = floor(pk / 65536.0);
    float g = floor((pk - r * 65536.0) / 256.0);
    v_atmo = vec4(vec3(r, g, pk - r * 65536.0 - g * 256.0) / 255.0, in_frame.z);
    if (in_frame.z <= 0.0 && in_cells.x > 0.5) {
        // Holistic hull shading: pass model-space normal via unused atmosphere slot (w stays 0).
        v_atmo = vec4(in_normal, 0.0);
    }
    gl_Position = view_proj * wp;
}
"#;

const MESH_FS_HEAD: &str = r#"#version 100
precision highp float;
varying highp vec3 v_pos;
varying vec3 v_normal;
varying vec4 v_t;
varying highp vec4 v_uv;
varying vec4 v_tint;
varying vec4 v_tint2;
varying vec4 v_misc;
varying vec4 v_shadow;
varying vec4 v_layer;
varying highp vec4 v_mask;
varying vec4 v_band;
varying vec4 v_atmo;
varying highp vec4 v_edge;
varying vec4 v_cells;
uniform sampler2D albedo_tex;
uniform sampler2D surface_tex;
uniform sampler2D sky_tex;
uniform sampler2D env_mid;
uniform sampler2D env_lo;
uniform sampler2D shadow_tex;
uniform vec4 light_pos;
uniform vec4 light_color;
uniform vec4 params;
uniform vec4 params2;
uniform vec4 params3;
"#;

const MESH_FS_BODY: &str = r#"
const float PI = 3.14159265;

vec2 equi(vec3 d) {
    return vec2(atan(d.z, d.x) * (0.5 / PI) + 0.5, acos(clamp(d.y, -1.0, 1.0)) / PI);
}

// Bilinear lookup in mip level L of the block at `origin` (see gfx::atlas).
vec2 level_px(vec2 origin, highp vec2 uv, float L) {
    float p = exp2(L);
    float size = 128.0 / p;
    vec2 c = mod(uv / p, size);
    return origin + vec2(256.0 - 256.0 / p + 2.0 * L + 1.0, 1.0) + c;
}

struct Mat { vec4 a; vec4 s; vec4 s0; };

// DECISION anti-tiling [inferred]: Each 128-texel tile of a material is mirrored at random, so rows of panels don't line up into stripes across a hull.
// Texture coordinates after anti-tiling: every 128-texel tile is mirrored
// at random, so rows of panels don't line up into stripes across a hull.
highp vec2 g_uv;
vec2 g_flip;

Mat sample_mat(vec2 origin, float L0, float L1, float f) {
    vec2 p0 = level_px(origin, g_uv, L0) / params.xy;
    vec2 p1 = level_px(origin, g_uv, L1) / params.xy;
    Mat m;
    m.a = mix(texture2D(albedo_tex, p0), texture2D(albedo_tex, p1), f);
    m.s0 = texture2D(surface_tex, p0);
    m.s = mix(m.s0, texture2D(surface_tex, p1), f);
    return m;
}

float shadow_at(float NdL) {
    if (params2.y < 0.5) return 1.0;
    vec3 s = v_shadow.xyz / v_shadow.w * 0.5 + 0.5;
    if (s.x < 0.0 || s.x > 1.0 || s.y < 0.0 || s.y > 1.0 || s.z > 1.0) return 1.0;
    float texel = params2.z;
    float bias = 0.0002 + 0.0006 * (1.0 - NdL);
    float lit = 0.0;
    for (int i = -1; i <= 1; i++) {
        for (int j = -1; j <= 1; j++) {
            float d = dot(texture2D(shadow_tex, s.xy + vec2(float(i), float(j)) * texel), vec4(1.0, 1.0 / 255.0, 1.0 / 65025.0, 1.0 / 16581375.0));
            lit += step(s.z - bias, d);
        }
    }
    return lit / 9.0;
}

// Environment light baked from this system's sky, blurred by roughness.
vec3 env(vec3 d, float rough) {
    vec2 uv = equi(d);
    vec3 hi = texture2D(sky_tex, uv).rgb;
    vec3 mid = texture2D(env_mid, uv).rgb;
    vec3 lo = texture2D(env_lo, uv).rgb;
    float m = clamp(rough * 2.2, 0.0, 2.0);
    return m < 1.0 ? mix(hi, mid, m) : mix(mid, lo, m - 1.0);
}

// Analytic split-sum environment BRDF (Karis, mobile approximation).
vec3 env_brdf(vec3 F0, float rough, float NdV) {
    vec4 c0 = vec4(-1.0, -0.0275, -0.572, 0.022);
    vec4 c1 = vec4(1.0, 0.0425, 1.04, -0.04);
    vec4 r = rough * c0 + c1;
    float a004 = min(r.x * r.x, exp2(-9.28 * NdV)) * r.x + r.y;
    vec2 AB = vec2(-1.04, 1.04) * a004 + r.zw;
    return F0 * AB.x + AB.y;
}

// DECISION fading-seams [deliberate]: Seams and hairlines are antialiased over one pixel and fade out as they get thinner than half a pixel, so distant plating settles to the plate's tone.
//   why: sub-pixel seams sparkle; fading them reads as distance.
// A line of half-width `w` at distance `d`, antialiased over one pixel
// `px` and faded out as it gets thinner than half a pixel, so distant
// seams settle to the plate's tone instead of sparkling.
float line(float d, float w, float px) {
    return (1.0 - smoothstep(w, w + px, d)) * clamp(w / px * 2.0, 0.0, 1.0);
}

void main() {
    highp vec2 uv = v_uv.xy;
    float v_lod = v_uv.z;
    bool fitted = v_cells.x > 0.5;
    highp vec2 tile = floor(uv / 128.0);
    vec3 th = hash33(vec3(tile, v_misc.x * 0.013 + 3.0));
    // Fitted faces keep a consistent flow so grime streaks run cleanly along the hull.
    g_flip = fitted ? vec2(1.0) : (step(0.5, th.xy) * 2.0 - 1.0);
    highp vec2 local = uv - tile * 128.0;
    g_uv = tile * 128.0 + mix(128.0 - local, local, step(0.0, g_flip));
    float lod = clamp(v_lod, 0.0, 5.0);
    float L0 = floor(lod);
    float L1 = min(L0 + 1.0, 5.0);
    float f = lod - L0;
    Mat base = sample_mat(v_misc.xy, L0, L1, f);
    vec4 A = base.a;
    vec4 S = base.s;
    float emis = v_misc.z;
    bool livery = v_tint2.a > 0.5;

    // Bump from the relief channel: central differences at level L0, in a
    // tangent frame squared up to the surface.
    vec3 Ng0 = normalize(v_normal);
    vec3 T = normalize(v_t.xyz - Ng0 * dot(v_t.xyz, Ng0));
    vec3 B = cross(Ng0, T) * v_t.w;
    float step0 = exp2(L0);
    float hx1 = texture2D(surface_tex, level_px(v_misc.xy, g_uv + vec2(step0, 0.0), L0) / params.xy).a;
    float hx0 = texture2D(surface_tex, level_px(v_misc.xy, g_uv - vec2(step0, 0.0), L0) / params.xy).a;
    float hy1 = texture2D(surface_tex, level_px(v_misc.xy, g_uv + vec2(0.0, step0), L0) / params.xy).a;
    float hy0 = texture2D(surface_tex, level_px(v_misc.xy, g_uv - vec2(0.0, step0), L0) / params.xy).a;
    float bs = 0.8 / (1.0 + L0 + f);
    vec3 bump = (T * g_flip.x * (hx1 - hx0) + B * g_flip.y * (hy1 - hy0)) * bs;
    // Each tile also takes its own small shift of tone and finish, except
    // on holistic plated hulls, which carry seamless 3D variation instead.
    float tone = 0.95 + 0.1 * th.z;
    if (!fitted) {
        if (livery) { A.r *= tone; } else { A.rgb *= tone; }
        S.r = clamp(S.r + (th.z - 0.5) * 0.1, 0.04, 1.0);
    }
    vec3 tint = v_tint.rgb;
    float wet = v_tint.a;
    float px = v_mask.w;
    // Holistic whole-ship 3D texturing: true 3D structural bulkheads, stringers,
    // livery patterns, and prow-to-stern weathering in unified ship space (zero
    // per-component restarts or triplanar axis seams).
    float pshade = 1.0;
    float ptrim = 0.0;
    float pbare = 0.0;
    float hw_gp = 0.0;
    float hw_fr = 0.0;
    vec3 hw_glass = vec3(0.0);
    if (fitted) {
        bool is_ship = v_cells.x > 1.5;
        vec3 hp = v_edge.xyz;
        float L = max(v_edge.w, 1.0);
        float W = max(v_cells.y, 0.5);
        float H = max(v_cells.z, 0.5);
        float seed = v_cells.w * 97.0;
        float ax = abs(hp.x);
        float sx = clamp(ax / W, 0.0, 1.0);
        float sy = clamp(hp.y / H, -1.0, 1.0);
        float sz = clamp(hp.z / L, 0.0, 1.0);
        vec3 mn = normalize(v_atmo.xyz + vec3(0.0, 0.0, 1e-5));
        vec3 amn = abs(mn);

        // 1. Seamless 3D structural cut planes wrapping the entire ship:
        //    - Transverse bulkhead frames along Z (non-uniform aerospace bay rhythm)
        //    - Longitudinal deck/wing stringers along |X| (aligned straight to centerline)
        //    - Waterline hull chines along Y (wrapping flanks and vertical fins)
        float z_bays = is_ship ? (5.0 + floor(fract(seed * 0.17) * 3.0)) : 7.0;
        float bz_step = L / z_bays;
        float z_coord = hp.z / bz_step;
        float bi_z = floor(z_coord);
        float bf_z = fract(z_coord);
        float split_z = 0.34 + 0.34 * hash13(vec3(bi_z, seed, 1.3));
        float sub_z = bf_z < split_z ? 0.0 : 1.0;
        float lz = bf_z < split_z ? bf_z / split_z : (bf_z - split_z) / (1.0 - split_z);
        float bay_len_z = (bf_z < split_z ? split_z : 1.0 - split_z) * bz_step;
        float dz = min(lz, 1.0 - lz) * bay_len_z;

        float x_cols = 2.5 + floor(fract(seed * 0.31) * 2.5);
        float bx_step = W / x_cols;
        float x_coord = ax / bx_step;
        float bi_x = floor(x_coord);
        float fx = fract(x_coord);
        float dx = min(fx, 1.0 - fx) * bx_step;

        float y_rows = 1.8 + floor(fract(seed * 0.53) * 1.4);
        float by_step = H / y_rows;
        float y_coord = (hp.y + H) / by_step;
        float bi_y = floor(y_coord);
        float fy = fract(y_coord);
        float dy = min(fy, 1.0 - fy) * by_step;

        // Smooth normal weights fade each cut plane as the surface turns parallel to it.
        float wz = smoothstep(0.92, 0.45, amn.z);
        float wx = smoothstep(0.90, 0.45, amn.x);
        float wy = smoothstep(0.88, 0.42, amn.y);
        float ws = max(L * 0.0014, 0.004);
        float open = smoothstep(0.55, 0.92, v_misc.w);
        float seam_z = line(dz, ws * 1.15, px) * wz * 0.88;
        float seam_x = line(dx, ws, px) * wx * 0.76;
        float seam_y = line(dy, ws, px) * wy * 0.72;
        float seam = max(seam_z, max(seam_x, seam_y));

        // 3D analytic bevel catch-light mapped into the face's tangent frame.
        float bfade = clamp(ws / max(px, 1e-4) * 1.6, 0.0, 1.0) * (0.35 + 0.65 * open);
        float x_sgn = hp.x >= 0.0 ? 1.0 : -1.0;
        float gx = x_sgn * (fx < 0.5 ? -1.0 : 1.0) * (1.0 - smoothstep(ws, ws * 2.4 + px, dx)) * (1.0 - seam_x * 0.5) * wx;
        float gy = (fy < 0.5 ? -1.0 : 1.0) * (1.0 - smoothstep(ws, ws * 2.4 + px, dy)) * (1.0 - seam_y * 0.5) * wy;
        float gz = (lz < 0.5 ? -1.0 : 1.0) * (1.0 - smoothstep(ws, ws * 2.4 + px, dz)) * (1.0 - seam_z * 0.5) * wz;
        float axis = v_uv.w;
        vec3 bevel_b = axis < 0.5 ? (T * gz - B * gy) : (axis < 1.5 ? (T * gx + B * gz) : (T * gx - B * gy));
        bump += bevel_b * 0.16 * bfade;

        // 2. Holistic 3D macro patina + per-bay finish variation across the whole hull.
        vec3 cell_id = vec3(bi_x, bi_y, bi_z * 2.0 + sub_z);
        float h = hash13(cell_id + vec3(seed * 0.17, seed * 0.31, 7.0));
        float h2 = hash13(cell_id + vec3(19.0, seed * 0.53, 3.0));
        float macro = noise3(vec3(ax, hp.y, hp.z) / max(L * 0.28, 0.5) + vec3(seed * 0.11));

        // Sparse crisp service hatch inside large open dorsal/wing bays.
        float detail_groove = 0.0;
        if (open > 0.65 && amn.y > 0.55 && h > 0.86 && bx_step > L * 0.06 && bay_len_z > L * 0.06) {
            vec2 hq = abs(vec2(fx - 0.5, lz - 0.5)) * vec2(bx_step, bay_len_z);
            vec2 hh = vec2(bx_step, bay_len_z) * 0.26;
            float hd = max(hq.x - hh.x, hq.y - hh.y);
            detail_groove = line(abs(hd), ws * 0.75, px) * 0.72 * smoothstep(0.55, 0.82, amn.y);
        }

        // 3. Holistic whole-ship livery schemes & prow-to-stern environmental narrative.
        if (is_ship && livery) {
            float aa = max(px / L * 1.6, 0.0018);
            float aa_x = max(px / W * 1.6, 0.0022);
            float belly = smoothstep(0.12, -0.42, sy);
            float dorsal = smoothstep(0.18, 0.80, sy);
            float aft_heat = smoothstep(0.68, 0.98, sz);
            float prow_wear = smoothstep(0.15, 0.02, sz) * smoothstep(0.52, 0.86, macro);
            pshade *= (1.0 - 0.15 * belly + 0.04 * dorsal) * (1.0 - 0.18 * aft_heat);

            float scheme = floor(mod(seed * 0.73, 6.0));
            float on_upper = smoothstep(-0.18, 0.14, sy);
            float tip_flash = smoothstep(0.84 - aa_x, 0.84 + aa_x, sx);
            if (scheme < 0.5) {
                // Scheme 0: Twin longitudinal racing stripes + wingtip flash.
                float su = 0.18 + 0.08 * fract(seed * 0.41);
                float main_s = 1.0 - smoothstep(0.036, 0.036 + aa_x, abs(sx - su));
                float pin_s = 1.0 - smoothstep(0.009, 0.009 + aa_x, abs(sx - (su + 0.062)));
                float span_z = smoothstep(0.12, 0.16, sz) * (1.0 - smoothstep(0.84, 0.89, sz));
                ptrim = max(max(main_s, pin_s * 0.85) * on_upper * span_z, tip_flash * 0.9);
            } else if (scheme < 1.5) {
                // Scheme 1: Painted nose cone + swept aerospace chevron across fuselage & wings.
                float nose_cap = 1.0 - smoothstep(0.17 - aa, 0.17 + aa, sz);
                float chev_d = abs((sz - 0.36) - sx * 0.36);
                float chev = 1.0 - smoothstep(0.042, 0.042 + aa, chev_d);
                float chev_pin = 1.0 - smoothstep(0.010, 0.010 + aa, abs(chev_d - 0.066));
                ptrim = max(nose_cap * 0.92, max(chev, chev_pin * 0.85) * (0.35 + 0.65 * on_upper));
            } else if (scheme < 2.5) {
                // Scheme 2: Midship transverse fleet band + twin flanking pinstripes.
                float band_c = 0.48 + 0.10 * fract(seed * 0.23);
                float band = 1.0 - smoothstep(0.048, 0.048 + aa, abs(sz - band_c));
                float pin1 = 1.0 - smoothstep(0.009, 0.009 + aa, abs(sz - (band_c - 0.072)));
                float pin2 = 1.0 - smoothstep(0.009, 0.009 + aa, abs(sz - (band_c + 0.072)));
                ptrim = max(band, max(pin1, pin2) * 0.85);
            } else if (scheme < 3.5) {
                // Scheme 3: Centerline dorsal spine accent + swept outer wingtip livery.
                float spine = (1.0 - smoothstep(0.085, 0.085 + aa_x, sx)) * smoothstep(0.05, 0.35, sy) * smoothstep(0.10, 0.14, sz) * (1.0 - smoothstep(0.82, 0.88, sz));
                float swept_wing = smoothstep(0.68 - aa_x, 0.68 + aa_x, sx + (sz - 0.5) * 0.18);
                ptrim = max(spine * 0.92, swept_wing * 0.88);
            } else if (scheme < 4.5) {
                // Scheme 4: Two-tone industrial fore/aft split with crisp border stripe.
                float split_pos = 0.64;
                float aft_zone = smoothstep(split_pos - aa, split_pos + aa, sz);
                float border = 1.0 - smoothstep(0.022, 0.022 + aa, abs(sz - (split_pos - 0.032)));
                pshade *= 1.0 - 0.22 * aft_zone;
                ptrim = max(border * 0.95, tip_flash * 0.75);
            } else {
                // Scheme 5: Clean naval minimalist — prow collar + subtle wingtip flash.
                float collar = (1.0 - smoothstep(0.026, 0.026 + aa, abs(sz - 0.19))) * (1.0 - smoothstep(0.32, 0.45, sx));
                ptrim = max(collar * 0.9, tip_flash * 0.85);
            }

            // Bare satin titanium accent plates & subtle leading-edge prow wear.
            pbare = max(step(0.94, h) * (1.0 - smoothstep(0.0, 0.1, seam)) * 0.80, prow_wear * 0.32);
            S.r = clamp(S.r + 0.10 * aft_heat + 0.05 * belly - 0.05 * prow_wear, 0.06, 0.92);
        }

        // 4. Co-designed holistic windows: sit cleanly inside unobstructed 3D hull bays,
        //    never crossing a bulkhead/waterline seam and never intersecting attached parts.
        if (is_ship && v_cells.x > 2.5 && v_layer.z > 0.1 && v_layer.w < 0.5 && open > 0.72) {
            float flank = smoothstep(0.32, 0.55, amn.x) * (1.0 - smoothstep(0.45, 0.65, amn.y)) * (1.0 - smoothstep(0.25, 0.45, mn.z));
            float prow_face = smoothstep(-0.42, -0.68, mn.z) * (1.0 - smoothstep(0.42, 0.62, amn.y)) * smoothstep(0.08, 0.25, sy);
            float face_ok = max(flank, prow_face);
            float in_deck = step(0.10, sz) * step(sz, 0.80) * step(-0.08, sy) * step(sy, 0.62);
            float in_bay = step(0.14, lz) * step(lz, 0.86) * step(0.24, fy) * step(fy, 0.76);
            float bay_hab = hash13(vec3(bi_y, bi_z * 2.0 + sub_z, seed + 41.0));
            float deck_on = face_ok * in_deck * in_bay * step(0.34, bay_hab);
            if (deck_on > 0.01) {
                float wstyle = v_layer.x;
                float wtint = v_layer.y;
                float wpitch = clamp(L * 0.013, 0.18, 0.44);
                float along = flank >= prow_face ? hp.z : ax;
                float u = along / wpitch;
                float col = floor(u);
                float fu = fract(u);
                float v = (fy - 0.24) / 0.52;
                float v0 = 0.20;
                float v1 = 0.80;
                float u0 = 0.18;
                float u1 = 0.82;
                float fpad = 0.12;
                float lit_bias = 0.76;
                if (wstyle > 0.5 && wstyle < 1.5) {
                    v0 = 0.26; v1 = 0.74; u0 = 0.12; u1 = 0.88; fpad = 0.16; lit_bias = 0.36;
                } else if (wstyle >= 1.5 && wstyle < 2.5) {
                    v0 = 0.18; v1 = 0.82; u0 = 0.06; u1 = 0.94; fpad = 0.12; lit_bias = 0.24;
                } else if (wstyle >= 2.5) {
                    v0 = 0.12; v1 = 0.88; u0 = 0.30; u1 = 0.70; fpad = 0.12; lit_bias = 0.52;
                }
                float pane = deck_on * step(v0, v) * step(v, v1) * step(u0, fu) * step(fu, u1);
                float frame = deck_on * step(max(v0 - fpad, 0.0), v) * step(v, min(v1 + fpad, 1.0)) * step(max(u0 - fpad * 0.8, 0.0), fu) * step(fu, min(u1 + fpad * 0.8, 1.0)) * (1.0 - pane);
                vec3 wcell = vec3(col, bi_y, seed * 0.13 + bi_z);
                float cluster = noise3(vec3(col * 0.16, bi_y * 0.6, seed * 0.19));
                float flick = floor(params2.x * 0.03 + hash13(wcell + 5.0) * 40.0);
                float lit = step(lit_bias - cluster * 0.45, hash13(wcell + vec3(0.0, 0.0, flick * 0.0137)));
                float hcol = hash13(wcell + 2.0);
                vec3 warm = mix(vec3(1.0, 0.72, 0.42), vec3(0.75, 0.88, 1.0), step(0.7, hcol));
                if (wtint > 0.5 && wtint < 1.5) {
                    warm = mix(vec3(1.0, 0.52, 0.14), vec3(1.0, 0.82, 0.44), hcol);
                } else if (wtint >= 1.5 && wtint < 2.5) {
                    warm = mix(vec3(1.0, 0.86, 0.62), vec3(1.0, 0.96, 0.88), hcol);
                } else if (wtint >= 2.5) {
                    warm = mix(vec3(0.28, 0.78, 1.0), vec3(0.78, 0.96, 1.0), hcol);
                }
                float grad = mix(1.15, 0.75, clamp((v - v0) / max(v1 - v0, 0.01), 0.0, 1.0));
                warm *= (0.65 + 0.55 * hash13(wcell + 9.0)) * grad;
                float size = min(by_step * 0.52 * (v1 - v0), wpitch * (u1 - u0));
                float far = smoothstep(0.35, 1.2, px / max(size, 1e-4));
                float avg = deck_on * mix(0.20, 0.40, step(0.5, wstyle) * step(wstyle, 2.5));
                float lp = mix(pane * lit, avg * (0.4 + 0.4 * cluster), far);
                hw_gp = mix(pane, avg * 1.4, far);
                hw_fr = frame * (1.0 - far);
                hw_glass = warm * lp * v_layer.z;
                // Trim paint cleanly frames around window openings instead of smearing over them.
                ptrim *= 1.0 - clamp(hw_gp + hw_fr, 0.0, 1.0);
            }
        }

        float groove = max(seam, detail_groove);
        float plate_var = (0.96 + 0.07 * h) * (0.96 + 0.08 * macro);
        pshade *= plate_var * (1.0 - 0.34 * groove);
        S.r = clamp(S.r + (floor(h2 * 3.0) - 1.0) * 0.055 + (macro - 0.5) * 0.08 + 0.22 * groove, 0.06, 0.92);
        S.g = clamp(S.g + (h - 0.5) * 0.09 - 0.10 * groove, 0.0, 1.0);
        S.b *= 1.0 - 0.32 * groove;
    }
    if (livery) {
        // Livery masks: shade, trim, bare metal -> this part's paint. A
        // paint layer swaps in the trim colour inside its band(s).
        float band = 0.0;
        if (v_layer.w > 3.5) {
            float t = v_mask.y;
            float rows = max(v_band.z, 1.0);
            float k = (t - v_band.x) / max(v_band.y - v_band.x, 1e-4);
            band = step(0.0, k) * step(k, 1.0) * (rows > 1.5 ? step(fract(k * rows - 0.0001), 0.55) : 1.0);
        }
        float trim = max(max(A.g, band), ptrim);
        float bare = max(A.b, pbare);
        float shade = A.r * pshade;
        vec3 paint = mix(v_tint.rgb, v_tint2.rgb, trim);
        // Paint reads as painted metal: a touch desaturated.
        paint = mix(paint, vec3(dot(paint, vec3(0.3, 0.55, 0.15))), 0.12);
        S.g = mix(S.g, 0.85, pbare * (1.0 - A.b));
        // DECISION satin-bare-metal [deliberate]: Bare-metal plates are satin, never mirror-bright.
        //   why: a mirror finish reflects the star field as sparkle.
        S.r = mix(S.r, max(S.r, 0.5), pbare);
        A.rgb = mix(paint, vec3(0.6, 0.62, 0.66), bare) * shade;
        tint = vec3(1.0);
        wet = 0.0;
    } else {
        A.rgb *= pshade;
    }
    vec3 glass = hw_glass;
    if (hw_gp > 0.0) {
        A.rgb = mix(A.rgb, vec3(0.05, 0.07, 0.09), hw_gp);
        S = mix(S, vec4(0.06, 0.1, 1.0, S.a), hw_gp);
        tint = mix(tint, vec3(1.0), hw_gp);
        bump *= 1.0 - hw_gp;
    }
    if (hw_fr > 0.0) {
        A.rgb = mix(A.rgb, A.rgb * 0.35, hw_fr);
        S.r = mix(S.r, 0.42, hw_fr);
        S.b *= 1.0 - 0.55 * hw_fr;
    }

    // ---- layered material: an overlay confined to a band of the part ----
    float kind = v_layer.w;
    if (kind > 0.5 && kind < 3.5) {
        float t = v_mask.y;
        float lo = v_band.x;
        float hi = v_band.y;
        float rows = max(v_band.z, 1.0);
        float pitch = v_band.w;
        float inside = step(lo, t) * step(t, hi);
        float px = v_mask.w;
        if (kind < 1.5) {
            // Plain overlay material.
            if (inside > 0.5) {
                Mat o = sample_mat(v_layer.xy, L0, L1, f);
                A = o.a; S = o.s; emis = v_layer.z; bump *= 0.3; tint = vec3(1.0);
            }
        } else if (kind < 2.5) {
            // DECISION lit-windows [deliberate]: Windows are procedural rows of panes lit in clusters that switch on and off slowly, fading to their average brightness once a pane is smaller than a pixel.
            //   why: inhabited structures look alive without shimmering at distance.
            // Windows: 4 styles (0 porthole, 1 armoured slit, 2 panoramic bridge, 3 tall observation)
            // and 4 interior lighting palettes (0 mixed, 1 amber, 2 warm white, 3 cyan).
            float wstyle = v_layer.x;
            float wtint = v_layer.y;
            float h = (hi - lo) / rows;
            float r = floor((t - lo) / h);
            float v = (t - lo) / h - r;
            float u = v_mask.x / pitch;
            float col = floor(u);
            float fu = fract(u);
            float v0 = 0.22;
            float v1 = 0.78;
            float u0 = 0.18;
            float u1 = 0.82;
            float fpad = 0.10;
            float lit_bias = 0.84;
            if (wstyle > 0.5 && wstyle < 1.5) {
                // Style 1: Armoured slit viewports (EVE Rifter / gunship style).
                v0 = 0.28; v1 = 0.72; u0 = 0.12; u1 = 0.88; fpad = 0.16; lit_bias = 0.32;
            } else if (wstyle >= 1.5 && wstyle < 2.5) {
                // Style 2: Continuous multi-pane panoramic command bridge strip.
                v0 = 0.16; v1 = 0.84; u0 = 0.06; u1 = 0.94; fpad = 0.12; lit_bias = 0.18;
            } else if (wstyle >= 2.5) {
                // Style 3: Tall narrow observation / cathedral windows.
                v0 = 0.10; v1 = 0.90; u0 = 0.30; u1 = 0.70; fpad = 0.12; lit_bias = 0.55;
            }
            float pane = inside * step(v0, v) * step(v, v1) * step(u0, fu) * step(fu, u1);
            float frame = inside * step(max(v0 - fpad, 0.0), v) * step(v, min(v1 + fpad, 1.0)) * step(max(u0 - fpad * 0.8, 0.0), fu) * step(fu, min(u1 + fpad * 0.8, 1.0)) * (1.0 - pane);
            vec3 cell = vec3(col, r, v_mask.z);
            float cluster = noise3(vec3(col * 0.13, r * 0.5, v_mask.z * 7.1));
            float flick = floor(params2.x * 0.03 + hash13(cell + 5.0) * 40.0);
            float lit = step(lit_bias - cluster * 0.5, hash13(cell + vec3(0.0, 0.0, flick * 0.0137)));
            float hcol = hash13(cell + 2.0);
            vec3 warm = mix(vec3(1.0, 0.72, 0.42), vec3(0.75, 0.88, 1.0), step(0.7, hcol));
            if (wtint > 0.5 && wtint < 1.5) {
                warm = mix(vec3(1.0, 0.52, 0.14), vec3(1.0, 0.82, 0.44), hcol);
            } else if (wtint >= 1.5 && wtint < 2.5) {
                warm = mix(vec3(1.0, 0.86, 0.62), vec3(1.0, 0.96, 0.88), hcol);
            } else if (wtint >= 2.5) {
                warm = mix(vec3(0.28, 0.78, 1.0), vec3(0.78, 0.96, 1.0), hcol);
            }
            // Subtle interior depth gradient inside each pane (brighter toward cabin floor).
            float grad = mix(1.15, 0.75, clamp((v - v0) / max(v1 - v0, 0.01), 0.0, 1.0));
            warm *= (0.65 + 0.55 * hash13(cell + 9.0)) * grad;
            // Far away, panes shrink below a pixel: fade to their average.
            float size = min(h * (v1 - v0), pitch * (u1 - u0));
            float far = smoothstep(0.35, 1.2, px / max(size, 1e-4));
            float avg = inside * mix(0.22, 0.45, step(0.5, wstyle) * step(wstyle, 2.5));
            float lp = mix(pane * lit, avg * (0.4 + 0.4 * cluster), far);
            float gp = mix(pane, avg * 1.5, far);
            if (gp > 0.0) {
                A.rgb = mix(A.rgb, vec3(0.05, 0.07, 0.09), gp);
                S = mix(S, vec4(0.06, 0.1, 1.0, S.a), gp);
                tint = mix(tint, vec3(1.0), gp);
                bump *= 1.0 - gp;
            }
            // Recessed dark metallic window bezel around the pane.
            float fr = frame * (1.0 - far);
            A.rgb = mix(A.rgb, A.rgb * 0.35, fr);
            S.r = mix(S.r, 0.42, fr);
            S.b *= 1.0 - 0.55 * fr;
            glass = warm * lp * v_layer.z;
        } else {
            // Light strip: a dashed emissive line through the band.
            float d = fract(v_mask.x / pitch);
            float on = inside * step(d, 0.62);
            if (on > 0.5) {
                Mat o = sample_mat(v_layer.xy, L0, L1, f);
                A = vec4(o.a.rgb, 1.0); S = o.s; emis = v_layer.z; bump *= 0.0; tint = vec3(1.0);
            }
        }
    }

    if (kind > 4.5) {
        // ---- procedural rock (see gfx::model::RockLook) ----
        highp vec3 p = v_mask.xyz * 5.0 + vec3(v_band.x * 31.7, v_band.x * 17.3, v_band.x * 5.1);
        float pxn = v_mask.w * 5.0;
        float h = 0.0;
        vec3 g = vec3(0.0);
        float amp = 0.5;
        float fr = 1.0;
        for (int i = 0; i < 8; i++) {
            float fadeo = 1.0 - smoothstep(0.18, 0.5, pxn * fr);
            if (fadeo <= 0.0) break;
            highp vec3 q = p * fr + float(i) * 7.31;
            float n0 = noise3(q);
            float e = 0.08;
            vec3 d = vec3(noise3(q + vec3(e, 0.0, 0.0)), noise3(q + vec3(0.0, e, 0.0)), noise3(q + vec3(0.0, 0.0, e))) - n0;
            // Ridged in the middle octaves: sharp little ledges and grit.
            float sgn = (i > 1 && i < 5) ? sign(n0 - 0.5) : 1.0;
            h += (n0 - 0.5) * amp * fadeo;
            g += d / e * fr * amp * fadeo * sgn;
            amp *= 0.52;
            fr *= 2.07;
        }
        // Large-scale tone and the ore veins (where a noise field crosses
        // its midline), antialiased to the pixel.
        float tonev = noise3(p * 0.35 + 3.1);
        float vn = noise3(p * 0.55 + 11.0) * 0.65 + noise3(p * 1.3 + 4.0) * 0.35;
        float vw = 0.012 * v_layer.x + 0.003;
        float aa = max(pxn * 0.35, 0.004);
        float vein = (1.0 - smoothstep(vw, vw + aa, abs(vn - 0.5))) * clamp(vw / aa * 1.5, 0.0, 1.0) * step(0.01, v_layer.x);
        // Veins come and go along their length, beaded and uneven.
        vein *= smoothstep(0.35, 0.6, noise3(p * 0.25 + 21.0)) * smoothstep(0.25, 0.5, noise3(p * 2.6 + 5.0));
        float pit = smoothstep(0.08, -0.2, h);
        float patchv = smoothstep(0.3, 0.7, noise3(p * 0.9 + 40.0));
        vec3 rockc = v_tint.rgb * (0.72 + 0.45 * tonev) * mix(0.78, 1.12, patchv) * (0.85 + 0.6 * h) * (1.0 - 0.3 * pit);
        vec3 veinc = v_tint2.rgb * (0.65 + 0.6 * noise3(p * 7.0 + 2.0));
        A = vec4(mix(rockc, veinc, vein), 1.0);
        S = vec4(clamp(v_band.y + 0.15 * h - 0.4 * vein, 0.05, 1.0), v_layer.y * vein, 1.0 - 0.35 * pit, 0.0);
        vec3 X = v_t.xyz;
        vec3 Y = v_edge.xyz;
        vec3 Z = cross(X, Y);
        vec3 gw = (X * g.x + Y * g.y + Z * g.z) * (0.22 * (1.0 - 0.7 * vein));
        bump = gw - Ng0 * dot(gw, Ng0);
        tint = vec3(1.0);
        wet = 0.0;
        emis = v_layer.z * vein;
    }
    vec3 N = normalize(normalize(v_normal) - bump);
    vec3 albedo = pow(A.rgb * tint, vec3(2.2));
    float rough = clamp(mix(S.r, 0.07, wet), 0.045, 1.0);
    float metal = S.g;
    float ao = S.b * v_misc.w;

    vec3 V = normalize(-v_pos);
    vec3 L = normalize(light_pos.xyz - v_pos);
    vec3 H = normalize(L + V);
    float NdL = max(dot(N, L), 0.0);
    float NdV = max(dot(N, V), 0.001);
    float NdH = max(dot(N, H), 0.0);
    float HdV = max(dot(H, V), 0.0);

    // Cook-Torrance: GGX distribution, Smith-Schlick geometry, Schlick Fresnel.
    // DECISION soft-sun-highlights [inferred]: Sun highlights use Cook-Torrance shading with a floor on the highlight's width, so polished plates don't flare into blinding pinpoints through the bloom.
    // The sun is not a point: a floor on the lobe's width keeps polished
    // plates from flaring into blinding pinpoints through the bloom.
    float rd = max(rough, 0.2);
    float a = rd * rd;
    float a2 = a * a;
    float dd = NdH * NdH * (a2 - 1.0) + 1.0;
    float D = a2 / (PI * dd * dd);
    float k = (rd + 1.0) * (rd + 1.0) / 8.0;
    float G = (NdV / (NdV * (1.0 - k) + k)) * (NdL / (NdL * (1.0 - k) + k));
    vec3 F0 = mix(vec3(0.04), albedo, metal);
    vec3 F = F0 + (1.0 - F0) * pow(1.0 - HdV, 5.0);
    vec3 spec = D * G * F / (4.0 * NdV * NdL + 0.0001);
    vec3 kd = (1.0 - F) * (1.0 - metal);
    float sh = NdL > 0.0 ? shadow_at(NdL) : 0.0;
    // DECISION hard-terminator [inferred]: Faces turned away from the sun stay dark even when bump mapping tilts them back toward it.
    //   why: avoids lit speckle on the night side of a hull.
    // Geometric terminator: faces turned from the sun stay dark even when
    // the bump map tilts them back towards it.
    float geo = smoothstep(-0.05, 0.15, dot(normalize(v_normal), L));
    vec3 direct = (kd * albedo / PI + spec) * light_color.rgb * NdL * sh * geo;

    // Image-based light from the baked sky.
    vec3 R = reflect(-V, N);
    vec3 diffuse_env = env(N, 1.0) * params3.x;
    vec3 spec_env = env(R, rough) * params3.y * env_brdf(F0, rough, NdV);
    float spec_occ = clamp(ao * ao * 1.2, 0.0, 1.0);
    vec3 ambient = kd * albedo * diffuse_env * ao + spec_env * spec_occ;
    // DECISION sky-rim-light [deliberate]: A grazing rim of sky light, strongest on the shadow side, outlines dark hulls.
    //   why: keeps dark hulls from vanishing against space.
    // A grazing rim of sky light, strongest on the shadow side, keeps dark
    // hulls from vanishing against space.
    float rim = pow(1.0 - NdV, 4.0) * (1.0 - 0.75 * NdL * sh);
    ambient += env(N, 0.7) * params3.x * rim * mix(vec3(0.35), albedo + 0.15, 0.5) * ao * 1.6;

    vec3 emit = albedo * A.a * emis + glass;
    if (v_atmo.w > 0.0) {
        // Atmosphere: scattered sunlight thickest towards the limb, on the day side.
        vec3 Ng = normalize(v_normal);
        float day = smoothstep(-0.25, 0.45, dot(Ng, L));
        float limb = pow(1.0 - max(dot(Ng, V), 0.0), 2.5);
        vec3 sky = v_atmo.rgb * v_atmo.rgb;
        emit += sky * light_color.rgb * 0.16 * (limb * 1.3 + 0.03) * day * v_atmo.w;
        direct *= 1.0 - 0.3 * limb * v_atmo.w;
    }
    gl_FragColor = vec4((direct + ambient) * params.z + emit, 1.0);
}
"#;

pub fn mesh_fs() -> String {
    with_noise(MESH_FS_HEAD, MESH_FS_BODY)
}

pub const SHADOW_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec4 in_misc;
uniform mat4 view_proj;
uniform mat4 bones[16];
void main() {
    mat4 b = bones[int(in_misc.w + 0.5)];
    gl_Position = view_proj * (b * vec4(in_pos, 1.0));
}
"#;

/// Depth packed into RGBA8, which every WebGL target can render and sample.
pub const SHADOW_FS: &str = r#"#version 100
precision highp float;
void main() {
    vec4 e = fract(vec4(1.0, 255.0, 65025.0, 16581375.0) * gl_FragCoord.z);
    gl_FragColor = e - e.yzww * vec4(1.0 / 255.0, 1.0 / 255.0, 1.0 / 255.0, 0.0);
}
"#;

pub const QUAD_VS: &str = r#"#version 100
attribute vec2 in_pos;
varying vec2 v_uv;
void main() {
    v_uv = in_pos * 0.5 + 0.5;
    gl_Position = vec4(in_pos, 0.0, 1.0);
}
"#;

const SKY_BAKE_HEAD: &str = r#"#version 100
precision highp float;
varying vec2 v_uv;
uniform vec4 sky_a;
uniform vec4 sky_b;
uniform vec4 sky_axis;
uniform vec4 detail;
"#;

// DECISION nebula-sky [deliberate]: Each system's sky is a nebula baked once on arrival: domain-warped gas in the system's two colours, whole dark regions, hot white cores, dark dust lanes and a band of unresolved stars. Blurred low-detail bakes double as environment light.
//   why: every system looks different, and the sky lights the ships, so they sit in it.
/// Bakes the nebula into an equirectangular map. `detail.x` = octaves,
/// `detail.y` = dust strength; low-detail bakes double as blurred
/// environment light.
const SKY_BAKE_BODY: &str = r#"
const float PI = 3.14159265;
float fbm(vec3 p, float oct) {
    float s = 0.0;
    float a = 0.5;
    float n = 0.0;
    for (int i = 0; i < 8; i++) {
        if (float(i) >= oct) break;
        s += a * noise3(p);
        n += a;
        p = p * 2.03 + vec3(1.7, 9.2, 3.1);
        a *= 0.52;
    }
    return s / n;
}
vec3 hue(vec3 c) {
    return c / max(max(c.r, c.g), max(c.b, 1e-3));
}
void main() {
    float phi = (v_uv.x - 0.5) * 2.0 * PI;
    float th = v_uv.y * PI;
    vec3 d = vec3(cos(phi) * sin(th), cos(th), sin(phi) * sin(th));
    float seed = sky_axis.w;
    float oct = detail.x;
    vec3 sd = vec3(seed, seed * 0.37, seed * 1.71);
    // Domain warp gives the gas its billows and filaments.
    vec3 q = d * 1.6 + sd;
    vec3 w = vec3(fbm(q, min(oct, 4.0)), fbm(q + vec3(5.2, 1.3, 2.8), min(oct, 4.0)), fbm(q + vec3(9.1, 4.7, 7.3), min(oct, 4.0)));
    float n = fbm(d * 2.1 + w * 2.4 + sd * 0.5, oct);
    float m = fbm(d * 3.3 - w * 1.7 + sd * 0.3, max(oct - 2.0, 1.0));
    float plane = dot(d, sky_axis.xyz);
    float band = exp(-plane * plane * 5.0);
    vec3 ca = pow(hue(sky_a.rgb), vec3(1.6));
    vec3 cb = pow(hue(sky_b.rgb), vec3(1.6));
    vec3 tone = mix(cb, ca, smoothstep(0.35, 0.65, m));
    // Large-scale cloud mask: whole regions of sky stay dark.
    float region = smoothstep(0.38, 0.68, fbm(d * 0.9 + sd * 1.3, min(oct, 3.0)));
    float gas = pow(smoothstep(0.42, 0.88, n), 2.4) * region;
    vec3 col = tone * gas * (0.12 + 1.3 * band) * 0.8;
    // Hot cores, whiter where the gas is densest.
    col += mix(tone, vec3(1.0, 0.95, 0.9), 0.4) * pow(smoothstep(0.62, 0.95, n), 3.0) * region * (0.3 + 1.4 * band);
    // A faint glow everywhere so no direction is perfectly black.
    col += mix(ca, cb, 0.5) * 0.006 + tone * band * 0.02;
    // Unresolved stars of the galactic band.
    col += vec3(0.9, 0.85, 0.8) * band * band * 0.035 * smoothstep(0.3, 0.7, fbm(d * 9.0 + sd, max(oct - 3.0, 1.0)));
    // Dark dust lanes cut across the bright gas.
    float dust = smoothstep(0.48, 0.72, fbm(d * 4.2 + w * 1.5 - sd, max(oct - 1.0, 1.0)));
    col *= 1.0 - detail.y * dust * (0.4 + 0.5 * band);
    gl_FragColor = vec4(col, 1.0);
}
"#;

pub fn sky_bake_fs() -> String {
    with_noise(SKY_BAKE_HEAD, SKY_BAKE_BODY)
}

pub const SKY_VS: &str = r#"#version 100
attribute vec2 in_pos;
uniform mat4 sky_basis;
varying vec3 v_dir;
void main() {
    // Linear in screen position, so interpolation is exact.
    v_dir = (sky_basis * vec4(in_pos, -1.0, 0.0)).xyz;
    gl_Position = vec4(in_pos, 0.9999, 1.0);
}
"#;

const SKY_FS_HEAD: &str = r#"#version 100
precision highp float;
varying vec3 v_dir;
uniform sampler2D sky_tex;
uniform vec4 sky_axis;
uniform vec4 sun_dir;
uniform vec4 sun_color;
uniform vec4 sky_params;
"#;

const SKY_FS_BODY: &str = r#"
const float PI = 3.14159265;
// One star per lattice cell, placed away from the cell walls and drawn as a
// round point, so stars stay crisp and never look like squares.
vec3 stars(vec3 d, float scale, float density, float gain, float px) {
    vec3 p = d * scale;
    vec3 c = floor(p);
    vec3 h = hash33(c);
    if (h.x > density) return vec3(0.0);
    vec3 at = c + 0.25 + 0.5 * hash33(c + 11.0);
    float r = length(p - at) / (scale * px);
    float b = pow(hash13(c + 3.0), 6.0);
    float core = exp(-r * r * 1.6);
    vec3 tint = mix(vec3(1.0, 0.72, 0.5), vec3(0.65, 0.8, 1.0), h.y);
    tint = mix(tint, vec3(1.0), 0.45 + 0.4 * h.z);
    return tint * core * gain * (0.08 + 5.0 * b);
}
void main() {
    vec3 d = normalize(v_dir);
    vec2 uv = vec2(atan(d.z, d.x) * (0.5 / PI) + 0.5, acos(clamp(d.y, -1.0, 1.0)) / PI);
    vec3 col = texture2D(sky_tex, uv).rgb;
    float px = sky_params.x;
    float plane = dot(d, sky_axis.xyz);
    float band = exp(-plane * plane * 5.0);
    col += stars(d, 150.0, 0.012, 1.0, px);
    col += stars(d, 380.0, 0.006 + 0.03 * band, 0.3, px);
    // Sun haze.
    float sd = max(dot(d, sun_dir.xyz), 0.0);
    col += sun_color.rgb * (pow(sd, 900.0) * sky_params.y + pow(sd, 60.0) * sky_params.z + pow(sd, 8.0) * 0.025);
    gl_FragColor = vec4(col, 1.0);
}
"#;

pub fn sky_fs() -> String {
    with_noise(SKY_FS_HEAD, SKY_FS_BODY)
}

pub const GLOW_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec2 in_uv;
attribute vec4 in_color;
uniform mat4 view_proj;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    v_uv = in_uv;
    v_color = in_color;
    gl_Position = view_proj * vec4(in_pos, 1.0);
}
"#;

pub const GLOW_FS: &str = r#"#version 100
precision mediump float;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    float r = length(v_uv);
    if (v_color.a > 2.5) {
        // A ring: a thin bright band with a faint haze inside.
        float d = (r - 0.86) / 0.07;
        float band = exp(-d * d) + 0.12 * smoothstep(0.86, 0.3, r) * step(r, 0.86);
        gl_FragColor = vec4(v_color.rgb * band, 1.0);
        return;
    }
    float a = max(1.0 - r, 0.0);
    a = a * a * (0.6 + 0.4 * a);
    float core = smoothstep(0.22, 0.05, r) * 1.2;
    // Alpha weights the hot core line (0: a soft ribbon with no core).
    gl_FragColor = vec4(v_color.rgb * (a + core * v_color.a), 1.0);
}
"#;

// DECISION volumetric-plumes [deliberate]: Exhaust plumes are real cone meshes, not billboards: each vertex carries how squarely the surface faces the eye (worked out on the CPU), and the shader brightens where the line of sight crosses the most gas and fades along the length, so a plume reads as a glowing jet from any side.
//   why: the player could see the earlier plume was a flat, pixelly billboard.
/// Exhaust plume: `uv.x` = along the jet (0 nozzle, 1 tip), `uv.y` = how
/// squarely the surface faces the eye.
pub const PLUME_FS: &str = r#"#version 100
precision mediump float;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    float f = clamp(v_uv.y, 0.0, 1.0);
    if (v_color.a > 1.5) {
        // A beam's tube: even along its length, with pulses running down it.
        float ph = v_color.a - 2.0;
        float pulse = pow(0.5 + 0.5 * sin((v_uv.x - ph) * 6.2832), 6.0);
        gl_FragColor = vec4(v_color.rgb * pow(f, 2.2) * (0.55 + 1.3 * pulse), 1.0);
        return;
    }
    float t = clamp(v_uv.x, 0.0, 1.0);
    float a = pow(f, 1.8) * pow(1.0 - t, 1.5) * smoothstep(0.0, 0.06, t + 0.01);
    gl_FragColor = vec4(v_color.rgb * a, 1.0);
}
"#;

// DECISION bloom-chain [inferred]: Bloom is a 6-level chain: a 13-tap downsample with a soft-knee threshold, then tent-filtered upsamples blended back up.
/// Bloom downsample: a 13-tap filter (Jimenez 2014). `params.zw` = source
/// texel size; `params.x` > 0 applies the soft-knee threshold, with the knee
/// `params.y` of it.
pub const BLOOM_DOWN_FS: &str = r#"#version 100
precision highp float;
varying vec2 v_uv;
uniform sampler2D src;
uniform vec4 params;
vec3 s(vec2 o) { return texture2D(src, v_uv + o * params.zw).rgb; }
void main() {
    vec3 a = s(vec2(-2.0, 2.0)), b = s(vec2(0.0, 2.0)), c = s(vec2(2.0, 2.0));
    vec3 d = s(vec2(-2.0, 0.0)), e = s(vec2(0.0, 0.0)), f = s(vec2(2.0, 0.0));
    vec3 g = s(vec2(-2.0, -2.0)), h = s(vec2(0.0, -2.0)), i = s(vec2(2.0, -2.0));
    vec3 j = s(vec2(-1.0, 1.0)), k = s(vec2(1.0, 1.0)), l = s(vec2(-1.0, -1.0)), m = s(vec2(1.0, -1.0));
    vec3 col = e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
    if (params.x > 0.0) {
        float br = max(col.r, max(col.g, col.b));
        float knee = params.x * params.y;
        float soft = clamp(br - params.x + knee, 0.0, 2.0 * knee);
        soft = soft * soft / (4.0 * knee + 1e-4);
        col *= max(soft, br - params.x) / max(br, 1e-4);
        col = min(col, vec3(60.0));
    }
    gl_FragColor = vec4(col, 1.0);
}
"#;

/// Bloom upsample: 3×3 tent, blended additively onto the next level up.
pub const BLOOM_UP_FS: &str = r#"#version 100
precision highp float;
varying vec2 v_uv;
uniform sampler2D src;
uniform vec4 params;
vec3 s(vec2 o) { return texture2D(src, v_uv + o * params.zw).rgb; }
void main() {
    vec3 col = s(vec2(0.0)) * 4.0
        + (s(vec2(-1.0, 0.0)) + s(vec2(1.0, 0.0)) + s(vec2(0.0, -1.0)) + s(vec2(0.0, 1.0))) * 2.0
        + s(vec2(-1.0, -1.0)) + s(vec2(1.0, -1.0)) + s(vec2(-1.0, 1.0)) + s(vec2(1.0, 1.0));
    gl_FragColor = vec4(col / 16.0 * params.x, 1.0);
}
"#;

// DECISION final-grade [inferred]: The final image adds bloom, applies exposure and ACES tonemapping, a touch of saturation, a slight cool lift in the shadows, vignette and dither. 
/// Final image: scene + bloom, exposure, ACES, grade, vignette, dither.
/// `params.xy` = scene size (texels), `params.z` = warp colour split,
/// `params.w` = exposure. `grade.x` = bloom strength.
pub const COMPOSITE_FS: &str = r#"#version 100
precision highp float;
varying vec2 v_uv;
uniform sampler2D scene;
uniform sampler2D bloom;
uniform vec4 params;
uniform vec4 grade;
vec3 aces(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}
float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}
void main() {
    vec2 q = v_uv - 0.5;
    float warp = clamp(grade.w, 0.0, 1.2);
    vec3 c;
    if (warp > 0.005) {
        // Radial chromatic split + subtle peripheral warp-tunnel glow during warp.
        vec2 off = q * (params.z * warp);
        c = vec3(
            texture2D(scene, v_uv + off).r,
            texture2D(scene, v_uv).g,
            texture2D(scene, v_uv - off).b
        );
        float edge = smoothstep(0.18, 0.68, length(q));
        c += vec3(0.12, 0.34, 0.62) * (edge * edge * 0.26 * warp);
    } else {
        c = texture2D(scene, v_uv).rgb;
    }
    vec3 b = texture2D(bloom, v_uv).rgb;
    c = c + b * grade.x;
    c *= params.w;
    // Slight lift of the shadows towards the cool side keeps blacks rich.
    c += vec3(0.002, 0.003, 0.005);
    c = aces(c);
    float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
    c = mix(vec3(l), c, grade.y);
    c *= 1.0 - dot(q, q) * grade.z;
    c = pow(c, vec3(1.0 / 2.2));
    c += (hash12(gl_FragCoord.xy) - 0.5) / 255.0;
    gl_FragColor = vec4(c, 1.0);
}
"#;

pub const UI_VS: &str = r#"#version 100
attribute vec2 in_pos;
attribute vec2 in_uv;
attribute vec4 in_color;
uniform vec4 screen;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    v_uv = in_uv;
    v_color = in_color;
    gl_Position = vec4(in_pos.x / screen.x * 2.0 - 1.0, 1.0 - in_pos.y / screen.y * 2.0, 0.0, 1.0);
}
"#;

pub const UI_FS: &str = r#"#version 100
precision mediump float;
varying vec2 v_uv;
varying vec4 v_color;
uniform sampler2D font;
void main() {
    gl_FragColor = v_color * texture2D(font, v_uv);
}
"#;
