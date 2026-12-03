//! HORSE_WATCH=1: say what's happening to the player, once a second, for somebody reading along.

use crate::GameState;
use crate::race::{Callout, Horse, RaceState};
use crate::track::Track;
use bevy::prelude::*;

pub struct WatchPlugin;

impl Plugin for WatchPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var("HORSE_WATCH").is_ok() {
            app.add_systems(Update, (states, racing.run_if(in_state(GameState::Race))));
        }
    }
}

fn states(state: Res<State<GameState>>) {
    if state.is_changed() {
        println!("[watch] screen: {:?}", state.get());
    }
}

/// Since the last line: time, frames, the longest frame, seconds on the gas / on the grass.
#[derive(Default)]
struct Tally {
    t: f32,
    frames: u32,
    worst: f32,
    gas: f32,
    grass: f32,
    said: String,
}

fn racing(time: Res<Time<Real>>, race: Res<RaceState>, track: Option<Res<Track>>, callout: Res<Callout>, q: Query<&Horse>, mut c: Local<Tally>) {
    let Some(h) = q.iter().find(|h| h.is_player) else { return };
    let dt = time.delta_secs();
    c.t += dt;
    c.frames += 1;
    c.worst = c.worst.max(dt);
    if h.ctl.throttle > 0.0 {
        c.gas += dt;
    }
    if h.offroad > 0.3 {
        c.grass += dt;
    }
    if callout.t > 0.0 && callout.text != c.said {
        c.said = callout.text.clone();
        println!("[watch] {:.1}s said: {}", race.time, c.said);
    }
    if c.t < 1.0 {
        return;
    }
    let at = track.map_or(0.0, |t| t.cum[h.idx.min(t.cum.len() - 1)]);
    let mut doing = String::new();
    for (on, what) in [
        (h.fall_t > 0.0, "DOWN"),
        (h.launch_t > 0.0, "flying"),
        (h.nitrous_on, "carrot"),
        (h.spur_t > 0.0, "spur"),
        (h.pad_t > 0.0, "booster"),
        (h.surge > 0.0, "run-up"),
        (h.drifting, "drift"),
        (h.buffalo_t > 0.0, "transformed"),
        (h.trap_t > 0.0, "slowed"),
        (h.spin_t > 0.0, "spinning"),
        (h.dance_t > 0.0, "dancing"),
        (h.on.is_some(), "shortcut"),
        (h.finished.is_some(), "finished"),
    ] {
        if on {
            doing += " ";
            doing += what;
        }
    }
    println!(
        "[watch] {:.0}s lap={} at={at:.0} place={} speed={:.0} gallop={:.0} hp={:.0} carrot={:.0} gas={:.0}% grass={:.0}% fps={:.0} worst={:.0}ms{doing}",
        race.time,
        h.lap + 1,
        h.place,
        h.speed,
        h.stats.top_speed * crate::race::PACE,
        h.health,
        h.energy,
        c.gas / c.t * 100.0,
        c.grass / c.t * 100.0,
        c.frames as f32 / c.t,
        c.worst * 1000.0,
    );
    *c = Tally { said: std::mem::take(&mut c.said), ..default() };
}
