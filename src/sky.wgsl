// A ball of sky 39 px across in a 72 px square. The room around it is for its glow and rings.
// Off, a cloud covers it at night. The cloud parts and leaves inside the ball as the day comes.

// The outline of the ball while it is off. 0.048 is one pixel of the 44 px sky. To change it, copy
// a line:             WIDTH  SOFT  STRENGTH  COLOUR            LEAN  GLOW
//   no outline        0.0    0.0   0.0       any               0.0   0.34
//   thin and soft     0.03   0.10  0.55      0.66, 0.74, 1.0   0.0   0.34
//   bright thin ring  0.075  0.0   1.0       0.93, 0.95, 1.0   0.0   0.62
//   thick border      0.135  0.0   1.0       0.93, 0.95, 1.0   0.0   0.34
//   lit from below    0.13   0.03  1.0       0.74, 0.90, 1.0   1.0   0.40
const RIM_WIDTH: f32 = 0.075;
// How far it blurs into the ball.
const RIM_SOFT: f32 = 0.0;
const RIM_STRENGTH: f32 = 1.0;
const RIM_COLOUR: vec3<f32> = vec3<f32>(0.93, 0.95, 1.0);
// 0 is the same all round. 1 is lit from below, where the day comes up.
const RIM_LEAN: f32 = 0.0;
// The light around the ball, for dark screens.
const RIM_GLOW: f32 = 0.62;

// How big the cloud is. At 1.0 it would touch the edge of the ball on both sides.
const CLOUD_SIZE: f32 = 0.62;

fn hash2(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q += vec2<f32>(dot(q, q + 45.32));
    return fract(q.x * q.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), f.x),
               mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + 1.0), f.x), f.y);
}

fn cloud(p: vec2<f32>) -> f32 {
    var q = p;
    var a = 0.5;
    var s = 0.0;
    for (var i = 0; i < 5; i++) {
        s += a * noise(q);
        q = mat2x2<f32>(1.6, 1.2, -1.2, 1.6) * q;
        a *= 0.5;
    }
    return s;
}

// One colour for each state: listening, working, waiting, muted.
fn palette(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>, d: vec3<f32>) -> vec3<f32> {
    let m = u_rune.params[0];
    return a * m.x + b * m.y + c * m.z + d * m.w;
}

fn shade(lo: vec3<f32>, mi: vec3<f32>, hi: vec3<f32>, y: f32) -> vec3<f32> {
    return mix(mix(lo, mi, smoothstep(0.0, 0.48, y)), hi, smoothstep(0.42, 1.0, y));
}

// A puff of cloud: how far outside it p is, and how high up on it, 0 to 1.
fn puff(p: vec2<f32>, at: vec2<f32>, size: f32) -> vec2<f32> {
    return vec2<f32>(length(p - at) - size, (p.y - at.y) / size * 0.5 + 0.5);
}

fn join(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let h = max(0.10 - abs(a.x - b.x), 0.0) / 0.10;
    return vec2<f32>(min(a.x, b.x) - h * h * 0.025, mix(b.y, a.y, smoothstep(-0.09, 0.09, b.x - a.x)));
}

fn flat_below(a: vec2<f32>, y: f32) -> vec2<f32> {
    let h = max(0.16 - abs(a.x + y + 0.56), 0.0) / 0.16;
    return vec2<f32>(max(a.x, -(y + 0.56)) + h * h * 0.04, a.y);
}

// The cloud over an off sky, in two halves that part as `go` runs from 0 to 1.
fn cover_cloud(p: vec2<f32>, go: f32) -> vec2<f32> {
    let q = (p + vec2<f32>(0.0, 0.01)) / CLOUD_SIZE;
    let away = 2.15 / CLOUD_SIZE * pow(go, 1.4);
    let l = q + vec2<f32>(1.0, 0.10) * away;
    let r = q - vec2<f32>(1.0, 0.04) * away;
    let left = join(join(puff(l, vec2<f32>(-0.60, -0.24), 0.36), puff(l, vec2<f32>(-0.16, 0.10), 0.52)), puff(l, vec2<f32>(-0.12, -0.34), 0.34));
    let right = join(join(puff(r, vec2<f32>(0.66, -0.27), 0.32), puff(r, vec2<f32>(0.38, 0.0), 0.40)), puff(r, vec2<f32>(0.26, -0.36), 0.30));
    let both = join(flat_below(left, l.y), flat_below(right, r.y));
    return vec2<f32>(both.x * CLOUD_SIZE, both.y);
}

