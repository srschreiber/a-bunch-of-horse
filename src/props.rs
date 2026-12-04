//! Living scenery outside the course, so the countryside isn't a painting: farm windmills and wind
//! turbines turning in the breeze, farmsteads (barn, silo, hay), a tractor working a field and puffing
//! smoke, a pickup stuck in the mud spinning its back wheels and flinging mud while a guy waves for
//! help, hot-air balloons drifting overhead, and crows circling. Spawned per race, all low-poly.

use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use rand::Rng;

use crate::track::{ground, heading_of, normal, v3, Track, RUNOFF};
use crate::GameState;

pub struct PropsPlugin;

impl Plugin for PropsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (spin, drive_tractors, stuck_trucks, drift_balloons, crows, flap, blobs, bob, sign_hits, bigfoot_hunts, client_bigfoots, tumbleweeds, train_smoke).run_if(in_state(GameState::Race)));
        if std::env::var("HORSE_PROPCAM").is_ok() {
            app.add_systems(PostUpdate, prop_cam.before(bevy::transform::TransformSystems::Propagate).run_if(in_state(GameState::Race)));
        }
    }
}

/// Debug (HORSE_PROPCAM): the camera tours these, a few seconds each.
#[derive(Component)]
pub struct PropView(pub f32);

/// Rotates about a local axis forever (rotors, wheels).
#[derive(Component)]
struct Spin {
    axis: Vec3,
    rate: f32,
}

/// Drives a stadium-shaped loop: up a field, U-turn, back down, U-turn.
#[derive(Component)]
struct Tractor {
    a: Vec2,
    dir: Vec2,
    len: f32,
    r: f32,
    s: f32,
    speed: f32,
    puff: f32,
}

#[derive(Component)]
struct StuckTruck {
    pos: Vec3,
    yaw: Quat,
    phase: f32,
    spray: f32,
    smoke: f32,
}

#[derive(Component)]
struct Balloon {
    c: Vec2,
    r: f32,
    h: f32,
    w: f32,
    phase: f32,
}

#[derive(Component)]
struct Crow {
    c: Vec2,
    r: f32,
    h: f32,
    w: f32,
    phase: f32,
}

/// Swings about local Z: crow wings, a waving arm.
#[derive(Component)]
struct Flap {
    side: f32,
    base: f32,
    amp: f32,
    rate: f32,
    phase: f32,
}

/// A short-lived particle: mud clods (fall), smoke and dust puffs (rise and grow).
#[derive(Component)]
struct Blob {
    vel: Vec3,
    life: f32,
    grow: f32,
    grav: f32,
}

#[derive(Resource)]
pub struct PropFx {
    pub ball: Handle<Mesh>,
    pub mud: Handle<StandardMaterial>,
    pub smoke: Handle<StandardMaterial>,
    pub dust: Handle<StandardMaterial>,
}

struct Kit {
    cube: Handle<Mesh>,
    cyl: Handle<Mesh>,
    ball: Handle<Mesh>,
    cone: Handle<Mesh>,
    gable: Handle<Mesh>,
    steel: Handle<StandardMaterial>,
    blade: Handle<StandardMaterial>,
    vane: Handle<StandardMaterial>,
    water: Handle<StandardMaterial>,
    white: Handle<StandardMaterial>,
    black: Handle<StandardMaterial>,
    tire: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    barn: Handle<StandardMaterial>,
    roof: Handle<StandardMaterial>,
    silo: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    mud: Handle<StandardMaterial>,
    skin: Handle<StandardMaterial>,
    denim: Handle<StandardMaterial>,
    flannel: Handle<StandardMaterial>,
    hay: Handle<StandardMaterial>,
    chrome: Handle<StandardMaterial>,
    yellow: Handle<StandardMaterial>,
}

fn col(mats: &mut Assets<StandardMaterial>, c: Color, rough: f32) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial { base_color: c, perceptual_roughness: rough, ..default() })
}

fn put(c: &mut ChildSpawnerCommands, mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, t: Transform) {
    c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), t));
}

/// A beam of thickness `th` from a to b.
fn beam(c: &mut ChildSpawnerCommands, k: &Kit, mat: &Handle<StandardMaterial>, a: Vec3, b: Vec3, th: f32) {
    let d = b - a;
    let len = d.length();
    if len < 1e-4 {
        return;
    }
    put(c, &k.cube, mat, Transform::from_translation((a + b) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, d / len)).with_scale(Vec3::new(th, len, th)));
}

/// A wheel on its own spinning pivot: tyre + a spoke bar so you can see it turn.
fn wheel(c: &mut ChildSpawnerCommands, k: &Kit, at: Vec3, d: f32, w: f32, rate: f32, hub: &Handle<StandardMaterial>) {
    c.spawn((Transform::from_translation(at), Visibility::default(), Spin { axis: Vec3::X, rate })).with_children(|p| {
        put(p, &k.cyl, &k.tire, Transform::from_rotation(Quat::from_rotation_z(PI / 2.0)).with_scale(Vec3::new(d, w, d)));
        for a in [0.0f32, PI / 2.0] {
            put(p, &k.cube, hub, Transform::from_rotation(Quat::from_rotation_x(a)).with_scale(Vec3::new(w + 0.04, d * 0.62, 0.16)));
        }
    });
}

/// Somewhere out in the countryside: `near..far` metres past the run-off, at least `clear` m from
/// the track (and its shortcuts) and from anything already placed. Returns the spot and the
/// direction back toward the track.
fn spot(track: &Track, rng: &mut impl Rng, used: &mut Vec<(Vec2, f32)>, near: f32, far: f32, clear: f32) -> Option<(Vec2, Vec2)> {
    for _ in 0..80 {
        let s = rng.gen_range(0.0..track.len);
        let (p, t) = track.point_at(s);
        let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        let q = p + normal(t) * side * (track.hw_s(s) + RUNOFF + rng.gen_range(near..far));
        if !clear_of_track(track, q, clear) {
            continue;
        }
        if used.iter().any(|(u, r)| u.distance(q) < r + clear) {
            continue;
        }
        used.push((q, clear));
        return Some((q, (p - q).normalize_or_zero()));
    }
    None
}

pub fn clear_of_track(track: &Track, q: Vec2, clear: f32) -> bool {
    track.dist(q) > 18.0 + RUNOFF + clear && !track.on_rails(q, 10.0 + clear.max(0.0)) && !track.branches.iter().any(|b| b.pts.iter().step_by(3).any(|bp| bp.distance(q) < b.half_w + 6.0 + clear))
}

pub fn spawn_props(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, track: &Track, cloud: bool) {
    let mut rng = rand::thread_rng();
    let k = Kit {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        cyl: meshes.add(Cylinder::new(0.5, 1.0)),
        ball: meshes.add(Sphere::new(0.5).mesh().ico(2).unwrap()),
        cone: meshes.add(Cone { radius: 0.5, height: 1.0 }),
        gable: meshes.add(Extrusion::new(Triangle2d::new(Vec2::new(-6.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(0.0, 4.2)), 15.9)),
        steel: col(mats, Color::srgb(0.62, 0.63, 0.65), 0.45),
        blade: col(mats, Color::srgb(0.85, 0.84, 0.8), 0.6),
        vane: col(mats, Color::srgb(0.75, 0.2, 0.15), 0.6),
        water: mats.add(StandardMaterial { base_color: Color::srgb(0.25, 0.4, 0.5), perceptual_roughness: 0.1, reflectance: 0.6, ..default() }),
        white: col(mats, Color::srgb(0.95, 0.95, 0.93), 0.7),
        black: col(mats, Color::srgb(0.07, 0.07, 0.08), 0.6),
        tire: col(mats, Color::srgb(0.06, 0.06, 0.06), 0.95),
        wood: col(mats, Color::srgb(0.45, 0.32, 0.2), 0.9),
        barn: col(mats, Color::srgb(0.62, 0.13, 0.1), 0.85),
        roof: col(mats, Color::srgb(0.3, 0.3, 0.32), 0.7),
        silo: col(mats, Color::srgb(0.7, 0.74, 0.78), 0.4),
        glass: mats.add(StandardMaterial { base_color: Color::srgb(0.2, 0.28, 0.32), perceptual_roughness: 0.08, reflectance: 0.8, ..default() }),
        mud: col(mats, Color::srgb(0.26, 0.17, 0.09), 0.35),
        skin: col(mats, Color::srgb(0.9, 0.68, 0.52), 0.7),
        denim: col(mats, Color::srgb(0.2, 0.28, 0.5), 0.9),
        flannel: col(mats, Color::srgb(0.75, 0.15, 0.12), 0.9),
        hay: col(mats, Color::srgb(0.9, 0.78, 0.38), 0.95),
        chrome: col(mats, Color::srgb(0.85, 0.85, 0.88), 0.2),
        yellow: col(mats, Color::srgb(0.95, 0.75, 0.1), 0.6),
    };
    commands.insert_resource(PropFx {
        ball: k.ball.clone(),
        mud: k.mud.clone(),
        smoke: mats.add(StandardMaterial { base_color: Color::srgba(0.22, 0.22, 0.24, 0.55), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() }),
        dust: mats.add(StandardMaterial { base_color: Color::srgba(0.55, 0.42, 0.28, 0.45), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() }),
    });
    if cloud {
        cloud_banks(commands, mats, &k, track, &mut rng);
        for br in track.branches.iter().filter(|b| b.kind == crate::track::Shortcut::SkyRoad) {
            sky_road(commands, meshes, mats, &k, track, br, &mut rng);
        }
        if let Some((s0, len)) = track.ramp {
            big_air_ramp(commands, meshes, mats, &k, track, s0, len);
        }
        return;
    }
    spawn_spooks(commands, meshes, mats, &k, track);
    let wind = Vec2::from_angle(rng.gen_range(0.0..TAU));
    let mut used: Vec<(Vec2, f32)> = vec![];
    let tractor_cols = [Color::srgb(0.12, 0.45, 0.15), Color::srgb(0.75, 0.12, 0.08), Color::srgb(0.9, 0.55, 0.1)];

    // Farmsteads: barn + silo + hay + a windmill, and a tractor working the field behind.
    let mut counts = [0usize; 5];
    for f in 0..5 {
        let Some((p, face)) = spot(track, &mut rng, &mut used, 25.0, 100.0, 22.0) else { continue };
        counts[0] += 1;
        farmstead(commands, &k, p, face, &mut rng);
        let side = normal(face);
        windmill(commands, &k, p + side * 16.0 - face * 4.0, wind, rng.gen_range(2.5..4.0));
        // the field: behind the barn (away from the track), rows running alongside it
        let r = 6.0;
        let len = rng.gen_range(40.0..60.0);
        let a = p - face * 26.0 - side * (len * 0.5);
        let corners = [a, a + side * len, a - face * 2.0 * r, a + side * len - face * 2.0 * r];
        if corners.iter().all(|c| clear_of_track(track, *c, 4.0)) {
            field(commands, meshes, mats, a, side, -face, len, r);
            let body = col(mats, tractor_cols[f % tractor_cols.len()], 0.5);
            tractor(commands, &k, &body, a, side, -face, len, r, rng.gen_range(0.0..200.0));
            counts[1] += 1;
        }
    }
    // A few lone windmills out in the pasture.
    for _ in 0..4 {
        if let Some((p, _)) = spot(track, &mut rng, &mut used, 15.0, 90.0, 8.0) {
            windmill(commands, &k, p, wind, rng.gen_range(2.5..4.5));
            counts[2] += 1;
        }
    }
    // A row of big wind turbines on the far hills.
    if let Some((p, face)) = spot(track, &mut rng, &mut used, 160.0, 320.0, 30.0) {
        let along = normal(face);
        for i in 0..5 {
            let q = p + along * (i as f32 - 2.0) * 70.0 + face * rng.gen_range(-15.0..15.0);
            if clear_of_track(track, q, 30.0) {
                turbine(commands, &k, q, wind, rng.gen_range(0.9..1.3), rng.gen_range(0.0..TAU));
            }
        }
    }
    // Stuck pickups (somebody tried a shortcut).
    for _ in 0..3 {
        if let Some((p, face)) = spot(track, &mut rng, &mut used, 2.0, 25.0, 12.0) {
            counts[3] += 1;
            let paint = col(mats, Color::hsl(rng.gen_range(0.0..360.0), rng.gen_range(0.3..0.7), rng.gen_range(0.3..0.5)), 0.35);
            stuck_truck(commands, &k, &paint, p, face, &mut rng);
        }
    }
    if std::env::var("HORSE_AUTOPLAY").is_ok() {
        println!("[horse] props: farms={} tractors={} windmills={} trucks={}", counts[0], counts[1], counts[2], counts[3]);
    }
    // The sky road: plank deck on a cloud of party balloons, and the trampoline that gets you up there.
    for br in track.branches.iter().filter(|b| b.kind == crate::track::Shortcut::SkyRoad) {
        sky_road(commands, meshes, mats, &k, track, br, &mut rng);
    }
    if let Some((s0, len)) = track.ramp {
        big_air_ramp(commands, meshes, mats, &k, track, s0, len);
    }
    // Hot-air balloons drifting around the course.
    let centre = track.pts.iter().fold(Vec2::ZERO, |a, p| a + *p) / track.pts.len() as f32;
    for i in 0..3 {
        let env = col(mats, Color::hsl(rng.gen_range(0.0..360.0), 0.8, 0.55), 0.6);
        let band = col(mats, Color::hsl(rng.gen_range(0.0..360.0), 0.85, 0.6), 0.6);
        let r = rng.gen_range(200.0..420.0);
        let h = ground(centre) + rng.gen_range(70.0..120.0);
        let ph = i as f32 * 2.1 + rng.gen_range(0.0..1.0);
        balloon(commands, &k, &env, &band, Balloon { c: centre, r, h, w: rng.gen_range(0.006..0.012) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 }, phase: ph });
    }
    // Crows circling over the fields.
    for _ in 0..4 {
        let s = rng.gen_range(0.0..track.len);
        let (p, t) = track.point_at(s);
        let c = p + normal(t) * rng.gen_range(-60.0..60.0);
        let h = ground(c) + rng.gen_range(18.0..35.0);
        for j in 0..rng.gen_range(4..8) {
            crow(commands, &k, Crow { c, r: rng.gen_range(10.0..22.0), h: h + rng.gen_range(-3.0..3.0), w: rng.gen_range(0.35..0.55), phase: j as f32 * 0.9 + rng.gen_range(0.0..0.4) }, rng.gen_range(0.0..TAU));
        }
    }
}

