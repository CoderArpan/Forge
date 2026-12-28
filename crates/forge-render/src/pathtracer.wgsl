struct PathUniforms {
    // (width, height, tri_count, samples_per_pixel)
    dims: vec4<u32>,
    // (max_bounces, seed, 0, 0)
    params: vec4<u32>,
    // camera eye.xyz, tan_half_fov
    cam_eye: vec4<f32>,
    // camera forward.xyz, aspect
    cam_forward: vec4<f32>,
    // camera right.xyz, 0
    cam_right: vec4<f32>,
    // camera up.xyz, 0
    cam_up: vec4<f32>,
    // light_dir.xyz, 0
    light_dir: vec4<f32>,
};

struct PathTri {
    v0: vec4<f32>,
    v1: vec4<f32>,
    v2: vec4<f32>,
    color: vec4<f32>,
    // (metallic, roughness, emission, 0)
    material: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: PathUniforms;

@group(0) @binding(1)
var<storage, read> tris: array<PathTri>;

@group(0) @binding(2)
var out_tex: texture_storage_2d<rgba8unorm, write>;

fn pcg_hash(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn rand01(rng: ptr<function, u32>) -> f32 {
    *rng = pcg_hash(*rng);
    return f32(*rng) / 4294967296.0;
}

fn sky_color(dir: vec3<f32>) -> vec3<f32> {
    let t = clamp(dir.y * 0.5 + 0.5, 0.0, 1.0);
    let horizon = vec3<f32>(0.18, 0.21, 0.26);
    let zenith = vec3<f32>(0.42, 0.62, 0.90);
    var col = mix(horizon, zenith, t);
    let sun_dir = normalize(u.light_dir.xyz);
    let sun = pow(max(dot(dir, sun_dir), 0.0), 64.0);
    col += vec3<f32>(1.0, 0.95, 0.85) * sun * 1.5;
    return col;
}

fn ortho_basis(n: vec3<f32>) -> mat3x3<f32> {
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.z) < 0.999);
    let tangent = normalize(cross(up, n));
    let bitangent = cross(n, tangent);
    return mat3x3<f32>(tangent, bitangent, n);
}

fn sample_cosine_hemisphere(n: vec3<f32>, rng: ptr<function, u32>) -> vec3<f32> {
    let r1 = rand01(rng);
    let r2 = rand01(rng);
    let phi = 6.2831853 * r1;
    let cos_theta = sqrt(1.0 - r2);
    let sin_theta = sqrt(r2);
    let local_dir = vec3<f32>(cos(phi) * sin_theta, sin(phi) * sin_theta, cos_theta);
    return normalize(ortho_basis(n) * local_dir);
}

struct Hit {
    t: f32,
    normal: vec3<f32>,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    emission: f32,
};

fn intersect_scene(ro: vec3<f32>, rd: vec3<f32>, max_t: f32) -> Hit {
    var best = Hit(max_t, vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0), 0.0, 1.0, 0.0);

    // Analytical studio ground plane at y = -0.8
    if (abs(rd.y) > 1e-5) {
        let t_plane = (-0.8 - ro.y) / rd.y;
        if (t_plane > 0.001 && t_plane < best.t) {
            let p = ro + rd * t_plane;
            if (abs(p.x) < 12.0 && abs(p.z) < 12.0) {
                let cx = i32(floor(p.x * 1.5));
                let cz = i32(floor(p.z * 1.5));
                let checker = ((cx + cz) & 1) == 0;
                let base = select(vec3<f32>(0.14, 0.15, 0.18), vec3<f32>(0.22, 0.24, 0.28), checker);
                best = Hit(t_plane, vec3<f32>(0.0, 1.0, 0.0), base, 0.05, 0.75, 0.0);
            }
        }
    }

    let count = u.dims.z;
    for (var i = 0u; i < count; i++) {
        let tri = tris[i];
        let v0 = tri.v0.xyz;
        let e1 = tri.v1.xyz - v0;
        let e2 = tri.v2.xyz - v0;
        let pvec = cross(rd, e2);
        let det = dot(e1, pvec);
        if (abs(det) < 1e-6) {
            continue;
        }
        let inv_det = 1.0 / det;
        let tvec = ro - v0;
        let u_coord = dot(tvec, pvec) * inv_det;
        if (u_coord < 0.0 || u_coord > 1.0) {
            continue;
        }
        let qvec = cross(tvec, e1);
        let v_coord = dot(rd, qvec) * inv_det;
        if (v_coord < 0.0 || u_coord + v_coord > 1.0) {
            continue;
        }
        let t = dot(e2, qvec) * inv_det;
        if (t > 0.001 && t < best.t) {
            var n = normalize(cross(e1, e2));
            if (dot(n, rd) > 0.0) {
                n = -n;
            }
            best = Hit(t, n, tri.color.rgb, tri.material.x, tri.material.y, tri.material.z);
        }
    }
    return best;
}

