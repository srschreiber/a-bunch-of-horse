//! Level crossings (a steam train every so often; don't be on the rails) and tunnels through the rock.
//! Where they are comes from the map and where the trains are from the race clock, so nothing is sent.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::audio::{buf, normalize, play, t_of, wav, Noise, Sfx, SfxQueue};
use crate::props::PropFx;
use crate::race::*;
use crate::track::{ground, gv3, heading_of, normal, rock_mesh, v3, wfbm, Track};
use crate::GameState;

const RED: Color = Color::srgb(1.0, 0.3, 0.25);

/// How far from the middle of the road the trains come out of the rock.
const REACH: f32 = 60.0;
/// Seconds between trains, and how fast they go.
const EVERY: f32 = 19.0;
const SPEED: f32 = 27.0;
const CARS: usize = 6;
const CAR: f32 = 10.0;
/// The lights flash this long before it reaches the road.
const WARN: f32 = 3.5;

/// Rails across the road.
pub struct Crossing {
    pub s: f32,
    pub pos: Vec2,
    /// The way the rails run.
    dir: Vec2,
    half: f32,
    offset: f32,
}

impl Crossing {
    /// Each car's distance along the rails (the engine first), and which way it's going.
    fn train(&self, t: f32) -> ([f32; CARS], f32) {
        let k = (t + self.offset) / EVERY;
        let way = if (k.floor() as i64) % 2 == 0 { 1.0 } else { -1.0 };
        let nose = k.fract() * EVERY * SPEED - REACH - 20.0;
        (std::array::from_fn(|i| (nose - i as f32 * CAR) * way), way)
    }

    /// Will there be train on the road at time t?
    fn blocked(&self, t: f32) -> bool {
        self.train(t).0.iter().any(|u| u.abs() < self.half + CAR * 0.5)
    }

    /// Anything solid here would be on the line.
    pub fn near(&self, q: Vec2, room: f32) -> bool {
        let d = q - self.pos;
        let (a, b) = (d.dot(self.dir).abs(), d.dot(normal(self.dir)).abs());
        a < REACH + 24.0 + room && b < if a > REACH - 6.0 { 16.0 } else { 4.0 } + room
    }

    /// A rider `d` metres short of the rails: would carrying on put them under the train?
    pub fn doomed(&self, t: f32, d: f32, speed: f32) -> bool {
        let eta = d / speed.max(9.0);
        (-2..=2).any(|k| self.blocked(t + eta + k as f32 * 0.22))
    }
}

