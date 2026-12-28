// Liquid glass, black and white. All sizes are in physical pixels.

struct Globals {
    size: vec2f,
    time: f32,
    light: f32,   // 0 = dark theme, 1 = light theme, in between while switching
    mouse: vec2f,
    scale: f32,
    pad: f32,
    // How far the folds have moved, worked out by the processor: in long sessions 32 bits of the
    // clock itself are too coarse here and drew lines across the picture.
    drift: vec4f,
    look: vec4f,  // background: 0 silk, 1 flat, 2 gradient; picture dimming; its level of detail
    fit: vec4f,   // part of the picture that is seen; brightness of the background; its softness
    // Own colours, on when look.w is 1: base and silk in the dark theme, then in the light one.
    tones: array<vec4f, 4>,
    // The look of the glass, see `skin.rs`.
    glass: vec4f, // width of the edge in points; level 0 to 2; parting of colours; 1 for the old glass
    lamp: vec4f,  // direction to the light; brightness; the thin line along the rim
    haze: vec4f,  // share of the blurred picture; strength of the shadow
    hand: vec4f,  // the light around the pointer: its colour, and how far it reaches
    edge: array<vec4f, 33>, // from the rim inwards: shift, its change, lean of the surface, frost
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var samp: sampler;
@group(1) @binding(1) var tex_a: texture_2d<f32>;   // sharp picture below, or the source of a copy
@group(1) @binding(2) var tex_b: texture_2d<f32>;   // blurred picture below
@group(1) @binding(3) var atlas: texture_2d<f32>;   // letters
@group(1) @binding(4) var image: texture_2d<f32>;   // a picture drawn by the processor
@group(1) @binding(5) var tex_m: texture_2d<f32>;   // the picture below, a little blurred

// ---------- full-screen passes ----------

struct Full { @builtin(position) pos: vec4f, @location(0) uv: vec2f };
@vertex fn vs_full(@builtin(vertex_index) i: u32) -> Full {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Full(vec4f(p * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), p);
}

fn hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    // The pattern repeats after 64 steps, and so does the drift.
    let a = i - 64.0 * floor(i / 64.0);
    let b = i + 1.0 - 64.0 * floor((i + 1.0) / 64.0);
    return mix(mix(hash(a), hash(vec2f(b.x, a.y)), u.x),
               mix(hash(vec2f(a.x, b.y)), hash(b), u.x), u.y);
}
fn folds(p0: vec2f) -> f32 {
    // Cloth-like folds: smooth noise pushed around by slower smooth noise.
    var p = p0;
    let a = vec2f(noise(p * 0.8 + vec2f(0.0, g.drift.x)), noise(p * 0.8 + vec2f(5.2, -g.drift.y)));
    p += (a - 0.5) * 2.6;
    let b = vec2f(noise(p * 0.9 + vec2f(1.7, 9.2) + g.drift.z), noise(p * 0.9 + vec2f(8.3, 2.8) - g.drift.w));
    p += (b - 0.5) * 1.8;
    return noise(p * 0.75 + vec2f(g.pad, 0.0));
}

// The person's colours instead of black and white: how bright a place was says how much of the
// silk colour lies on the base.
fn paint(dark: f32, white: f32) -> vec4f {
    let night = mix(g.tones[0].rgb, g.tones[1].rgb, clamp((dark - 0.022) * 1.3, 0.0, 1.0));
    let day = mix(g.tones[2].rgb, g.tones[3].rgb, clamp((1.0 - white) / 0.42, 0.0, 1.0));
    return vec4f(mix(night, day, g.light), 1.0);
}