/// Something a horse can run into (signs by the track). Signs get knocked flat by a horse at speed:
/// the horse loses a chunk of speed and a little health, and the sign stays down.
#[derive(Component)]
pub struct Solid {
    pub r: f32,
    pub down: bool,
    tip: f32,
}

impl Solid {
    pub fn sign(r: f32) -> Self {
        Solid { r, down: false, tip: 0.0 }
    }
}

#[allow(clippy::type_complexity)]
fn sign_hits(
    time: Res<Time>,
    mut horses: Query<(Entity, &mut crate::race::Horse)>,
    mut signs: Query<(&mut Solid, &mut Transform)>,
    mut callout: ResMut<crate::race::Callout>,
    mut feed: ResMut<crate::race::Feed>,
    mut shake: ResMut<crate::race::CamShake>,
    mut sfx: ResMut<crate::audio::SfxQueue>,
    mut commands: Commands,
    fx: Option<Res<PropFx>>,
    mut hurt: Local<std::collections::HashMap<Entity, f32>>,
) {
    let dt = time.delta_secs();
    let mut rng = rand::thread_rng();
    for (mut s, mut tr) in &mut signs {
        // falling over: tip back to flat over a quarter second
        if s.down && s.tip < 1.0 {
            let step = (dt * 4.0).min(1.0 - s.tip);
            s.tip += step;
            tr.rotate_local_x(-1.45 * step);
        }
        if s.down {
            continue;
        }
        let p = tr.translation.xz();
        for (e, mut h) in &mut horses {
            let reach = s.r + 0.8 * h.stats.scale;
            if h.fall_t > 0.0 || h.air() > 1.6 || h.pos.distance(p) > reach {
                continue;
            }
            s.down = true;
            // (one sign is enough: the next few just fall over)
            let now = time.elapsed_secs();
            if now - hurt.insert(e, now).unwrap_or(-9.0) < 4.0 {
                break;
            }
            let crash = h.speed.abs() > 8.0;
            // shoved into it? the crash (and its points) belong to whoever shoved
            let pusher = h.bumped_by.filter(|_| h.bumped_t > 0.0);
            if crash && pusher.is_some() {
                h.tag_hit(pusher);
                h.health -= 10.0 * h.stats.armor[1];
            }
            let ow = h.stats.ram();
            h.speed *= if h.plowing() { 0.9 } else { 1.0 - 0.5 * ow };
            if crash && !h.plowing() {
                h.health -= 8.0 * ow * h.stats.armor[1];
                h.trap_t = h.trap_t.max(0.35 * ow);
            }
            sfx.0.push((crate::audio::Sfx::Thud, p));
            if let Some(fx) = fx.as_deref() {
                for _ in 0..8 {
                    let v = Vec3::new(rng.gen_range(-4.0..4.0), rng.gen_range(2.0..6.0), rng.gen_range(-4.0..4.0));
                    spawn_blob(&mut commands, fx, &fx.dust, tr.translation + Vec3::Y * 1.5, v, rng.gen_range(0.25..0.5), 1.0, -0.2, 12.0);
                }
            }
            if h.human {
                shake.add(h.slot, 0.7);
                callout.say_to(h.slot, ["SIGN TO THE FACE", "READ THE SIGN. DON'T EAT IT.", "that sign was load-bearing"][rng.gen_range(0..3)], Color::srgb(1.0, 0.3, 0.25), 1.2);
            } else if rng.gen_bool(0.3) {
                feed.push(format!("{} flattened a sign", h.name));
            }
            break;
        }
    }
}

/// Gentle up-and-down bob (sky road balloons).
#[derive(Component)]
struct Bob {
    base: Vec3,
    amp: f32,
    phase: f32,
}

