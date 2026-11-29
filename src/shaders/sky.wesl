// Procedural sky: single-scattering style gradient (Rayleigh + Mie phase), a sun disc with
// limb darkening, and a drifting fbm cloud layer lit from the sun (with silver linings).
// HDR output, so the sun blooms.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::{view, globals},
};

struct Sky {
    sun_dir: vec4<f32>,
    // map tint (zenith colour basis), rgb linear; a = cloud cover 0..1
    tint: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sky: Sky;

const PI: f32 = 3.14159265;

fn hash2(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q += dot(q, q + 45.32);
    return fract(q.x * q.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var a = 0.5;
    var s = 0.0;
    let rot = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    for (var i = 0; i < 6; i++) {
        s += a * noise(p);
        p = rot * p * 2.03 + vec2<f32>(1.7, 9.2);
        a *= 0.5;
    }
    return s;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let d = normalize(in.world_position.xyz - view.world_position);
    let s = normalize(sky.sun_dir.xyz);
    let mu = dot(d, s);
    let up = max(d.y, 0.0);
    let t = globals.time;

    // --- atmosphere
    let tint = sky.tint.rgb;
    let zenith = tint * vec3<f32>(0.62, 0.8, 1.15);
    let horizon_col = mix(tint, vec3<f32>(1.0), 0.6) * 1.25;
    // optical depth grows toward the horizon
    let depth = 1.0 / (up + 0.045);
    let hz = clamp(1.0 - exp(-depth * 0.09), 0.0, 1.0);
    var col = mix(zenith, horizon_col, hz);
    // Rayleigh phase brightens around and opposite the sun
    let rayleigh = 0.75 * (1.0 + mu * mu);
    col *= 0.7 + 0.35 * rayleigh;
    // warm extinction near the horizon when the sun is low
    let low_sun = clamp(1.0 - s.y * 2.2, 0.0, 1.0);
    col = mix(col, col * vec3<f32>(1.25, 0.95, 0.7), hz * low_sun * 0.6);
    // Mie forward scattering: the hazy glow around the sun
    let g = 0.8;
    let mie = (1.0 - g * g) / (4.0 * PI * pow(1.0 + g * g - 2.0 * g * mu, 1.5));
    let sun_col = vec3<f32>(1.0, 0.86, 0.66);
    col += sun_col * mie * (0.25 + 0.5 * hz);

    // --- sun disc with limb darkening
    let disc = smoothstep(0.99955, 0.99975, mu);
    let limb = pow(clamp((mu - 0.99955) / 0.00045, 0.0, 1.0), 0.4);
    col += sun_col * disc * (18.0 + 30.0 * limb);

    // --- clouds on a plane above the world
    if (d.y > 0.0) {
        let p = d.xz / (d.y + 0.12) * 1.6 + vec2<f32>(t * 0.012, t * 0.006);
        let n = fbm(p);
        let cover = sky.tint.a;
        let c = smoothstep(0.62 - cover * 0.3, 0.9 - cover * 0.25, n);
        // self-shadowing: march a little toward the sun
        let n2 = fbm(p + s.xz * 0.08);
        let lit = clamp(0.55 + (n - n2) * 3.5, 0.15, 1.0);
        let silver = pow(max(mu, 0.0), 12.0) * (1.0 - c) * 2.5;
        var ccol = mix(vec3<f32>(0.55, 0.6, 0.72) * (tint + 0.4), vec3<f32>(1.35, 1.3, 1.22), lit);
        ccol = mix(ccol, ccol * vec3<f32>(1.2, 0.95, 0.75), low_sun * 0.5);
        ccol += sun_col * silver;
        let fade = smoothstep(0.0, 0.18, d.y);
        col = mix(col, ccol, c * fade * 0.92);
    } else {
        // below the horizon (hidden by terrain in races; the menus see it): distant
        // sun-baked plain fading into the haze at the horizon line
        let ground = tint * vec3<f32>(0.42, 0.33, 0.22) + vec3<f32>(0.05, 0.04, 0.02);
        let k = smoothstep(0.0, 0.25, -d.y);
        col = mix(horizon_col * 0.85, ground, k);
    }
    return vec4<f32>(col, 1.0);
}
