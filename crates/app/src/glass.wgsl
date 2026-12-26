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
    fit: vec4f,   // part of the picture that is seen
    // Own colours, on when look.w is 1: base and silk in the dark theme, then in the light one.
    tones: array<vec4f, 4>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var samp: sampler;
@group(1) @binding(1) var tex_a: texture_2d<f32>;   // sharp picture below, or the source of a copy
@group(1) @binding(2) var tex_b: texture_2d<f32>;   // blurred picture below
@group(1) @binding(3) var atlas: texture_2d<f32>;   // letters
@group(1) @binding(4) var image: texture_2d<f32>;   // a picture drawn by the processor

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
    let c = textureSampleLevel(tex_a, samp, v.uv, 0.0).rgb;
    return vec4f(c + (hash(v.pos.xy) - 0.5) / 255.0, 1.0);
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
    c = mix(c, vec3f(g.light), g.look.y);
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
    @location(3) color2: vec4f,
    @location(4) a: vec4f,     // radius, border, softness, kind
    @location(5) b: vec4f,     // glyph: uv; glass: bend, blur, tint, rim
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

// The same box far inside, where the rounded corners and the rim cannot reach: no powers to take.
fn flat_box(p: vec2f, h: vec2f) -> f32 {
    let q = abs(p) - h;
    return max(q.x, q.y);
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

    // Most of a large pane: nothing bends and no rim shines there. The result is the same, only
    // without the work, which without a graphics card is most of a frame.
    if (kind == 2.0 && in_by > max(round_by, 26.0 * g.scale) + 2.0) {
        let soft = textureSampleLevel(tex_b, samp, uv, 0.0).rgb;
        let sharp = textureSampleLevel(tex_a, samp, uv, 0.0).rgb;
        var c = mix(vec3f(dot(sharp, vec3f(0.333))), soft, v.b.y);
        if (g.look.w == 1.0) { c = mix(sharp, soft, v.b.y); }
        c = mix(c, v.color.rgb, v.b.z);
        let n = normalize(vec2f(
            flat_box(v.p + vec2f(1.0, 0.0), v.half_size) - flat_box(v.p - vec2f(1.0, 0.0), v.half_size),
            flat_box(v.p + vec2f(0.0, 1.0), v.half_size) - flat_box(v.p - vec2f(0.0, 1.0), v.half_size)) + vec2f(1e-5));
        let toward = dot(n, normalize(vec2f(-0.5, -0.87)));
        // `box` rounds the middle off by this much; kept, so that not one pixel differs.
        let k = select(2.35, 2.0, v.a.x >= min(v.half_size.x, v.half_size.y) - 0.5);
        let wide = exp((pow(1e-6, 1.0 / k) - in_by) / (5.0 * g.scale));
        let shine = (wide * (0.10 * max(toward, 0.0) + 0.05 * max(-toward, 0.0)) + (1.0 - ty) * 0.028) * v.b.w;
        c = mix(c, vec3f(1.0), clamp(shine, 0.0, 1.0) * mix(1.0, 0.95, g.light));
        return vec4f(c, v.color.a * vis);
    }
    // The inside of a plain fill, likewise.
    if (kind == 0.0 && v.a.y == 0.0 && in_by > max(round_by, v.a.z) + 1.0) {
        let c = mix(v.color, v.color2, ty);
        return vec4f(c.rgb, c.a * vis);
    }
    let d = box(v.p, v.half_size, v.a.x);

    if (kind == 0.0) {
        var cov = clamp(0.5 - d, 0.0, 1.0);
        if (v.a.z > 0.0) { cov = 1.0 - smoothstep(-v.a.z, v.a.z, d); }
        if (v.a.y > 0.0) { cov *= clamp(d + v.a.y + 0.5, 0.0, 1.0); }
        let c = mix(v.color, v.color2, ty);
        return vec4f(c.rgb, c.a * cov * vis);
    }

    if (kind == 3.0) {
        let at = (v.p / v.half_size * 0.5 + 0.5) * v.b.xy;
        let c = textureSampleLevel(image, samp, at, 0.0);
        return vec4f(c.rgb, v.color.a * clamp(0.5 - d, 0.0, 1.0) * vis);
    }

    // Glass: bend the picture below near the rim, soften it, tint it, light the edge.
    let cov = clamp(0.5 - d, 0.0, 1.0);
    if (cov <= 0.0) {
        // Soft shadow under the pane.
        let sh = (1.0 - smoothstep(0.0, v.a.z, d)) * 0.28 * v.color.a;
        return vec4f(vec3f(0.0), sh * sh * 2.2 * vis * mix(1.0, 0.42, g.light));
    }
    let e = 1.0;
    let n = normalize(vec2f(
        box(v.p + vec2f(e, 0.0), v.half_size, v.a.x) - box(v.p - vec2f(e, 0.0), v.half_size, v.a.x),
        box(v.p + vec2f(0.0, e), v.half_size, v.a.x) - box(v.p - vec2f(0.0, e), v.half_size, v.a.x)) + vec2f(1e-5));
    let edge = min(26.0 * g.scale, min(v.half_size.x, v.half_size.y));
    let t = clamp(1.0 + d / edge, 0.0, 1.0);
    let slope = t * t * t * t;
    let push = n * slope * v.b.x * g.scale / g.size;
    let soft = textureSampleLevel(tex_b, samp, uv - push, 0.0).rgb;
    // The three light paths part slightly at the rim, like in thick glass.
    let k = vec3f(
        textureSampleLevel(tex_a, samp, uv - push * 1.10, 0.0).r,
        textureSampleLevel(tex_a, samp, uv - push, 0.0).g,
        textureSampleLevel(tex_a, samp, uv - push * 0.90, 0.0).b);
    var c = mix(vec3f(dot(k, vec3f(0.333))), soft, v.b.y);
    // Own colours show through the panes; black and white has nothing to keep.
    if (g.look.w == 1.0) { c = mix(k, soft, v.b.y); }
    c = mix(c, v.color.rgb, v.b.z);
    let sun = normalize(vec2f(-0.5, -0.87));
    let m = g.mouse - s;
    let near = exp(-dot(m, m) / (90000.0 * g.scale * g.scale));
    let toward = dot(n, sun);
    let line = clamp(1.0 - abs(d + 0.9 * g.scale) / (1.05 * g.scale), 0.0, 1.0);
    let wide = exp(d / (5.0 * g.scale));
    var shine = line * (0.13 + 0.80 * pow(max(toward, 0.0), 1.6) + 0.38 * pow(max(-toward, 0.0), 2.5)
        + 0.75 * near * pow(max(dot(n, normalize(m + vec2f(1e-4))), 0.0), 2.0));
    shine += wide * (0.10 * max(toward, 0.0) + 0.05 * max(-toward, 0.0));
    shine += (1.0 - ty) * 0.028;
    shine *= v.b.w;
    c = mix(c, vec3f(1.0), clamp(shine, 0.0, 1.0) * mix(1.0, 0.95, g.light));
    // On white, glass also needs a darker rim on the far side.
    c *= 1.0 - g.light * line * (0.10 + 0.16 * max(-toward, 0.0)) * v.b.w;
    return vec4f(c, cov * v.color.a * vis);
}