#[allow(clippy::too_many_arguments)]
fn sky_road(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, k: &Kit, track: &Track, br: &crate::track::Branch, rng: &mut impl Rng) {
    let bw = br.half_w;
    let plank = mats.add(StandardMaterial { base_color: Color::srgb(0.62, 0.45, 0.28), perceptual_roughness: 0.9, cull_mode: None, ..default() });
    let under = mats.add(StandardMaterial { base_color: Color::srgb(0.35, 0.25, 0.16), perceptual_roughness: 0.9, cull_mode: None, ..default() });
    commands.spawn((Mesh3d(meshes.add(br.ribbon(None, -bw, bw, 0.05))), MeshMaterial3d(plank), DespawnOnExit(GameState::Race)));
    commands.spawn((Mesh3d(meshes.add(br.ribbon(None, -bw - 0.2, bw + 0.2, -0.45))), MeshMaterial3d(under.clone()), DespawnOnExit(GameState::Race)));
    let red = col(mats, Color::srgb(0.9, 0.15, 0.12), 0.6);
    let balloon_cols: Vec<Handle<StandardMaterial>> = [0.0f32, 30.0, 55.0, 120.0, 200.0, 280.0, 320.0]
        .iter()
        .map(|h| mats.add(StandardMaterial { base_color: Color::hsl(*h, 0.85, 0.55), perceptual_roughness: 0.25, reflectance: 0.5, ..default() }))
        .collect();
    let string = col(mats, Color::srgb(0.9, 0.9, 0.9), 0.8);
    let y_at = |s: f32| {
        let i = br.cum.partition_point(|&c| c <= s).saturating_sub(1).min(br.n() - 1);
        br.elev[i]
    };
    // rails: posts with a red rope, both sides
    let mut s = 1.0;
    let mut prev: [Option<Vec3>; 2] = [None, None];
    while s < br.len {
        let (p, t) = br.point_at(s);
        let y = y_at(s);
        for (si, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let q = p + normal(t) * side * (bw + 0.1);
            let top = v3(q, y + 1.1);
            commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(k.white.clone()), Transform::from_translation(v3(q, y + 0.55)).with_scale(Vec3::new(0.14, 1.1, 0.14)), DespawnOnExit(GameState::Race)));
            if let Some(a) = prev[si] {
                let d = top - a;
                commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(red.clone()), Transform::from_translation((a + top) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Z, d.normalize())).with_scale(Vec3::new(0.08, 0.08, d.length())), DespawnOnExit(GameState::Race)));
            }
            prev[si] = Some(top);
        }
        s += 4.0;
    }
    // balloon bunches holding it up (fewer near the ground at the far end)
    let mut s = 3.0;
    let mut side = 1.0f32;
    while s < br.len - 8.0 {
        let (p, t) = br.point_at(s);
        let y = y_at(s);
        let q = p + normal(t) * side * (bw + 0.1);
        let anchor = v3(q, y + 1.1);
        for j in 0..3 {
            let off = Vec3::new(rng.gen_range(-1.2..1.2), 0.0, rng.gen_range(-1.2..1.2)) + normal(t).extend(0.0).xzy() * side * 1.2;
            let top = anchor + Vec3::Y * (6.0 + j as f32 * 1.3 + rng.gen_range(0.0..1.5)) + off;
            commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(string.clone()), Transform::from_translation((anchor + top) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, (top - anchor).normalize())).with_scale(Vec3::new(0.03, (top - anchor).length(), 0.03)), DespawnOnExit(GameState::Race)));
            let m = balloon_cols[rng.gen_range(0..balloon_cols.len())].clone();
            let base = top + Vec3::Y * 1.2;
            commands.spawn((Mesh3d(k.ball.clone()), MeshMaterial3d(m), Transform::from_translation(base).with_scale(Vec3::new(2.0, 2.4, 2.0)), Bob { base, amp: 0.35, phase: rng.gen_range(0.0..TAU) }, DespawnOnExit(GameState::Race)));
        }
        side = -side;
        s += 7.0;
    }

    // the trampoline: on the dirt just before the take-off
    let (tp, tt) = track.trampoline(br);
    let ty = ground(tp);
    let blue = col(mats, Color::srgb(0.15, 0.45, 0.95), 0.4);
    root(commands, Transform::from_translation(v3(tp, ty)).with_rotation(Quat::from_rotation_y(heading_of(tt)))).with_children(|c| {
        put(c, &k.cyl, &k.black, Transform::from_xyz(0.0, 0.62, 0.0).with_scale(Vec3::new(5.6, 0.06, 5.6)));
        for i in 0..16 {
            let a = i as f32 / 16.0 * TAU;
            let d = Vec3::new(a.cos(), 0.0, a.sin());
            put(c, &k.cube, &blue, Transform::from_translation(d * 3.05 + Vec3::Y * 0.62).with_rotation(Quat::from_rotation_y(-a)).with_scale(Vec3::new(0.35, 0.22, 1.3)));
            if i % 2 == 0 {
                put(c, &k.cube, &k.steel, Transform::from_translation(d * 2.95 + Vec3::Y * 0.3).with_scale(Vec3::new(0.12, 0.6, 0.12)));
            }
        }
        // yellow ring on the mat: aim here
        put(c, &k.cyl, &k.yellow, Transform::from_xyz(0.0, 0.66, 0.0).with_scale(Vec3::new(2.2, 0.02, 2.2)));
        put(c, &k.cyl, &k.black, Transform::from_xyz(0.0, 0.67, 0.0).with_scale(Vec3::new(1.7, 0.02, 1.7)));
    });
    // sign beside the dirt: "SKY ROAD" with an up arrow
    let sp = tp - tt * 30.0 + normal(tt) * br.side * (track.hw_s(br.s_a - 52.0) - track.hw_s(br.s_a - 52.0) * 0.55 + 4.0);
    let sy = ground(sp);
    let board = col(mats, Color::srgb(0.55, 0.2, 0.75), 0.5);
    root(commands, Transform::from_translation(v3(sp, sy)).with_rotation(Quat::from_rotation_y(heading_of(-tt)))).insert(Solid::sign(1.9)).with_children(|c| {
        put(c, &k.cube, &board, Transform::from_xyz(0.0, 3.2, 0.0).with_scale(Vec3::new(3.6, 2.2, 0.15)));
        put(c, &k.cube, &k.yellow, Transform::from_xyz(0.0, 3.0, 0.1).with_scale(Vec3::new(0.35, 1.3, 0.05)));
        for s in [-1.0f32, 1.0] {
            put(c, &k.cube, &k.yellow, Transform::from_xyz(0.25 * s, 3.6, 0.1).with_rotation(Quat::from_rotation_z(0.8 * s)).with_scale(Vec3::new(0.3, 0.8, 0.05)));
            put(c, &k.cube, &k.wood, Transform::from_xyz(1.4 * s, 1.1, 0.0).with_scale(Vec3::new(0.18, 2.2, 0.18)));
        }
    });
}

/// The big-air ski jump: a plank wedge the width of the dirt, glowing booster chevrons up the face,
/// flags on the lip and scaffolding underneath.
#[allow(clippy::too_many_arguments)]
fn big_air_ramp(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, k: &Kit, track: &Track, s0: f32, len: f32) {
    let steps = (len / 2.0) as usize;
    let mut pos: Vec<[f32; 3]> = vec![];
    let mut idx: Vec<u32> = vec![];
    // per station: 0 left top, 1 right top, 2 left bottom, 3 right bottom
    for i in 0..=steps {
        let s = s0 + len * i as f32 / steps as f32;
        let (p, t) = track.point_at(s);
        let w = track.hw_s(s) + 1.0;
        let base = track.elev_s(s);
        let top = base + track.ramp_h(s).max(0.02);
        let nn = normal(t);
        for (side, y) in [(-1.0f32, top), (1.0, top), (-1.0, base - 0.5), (1.0, base - 0.5)] {
            let q = p + nn * side * w;
            pos.push([q.x, y, q.y]);
        }
    }
    for i in 0..steps as u32 {
        let (a, b) = (i * 4, (i + 1) * 4);
        // top, then the two side walls
        idx.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
        idx.extend_from_slice(&[a + 2, a, b + 2, a, b, b + 2]);
        idx.extend_from_slice(&[a + 1, a + 3, b + 1, a + 3, b + 3, b + 1]);
    }
    // the lip's face
    let l = steps as u32 * 4;
    idx.extend_from_slice(&[l, l + 2, l + 1, l + 1, l + 2, l + 3]);
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_indices(Indices::U32(idx));
    mesh.duplicate_vertices();
    mesh.compute_flat_normals();
    let wood = mats.add(StandardMaterial { base_color: Color::srgb(0.6, 0.42, 0.24), perceptual_roughness: 0.85, cull_mode: None, ..default() });
    commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(wood), DespawnOnExit(GameState::Race)));
    // booster chevrons up the face (glowing; the ramp gives you the boost itself)
    let glow = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.6, 0.1), emissive: LinearRgba::rgb(5.0, 2.2, 0.2), ..default() });
    let mut s = s0 + 6.0;
    while s < s0 + len - 4.0 {
        let (p, t) = track.point_at(s);
        let y = track.elev_s(s) + track.ramp_h(s) + 0.05;
        let slope = ((track.ramp_h(s + 1.0) - track.ramp_h(s - 1.0)) / 2.0).atan();
        let rot = Quat::from_rotation_y(heading_of(t)) * Quat::from_rotation_x(-slope);
        for lane in [-0.5f32, 0.0, 0.5] {
            let c = p + normal(t) * lane * track.hw_s(s);
            for side in [-1.0f32, 1.0] {
                let off = rot * Vec3::new(0.55 * side, 0.0, 0.0);
                commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(glow.clone()), Transform::from_translation(v3(c, y) + off).with_rotation(rot * Quat::from_rotation_y(-0.7 * side)).with_scale(Vec3::new(0.35, 0.06, 1.6)), DespawnOnExit(GameState::Race)));
            }
        }
        s += 9.0;
    }
    // the run-up: chevrons the whole width of the road, and glowing arches that get closer together
    let hues: Vec<_> = (0..6)
        .map(|i| {
            let c = Color::hsl(i as f32 * 60.0, 1.0, 0.55);
            mats.add(StandardMaterial { base_color: c, emissive: LinearRgba::from(c) * 4.0, ..default() })
        })
        .collect();
    let mut s = s0 - track.run + 4.0;
    let mut row = 0;
    while s < s0 - 2.0 {
        let (p, t) = track.point_at(s);
        let pitch = -((track.elev_s(s + 2.0) - track.elev_s(s - 2.0)) / 4.0).atan();
        let rot = Quat::from_rotation_y(heading_of(t)) * Quat::from_rotation_x(pitch);
        for lane in [-0.66f32, 0.0, 0.66] {
            let c = p + normal(t) * lane * track.hw_s(s);
            for side in [-1.0f32, 1.0] {
                let off = rot * Vec3::new(1.15 * side, 0.0, 0.0);
                commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(glow.clone()), Transform::from_translation(v3(c, track.elev_s(s) + 0.12) + off).with_rotation(rot * Quat::from_rotation_y(-0.7 * side)).with_scale(Vec3::new(0.7, 0.08, 3.4)), DespawnOnExit(GameState::Race)));
            }
        }
        if row % 4 == 0 {
            let w = track.hw_s(s) + 2.0;
            let hue = &hues[row / 4 % 6];
            for i in 0..12 {
                let a = std::f32::consts::PI * (i as f32 + 0.5) / 12.0;
                let at = v3(p + normal(t) * a.cos() * w, track.elev_s(s) + a.sin() * 9.0 - 0.3);
                // (along the arch at this point)
                let along = v3(normal(t), 0.0) * -a.sin() * w + Vec3::Y * a.cos() * 9.0;
                let len = along.length() * std::f32::consts::PI / 12.0 * 1.06;
                commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(hue.clone()), Transform::from_translation(at).with_rotation(Quat::from_rotation_arc(Vec3::Y, along.normalize())).with_scale(Vec3::new(0.45, len, 0.45)), DespawnOnExit(GameState::Race)));
            }
        }
        s += 10.0;
        row += 1;
    }
    // somebody has parked a balloon where you're about to be
    let (at, _) = track.point_at(s0 + len + 115.0);
    let (env, band) = (col(mats, Color::srgb(0.9, 0.15, 0.12), 0.6), col(mats, Color::srgb(1.0, 0.8, 0.15), 0.6));
    balloon(commands, k, &env, &band, Balloon { c: at, r: 0.0, h: track.elev_s(s0 + len + 115.0) + 3.6, w: 0.0, phase: 0.0 });
    // flags on the lip, scaffold legs underneath it
    let (lp, lt) = track.point_at(s0 + len);
    let ly = track.elev_s(s0 + len);
    let w = track.hw_s(s0 + len) + 1.0;
    let red = col(mats, Color::srgb(0.9, 0.12, 0.1), 0.6);
    for side in [-1.0f32, 1.0] {
        let q = lp + normal(lt) * side * w;
        commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(k.white.clone()), Transform::from_translation(v3(q, ly + RAMP_TOP + 2.0)).with_scale(Vec3::new(0.15, 4.0, 0.15)), DespawnOnExit(GameState::Race)));
        commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(red.clone()), Transform::from_translation(v3(q, ly + RAMP_TOP + 3.4) + Vec3::Y * 0.0).with_rotation(Quat::from_rotation_y(heading_of(lt))).with_scale(Vec3::new(0.05, 0.9, 1.4)), DespawnOnExit(GameState::Race)));
    }
    for f in [0.55f32, 0.75, 0.95] {
        let s = s0 + len * f;
        let (p, t) = track.point_at(s);
        let top = track.elev_s(s) + track.ramp_h(s);
        for lane in [-0.8f32, 0.0, 0.8] {
            let q = p + normal(t) * lane * track.hw_s(s);
            commands.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(k.wood.clone()), Transform::from_translation(v3(q, (track.elev_s(s) + top) * 0.5)).with_scale(Vec3::new(0.3, top - track.elev_s(s), 0.3)), DespawnOnExit(GameState::Race)));
        }
    }
}

