//! The horse's own noises, synthesized: hoofbeats in step with the legs (walk / gallop, different on
//! dirt, grass and hard roads), dirt sliding in a drift, grass swish, hard breathing, jumps, landings,
//! body bumps, wing beats, the trampoline and nearby rattlesnakes. Nearby rivals are audible too.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use bevy::audio::{PlaybackMode, Volume};
use bevy::prelude::*;
use rand::Rng;

use crate::audio::{buf, lowpass, normalize, play, t_of, wav, Noise};
use crate::data::{FORM_TRAIN, FORM_TREX};
use crate::race::{drift_tier, Horse, RaceState};
use crate::track::{Shortcut, Track};
use crate::GameState;

pub struct FoleyPlugin;

impl Plugin for FoleyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Foley>()
            .add_systems(OnEnter(GameState::Race), start_loops)
            .add_systems(Update, (hooves, one_shots, loops).run_if(in_state(GameState::Race)));
    }
}

#[derive(Resource)]
struct Foley {
    dirt: Vec<Handle<AudioSource>>,
    grass: Vec<Handle<AudioSource>>,
    hard: Vec<Handle<AudioSource>>,
    slide: Handle<AudioSource>,
    swish: Handle<AudioSource>,
    rattle: Handle<AudioSource>,
    snort: Handle<AudioSource>,
    land: Handle<AudioSource>,
    bump: Handle<AudioSource>,
    wing: Handle<AudioSource>,
    boing: Handle<AudioSource>,
    tier: Handle<AudioSource>,
    roar: Handle<AudioSource>,
    whistle: Handle<AudioSource>,
    chuff: Handle<AudioSource>,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum LoopKind {
    Slide,
    Swish,
    Rattle,
}

impl FromWorld for Foley {
    fn from_world(world: &mut World) -> Self {
        let mut a = world.resource_mut::<Assets<AudioSource>>();
        let mut add = |s: Vec<f32>| a.add(AudioSource { bytes: Arc::from(wav(&s).into_boxed_slice()) });
        Foley {
            dirt: (0..5).map(|i| add(hoof(i, 78.0, 0.5, 0.22))).collect(),
            grass: (0..4).map(|i| add(hoof(10 + i, 62.0, 0.35, 0.1))).collect(),
            hard: (0..4).map(|i| add(hoof_hard(20 + i))).collect(),
            slide: add(slide()),
            swish: add(swish()),
            rattle: add(rattle()),
            snort: add(snort()),
            land: add(land()),
            bump: add(bump()),
            wing: add(wing()),
            boing: add(boing()),
            tier: add(tier()),
            roar: add(roar()),
            whistle: add(whistle()),
            chuff: add(chuff()),
        }
    }
}

// ============================================================ systems

fn start_loops(mut commands: Commands, f: Res<Foley>) {
    for (h, kind) in [(&f.slide, LoopKind::Slide), (&f.swish, LoopKind::Swish), (&f.rattle, LoopKind::Rattle)] {
        commands.spawn((AudioPlayer(h.clone()), PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(0.0), ..default() }, kind, DespawnOnExit(GameState::Race)));
    }
}

/// Strides per second and the moments in a stride when a hoof lands (with how hard). Matches the clip
/// speeds in real.rs: gallop 0.583 s per stride at 32 m/s, walk 1.167 s at 5 m/s.
fn gait(speed: f32) -> (f32, &'static [(f32, f32)]) {
    if speed > 12.0 {
        // ba-da-da-DUM, then all four hooves off the ground
        ((speed / 32.0).clamp(0.7, 2.4) / 0.583, &[(0.0, 0.7), (0.17, 0.85), (0.3, 0.8), (0.46, 1.0)])
    } else {
        ((speed / 5.0).clamp(0.6, 2.0) / 1.167, &[(0.0, 0.6), (0.25, 0.5), (0.5, 0.6), (0.75, 0.5)])
    }
}

