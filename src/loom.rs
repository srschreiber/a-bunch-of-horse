//! The noises big things make while they're coming for you: the tornado's howl, the saucer's warble and
//! Bigfoot's feet. Every machine makes its own from whatever is nearby, so nothing is sent.

use bevy::prelude::*;
use std::f32::consts::TAU;
use std::sync::Arc;

use crate::audio::{buf, normalize, play, t_of, wav, Noise};
use crate::items::{FxKind, ItemEnt, UfoGhost, UfoStrike};
use crate::props::Bigfoot;
use crate::race::Horse;
use crate::GameState;

pub struct LoomPlugin;

impl Plugin for LoomPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Looms>().add_systems(Update, loom.run_if(in_state(GameState::Race)));
    }
}

#[derive(Resource)]
struct Looms([Handle<AudioSource>; 3]);

impl FromWorld for Looms {
    fn from_world(world: &mut World) -> Self {
        let mut a = world.resource_mut::<Assets<AudioSource>>();
        let mut add = |s: Vec<f32>| a.add(AudioSource { bytes: Arc::from(wav(&s).into_boxed_slice()) });
        Looms([add(howl()), add(warble()), add(stomp())])
    }
}

/// (how far off you hear it, seconds between plays, how loud)
const HOW: [(f32, f32, f32); 3] = [(90.0, 0.8, 0.9), (130.0, 0.85, 0.6), (75.0, 0.45, 1.3)];

#[allow(clippy::type_complexity)]
fn loom(
    mut commands: Commands,
    time: Res<Time>,
    l: Res<Looms>,
    horses: Query<&Horse>,
    items: Query<&ItemEnt>,
    ufos: Query<&Transform, Or<(With<UfoStrike>, With<UfoGhost>)>>,
    feet: Query<&Transform, With<Bigfoot>>,
    mut next: Local<[f32; 3]>,
) {
    let Some(me) = horses.iter().find(|h| h.is_player).map(|h| h.pos) else { return };
    let close = |d: f32, p: Vec3| d.min(p.xz().distance(me));
    let near = [
        items.iter().filter(|i| i.kind == FxKind::Tornado).map(|i| i.pos).fold(f32::MAX, close),
        ufos.iter().map(|t| t.translation).fold(f32::MAX, close),
        feet.iter().map(|t| t.translation).fold(f32::MAX, close),
    ];
    for (k, (range, every, vol)) in HOW.into_iter().enumerate() {
        next[k] -= time.delta_secs();
        if next[k] <= 0.0 && near[k] < range {
            next[k] = every;
            let a = 1.0 - near[k] / range;
            play(&mut commands, &l.0[k], vol * a * a.sqrt(), 0.95 + 0.12 * a);
        }
    }
}

/// Overlaps with the next one, so a string of them runs together.
fn swell(t: f32, len: f32) -> f32 {
    (std::f32::consts::PI * t / len).sin().max(0.0)
}

fn howl() -> Vec<f32> {
    let mut s = buf(1.6);
    let mut n = Noise(7100);
    let (mut lo, mut band) = (0.0f32, 0.0f32);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        // noise through a narrow filter that wanders up and down
        let f = 0.10 + 0.045 * (TAU * 1.25 * t).sin();
        let hi = n.next() - lo - 0.12 * band;
        band += f * hi;
        lo += f * band;
        *x = (band + 0.5 * lo) * swell(t, 1.6);
    }
    normalize(&mut s, 0.85);
    s
}

fn warble() -> Vec<f32> {
    let mut s = buf(1.7);
    let mut ph = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        ph += TAU * (520.0 + 130.0 * (TAU * 5.88 * t).sin()) / 22050.0;
        *x = (ph.sin() + 0.3 * (ph * 2.0).sin() + 0.35 * (ph * 0.25).sin()) * swell(t, 1.7);
    }
    normalize(&mut s, 0.6);
    s
}

fn stomp() -> Vec<f32> {
    let mut s = buf(0.4);
    let mut n = Noise(7300);
    let mut lo = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        lo += 0.12 * (n.next() - lo);
        *x = (TAU * (72.0 - 60.0 * t) * t).sin() * (-t * 11.0).exp() + lo * 1.6 * (-t * 22.0).exp();
    }
    normalize(&mut s, 0.95);
    s
}