const RAMP_TOP: f32 = crate::track::RAMP_H;

/// Cloud Nine: big soft cloud banks below and beside the rainbow, a few drifting up past it.
fn cloud_banks(commands: &mut Commands, mats: &mut Assets<StandardMaterial>, k: &Kit, track: &Track, rng: &mut impl Rng) {
    let white = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 1.0, 1.0), emissive: LinearRgba::rgb(0.25, 0.25, 0.28), perceptual_roughness: 1.0, ..default() });
    let grey = mats.add(StandardMaterial { base_color: Color::srgb(0.88, 0.9, 0.96), perceptual_roughness: 1.0, ..default() });
    for i in 0..260 {
        let s = rng.gen_range(0.0..track.len);
        let (p, t) = track.point_at(s);
        let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        let lat = track.hw_s(s) + rng.gen_range(6.0..140.0);
        let q = p + normal(t) * side * lat;
        if track.dist(q) < track.hw_s(s) + 5.0 {
            continue;
        }
        let y = track.elev_s(s) + rng.gen_range(-18.0..6.0);
        let size = rng.gen_range(5.0..14.0);
        let m = if i % 3 == 0 { grey.clone() } else { white.clone() };
        root(commands, Transform::from_translation(v3(q, y))).with_children(|c| {
            for _ in 0..rng.gen_range(4..8) {
                let o = Vec3::new(rng.gen_range(-1.2..1.2), rng.gen_range(-0.3..0.5), rng.gen_range(-1.2..1.2)) * size;
                put(c, &k.ball, &m, Transform::from_translation(o).with_scale(Vec3::new(1.0, 0.6, 1.0) * size * rng.gen_range(0.7..1.3)));
            }
        });
    }
}

fn bob(time: Res<Time>, mut q: Query<(&Bob, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (b, mut tr) in &mut q {
        tr.translation = b.base + Vec3::Y * b.amp * (t * 1.3 + b.phase).sin();
    }
}

fn root<'a>(commands: &'a mut Commands<'_, '_>, t: Transform) -> EntityCommands<'a> {
    commands.spawn((t, Visibility::default(), DespawnOnExit(GameState::Race)))
}

fn windmill(commands: &mut Commands, k: &Kit, p: Vec2, wind: Vec2, rate: f32) {
    let h = 13.0;
    root(commands, Transform::from_translation(v3(p, ground(p)))).insert(PropView(22.0)).with_children(|c| {
        for (sx, sz) in [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            beam(c, k, &k.steel, Vec3::new(1.7 * sx, -0.6, 1.7 * sz), Vec3::new(0.3 * sx, h, 0.3 * sz), 0.14);
        }
        for lvl in [3.0f32, 6.5, 10.0] {
            let w = 1.7 - 1.4 * lvl / h;
            let cs = [(w, w), (w, -w), (-w, -w), (-w, w)];
            for i in 0..4 {
                let (a, b) = (cs[i], cs[(i + 1) % 4]);
                beam(c, k, &k.steel, Vec3::new(a.0, lvl, a.1), Vec3::new(b.0, lvl, b.1), 0.08);
            }
        }
        beam(c, k, &k.steel, Vec3::ZERO, Vec3::new(0.0, h, 0.0), 0.06); // pump rod
        put(c, &k.cube, &k.wood, Transform::from_xyz(0.0, h, 0.0).with_scale(Vec3::new(1.4, 0.15, 1.4)));
        // the head turns into the wind
        c.spawn((Transform::from_xyz(0.0, h + 0.6, 0.0).with_rotation(Quat::from_rotation_y(heading_of(wind))), Visibility::default())).with_children(|hd| {
            put(hd, &k.cube, &k.steel, Transform::from_scale(Vec3::new(0.5, 0.5, 1.2)));
            put(hd, &k.cube, &k.steel, Transform::from_xyz(0.0, 0.0, -1.7).with_scale(Vec3::new(0.08, 0.08, 2.4)));
            put(hd, &k.cube, &k.vane, Transform::from_xyz(0.0, 0.2, -3.1).with_scale(Vec3::new(0.05, 1.3, 1.7)));
            hd.spawn((Transform::from_xyz(0.0, 0.0, 0.75), Visibility::default(), Spin { axis: Vec3::Z, rate })).with_children(|r| {
                put(r, &k.cyl, &k.steel, Transform::from_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(0.4, 0.3, 0.4)));
                for i in 0..18 {
                    let rot = Quat::from_rotation_z(i as f32 / 18.0 * TAU);
                    put(r, &k.cube, &k.blade, Transform::from_translation(rot * Vec3::new(0.0, 1.4, 0.0)).with_rotation(rot * Quat::from_rotation_y(0.45)).with_scale(Vec3::new(0.42, 1.9, 0.03)));
                }
            });
        });
        // stock tank
        put(c, &k.cyl, &k.steel, Transform::from_xyz(3.2, 0.4, 0.5).with_scale(Vec3::new(4.0, 1.0, 4.0)));
        put(c, &k.cyl, &k.water, Transform::from_xyz(3.2, 0.86, 0.5).with_scale(Vec3::new(3.7, 0.05, 3.7)));
    });
}

fn turbine(commands: &mut Commands, k: &Kit, p: Vec2, wind: Vec2, rate: f32, start: f32) {
    root(commands, Transform::from_translation(v3(p, ground(p) - 1.0))).with_children(|c| {
        put(c, &k.cyl, &k.white, Transform::from_xyz(0.0, 31.0, 0.0).with_scale(Vec3::new(2.6, 64.0, 2.6)));
        put(c, &k.cyl, &k.white, Transform::from_xyz(0.0, 4.0, 0.0).with_scale(Vec3::new(3.4, 8.0, 3.4)));
        c.spawn((Transform::from_xyz(0.0, 63.0, 0.0).with_rotation(Quat::from_rotation_y(heading_of(wind))), Visibility::default())).with_children(|n| {
            put(n, &k.cube, &k.white, Transform::from_xyz(0.0, 0.0, -1.0).with_scale(Vec3::new(2.6, 2.6, 7.0)));
            n.spawn((Transform::from_xyz(0.0, 0.0, 3.0).with_rotation(Quat::from_rotation_z(start)), Visibility::default(), Spin { axis: Vec3::Z, rate })).with_children(|r| {
                put(r, &k.ball, &k.white, Transform::from_scale(Vec3::new(2.4, 2.4, 3.2)));
                for i in 0..3 {
                    let rot = Quat::from_rotation_z(i as f32 / 3.0 * TAU);
                    put(r, &k.cube, &k.white, Transform::from_translation(rot * Vec3::new(0.0, 14.0, 0.3)).with_rotation(rot * Quat::from_rotation_y(0.25)).with_scale(Vec3::new(1.7, 26.0, 0.35)));
                }
            });
        });
    });
}

fn farmstead(commands: &mut Commands, k: &Kit, p: Vec2, face: Vec2, rng: &mut impl Rng) {
    // the barn's big doors look at the track
    let yaw = Quat::from_rotation_y(heading_of(face));
    let y = ground(p);
    root(commands, Transform::from_translation(v3(p, y)).with_rotation(yaw)).insert(PropView(40.0)).with_children(|c| {
        put(c, &k.cube, &k.barn, Transform::from_xyz(0.0, 3.0, 0.0).with_scale(Vec3::new(12.0, 8.0, 16.0)));
        // gable + roof (the barn runs along local Z; gables on the front and back)
        put(c, &k.gable, &k.barn, Transform::from_xyz(0.0, 7.0, 0.0));
        for s in [-1.0f32, 1.0] {
            put(c, &k.cube, &k.roof, Transform::from_xyz(3.05 * s, 9.15, 0.0).with_rotation(Quat::from_rotation_z(-0.61 * s)).with_scale(Vec3::new(7.6, 0.3, 16.8)));
        }
        // doors with the white X, a hay loft window above
        put(c, &k.cube, &k.wood, Transform::from_xyz(0.0, 2.5, 8.03).with_scale(Vec3::new(5.0, 5.0, 0.1)));
        for s in [-1.0f32, 1.0] {
            put(c, &k.cube, &k.white, Transform::from_xyz(0.0, 2.5, 8.1).with_rotation(Quat::from_rotation_z(0.785 * s)).with_scale(Vec3::new(0.3, 6.8, 0.1)));
        }
        for (x, yy, w, h) in [(0.0, 5.0, 5.4, 0.3), (0.0, 0.0, 5.4, 0.3), (2.6, 2.5, 0.3, 5.0), (-2.6, 2.5, 0.3, 5.0)] {
            put(c, &k.cube, &k.white, Transform::from_xyz(x, yy, 8.1).with_scale(Vec3::new(w, h, 0.12)));
        }
        put(c, &k.cube, &k.black, Transform::from_xyz(0.0, 8.6, 8.03).with_scale(Vec3::new(1.6, 1.6, 0.1)));
        // silo
        put(c, &k.cyl, &k.silo, Transform::from_xyz(9.5, 7.0, -3.0).with_scale(Vec3::new(5.5, 16.0, 5.5)));
        put(c, &k.ball, &k.silo, Transform::from_xyz(9.5, 15.0, -3.0).with_scale(Vec3::new(5.5, 4.0, 5.5)));
        for yy in [3.0f32, 7.0, 11.0] {
            put(c, &k.cyl, &k.steel, Transform::from_xyz(9.5, yy, -3.0).with_scale(Vec3::new(5.6, 0.2, 5.6)));
        }
        // round hay bales
        for i in 0..rng.gen_range(3..6) {
            let x = -9.0 + rng.gen_range(-2.0..2.0);
            let z = -5.0 + i as f32 * 2.6;
            put(c, &k.cyl, &k.hay, Transform::from_xyz(x, 0.85, z).with_rotation(Quat::from_rotation_z(PI / 2.0) * Quat::from_rotation_x(rng.gen_range(-0.3..0.3))).with_scale(Vec3::new(1.9, 1.6, 1.9)));
        }
    });
}