/// Find somewhere for the crossings and the tunnel: clear of the shortcuts, the ramp, the hurdles and each other.
pub fn place(track: &mut Track) {
    let gap = |a: f32, b: f32| ((a - b + track.len * 1.5).rem_euclid(track.len) - track.len * 0.5).abs();
    let off_limits = |s: f32, room: f32| {
        s < 170.0 || s > track.len - 130.0 || track.open.iter().chain(&track.twists).any(|(a, b)| s > a - room && s < b + room) || gap(s, track.hurdle_s()) < room + 30.0 || track.ramp.is_some_and(|(r, l)| s > r - track.run - room - 60.0 && s < r + l + track.flight + 170.0 + room)
    };
    let clear = |q: Vec2, room: f32| !track.branches.iter().any(|b| b.pts.iter().step_by(2).any(|p| p.distance(q) < b.half_w + room));
    let bend = |s: f32, r: f32| track.point_at(s - r).1.angle_to(track.point_at(s + r).1).abs();

    // the tunnel: the longest stretch that fits
    let mut tunnel: Option<(f32, f32)> = None;
    for len in [190.0f32, 160.0, 130.0, 100.0] {
        let mut best = 9.0;
        let mut s = 240.0;
        while s + len < track.len - 180.0 {
            let mid = s + len * 0.5;
            let ok = !off_limits(mid, len * 0.5)
                && (0..=12).all(|k| {
                    let (p, t) = track.point_at(s + len * k as f32 / 12.0);
                    [-1.0, 0.0, 1.0].iter().all(|x| clear(p + normal(t) * x * 20.0, 16.0))
                });
            // (a bit of a bend is good: you can't see out the other end)
            let b = (bend(mid, len * 0.5) - 0.5).abs();
            if ok && b < best {
                best = b;
                tunnel = Some((s, s + len));
            }
            s += 12.0;
        }
        if tunnel.is_some() {
            break;
        }
    }

    let mut found: Vec<Crossing> = vec![];
    for k in 0..2 {
        let mut best: Option<(f32, f32)> = None;
        let mut s = 240.0;
        while s < track.len - 180.0 {
            let (p, t) = track.point_at(s);
            let ok = !off_limits(s, 30.0)
                && found.iter().all(|c| gap(c.s, s) > 700.0)
                && tunnel.is_none_or(|(a, b)| s < a - 130.0 || s > b + 60.0)
                && bend(s, 60.0) < 0.35
                && (-9..=9).all(|i| {
                    let u = i as f32 / 9.0 * (REACH + 14.0);
                    let q = p + normal(t) * u;
                    // (no other bit of the lap nearer than the one we're crossing)
                    let road = track.pts[track.nearest_global(q)].distance(q) > u.abs().min(58.0) - 3.0;
                    road && clear(q, 14.0)
                });
            if ok {
                // level ground suits a railway
                let hill = [-1.0f32, 1.0].iter().map(|x| (ground(p + normal(t) * x * REACH) - ground(p)).abs()).sum::<f32>() + 40.0 * bend(s, 60.0);
                if best.is_none_or(|b| hill < b.0) {
                    best = Some((hill, s));
                }
            }
            s += 12.0;
        }
        if let Some((_, s)) = best {
            let (pos, t) = track.point_at(s);
            found.push(Crossing { s, pos, dir: normal(t), half: track.hw_s(s), offset: 6.0 + 8.5 * k as f32 });
        }
    }
    if std::env::var("HORSE_AUTOPLAY").is_ok() {
        println!("[horse] tunnel {tunnel:?}, crossings at {:?}", found.iter().map(|c| c.s as i32).collect::<Vec<_>>());
    }
    track.tunnel = tunnel;
    track.crossings = found;
}

pub struct RailPlugin;

impl Plugin for RailPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Noises>().add_systems(Update, (run_trains, lamps, noises).run_if(in_state(GameState::Race)));
    }
}

/// Car `1` of the train on crossing `0`.
#[derive(Component)]
struct Car(usize, usize);

#[derive(Component)]
struct Wheel;

/// A crossing's warning light (the two take turns).
#[derive(Component)]
struct Lamp(usize, bool);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn run_trains(
    mut commands: Commands,
    time: Res<Time>,
    race: Res<RaceState>,
    track: Res<Track>,
    fx: Option<Res<PropFx>>,
    mut cars: Query<(&Car, &mut Transform, &mut Visibility), Without<Wheel>>,
    mut wheels: Query<&mut Transform, (With<Wheel>, Without<Car>)>,
    mut puff: Local<f32>,
) {
    *puff -= time.delta_secs();
    let go = *puff <= 0.0;
    if go {
        *puff = 0.11;
    }
    for (car, mut tr, mut vis) in &mut cars {
        let Some(c) = track.crossings.get(car.0) else { continue };
        let (us, way) = c.train(race.time);
        let u = us[car.1];
        let out = u.abs() < REACH + 7.0 && race.started;
        vis.set_if_neq(if out { Visibility::Inherited } else { Visibility::Hidden });
        if !out {
            continue;
        }
        let at = |u: f32| gv3(c.pos + c.dir * u, 0.35);
        let (a, b) = (at(u + 3.2 * way), at(u - 3.2 * way));
        let mid = (a + b) * 0.5;
        // (cars are built facing +z)
        *tr = Transform::from_translation(mid).looking_at(mid - (a - b), Vec3::Y);
        if go && car.1 == 0 {
            if let Some(fx) = &fx {
                let mouth = tr.transform_point(Vec3::new(0.0, 5.2, 3.2));
                spawn_dust(&mut commands, &fx.ball, &fx.smoke, mouth, Vec3::new(0.0, 6.0, 0.0), 1.9, 1.6, -1.5);
            }
        }
    }
    for mut w in &mut wheels {
        w.rotate_local_y(time.delta_secs() * SPEED / 0.6);
    }
}

