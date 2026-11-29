// Wind for the grass fields: rolling gusts sweep across the meadow (with a lighter sheen
// where the blades bend over) plus a fast per-blade flutter. uv.x = sway weight (0 root, 1 tip),
// uv.y = per-blade phase.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::globals,
};

struct GrassWind {
    strength: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind: GrassWind;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var wp = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));

    var sway = 0.0;
    var phase = 0.0;
    @if(VERTEX_UVS_A) {
        sway = vertex.uv.x;
        phase = vertex.uv.y;
    }
    let t = globals.time;
    let dir = normalize(vec2<f32>(0.82, 0.57));
    // two interfering gust fronts travelling downwind
    let g1 = dot(wp.xz, dir) * 0.055 - t * 1.25;
    let g2 = dot(wp.xz, vec2<f32>(-dir.y, dir.x)) * 0.031 + t * 0.4;
    let gust = clamp(0.5 + 0.5 * sin(g1) * (0.65 + 0.35 * sin(g2)), 0.0, 1.0);
    let flutter = sin(t * 6.3 + phase * 6.2832 + wp.x * 0.9) * 0.07 + sin(t * 9.7 + phase * 12.0) * 0.03;
    let bend = sway * sway * (0.12 + 0.6 * gust * gust) * wind.strength;
    let side = vec2<f32>(-dir.y, dir.x);
    wp.x += dir.x * bend + (side.x * flutter) * sway;
    wp.z += dir.y * bend + (side.y * flutter) * sway;
    wp.y -= bend * bend * 0.4;

    out.world_position = wp;
    out.position = position_world_to_clip(wp.xyz);
    @if(VERTEX_NORMALS) {
        // tip normals lean downwind so bent blades catch the light
        let n = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
        out.world_normal = normalize(n + vec3<f32>(dir.x, 0.0, dir.y) * bend * 0.8);
    }
    @if(VERTEX_UVS_A) {
        out.uv = vertex.uv;
    }
    @if(VERTEX_TANGENTS) {
        out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
    }
    @if(VERTEX_COLORS) {
        // gust sheen: bent-over blades show their lighter undersides
        out.color = vec4<f32>(vertex.color.rgb * (1.0 + 0.35 * gust * sway), vertex.color.a);
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = vertex_in.instance_index;
    }
    return out;
}
