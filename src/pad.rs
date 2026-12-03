//! Controller support.
//!
//! In a race, `race::player_input` reads the pad directly (analog stick + triggers), see `PadRace`.
//! In the menus, pad buttons are turned into the keys the menus already understand
//! (D-pad / left stick -> arrows, A -> Enter, B -> Escape, X -> C, Y -> H, LB -> R, RB -> X, RT -> V, View -> J), so every screen works
//! with a controller without its own pad code.

use bevy::input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::input::InputSystems;
use bevy::prelude::*;

use crate::GameState;

pub struct PadPlugin;

impl Plugin for PadPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, menu_keys.after(InputSystems))
            .add_systems(Update, rumble.run_if(in_state(GameState::Race)));
    }
}

/// Controller rumble: thump when you get hurt or knocked down, a tick for each drift tier,
/// a buzz when a boost kicks in.
fn rumble(
    pads: Query<Entity, With<Gamepad>>,
    horses: Query<&crate::race::Horse>,
    mut out: MessageWriter<GamepadRumbleRequest>,
    mut prev: Local<Option<(f32, u8, bool, bool)>>,
) {
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let tier = if h.drifting { crate::race::drift_tier(h.drift_t) } else { 0 };
    let boost = h.nitrous_on || h.spur_t > 0.0 || h.pad_t > 0.0 || h.rocket_t > 0.0;
    let down = h.fall_t > 0.0;
    let now = (h.health, tier, boost, down);
    let Some((hp, ptier, pboost, pdown)) = prev.replace(now) else { return };
    let mut req = |strong: f32, weak: f32, secs: f32| {
        for gamepad in &pads {
            out.write(GamepadRumbleRequest::Add {
                gamepad,
                intensity: GamepadRumbleIntensity { strong_motor: strong, weak_motor: weak },
                duration: std::time::Duration::from_secs_f32(secs),
            });
        }
    };
    if down && !pdown {
        req(1.0, 1.0, 0.45);
    } else if h.health < hp - 0.5 {
        let k = ((hp - h.health) / 40.0).clamp(0.3, 1.0);
        req(k, k * 0.6, 0.18 + 0.15 * k);
    }
    if tier > ptier {
        req(0.0, 0.35 + 0.2 * tier as f32, 0.08);
    }
    if boost && !pboost {
        req(0.25, 0.6, 0.25);
    }
}

/// Race controls from the first connected controller (merged with keyboard in player_input).
#[derive(Default, Clone, Copy)]
pub struct PadRace {
    pub throttle: f32,
    pub steer: f32,
    pub drift: bool,
    pub carrot: bool,
    pub jump: bool,
    pub spur: bool,
    pub shoot: bool,
    pub item: bool,
    pub buffalo: bool,
    pub kick: bool,
    pub reset: bool,
    pub dance: bool,
}

/// Layout (Xbox names):
/// RT gallop, LT brake, left stick steer, right stick look around, RB drift (hold), LB carrot boost (hold),
/// A jump, B spur, X shoot, Y item, D-pad up buffalo, D-pad down mule kick, D-pad left taunt (catchphrase), D-pad right dance, View reset.
pub fn read_race(pads: &Query<&Gamepad>) -> Option<PadRace> {
    let g = pads.iter().next()?;
    let rt = g.get(GamepadButton::RightTrigger2).unwrap_or(0.0);
    let lt = g.get(GamepadButton::LeftTrigger2).unwrap_or(0.0);
    let mut steer = g.left_stick().x;
    // dead zone, then rescale so small stick moves still steer gently
    steer = if steer.abs() < 0.15 { 0.0 } else { steer.signum() * (steer.abs() - 0.15) / 0.85 };
    let throttle = if rt > 0.1 { rt.max(0.6) } else if lt > 0.1 { -lt } else { 0.0 };
    Some(PadRace {
        throttle,
        steer,
        drift: g.pressed(GamepadButton::RightTrigger),
        carrot: g.pressed(GamepadButton::LeftTrigger),
        jump: g.just_pressed(GamepadButton::South),
        spur: g.just_pressed(GamepadButton::East),
        shoot: g.just_pressed(GamepadButton::West),
        item: g.just_pressed(GamepadButton::North),
        buffalo: g.just_pressed(GamepadButton::DPadUp),
        kick: g.just_pressed(GamepadButton::DPadDown),
        reset: g.just_pressed(GamepadButton::Select),
        dance: g.just_pressed(GamepadButton::DPadRight),
    })
}

/// Menus: press the matching keys so menu code sees `just_pressed` this frame.
fn menu_keys(pads: Query<&Gamepad>, state: Res<State<GameState>>, mut keys: ResMut<ButtonInput<KeyCode>>, mut stick: Local<(i8, i8)>) {
    if *state.get() == GameState::Race {
        // in a race only the taunt goes through the keyboard path (D-pad left = T)
        for g in &pads {
            if g.just_pressed(GamepadButton::DPadLeft) {
                keys.press(KeyCode::KeyT);
            }
            if g.just_released(GamepadButton::DPadLeft) {
                keys.release(KeyCode::KeyT);
            }
        }
        return;
    }
    for g in &pads {
        let map = [
            (GamepadButton::DPadUp, KeyCode::ArrowUp),
            (GamepadButton::DPadDown, KeyCode::ArrowDown),
            (GamepadButton::DPadLeft, KeyCode::ArrowLeft),
            (GamepadButton::DPadRight, KeyCode::ArrowRight),
            (GamepadButton::South, KeyCode::Enter),
            (GamepadButton::Start, KeyCode::Enter),
            (GamepadButton::East, KeyCode::Escape),
            (GamepadButton::West, KeyCode::KeyC),
            (GamepadButton::North, KeyCode::KeyH),
            (GamepadButton::LeftTrigger, KeyCode::KeyR),
            (GamepadButton::RightTrigger, KeyCode::KeyX),
            (GamepadButton::RightTrigger2, KeyCode::KeyV),
            (GamepadButton::Select, KeyCode::KeyJ),
        ];
        for (b, k) in map {
            if g.just_pressed(b) {
                keys.press(k);
            }
            if g.just_released(b) {
                keys.release(k);
            }
        }
        // left stick flicks act like the D-pad (one step per flick)
        let s = g.left_stick();
        let dir = |v: f32| if v > 0.6 { 1i8 } else if v < -0.6 { -1 } else { 0 };
        let now = (dir(s.x), dir(s.y));
        for (prev, cur, neg, pos) in [(stick.0, now.0, KeyCode::ArrowLeft, KeyCode::ArrowRight), (stick.1, now.1, KeyCode::ArrowDown, KeyCode::ArrowUp)] {
            if cur != prev {
                if prev != 0 {
                    keys.release(if prev > 0 { pos } else { neg });
                }
                if cur != 0 {
                    keys.press(if cur > 0 { pos } else { neg });
                }
            }
        }
        *stick = now;
    }
}