fn lamps(race: Res<RaceState>, track: Res<Track>, mut q: Query<(&Lamp, &mut Visibility)>) {
    for (l, mut v) in &mut q {
        let coming = track.crossings.get(l.0).is_some_and(|c| c.blocked(race.time) || c.blocked(race.time + WARN) || c.blocked(race.time + WARN * 0.5));
        let on = race.started && coming && ((race.time * 2.6) as i32 % 2 == 0) == l.1;
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// Being on the rails at the wrong moment.
#[allow(clippy::too_many_arguments)]
pub fn train_hits(
    mut commands: Commands,
    track: Res<Track>,
    fx: Res<FxAssets>,
    ma: Res<crate::model::ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut sfx: ResMut<SfxQueue>,
    mut horses: Query<&mut Horse>,
) {
    if !race.started {
        return;
    }
    for c in &track.crossings {
        for mut h in &mut horses {
            let rel = h.pos - c.pos;
            let across = rel.dot(normal(c.dir));
            // heading for it: say so
            let short = (c.s - h.progress).rem_euclid(track.len);
            if h.human && h.on.is_none() && h.finished.is_none() && (35.0..140.0).contains(&short) && h.out_warn_t <= 0.0 && c.doomed(race.time, short, h.speed) {
                h.out_warn_t = 3.0;
                callout.say_to(h.slot, "TRAIN!!", RED, 1.1);
            }
            if across.abs() > 2.6 + 0.8 * h.stats.scale || rel.length() > REACH || h.fall_t > 0.0 || h.invuln_t > 0.0 || h.gold_t > 0.0 || h.lep_t > 0.0 || h.flying() || h.air() > 4.5 {
                continue;
            }
            let along = rel.dot(c.dir);
            if !c.train(race.time).0.iter().any(|u| (u - along).abs() < CAR * 0.5 + 0.4) {
                continue;
            }
            debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 1.5), 26, 16.0);
            sfx.0.push((Sfx::Boom, h.pos));
            shake.add(h.slot, 2.0);
            knock_down(&mut h, &mut race, &mut callout, &mut feed);
            if h.human {
                callout.say_to(h.slot, pick(&["HIT BY A TRAIN", "the train did not stop", "you lost to public transport"]), RED, 2.2);
            }
            feed.push(format!("{} was hit by a train", h.name));
            if auto_log() {
                println!("[horse] train hit: {}", h.name);
            }
        }
    }
}

// ============================================================ what it looks like

struct Kit {
    cube: Handle<Mesh>,
    cyl: Handle<Mesh>,
    cone: Handle<Mesh>,
    ball: Handle<Mesh>,
}

pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, track: &Track) {
    let k = Kit {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        cyl: meshes.add(Cylinder::new(0.5, 1.0)),
        cone: meshes.add(Cone { radius: 0.5, height: 1.0 }),
        ball: meshes.add(Sphere::new(0.5).mesh().ico(2).unwrap()),
    };
    if let Some((a, b)) = track.tunnel {
        tunnel(commands, meshes, mats, &k, track, a, b);
    }
    for (i, c) in track.crossings.iter().enumerate() {
        crossing(commands, meshes, mats, &k, i, c);
        train(commands, mats, &k, i);
    }
}

fn mat(mats: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), perceptual_roughness: rough, ..default() })
}

fn glow(mats: &mut Assets<StandardMaterial>, c: [f32; 3], k: f32) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), emissive: LinearRgba::rgb(c[0] * k, c[1] * k, c[2] * k), ..default() })
}

