// Distance haze for the ray-traced path. Solari replaces the deferred lighting pass, which is
// where Bevy applies `DistanceFog`, so this re-applies the same fog as a premultiplied overlay
// in the transparent pass, using the depth prepass to find each pixel's distance.

import bevy_pbr::{
    render::{
        forward_io::VertexOutput,
        mesh_view_bindings::view,
        view_transformations::{position_ndc_to_world, frag_coord_to_ndc},
    },
    prepass::utils::prepass_depth,
};

struct Haze {
    // atmospheric extinction / inscattering coefficients (rgb)
    be: vec4<f32>,
    bi: vec4<f32>,
    // fog colour (rgb) and opacity (a)
    color: vec4<f32>,
    // sun glow colour, already scaled by the sun's intensity
    glow: vec4<f32>,
    // direction toward the sun (xyz) and glow exponent (w)
    sun: vec4<f32>,
    // x: mode (0 off, 1 atmospheric, 2 linear, 3 exponential), y/z: linear start/end
    params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> haze: Haze;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var depth = 0.0;
    @if(DEPTH_PREPASS) {
        depth = prepass_depth(in.position, 0u);
    }
    // depth 0 = far plane (sky dome has no prepass): the sky is never fogged.
    if (depth <= 0.0 || haze.params.x < 0.5) {
        discard;
    }
    let ndc = vec3<f32>(frag_coord_to_ndc(in.position).xy, depth);
    let ray = position_ndc_to_world(ndc) - view.world_position;
    let dist = length(ray);
    let dir = ray / max(dist, 1e-4);

    let col = haze.color.rgb + haze.glow.rgb * pow(max(dot(dir, haze.sun.xyz), 0.0), haze.sun.w);
    let mode = haze.params.x;
    var ext = vec3<f32>(0.0);
    var ins = vec3<f32>(0.0);
    if (mode < 1.5) {
        ext = 1.0 - exp(-dist * haze.be.rgb);
        ins = 1.0 - exp(-dist * haze.bi.rgb);
    } else if (mode < 2.5) {
        let f = clamp((dist - haze.params.y) / max(haze.params.z - haze.params.y, 1e-3), 0.0, 1.0);
        ext = vec3<f32>(f);
        ins = vec3<f32>(f);
    } else {
        let f = 1.0 - exp(-dist * haze.be.r);
        ext = vec3<f32>(f);
        ins = vec3<f32>(f);
    }
    let a = dot(ext, vec3<f32>(1.0 / 3.0)) * haze.color.a;
    return vec4<f32>(col * ins * haze.color.a, a);
}