@fragment fn fs_background(v: Full) -> @location(0) vec4f {
    if (g.look.x == 1.0) {
        if (g.look.w == 1.0) { return paint(0.022, 1.0); }
        return vec4f(vec3f(mix(0.055, 0.93, g.light)), 1.0);
    }
    if (g.look.x == 2.0) {
        let across = smoothstep(0.0, 1.0, v.uv.x * 0.45 + v.uv.y * 0.55);
        let lamp = 1.0 - smoothstep(0.0, 0.9, distance(v.uv, vec2f(0.8, 0.15)));
        let dark = 0.02 + 0.10 * across + 0.09 * lamp;
        let white = 0.82 + 0.10 * (1.0 - across) + 0.08 * lamp;
        // Own colours need a wider sweep to show both.
        if (g.look.w == 1.0) { return paint(dark * 3.0, 1.0 - (1.0 - white) * 2.0); }
        return vec4f(vec3f(mix(dark, white, g.light)), 1.0);
    }
    let asp = g.size.x / g.size.y;
    let p = vec2f(v.uv.x * asp, v.uv.y) * 1.55;
    let e = 0.012;
    // The height here, a step to the right and a step down. A loop on purpose: written out three
    // times the folds took the graphics compiler twice as long, and the window waited for it.
    var f = array<f32, 3>();
    for (var i = 0; i < 3; i++) {
        f[i] = folds(p + vec2f(f32(i == 1), f32(i == 2)) * e);
    }
    let h = f[0];
    let dx = f[1] - h;
    let dy = f[2] - h;
    let n = normalize(vec3f(-dx / e * 1.05, -dy / e * 1.05, 1.0));
    let l1 = max(dot(n, normalize(vec3f(-0.55, -0.75, 0.5))), 0.0);
    let l2 = max(dot(n, normalize(vec3f(0.85, 0.35, 0.35))), 0.0);
    let silk = pow(l1, 3.0) * 0.85 + pow(l2, 7.0) * 0.55;
    let edge = smoothstep(1.25, 0.25, distance(v.uv, vec2f(0.62, 0.42)));
    // Thin threads of light run along the folds.
    let steep = length(vec2f(dx, dy)) / e;
    let thread = exp(-pow((h - 0.50) / (0.010 + 0.012 * steep), 2.0)) * 0.5
        + exp(-pow((h - 0.63) / (0.006 + 0.010 * steep), 2.0)) * 0.35;
    let dark = 0.022 + (silk * 0.80 + thread * smoothstep(0.15, 1.1, steep) * 0.55) * mix(0.45, 1.0, edge);
    let white = 1.0 - (1.0 - pow(clamp(l1 * 0.75 + 0.42, 0.0, 1.0), 1.4)) * 0.42 * mix(0.6, 1.0, edge);
    if (g.look.w == 1.0) { return paint(dark / (1.0 + dark * 0.35), white); }
    let c = mix(dark / (1.0 + dark * 0.35), white, g.light);
    return vec4f(vec3f(c), 1.0);
}

