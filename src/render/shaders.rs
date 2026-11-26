//! GLSL ES 1.00 shaders (WebGL-compatible).

pub const MESH_VS: &str = r#"#version 100
attribute vec3 in_pos;
attribute vec3 in_normal;
attribute vec2 in_uv;
attribute vec4 in_tint;
attribute vec4 in_misc;
uniform mat4 view_proj;
uniform mat4 bones[16];
varying highp vec3 v_pos;
varying vec3 v_normal;
varying highp vec2 v_uv;
varying vec4 v_tint;
varying vec3 v_misc;
void main() {
    mat4 b = bones[int(in_misc.w + 0.5)];
    vec4 wp = b * vec4(in_pos, 1.0);
    v_pos = wp.xyz;
    v_normal = mat3(b[0].xyz, b[1].xyz, b[2].xyz) * in_normal;
    v_uv = in_uv;
    v_tint = in_tint;
    v_misc = in_misc.xyz;
    gl_Position = view_proj * wp;
}
"#;

pub const MESH_FS: &str = r#"#version 100
precision highp float;
varying highp vec3 v_pos;
varying vec3 v_normal;
varying highp vec2 v_uv;
varying vec4 v_tint;
varying vec3 v_misc;
uniform sampler2D albedo_tex;
uniform sampler2D surface_tex;
uniform vec4 light_pos;
uniform vec4 light_color;
uniform vec4 sky_a;
uniform vec4 sky_b;
uniform vec4 sky_axis;
uniform vec4 params;

const float PI = 3.14159265;

vec3 env(vec3 d) {
    float k = dot(d, sky_axis.xyz) * 0.5 + 0.5;
    return mix(sky_b.rgb, sky_a.rgb, k) * 1.1 + vec3(0.05, 0.055, 0.07);
}