@compute @workgroup_size(8, 8, 1)
fn cs_pathtrace(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= u.dims.x || gid.y >= u.dims.y) {
        return;
    }

    var rng = pcg_hash(gid.x + gid.y * 4096u + u.params.y * 16777216u);
    let spp = max(u.dims.w, 1u);
    let max_bounces = max(u.params.x, 1u);
    let sun_dir = normalize(u.light_dir.xyz);

    var accum = vec3<f32>(0.0);
    for (var s = 0u; s < spp; s++) {
        let jx = rand01(&rng) - 0.5;
        let jy = rand01(&rng) - 0.5;
        let ndc_x = ((f32(gid.x) + 0.5 + jx) / f32(u.dims.x)) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((f32(gid.y) + 0.5 + jy) / f32(u.dims.y)) * 2.0;

        let tan_half = u.cam_eye.w;
        let aspect = u.cam_forward.w;
        var rd = normalize(
            u.cam_forward.xyz
                + u.cam_right.xyz * (ndc_x * aspect * tan_half)
                + u.cam_up.xyz * (ndc_y * tan_half)
        );
        var ro = u.cam_eye.xyz;
        var throughput = vec3<f32>(1.0);
        var radiance = vec3<f32>(0.0);

        for (var b = 0u; b < max_bounces; b++) {
            let hit = intersect_scene(ro, rd, 1e6);
            if (hit.t >= 1e5) {
                radiance += throughput * sky_color(rd);
                break;
            }

            let hit_pos = ro + rd * hit.t + hit.normal * 0.0015;
            if (hit.emission > 0.0) {
                radiance += throughput * hit.albedo * hit.emission;
            }

            // Direct sun shadow ray with slight soft-shadow jitter
            let shadow_jitter = (vec3<f32>(rand01(&rng), rand01(&rng), rand01(&rng)) - 0.5) * 0.04;
            let shadow_dir = normalize(sun_dir + shadow_jitter);
            let ndotl = max(dot(hit.normal, shadow_dir), 0.0);
            if (ndotl > 0.0) {
                let shadow_hit = intersect_scene(hit_pos, shadow_dir, 1e4);
                if (shadow_hit.t >= 1e3) {
                    radiance += throughput * hit.albedo * vec3<f32>(1.6, 1.52, 1.38) * ndotl * 0.65;
                }
            }

            // Bounce: blend diffuse vs glossy reflection based on metallic/roughness
            let spec_prob = clamp(mix(0.08, 0.92, hit.metallic), 0.05, 0.95);
            if (rand01(&rng) < spec_prob) {
                let refl = reflect(rd, hit.normal);
                let fuzz = sample_cosine_hemisphere(hit.normal, &rng) * (hit.roughness * hit.roughness);
                rd = normalize(refl + fuzz);
                throughput *= mix(vec3<f32>(1.0), hit.albedo, hit.metallic);
            } else {
                rd = sample_cosine_hemisphere(hit.normal, &rng);
                throughput *= hit.albedo;
            }
            ro = hit_pos;
        }
        accum += radiance;
    }

    // Average, Reinhard tone map, and gamma encode
    var col = accum / f32(spp);
    col = col / (col + vec3<f32>(1.0));
    col = pow(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
    textureStore(out_tex, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(col, 1.0));
}