// The background is drawn small and enlarged here. The grain that hides steps in the soft gradients
// belongs to the screen, not to the small picture, and it stands still.
@fragment fn fs_silk(v: Full) -> @location(0) vec4f {
    let c = bright(textureSampleLevel(tex_a, samp, v.uv, 0.0).rgb);
    return vec4f(c + (hash(v.pos.xy) - 0.5) / 255.0, 1.0);
}
// Brighter or darker, as the person likes it: the dark theme changes its light, the light theme its
// shade, so that the letters on either stay readable.
fn bright(c: vec3f) -> vec3f {
    return clamp(mix(c * g.fit.z, 1.0 - (1.0 - c) * (2.0 - g.fit.z), g.light), vec3f(0.0), vec3f(1.0));
}
// The silk made softer, in one pass over its small picture: looks on a spiral, near ones weigh more.
@fragment fn fs_soften(v: Full) -> @location(0) vec4f {
    let far = g.fit.w * 0.09 * vec2f(g.size.y / g.size.x, 1.0);
    var sum = textureSampleLevel(tex_a, samp, v.uv, 0.0).rgb;
    var all = 1.0;
    for (var i = 1; i <= 28; i++) {
        let k = sqrt(f32(i) / 28.0);
        let turn = f32(i) * 2.39996;
        let weight = exp(-2.2 * k * k);
        sum += textureSampleLevel(tex_a, samp, v.uv + vec2f(cos(turn), sin(turn)) * k * far, 0.0).rgb * weight;
        all += weight;
    }
    return vec4f(sum / all, 1.0);
}
// The person's own picture, cut to the window. Blur is a smaller copy of it, read in nine places
// so that its large pixels do not show.
@fragment fn fs_photo(v: Full) -> @location(0) vec4f {
    let uv = 0.5 + (v.uv - 0.5) * g.fit.xy;
    let lod = g.look.z;
    var c = vec3f(0.0);
    if (lod < 1.0) {
        c = textureSampleLevel(tex_a, samp, uv, lod).rgb;
    } else {
        let near = lod - 1.0;
        let step = exp2(near) / vec2f(textureDimensions(tex_a));
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let weight = f32((2 - abs(x)) * (2 - abs(y))) / 16.0;
                c += textureSampleLevel(tex_a, samp, uv + vec2f(f32(x), f32(y)) * step, near).rgb * weight;
            }
        }
    }
    c = bright(mix(c, vec3f(g.light), g.look.y));
    return vec4f(c + (hash(v.pos.xy) - 0.5) / 255.0, 1.0);
}
@fragment fn fs_copy(v: Full) -> @location(0) vec4f {
    return textureSampleLevel(tex_a, samp, v.uv, 0.0);
}
@fragment fn fs_down(v: Full) -> @location(0) vec4f {
    let h = 0.5 / vec2f(textureDimensions(tex_a));
    var s = textureSampleLevel(tex_a, samp, v.uv, 0.0) * 4.0;
    s += textureSampleLevel(tex_a, samp, v.uv - h * 2.0, 0.0);
    s += textureSampleLevel(tex_a, samp, v.uv + h * 2.0, 0.0);
    s += textureSampleLevel(tex_a, samp, v.uv + vec2f(h.x, -h.y) * 2.0, 0.0);
    s += textureSampleLevel(tex_a, samp, v.uv - vec2f(h.x, -h.y) * 2.0, 0.0);
    return s / 8.0;
}
@fragment fn fs_up(v: Full) -> @location(0) vec4f {
    let h = 0.5 / vec2f(textureDimensions(tex_a));
    var s = textureSampleLevel(tex_a, samp, v.uv + vec2f(-h.x * 2.0, 0.0), 0.0);
    s += textureSampleLevel(tex_a, samp, v.uv + vec2f(-h.x, h.y), 0.0) * 2.0;
    s += textureSampleLevel(tex_a, samp, v.uv + vec2f(0.0, h.y * 2.0), 0.0);
    s += textureSampleLevel(tex_a, samp, v.uv + vec2f(h.x, h.y), 0.0) * 2.0;
    s += textureSampleLevel(tex_a, samp, v.uv + vec2f(h.x * 2.0, 0.0), 0.0);
    s += textureSampleLevel(tex_a, samp, v.uv + vec2f(h.x, -h.y), 0.0) * 2.0;
    s += textureSampleLevel(tex_a, samp, v.uv + vec2f(0.0, -h.y * 2.0), 0.0);
    s += textureSampleLevel(tex_a, samp, v.uv + vec2f(-h.x, -h.y), 0.0) * 2.0;
    return s / 12.0;
}

// ---------- shapes ----------

struct Quad {
    @location(0) rect: vec4f,
    @location(1) clip: vec4f,
    @location(2) color: vec4f,
    @location(3) color2: vec4f, // glass: sizes of the two drops that flow into one, or zeros
    @location(4) a: vec4f,     // radius, border, softness, kind; glass: border is the glow under a finger, plus 2 if it carries no text
    @location(5) b: vec4f,     // glyph: uv; glass: bend, blur (2: frosted up to its rim, over letters), tint, rim
};
struct Frag {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) half_size: vec2f,
    @location(2) @interpolate(flat) clip: vec4f,
    @location(3) @interpolate(flat) color: vec4f,
    @location(4) @interpolate(flat) color2: vec4f,
    @location(5) @interpolate(flat) a: vec4f,
    @location(6) @interpolate(flat) b: vec4f,
    @location(7) uv: vec2f,
};

