//! What people (and animals) are up to beside the track. None of it matters; all of it moves.

use std::f32::consts::{PI, TAU};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use rand::Rng;

use crate::data::{Breed, RiderLook};
use crate::items::ItemMats;
use crate::model::{HorseAnim, ModelAssets, Part, PartBase, PartKind};
use crate::props::{clear_of_track, PropView};
use crate::real::{Species, WantsReal, WantsRider};
use crate::track::{ground, heading_of, normal, Track};
use crate::{GameState, MainCamera};

pub struct GagsPlugin;

impl Plugin for GagsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (stage, act, out_of_sight).chain().run_if(in_state(GameState::Race)));
    }
}

#[derive(Component)]
struct Gag;

/// How something moves, from where it was put.
#[derive(Component)]
struct Act {
    base: Transform,
    how: How,
    phase: f32,
}

#[derive(Clone, Copy)]
enum How {
    /// Round and round: axis and speed.
    Turn(Vec3, f32),
    /// Up and down (height, rate), with a somersault each time.
    Flip(f32, f32),
    /// Side to side about the base.
    Sway(f32, f32),
    /// Floating: how far up and down.
    Float(f32),
    /// Up the beam, then dropped.
    Beamed(f32),
}

fn act(time: Res<Time>, mut q: Query<(&Act, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (a, mut tr) in &mut q {
        let t = t + a.phase;
        let mut b = a.base;
        match a.how {
            How::Turn(axis, w) => b.rotation = b.rotation * Quat::from_axis_angle(axis, t * w),
            How::Flip(h, rate) => {
                let u = (t * rate).fract();
                b.translation.y += h * 4.0 * u * (1.0 - u);
                b.rotation = b.rotation * Quat::from_rotation_x(-TAU * u * u * (3.0 - 2.0 * u));
            }
            How::Sway(amp, rate) => b.rotation = b.rotation * Quat::from_rotation_z(amp * (t * rate).sin()) * Quat::from_rotation_x(0.6 * amp * (t * rate * 0.73).sin()),
            How::Float(h) => {
                b.translation.y += h * (t * 0.7).sin();
                b.rotation = b.rotation * Quat::from_rotation_y(0.35 * (t * 0.4).sin()) * Quat::from_rotation_z(0.1 * (t * 0.9).sin());
            }
            How::Beamed(h) => {
                let u = (t * 0.12).fract();
                let k = if u < 0.86 { u / 0.86 } else { 1.0 - ((u - 0.86) / 0.06).min(1.0).powi(2) };
                b.translation.y += h * k;
                b.rotation = b.rotation * Quat::from_rotation_y(6.0 * k) * Quat::from_rotation_z(0.5 * k);
            }
        }
        *tr = b;
    }
}

/// Nobody's watching: don't draw it.
fn out_of_sight(cam: Query<&Transform, With<MainCamera>>, mut q: Query<(&Transform, &mut Visibility), (With<Gag>, Without<MainCamera>)>) {
    let Some(cam) = cam.iter().next() else { return };
    for (t, mut v) in &mut q {
        let want = if t.translation.distance(cam.translation) < 230.0 { Visibility::Inherited } else { Visibility::Hidden };
        v.set_if_neq(want);
    }
}

struct Props<'a> {
    a: &'a ModelAssets,
    wood: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    dirt: Handle<StandardMaterial>,
    leaf: Handle<StandardMaterial>,
    white: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
    coal: Handle<StandardMaterial>,
    party: Vec<Handle<StandardMaterial>>,
    canopy: Handle<Mesh>,
}

type C<'w> = ChildSpawnerCommands<'w>;

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

fn moving(how: How, base: Transform) -> Act {
    Act { base, how, phase: rand::random::<f32>() * 20.0 }
}

fn put(c: &mut C, m: &Handle<Mesh>, mat: &Handle<StandardMaterial>, t: Transform, s: [f32; 3]) {
    c.spawn((Mesh3d(m.clone()), MeshMaterial3d(mat.clone()), t.with_scale(Vec3::from(s))));
}