/// A ploughed patch under the tractor's loop: furrows as light/dark stripes, draped over the hills.
#[allow(clippy::too_many_arguments)]
fn field(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, a: Vec2, dir: Vec2, side: Vec2, len: f32, r: f32) {
    let (nu, nv) = (30usize, 14usize);
    let (lo_u, hi_u) = (-r - 2.0, len + r + 2.0);
    let (lo_v, hi_v) = (-3.0, 2.0 * r + 3.0);
    let mut pos = vec![];
    let mut colr = vec![];
    for j in 0..=nv {
        for i in 0..=nu {
            let u = lo_u + (hi_u - lo_u) * i as f32 / nu as f32;
            let v = lo_v + (hi_v - lo_v) * j as f32 / nv as f32;
            let p = a + dir * u + side * v;
            pos.push([p.x, ground(p) + 0.3, p.y]);
            let stripe = ((v / 1.4).floor() as i32).rem_euclid(2) as f32;
            let k = 0.75 + 0.18 * stripe;
            colr.push([k, k * 0.95, k * 0.9, 1.0]);
        }
    }
    let mut idx = vec![];
    let w = (nu + 1) as u32;
    for j in 0..nv as u32 {
        for i in 0..nu as u32 {
            let q = j * w + i;
            idx.extend_from_slice(&[q, q + w, q + 1, q + 1, q + w, q + w + 1]);
        }
    }
    let n = pos.len();
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colr)
        .with_inserted_indices(Indices::U32(idx));
    mesh.compute_smooth_normals();
    commands.spawn((
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::srgb(0.42, 0.29, 0.17), perceptual_roughness: 1.0, cull_mode: None, ..default() })),
        DespawnOnExit(GameState::Race),
    ));
}

#[allow(clippy::too_many_arguments)]
fn tractor(commands: &mut Commands, k: &Kit, body: &Handle<StandardMaterial>, a: Vec2, dir: Vec2, side: Vec2, len: f32, r: f32, s0: f32) {
    let speed = 4.5;
    commands
        .spawn((Transform::default(), Visibility::default(), Tractor { a, dir, len, r, s: s0, speed, puff: 0.0 }, TractorSide(side), PropView(14.0), DespawnOnExit(GameState::Race)))
        .with_children(|c| {
            put(c, &k.cube, body, Transform::from_xyz(0.0, 1.25, 0.2).with_scale(Vec3::new(1.3, 0.8, 3.4)));
            put(c, &k.cube, body, Transform::from_xyz(0.0, 1.75, 1.15).with_scale(Vec3::new(1.05, 0.85, 1.9)));
            put(c, &k.cube, &k.black, Transform::from_xyz(0.0, 1.7, 2.11).with_scale(Vec3::new(0.95, 0.7, 0.05)));
            // cab
            for (x, z) in [(0.85, 0.2), (-0.85, 0.2), (0.85, -1.4), (-0.85, -1.4)] {
                put(c, &k.cube, &k.black, Transform::from_xyz(x, 2.6, z).with_scale(Vec3::new(0.09, 1.9, 0.09)));
            }
            put(c, &k.cube, body, Transform::from_xyz(0.0, 3.55, -0.6).with_scale(Vec3::new(2.0, 0.14, 2.0)));
            put(c, &k.cube, &k.glass, Transform::from_xyz(0.0, 2.7, 0.2).with_scale(Vec3::new(1.65, 1.4, 0.04)));
            // farmer in a straw hat
            put(c, &k.cube, &k.flannel, Transform::from_xyz(0.0, 2.45, -0.7).with_scale(Vec3::new(0.55, 0.7, 0.4)));
            put(c, &k.ball, &k.skin, Transform::from_xyz(0.0, 3.0, -0.7).with_scale(Vec3::splat(0.38)));
            put(c, &k.cyl, &k.hay, Transform::from_xyz(0.0, 3.17, -0.7).with_scale(Vec3::new(0.75, 0.05, 0.75)));
            put(c, &k.cyl, &k.hay, Transform::from_xyz(0.0, 3.27, -0.7).with_scale(Vec3::new(0.36, 0.2, 0.36)));
            // exhaust stack
            put(c, &k.cyl, &k.black, Transform::from_xyz(0.35, 2.7, 1.6).with_scale(Vec3::new(0.16, 1.5, 0.16)));
            // wheels: big rear, small front (rolling forward: positive spin about X)
            for s in [-1.0f32, 1.0] {
                wheel(c, k, Vec3::new(1.0 * s, 1.0, -0.7), 2.0, 0.6, speed / 1.0, &k.yellow);
                wheel(c, k, Vec3::new(0.75 * s, 0.55, 1.6), 1.1, 0.35, speed / 0.55, &k.yellow);
            }
            // harrow on the back
            beam(c, k, &k.steel, Vec3::new(0.0, 0.7, -1.4), Vec3::new(0.0, 0.5, -2.6), 0.12);
            put(c, &k.cube, &k.vane, Transform::from_xyz(0.0, 0.45, -2.9).with_scale(Vec3::new(3.0, 0.25, 0.7)));
            for i in 0..7 {
                put(c, &k.cube, &k.steel, Transform::from_xyz(-1.35 + i as f32 * 0.45, 0.2, -2.95).with_scale(Vec3::new(0.06, 0.5, 0.06)));
            }
        });
}

/// The other axis of the tractor's field (which way the U-turns go).
#[derive(Component)]
struct TractorSide(Vec2);

fn stuck_truck(commands: &mut Commands, k: &Kit, paint: &Handle<StandardMaterial>, p: Vec2, face: Vec2, rng: &mut impl Rng) {
    let y = ground(p);
    // sideways to the track, so you see the wheels spin and the mud fly
    let along = normal(face) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
    let yaw = Quat::from_rotation_y(heading_of(along));
    // the mud hole
    commands.spawn((Mesh3d(k.ball.clone()), MeshMaterial3d(k.mud.clone()), Transform::from_translation(v3(p, y - 0.05)).with_rotation(yaw).with_scale(Vec3::new(8.0, 0.45, 12.0)), DespawnOnExit(GameState::Race)));
    for _ in 0..6 {
        let o = Vec2::new(rng.gen_range(-6.0..6.0), rng.gen_range(-8.0..8.0));
        let q = p + o;
        commands.spawn((Mesh3d(k.ball.clone()), MeshMaterial3d(k.mud.clone()), Transform::from_translation(v3(q, ground(q))).with_scale(Vec3::new(1.6, 0.3, 1.2) * rng.gen_range(0.6..1.4)), DespawnOnExit(GameState::Race)));
    }
    let pos = v3(p, y - 0.45);
    commands
        .spawn((Transform::from_translation(pos).with_rotation(yaw), Visibility::default(), StuckTruck { pos, yaw, phase: rng.gen_range(0.0..TAU), spray: 0.0, smoke: 0.0 }, PropView(14.0), DespawnOnExit(GameState::Race)))
        .with_children(|c| {
            put(c, &k.cube, paint, Transform::from_xyz(0.0, 1.05, 0.0).with_scale(Vec3::new(2.0, 0.75, 5.3)));
            put(c, &k.cube, paint, Transform::from_xyz(0.0, 1.9, 0.35).with_scale(Vec3::new(1.9, 1.0, 1.8)));
            put(c, &k.cube, &k.glass, Transform::from_xyz(0.0, 2.05, 0.35).with_scale(Vec3::new(1.93, 0.55, 1.45)));
            put(c, &k.cube, &k.glass, Transform::from_xyz(0.0, 2.0, 1.26).with_rotation(Quat::from_rotation_x(-0.3)).with_scale(Vec3::new(1.75, 0.7, 0.05)));
            put(c, &k.cube, paint, Transform::from_xyz(0.0, 1.55, 1.95).with_scale(Vec3::new(1.95, 0.4, 1.4)));
            put(c, &k.cube, &k.chrome, Transform::from_xyz(0.0, 0.85, 2.7).with_scale(Vec3::new(2.05, 0.3, 0.2)));
            put(c, &k.cube, &k.chrome, Transform::from_xyz(0.0, 0.85, -2.7).with_scale(Vec3::new(2.05, 0.3, 0.2)));
            for s in [-1.0f32, 1.0] {
                put(c, &k.cube, paint, Transform::from_xyz(0.95 * s, 1.65, -1.5).with_scale(Vec3::new(0.1, 0.45, 2.3)));
                put(c, &k.cube, &k.yellow, Transform::from_xyz(0.6 * s, 1.55, 2.66).with_scale(Vec3::new(0.35, 0.18, 0.05)));
            }
            put(c, &k.cube, paint, Transform::from_xyz(0.0, 1.65, -2.6).with_scale(Vec3::new(1.9, 0.45, 0.1)));
            // a spare tyre and a cooler in the bed
            put(c, &k.cyl, &k.tire, Transform::from_xyz(0.2, 1.55, -1.0).with_scale(Vec3::new(1.0, 0.3, 1.0)));
            put(c, &k.cube, &k.white, Transform::from_xyz(-0.4, 1.6, -2.0).with_scale(Vec3::new(0.7, 0.45, 0.45)));
            // rear-wheel drive: back wheels spin like crazy, fronts just twitch
            for s in [-1.0f32, 1.0] {
                wheel(c, k, Vec3::new(1.0 * s, 0.6, -1.7), 1.2, 0.45, 26.0, &k.chrome);
                wheel(c, k, Vec3::new(1.0 * s, 0.6, 1.75), 1.2, 0.45, 0.0, &k.chrome);
            }
        });
    // the owner, waving for a tow, and his buddy pushing
    let guy = p + face * 4.5 + along * 1.0;
    person(commands, k, guy, Quat::from_rotation_y(heading_of(face)), true);
    let pusher = p - along * 4.0;
    person(commands, k, pusher, Quat::from_rotation_y(heading_of(along)) * Quat::from_rotation_x(0.45), false);
}

fn person(commands: &mut Commands, k: &Kit, p: Vec2, rot: Quat, waving: bool) {
    root(commands, Transform::from_translation(v3(p, ground(p))).with_rotation(rot)).with_children(|c| {
        for s in [-1.0f32, 1.0] {
            put(c, &k.cube, &k.denim, Transform::from_xyz(0.14 * s, 0.45, 0.0).with_scale(Vec3::new(0.22, 0.9, 0.25)));
        }
        put(c, &k.cube, &k.flannel, Transform::from_xyz(0.0, 1.25, 0.0).with_scale(Vec3::new(0.62, 0.75, 0.36)));
        put(c, &k.ball, &k.skin, Transform::from_xyz(0.0, 1.85, 0.0).with_scale(Vec3::splat(0.4)));
        put(c, &k.cube, &k.vane, Transform::from_xyz(0.0, 2.04, 0.04).with_scale(Vec3::new(0.42, 0.14, 0.44)));
        put(c, &k.cube, &k.vane, Transform::from_xyz(0.0, 1.98, 0.3).with_scale(Vec3::new(0.38, 0.04, 0.25)));
        for s in [-1.0f32, 1.0] {
            let (base, amp, rate) = if waving && s > 0.0 { (2.6, 0.45, 7.0) } else if waving { (0.15, 0.0, 0.0) } else { (0.0, 0.0, 0.0) };
            let mut e = c.spawn((Transform::from_xyz(0.38 * s, 1.55, 0.0), Visibility::default(), Flap { side: s, base, amp, rate, phase: 0.0 }));
            e.with_children(|a| {
                // pushing: arms forward
                let t = if waving { Transform::from_xyz(0.0, -0.35, 0.0) } else { Transform::from_xyz(0.0, -0.1, 0.32).with_rotation(Quat::from_rotation_x(-1.3)) };
                put(a, &k.cube, &k.flannel, t.with_scale(Vec3::new(0.18, 0.7, 0.18)));
            });
        }
    });
}

