// Native card RGBA follows a tessellated cylindrical surface. Homogeneous W
// keeps glyphs and cover art perspective-correct throughout the bend.
@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tone: vec2<f32>,
};
@vertex
fn vs_restore(@builtin(vertex_index) id: u32) -> Vertex {
    let corners = array(vec2(0.0, 0.0), vec2(2.0, 0.0), vec2(0.0, 2.0));
    var out: Vertex;
    out.position = vec4(corners[id] * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
    out.uv = corners[id];
    out.tone = vec2(1.0);
    return out;
}
@vertex
fn vs_curve(@location(0) position: vec4<f32>, @location(1) uv: vec2<f32>,
            @location(2) tone: vec2<f32>) -> Vertex {
    var out: Vertex;
    out.position = position;
    out.uv = uv;
    out.tone = tone;
    return out;
}
@fragment
fn fs_restore(in: Vertex) -> @location(0) vec4<f32> {
    return textureSample(source_texture, source_sampler, in.uv);
}
@fragment
fn fs_curve(in: Vertex) -> @location(0) vec4<f32> {
    let color = textureSample(source_texture, source_sampler, in.uv);
    return vec4(color.rgb * in.tone.x, color.a) * in.tone.y;
}