@vertex fn vs_quad(@builtin(vertex_index) i: u32, q: Quad) -> Frag {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    var grow = q.a.z + 1.5;
    if (q.a.w == 1.0) { grow = 0.0; }
    let p = q.rect.xy - grow + corner * (q.rect.zw + grow * 2.0);
    var o: Frag;
    o.pos = vec4f(p / g.size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    o.half_size = q.rect.zw * 0.5;
    o.p = p - q.rect.xy - o.half_size;
    o.clip = q.clip;
    o.color = q.color;
    o.color2 = q.color2;
    o.a = q.a;
    o.b = q.b;
    o.uv = mix(q.b.xy, q.b.zw, corner);
    return o;
}

// Rounded box with continuous corners, close to what Apple draws.
fn box(p: vec2f, h: vec2f, r0: f32) -> f32 {
    let r = min(r0, min(h.x, h.y));
    let q = abs(p) - h + r;
    let m = max(q, vec2f(0.0));
    // A full pill keeps true half circles at its ends.
    let k = select(2.35, 2.0, r0 >= min(h.x, h.y) - 0.5);
    let len = pow(pow(m.x, k) + pow(m.y, k) + 1e-6, 1.0 / k);
    return len + min(max(q.x, q.y), 0.0) - r;
}

// The same box with the way out of it: distance, and the direction in which it grows. The straight
// sides need no powers.
fn side(p: vec2f, h: vec2f, r0: f32) -> vec3f {
    let short = min(h.x, h.y);
    let r = min(r0, short);
    let q = abs(p) - h + r;
    let way = select(vec2f(-1.0), vec2f(1.0), p >= vec2f(0.0));
    if (min(q.x, q.y) <= 0.0) {
        let across = f32(q.x > q.y);
        return vec3f(max(q.x, q.y) - r, way * vec2f(across, 1.0 - across));
    }
    if (r0 >= short - 0.5) {
        let len = length(q);
        return vec3f(len - r, way * q / len);
    }
    // To the power of 2.35, as in `box`.
    let a = pow(q, vec2f(1.35));
    let sum = dot(a, q);
    let len = pow(sum, 1.0 / 2.35);
    let n = a * len / sum;
    let steep = length(n);
    // Divided by its steepness this is a true distance near the rim, and the rim is evenly smooth.
    return vec3f((len - r) / steep, way * n / steep);
}

// One pane, or two drops in opposite corners of the box that run together where they are near.
fn outline(v: Frag, p: vec2f, r0: f32) -> vec3f {
    if (v.color2.x <= 0.0) { return side(p, v.half_size, r0); }
    let one = v.color2.xy * 0.5;
    let two = v.color2.zw * 0.5;
    let a = side(p + v.half_size - one, one, r0);
    let b = side(p - v.half_size + two, two, r0);
    let k = min(one.y, two.y) * 1.1;
    let t = clamp(0.5 + 0.5 * (b.x - a.x) / k, 0.0, 1.0);
    // Drops that lie on each other are one drop, not a swollen one.
    let apart = clamp(length((v.half_size * 2.0 - v.color2.xy) / k), 0.0, 1.0);
    let n = mix(b.yz, a.yz, t);
    return vec3f(mix(b.x, a.x, t) - k * t * (1.0 - t) * apart, n / max(length(n), 1e-3));
}

// The glass itself: tinted, and never so bright or so dark that the letters on it get lost.
// `lens`: 0 in the flat middle, 1 at the rim. `read`: 1 where letters may stand, 0 where none do.
fn body(seen: vec3f, tint: vec3f, amount: f32, lens: f32, read: f32) -> vec3f {
    let fresh = 1.0 - g.glass.w;
    let c = seen * (1.0 + 0.22 * lens * fresh * (1.0 - g.light)) + 0.012 * fresh * (1.0 - g.light);
    let m = mix(c, tint, amount * (1.0 - 0.72 * lens * fresh));
    // Toward white and black alike: what is too near the colour of the letters is held back.
    let away = mix(m, 1.0 - m, g.light);
    let lum = dot(away, vec3f(0.2126, 0.7152, 0.0722));
    let over = max(lum - 0.30, 0.0);
    let held = (0.30 + 0.08 * (1.0 - exp(-over / 0.08))) / max(lum, 1e-3);
    let kept = away * mix(1.0, held, f32(over > 0.0) * read);
    return mix(kept, 1.0 - kept, g.light);
}

@fragment fn fs_quad(v: Frag) -> @location(0) vec4f {
    let s = v.pos.xy;
    let clip = min(min(s.x - v.clip.x, v.clip.z - s.x), min(s.y - v.clip.y, v.clip.w - s.y));
    let kind = v.a.w;
    // Scrolled content melts away at the edge; bars of a chart are cut sharply at the baseline.
    var fade = 14.0 * g.scale;
    if (kind == 0.0 && v.b.x > 0.5) { fade = 1.0; }
    let vis = clamp(clip / fade, 0.0, 1.0);
    if (vis <= 0.0) { discard; }
    let uv = s / g.size;

    if (kind == 1.0) {
        let cov = textureSampleLevel(atlas, samp, v.uv, 0.0).r;
        return vec4f(v.color.rgb, v.color.a * cov * vis);
    }
    // A line from one point to another, ends rounded; for charts.
    if (kind == 4.0) {
        let pa = v.p - v.b.xy;
        let ba = v.b.zw - v.b.xy;
        let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
        let cov = clamp(v.a.y + 0.5 - length(pa - ba * h), 0.0, 1.0);
        return vec4f(v.color.rgb, v.color.a * cov * vis);
    }
    let ty = clamp(v.p.y / (v.half_size.y * 2.0) + 0.5, 0.0, 1.0);
    let inside = v.half_size - abs(v.p);
    let in_by = min(inside.x, inside.y);
    let round_by = min(v.a.x, min(v.half_size.x, v.half_size.y));

    let grain = (hash(s) - 0.5) / 255.0;

    // Most of a large pane: nothing bends and no rim shines there. One look at the background.
    if (kind == 2.0 && v.color2.x <= 0.0 && in_by > max(round_by, g.glass.x * g.scale) + 2.0) {
        let frost = min(v.b.y, 1.0) * g.haze.x;
        var seen = vec3f(0.0);
        if (frost > 0.5) { seen = textureSampleLevel(tex_b, samp, uv, 0.0).rgb; }
        else { seen = textureSampleLevel(tex_a, samp, uv, 0.0).rgb; }
        if (frost > 0.005 && frost < 0.995 && g.glass.y > 0.5) {
            seen = mix(textureSampleLevel(tex_m, samp, uv, 0.0).rgb, seen, abs(frost * 2.0 - 1.0));
        }
        var c = body(seen, v.color.rgb, v.b.z, 0.0, 1.0 - step(1.5, v.a.y));
        c = mix(c, vec3f(1.0), ((1.0 - ty) * 0.028 + 0.004) * v.b.w * g.lamp.z * mix(1.0, 0.95, g.light));
        return vec4f(c + grain, v.color.a * vis);
    }
    // The inside of a plain fill, likewise.
    if (kind == 0.0 && v.a.y == 0.0 && in_by > max(round_by, v.a.z) + 1.0) {
        let c = mix(v.color, v.color2, ty);
        return vec4f(c.rgb, c.a * vis);
    }
    if (kind == 2.0) { return glass(v, s, uv, ty, vis, grain); }
    let d = box(v.p, v.half_size, v.a.x);

    if (kind == 0.0) {
        var cov = clamp(0.5 - d, 0.0, 1.0);
        if (v.a.z > 0.0) { cov = 1.0 - smoothstep(-v.a.z, v.a.z, d); }
        if (v.a.y > 0.0) { cov *= clamp(d + v.a.y + 0.5, 0.0, 1.0); }
        let c = mix(v.color, v.color2, ty);
        return vec4f(c.rgb, c.a * cov * vis);
    }

    // A picture drawn by the processor.
    // `b.zw` picks a part of the picture; `color2.x` says it has clear places of its own.
    let at = (v.p / v.half_size * 0.5 + 0.5) * v.b.xy + v.b.zw;
    let c = textureSampleLevel(image, samp, at, 0.0);
    let own = mix(1.0, c.a, v.color2.x);
    return vec4f(c.rgb, v.color.a * own * clamp(0.5 - d, 0.0, 1.0) * vis);
}

// Glass, by the way light goes through it: the edge is rounded, a ray bends on its way in and once
// more on its way out, red a little less than blue. How far is in the table `g.edge`, worked out
// once by `skin.rs`.
fn glass(v: Frag, s: vec2f, uv: vec2f, ty: f32, vis: f32, grain: f32) -> vec4f {
    let old = g.glass.w;
    let e = outline(v, v.p, v.a.x);
    let d = e.x;
    let cov = clamp(0.5 - d, 0.0, 1.0);
    var fall = 0.0;
    if (cov < 1.0) {
        // A soft shadow; the light comes from above, so it falls a little lower.
        let low = v.a.z * 0.22 * (1.0 - old);
        let far = outline(v, v.p - vec2f(0.0, low), v.a.x).x;
        let sh = (1.0 - smoothstep(0.0, v.a.z - low, far)) * 0.28 * v.color.a;
        fall = min(sh * sh * 2.2 * g.haze.y, 1.0) * mix(1.0, 0.42, g.light);
        if (cov <= 0.004) { return vec4f(vec3f(0.0), fall * vis); }
    }
    var short = min(v.half_size.x, v.half_size.y);
    if (v.color2.x > 0.0) { short = 0.5 * min(min(v.color2.x, v.color2.y), min(v.color2.z, v.color2.w)); }
    let wide = min(g.glass.x * g.scale, short * mix(0.92, 1.0, old));
    // Inwards the edge follows a rounder shape than the rim: a sharp corner would fold the picture.
    var n = e.yz;
    var deep = -d;
    if (v.a.x < wide) {
        let round = outline(v, v.p, wide);
        n = round.yz;
        deep = mix(deep, max(-round.x, 0.0), clamp(deep / wide, 0.0, 1.0));
    }
    let t = clamp(deep / wide, 0.0, 1.0);
    let at = sqrt(t) * 32.0;
    let i = min(u32(at), 31u);
    let row = mix(g.edge[i], g.edge[i + 1u], at - f32(i));
    let m1 = 1.0 - t;
    let lens = smoothstep(0.0, 0.9, m1) * (1.0 - old);

    // Small drops bend less: what is read through them must not swim.
    let much = v.b.x / 46.0;
    let shift = -n * row.x * much * mix(wide, g.glass.x * g.scale, old) / g.size;
    // A sheet over the page is frosted up to its rim: bent letters from below would look like dirt.
    let frost = min(v.b.y, 1.0) * g.haze.x * select(row.w, 1.0, v.b.y > 1.5);
    let level = g.glass.y;
    var seen = vec3f(0.0);
    if (level < 0.5) {
        // The plainest glass: one look, nothing bends.
        if (min(v.b.y, 1.0) * g.haze.x > 0.5) { seen = textureSampleLevel(tex_b, samp, uv, 0.0).rgb; }
        else { seen = textureSampleLevel(tex_a, samp, uv, 0.0).rgb; }
    } else {
        // Frost comes in stages, as in real glass: clear, a little blurred, blurred.
        if (frost < 0.495) {
            if (level > 1.5) {
                // Five looks do two things at once: the colours part evenly, and where the picture
                // is pressed together no steps are left.
                let along = n * clamp(abs(1.0 + row.y * much), 1.0, 7.0) * 0.9 / g.size;
                let part = g.glass.z * 0.10;
                let hue = min(g.glass.z * 5.0, 1.0);
                for (var k = 0; k < 5; k++) {
                    let u = f32(k) * 0.5 - 1.0;
                    let aside = select(select(-0.4, 0.4, (k & 1) == 1), -0.2, k == 0 || k == 4);
                    // Red looks along the first three, green along the middle ones, blue the last.
                    let w = mix(vec3f(0.2), max(vec3f(0.5 - 0.5 / 3.0 * f32(k), 0.5 - 0.25 * abs(f32(k) - 2.0),
                        0.5 - 0.5 / 3.0 * f32(4 - k)), vec3f(0.0)), hue);
                    seen += w * textureSampleLevel(tex_a, samp, uv + shift * (1.0 + part * u) + along * aside, 0.0).rgb;
                }
            } else {
                seen = textureSampleLevel(tex_a, samp, uv + shift, 0.0).rgb;
            }
        }
        if (frost > 0.005 && frost < 0.995) {
            let mid = textureSampleLevel(tex_m, samp, uv + shift, 0.0).rgb;
            seen = mix(seen, mid, min(frost * 2.0, 1.0));
        }
        if (frost > 0.5) {
            seen = mix(seen, textureSampleLevel(tex_b, samp, uv + shift, 0.0).rgb, min(frost * 2.0 - 1.0, 1.0));
        }
    }
    let clear = step(1.5, v.a.y);
    // Letters stand at least twelve points away from a rim, however wide its edge is.
    let read = (1.0 - clear) * smoothstep(3.0, 11.0, -d / g.scale);
    var c = body(seen, v.color.rgb, v.b.z, lens, read);

    // Light: what the leaning surface mirrors, a soft highlight on the side of the lamp and a
    // weaker one across, where the light leaves the glass.
    let toward = dot(n, g.lamp.xy);
    let lit = max(toward, 0.0);
    let off = max(-toward, 0.0);
    let m = g.mouse - s;
    let far = 300.0 * g.scale * max(g.hand.w, 0.01);
    let near = exp(-dot(m, m) / (far * far)) * g.haze.z;
    let aim = max(dot(n, m) / max(length(m), 1e-3), 0.0);
    let rim = exp(min(d, 0.0) / (1.3 * g.scale));
    var shine = (1.0 - ty) * 0.028;
    var hand = rim * 0.5 * (1.0 - old);
    if (old < 0.5) {
        let up = 1.0 - sqrt(max(1.0 - row.z * row.z, 0.0));
        let up2 = up * up;
        let mirror = 0.04 + 0.96 * up2 * up2 * up;
        let key = lit * lit * lit;
        let back = off * off * off * off;
        let halo = exp(d / (5.5 * g.scale));
        shine += mirror * (0.10 + (0.30 * key + 0.18 * back) * lens)
            + rim * (0.07 + 0.62 * key + 0.34 * back)
            + halo * (0.11 * key + 0.06 * back);
    } else {
        shine += exp(d / (5.0 * g.scale)) * (0.10 * lit + 0.05 * off);
    }
    if (g.lamp.w > 0.0) {
        let line = clamp(1.0 - abs(d + 0.9 * g.scale) / (1.05 * g.scale), 0.0, 1.0) * g.lamp.w;
        shine += line * (0.13 + 0.80 * pow(lit, 1.6) + 0.38 * pow(off, 2.5));
        hand += line * 0.75 * old;
        c *= 1.0 - g.light * old * line * (0.10 + 0.16 * off) * v.b.w;
    }
    // The light takes a little of the colour it passes through.
    let most = max(max(seen.r, seen.g), max(seen.b, 0.05));
    let light = mix(vec3f(1.0), min(seen / most, vec3f(1.0)), 0.45 * lens * smoothstep(0.05, 0.25, most));
    c = mix(c, light, clamp(shine * v.b.w * g.lamp.z, 0.0, 1.0) * mix(1.0, 0.95, g.light));
    // The light that follows the pointer lies on the rims turned to it, in a colour of its own.
    c = mix(c, g.hand.rgb, clamp(hand * near * aim * aim * v.b.w, 0.0, 1.0) * mix(1.0, 0.95, g.light));
    // Pressed glass lights up from within around the pointer.
    let glow = v.a.y - 2.0 * clear;
    if (glow > 0.0) { c = mix(c, g.hand.rgb, glow * min(g.haze.z, 1.5) * 0.20 * exp(-dot(m, m) / (2600.0 * g.scale * g.scale))); }
    // On white, glass also needs a darker rim on the far side.
    c *= 1.0 - g.light * (1.0 - old) * rim * (0.08 + 0.12 * off) * v.b.w;
    // A pixel cut by the rim: glass lies on its shadow there too, or a light thread would show.
    let whole = cov * v.color.a;
    let all = whole + (1.0 - whole) * fall;
    return vec4f((c + grain) * whole / max(all, 1e-3), all * vis);
}