fn crossing(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, k: &Kit, i: usize, c: &Crossing) {
    let steel = mats.add(StandardMaterial { base_color: Color::srgb(0.6, 0.6, 0.63), metallic: 0.8, perceptual_roughness: 0.35, ..default() });
    let wood = mat(mats, [0.3, 0.2, 0.12], 0.95);
    let white = mat(mats, [0.93, 0.93, 0.9], 0.6);
    let red = mat(mats, [0.75, 0.08, 0.06], 0.6);
    let black = mat(mats, [0.04, 0.04, 0.05], 0.7);
    let lit = glow(mats, [1.0, 0.06, 0.04], 18.0);
    let dark = mats.add(StandardMaterial { base_color: Color::BLACK, unlit: true, ..default() });
    let stone = mat(mats, [0.46, 0.43, 0.4], 0.95);
    let across = normal(c.dir);
    let mut put = |m: &Handle<Mesh>, mt: &Handle<StandardMaterial>, t: Transform| {
        commands.spawn((Mesh3d(m.clone()), MeshMaterial3d(mt.clone()), t, DespawnOnExit(GameState::Race)));
    };
    // rails and sleepers, following the ground
    let step = 3.0;
    let n = ((REACH + 6.0) / step) as i32;
    for j in -n..n {
        let (a, b) = (c.pos + c.dir * j as f32 * step, c.pos + c.dir * (j + 1) as f32 * step);
        for side in [-1.0, 1.0] {
            let (p, q) = (gv3(a + across * side * 0.95, 0.26), gv3(b + across * side * 0.95, 0.26));
            put(&k.cube, &steel, Transform::from_translation((p + q) * 0.5).looking_at(q, Vec3::Y).with_scale(Vec3::new(0.16, 0.22, p.distance(q) + 0.06)));
        }
        for m in 0..2 {
            let p = a.lerp(b, 0.25 + 0.5 * m as f32);
            put(&k.cube, &wood, Transform::from_translation(gv3(p, 0.1)).with_rotation(Quat::from_rotation_y(heading_of(c.dir))).with_scale(Vec3::new(3.4, 0.16, 0.55)));
        }
    }
    for side in [-1.0f32, 1.0] {
        let d = c.dir * side;
        // where it comes out: a stone mouth in a heap of rock
        let p = c.pos + d * REACH;
        let rot = Quat::from_rotation_y(heading_of(-d));
        let base = gv3(p, 0.0);
        let at = |x: f32, y: f32, z: f32| base + rot * Vec3::new(x, y, z);
        put(&k.cube, &dark, Transform::from_translation(at(0.0, 2.7, -1.0)).with_rotation(rot).with_scale(Vec3::new(6.0, 6.2, 0.1)));
        for x in [-3.6, 3.6] {
            put(&k.cube, &stone, Transform::from_translation(at(x, 2.6, -0.4)).with_rotation(rot).with_scale(Vec3::new(1.6, 7.6, 2.2)));
        }
        put(&k.cube, &stone, Transform::from_translation(at(0.0, 6.6, -0.4)).with_rotation(rot).with_scale(Vec3::new(9.8, 1.7, 2.4)));
        for (j, (x, y, z, s)) in [(0.0, 3.0, -11.0, [21.0, 18.0, 17.0]), (-9.0, 0.5, -7.0, [13.0, 12.0, 12.0]), (9.0, 0.5, -7.5, [14.0, 13.0, 12.0]), (1.0, 8.5, -8.0, [13.0, 8.0, 11.0])].into_iter().enumerate() {
            put(&meshes.add(rock_mesh(700 + j as u32 + i as u32 * 8)), &stone, Transform::from_translation(at(x, y, z)).with_rotation(rot).with_scale(Vec3::from(s)));
        }
        // crossbucks and lamps either side of the road, facing the riders
        let p = c.pos + d * (c.half + 2.2) - across * side * 4.2;
        let rot = Quat::from_rotation_y(heading_of(across));
        let base = gv3(p, 0.0);
        let at = |x: f32, y: f32, z: f32| base + rot * Vec3::new(x, y, z);
        put(&k.cyl, &white, Transform::from_translation(at(0.0, 2.9, 0.0)).with_scale(Vec3::new(0.3, 5.8, 0.3)));
        for a in [0.75f32, -0.75] {
            put(&k.cube, &white, Transform::from_translation(at(0.0, 5.4, 0.0)).with_rotation(rot * Quat::from_rotation_z(a)).with_scale(Vec3::new(3.4, 0.5, 0.12)));
            put(&k.cube, &red, Transform::from_translation(at(0.0, 5.4, 0.0)).with_rotation(rot * Quat::from_rotation_z(a)).with_scale(Vec3::new(3.0, 0.16, 0.16)));
        }
        put(&k.cube, &black, Transform::from_translation(at(0.0, 3.8, 0.0)).with_rotation(rot).with_scale(Vec3::new(2.7, 0.2, 0.2)));
        for x in [-1.1, 1.1] {
            let round = rot * Quat::from_rotation_x(PI * 0.5);
            put(&k.cyl, &black, Transform::from_translation(at(x, 3.8, 0.0)).with_rotation(round).with_scale(Vec3::new(1.2, 0.25, 1.2)));
        }
    }
    for side in [-1.0f32, 1.0] {
        let p = c.pos + c.dir * side * (c.half + 2.2) - across * side * 4.2;
        let rot = Quat::from_rotation_y(heading_of(across));
        for x in [-1.1f32, 1.1] {
            commands.spawn((
                Mesh3d(k.ball.clone()),
                MeshMaterial3d(lit.clone()),
                Transform::from_translation(gv3(p, 3.8) + rot * Vec3::new(x, 0.0, 0.0)).with_scale(Vec3::splat(0.95)),
                Lamp(i, x > 0.0),
                Visibility::Hidden,
                DespawnOnExit(GameState::Race),
            ));
        }
    }
}

