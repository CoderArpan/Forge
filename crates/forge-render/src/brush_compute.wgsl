struct BrushUniforms {
    // (local_cx, local_cy, radius, hardness)
    dab: vec4<f32>,
    // (r, g, b, base_alpha)
    color: vec4<f32>,
    // (erase: 0.0 or 1.0, 0, 0, 0)
    flags: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: BrushUniforms;

@group(0) @binding(1)
var tile_tex: texture_storage_2d<rgba8unorm, read_write>;

@compute @workgroup_size(8, 8, 1)
fn cs_stamp_dab(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= 256u || gid.y >= 256u) {
        return;
    }

    let px = f32(gid.x) + 0.5;
    let py = f32(gid.y) + 0.5;
    let dx = px - u.dab.x;
    let dy = py - u.dab.y;
    let r = max(u.dab.z, 0.5);
    let dist2 = dx * dx + dy * dy;
    if (dist2 > r * r) {
        return;
    }

    let dist = sqrt(dist2);
    let norm = dist / r;
    let hard = clamp(u.dab.w, 0.0, 1.0);
    var edge: f32 = 1.0;
    if (hard >= 0.99) {
        edge = clamp(r - dist, 0.0, 1.0);
    } else if (norm > hard) {
        let t = clamp((norm - hard) / (1.0 - hard), 0.0, 1.0);
        edge = 1.0 - t * t * (3.0 - 2.0 * t);
    }

    let strength = u.color.a * edge;
    if (strength <= 0.0) {
        return;
    }

    let coords = vec2<i32>(i32(gid.x), i32(gid.y));
    let dst = textureLoad(tile_tex, coords);

    var out_color: vec4<f32>;
    if (u.flags.x > 0.5) {
        out_color = vec4<f32>(dst.rgb, clamp(dst.a * (1.0 - strength), 0.0, 1.0));
    } else {
        let sa = strength;
        let da = dst.a;
        let out_a = sa + da * (1.0 - sa);
        if (out_a <= 1e-6) {
            out_color = vec4<f32>(0.0);
        } else {
            let inv_a = 1.0 / out_a;
            let rgb = (u.color.rgb * sa + dst.rgb * da * (1.0 - sa)) * inv_a;
            out_color = vec4<f32>(rgb, out_a);
        }
    }

    textureStore(tile_tex, coords, out_color);
}
