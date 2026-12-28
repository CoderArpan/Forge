struct SceneUniforms {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    light_dir: vec4<f32>,
    eye_pos: vec4<f32>,
    // (metallic, roughness, emission, 0)
    material: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: SceneUniforms;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let wp = (u.model * vec4<f32>(in.pos, 1.0)).xyz;
    out.clip_pos = u.mvp * vec4<f32>(in.pos, 1.0);
    out.world_pos = wp;
    out.world_normal = normalize((u.model * vec4<f32>(in.normal, 0.0)).xyz);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let l = normalize(u.light_dir.xyz);
    let v = normalize(u.eye_pos.xyz - in.world_pos);
    let h = normalize(l + v);

    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_h = max(dot(n, h), 0.0);
    let n_dot_v = max(dot(n, v), 0.0);

    let metal = clamp(u.material.x, 0.0, 1.0);
    let rough = clamp(u.material.y, 0.05, 1.0);
    let emit = clamp(u.material.z, 0.0, 1.0);

    let shininess = max((1.0 - rough) * 96.0, 4.0);
    let fresnel = 0.04 + (1.0 - 0.04) * pow(1.0 - n_dot_v, 5.0);
    let spec = pow(n_dot_h, shininess) * (0.2 + 0.8 * fresnel) * (1.0 - rough * 0.65);

    let diffuse = (0.20 + 0.80 * n_dot_l) * (1.0 - metal * 0.6);
    let spec_tint = mix(vec3<f32>(1.0), in.color.rgb, metal);
    let rgb = in.color.rgb * (diffuse + emit) + spec * spec_tint;
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), in.color.a);
}
