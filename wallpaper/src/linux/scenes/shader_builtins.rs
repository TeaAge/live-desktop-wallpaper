//! The built-in shader wallpapers (Mandelbrot zoom, sky by time of day, aurora, plasma): the
//! HLSL of the Windows `scenes/shader.rs` in GLSL. Change both together.
//!
//! Where HLSL leaves something to the compiler that GLSL calls undefined (`pow` of a negative
//! number, `smoothstep` with its edges the other way round) it is written out.

pub const PLASMA: &str = r#"
void mainImage(out vec4 o, in vec2 fc) {
    vec2 p = fc / iResolution.y * 3.0;
    float t = iTime * 0.15;
    float v = sin(p.x + t) + sin((p.y + t) * 0.7) + sin((p.x + p.y + t) * 0.5);
    v += sin(length(p - vec2(2.0 + sin(t), 1.5 + cos(t * 1.3))) * 1.5);
    vec3 c = 0.5 + 0.5 * cos(v * 1.2 + vec3(0.0, 2.1, 4.2) + t);
    o = vec4(c * 0.55, 1.0);
}
"#;

pub const MANDELBROT: &str = r#"
// An endless zoom around a Misiurewicz point, computed by perturbation from its orbit (see the
// Windows shader for why it loops without a seam).
const int PRE = 24;
const int PERIOD = 3;
const int LEN = 27;
const vec2 REF[27] = vec2[27](
    vec2(0.000000000, 0.000000000), vec2(-0.748915055, 0.136206354), vec2(-0.206593466, -0.067807624),
    vec2(-0.710832068, 0.164223578), vec2(-0.270602209, -0.097264418), vec2(-0.685149866, 0.188846286),
    vec2(-0.315147635, -0.122569662), vec2(-0.664620345, 0.213461432), vec2(-0.352760635, -0.147535267),
    vec2(-0.646241644, 0.240295623), vec2(-0.389028779, -0.174371723), vec2(-0.627977162, 0.271877591),
    vec2(-0.428477163, -0.205259482), vec2(-0.607453830, 0.312104355), vec2(-0.477324027, -0.242971618),
    vec2(-0.580112035, 0.368158737), vec2(-0.547925937, -0.290940274), vec2(-0.533338466, 0.455033798),
    vec2(-0.671520894, -0.349167702), vec2(-0.419892828, 0.605153168), vec2(-0.938815425, -0.371992596),
    vec2(-0.005919145, 0.834671129), vec2(-1.445555912, 0.126325275), vec2(1.324758764, -0.229014141),
    vec2(0.953623250, -0.470570627), vec2(-0.060954467, -0.761287827), vec2(-1.324758764, 0.229014141)
);
const float LOOP = 20.0;           // seconds per repeat (the time comes in wrapped to 240 s)
const float LAM_LOG = 2.167324538; // ln |lambda|
const float LAM_ARG = 0.861320412; // arg lambda
const float DEPTH = 1e-6;          // height of the view at the start of a repeat
const int MAX_IT = 600;

vec2 cmul(vec2 a, vec2 b) { return vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x); }

// One pixel at loop position u (0..1).
vec3 shade(vec2 fc, float u) {
    float height = DEPTH * exp(-u * LAM_LOG);
    float turn = -u * LAM_ARG;
    vec2 p = (fc - 0.5 * iResolution.xy) / iResolution.y;
    vec2 dc = cmul(p, vec2(cos(turn), sin(turn))) * height;
    vec2 d = vec2(0.0);
    vec2 dz = vec2(0.0);
    vec2 zf = vec2(0.0);
    int m = 0;
    int i;
    for (i = 0; i < MAX_IT; i++) {
        vec2 Z = REF[m];
        zf = Z + d;
        dz = 2.0 * cmul(zf, dz) + vec2(1.0, 0.0);
        d = 2.0 * cmul(Z, d) + cmul(d, d) + dc;
        m++;
        if (m >= LEN) m = PRE;
        zf = REF[m] + d;
        float r2 = dot(zf, zf);
        if (r2 > 256.0) break;
        if (r2 < dot(d, d)) { d = zf; m = 0; }
    }
    if (i >= MAX_IT) return vec3(0.0);
    float r2 = dot(zf, zf);
    float r = sqrt(r2);
    float sm = float(i + 1) - log2(log2(r2));
    float pixel = height / iResolution.y;
    float dist = 0.5 * r * log(r) / max(length(dz), 1e-30);
    float q = log2(max(dist / pixel, 1e-6));
    float ph = 3.0 + q * 0.45 + 0.9 * sin(6.2831853 * sm / float(PERIOD));
    vec3 col = 0.5 + 0.5 * cos(ph + vec3(0.0, 0.6, 1.0));
    // Black closer than half a pixel, full colour from three pixels away.
    return col * smoothstep(0.5, 3.0, dist / pixel);
}

void mainImage(out vec4 o, in vec2 fc) {
    float u = fract(iTime / LOOP);
    vec3 col = shade(fc, u);
    // One more sample where neighbours differ a lot, against shimmering filaments.
    vec3 dd = fwidth(col);
    if (max(dd.r, max(dd.g, dd.b)) > 0.25) {
        col = 0.5 * (col + shade(fc + vec2(0.5, 0.5), u));
    }
    float fade = clamp(float(iFrame) / 60.0, 0.0, 1.0);
    o = vec4(col * fade, 1.0);
}
"#;