/// You, plus the three nearest rivals, each on their own stride clock.
fn hooves(mut commands: Commands, time: Res<Time>, f: Res<Foley>, race: Res<RaceState>, track: Option<Res<Track>>, horses: Query<(Entity, &Horse)>, mut clock: Local<HashMap<Entity, f32>>) {
    let Some((pe, p)) = horses.iter().find(|(_, h)| h.is_player) else { return };
    if race.time == 0.0 {
        clock.clear();
    }
    let dt = time.delta_secs().min(0.05);
    let mut near: Vec<(f32, Entity, &Horse)> = horses.iter().filter(|(e, h)| *e != pe && h.pos.distance(p.pos) < 35.0).map(|(e, h)| (h.pos.distance(p.pos), e, h)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(3);
    near.push((0.0, pe, p));
    let mut rng = rand::thread_rng();
    for (d, e, h) in near {
        let speed = h.speed.abs();
        let grounded = h.air() - h.deck < 0.2 && h.fall_t <= 0.0;
        let (rate, beats) = gait(speed);
        let was = clock.get(&e).copied().unwrap_or_else(|| rng.gen());
        let now = was + rate * dt;
        clock.insert(e, now.fract());
        if speed < 1.2 || !grounded || is_train(h) || h.drifting && e == pe && rng.gen_bool(0.4) {
            continue;
        }
        let hard = h.on.and_then(|b| track.as_ref().and_then(|t| t.branches.get(b).map(|b| b.kind != Shortcut::GoatTrail))).unwrap_or(false) || h.deck > 0.2;
        let set = if hard { &f.hard } else if h.offroad > 0.5 { &f.grass } else { &f.dirt };
        let loud = (0.16 + speed / 110.0).min(0.6) * if e == pe { 1.0 } else { 0.5 * (1.0 - d / 35.0).powi(2) };
        for (at, vol) in beats {
            // did this hoof land during the frame (allowing for the stride wrapping round)?
            if (was < *at && now >= *at) || now >= 1.0 + *at {
                play(&mut commands, &set[rng.gen_range(0..set.len())], loud * vol, rng.gen_range(0.92..1.1));
            }
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Was {
    air: f32,
    jump_t: f32,
    launch_t: f32,
    bumped_t: f32,
    tier: u8,
    wing: i32,
    breath: f32,
    form_t: f32,
    chuff: f32,
}

fn is_train(h: &Horse) -> bool {
    h.plowing() && h.stats.form == FORM_TRAIN
}

fn one_shots(mut commands: Commands, time: Res<Time>, f: Res<Foley>, horses: Query<(Entity, &Horse)>, mut was: Local<HashMap<Entity, Was>>) {
    let Some((pe, p)) = horses.iter().find(|(_, h)| h.is_player) else { return };
    let mut rng = rand::thread_rng();
    let t = time.elapsed_secs();
    for (e, h) in &horses {
        let mine = e == pe;
        let att = if mine { 1.0 } else { (1.0 - h.pos.distance(p.pos) / 45.0).max(0.0).powi(2) * 0.6 };
        let w = was.entry(e).or_default();
        let tier = if h.drifting { drift_tier(h.drift_t) as u8 } else { 0 };
        let air = h.air() - h.deck;
        if att > 0.02 {
            if h.jump_t > w.jump_t + 0.3 {
                play(&mut commands, &f.snort, 0.45 * att, rng.gen_range(0.95..1.15));
            }
            if w.air > 0.5 && air <= 0.15 && h.fall_t <= 0.0 {
                play(&mut commands, &f.land, 0.75 * att, rng.gen_range(0.9..1.05));
            }
            if h.launch_t > w.launch_t + 0.5 {
                play(&mut commands, &f.boing, 0.6 * att, 1.0);
            }
            if h.bumped_t > w.bumped_t + 0.3 {
                play(&mut commands, &f.bump, 0.7 * att, rng.gen_range(0.85..1.1));
            }
            if h.buffalo_t > w.form_t + 0.5 {
                match h.stats.form {
                    FORM_TREX => play(&mut commands, &f.roar, 0.9 * att, rng.gen_range(0.92..1.05)),
                    FORM_TRAIN => play(&mut commands, &f.whistle, 0.7 * att, 1.0),
                    _ => {}
                }
            }
            if is_train(h) {
                w.chuff -= time.delta_secs() * (h.speed / 9.0).clamp(2.0, 9.0);
                if w.chuff <= 0.0 {
                    w.chuff = 1.0;
                    play(&mut commands, &f.chuff, 0.45 * att, rng.gen_range(0.95..1.08));
                }
            }
            if mine && tier > w.tier {
                play(&mut commands, &f.tier, 0.35, 0.8 + 0.25 * tier as f32);
            }
            // one wing beat per downstroke (model.rs flaps at 7.5 rad/s)
            let beat = (t * 7.5 / TAU).floor() as i32;
            if h.flying() && beat != w.wing {
                play(&mut commands, &f.wing, 0.35 * att, rng.gen_range(0.9..1.1));
            }
            w.wing = beat;
        }
        // blowing hard at a gallop, harder when flat out
        if mine && h.speed > 20.0 && h.fall_t <= 0.0 {
            w.breath -= time.delta_secs();
            if w.breath <= 0.0 {
                w.breath = rng.gen_range(1.4..2.6) * (40.0 / h.speed).clamp(0.5, 1.2);
                play(&mut commands, &f.snort, 0.14 + 0.1 * (h.speed / 70.0).min(1.0), rng.gen_range(0.75..0.95));
            }
        }
        w.form_t = h.buffalo_t;
        w.air = air;
        w.jump_t = h.jump_t;
        w.launch_t = h.launch_t;
        w.bumped_t = h.bumped_t;
        w.tier = tier;
    }
}

fn loops(time: Res<Time>, gv: Res<GlobalVolume>, race: Res<RaceState>, track: Option<Res<Track>>, horses: Query<&Horse>, mut sinks: Query<(&LoopKind, &mut AudioSink)>, mut level: Local<[f32; 3]>) {
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let grounded = h.air() - h.deck < 0.2 && h.fall_t <= 0.0;
    let sp = (h.speed.abs() / 45.0).clamp(0.0, 1.3);
    let snake = match track {
        Some(t) if !race.cloud && !race.deathmatch => crate::props::snake_spots(&t).iter().map(|s| s.distance(h.pos)).fold(f32::MAX, f32::min),
        _ => f32::MAX,
    };
    let want = [
        if h.drifting && grounded { 0.25 + 0.45 * sp } else { 0.0 },
        if grounded && race.started { 0.4 * h.offroad * sp } else { 0.0 },
        (1.0 - snake / 22.0).clamp(0.0, 1.0) * 0.5,
    ];
    let k = (time.delta_secs() * 12.0).min(1.0);
    for (kind, mut s) in &mut sinks {
        let i = *kind as usize;
        level[i] += (want[i] - level[i]) * k;
        s.set_volume(Volume::Linear(gv.volume.to_linear() * level[i]));
        if *kind != LoopKind::Rattle {
            s.set_speed(0.75 + 0.35 * sp + if i == 0 { 0.12 * drift_tier(h.drift_t) as f32 } else { 0.0 });
        }
    }
}

// ============================================================ synthesis

/// A hoof into soft ground: a low thump that drops in pitch, plus a little kicked-up grit.
fn hoof(v: u32, f0: f32, grit: f32, snap: f32) -> Vec<f32> {
    let mut s = buf(0.2);
    let mut n = Noise(700 + v * 31);
    let (mut ph, mut y) = (0.0f32, 0.0f32);
    let f0 = f0 * (1.0 + 0.05 * (v % 5) as f32);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        ph += TAU * f0 * (1.0 + 1.4 * (-t * 60.0).exp()) / 22050.0;
        y += 0.25 * (n.next() - y);
        *x = ph.sin() * (-t * 26.0).exp() + y * grit * (-t * 30.0).exp() + n.next() * snap * (-t * 190.0).exp();
    }
    normalize(&mut s, 0.9);
    s
}

/// Horseshoe on a road: short, woody, ringing.
fn hoof_hard(v: u32) -> Vec<f32> {
    let mut s = buf(0.12);
    let mut n = Noise(900 + v * 17);
    let f = 620.0 + 55.0 * (v % 4) as f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        *x = (TAU * f * t).sin() * 0.6 * (-t * 70.0).exp() + (TAU * f * 2.3 * t).sin() * 0.3 * (-t * 110.0).exp() + (TAU * 130.0 * t).sin() * 0.5 * (-t * 45.0).exp() + n.next() * 0.4 * (-t * 220.0).exp();
    }
    normalize(&mut s, 0.8);
    s
}

/// Make a loop seamless: fade the tail into the head.
fn seamless(mut s: Vec<f32>) -> Vec<f32> {
    let f = 2200;
    let keep = s.len() - f;
    for i in 0..f {
        let k = i as f32 / f as f32;
        s[i] = s[i] * k.sqrt() + s[keep + i] * (1.0 - k).sqrt();
    }
    s.truncate(keep);
    s
}

/// Hooves ploughing sideways through dirt: rumbling noise with gravel ticks.
fn slide() -> Vec<f32> {
    let mut s = buf(1.6);
    let mut n = Noise(4242);
    let (mut lo, mut mid, mut tick) = (0.0f32, 0.0f32, 0.0f32);
    for x in s.iter_mut() {
        let w = n.next();
        lo += 0.06 * (w - lo);
        mid += 0.35 * (w - mid);
        if n.next() > 0.994 {
            tick = 1.0;
        }
        tick *= 0.985;
        *x = lo * 2.2 + (mid - lo) * 0.7 + n.next() * tick * 0.55;
    }
    let mut s = seamless(s);
    normalize(&mut s, 0.8);
    s
}

fn swish() -> Vec<f32> {
    let mut s = buf(1.5);
    let mut n = Noise(818);
    let mut y = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let w = n.next();
        y += 0.5 * (w - y);
        *x = (w - y) * (0.55 + 0.45 * (TAU * 4.0 * t_of(i)).sin());
    }
    let mut s = seamless(s);
    lowpass(&mut s, 0.6);
    normalize(&mut s, 0.6);
    s
}

fn rattle() -> Vec<f32> {
    let mut s = buf(1.2);
    let mut n = Noise(61);
    let mut y = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let w = n.next();
        y += 0.6 * (w - y);
        *x = (w - y) * (TAU * 25.0 * t_of(i)).sin().max(0.0).powi(3);
    }
    let mut s = seamless(s);
    normalize(&mut s, 0.6);
    s
}