fn train(commands: &mut Commands, mats: &mut Assets<StandardMaterial>, k: &Kit, i: usize) {
    let steel = mats.add(StandardMaterial { base_color: Color::srgb(0.6, 0.6, 0.63), metallic: 0.8, perceptual_roughness: 0.35, ..default() });
    let green = mats.add(StandardMaterial { base_color: Color::srgb(0.05, 0.2, 0.13), metallic: 0.4, perceptual_roughness: 0.35, ..default() });
    let brass = mats.add(StandardMaterial { base_color: Color::srgb(0.9, 0.68, 0.25), metallic: 0.9, perceptual_roughness: 0.25, ..default() });
    let wood = mat(mats, [0.4, 0.26, 0.15], 0.95);
    let white = mat(mats, [0.93, 0.93, 0.9], 0.6);
    let red = mat(mats, [0.75, 0.08, 0.06], 0.6);
    let black = mat(mats, [0.04, 0.04, 0.05], 0.7);
    let hay = mat(mats, [0.9, 0.76, 0.35], 0.95);
    let orange = mat(mats, [0.97, 0.45, 0.06], 0.7);
    let leaf = mat(mats, [0.2, 0.6, 0.15], 0.8);
    let brown = mat(mats, [0.3, 0.17, 0.07], 0.9);
    let beam = glow(mats, [1.0, 0.9, 0.6], 10.0);
    for n in 0..CARS {
        commands.spawn((Transform::default(), Visibility::Hidden, Car(i, n), crate::props::PropView(if n == 0 { 24.0 } else { 23.0 }), DespawnOnExit(GameState::Race))).with_children(|p| {
            let mut b = |m: &Handle<Mesh>, mt: &Handle<StandardMaterial>, at: [f32; 3], s: [f32; 3], r: Quat| {
                p.spawn((Mesh3d(m.clone()), MeshMaterial3d(mt.clone()), Transform::from_translation(Vec3::from(at)).with_rotation(r).with_scale(Vec3::from(s))));
            };
            let (id, lay) = (Quat::IDENTITY, Quat::from_rotation_x(PI * 0.5));
            b(&k.cube, &black, [0.0, 0.95, 0.0], [2.6, 0.5, 9.2], id);
            if n == 0 {
                b(&k.cyl, &green, [0.0, 2.6, 1.1], [2.7, 6.0, 2.7], lay);
                b(&k.cyl, &black, [0.0, 2.6, 4.2], [2.8, 0.5, 2.8], lay);
                for z in [-1.2, 0.8, 2.8] {
                    b(&k.cyl, &brass, [0.0, 2.6, z], [2.78, 0.16, 2.78], lay);
                }
                b(&k.cyl, &black, [0.0, 4.5, 3.2], [0.8, 1.6, 0.8], id);
                b(&k.cone, &black, [0.0, 5.2, 3.2], [1.7, 1.4, 1.7], Quat::from_rotation_x(PI));
                b(&k.ball, &brass, [0.0, 4.0, 0.9], [1.1, 1.3, 1.1], id);
                b(&k.cube, &green, [0.0, 2.9, -3.1], [2.9, 3.4, 2.6], id);
                b(&k.cube, &black, [0.0, 4.8, -3.1], [3.4, 0.3, 3.2], id);
                b(&k.cube, &red, [0.0, 0.8, 4.9], [2.8, 0.5, 0.5], id);
                for x in [-0.9, -0.45, 0.0, 0.45, 0.9] {
                    b(&k.cube, &red, [x, 0.65, 5.3], [0.14, 0.2, 1.5], Quat::from_rotation_x(0.45));
                }
                b(&k.cyl, &beam, [0.0, 4.2, 4.2], [0.8, 0.5, 0.8], lay);
                // it has seen you
                for x in [-0.6f32, 0.6] {
                    b(&k.ball, &white, [x, 3.0, 4.4], [0.95, 0.95, 0.5], id);
                    b(&k.ball, &black, [x * 0.82, 2.9, 4.65], [0.4, 0.4, 0.2], id);
                    b(&k.cube, &black, [x, 3.6, 4.6], [0.9, 0.16, 0.16], Quat::from_rotation_z(0.45 * x.signum()));
                }
                b(&k.cube, &white, [0.0, 2.1, 4.48], [1.2, 0.3, 0.12], id);
            } else {
                let side = if n % 2 == 0 { &red } else { &wood };
                for x in [-1.3, 1.3] {
                    b(&k.cube, side, [x, 2.0, 0.0], [0.16, 1.7, 9.0], id);
                }
                for z in [-4.4, 4.4] {
                    b(&k.cube, side, [0.0, 2.0, z], [2.6, 1.7, 0.16], id);
                }
                for j in 0..8 {
                    let (x, z) = (if j % 2 == 0 { -0.6 } else { 0.6 }, -3.6 + j as f32 * 1.03);
                    match n % 3 {
                        // carrots, hay, and what horses make
                        0 => {
                            b(&k.cone, &orange, [x, 3.0, z], [1.0, 2.6, 1.0], Quat::from_rotation_x(PI * 0.5 + j as f32));
                            b(&k.cone, &leaf, [x, 3.4, z + 0.4], [0.5, 1.0, 0.5], Quat::from_rotation_z(j as f32));
                        }
                        1 => b(&k.cyl, &hay, [x, 2.9, z], [1.5, 1.2, 1.5], Quat::from_rotation_z(PI * 0.5)),
                        _ => b(&k.ball, &brown, [x, 2.7, z], [1.7, 1.5, 1.7], id),
                    }
                }
            }
            for z in [-3.2f32, -1.2, 1.2, 3.2] {
                for x in [-1.15f32, 1.15] {
                    let t = Transform::from_xyz(x, 0.6, z).with_rotation(Quat::from_rotation_z(PI * 0.5)).with_scale(Vec3::new(1.25, 0.24, 1.25));
                    p.spawn((t, Mesh3d(k.cyl.clone()), MeshMaterial3d(steel.clone()), Wheel)).with_children(|w| {
                        w.spawn((Mesh3d(k.cube.clone()), MeshMaterial3d(red.clone()), Transform::from_scale(Vec3::new(0.2, 1.1, 0.85))));
                    });
                }
            }
        });
    }
}

