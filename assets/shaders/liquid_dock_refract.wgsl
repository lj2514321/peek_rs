// 1:1 WGSL port of shaders/liquid_dock_refract.frag
// Snell-like edge refraction + chromatic dispersion + sliding convex droplet lens + 5-tap interior defocus.

struct Uniforms {
    // x,y = logical dock size (px), z = outer capsule radius, w = bevel width
    size_radius_bevel: vec4<f32>,
    // x = refract pull (px), y = dispersion, z = opacity (0..1), w = light_mode (0.0 dark, 1.0 light)
    opt: vec4<f32>,
    // xy = dock origin (px), zw = viewport size (px)
    rect_viewport: vec4<f32>,
    tint: vec4<f32>,
    accent: vec4<f32>,
    glow: vec4<f32>,
    light: vec4<f32>,
    // x = centerX, y = halfW, z = halfH, w = lift (0..1)
    lens: vec4<f32>,
    // xy = originOffset/capSize, zw = 1/capSize
    uv_rect: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var u_backdrop: texture_2d<f32>;
@group(0) @binding(2) var u_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local_px: vec2<f32>,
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
    let size = u.size_radius_bevel.xy;
    let origin = u.rect_viewport.xy;
    let vp = max(u.rect_viewport.zw, vec2<f32>(1.0));
    let px = origin + c * size;
    let ndc = vec2<f32>(
        (px.x / vp.x) * 2.0 - 1.0,
        1.0 - (px.y / vp.y) * 2.0,
    );
    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_px = c * size;
    return out;
}