/// A horse blowing through its nose: fluttering air.
fn snort() -> Vec<f32> {
    let mut s = buf(0.42);
    let mut n = Noise(333);
    let mut y = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let k = t / 0.42;
        y += 0.28 * (n.next() - y);
        *x = y * (0.55 + 0.45 * (TAU * (34.0 - 12.0 * k) * t).sin()) * (k * 14.0).min(1.0) * (1.0 - k).powf(1.4);
    }
    normalize(&mut s, 0.8);
    s
}

fn land() -> Vec<f32> {
    let mut s = buf(0.45);
    let mut n = Noise(512);
    let (mut ph, mut y) = (0.0f32, 0.0f32);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        // back hooves a moment after the front
        let env = (-t * 14.0).exp() + if t > 0.07 { 0.8 * (-(t - 0.07) * 16.0).exp() } else { 0.0 };
        ph += TAU * (48.0 + 70.0 * (-t * 25.0).exp()) / 22050.0;
        y += 0.2 * (n.next() - y);
        *x = (ph.sin() + y * 0.9) * env;
    }
    normalize(&mut s, 0.95);
    s
}

/// Two horses colliding: a meaty slap and a leather creak.
fn bump() -> Vec<f32> {
    let mut s = buf(0.3);
    let mut n = Noise(77);
    let mut y = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        y += 0.4 * (n.next() - y);
        *x = (TAU * (110.0 - 120.0 * t) * t).sin() * (-t * 20.0).exp() + y * 0.9 * (-t * 45.0).exp() + (TAU * 310.0 * t + 4.0 * (TAU * 37.0 * t).sin()).sin() * 0.12 * (-t * 12.0).exp();
    }
    normalize(&mut s, 0.9);
    s
}

