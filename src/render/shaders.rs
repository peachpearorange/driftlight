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
    v_uv = vec4(in_uv, log2(max(in_frame.y / sc * pix, 1e-4)), 0.0);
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
    highp vec2 tile = floor(uv / 128.0);
    vec3 th = hash33(vec3(tile, v_misc.x * 0.013 + 3.0));
    g_flip = step(0.5, th.xy) * 2.0 - 1.0;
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
    bool fitted = v_cells.x > 0.5;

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
    // on fitted livery, whose plates carry their own.
    float tone = 0.95 + 0.1 * th.z;
    if (!(livery && fitted)) {
        if (livery) { A.r *= tone; } else { A.rgb *= tone; }
        S.r = clamp(S.r + (th.z - 0.5) * 0.1, 0.04, 1.0);
    }
    vec3 tint = v_tint.rgb;
    float wet = v_tint.a;
    float px = v_mask.w;
    // Plates fitted to this face (see gfx::facet): an integer grid that
    // fills it edge to edge, seams parallel to its edges, a border that
    // follows its outline, worn rims. Hull materials only.
    float pshade = 1.0;
    float ptrim = 0.0;
    float pbare = 0.0;
    if (fitted) {
        vec4 E = v_edge;
        vec2 n = v_cells.xy;
        vec2 span = max(vec2(E.x + E.z, E.y + E.w), 1e-4);
        vec2 st = clamp(vec2(E.x, E.y) / span, 0.0, 1.0);
        vec2 cs = span / n;
        float m = min(cs.x, cs.y);
        // Distance in from the flat's rim (negative on the bevels).
        float rim = min(min(E.x, E.y), min(E.z, E.w)) - v_cells.w;
        vec2 g = st * n;
        vec2 id = min(floor(g), n - 1.0);
        vec2 fg = g - id;
        // Plates mirror about the face's centre line, so mirrored parts
        // and symmetric faces read as designed.
        vec2 sid = vec2(min(id.x, n.x - 1.0 - id.x), id.y);
        float h = hash13(vec3(sid, v_cells.z * 97.0));
        float h2 = hash13(vec3(sid + 11.0, v_cells.z * 57.0));
        float sx = min(id.x > 0.5 ? fg.x : 9.0, id.x < n.x - 1.5 ? 1.0 - fg.x : 9.0) * cs.x;
        float sy = min(id.y > 0.5 ? fg.y : 9.0, id.y < n.y - 1.5 ? 1.0 - fg.y : 9.0) * cs.y;
        float ws = m * 0.014;
        float seam = line(min(sx, sy), ws, px);
        // Long plates split along their length into two or three.
        float k = cs.y > cs.x * 1.2 ? 1.0 + floor(h2 * 2.99) : 1.0;
        float fy = fract(fg.y * k);
        float sub = k > 1.5 ? line(min(fy, 1.0 - fy) * cs.y / k, ws * 0.6, px) : 0.0;
        // Border band and its line, following the face outline.
        float bw = m * 0.11;
        float border = 1.0 - smoothstep(bw - px, bw + px, rim);
        float bline = line(abs(rim - bw), ws * 0.8, px);
        // Accented faces rim themselves in the secondary colour.
        ptrim = (1.0 - smoothstep(bw * 0.5 - px, bw * 0.5 + px, rim)) * step(1.0, v_cells.z) * step(0.0, rim + v_cells.w);
        // DECISION plate-details [deliberate]: Plates carry sparse details: an inset hatch on a few, a stencilled serial on the odd one, painted rims chipped back to metal in patches, a rare bare plate, and close up each plate breaks into a fine staggered grid with hairline seams.
        //   why: layered detail that only resolves up close gives a sense of scale.
        // An inset hatch on a few plates.
        vec2 q = abs(fg - 0.5) * cs;
        vec2 hh = cs * 0.5 - m * 0.18;
        float hd = max(q.x - hh.x, q.y - hh.y);
        float hatch = h > 0.78 ? line(abs(hd), ws * 0.7, px) : 0.0;
        float inhatch = h > 0.78 ? step(hd, 0.0) : 0.0;
        // A stencilled serial on the odd plate: a row of glyph blocks
        // squared to the plate, just inside its corner.
        vec2 pl = fg * cs;
        float gw = m * 0.06;
        vec2 gq = (pl - vec2(m * 0.2, m * 0.2)) / vec2(gw, gw * 1.6);
        if (livery && h2 > 0.9 && gq.x > 0.0 && gq.x < 6.0 && gq.y > 0.0 && gq.y < 1.0 && gw > px * 0.7) {
            vec2 gc = floor(gq * vec2(1.0, 3.0));
            vec2 gf = fract(gq * vec2(1.0, 3.0));
            float on = step(0.35, hash13(vec3(gc + sid * 7.0, v_cells.z)));
            ptrim = max(ptrim, on * step(0.18, gf.x) * step(gf.x, 0.82) * step(0.12, gf.y) * step(gf.y, 0.88));
        }
        // Painted rims chip back to metal in patches; a rare bare plate.
        if (livery) {
            float nz = noise3(vec3(uv * 0.09, v_cells.z * 13.0));
            float patchy = smoothstep(0.4, 0.7, noise3(vec3(uv * 0.02, v_cells.z * 7.0 + 3.0)));
            float wear = (1.0 - smoothstep(0.0, 0.05 + v_cells.w * 0.6, rim + (nz - 0.5) * 0.08)) * patchy;
            pbare = max(step(0.975, h), wear * 0.85);
        }
        // Plate finish: tone and roughness in steps.
        float groove = max(max(seam, bline), max(sub * 0.7, hatch * 0.8));
        pshade = (0.94 + 0.08 * h - 0.06 * border - 0.04 * inhatch) * (1.0 - 0.5 * groove);
        S.r = clamp(S.r + (floor(h2 * 3.0) - 1.0) * 0.07 + 0.06 * border + 0.25 * groove, 0.05, 0.95);
        S.b *= 1.0 - 0.45 * groove;
        // Close up, each plate breaks into a fine staggered grid.
        float close = 1.0 - smoothstep(-2.2, -0.4, v_lod);
        if (close > 0.0) {
            vec2 mc = max(floor(cs / (m * vec2(0.5, 0.34)) + 0.5), 1.0);
            vec2 r = fg * mc;
            r.x += 0.5 * step(1.0, mod(floor(r.y), 2.0));
            vec2 fr = fract(r);
            vec2 rc = cs / mc;
            float e = min(min(fr.x, 1.0 - fr.x) * rc.x, min(fr.y, 1.0 - fr.y) * rc.y);
            close *= smoothstep(6.0, 14.0, min(rc.x, rc.y) / px);
            float hair = line(e, ws * 0.3, px) * step(bw, rim);
            float rid = hash13(vec3(floor(r), v_cells.z * 37.0 + h));
            pshade *= mix(1.0, (0.98 + 0.04 * rid) * (1.0 - 0.2 * hair), close);
            S.r = clamp(S.r + close * ((rid - 0.5) * 0.06 + 0.12 * hair), 0.05, 0.95);
        }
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
        if (!fitted) {
            float close = 1.0 - smoothstep(-2.2, -0.4, v_lod);
            if (close > 0.0) {
                vec2 q = uv / vec2(16.0, 8.0);
                q.x += 0.5 * step(1.0, mod(floor(q.y), 2.0));
                vec2 cell = floor(q);
                vec2 fq = fract(q);
                float e = min(min(fq.x, 1.0 - fq.x) * 16.0, min(fq.y, 1.0 - fq.y) * 8.0);
                float seam = 1.0 - smoothstep(0.04, 0.04 + exp2(v_lod) * 1.2, e);
                float id = hash13(vec3(cell, v_misc.x * 0.37));
                shade *= mix(1.0, (0.96 + 0.08 * id) * (1.0 - 0.45 * seam), close);
                S.r = clamp(S.r + close * ((id - 0.5) * 0.14 + 0.3 * seam), 0.05, 0.95);
                S.b *= 1.0 - 0.4 * seam * close;
            }
        }
        vec3 paint = mix(v_tint.rgb, v_tint2.rgb, trim);
        // Paint reads as painted metal: a touch desaturated.
        paint = mix(paint, vec3(dot(paint, vec3(0.3, 0.55, 0.15))), 0.12);
        S.g = mix(S.g, 0.85, pbare * (1.0 - A.b));
        // DECISION satin-bare-metal [deliberate]: Bare-metal plates are satin, never mirror-bright.
        //   why: a mirror finish reflects the star field as sparkle.
        // Bare plates are satin, never mirror-bright: a mirror shows the
        // star field as sparkle.
        S.r = mix(S.r, max(S.r, 0.5), pbare);
        A.rgb = mix(paint, vec3(0.6, 0.62, 0.66), bare) * shade;
        tint = vec3(1.0);
        wet = 0.0;
    } else {
        A.rgb *= pshade;
    }
    vec3 glass = vec3(0.0);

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
            // Windows: rows of panes along the band, lit in clusters.
            float h = (hi - lo) / rows;
            float r = floor((t - lo) / h);
            float v = (t - lo) / h - r;
            float u = v_mask.x / pitch;
            float col = floor(u);
            float fu = fract(u);
            float pane = inside * step(0.22, v) * step(v, 0.78) * step(0.18, fu) * step(fu, 0.82);
            float frame = inside * step(0.12, v) * step(v, 0.88) * step(0.1, fu) * step(fu, 0.9) * (1.0 - pane);
            vec3 cell = vec3(col, r, v_mask.z);
            float cluster = noise3(vec3(col * 0.13, r * 0.5, v_mask.z * 7.1));
            float flick = floor(params2.x * 0.03 + hash13(cell + 5.0) * 40.0);
            float lit = step(0.84 - cluster * 0.5, hash13(cell + vec3(0.0, 0.0, flick * 0.0137)));
            vec3 warm = mix(vec3(1.0, 0.72, 0.42), vec3(0.75, 0.88, 1.0), step(0.7, hash13(cell + 2.0)));
            warm *= 0.6 + 0.6 * hash13(cell + 9.0);
            // Far away, panes shrink below a pixel: fade to their average.
            float size = min(h * 0.56, pitch * 0.64);
            float far = smoothstep(0.35, 1.2, px / size);
            float avg = inside * 0.2;
            float lp = mix(pane * lit, avg * (0.35 + 0.4 * cluster), far);
            float gp = mix(pane, avg * 1.6, far);
            if (gp > 0.0) {
                A.rgb = mix(A.rgb, vec3(0.06, 0.08, 0.1), gp);
                S = mix(S, vec4(0.06, 0.0, 1.0, S.a), gp);
                tint = mix(tint, vec3(1.0), gp);
                bump *= 1.0 - gp;
            }
            glass = warm * lp * v_layer.z;
            S.b *= 1.0 - 0.45 * frame * (1.0 - far);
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
    col += sun_color.rgb * (pow(sd, 900.0) * 4.0 + pow(sd, 60.0) * 0.12 + pow(sd, 8.0) * 0.025);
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
/// texel size; `params.x` > 0 applies the soft-knee threshold.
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
        float knee = params.x * 0.6;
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
/// `params.xy` = scene size (texels), `params.w` = exposure. `grade.x` = bloom strength.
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
    vec3 c = texture2D(scene, v_uv).rgb;
    vec3 b = texture2D(bloom, v_uv).rgb;
    c = c + b * grade.x;
    c *= params.w;
    // Slight lift of the shadows towards the cool side keeps blacks rich.
    c += vec3(0.002, 0.003, 0.005);
    c = aces(c);
    float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
    c = mix(vec3(l), c, grade.y);
    vec2 q = v_uv - 0.5;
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
