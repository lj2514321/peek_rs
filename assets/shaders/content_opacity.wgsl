struct Uniforms { rect: vec4<f32>, viewport_alpha: vec4<f32> };
@group(0) @binding(0) var before: texture_2d<f32>;
@group(0) @binding(1) var after: texture_2d<f32>;
@group(0) @binding(2) var<uniform> u: Uniforms;
@vertex fn vs_main(@builtin(vertex_index) id: u32) -> @builtin(position) vec4<f32> {
    let c = array(vec2(0.0, 0.0), vec2(2.0, 0.0), vec2(0.0, 2.0));
    let p = u.rect.xy + c[id] * u.rect.zw;
    return vec4(p / u.viewport_alpha.xy * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
}
@fragment fn fs_main(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let local = vec2<i32>(p.xy - u.rect.xy);
    return mix(textureLoad(before, local, 0), textureLoad(after, vec2<i32>(p.xy), 0), u.viewport_alpha.z);
}