@fragment
fn fs_main(input: RuneShaderIn) -> @location(0) vec4<f32> {
    let t = rune_param(4u);
    let voice = rune_param(5u);
    let dark = rune_param(6u);
    let speech = rune_param(7u);
    let ring = rune_param(8u);
    let swell = rune_param(9u);

    let p = (input.uv * 2.0 - 1.0) * vec2<f32>(1.7345, -1.7345);
    let r = length(p);
    if (r > 1.73) { return vec4<f32>(0.0); }

    // Day comes up from the horizon, so half way there is night above a light edge.
    let night = clamp(dark * 2.0 - 0.5 + p.y * 0.5, 0.0, 1.0);
    let day = 1.0 - dark;
    let loud = max(voice, speech * 0.7);
    var e = 0.94;
    if (loud * swell * day > 0.001) {
        let around = cloud(p / max(r, 0.001) * 1.5 + vec2<f32>(t * 1.6, -t * 1.1));
        e += loud * swell * day * (0.05 + 0.20 * around);
    }
    // Half a pixel and a bit, on any screen.
    let aa = 2.2 / u_rune.pixel_size.x;
    let body = 1.0 - smoothstep(e - aa, e + aa, r);

    let lo = mix(palette(vec3<f32>(0.80, 0.94, 1.0), vec3<f32>(1.0, 0.70, 0.42), vec3<f32>(1.0, 0.93, 0.70), vec3<f32>(0.52, 0.58, 0.67)), vec3<f32>(0.20, 0.25, 0.58), night);
    var c = vec3<f32>(0.0);
    let mi = mix(palette(vec3<f32>(0.30, 0.66, 0.99), vec3<f32>(0.82, 0.33, 0.50), vec3<f32>(1.0, 0.66, 0.26), vec3<f32>(0.34, 0.40, 0.50)), vec3<f32>(0.11, 0.14, 0.40), night);
    if (body > 0.0) {
        let hi = mix(palette(vec3<f32>(0.07, 0.33, 0.86), vec3<f32>(0.20, 0.13, 0.45), vec3<f32>(0.93, 0.42, 0.20), vec3<f32>(0.20, 0.25, 0.34)), vec3<f32>(0.05, 0.07, 0.24), night);
        let z = sqrt(max(0.0, 1.0 - r * r / (e * e)));
        let s = p * (1.0 - 0.28 * z);
        let y = s.y * 0.5 + 0.5;
        c = shade(lo, mi, hi, y);
        let cl = cloud(vec2<f32>(s.x * 1.5 + t * 0.55, s.y * 2.7 - t * 0.05) + cloud(s * 1.7 + t * 0.2) * 0.9);
        let lift = 0.12 * voice;
        let cover = smoothstep(0.50 - lift, 0.78 - lift, cl + (0.42 - y) * 0.42);
        c = mix(c, mix(vec3<f32>(1.0), lo, 0.25), cover * 0.86 * (1.0 - night));
        let sun = s - vec2<f32>(0.3, 0.38);
        c += vec3<f32>(1.0, 0.97, 0.9) * exp(-14.0 * dot(sun, sun)) * (0.18 + 0.5 * rune_param(2u)) * day;
        c *= 0.80 + 0.27 * z;
        c += vec3<f32>((0.34 - 0.28 * night) * pow(max(0.0, 1.0 - length(p - vec2<f32>(-0.34, 0.46)) * 1.45), 2.0));
        if (dark > 0.0) {
            // The square root gives the cloud longer to leave than the night has to go.
            let go = 1.0 - sqrt(dark);
            let there = 1.0 - smoothstep(0.55, 0.92, go);
            let shade = cover_cloud(p + vec2<f32>(0.0, 0.09), go).x;
            c *= 1.0 - 0.45 * there * smoothstep(0.16, -0.06, shade);
            let cl = cover_cloud(p, go);
            var white = mix(vec3<f32>(0.60, 0.67, 0.97), vec3<f32>(0.86, 0.90, 1.0), smoothstep(0.05, 0.50, cl.y));
            white = mix(white, vec3<f32>(1.0), smoothstep(0.45, 0.80, cl.y));
            c = mix(c, white, there * smoothstep(aa, -aa, cl.x));
            // The outline thins and takes the day's own colour as it fades, so it never pops off.
            let below = smoothstep(0.10, 1.0, 0.5 - 0.5 * p.y / max(r, 0.001));
            let side = mix(1.0, below, RIM_LEAN);
            let width = RIM_WIDTH * side * (0.4 + 0.6 * dark);
            let rim = smoothstep(e - width - RIM_SOFT - aa, e - width + aa, r);
            c = mix(c, mix(lo, RIM_COLOUR, dark), rim * RIM_STRENGTH * mix(0.25, 1.0, side) * dark);
        }
        c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    }

    let out = max(0.0, r - e);
    let glow = exp(-out * (6.5 - 3.0 * loud)) * (0.10 + 0.75 * loud) * day * (1.0 - smoothstep(1.45, 1.72, r));
    // Below zero there is no ring on its way out.
    var wave = 0.0;
    if (ring >= 0.0) {
        wave = day * smoothstep(0.085, 0.02, abs(out - 0.08 - 0.46 * ring)) * (1.0 - ring * ring) * 0.85;
    }
    let halo = clamp(glow + wave, 0.0, 1.0) * (1.0 - body);
    // Off, it has to be found on any screen: light around it for a dark one, and a soft shadow
    // for a light one.
    let shine = dark * RIM_GLOW * exp(-out * 5.0) * (1.0 - smoothstep(0.45, 0.70, out)) * (1.0 - body);
    let under = max(0.0, length(p + vec2<f32>(0.0, 0.10)) - e);
    let shadow = dark * 0.42 * exp(-under * 5.5) * (1.0 - smoothstep(0.45, 0.68, under)) * (1.0 - body);
    let lit = body + halo + shine;
    let alpha = lit + shadow * (1.0 - lit);
    let light = c * body + mix(lo, mi, 0.55) * halo + vec3<f32>(0.72, 0.80, 1.0) * shine;
    return rune_from_srgb(vec4<f32>(light / max(alpha, 0.0001), alpha));
}
