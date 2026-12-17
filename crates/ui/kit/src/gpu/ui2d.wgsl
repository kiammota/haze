// Haze UI native 2D GPU shader (WGSL)
// Supports instanced SDF rounded rectangles (with optional border) and textured quads.

struct Globals {
    viewport: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(1) @binding(0)
var t_diffuse: texture_2d<f32>;

@group(1) @binding(1)
var s_diffuse: sampler;

// ---------------------------------------------------------------------------
// Instanced SDF Rounded Rectangle Pipeline
// ---------------------------------------------------------------------------

struct RectInstance {
    @location(0) rect: vec4<f32>,         // x, y, w, h (device pixels)
    @location(1) fill: vec4<f32>,         // RGBA 0..1
    @location(2) border_color: vec4<f32>, // RGBA 0..1
    @location(3) gradient_bottom: vec4<f32>,
    @location(4) params: vec4<f32>,       // radius, border_width, opacity, _pad
};

struct RectOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) fill: vec4<f32>,
    @location(3) border_color: vec4<f32>,
    @location(4) gradient_bottom: vec4<f32>,
    @location(5) params: vec4<f32>,
};

fn unit_quad_pos(vi: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    return corners[vi];
}

fn to_ndc(px: vec2<f32>, vp: vec2<f32>) -> vec4<f32> {
    let nx = (px.x / max(vp.x, 1.0)) * 2.0 - 1.0;
    let ny = 1.0 - (px.y / max(vp.y, 1.0)) * 2.0;
    return vec4<f32>(nx, ny, 0.0, 1.0);
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let rr = min(r, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(rr, rr);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

@vertex
fn vs_rect(@builtin(vertex_index) vi: u32, inst: RectInstance) -> RectOut {
    let uv = unit_quad_pos(vi);
    let size = inst.rect.zw;
    // Expand 1px outward for smooth SDF edge anti-aliasing.
    let local = uv * (size + vec2<f32>(2.0, 2.0)) - vec2<f32>(1.0, 1.0);
    let px = inst.rect.xy + local;
    var out: RectOut;
    out.clip_pos = to_ndc(px, globals.viewport);
    out.local_pos = local;
    out.size = size;
    out.fill = inst.fill;
    out.border_color = inst.border_color;
    out.gradient_bottom = inst.gradient_bottom;
    out.params = inst.params;
    return out;
}

@fragment
fn fs_rect(in: RectOut) -> @location(0) vec4<f32> {
    let half = in.size * 0.5;
    let p = in.local_pos - half;
    let radius = in.params.x;
    let border_w = in.params.y;
    let opacity = in.params.z;

    let dist = sd_rounded_box(p, half, radius);
    let aa = max(fwidth(dist), 0.5);
    let outer_alpha = clamp(0.5 - dist / aa, 0.0, 1.0);

    var color = in.fill;
    if in.params.w > 0.5 {
        let gradient_t = clamp((in.local_pos.y + in.size.y * 0.5) / max(in.size.y, 1.0), 0.0, 1.0);
        color = vec4<f32>(mix(in.fill.rgb, in.gradient_bottom.rgb, gradient_t), in.fill.a);
    }
    if border_w > 0.0 {
        let inner_alpha = clamp(0.5 - (dist + border_w) / aa, 0.0, 1.0);
        let t_border = clamp(outer_alpha - inner_alpha, 0.0, 1.0);
        let rgb = mix(in.fill.rgb, in.border_color.rgb, t_border);
        let a = mix(in.fill.a * inner_alpha, in.border_color.a, t_border);
        color = vec4<f32>(rgb, a);
    }

    let final_a = color.a * outer_alpha * opacity;
    return vec4<f32>(color.rgb * final_a, final_a);
}

// ---------------------------------------------------------------------------
// Instanced Textured Quad Pipeline (images, atlases, glyph caches)
// ---------------------------------------------------------------------------

struct TexInstance {
    @location(0) rect: vec4<f32>, // x, y, w, h (device pixels)
    @location(1) uv: vec4<f32>,   // u0, v0, u1, v1
    @location(2) tint: vec4<f32>, // RGBA 0..1
};

struct TexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex
fn vs_tex(@builtin(vertex_index) vi: u32, inst: TexInstance) -> TexOut {
    let q = unit_quad_pos(vi);
    let px = inst.rect.xy + q * inst.rect.zw;
    var out: TexOut;
    out.clip_pos = to_ndc(px, globals.viewport);
    out.uv = mix(inst.uv.xy, inst.uv.zw, q);
    out.tint = inst.tint;
    return out;
}

@fragment
fn fs_tex(in: TexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(t_diffuse, s_diffuse, in.uv);
    let c = texel * in.tint;
    return vec4<f32>(c.rgb * c.a, c.a);
}