fn balloon(commands: &mut Commands, k: &Kit, env: &Handle<StandardMaterial>, band: &Handle<StandardMaterial>, b: Balloon) {
    commands.spawn((Transform::default(), Visibility::default(), b, DespawnOnExit(GameState::Race))).with_children(|c| {
        put(c, &k.ball, env, Transform::from_xyz(0.0, 9.0, 0.0).with_scale(Vec3::new(13.0, 15.0, 13.0)));
        put(c, &k.ball, band, Transform::from_xyz(0.0, 9.5, 0.0).with_scale(Vec3::new(13.15, 4.0, 13.15)));
        put(c, &k.cone, env, Transform::from_xyz(0.0, 2.2, 0.0).with_rotation(Quat::from_rotation_x(PI)).with_scale(Vec3::new(8.0, 4.0, 8.0)));
        put(c, &k.cube, &k.wood, Transform::from_xyz(0.0, -2.2, 0.0).with_scale(Vec3::new(1.6, 1.2, 1.6)));
        for (x, z) in [(0.7, 0.7), (-0.7, 0.7), (0.7, -0.7), (-0.7, -0.7)] {
            beam(c, k, &k.black, Vec3::new(x, -1.6, z), Vec3::new(x * 2.5, 0.6, z * 2.5), 0.05);
        }
    });
}

fn crow(commands: &mut Commands, k: &Kit, c: Crow, flap_phase: f32) {
    commands.spawn((Transform::default(), Visibility::default(), c, DespawnOnExit(GameState::Race))).with_children(|b| {
        put(b, &k.cube, &k.black, Transform::from_scale(Vec3::new(0.25, 0.22, 0.7)));
        put(b, &k.cone, &k.yellow, Transform::from_xyz(0.0, 0.0, 0.42).with_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(0.1, 0.18, 0.1)));
        for s in [-1.0f32, 1.0] {
            b.spawn((Transform::from_xyz(0.12 * s, 0.05, 0.0), Visibility::default(), Flap { side: s, base: 0.1, amp: 0.7, rate: 9.0, phase: flap_phase })).with_children(|w| {
                put(w, &k.cube, &k.black, Transform::from_xyz(0.45 * s, 0.0, 0.0).with_scale(Vec3::new(0.9, 0.04, 0.4)));
            });
        }
    });
}

// ------------------------------------------------------------ systems

fn spin(time: Res<Time>, mut q: Query<(&Spin, &mut Transform)>) {
    let dt = time.delta_secs();
    for (s, mut t) in &mut q {
        if s.rate != 0.0 {
            t.rotate_local(Quat::from_axis_angle(s.axis, s.rate * dt));
        }
    }
}

fn spawn_blob(commands: &mut Commands, fx: &PropFx, mat: &Handle<StandardMaterial>, at: Vec3, vel: Vec3, size: f32, life: f32, grow: f32, grav: f32) {
    commands.spawn((
        Mesh3d(fx.ball.clone()),
        MeshMaterial3d(mat.clone()),
        Transform::from_translation(at).with_scale(Vec3::splat(size)),
        Blob { vel, life, grow, grav },
        DespawnOnExit(GameState::Race),
    ));
}

fn drive_tractors(time: Res<Time>, mut commands: Commands, fx: Option<Res<PropFx>>, mut q: Query<(&mut Tractor, &TractorSide, &mut Transform)>) {
    let dt = time.delta_secs();
    let mut rng = rand::thread_rng();
    for (mut t, side, mut tr) in &mut q {
        t.s += t.speed * dt;
        let (pos, head) = stadium_side(&t, side.0);
        let y = ground(pos);
        let pitch = ((ground(pos + head * 1.6) - ground(pos - head * 1.6)) / 3.2).atan();
        tr.translation = v3(pos, y);
        tr.rotation = Quat::from_rotation_y(heading_of(head)) * Quat::from_rotation_x(-pitch);
        let Some(fx) = fx.as_deref() else { continue };
        t.puff -= dt;
        if t.puff <= 0.0 {
            t.puff = 0.3;
            let stack = tr.transform_point(Vec3::new(0.35, 3.5, 1.6));
            spawn_blob(&mut commands, fx, &fx.smoke, stack, Vec3::new(rng.gen_range(-0.3..0.3), 2.2, rng.gen_range(-0.3..0.3)), 0.35, 2.4, 0.9, 0.0);
            // dust off the harrow
            let back = tr.transform_point(Vec3::new(rng.gen_range(-1.3..1.3), 0.3, -3.1));
            spawn_blob(&mut commands, fx, &fx.dust, back, Vec3::new(rng.gen_range(-0.5..0.5), 0.8, rng.gen_range(-0.5..0.5)), 0.6, 1.6, 1.1, 0.0);
        }
    }
}

fn stadium_side(t: &Tractor, side: Vec2) -> (Vec2, Vec2) {
    let (l, r, d) = (t.len, t.r, t.dir);
    let half = PI * r;
    let s = t.s.rem_euclid(2.0 * l + 2.0 * half);
    if s < l {
        (t.a + d * s, d)
    } else if s < l + half {
        let th = (s - l) / r;
        let c = t.a + d * l + side * r;
        (c + (-side * th.cos() + d * th.sin()) * r, (side * th.sin() + d * th.cos()).normalize())
    } else if s < 2.0 * l + half {
        (t.a + d * l + side * 2.0 * r - d * (s - l - half), -d)
    } else {
        let th = (s - 2.0 * l - half) / r;
        let c = t.a + side * r;
        (c + (side * th.cos() - d * th.sin()) * r, (-side * th.sin() - d * th.cos()).normalize())
    }
}

fn stuck_trucks(time: Res<Time>, mut commands: Commands, fx: Option<Res<PropFx>>, mut q: Query<(&mut StuckTruck, &mut Transform)>) {
    let dt = time.delta_secs();
    let t = time.elapsed_secs();
    let mut rng = rand::thread_rng();
    for (mut s, mut tr) in &mut q {
        let ph = s.phase;
        // revving: rocks back and forth in the rut, shudders side to side
        let rev = 0.6 + 0.4 * (t * 0.8 + ph).sin().max(0.0);
        tr.rotation = s.yaw * Quat::from_rotation_x((0.035 * (t * 9.0 + ph).sin() + 0.012 * (t * 23.0).sin()) * rev) * Quat::from_rotation_z(0.022 * (t * 13.0 + ph).sin() * rev);
        tr.translation = s.pos + Vec3::Y * 0.05 * (t * 17.0 + ph).sin() * rev;
        let Some(fx) = fx.as_deref() else { continue };
        let back = tr.rotation * Vec3::NEG_Z;
        let right = tr.rotation * Vec3::X;
        s.spray += dt * 32.0 * rev;
        while s.spray >= 1.0 {
            s.spray -= 1.0;
            let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
            let at = tr.transform_point(Vec3::new(1.0 * side, 0.35, -2.1));
            let v = back * rng.gen_range(5.0..11.0) + Vec3::Y * rng.gen_range(3.0..7.5) + right * rng.gen_range(-1.5..1.5);
            spawn_blob(&mut commands, fx, &fx.mud, at, v, rng.gen_range(0.15..0.35), 1.6, -0.1, 16.0);
        }
        s.smoke -= dt;
        if s.smoke <= 0.0 {
            s.smoke = 0.18;
            let pipe = tr.transform_point(Vec3::new(-0.7, 0.75, -2.8));
            spawn_blob(&mut commands, fx, &fx.smoke, pipe, back * 1.5 + Vec3::Y * 1.2, 0.3, 1.8, 1.0, 0.0);
        }
    }
}

