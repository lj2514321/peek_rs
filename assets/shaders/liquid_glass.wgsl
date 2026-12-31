// 1:1 WGSL port of shaders/liquid_glass.frag
// Analytic SDF rounded rect + metaball droplet + Fresnel/specular rim + press glow/light.

struct Uniforms {
    // x,y = canvas logical size, z = corner radius, w = unused
    size_radius: vec4<f32>,
    // xy = quad origin (px, top-left in viewport), zw = viewport size (px)
    rect_viewport: vec4<f32>,
    base_tint: vec4<f32>,
    accent: vec4<f32>,
    glow: vec4<f32>,
    light: vec4<f32>,
    droplet: vec4<f32>,
    // x = isTinted, y = rimIntensity, z = dispersion, w = bevelScale
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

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
    let size = u.size_radius.xy;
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

fn melt(a: f32, b: f32, k: f32) -> f32 {
    let kk = max(k, 1e-4);
    let h = clamp(0.5 + 0.5 * (a - b) / kk, 0.0, 1.0);
    return mix(a, b, h) - kk * h * (1.0 - h);
}

fn dim_factor(k: f32) -> f32 {
    return pow(clamp(k, 0.0, 1.0), 1.0 / 2.2);
}

struct ShapeResult {
    dist: f32,
    body_center: vec2<f32>,
    body_half: vec2<f32>,
};

fn eval_shape(px: vec2<f32>) -> ShapeResult {
    let u_size = u.size_radius.xy;
    let u_radius = u.size_radius.z;
    let r_drop = u.droplet.z;
    var sep = 0.0;
    if r_drop > 0.5 {
        sep = clamp(
            (u.droplet.x - (u_size.x - 2.4 * r_drop)) / max(1.4 * r_drop, 1.0),
            0.0,
            1.0,
        );
    }
    let reserve = min(u_size.x * 0.48, sep * (2.52 * r_drop));
    let body_w = max(u_size.y * 0.5, u_size.x - reserve);
    let body_center = vec2<f32>(0.5 * body_w, 0.5 * u_size.y);
    let body_half = vec2<f32>(0.5 * body_w, 0.5 * u_size.y);

    var d = round_rect(px - body_center, body_half, u_radius);
    if r_drop > 0.5 {
        let drop_dist = length(px - u.droplet.xy) - r_drop;
        d = melt(drop_dist, d, u.droplet.w);
    }
    return ShapeResult(d, body_center, body_half);
}

fn bevel_height(px: vec2<f32>, bevel: f32) -> f32 {
    let s = eval_shape(px);
    let t = pow(clamp(-s.dist / max(bevel, 1.0), 0.0, 1.0), 1.0 / 1.4);
    let inv = 1.0 - t;
    return sqrt(max(0.0, 1.0 - inv * inv));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let u_size = u.size_radius.xy;
    let px = in.local_px;
    if u_size.x <= 2.0 || u_size.y <= 2.0 {
        return vec4<f32>(0.0);
    }

    let sh = eval_shape(px);
    let dist = sh.dist;
    let body_center = sh.body_center;
    let body_half = sh.body_half;

    let mask = 1.0 - smoothstep(-0.75, 0.75, dist);
    if mask <= 0.001 {
        return vec4<f32>(0.0);
    }

    let scale = clamp(min(u_size.x, u_size.y) / 48.0, 0.55, 1.65) * max(u.params.w, 0.5);
    let bevel = max(6.0, 12.0 * scale);
    let is_tinted = u.params.x;
    let rim_intensity = clamp(u.params.y, 0.0, 1.4);
    let dispersion = clamp(u.params.z, 0.0, 0.5);

    let e = 1.25 * scale;
    let d_x = eval_shape(px + vec2<f32>(e, 0.0)).dist - dist;
    let d_y = eval_shape(px + vec2<f32>(0.0, e)).dist - dist;
    let dir = normalize(vec2<f32>(d_x, d_y) + vec2<f32>(1e-5, 0.0));

    let h = bevel_height(px, bevel);
    let grad = vec2<f32>(
        bevel_height(px + vec2<f32>(e, 0.0), bevel) - h,
        bevel_height(px + vec2<f32>(0.0, e), bevel) - h,
    ) / e;
    let normal = normalize(vec3<f32>(-grad * 24.0 * scale, 1.0));
    let depth = clamp(1.0 - h, 0.0, 1.0);

    let local = px - body_center;
    let ny = local.y / max(body_half.y, 1.0);
    let nx = local.x / max(body_half.x, 1.0);

    let top_edge = clamp(1.0 - (ny + 1.0) * 0.5, 0.0, 1.0);
    let bottom_edge = clamp((ny + 1.0) * 0.5, 0.0, 1.0);
    let crown = pow(top_edge, 4.8);
    let foot = pow(bottom_edge, 5.2);

    var glass_rgb: vec3<f32>;
    var glass_alpha: f32;
    if is_tinted > 0.5 {
        let rim_thin = 1.0 - smoothstep(0.0, bevel * 0.45, -dist);
        glass_rgb = mix(u.base_tint.rgb, u.base_tint.rgb * 0.86, rim_thin * 0.14);
        glass_rgb = mix(glass_rgb, vec3<f32>(1.0), crown * 0.28 + foot * 0.10);
        glass_alpha = clamp(max(u.base_tint.a, 0.90), 0.0, 1.0);
    } else {
        glass_rgb = u.base_tint.rgb;
        glass_rgb = mix(glass_rgb, vec3<f32>(1.0), crown * 0.10 + foot * 0.04);
        glass_alpha = clamp(u.base_tint.a + crown * 0.08 + foot * 0.04, 0.0, 0.84);
    }

    let top_refl = (1.0 - smoothstep(-0.05, 0.72, ny)) * (1.0 - nx * 0.12) * 0.09;
    glass_rgb *= dim_factor(1.0 - top_refl);

    let up = clamp(-dir.y, 0.0, 1.0);
    let right = clamp(dir.x, 0.0, 1.0);
    let left = clamp(-dir.x, 0.0, 1.0);
    let down = clamp(dir.y, 0.0, 1.0);
    let inner_strength = select(0.16, 0.12, is_tinted > 0.5);
    let inner_band = smoothstep(bevel * -0.19, bevel * -0.024, dist);
    glass_rgb *= dim_factor(1.0 - inner_band * (up + left * 0.6 + right * 0.3 + down * 0.15) * inner_strength);
    let deep_band = smoothstep(bevel * -0.73, bevel * -0.13, dist);
    glass_rgb *= dim_factor(1.0 - deep_band * left * inner_strength * 0.9);
    let hx = (dist + bevel * 0.45) / max(bevel * 0.26, 0.5);
    let ring = exp(-hx * hx);
    glass_rgb *= dim_factor(1.0 - ring * (right * 0.9 + up * 0.5 + left * 0.4 + down * 0.3) * inner_strength * 0.65);

    let accent_refl = clamp(u.accent.a, 0.0, 1.0);
    if accent_refl > 0.01 {
        let edge_fade = 1.0 - smoothstep(0.0, bevel * 0.65, -dist);
        let side_bias = clamp(0.42 + 0.58 * (down + right * 0.55), 0.0, 1.0);
        let refl_amt = edge_fade * side_bias * accent_refl * 0.30;
        glass_rgb = mix(glass_rgb, clamp(u.accent.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), refl_amt);
        glass_alpha = max(glass_alpha, refl_amt * 0.65);
    }

    let fresnel = pow(clamp(1.0 - normal.z, 0.0, 1.0), 4.2);
    let to_light = abs(dir.x + dir.y);
    let along = max(-dist, 0.0) / (1.25 * sqrt(max(1.0, to_light)));
    var bezel_shine = 0.0;
    if along < 1.0 {
        bezel_shine = pow(min(1.0, to_light), 1.55) * (1.0 - pow(max(along, 0.0), 1.5));
    }
    let rim_line = 1.0 - smoothstep(0.0, 1.3, abs(dist + 0.55));
    let studio_dir = up * 0.55 + left * 0.38 + right * 0.32 + down * 0.22;

    var disp_tint = vec3<f32>(1.0);
    if dispersion > 0.01 {
        let cool_edge = vec3<f32>(0.48, 0.86, 1.0);
        let warm_edge = vec3<f32>(1.0, 0.85, 0.55);
        let diag_bias = clamp(0.5 + 0.5 * (-dir.x - dir.y), 0.0, 1.0);
        disp_tint = mix(warm_edge, cool_edge, diag_bias);
        disp_tint = mix(vec3<f32>(1.0), disp_tint, clamp(dispersion * 2.0, 0.0, 0.55));
    }

    let specular_amt = rim_intensity * (bezel_shine * 0.56 + rim_line * studio_dir * 0.20 + fresnel * 0.12);
    glass_rgb += disp_tint * specular_amt;
    glass_alpha = clamp(glass_alpha + specular_amt * select(0.70, 0.10, is_tinted > 0.5), 0.0, 1.0);

    let caustic = smoothstep(0.72, 0.98, depth) * down * 0.12 * rim_intensity;
    glass_rgb += vec3<f32>(1.0, 0.92, 0.86) * caustic;
    glass_alpha = clamp(glass_alpha + caustic * 0.38, 0.0, 1.0);

    if u.glow.w > 0.001 {
        let gd = (px - u.glow.xy) / max(u.glow.z, 1.0);
        let glow_at = u.glow.w * exp(-dot(gd, gd));
        let glass_l = max(dot(glass_rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.02);
        let lifted_l = pow(glass_l, 1.0 / (1.0 + glow_at * 0.65));
        glass_rgb *= lifted_l / glass_l;
        glass_alpha = clamp(glass_alpha + glow_at * select(0.10, 0.02, is_tinted > 0.5), 0.0, 1.0);
    }

    if u.light.w > 0.001 {
        let white = u.light.w * max(1.0 - length(px - u.light.xy) / max(u.light.z, 1.0), 0.0);
        if white > 0.0 {
            glass_rgb = mix(glass_rgb, vec3<f32>(1.0), clamp(white, 0.0, 0.85));
            glass_alpha = clamp(glass_alpha + white * 0.16, 0.0, 1.0);
        }
    }

    let out_alpha = mask * glass_alpha;
    return vec4<f32>(clamp(glass_rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * out_alpha, out_alpha);
}