/// Inside height of the tunnel.
const ROOF: f32 = 12.5;

fn tunnel(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, k: &Kit, track: &Track, s0: f32, s1: f32) {
    let rows = ((s1 - s0) / 3.0) as usize;
    const COLS: usize = 26;
    // a point on the rock, `col` round from one side to the other; `out` is the hill it runs through
    let pt = |row: usize, col: usize, out: bool| -> Vec3 {
        let s = s0 + (s1 - s0) * row as f32 / rows as f32;
        let (p, t) = track.point_at(s);
        let a = PI * col as f32 / COLS as f32;
        let (x, y) = (a.cos(), a.sin().max(0.0));
        let lump = wfbm(s * 0.09 + if out { 40.0 } else { 0.0 }, a * 3.0 + 9.0, if out { 811 } else { 812 }, 3);
        let hw = track.hw_s(s);
        let (w, h) = if out { (hw + 15.0 + 5.0 * lump, ROOF + 8.0 + 9.0 * lump) } else { (hw + 5.0 - 2.6 * lump, ROOF + 2.6 - 3.0 * lump) };
        let q = p + normal(t) * x * w;
        let floor = if out { ground(q).min(track.elev_s(s)) - 3.0 } else { track.elev_s(s) - 1.0 };
        v3(q, floor + y.powf(if out { 0.75 } else { 0.6 }) * h)
    };
    let rock = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, reflectance: 0.2, cull_mode: None, double_sided: true, ..default() });
    let mut add = |pos: Vec<[f32; 3]>, col: Vec<[f32; 4]>, idx: Vec<u32>| {
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
            .with_inserted_indices(Indices::U32(idx));
        m.duplicate_vertices();
        m.compute_flat_normals();
        commands.spawn((Mesh3d(meshes.add(m)), MeshMaterial3d(rock.clone()), DespawnOnExit(GameState::Race)));
    };
    for out in [false, true] {
        let (mut pos, mut col, mut idx) = (vec![], vec![], vec![]);
        for r in 0..=rows {
            for c in 0..=COLS {
                let p = pt(r, c, out);
                // bands of rock, and grass over the top of the hill
                let band = 0.85 + 0.35 * wfbm(p.y * 0.35, p.x * 0.02 + p.z * 0.02, 813, 2) + 0.15 * wfbm(p.x * 0.6, p.z * 0.6, 814, 2);
                let g = if out { ((c as f32 / COLS as f32 * PI).sin() * 2.2 - 1.0).clamp(0.0, 1.0) } else { 0.0 };
                let v = Vec3::new(0.17, 0.125, 0.09).lerp(Vec3::new(0.035, 0.13, 0.02), g) * band;
                pos.push(p.to_array());
                col.push([v.x, v.y, v.z, 1.0]);
            }
        }
        let w = COLS as u32 + 1;
        for r in 0..rows as u32 {
            for c in 0..COLS as u32 {
                let a = r * w + c;
                idx.extend([a, a + 1, a + w, a + 1, a + w + 1, a + w]);
            }
        }
        add(pos, col, idx);
    }
    // the cliff round each mouth
    for r in [0, rows] {
        let (mut pos, mut col, mut idx) = (vec![], vec![], vec![]);
        for c in 0..=COLS {
            for out in [false, true] {
                let k = if out { 1.0 } else { 0.8 };
                pos.push(pt(r, c, out).to_array());
                col.push([0.2 * k, 0.15 * k, 0.11 * k, 1.0]);
            }
        }
        for c in 0..COLS as u32 {
            let a = c * 2;
            idx.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
        add(pos, col, idx);
    }
    // timber frames with lanterns, icicles of rock and lumps of crystal
    let wood = mat(mats, [0.36, 0.23, 0.13], 0.95);
    let stone = mat(mats, [0.36, 0.3, 0.26], 0.95);
    let lamp = glow(mats, [1.0, 0.65, 0.25], 14.0);
    let gems = [glow(mats, [0.2, 0.85, 1.0], 3.5), glow(mats, [1.0, 0.25, 0.8], 3.5), glow(mats, [0.4, 1.0, 0.35], 3.0)];
    let mut s = s0 + 1.5;
    let mut n = 0;
    while s < s1 - 1.0 {
        let (p, t) = track.point_at(s);
        let (y, w) = (track.elev_s(s), track.hw_s(s) + 1.6);
        let rot = Quat::from_rotation_y(heading_of(t));
        let mut put = |m: &Handle<Mesh>, mt: &Handle<StandardMaterial>, x: f32, up: f32, along: f32, r: Quat, sc: Vec3| {
            commands.spawn((Mesh3d(m.clone()), MeshMaterial3d(mt.clone()), Transform::from_translation(v3(p, y) + rot * Vec3::new(x, up, along)).with_rotation(rot * r).with_scale(sc), DespawnOnExit(GameState::Race)));
        };
        let top = ROOF - 3.6;
        for x in [-w, w] {
            put(&k.cube, &wood, x, top * 0.5, 0.0, Quat::IDENTITY, Vec3::new(0.8, top, 0.8));
            put(&k.cube, &wood, x * 0.88, top - 1.2, 0.0, Quat::from_rotation_z(0.8 * x.signum()), Vec3::new(0.4, 3.6, 0.4));
        }
        put(&k.cube, &wood, 0.0, top, 0.0, Quat::IDENTITY, Vec3::new(2.0 * w + 1.6, 0.9, 0.9));
        for j in 0..3 {
            let h = |q: f32| wfbm(s * 1.7 + q, j as f32 * 5.3, 815, 2);
            let x = (h(0.0) * 2.0 - 1.0) * w * 0.9;
            put(&k.cone, &stone, x, ROOF - 1.8, 4.0 + 3.0 * j as f32, Quat::from_rotation_x(PI), Vec3::new(1.6, 2.5 + 3.0 * h(3.0), 1.6));
            let side = if (n + j) % 2 == 0 { 1.0 } else { -1.0 };
            put(&k.cone, &gems[(n + j) % 3], side * (w + 0.4), 0.5 + 0.4 * j as f32, 3.5 + 2.5 * j as f32, Quat::from_rotation_z(side * (0.3 - 0.3 * j as f32)), Vec3::new(0.7, 2.6, 0.7));
        }
        let x = if n % 2 == 0 { 1.0 - w } else { w - 1.0 };
        put(&k.ball, &lamp, x, top - 1.1, 0.0, Quat::IDENTITY, Vec3::splat(0.8));
        if n % 2 == 0 {
            commands.spawn((
                PointLight { color: Color::srgb(1.0, 0.68, 0.36), intensity: 2_600_000.0, range: 42.0, ..default() },
                Transform::from_translation(v3(p, y + top - 1.6)),
                DespawnOnExit(GameState::Race),
            ));
        }
        s += 13.0;
        n += 1;
    }
}

