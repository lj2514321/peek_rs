// One rotated, round-cornered print. All distances are in logical pixels.
struct Card {
    view_center: vec4<f32>,
    size_angle: vec4<f32>,
    crop_alpha: vec4<f32>,
    tint_radius: vec4<f32>,
    edge: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cards: array<Card, 3>;
@group(0) @binding(1) var artwork: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) index: u32,
};

@vertex
fn vs_main(@builtin(vertex_index) v: u32, @builtin(instance_index) index: u32) -> Vertex {
    let quad = array<vec2<f32>, 6>(
        vec2(0.,0.), vec2(1.,0.), vec2(0.,1.),
        vec2(0.,1.), vec2(1.,0.), vec2(1.,1.)
    );
    let card = cards[index];
    let point = quad[v] * card.view_center.xy - card.view_center.zw;
    let cs = card.size_angle.zw;
    let local = vec2(dot(point, cs), dot(point, vec2(-cs.y, cs.x)));
    return Vertex(vec4(quad[v] * vec2(2.,-2.) + vec2(-1.,1.), 0., 1.), local, index);
}

fn rounded_box(pt: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let q = abs(pt) - half_size + radius;
    return length(max(q, vec2(0.))) + min(max(q.x, q.y), 0.) - radius;
}

@fragment
fn fs_main(v: Vertex) -> @location(0) vec4<f32> {
    let card = cards[v.index];
    let size = card.size_angle.xy;
    // A narrow window has less room for two prints side by side. Turn
    // their inner edges away from the viewer during the hand-off.
    let projection = card.crop_alpha.z;
    let x = v.local.x / abs(projection);
    let perspective = (1. - abs(projection)) * sign(projection) * 0.25;
    let pt = vec2(x, v.local.y * (1. + perspective * x / size.x));
    let uv = pt / size * card.crop_alpha.xy + vec2(0.5);
    let sample = textureSample(artwork, linear_sampler, uv);
    let radius = card.tint_radius.w;
    let d = rounded_box(pt, size * 0.5, radius);
    let aa = max(fwidth(d), 0.01);
    let mask = 1. - smoothstep(-aa * 0.55, aa * 0.55, d);
    let shadow_d = rounded_box(pt - vec2(-1.,4.), size * 0.5, radius);
    let shadow = card.crop_alpha.w * exp(-0.012 * pow(max(0., shadow_d), 2.));
    let base = card.tint_radius.rgb * (1.05 - 0.17 * uv.y);
    let color = mix(base, sample.rgb, sample.a);
    let rim = smoothstep(-card.edge.w - aa, -card.edge.w, d);
    let rgb = mix(color, card.edge.rgb, rim * min(card.edge.w, 0.86));
    return vec4(rgb * mask, mask + (1. - mask) * shadow);
}