fn wing() -> Vec<f32> {
    let mut s = buf(0.4);
    let mut n = Noise(1212);
    let mut y = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let k = t_of(i) / 0.4;
        y += (0.03 + 0.12 * (PI * k).sin()) * (n.next() - y);
        *x = y * (PI * k).sin().powi(2);
    }
    normalize(&mut s, 0.8);
    s
}

fn boing() -> Vec<f32> {
    let mut s = buf(0.9);
    let mut ph = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        ph += TAU * (150.0 + 260.0 * t + 45.0 * (TAU * 13.0 * t).sin()) / 22050.0;
        *x = (ph.sin() + 0.35 * (2.0 * ph).sin()) * (-t * 4.5).exp();
    }
    normalize(&mut s, 0.7);
    s
}

/// Drift charge tier reached: a spark of struck metal.
fn tier() -> Vec<f32> {
    let mut s = buf(0.3);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        *x = ((TAU * 1250.0 * t).sin() + 0.6 * (TAU * 1890.0 * t).sin()) * (-t * 16.0).exp();
    }
    normalize(&mut s, 0.6);
    s
}

fn roar() -> Vec<f32> {
    let mut s = buf(1.5);
    let mut n = Noise(6565);
    let (mut ph, mut y) = (0.0f32, 0.0f32);
    for (i, x) in s.iter_mut().enumerate() {
        let k = t_of(i) / 1.5;
        ph += TAU * (70.0 + 75.0 * (PI * k).sin()) * (1.0 + 0.05 * (TAU * 27.0 * t_of(i)).sin()) / 22050.0;
        y += 0.18 * (n.next() - y);
        let throat = (ph.fract_wave() * 1.2 + y * 2.2).tanh();
        *x = throat * (0.7 + 0.3 * (TAU * 31.0 * t_of(i)).sin()) * (k * 9.0).min(1.0) * (1.0 - k).powf(0.7);
    }
    lowpass(&mut s, 0.45);
    normalize(&mut s, 0.95);
    s
}

