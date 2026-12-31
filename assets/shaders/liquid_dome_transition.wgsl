// 1:1 WGSL port of shaders/liquid_dome_transition.frag
// 2B Liquid Crystal Dome Refraction transition (tilted horizontal or radial from click anchor).

const PI: f32 = 3.14159265359;

struct Uniforms {
    // xy = logical size (px), z = progress (0..1), w = dir (+1 / -1)
    size_prog_dir: vec4<f32>,
    // xy = origin (0..1), z = strength, w = is_radial (0/1)
    origin_str_rad: vec4<f32>,
    // xyz = accent RGB, w = opaque_bg (0/1)
    accent_opaque: vec4<f32>,
    // xy = quad origin (px), zw = viewport size (px)
    rect_viewport: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var u_tex_a: texture_2d<f32>;
@group(0) @binding(2) var u_tex_b: texture_2d<f32>;
@group(0) @binding(3) var u_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vid];
    let size = u.size_prog_dir.xy;
    let origin = u.rect_viewport.xy;
    let vp = max(u.rect_viewport.zw, vec2<f32>(1.0));
    let px = origin + c * size;
    let ndc = vec2<f32>(
        (px.x / vp.x) * 2.0 - 1.0,
        1.0 - (px.y / vp.y) * 2.0,
    );
    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = c;
    return out;
}

fn clamp_uv(uv: vec2<f32>) -> vec2<f32> {
    return clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999));
}

fn sample_chroma_a(uv: vec2<f32>, dir: vec2<f32>, amt: f32) -> vec4<f32> {
    let g = textureSample(u_tex_a, u_sampler, clamp_uv(uv));
    if amt <= 0.0001 {
        return g;
    }
    let r = textureSample(u_tex_a, u_sampler, clamp_uv(uv + dir * amt));
    let b = textureSample(u_tex_a, u_sampler, clamp_uv(uv - dir * amt));
    let a = clamp(g.a, 0.0, 1.0);
    let rgb = vec3<f32>(mix(g.r, r.r, 0.92), g.g, mix(g.b, b.b, 0.92));
    return vec4<f32>(min(rgb, vec3<f32>(a)), a);
}

fn sample_chroma_b(uv: vec2<f32>, dir: vec2<f32>, amt: f32) -> vec4<f32> {
    let g = textureSample(u_tex_b, u_sampler, clamp_uv(uv));
    if amt <= 0.0001 {
        return g;
    }
    let r = textureSample(u_tex_b, u_sampler, clamp_uv(uv + dir * amt));
    let b = textureSample(u_tex_b, u_sampler, clamp_uv(uv - dir * amt));
    let a = clamp(g.a, 0.0, 1.0);
    let rgb = vec3<f32>(mix(g.r, r.r, 0.92), g.g, mix(g.b, b.b, 0.92));
    return vec4<f32>(min(rgb, vec3<f32>(a)), a);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let safe_size = max(u.size_prog_dir.xy, vec2<f32>(1.0));
    let uv = in.uv;
    let p = clamp(u.size_prog_dir.z, 0.0, 1.0);
    let u_dir = u.size_prog_dir.w;
    let u_origin = u.origin_str_rad.xy;
    let u_strength = u.origin_str_rad.z;
    let u_is_radial = u.origin_str_rad.w;
    let u_accent = u.accent_opaque.xyz;
    let u_opaque_bg = u.accent_opaque.w;

    if p <= 0.0005 {
        return textureSample(u_tex_a, u_sampler, clamp_uv(uv));
    }
    if p >= 0.9995 {
        return textureSample(u_tex_b, u_sampler, clamp_uv(uv));
    }

    let aspect = safe_size.x / safe_size.y;
    let bell = pow(max(1e-4, sin(p * PI)), 1.35);
    let q = max(0.0, -2.0 * p + 2.0);
    let ep = select(1.0 - (q * q * q) * 0.5, 4.0 * p * p * p, p < 0.5);

    var dome_factor = 0.0;
    var grad = vec2<f32>(0.0);
    var blend_mask = 0.0;

    if u_is_radial >= 0.5 {
        // Match Flutter PeekAnchorMorphTransition.morphCurve: burst outward immediately from card center.
        let r_inv = 1.0 - p;
        let r_ep = 1.0 - r_inv * r_inv * r_inv;
        let d = vec2<f32>((uv.x - u_origin.x) * aspect, uv.y - u_origin.y);
        let dist = length(d);
        let max_r = length(vec2<f32>(aspect, 1.0)) * 1.05;
        let wave_r = r_ep * max_r;
        let band_w = 0.22 + 0.06 * u_strength;
        let delta = (dist - wave_r) / band_w;
        dome_factor = exp(-delta * delta * 2.2);
        let dir = select(vec2<f32>(1.0, 0.0), d / dist, dist > 1e-4);
        grad = -dir * delta * dome_factor;
        blend_mask = 1.0 - smoothstep(wave_r - band_w * 0.45, wave_r + band_w * 0.45, dist);
    } else {
        let coord = select(1.0 - uv.x, uv.x, u_dir >= 0.0);
        let tilted = coord + (uv.y - 0.5) * 0.14 * u_dir;
        let front = mix(-0.28, 1.28, ep);
        let band_w = 0.26 + 0.05 * u_strength;
        let delta = (tilted - front) / band_w;
        dome_factor = exp(-delta * delta * 2.4);
        grad = vec2<f32>(-u_dir * delta * dome_factor, -0.14 * delta * dome_factor);
        blend_mask = 1.0 - smoothstep(front - band_w * 0.55, front + band_w * 0.55, tilted);
    }

    let bend_amp = 0.048 * u_strength * bell;
    let bend = grad * bend_amp;
    let chroma = dome_factor * 0.0042 * u_strength * bell;
    let mag_dir = grad * (0.012 * u_strength * bell);
    let g_unit = normalize(grad + vec2<f32>(1e-4, 0.0));

    let uv_a = uv - bend + vec2<f32>(u_dir * 0.025 * ep * (1.0 - u_is_radial), 0.0);
    let uv_b = uv + bend * 0.72 - mag_dir - vec2<f32>(u_dir * 0.025 * (1.0 - ep) * (1.0 - u_is_radial), 0.0);

    let col_a = sample_chroma_a(uv_a, g_unit, chroma);
    let col_b = sample_chroma_b(uv_b, g_unit, chroma * 0.9);
    let col = mix(col_a, col_b, blend_mask);

    let safe_dome = max(1e-4, dome_factor);
    let sheen = pow(safe_dome, 3.2) * bell * u_strength;
    let prism_tint = mix(
        vec3<f32>(0.48, 0.72, 0.94),
        u_accent,
        clamp(0.5 + dot(grad, vec2<f32>(1.2, 0.6)), 0.0, 1.0),
    );
    let glow_rgb = prism_tint * sheen * 0.22
        + vec3<f32>(1.0) * pow(safe_dome, 8.0) * bell * 0.20 * u_strength;

    if u_opaque_bg >= 0.5 {
        return vec4<f32>(clamp(col.rgb + glow_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    } else {
        let glow_alpha = clamp(max(glow_rgb.r, max(glow_rgb.g, glow_rgb.b)), 0.0, 0.65);
        let out_a = clamp(max(col.a, glow_alpha), 0.0, 1.0);
        let out_rgb = clamp(col.rgb + glow_rgb, vec3<f32>(0.0), vec3<f32>(out_a));
        return vec4<f32>(out_rgb, out_a);
    }
}