// ============================================================ what it sounds like

#[derive(Resource)]
struct Noises {
    chuff: Handle<AudioSource>,
    bell: Handle<AudioSource>,
    horn: Handle<AudioSource>,
}

impl FromWorld for Noises {
    fn from_world(world: &mut World) -> Self {
        let mut a = world.resource_mut::<Assets<AudioSource>>();
        let mut add = |s: Vec<f32>| a.add(AudioSource { bytes: Arc::from(wav(&s).into_boxed_slice()) });
        Noises { chuff: add(chuff()), bell: add(bell()), horn: add(horn()) }
    }
}

fn noises(mut commands: Commands, time: Res<Time>, race: Res<RaceState>, track: Res<Track>, n: Res<Noises>, horses: Query<&Horse>, mut next: Local<(f32, f32, bool)>) {
    next.0 -= time.delta_secs();
    next.1 -= time.delta_secs();
    let Some(me) = horses.iter().find(|h| h.is_player).map(|h| h.pos) else { return };
    if !race.started {
        return;
    }
    let Some(c) = track.crossings.iter().min_by(|a, b| a.pos.distance_squared(me).total_cmp(&b.pos.distance_squared(me))) else { return };
    let near = 1.0 - c.pos.distance(me) / 210.0;
    if near <= 0.0 {
        return;
    }
    let here = c.blocked(race.time);
    let soon = c.blocked(race.time + WARN) || c.blocked(race.time + WARN * 0.5);
    if next.0 <= 0.0 && (here || soon) {
        next.0 = 0.38;
        play(&mut commands, &n.bell, 0.6 * near, 1.0);
    }
    if next.1 <= 0.0 && c.train(race.time).0.iter().any(|u| u.abs() < REACH) {
        next.1 = 0.17;
        play(&mut commands, &n.chuff, 0.9 * near, 1.0);
    }
    if soon && !here && !next.2 {
        play(&mut commands, &n.horn, 1.1 * near, 1.0);
    }
    next.2 = soon;
}