fn rod(c: &mut C, p: &Props, mat: &Handle<StandardMaterial>, a: Vec3, b: Vec3, th: f32) {
    let d = b - a;
    put(c, &p.a.cyl, mat, Transform::from_translation((a + b) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, d.normalize_or(Vec3::Y))), [th, d.length(), th]);
}

/// An animal. `speed` is how hard it's running (on the spot).
fn beast(c: &mut C, t: Transform, species: Species, speed: f32) {
    let mut rng = rand::thread_rng();
    let breed = match species {
        Species::Bull => Breed::Bull,
        Species::Giraffe => Breed::Giraffe,
        Species::Donkey => Breed::Donkey,
        Species::Alpaca => Breed::Alpaca,
        Species::Shiba => Breed::Shiba,
        Species::Cow => Breed::Mustang,
        _ => [Breed::Thoroughbred, Breed::Mustang, Breed::Clydesdale][rng.gen_range(0..3)],
    };
    let (coat, mane) = if species == Species::Cow { (Color::WHITE, Color::BLACK) } else { crate::model::vary_coat(breed, breed.info().coat, breed.info().mane, rng.gen()) };
    let mut e = c.spawn((t, Visibility::default(), HorseAnim { pop: -1.0, speed, ..default() }));
    let root = e.id();
    e.with_children(|c| {
        let t = Transform::IDENTITY;
        c.spawn((t, Visibility::default(), Part { root, kind: PartKind::HorseGroup }, PartBase(t), WantsReal { breed, coat, mane, species: Some(species) }));
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Stand,
    Wave,
    Panic,
    Dance,
}

/// Somebody. Feet at the origin of `t`.
fn person(c: &mut C, t: Transform, mood: Mood) {
    let mut rng = rand::thread_rng();
    let look = RiderLook { skin: rng.gen_range(0..5), shirt: rng.gen_range(0..8), pants: rng.gen_range(0..8), hair: rng.gen_range(0..5), hat: rng.gen_range(0..4), hat_color: rng.gen_range(0..8), stache: rng.gen_range(0..4), bandana: rng.gen_range(0..4), ..default() };
    let anim = HorseAnim {
        pop: if mood == Mood::Panic { 0.5 } else { -1.0 },
        cheer: if mood == Mood::Wave { 1.0 } else { 0.0 },
        dance: if mood == Mood::Dance { 1.0 } else { 0.0 },
        chariot: true,
        weapon: 9,
        ..default()
    };
    let mut e = c.spawn((t, Visibility::default(), anim));
    let root = e.id();
    e.with_children(|c| {
        let t = Transform::from_xyz(0.0, 0.74, 0.0);
        c.spawn((t, Visibility::default(), Part { root, kind: PartKind::HorseGroup }, PartBase(t), WantsRider { look, spur: 1.0, passenger: false, costume: None }))
            .with_children(|c| {
                c.spawn(Transform::IDENTITY);
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn stage(
    mut commands: Commands,
    track: Option<Res<Track>>,
    race: Res<crate::race::RaceState>,
    ma: Res<ModelAssets>,
    im: Option<Res<ItemMats>>,
    up: Query<(), With<Gag>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut done: Local<f32>,
) {
    let (Some(track), Some(im)) = (track, im) else { return };
    if !up.is_empty() {
        *done = track.len;
        return;
    }
    if !track.is_changed() && *done == track.len || race.cloud {
        return;
    }
    *done = track.len;
    let mut m = |r: f32, g: f32, b: f32, rough: f32| mats.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: rough, ..default() });
    let p = Props {
        a: &ma,
        wood: m(0.45, 0.29, 0.15, 0.9),
        dark: m(0.07, 0.07, 0.08, 0.6),
        dirt: m(0.33, 0.21, 0.11, 1.0),
        leaf: m(0.2, 0.45, 0.12, 0.9),
        white: m(0.95, 0.94, 0.9, 0.7),
        metal: m(0.6, 0.62, 0.65, 0.35),
        coal: mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.3, 0.05), emissive: LinearRgba::rgb(8.0, 1.6, 0.2), ..default() }),
        party: (0..7).map(|k| mats.add(StandardMaterial { base_color: Color::hsl(k as f32 * 51.0, 0.85, 0.55), perceptual_roughness: 0.2, ..default() })).collect(),
        canopy: meshes.add(crate::track::canopy_mesh(3)),
    };
    let mut rng = rand::thread_rng();
    let mut acts: Vec<fn(&mut C, &Props, &ItemMats)> = vec![up_a_tree, head_first, totem, on_the_windmill, party_balloons, abduction, outhouse, trampoline, bull_chase, cookout, tug_of_war, conga];
    for i in (1..acts.len()).rev() {
        acts.swap(i, rng.gen_range(0..=i));
    }
    let n = acts.len();
    let mut placed = 0;
    for (i, gag) in acts.into_iter().enumerate() {
        for _ in 0..40 {
            let s = (i as f32 + rng.gen_range(0.1..0.9)) / n as f32 * track.len;
            let (c, t) = track.point_at(s);
            let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
            let q = c + normal(t) * side * (track.hw_s(s) + rng.gen_range(22.0..36.0));
            if !clear_of_track(&track, q, -8.0) {
                continue;
            }
            // looking at whoever's coming
            let face = (c - t * 14.0 - q).normalize_or_zero();
            commands
                .spawn((Transform::from_xyz(q.x, ground(q), q.y).with_rotation(Quat::from_rotation_y(heading_of(face))), Visibility::default(), Gag, PropView(15.0), DespawnOnExit(GameState::Race)))
                .with_children(|c| gag(c, &p, &im));
            placed += 1;
            break;
        }
    }
    info!("[horse] {placed} things going on beside the track");
}

/// A tree to be in (or under).
fn tree(c: &mut C, p: &Props, x: f32, z: f32) {
    put(c, &p.a.cyl, &p.wood, at(x, 2.2, z), [0.9, 4.6, 0.9]);
    c.spawn((Mesh3d(p.canopy.clone()), MeshMaterial3d(p.leaf.clone()), at(x, 0.0, z)));
}

fn up_a_tree(c: &mut C, p: &Props, _: &ItemMats) {
    tree(c, p, 0.0, 0.0);
    let t = at(0.0, 6.9, 0.3).with_rotation(Quat::from_rotation_y(1.2));
    c.spawn((t, Visibility::default(), moving(How::Sway(0.07, 2.6), t))).with_children(|c| beast(c, Transform::default(), Species::Horse, 16.0));
    // the ladder doesn't reach
    for s in [-0.35f32, 0.35] {
        rod(c, p, &p.wood, Vec3::new(s, 0.0, 4.4), Vec3::new(s, 4.6, 2.3), 0.1);
    }
    for k in 0..8 {
        let u = (k as f32 + 0.5) / 8.0;
        put(c, &p.a.cube, &p.wood, at(0.0, 4.6 * u, 4.4 - 2.1 * u), [0.7, 0.07, 0.07]);
    }
    person(c, at(0.0, 2.6, 3.4).with_rotation(Quat::from_rotation_y(PI)), Mood::Wave);
    person(c, at(2.6, 0.0, 4.4).with_rotation(Quat::from_rotation_y(-2.4)), Mood::Wave);
}

fn head_first(c: &mut C, p: &Props, _: &ItemMats) {
    beast(c, at(-2.0, 1.2, 0.0).with_rotation(Quat::from_rotation_y(1.3) * Quat::from_rotation_x(1.75)), Species::Horse, 14.0);
    for k in 0..9 {
        let a = k as f32 * TAU / 9.0;
        put(c, &p.a.rock, &p.dirt, at(a.cos() * 1.5, 0.1, 0.6 + a.sin() * 1.5), [1.1, 0.8, 1.0]);
    }
    person(c, at(-2.8, 0.0, 1.4).with_rotation(Quat::from_rotation_y(1.2)), Mood::Stand);
}

fn totem(c: &mut C, p: &Props, _: &ItemMats) {
    put(c, &p.a.cyl, &p.wood, at(0.0, 0.2, 0.0), [5.0, 0.4, 5.0]);
    let t = at(0.0, 0.4, 0.0);
    c.spawn((t, Visibility::default(), moving(How::Sway(0.05, 1.7), t))).with_children(|c| {
        let mut y = 0.0;
        for (k, (sp, h)) in [(Species::Horse, 2.5), (Species::Donkey, 2.1), (Species::Alpaca, 2.1), (Species::Shiba, 0.0)].into_iter().enumerate() {
            beast(c, at(0.0, y, 0.0).with_rotation(Quat::from_rotation_y(1.3 + 0.25 * (k as f32 * 2.0).sin())), sp, 0.0);
            y += h;
        }
    });
    person(c, at(3.6, 0.0, 2.0).with_rotation(Quat::from_rotation_y(-2.0)), Mood::Wave);
}

fn on_the_windmill(c: &mut C, p: &Props, _: &ItemMats) {
    for (x, z) in [(-1.8f32, -1.8f32), (1.8, -1.8), (-1.8, 1.8), (1.8, 1.8)] {
        rod(c, p, &p.wood, Vec3::new(x, 0.0, z), Vec3::new(x * 0.2, 11.0, z * 0.2), 0.3);
    }
    for y in [3.0f32, 6.0, 9.0] {
        let w = 3.6 * (1.0 - 0.8 * y / 11.0);
        for s in [-0.5f32, 0.5] {
            put(c, &p.a.cube, &p.wood, at(0.0, y, w * s), [w, 0.15, 0.15]);
            put(c, &p.a.cube, &p.wood, at(w * s, y, 0.0), [0.15, 0.15, w]);
        }
    }
    let t = at(0.0, 11.0, 1.2);
    c.spawn((t, Visibility::default(), moving(How::Turn(Vec3::Z, 0.9), t))).with_children(|c| {
        put(c, &p.a.sphere, &p.metal, at(0.0, 0.0, 0.0), [1.1, 1.1, 1.1]);
        for k in 0..4 {
            let r = Quat::from_rotation_z(k as f32 * PI / 2.0);
            put(c, &p.a.cube, &p.wood, Transform::from_translation(r * Vec3::Y * 3.6).with_rotation(r), [0.2, 7.2, 0.15]);
            put(c, &p.a.cube, &p.white, Transform::from_translation(r * Vec3::new(0.6, 4.4, 0.0)).with_rotation(r), [1.2, 5.2, 0.06]);
        }
        beast(c, at(-0.6, 4.4, 0.3).with_rotation(Quat::from_rotation_y(PI / 2.0)), Species::Horse, 18.0);
    });
    person(c, at(4.0, 0.0, 3.5).with_rotation(Quat::from_rotation_y(-2.3)), Mood::Panic);
}

fn party_balloons(c: &mut C, p: &Props, _: &ItemMats) {
    let t = at(0.0, 6.0, 0.0).with_rotation(Quat::from_rotation_y(1.2));
    c.spawn((t, Visibility::default(), moving(How::Float(1.5), t))).with_children(|c| {
        beast(c, Transform::default(), Species::Horse, 13.0);
        for k in 0..16 {
            let a = k as f32 * 2.4;
            let r = 0.32 * (k as f32 + 0.5).sqrt() * 1.5;
            let b = Vec3::new(a.cos() * r, 6.4 + 1.3 * (k as f32 * 1.7).sin() - 0.25 * r * r, a.sin() * r);
            put(c, &p.a.sphere, &p.party[k % p.party.len()], Transform::from_translation(b), [1.2, 1.45, 1.2]);
            rod(c, p, &p.white, b - Vec3::Y * 0.7, Vec3::new(0.0, 2.3, -0.2), 0.025);
        }
    });
    person(c, at(0.5, 0.0, 1.5), Mood::Wave);
    person(c, at(-1.8, 0.0, 0.8).with_rotation(Quat::from_rotation_y(0.6)), Mood::Panic);
}

fn abduction(c: &mut C, p: &Props, im: &ItemMats) {
    let t = at(0.0, 17.0, 0.0);
    let ufo = c.spawn((t, Visibility::default(), moving(How::Turn(Vec3::Y, 0.8), t))).id();
    crate::items::ufo_body(&mut c.commands(), ufo, p.a, im);
    c.spawn((Mesh3d(p.a.cone.clone()), MeshMaterial3d(im.beam.clone()), at(0.0, 8.2, 0.0).with_scale(Vec3::new(9.0, 16.4, 9.0)), NotShadowCaster));
    let t = at(0.0, 0.0, 0.0);
    c.spawn((t, Visibility::default(), moving(How::Beamed(12.0), t))).with_children(|c| {
        beast(c, Transform::default(), Species::Cow, 13.0);
        // he's not letting go
        person(c, at(0.0, -0.9, -2.2).with_rotation(Quat::from_rotation_x(0.5)), Mood::Panic);
    });
    beast(c, at(-7.0, 0.0, 2.0).with_rotation(Quat::from_rotation_y(1.6)), Species::Cow, 0.0);
}

fn outhouse(c: &mut C, p: &Props, _: &ItemMats) {
    beast(c, at(0.0, 0.0, -0.9), Species::Giraffe, 0.0);
    let (w, d, h) = (2.2f32, 3.8f32, 3.0f32);
    for s in [-0.5f32, 0.5] {
        put(c, &p.a.cube, &p.wood, at(w * s, h * 0.5, -0.8), [0.12, h, d]);
        put(c, &p.a.cube, &p.wood, at(0.0, h * 0.5, -0.8 + d * s), [w, h, 0.12]);
    }
    put(c, &p.a.cube, &p.dark, at(0.0, 2.2, 1.17), [0.5, 0.5, 0.05]);
    // what's left of the roof
    put(c, &p.a.cube, &p.wood, at(0.2, h + 0.1, -1.9).with_rotation(Quat::from_rotation_x(0.35)), [w + 0.5, 0.12, 1.9]);
    put(c, &p.a.cube, &p.wood, at(2.0, 0.1, 1.6).with_rotation(Quat::from_rotation_y(0.7)), [w, 0.12, 1.5]);
    // the queue
    for (k, m) in [Mood::Dance, Mood::Stand, Mood::Dance].into_iter().enumerate() {
        person(c, at(-1.4 - 1.3 * k as f32, 0.0, 2.6 + 0.3 * k as f32).with_rotation(Quat::from_rotation_y(0.8)), m);
    }
}

fn trampoline(c: &mut C, p: &Props, _: &ItemMats) {
    put(c, &p.a.cyl, &p.party[4], at(0.0, 0.95, 0.0), [7.0, 0.25, 7.0]);
    put(c, &p.a.cyl, &p.dark, at(0.0, 1.0, 0.0), [6.2, 0.26, 6.2]);
    for k in 0..8 {
        let a = k as f32 * TAU / 8.0;
        put(c, &p.a.cyl, &p.metal, at(a.cos() * 3.3, 0.45, a.sin() * 3.3), [0.14, 1.0, 0.14]);
    }
    let t = at(0.0, 1.1, 0.0).with_rotation(Quat::from_rotation_y(1.1));
    c.spawn((t, Visibility::default(), moving(How::Flip(8.0, 0.4), t))).with_children(|c| beast(c, Transform::default(), Species::Cow, 10.0));
    person(c, at(4.6, 0.0, 1.0).with_rotation(Quat::from_rotation_y(-1.7)), Mood::Wave);
    person(c, at(-4.4, 0.0, 1.8).with_rotation(Quat::from_rotation_y(1.9)), Mood::Wave);
}

fn bull_chase(c: &mut C, p: &Props, _: &ItemMats) {
    put(c, &p.a.rock, &p.dirt, at(0.0, 0.1, 0.0), [1.6, 0.9, 1.3]);
    let t = Transform::default();
    c.spawn((t, Visibility::default(), moving(How::Turn(Vec3::Y, -1.5), t))).with_children(|c| {
        // clockwise: the way they're facing is the way round
        for (k, sp) in [None, None, Some(Species::Bull)].into_iter().enumerate() {
            let a = 0.45 * k as f32 + if k == 2 { 0.35 } else { 0.0 };
            let at = Transform::from_xyz(a.cos() * 6.0, 0.0, -a.sin() * 6.0).with_rotation(Quat::from_rotation_y(a));
            match sp {
                Some(sp) => beast(c, at, sp, 22.0),
                None => person(c, at, Mood::Panic),
            }
        }
    });
}

fn cookout(c: &mut C, p: &Props, _: &ItemMats) {
    // half an oil drum of coals
    put(c, &p.a.cyl, &p.dark, at(0.0, 1.15, 1.6).with_rotation(Quat::from_rotation_z(PI / 2.0)), [1.1, 2.2, 1.1]);
    put(c, &p.a.cube, &p.coal, at(0.0, 1.62, 1.6), [1.9, 0.16, 0.7]);
    for k in 0..9 {
        put(c, &p.a.cube, &p.metal, at(-0.9 + 0.225 * k as f32, 1.74, 1.6), [0.04, 0.04, 0.9]);
    }
    for (x, z) in [(-0.8f32, 1.2f32), (0.8, 1.2), (-0.8, 2.0), (0.8, 2.0)] {
        rod(c, p, &p.metal, Vec3::new(x, 0.0, z), Vec3::new(x, 1.0, z), 0.09);
    }
    for (x, k) in [(-0.5f32, 2usize), (0.3, 3)] {
        put(c, &p.a.cyl, &p.party[k], at(x, 1.82, 1.6), [0.5, 0.12, 0.5]);
    }
    // the chefs, up on their hind legs
    for (x, yaw) in [(-1.3f32, 0.25f32), (1.6, -0.35)] {
        let t = at(x, 0.15, -1.2).with_rotation(Quat::from_rotation_y(yaw));
        c.spawn((t, Visibility::default(), moving(How::Sway(0.06, 2.2), t))).with_children(|c| {
            beast(c, at(0.0, 1.3, 0.2).with_rotation(Quat::from_rotation_x(-1.15)), Species::Cow, 0.0);
        });
    }
    // and the guests
    put(c, &p.a.cube, &p.wood, at(-5.0, 0.95, 1.5), [3.4, 0.12, 1.4]);
    for s in [-1.3f32, 1.3] {
        put(c, &p.a.cube, &p.wood, at(-5.0 + s, 0.45, 1.5), [0.15, 0.9, 1.2]);
    }
    beast(c, at(-5.0, 0.0, -0.8), Species::Donkey, 0.0);
    person(c, at(-5.2, 1.0, 1.5), Mood::Dance);
}

fn tug_of_war(c: &mut C, p: &Props, _: &ItemMats) {
    let t = Transform::default();
    c.spawn((t, Visibility::default(), moving(How::Sway(0.02, 3.0), t))).with_children(|c| {
        rod(c, p, &p.white, Vec3::new(-6.0, 1.3, 0.0), Vec3::new(5.0, 1.6, 0.0), 0.1);
        put(c, &p.a.cube, &p.party[0], at(0.0, 1.25, 0.0), [0.1, 0.5, 0.3]);
        for k in 0..4 {
            person(c, at(-2.2 - 1.2 * k as f32, 0.0, 0.25 * (k as f32 * 3.0).cos()).with_rotation(Quat::from_rotation_y(PI / 2.0) * Quat::from_rotation_x(-0.5)), Mood::Panic);
        }
        // losing to a dog
        beast(c, at(5.8, 0.0, 0.0).with_rotation(Quat::from_rotation_y(-PI / 2.0)), Species::Shiba, 4.0);
    });
    put(c, &p.a.sphere, &p.dirt, at(0.0, 0.0, 0.0), [5.0, 0.25, 3.0]);
}

fn conga(c: &mut C, p: &Props, _: &ItemMats) {
    for k in 0..6 {
        let a = k as f32 * TAU / 6.0;
        rod(c, p, &p.wood, Vec3::new(a.cos() * 1.1, 0.0, a.sin() * 1.1), Vec3::new(0.0, 1.5, 0.0), 0.2);
    }
    put(c, &p.a.cone, &p.coal, at(0.0, 1.1, 0.0), [1.1, 2.2, 1.1]);
    let t = Transform::default();
    c.spawn((t, Visibility::default(), moving(How::Turn(Vec3::Y, -0.5), t))).with_children(|c| {
        for k in 0..6 {
            let a = k as f32 * TAU / 6.0;
            let at = Transform::from_xyz(a.cos() * 4.6, 0.0, -a.sin() * 4.6).with_rotation(Quat::from_rotation_y(a));
            match k {
                0 => beast(c, at, Species::Alpaca, 4.0),
                3 => beast(c, at, Species::Horse, 4.0),
                _ => person(c, at, Mood::Dance),
            }
        }
    });
}
