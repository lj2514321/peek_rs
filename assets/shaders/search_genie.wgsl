// Real popover RGBA pixels, including glyphs and shadow, follow a curved funnel.
struct Uniforms {
    panel: vec4<f32>,
    source: vec4<f32>,
    viewport_progress_margin: vec4<f32>,
};
@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> u: Uniforms;
struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
fn vertex(position: vec2<f32>, uv: vec2<f32>) -> Vertex {
    var out: Vertex;
    out.position = vec4(position / u.viewport_progress_margin.xy * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
    out.uv = uv;
    return out;
}
@vertex
fn vs_restore(@builtin(vertex_index) id: u32) -> Vertex {
    let corners = array(vec2(0.0, 0.0), vec2(2.0, 0.0), vec2(0.0, 2.0));
    return vertex(corners[id] * u.viewport_progress_margin.xy, corners[id]);
}
@vertex
fn vs_genie(@builtin(vertex_index) id: u32) -> Vertex {
    let corners = array(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
                        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0));
    let cell = id / 6u;
    let grid = (vec2(f32(cell % 24u), f32(cell / 24u)) + corners[id % 6u]) / vec2(24.0, 64.0);
    let margin = u.viewport_progress_margin.w;
    let original = u.panel.xy - vec2(margin) + grid * (u.panel.zw + vec2(2.0 * margin));
    let local = (original - u.panel.xy) / u.panel.zw;
    let t = clamp(local, vec2(0.0), vec2(1.0));
    let raw_progress = u.viewport_progress_margin.z;
    let p = clamp(raw_progress, 0.0, 1.0);
    let travel = 1.0 - pow(1.0 - p, 2.4);
    let reveal = smoothstep(0.06 + 0.29 * (1.0 - t.y), 0.80 + 0.20 * (1.0 - t.y), p);
    // Force exact zero at rest: sin(pi) is not exact in f32.
    let envelope = select(sin(p * 3.14159265), 0.0, p <= 0.0 || p >= 1.0);
    let origin_width = u.source.z * 0.32;
    let width = mix(origin_width * (0.92 + 0.08 * t.y), u.panel.z, reveal);
    let source_center = u.source.x + u.source.z * 0.5;
    let center = mix(source_center - 20.0, u.panel.x + u.panel.z * 0.5, reveal)
        + sin(t.y * 3.14159265) * envelope * 28.0 * (1.0 - reveal);
    let source_y = u.source.y + u.source.w - 2.0;
    let stretch = 1.0 + max(0.0, raw_progress - 1.0) * 0.5;
    let position = vec2(
        center + (local.x - 0.5) * width,
        mix(source_y, u.panel.y, travel) + local.y * u.panel.w * (0.012 + 0.988 * travel) * stretch
            + sin(t.x * 3.14159265) * sin(t.y * 3.14159265) * envelope * 14.0
    );
    return vertex(position, original / u.viewport_progress_margin.xy);
}
@fragment
fn fs_restore(in: Vertex) -> @location(0) vec4<f32> {
    return textureSample(source_texture, source_sampler, in.uv);
}
@fragment
fn fs_genie(in: Vertex) -> @location(0) vec4<f32> {
    return textureSample(source_texture, source_sampler, in.uv) * smoothstep(0.0, 0.075, u.viewport_progress_margin.z);
}
