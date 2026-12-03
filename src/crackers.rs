//! Things that fizz and go bang: the string of firecrackers left popping in the road, lit fuses, and the
//! explosions. Looks and sounds only, so every machine makes its own (items.rs decides who it frightens).

use bevy::prelude::*;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use crate::audio::{buf, normalize, play, t_of, wav, Noise};
use crate::items::{FxKind, ItemEnt, ItemMats};
use crate::model::ModelAssets;
use crate::race::{spawn_dust, FxAssets, Horse, Thrown};
use crate::GameState;

/// How long a string keeps going, in seconds.
pub const BURN: f32 = 9.0;

pub struct CrackersPlugin;

impl Plugin for CrackersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Bangs>().add_systems(Update, (pops, fuses).run_if(in_state(GameState::Race)));
    }
}

#[derive(Resource)]
struct Bangs {
    pop: Vec<Handle<AudioSource>>,
    sizzle: Handle<AudioSource>,
}

impl FromWorld for Bangs {
    fn from_world(world: &mut World) -> Self {
        let mut a = world.resource_mut::<Assets<AudioSource>>();
        let mut add = |s: Vec<f32>| a.add(AudioSource { bytes: Arc::from(wav(&s).into_boxed_slice()) });
        Bangs { pop: (0..6).map(|i| add(pop(i))).collect(), sizzle: add(sizzle()) }
    }
}

/// The string itself: fat red bangers zigzagging across the road, on a fuse.
pub fn string(c: &mut ChildSpawnerCommands, ma: &ModelAssets, im: &ItemMats) {
    for k in 0..16 {
        let x = (k as f32 - 7.5) * 0.85;
        let z = if k % 2 == 0 { 0.9 } else { -0.9 };
        let r = Quat::from_rotation_y(0.5 * z) * Quat::from_rotation_x(FRAC_PI_2);
        c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(im.dynamite.clone()), Transform::from_xyz(x, 0.42, z).with_rotation(r).with_scale(Vec3::new(0.75, 1.75, 0.75))));
    }
    c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(im.rope.clone()), Transform::from_xyz(0.0, 0.24, 0.0).with_rotation(Quat::from_rotation_z(FRAC_PI_2)).with_scale(Vec3::new(0.16, 13.6, 0.16))));
}

fn sparks(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, at: Vec3, n: usize, power: f32, size: f32) {
    let mut rng = rand::thread_rng();
    for _ in 0..n {
        let a = rng.gen_range(0.0..TAU);
        let v = Vec3::new(a.cos(), rng.gen_range(0.5..1.9), a.sin()) * power * rng.gen_range(0.5..1.2);
        let m = [&fx.hot, &fx.gold, &fx.fire, &fx.hot][rng.gen_range(0..4)];
        spawn_dust(commands, &ma.sphere, m, at, v, size * rng.gen_range(0.6..1.3), rng.gen_range(0.3..0.75), 16.0);
    }
}

/// A proper explosion: white-hot, then orange, then a lot of smoke.
pub fn blast(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, at: Vec3, size: f32) {
    let mut rng = rand::thread_rng();
    spawn_dust(commands, &ma.sphere, &fx.hot, at, Vec3::ZERO, 5.0 * size, 0.12, 0.0);
    for _ in 0..14 {
        let v = Vec3::new(rng.gen_range(-9.0..9.0), rng.gen_range(1.0..11.0), rng.gen_range(-9.0..9.0)) * size;
        spawn_dust(commands, &ma.sphere, &fx.fire, at, v, rng.gen_range(1.0..2.2) * size, rng.gen_range(0.25..0.5), 0.0);
    }
    for _ in 0..8 {
        let v = Vec3::new(rng.gen_range(-5.0..5.0), rng.gen_range(2.0..7.0), rng.gen_range(-5.0..5.0)) * size;
        spawn_dust(commands, &ma.sphere, &fx.smoke, at, v, rng.gen_range(1.6..3.0) * size, rng.gen_range(1.0..1.9), -1.0);
    }
    sparks(commands, fx, ma, at, (26.0 * size) as usize, 15.0 * size, 0.2);
}