vec3 aces(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

void main() {
    // Pixel-exact lookup inside this material's 32x32 tile.
    vec2 t = mod(floor(v_uv), 32.0);
    vec2 uv = (v_misc.xy + t + 0.5) / params.x;
    vec4 A = texture2D(albedo_tex, uv);
    vec4 S = texture2D(surface_tex, uv);

    vec3 albedo = pow(A.rgb * v_tint.rgb, vec3(2.2));
    float rough = clamp(mix(S.r, 0.07, v_tint.a), 0.045, 1.0);
    float metal = S.g;
    float ao = S.b;

    vec3 N = normalize(v_normal);
    vec3 V = normalize(-v_pos);
    vec3 L = normalize(light_pos.xyz - v_pos);
    vec3 H = normalize(L + V);
    float NdL = max(dot(N, L), 0.0);
    float NdV = max(dot(N, V), 0.001);
    float NdH = max(dot(N, H), 0.0);
    float HdV = max(dot(H, V), 0.0);

    // Cook-Torrance: GGX distribution, Smith-Schlick geometry, Schlick Fresnel.
    float a = rough * rough;
    float a2 = a * a;
    float dd = NdH * NdH * (a2 - 1.0) + 1.0;
    float D = a2 / (PI * dd * dd);
    float k = (rough + 1.0) * (rough + 1.0) / 8.0;
    float G = (NdV / (NdV * (1.0 - k) + k)) * (NdL / (NdL * (1.0 - k) + k));
    vec3 F0 = mix(vec3(0.04), albedo, metal);
    vec3 F = F0 + (1.0 - F0) * pow(1.0 - HdV, 5.0);
    vec3 spec = D * G * F / (4.0 * NdV * NdL + 0.0001);
    vec3 kd = (1.0 - F) * (1.0 - metal);
    vec3 direct = (kd * albedo / PI + spec) * light_color.rgb * NdL;

    // A soft fill from the nebula's bright side keeps the night side legible.
    vec3 Lf = normalize(sky_axis.xyz);
    float NdLf = max(dot(N, Lf), 0.0);
    vec3 Hf = normalize(Lf + V);
    float Df = a2 / (PI * pow(max(dot(N, Hf), 0.0) * max(dot(N, Hf), 0.0) * (a2 - 1.0) + 1.0, 2.0));
    direct += (kd * albedo / PI + Df * F0 * 0.25) * (sky_a.rgb * 1.5 + 0.08) * NdLf;

    // Image-based-ish ambient from the nebula gradient.
    vec3 R = reflect(-V, N);
    vec3 Fr = F0 + (max(vec3(1.0 - rough), F0) - F0) * pow(1.0 - NdV, 5.0);
    vec3 blurry = (sky_a.rgb + sky_b.rgb) * 0.55 + vec3(0.05);
    vec3 envs = mix(env(R), blurry, rough);
    vec3 ambient = (kd * albedo * env(N) + Fr * envs) * ao;

    vec3 emit = albedo * A.a * v_misc.z;
    vec3 c = (direct + ambient) * params.z + emit;
    gl_FragColor = vec4(pow(aces(c), vec3(1.0 / 2.2)), 1.0);
}
"#;

pub const SKY_VS: &str = r#"#version 100
attribute vec2 in_pos;
uniform mat4 inv_view_proj;
varying vec3 v_dir;
void main() {
    vec4 p = inv_view_proj * vec4(in_pos, 1.0, 1.0);
    v_dir = p.xyz / p.w;
    gl_Position = vec4(in_pos, 0.9999, 1.0);
}
"#;

pub const SKY_FS: &str = r#"#version 100
precision highp float;
varying vec3 v_dir;
uniform mat4 inv_view_proj;
uniform vec4 sky_a;
uniform vec4 sky_b;
uniform vec4 sky_axis;
uniform vec4 sun_dir;
uniform vec4 sun_color;

float hash(vec3 p) {
    p = fract(p * 0.3183099 + 0.1);
    p *= 17.0;
    return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}
float noise(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(mix(hash(i), hash(i + vec3(1,0,0)), f.x), mix(hash(i + vec3(0,1,0)), hash(i + vec3(1,1,0)), f.x), f.y),
               mix(mix(hash(i + vec3(0,0,1)), hash(i + vec3(1,0,1)), f.x), mix(hash(i + vec3(0,1,1)), hash(i + vec3(1,1,1)), f.x), f.y), f.z);
}
float fbm(vec3 p) {
    float s = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++) { s += a * noise(p); p *= 2.03; a *= 0.5; }
    return s;
}
void main() {
    vec3 d = normalize(v_dir);
    float seed = sky_axis.w;
    float band = exp(-pow(dot(d, sky_axis.xyz) * 2.4, 2.0));
    float n = fbm(d * 2.2 + seed);
    float m = fbm(d * 4.5 - seed * 0.7);
    float dust = smoothstep(0.45, 0.8, fbm(d * 6.0 + 3.0));
    vec3 neb = mix(sky_b.rgb, sky_a.rgb, smoothstep(0.3, 0.7, m));
    vec3 col = neb * (pow(n, 2.5) * 1.8 * (0.35 + band) + 0.06);
    col *= 1.0 - dust * 0.6 * band;
    // Stars: one lit cell per lattice site, brighter along the galactic band.
    vec3 cell = floor(d * 380.0);
    float h = hash(cell);
    float density = 0.996 - band * 0.006;
    float star = step(density, h) * (0.3 + 0.7 * hash(cell + 7.7));
    vec3 tint = mix(vec3(1.0, 0.8, 0.6), vec3(0.7, 0.85, 1.0), hash(cell + 3.3));
    col += star * tint * 1.4;
    // Sun haze.
    float sd = max(dot(d, sun_dir.xyz), 0.0);
    col += sun_color.rgb * (pow(sd, 600.0) * 2.0 + pow(sd, 20.0) * 0.06);
    gl_FragColor = vec4(col, 1.0);
}
"#;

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
    float a = max(1.0 - r, 0.0);
    // Banded falloff: a pixel-art halo rather than a smooth gradient.
    a = floor(a * a * 4.0) / 4.0;
    float core = step(r, 0.2) * 0.8;
    gl_FragColor = vec4(v_color.rgb * (a + core) * v_color.a, 1.0);
}
"#;

pub const BLIT_VS: &str = r#"#version 100
attribute vec2 in_pos;
varying vec2 v_uv;
void main() {
    v_uv = in_pos * 0.5 + 0.5;
    gl_Position = vec4(in_pos, 0.0, 1.0);
}
"#;

pub const BLIT_FS: &str = r#"#version 100
precision mediump float;
varying vec2 v_uv;
uniform sampler2D tex;
void main() {
    gl_FragColor = vec4(texture2D(tex, v_uv).rgb, 1.0);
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