fn chuff() -> Vec<f32> {
    let mut s = buf(0.24);
    let mut n = Noise(8100);
    let mut lo = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        lo += 0.3 * (n.next() - lo);
        *x = lo * (-t * 20.0).exp() + 0.5 * (TAU * 62.0 * t).sin() * (-t * 16.0).exp();
    }
    normalize(&mut s, 0.8);
    s
}

fn bell() -> Vec<f32> {
    let mut s = buf(0.6);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        *x = [(1.0f32, 1.0f32, 6.0f32), (2.76, 0.6, 9.0), (5.4, 0.35, 14.0)].iter().map(|(f, a, d)| a * (TAU * 880.0 * f * t).sin() * (-t * d).exp()).sum();
    }
    normalize(&mut s, 0.6);
    s
}

/// Two hoots on a chord.
fn horn() -> Vec<f32> {
    let mut s = buf(1.7);
    let mut n = Noise(8300);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let env = |a: f32, b: f32| ((t - a) * 18.0).clamp(0.0, 1.0) * ((b - t) * 9.0).clamp(0.0, 1.0);
        let e = env(0.0, 0.55) + env(0.7, 1.7);
        let tone: f32 = [311.0f32, 370.0, 466.0].iter().map(|f| (TAU * f * t).sin() + 0.4 * (TAU * 2.0 * f * t).sin()).sum();
        *x = e * (tone + 0.5 * n.next());
    }
    normalize(&mut s, 0.85);
    s
}
