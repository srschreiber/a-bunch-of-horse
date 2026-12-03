// Soft smoke, dust and flame. Drawn on plain spheres: the outline is dissolved with the view angle and
// rolling noise, so it reads as a lit puff rather than a ball. Fades where it meets the ground, right in
// front of the camera, and over its life (the mesh tag: low byte = how much is left, next byte = seed).

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_functions,
    mesh_view_bindings::{view, globals},
    view_transformations::depth_ndc_to_view_z,
};
import bevy_pbr::prepass::utils::prepass_depth;

struct Smoke {
    color: vec4<f32>,
    // xyz toward the sun, w = glow (0 = lit smoke, above = flame)
    sun: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> smoke: Smoke;

fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let x00 = mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let x10 = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let x01 = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let x11 = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var tag = 255u;
    var center = vec3<f32>(0.0);
    var size = 1.0;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        let t = mesh_functions::get_tag(in.instance_index);
        if t != 0u {
            tag = t;
        }
        let m = mesh_functions::get_world_from_local(in.instance_index);
        center = m[3].xyz;
        size = max(length(m[0].xyz), 0.01);
    }
    let left = f32(tag & 255u) / 255.0;
    let seed = f32((tag >> 8u) & 255u);

    let to_eye = view.world_position - in.world_position.xyz;
    let dist = length(to_eye);
    let n = normalize(in.world_normal);
    let facing = clamp(dot(n, to_eye / dist), 0.0, 1.0);

    let glow = smoke.sun.w;
    // flames lick upward, smoke just rolls
    let rise = select(0.5, 4.0, glow > 0.0);
    let p = (in.world_position.xyz - center) / size * 3.4 + vec3<f32>(seed * 3.7, -globals.time * rise, seed * 1.3);
    let billow = 0.62 * noise3(p) + 0.38 * noise3(p * 2.3 + 11.0);

    // thick in the middle, eaten away at the rim, and more so as it dies
    var body = facing * facing * 1.25 - (1.0 - billow) * (0.65 + 0.5 * (1.0 - left));
    if glow > 0.0 {
        // torn up toward the tip
        body -= max(n.y, 0.0) * (0.25 + 0.7 * (1.0 - billow));
    }
    var a = smoothstep(-0.08, 0.62, body) * smoothstep(0.0, 0.45, left) * smoothstep(0.0, 0.25, facing);

    @if(DEPTH_PREPASS) {
        let behind = -depth_ndc_to_view_z(prepass_depth(in.position, 0u));
        let here = -depth_ndc_to_view_z(in.position.z);
        a *= clamp((behind - here) / (0.15 + 0.35 * size), 0.0, 1.0);
    }
    a *= smoothstep(0.8, 4.0, dist);

    var col = smoke.color.rgb;
    if glow > 0.0 {
        // yellow core, orange body, red edges that go sooty at the end
        let heat = clamp(body * 1.1, 0.0, 1.0) * (0.35 + 0.65 * left);
        let edge = mix(vec3<f32>(0.55, 0.06, 0.01), col, smoothstep(0.0, 0.4, heat));
        col = mix(edge, col + vec3<f32>(0.25, 0.45, 0.2), smoothstep(0.45, 0.95, heat)) * glow * (0.4 + 0.8 * heat);
    } else {
        let bright = length(smoke.sun.xyz);
        let to_sun = smoke.sun.xyz / max(bright, 0.001);
        let sun = 0.5 + 0.5 * dot(n, to_sun);
        // sunlight leaking through when you look toward the sun
        let through = pow(clamp(dot(-to_eye / dist, to_sun), 0.0, 1.0), 6.0) * 0.5;
        col *= mix(vec3<f32>(0.42, 0.46, 0.58), vec3<f32>(1.25, 1.16, 1.0), sun * (0.55 + 0.6 * billow)) + through * vec3<f32>(1.0, 0.8, 0.5);
        col *= bright;
    }
    return vec4<f32>(col, a * smoke.color.a);
}