#[allow(clippy::too_many_arguments)]
fn pops(
    mut commands: Commands,
    time: Res<Time>,
    b: Res<Bangs>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    im: Res<ItemMats>,
    horses: Query<&Horse>,
    strings: Query<&ItemEnt>,
    mut hiss: Local<f32>,
    mut next: Local<f32>,
) {
    let dt = time.delta_secs().min(0.05);
    let mut rng = rand::thread_rng();
    let ear = horses.iter().find(|h| h.is_player).map(|h| h.pos).unwrap_or_default();
    let mut near = f32::MAX;
    *next -= dt;
    let go = *next <= 0.0;
    if go {
        // pop pop pop-pop-pop ... pop pop
        *next = if rng.gen_bool(0.16) { rng.gen_range(0.2..0.42) } else { rng.gen_range(0.03..0.13) };
    }
    for it in strings.iter().filter(|it| it.kind == FxKind::Crackers) {
        let d = it.pos.xz().distance(ear);
        near = near.min(d);
        if d > 220.0 {
            continue;
        }
        let along = Quat::from_rotation_y(it.yaw) * Vec3::X;
        // the fuse, fizzing its way along
        if rng.gen::<f32>() < 45.0 * dt {
            let k = (it.aux / BURN).clamp(0.0, 1.0) * 12.8 - 6.4;
            sparks(&mut commands, &fx, &ma, it.pos + along * k + Vec3::Y * 0.4, 3, 8.0, 0.24);
        }
        if !go {
            continue;
        }
        let at = it.pos + along * rng.gen_range(-6.4..6.4) + Vec3::new(0.0, rng.gen_range(0.5..2.6), rng.gen_range(-1.4..1.4));
        let big = rng.gen_bool(0.12);
        let k = if big { 3.2 } else { 1.8 };
        spawn_dust(&mut commands, &ma.sphere, &fx.hot, at, Vec3::ZERO, 3.0 * k, 0.12, 0.0);
        spawn_dust(&mut commands, &ma.sphere, &fx.fire, at, Vec3::Y, 1.6 * k, 0.2, 0.0);
        sparks(&mut commands, &fx, &ma, at, if big { 22 } else { 10 }, 11.0 * k.sqrt(), 0.3);
        // every so often one leaps up and bursts over everybody's heads
        if rng.gen_bool(0.22) {
            let up = at + Vec3::new(rng.gen_range(-3.0..3.0), rng.gen_range(3.0..7.5), rng.gen_range(-3.0..3.0));
            let m = &fx.rainbow[rng.gen_range(0..fx.rainbow.len())];
            spawn_dust(&mut commands, &ma.sphere, &fx.hot, up, Vec3::ZERO, 3.2, 0.12, 0.0);
            for j in 0..18 {
                let a = j as f32 * 2.4;
                let y = 1.0 - j as f32 / 8.5;
                let r = (1.0 - y * y).max(0.0).sqrt();
                spawn_dust(&mut commands, &ma.sphere, m, up, Vec3::new(a.cos() * r, y, a.sin() * r) * 8.0, 0.36, 0.8, 5.0);
            }
        }
        spawn_dust(&mut commands, &ma.sphere, &fx.smoke, at, Vec3::new(rng.gen_range(-1.0..1.0), 2.0, rng.gen_range(-1.0..1.0)), 0.9 * k, 1.5, -0.5);
        for _ in 0..3 {
            // shreds of red paper
            let v = Vec3::new(rng.gen_range(-5.0..5.0), rng.gen_range(3.0..8.0), rng.gen_range(-5.0..5.0));
            spawn_dust(&mut commands, &ma.cube, &im.dynamite, at, v, 0.2, 1.1, 13.0);
        }
        let att = (1.0 - d / 130.0).clamp(0.0, 1.0);
        play(&mut commands, &b.pop[rng.gen_range(0..b.pop.len())], att * rng.gen_range(0.55..0.9) * if big { 1.25 } else { 1.0 }, if big { 0.55 } else { rng.gen_range(0.85..1.35) });
    }
    *hiss -= dt;
    if *hiss <= 0.0 && near < 90.0 {
        *hiss = 0.55;
        play(&mut commands, &b.sizzle, 0.55 * (1.0 - near / 90.0), rng.gen_range(0.92..1.1));
    }
}

/// Lit dynamite (and the flashbang) trails sparks and hisses on its way to you.
#[allow(clippy::too_many_arguments)]
fn fuses(
    mut commands: Commands,
    time: Res<Time>,
    b: Res<Bangs>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    horses: Query<&Horse>,
    lit: Query<(&Transform, &Thrown), Without<Horse>>,
    mut hiss: Local<f32>,
) {
    let dt = time.delta_secs().min(0.05);
    let mut rng = rand::thread_rng();
    let ear = horses.iter().find(|h| h.is_player).map(|h| h.pos).unwrap_or_default();
    *hiss -= dt;
    for (t, _) in &lit {
        if rng.gen::<f32>() < 60.0 * dt {
            let at = t.translation + t.rotation * Vec3::Y;
            sparks(&mut commands, &fx, &ma, at, 3, 4.0, 0.13);
            spawn_dust(&mut commands, &ma.sphere, &fx.smoke, at, Vec3::Y, 0.4, 0.7, 0.0);
        }
        let d = t.translation.xz().distance(ear);
        if *hiss <= 0.0 && d < 60.0 {
            *hiss = 0.5;
            play(&mut commands, &b.sizzle, 0.7 * (1.0 - d / 60.0), 1.15);
        }
    }
}

// ============================================================ synthesis

/// One banger: a hard crack with a small thump under it and a slap back off the hills.
fn pop(v: u32) -> Vec<f32> {
    let mut s = buf(0.3);
    let mut n = Noise(5100 + v * 37);
    let f = 150.0 + 28.0 * v as f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let w = n.next();
        let echo = if t > 0.07 { w * 0.16 * (-(t - 0.07) * 26.0).exp() } else { 0.0 };
        *x = w * (-t * 75.0).exp() + (TAU * f * t * (1.0 - t)).sin() * 0.8 * (-t * 48.0).exp() + echo;
    }
    normalize(&mut s, 0.95);
    s
}

/// A burning fuse: thin hiss, full of little crackles.
fn sizzle() -> Vec<f32> {
    let mut s = buf(0.75);
    let mut n = Noise(6200);
    let (mut last, mut tick) = (0.0f32, 0.0f32);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let w = n.next();
        let high = w - last;
        last = w;
        if n.next() > 0.996 {
            tick = 1.0;
        }
        tick *= 0.97;
        let fade = (t * 12.0).min(1.0) * ((0.75 - t) * 5.0).clamp(0.0, 1.0);
        *x = (high * 0.35 + w * tick * 0.9) * fade;
    }
    normalize(&mut s, 0.7);
    s
}