pub const AURORA: &str = r#"
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}
float fbm(vec2 p) { float v = 0.0, a = 0.5; for (int k = 0; k < 5; k++) { v += a * noise(p); p *= 2.03; a *= 0.5; } return v; }
void mainImage(out vec4 o, in vec2 fc) {
    vec2 uv = fc / iResolution.xy;
    float t = iTime * 0.04;
    vec3 sky = mix(vec3(0.01, 0.02, 0.05), vec3(0.02, 0.05, 0.10), uv.y);
    // Stars.
    vec2 g = floor(fc / 3.0);
    float s = hash(g);
    sky += step(0.9985, s) * (0.5 + 0.5 * sin(iTime * 2.0 + s * 100.0)) * 0.8;
    // Curtains: bands bent by noise, rising rays.
    vec3 col = vec3(0.0);
    for (int k = 0; k < 3; k++) {
        float fk = float(k);
        float x = uv.x * (1.5 + fk * 0.4) + t * (1.0 + fk * 0.3);
        float band = 0.55 + 0.12 * fk + 0.15 * (fbm(vec2(x, t + fk)) - 0.5);
        float d = uv.y - band;
        float rays = fbm(vec2(uv.x * 40.0 + fk * 7.0, t * 3.0));
        float glow = exp(-abs(d) * 18.0) * smoothstep(-0.25, 0.0, d) * (0.4 + rays);
        vec3 c = mix(vec3(0.1, 1.0, 0.5), vec3(0.5, 0.2, 1.0), clamp(d * 6.0 + 0.4 + fk * 0.2, 0.0, 1.0));
        col += c * glow * (0.55 - fk * 0.12);
    }
    float horizon = 1.0 - smoothstep(0.0, 0.12, uv.y);
    vec3 outc = sky + col;
    outc = mix(outc, vec3(0.0, 0.0, 0.01), horizon);
    o = vec4(outc, 1.0);
}
"#;

pub const SKY: &str = r#"
// iSun: x = elevation, y = azimuth (radians), z = day fraction, w = latitude.
uniform vec4 iSun;
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}
float fbm(vec2 p) { float v = 0.0, a = 0.5; for (int k = 0; k < 5; k++) { v += a * noise(p); p *= 2.0; a *= 0.5; } return v; }
void mainImage(out vec4 o, in vec2 fc) {
    vec2 uv = fc / iResolution.xy;
    float aspect = iResolution.x / iResolution.y;
    float el = iSun.x;                       // radians above the horizon
    float day = smoothstep(-0.10, 0.15, el);  // night 0 .. day 1
    float low = el / 0.12;
    float dusk = exp(-low * low);             // around sunrise and sunset
    // Sun on screen: azimuth maps to x (south in the middle), elevation to y.
    float az = iSun.y;
    float sx = 0.5 + 0.5 * sin(az) * 0.9;
    float sy = 0.18 + el / 1.4;
    vec2 sp = vec2(sx * aspect, sy);
    vec2 p = vec2(uv.x * aspect, uv.y);
    float ds = length(p - sp);
    vec3 zenith = mix(vec3(0.01, 0.015, 0.04), vec3(0.16, 0.38, 0.78), day);
    vec3 horizon = mix(vec3(0.03, 0.04, 0.08), vec3(0.62, 0.78, 0.95), day);
    horizon = mix(horizon, vec3(1.0, 0.45, 0.18), dusk * 0.85);
    float h = pow(clamp(1.0 - uv.y, 0.0, 1.0), 2.2);
    vec3 col = mix(zenith, horizon, h);
    // Sun disk and glow.
    col += vec3(1.0, 0.85, 0.6) * (exp(-ds * 9.0) * 0.6 * (day + dusk));
    col += vec3(1.0, 0.95, 0.85) * (1.0 - smoothstep(0.018, 0.025, ds)) * step(-0.05, el);
    // Stars at night.
    vec2 g = floor(fc / 2.5);
    float s = hash(g);
    col += (1.0 - day) * step(0.9975, s) * (0.6 + 0.4 * sin(iTime * 1.5 + s * 50.0)) * smoothstep(0.1, 0.5, uv.y);
    // Drifting clouds, lit by the sun.
    float c = fbm(vec2(p.x * 2.0 + iTime * 0.006, p.y * 4.0));
    float cloud = smoothstep(0.55, 0.85, c) * smoothstep(0.2, 0.6, uv.y);
    vec3 lit = mix(vec3(0.08, 0.08, 0.12), mix(vec3(1.0, 0.98, 0.95), vec3(1.0, 0.55, 0.35), dusk), max(day, dusk * 0.8));
    col = mix(col, lit, cloud * 0.75);
    // Hills.
    float hill = 0.12 + 0.04 * sin(uv.x * 6.0 + 1.3) + 0.025 * sin(uv.x * 17.0);
    vec3 land = mix(vec3(0.01, 0.015, 0.02), vec3(0.10, 0.22, 0.10), day) + dusk * vec3(0.08, 0.03, 0.0);
    col = mix(col, land, 1.0 - smoothstep(hill - 0.002, hill + 0.002, uv.y));
    o = vec4(col, 1.0);
}
"#;