trait Wave {
    fn fract_wave(self) -> f32;
}
impl Wave for f32 {
    /// Saw wave of a phase in radians.
    fn fract_wave(self) -> f32 {
        (self / TAU).fract() * 2.0 - 1.0
    }
}

/// Three-note steam whistle, breathy, with a little scoop at each end.
fn whistle() -> Vec<f32> {
    let mut s = buf(1.3);
    let mut n = Noise(88);
    let mut ph = [0.0f32; 3];
    for (i, x) in s.iter_mut().enumerate() {
        let k = t_of(i) / 1.3;
        let env = (k * 14.0).min(1.0) * ((1.0 - k) * 7.0).min(1.0);
        let bend = 0.94 + 0.06 * env;
        let mut v = n.next() * 0.16;
        for (p, f) in ph.iter_mut().zip([466.0f32, 587.0, 698.0]) {
            *p += TAU * f * bend / 22050.0;
            v += p.sin() * 0.3 + (2.0 * *p).sin() * 0.08;
        }
        *x = v * env;
    }
    normalize(&mut s, 0.8);
    s
}

fn chuff() -> Vec<f32> {
    let mut s = buf(0.2);
    let mut n = Noise(1999);
    let mut y = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        y += 0.3 * (n.next() - y);
        *x = y * (t * 120.0).min(1.0) * (-t * 22.0).exp();
    }
    normalize(&mut s, 0.8);
    s
}
