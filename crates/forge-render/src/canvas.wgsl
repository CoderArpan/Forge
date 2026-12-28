struct Uniforms {
    // (origin_x_ndc, origin_y_ndc, size_x_ndc, size_y_ndc)
    rect_ndc: vec4<f32>,
    tint: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

@group(1) @binding(0)
var tile_tex: texture_2d<f32>;

@group(1) @binding(1)
var tile_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    // Two triangles forming a unit quad [0, 1] x [0, 1]
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let ndc_x = u.rect_ndc.x + c.x * u.rect_ndc.z;
    let ndc_y = u.rect_ndc.y - c.y * u.rect_ndc.w;

    var out: VsOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let tex_color = textureSample(tile_tex, tile_sampler, in.uv);
    return tex_color * u.tint;
}