fn round_rect(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let rr = min(r, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(rr);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

fn to_backdrop_uv(dock_px: vec2<f32>) -> vec2<f32> {
    return clamp(u.uv_rect.xy + dock_px * u.uv_rect.zw, vec2<f32>(0.002), vec2<f32>(0.998));
}

fn sample_tex(dock_px: vec2<f32>) -> vec3<f32> {
    let s = textureSample(u_backdrop, u_sampler, to_backdrop_uv(dock_px));
    return s.rgb + u.tint.rgb * (1.0 - s.a);
}

fn sample_refracted(px: vec2<f32>, total_bend: vec2<f32>, split: f32) -> vec3<f32> {
    let g_px = px - total_bend * (1.0 + 0.10 * split);
    let base = sample_tex(g_px);
    if split <= 0.005 || dot(total_bend, total_bend) <= 0.04 {
        return base;
    }
    let r_px = px - total_bend * (1.0 + 0.20 * split);
    let b_px = px - total_bend;
    let r = mix(base.r, sample_tex(r_px).r, 0.58);
    let b = mix(base.b, sample_tex(b_px).b, 0.58);
    return vec3<f32>(r, base.g, b);
}

fn sample_interior_defocus(g_px: vec2<f32>, center_col: vec3<f32>, radius: f32) -> vec3<f32> {
    let diag = radius * 0.58;
    let d_nw = sample_tex(g_px + vec2<f32>(-diag, -diag));
    let d_ne = sample_tex(g_px + vec2<f32>(diag, -diag));
    let d_sw = sample_tex(g_px + vec2<f32>(-diag, diag));
    let d_se = sample_tex(g_px + vec2<f32>(diag, diag));
    let n = sample_tex(g_px + vec2<f32>(0.0, -radius));
    let s = sample_tex(g_px + vec2<f32>(0.0, radius));
    let e = sample_tex(g_px + vec2<f32>(radius, 0.0));
    let w = sample_tex(g_px + vec2<f32>(-radius, 0.0));
    let avg = center_col * 0.20 + (d_nw + d_ne + d_sw + d_se) * 0.12 + (n + s + e + w) * 0.08;
    let lum = dot(avg, vec3<f32>(0.2126, 0.7152, 0.0722));
    return mix(avg, vec3<f32>(lum), 0.14);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let u_size = u.size_radius_bevel.xy;
    let u_radius = u.size_radius_bevel.z;
    let u_bevel = u.size_radius_bevel.w;
    let u_refract = u.opt.x;
    let u_dispersion = u.opt.y;
    let u_opacity = u.opt.z;
    let u_light_mode = clamp(u.opt.w, 0.0, 1.0);
    let px = in.local_px;

    if u_size.x <= 2.0 || u_size.y <= 2.0 {
        return vec4<f32>(0.0);
    }

    let center = u_size * 0.5;
    let half_size = u_size * 0.5;
    let d = round_rect(px - center, half_size, u_radius);

    let mask = 1.0 - smoothstep(-0.7, 0.7, d);
    if mask <= 0.001 {
        return vec4<f32>(0.0);
    }

    let eps = 1.0;
    let dx = round_rect(px + vec2<f32>(eps, 0.0) - center, half_size, u_radius) - d;
    let dy = round_rect(px + vec2<f32>(0.0, eps) - center, half_size, u_radius) - d;
    let dir = normalize(vec2<f32>(dx, dy) + vec2<f32>(1e-5, 0.0));

    let into = clamp(-d / max(u_bevel, 1.0), 0.0, 1.0);
    let curve = 1.0 - into;
    let smooth_curve = curve * curve * (3.0 - 2.0 * curve);
    let outer_bend = smooth_curve * curve * u_refract;
    var total_bend = dir * outer_bend;
    var split = u_dispersion * curve;

    var lens_mask = 0.0;
    var d_lens = 100.0;
    var lens_dir = vec2<f32>(0.0, -1.0);
    let lift = clamp(u.lens.w, 0.0, 1.0);
    if u.lens.y > 2.0 && u.lens.z > 2.0 {
        let lens_center = vec2<f32>(u.lens.x, center.y);
        let lens_half = vec2<f32>(u.lens.y, u.lens.z);
        let lens_r = min(lens_half.x, lens_half.y);
        d_lens = round_rect(px - lens_center, lens_half, lens_r);
        lens_mask = 1.0 - smoothstep(-0.7, 0.7, d_lens);
        if lens_mask > 0.001 {
            let ldx = round_rect(px + vec2<f32>(eps, 0.0) - lens_center, lens_half, lens_r) - d_lens;
            let ldy = round_rect(px + vec2<f32>(0.0, eps) - lens_center, lens_half, lens_r) - d_lens;
            lens_dir = normalize(vec2<f32>(ldx, ldy) + vec2<f32>(1e-5, 0.0));
            let lens_into = clamp(-d_lens / 10.0, 0.0, 1.0);
            let lens_curve = max(1.0 - lens_into, 0.0);
            let droplet_bend = pow(lens_curve, 1.85) * (5.5 + 8.5 * lift);
            let mag_pull = (px - lens_center) * (0.04 + 0.05 * lift);
            total_bend += (lens_dir * droplet_bend + mag_pull) * lens_mask;
            split = mix(split, (0.12 + 0.16 * lift) * lens_curve, lens_mask);
        }
    }

    var col = sample_refracted(px, total_bend, split);
    let defocus_weight = into * (1.0 - lens_mask * (0.35 + 0.65 * lift));
    if defocus_weight > 0.02 {
        let g_px = px - total_bend * (1.0 + 0.10 * split);
        let soft_col = sample_interior_defocus(g_px, col, 4.2);
        col = mix(col, soft_col, defocus_weight);
    }
    let core_tint_alpha = clamp(u.tint.a * (1.0 - 0.50 * curve), 0.0, 0.72);
    col = mix(col, u.tint.rgb, core_tint_alpha);

    if lens_mask > 0.001 {
        let rest_frost = 0.085 * (1.0 - lift * 0.78);
        col = mix(col, vec3<f32>(1.0), rest_frost * lens_mask);
        let l_to_light = abs(lens_dir.x + lens_dir.y);
        let l_along = max(-d_lens, 0.0) / (1.15 * sqrt(max(1.0, l_to_light)));
        if l_along < 1.0 {
            let l_shine = (0.44 + 0.34 * lift)
                * pow(min(1.0, l_to_light), 1.55)
                * (1.0 - pow(max(l_along, 0.0), 1.5));
            col = mix(col, vec3<f32>(1.0), l_shine * lens_mask);
        }
    }

    if u.glow.w > 0.001 {
        let gd = (px - u.glow.xy) / max(u.glow.z, 1.0);
        let glow_at = u.glow.w * exp(-dot(gd, gd));
        let cur_l = max(dot(col, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.02);
        let lifted_l = pow(cur_l, 1.0 / (1.0 + glow_at * 0.55));
        col *= lifted_l / cur_l;
    }

    if u.light.w > 0.001 {
        let white = u.light.w * max(1.0 - length(px - u.light.xy) / max(u.light.z, 1.0), 0.0);
        if white > 0.0 {
            let press_color = mix(vec3<f32>(1.0), u.accent.rgb, u.accent.a * 0.25);
            col = mix(col, press_color, clamp(white, 0.0, 0.24));
        }
    }

    let to_light = abs(dir.x + dir.y);
    let specular_factor = pow(min(1.0, to_light), 1.65);
    let along = max(-d, 0.0) / (1.22 * sqrt(max(1.0, to_light)));
    if along < 1.0 {
        let shine = mix(0.58, 0.84, u_light_mode) * specular_factor * (1.0 - pow(max(along, 0.0), 1.5));
        col = mix(col, vec3<f32>(1.0), shine);
    }
    let along_edge = max(-d, 0.0) / 1.05;
    if along_edge < 1.0 {
        let edge_falloff = 1.0 - pow(max(along_edge, 0.0), 1.4);
        let contour_rgb = mix(vec3<f32>(1.0), vec3<f32>(0.16, 0.18, 0.20), u_light_mode);
        let contour_a = mix(0.10, 0.14, u_light_mode) * (1.0 - specular_factor) * edge_falloff;
        col = mix(col, contour_rgb, contour_a);
    }

    let final_alpha = mask * clamp(u_opacity, 0.0, 1.0);
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * final_alpha, final_alpha);
}