fn drift_balloons(time: Res<Time>, mut q: Query<(&Balloon, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (b, mut tr) in &mut q {
        let a = b.phase + b.w * t;
        let p = b.c + Vec2::from_angle(a) * b.r;
        tr.translation = v3(p, b.h + if b.r > 0.0 { 3.0 } else { 0.6 } * (t * 0.25 + b.phase).sin());
        tr.rotation = Quat::from_rotation_z(0.03 * (t * 0.4 + b.phase).sin()) * Quat::from_rotation_y(t * 0.05 + b.phase);
    }
}

fn crows(time: Res<Time>, mut q: Query<(&Crow, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (c, mut tr) in &mut q {
        let a = c.phase + c.w * t;
        let p = c.c + Vec2::from_angle(a) * c.r;
        let tangent = Vec2::from_angle(a + PI / 2.0);
        tr.translation = v3(p, c.h + 1.5 * (t * 0.9 + c.phase).sin());
        tr.rotation = Quat::from_rotation_y(heading_of(tangent)) * Quat::from_rotation_z(-0.35);
    }
}

fn flap(time: Res<Time>, mut q: Query<(&Flap, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (f, mut tr) in &mut q {
        tr.rotation = Quat::from_rotation_z(f.side * (f.base + f.amp * (t * f.rate + f.phase).sin()));
    }
}

fn blobs(time: Res<Time>, mut commands: Commands, mut q: Query<(Entity, &mut Blob, &mut Transform)>) {
    let dt = time.delta_secs();
    for (e, mut b, mut tr) in &mut q {
        b.life -= dt;
        b.vel.y -= b.grav * dt;
        b.vel *= 1.0 - 0.4 * dt;
        tr.translation += b.vel * dt;
        tr.scale = (tr.scale * (1.0 + b.grow * dt)).max(Vec3::splat(0.02));
        let landed = b.grav > 0.0 && b.vel.y < 0.0 && tr.translation.y < ground(Vec2::new(tr.translation.x, tr.translation.z));
        if b.life <= 0.0 || landed {
            commands.entity(e).despawn();
        }
    }
}

fn prop_cam(time: Res<Time>, props: Query<(&GlobalTransform, &PropView, Has<Bigfoot>)>, mut cam: Query<&mut Transform, With<crate::MainCamera>>) {
    let gags = std::env::var("HORSE_PROPCAM").as_deref() == Ok("gags");
    let all: Vec<(Vec3, f32, Vec3)> = props.iter().filter(|x| !gags || x.1.0 == 15.0).filter(|x| std::env::var("HORSE_PROPCAM").as_deref() != Ok("train") || x.1.0 == 24.0).filter(|x| x.2 == (std::env::var("HORSE_PROPCAM").as_deref() == Ok("bigfoot"))).map(|(g, v, _)| (g.translation(), v.0, g.rotation() * Vec3::Z)).collect();
    if all.is_empty() {
        return;
    }
    let t = time.elapsed_secs();
    let (p, d, f) = all[((t / 3.0) as usize) % all.len()];
    // Bigfoot: close, from in front, swinging side to side
    let bf = std::env::var("HORSE_PROPCAM").as_deref() == Ok("bigfoot");
    let (a, h, up) = if bf { (f.z.atan2(f.x) + (t * 0.8).sin() * 0.9, 0.35, 2.9) } else if gags { (f.z.atan2(f.x) + 0.4, 0.35, 4.5) } else { (t * 0.15, 0.45, 2.0) };
    let d = if gags { d * 1.25 } else { d };
    for mut c in &mut cam {
        *c = Transform::from_translation(p + Vec3::new(a.cos() * d, d * h, a.sin() * d)).looking_at(p + Vec3::Y * up, Vec3::Y);
    }
}

// ============================================================ Bigfoot (eliminator)

/// Sent out of the woods for whoever's in last place: sprints them down, flattens them, celebrates,
/// and runs off again.
#[derive(Component)]
pub struct Bigfoot {
    target: Entity,
    pos: Vec2,
    t: f32,
    /// seconds since the catch (-1 = still chasing)
    caught: f32,
    dir: Vec2,
    /// seconds on this rider's tail
    chase: f32,
}

/// How long you've got to pass somebody.
const CHASE: f32 = 8.0;

#[derive(Component)]
struct NeedsBody;

pub fn send_bigfoot(commands: &mut Commands, target: Entity, from: Vec2) {
    commands.spawn((
        Transform::from_translation(v3(from, ground(from))).with_scale(Vec3::splat(1.3)),
        Visibility::default(),
        Bigfoot { target, pos: from, t: 0.0, caught: -1.0, dir: Vec2::Y, chase: 0.0 },
        NeedsBody,
        PropView(7.5),
        DespawnOnExit(GameState::Race),
    ));
}

impl Bigfoot {
    pub fn celebrating(&self) -> bool {
        (0.0..1.5).contains(&self.caught)
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn bigfoot_hunts(
    time: Res<Time>,
    mut commands: Commands,
    server: Res<AssetServer>,
    mut feet: Query<(Entity, &mut Bigfoot, &mut Transform, Has<NeedsBody>)>,
    mut horses: Query<(Entity, &mut crate::race::Horse)>,
    mut race: ResMut<crate::race::RaceState>,
    mut callout: ResMut<crate::race::Callout>,
    mut feed: ResMut<crate::race::Feed>,
    mut shake: ResMut<crate::race::CamShake>,
    mut sfx: ResMut<crate::audio::SfxQueue>,
    net: Res<crate::net::Net>,
) {
    let dt = time.delta_secs().min(0.05);
    let client = net.is_client();
    let hunted: Vec<Entity> = feet.iter().filter(|f| f.1.caught < 0.0).map(|f| f.1.target).collect();
    for (e, mut b, mut tr, needs) in &mut feet {
        if needs {
            commands.entity(e).remove::<NeedsBody>().with_children(|c| crate::bigfoot::build(c, &server));
        }
        b.t += dt;
        if b.caught < 0.0 {
            // whoever's last is fine by him: pass somebody and he changes his mind
            if client {
                if horses.get(b.target).is_ok_and(|(_, h)| !h.doomed && h.eliminated.is_none()) {
                    match horses.iter().find(|(o, h)| h.doomed && h.eliminated.is_none() && !hunted.contains(o)) {
                        Some((o, _)) => b.target = o,
                        None => b.caught = 1.5,
                    }
                }
            } else if b.t < 25.0 {
                let mine = horses.get(b.target).map(|(_, h)| h.progress).unwrap_or(f32::MIN);
                let last = horses
                    .iter()
                    .filter(|(o, h)| !hunted.contains(o) && !h.doomed && h.eliminated.is_none() && h.finished.is_none() && h.progress < mine - 3.0)
                    .min_by(|a, b| a.1.progress.total_cmp(&b.1.progress))
                    .map(|(o, _)| o);
                if let Some(o) = last {
                    if let Ok((_, mut h)) = horses.get_mut(b.target) {
                        h.doomed = false;
                        callout.say_to(if h.human { h.slot } else { 255 }, "YOU PASSED SOMEBODY. he wants them now.", Color::srgb(0.35, 0.95, 0.45), 2.2);
                    }
                    if let Ok((_, mut h)) = horses.get_mut(o) {
                        h.doomed = true;
                        callout.say_to(if h.human { h.slot } else { 255 }, "BIGFOOT WANTS YOU NOW. PASS SOMEBODY!", RED_C, 2.5);
                        feed.push(format!("BIGFOOT has changed his mind. it's {} now.", h.name));
                    }
                    b.target = o;
                    b.chase = b.chase.min(CHASE - 4.0);
                }
            }
            b.chase += dt;
            let tgt = horses.get(b.target).ok().map(|(_, h)| (h.pos, h.speed, h.finished.is_some(), h.eliminated.is_some()));
            match tgt {
                Some((tp, tsp, finished, gone)) if !finished && !gone => {
                    let d = tp - b.pos;
                    let dist = d.length();
                    b.dir = d / dist.max(0.01);
                    // always faster than you, but he takes his time about it
                    let sp = (tsp.abs() + dist / (CHASE - b.chase).max(0.35)).max(20.0);
                    let step = b.dir * (sp * dt).min(dist);
                    b.pos += step;
                    if dist < 3.5 && !client {
                        b.caught = 0.0;
                        if let Ok((_, mut h)) = horses.get_mut(b.target) {
                            let h = &mut *h;
                            if h.human {
                                shake.add(h.slot, 2.0);
                                callout.say_to(h.slot, "BIGFOOT GOT YOU. (he's been waiting all race)", RED_C, 3.0);
                            }
                            let name = h.name.clone();
                            crate::race::eliminate(h, &mut race, &mut callout, &mut feed);
                            feed.push(format!("BIGFOOT flattened {name}"));
                        }
                        sfx.0.push((crate::audio::Sfx::Thud, b.pos));
                        sfx.0.push((crate::audio::Sfx::Boom, b.pos));
                    }
                }
                // they got away (finished) or are already out: give up
                Some((tp, _, _, true)) if client && tp.distance(b.pos) < 30.0 => b.caught = 0.0,
                _ => b.caught = 1.5,
            }
            let hop = (b.t * 14.0).sin().abs() * 0.5;
            tr.translation = v3(b.pos, ground(b.pos) + hop);
        } else {
            b.caught += dt;
            if b.caught < 1.5 {
                // victory: stomp up and down on the spot
                tr.translation = v3(b.pos, ground(b.pos) + (b.caught * 12.0).sin().abs() * 1.2);
            } else {
                // and off back into the trees
                let away = Vec2::new(-b.dir.y, b.dir.x);
                b.pos += away * 55.0 * dt;
                tr.translation = v3(b.pos, ground(b.pos) + (b.t * 14.0).sin().abs() * 0.5);
                b.dir = away;
                if b.caught > 6.0 {
                    commands.entity(e).despawn();
                    continue;
                }
            }
        }
        tr.rotation = Quat::from_rotation_y(heading_of(b.dir));
    }
}

const RED_C: Color = Color::srgb(1.0, 0.3, 0.25);


/// Online clients: the host picks who's doomed; send a Bigfoot after them locally (visual).
fn client_bigfoots(mut commands: Commands, net: Res<crate::net::Net>, horses: Query<(Entity, &crate::race::Horse)>, feet: Query<&Bigfoot>) {
    if !net.is_client() {
        return;
    }
    for (e, h) in &horses {
        if h.doomed && h.eliminated.is_none() && !feet.iter().any(|b| b.target == e) {
            let f = Vec2::new(h.heading.sin(), h.heading.cos());
            send_bigfoot(&mut commands, e, h.pos - f * 50.0 + Vec2::new(-f.y, f.x) * 45.0);
        }
    }
}
// ============================================================ spooks: tumbleweeds and rattlesnakes
//
// Laid out from a seed (the track length) and moved by the race clock, so every online peer has
// them in the same place at the same time without sending anything.

struct SpookLayout {
    /// tumbleweed crossings: (distance along the lap, cycle seconds, phase, direction)
    weeds: Vec<(f32, f32, f32, f32)>,
    /// rattlesnakes coiled on the dirt
    snakes: Vec<Vec2>,
}

const WEED_SPEED: f32 = 9.0;

fn spook_layout(track: &Track) -> SpookLayout {
    use rand::SeedableRng;
    let mut rng = rand::rngs::StdRng::seed_from_u64((track.len * 13.0) as u64 + 77);
    let clear = |s: f32| s > 180.0 && s < track.len - 120.0 && track.ramp.map_or(true, |(r0, rl)| s < r0 - track.run - 40.0 || s > r0 + rl + track.flight + 30.0);
    let mut weeds = vec![];
    for k in 0..12 {
        let s = track.len * (k as f32 + 0.5) / 12.0 + rng.gen_range(-40.0..40.0);
        if clear(s) {
            weeds.push((s, rng.gen_range(9.0..15.0), rng.gen_range(0.0..15.0), if rng.gen_bool(0.5) { 1.0 } else { -1.0 }));
        }
    }
    let mut snakes = vec![];
    for k in 0..6 {
        let s = track.len * (k as f32 + 0.25) / 6.0 + rng.gen_range(-30.0..30.0);
        if clear(s) {
            let (p, t) = track.point_at(s);
            snakes.push(p + normal(t) * rng.gen_range(-0.7..0.7) * track.hw_s(s));
        }
    }
    SpookLayout { weeds, snakes }
}

fn weed_pos(track: &Track, w: &(f32, f32, f32, f32), time: f32) -> Option<Vec2> {
    let (s, period, phase, dir) = *w;
    let half = track.hw_s(s) + 18.0;
    let cross = 2.0 * half / WEED_SPEED;
    let u = ((time + phase).rem_euclid(period.max(cross + 1.0))) / cross;
    if u > 1.0 {
        return None;
    }
    let (p, t) = track.point_at(s);
    Some(p + normal(t) * dir * (-half + 2.0 * half * u))
}

/// Where the spooks are right now, with how close a horse has to get to be bothered.
pub fn spook_spots(track: &Track, time: f32) -> Vec<(Vec2, f32)> {
    let l = spook_layout(track);
    let mut v: Vec<(Vec2, f32)> = l.weeds.iter().filter_map(|w| weed_pos(track, w, time)).map(|p| (p, 15.0)).collect();
    v.extend(l.snakes.iter().map(|p| (*p, 11.0)));
    v
}

/// Where the rattlesnakes are (they never move).
pub fn snake_spots(track: &Track) -> Vec<Vec2> {
    spook_layout(track).snakes
}

#[derive(Component)]
struct Tumbleweed(usize);

/// A ball of dry, springy twigs: long curls wound round and round, with loose ends sticking out.
fn tangle(seed: u64) -> Mesh {
    use rand::SeedableRng;
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let (mut pos, mut nor, mut col, mut idx) = (vec![], vec![], vec![], vec![]);
    for k in 0..150 {
        let mut any = || Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(-1.0..1.0), rng.gen_range(-1.0f32..1.0)).normalize_or(Vec3::Y);
        let (a, axis, b) = (any(), any(), any());
        let x = a;
        let y = axis.cross(a).normalize_or(b);
        let stray = k % 5 == 0;
        let turn = if stray { rng.gen_range(0.5..1.1) } else { rng.gen_range(1.2..3.2) };
        let r = if stray { 1.0 } else { 1.15 * rng.gen_range(0.35f32..1.0).sqrt() };
        let thick = rng.gen_range(0.012..0.03);
        let shade = rng.gen_range(0.55..1.25f32);
        let wob = rng.gen_range(0.0..TAU);
        const N: usize = 9;
        let at = |t: f32| {
            let ang = t * turn;
            let out = r * (1.0 + 0.1 * (t * 9.0 + wob).sin()) + if stray { 0.55 * t * t } else { 0.0 };
            (x * ang.cos() + y * ang.sin()) * out + b * 0.12 * (t * 5.0 + wob).sin()
        };
        let first = pos.len() as u32;
        for n in 0..=N {
            let t = n as f32 / N as f32;
            let p = at(t);
            let d = (at(t + 0.03) - at(t - 0.03)).normalize_or(Vec3::Y);
            let u = d.cross(p).normalize_or(Vec3::X);
            let w = d.cross(u);
            let g = thick * (1.1 - t * 0.8);
            // dark in the middle of the ball, bleached on the outside
            let c = shade * (0.25 + 0.75 * (p.length() / 1.2).min(1.2).powi(2));
            for q in 0..3 {
                let (s, co) = (q as f32 * TAU / 3.0).sin_cos();
                let o = u * co + w * s;
                pos.push((p + o * g).to_array());
                nor.push((o * 0.6 + p.normalize_or(Vec3::Y) * 0.6).normalize_or(Vec3::Y).to_array());
                col.push([0.52 * c, 0.36 * c, 0.17 * c, 1.0]);
            }
            if n < N {
                let i = first + 3 * n as u32;
                for q in 0..3 {
                    let q2 = (q + 1) % 3;
                    idx.extend([i + q, i + q2, i + 3 + q, i + 3 + q, i + q2, i + 3 + q2]);
                }
            }
        }
    }
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(bevy::mesh::Indices::U32(idx))
}

fn spawn_spooks(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, k: &Kit, track: &Track) {
    let l = spook_layout(track);
    let weed = mats.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.15, cull_mode: None, ..default() });
    let felt = col(mats, Color::srgb(0.3, 0.17, 0.08), 0.9);
    let tin = mats.add(StandardMaterial { base_color: Color::srgb(0.75, 0.76, 0.78), metallic: 0.9, perceptual_roughness: 0.35, ..default() });
    let bone = col(mats, Color::srgb(0.88, 0.84, 0.72), 0.8);
    let tangle = [meshes.add(tangle(3)), meshes.add(tangle(11)), meshes.add(tangle(29))];
    for idx in 0..l.weeds.len() {
        root(commands, Transform::from_translation(Vec3::new(0.0, -100.0, 0.0))).insert((Tumbleweed(idx), Visibility::Hidden)).with_children(|c| {
            put(c, &tangle[idx % 3], &weed, Transform::IDENTITY);
            // it picks things up along the way
            match idx % 4 {
                0 => {
                    let hat = Transform::from_xyz(0.75, 0.75, 0.2).with_rotation(Quat::from_rotation_z(-0.8));
                    put(c, &k.cyl, &felt, hat.with_scale(Vec3::new(1.0, 0.05, 1.0)));
                    put(c, &k.cyl, &felt, (hat * Transform::from_xyz(0.0, 0.2, 0.0)).with_scale(Vec3::new(0.5, 0.4, 0.55)));
                }
                1 => put(c, &k.cyl, &tin, Transform::from_xyz(-0.7, 0.6, 0.5).with_rotation(Quat::from_rotation_x(0.9)).with_scale(Vec3::new(0.3, 0.42, 0.3))),
                2 => {
                    // a cow skull
                    put(c, &k.ball, &bone, Transform::from_xyz(0.3, 0.9, 0.6).with_scale(Vec3::new(0.5, 0.42, 0.4)));
                    put(c, &k.ball, &bone, Transform::from_xyz(0.3, 0.82, 0.92).with_scale(Vec3::new(0.3, 0.26, 0.55)));
                    for s in [-1.0f32, 1.0] {
                        put(c, &k.ball, &bone, Transform::from_xyz(0.3 + 0.42 * s, 1.02, 0.5).with_rotation(Quat::from_rotation_z(0.5 * s)).with_scale(Vec3::new(0.6, 0.12, 0.12)));
                        put(c, &k.ball, &k.black, Transform::from_xyz(0.3 + 0.15 * s, 0.97, 0.78).with_scale(Vec3::splat(0.12)));
                    }
                }
                _ => {}
            }
        });
    }
    let scales = col(mats, Color::srgb(0.55, 0.45, 0.28), 0.8);
    let belly = col(mats, Color::srgb(0.85, 0.75, 0.5), 0.8);
    for p in &l.snakes {
        root(commands, Transform::from_translation(v3(*p, ground(*p)))).with_children(|c| {
            // a coil: two turns of beads, the head raised in the middle
            for j in 0..18 {
                let a = j as f32 * 0.7;
                let r = 0.55 - j as f32 * 0.018;
                put(c, &k.ball, if j % 3 == 0 { &belly } else { &scales }, Transform::from_xyz(a.cos() * r, 0.12 + j as f32 * 0.012, a.sin() * r).with_scale(Vec3::splat(0.22)));
            }
            put(c, &k.ball, &scales, Transform::from_xyz(0.0, 0.55, 0.0).with_scale(Vec3::new(0.2, 0.5, 0.2)));
            put(c, &k.ball, &scales, Transform::from_xyz(0.0, 0.82, 0.08).with_scale(Vec3::new(0.24, 0.16, 0.32)));
            put(c, &k.ball, &k.black, Transform::from_xyz(0.08, 0.86, 0.18).with_scale(Vec3::splat(0.05)));
            put(c, &k.ball, &k.black, Transform::from_xyz(-0.08, 0.86, 0.18).with_scale(Vec3::splat(0.05)));
            // the rattle, shaking
            c.spawn((Transform::from_xyz(0.45, 0.35, -0.2), Visibility::default(), Flap { side: 1.0, base: 0.0, amp: 0.5, rate: 40.0, phase: 0.0 })).with_children(|r| {
                for q in 0..4 {
                    put(r, &k.ball, &belly, Transform::from_xyz(0.0, q as f32 * 0.08, 0.0).with_scale(Vec3::new(0.12, 0.08, 0.12)));
                }
            });
        });
    }
}

fn tumbleweeds(time: Res<Time>, mut commands: Commands, fx: Option<Res<PropFx>>, race: Res<crate::race::RaceState>, track: Option<Res<Track>>, mut q: Query<(&Tumbleweed, &mut Transform, &mut Visibility)>, mut layout: Local<Option<(f32, SpookLayout)>>) {
    let Some(track) = track else { return };
    if layout.as_ref().map_or(true, |(len, _)| *len != track.len) {
        *layout = Some((track.len, spook_layout(&track)));
    }
    let Some((_, l)) = layout.as_ref() else { return };
    let t = race.time;
    for (w, mut tr, mut vis) in &mut q {
        let Some(weed) = l.weeds.get(w.0) else { continue };
        match weed_pos(&track, weed, t) {
            Some(p) => {
                *vis = Visibility::Inherited;
                // big loping bounces, every third one higher, kicking up dust where it lands
                let b = (t * 0.95 + w.0 as f32 * 0.37).rem_euclid(3.0);
                let u = b.fract();
                let high = if b < 1.0 { 2.1 } else { 0.9 };
                tr.translation = v3(p, ground(p) + 1.1 + 4.0 * u * (1.0 - u) * high);
                let squash = 0.2 * (1.0 - (u.min(1.0 - u) / 0.1).min(1.0));
                tr.scale = Vec3::splat(1.15 - squash * 0.5);
                if let Some(fx) = fx.as_deref().filter(|_| u * 1.06 < time.delta_secs()) {
                    for k in 0..5 {
                        let a = k as f32 * 1.26;
                        spawn_blob(&mut commands, fx, &fx.dust, v3(p, ground(p) + 0.3), Vec3::new(a.cos() * 2.2, 1.3, a.sin() * 2.2), 0.5, 0.9, 0.9, 1.0);
                    }
                }
                // rolling across
                let (_, tan) = track.point_at(weed.0);
                tr.rotation = Quat::from_axis_angle(v3(tan, 0.0).normalize_or(Vec3::Z), -weed.3 * t * WEED_SPEED / 1.0);
            }
            None => *vis = Visibility::Hidden,
        }
    }
}

/// Steam trains (the transformation) smoke like one.
fn train_smoke(time: Res<Time>, mut commands: Commands, fx: Option<Res<PropFx>>, horses: Query<&crate::race::Horse>, mut t: Local<f32>) {
    let Some(fx) = fx else { return };
    *t += time.delta_secs();
    if *t < 0.06 {
        return;
    }
    *t = 0.0;
    let mut rng = rand::thread_rng();
    for h in &horses {
        if h.plowing() && h.stats.form == crate::data::FORM_TRAIN {
            let f = Vec2::new(h.heading.sin(), h.heading.cos());
            let at = v3(h.pos + f * 2.9, ground(h.pos) + h.air() + 3.9);
            let drift = v3(f * h.speed * 0.8, 5.0) + Vec3::new(rng.gen_range(-0.8..0.8), 0.0, rng.gen_range(-0.8..0.8));
            spawn_blob(&mut commands, &fx, &fx.smoke, at, drift, 0.5, 0.8, 1.6, 0.0);
        }
    }
}
