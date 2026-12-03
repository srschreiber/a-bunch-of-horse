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
            .add_systems(PostUpdate, labels)
            .add_systems(Update, ghost_pad.run_if(|| std::env::var("HORSE_PAD").is_ok()))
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

/// Layout (PlayStation names, see `KEYS` for what to call them):
/// R2 gallop, L2 brake, left stick steer, right stick look around, Square drift (hold), X carrot boost (hold),
/// Circle jump, Triangle shoot, L1 item, R1 spur, D-pad up buffalo, D-pad down mule kick, D-pad left taunt (catchphrase), D-pad right dance, Create reset.
pub fn read_race(pads: &Query<&Gamepad>) -> Option<PadRace> {
    let g = pads.iter().next()?;
    let rt = g.get(GamepadButton::RightTrigger2).unwrap_or(0.0);
    let lt = g.get(GamepadButton::LeftTrigger2).unwrap_or(0.0);
    let mut steer = g.left_stick().x;
    // dead zone, then rescale so small stick moves still steer gently
    steer = if steer.abs() < 0.15 { 0.0 } else { steer.signum() * (steer.abs() - 0.15) / 0.85 };
    // (the brake wins if you're on both)
    let throttle = if lt > 0.1 { -lt } else if rt > 0.1 { rt.max(0.6) } else { 0.0 };
    Some(PadRace {
        throttle,
        steer,
        drift: g.pressed(GamepadButton::West),
        carrot: g.pressed(GamepadButton::South),
        jump: g.just_pressed(GamepadButton::East),
        spur: g.just_pressed(GamepadButton::RightTrigger),
        shoot: g.just_pressed(GamepadButton::North),
        item: g.just_pressed(GamepadButton::LeftTrigger),
        buffalo: g.just_pressed(GamepadButton::DPadUp),
        kick: g.just_pressed(GamepadButton::DPadDown),
        reset: g.just_pressed(GamepadButton::Select),
        dance: g.just_pressed(GamepadButton::DPadRight),
    })
}

/// Which key each button is, in the menus.
const MENU: [(GamepadButton, KeyCode); 13] = [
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

/// Menus: press the matching keys so menu code sees `just_pressed` this frame.
fn menu_keys(pads: Query<&Gamepad>, state: Res<State<GameState>>, time: Res<Time>, mut keys: ResMut<ButtonInput<KeyCode>>, mut stick: Local<(i8, i8)>, mut start: Local<f32>) {
    if *state.get() == GameState::Race {
        // in a race only the taunt goes through the keyboard path (D-pad left = T)
        for g in &pads {
            // (a menu button let go after the race began still has to come back up)
            for (b, k) in MENU {
                if g.just_released(b) {
                    keys.release(k);
                }
            }
            // hold Start to leave
            *start = if g.pressed(GamepadButton::Start) { *start + time.delta_secs() } else { 0.0 };
            if *start > 0.8 && *start < 5.0 {
                *start = 5.0;
                keys.release(KeyCode::Escape);
                keys.press(KeyCode::Escape);
            }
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
        if g.just_released(GamepadButton::DPadLeft) {
            keys.release(KeyCode::KeyT);
        }
        for (b, k) in MENU {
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

/// What's plugged in, so the prompts can use the names printed on it.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Keys,
    Xbox,
    PlayStation,
}

pub fn kind(pads: &Query<&Gamepad>) -> Kind {
    match pads.iter().next() {
        None => Kind::Keys,
        Some(g) if g.vendor_id() == Some(0x054c) => Kind::PlayStation,
        Some(_) => Kind::Xbox,
    }
}

/// Keys in a race: what the button is called on an Xbox pad, and on a PlayStation one.
const KEYS: [(&str, &str, &str); 14] = [
    ("W/S", "RT/LT", "R2/L2"),
    ("A/D", "STICK", "STICK"),
    ("CTRL/RMB", "X", "SQUARE"),
    ("SPACE", "B", "CIRCLE"),
    ("SHIFT", "A", "X"),
    ("V", "RB", "R1"),
    ("F/LMB", "Y", "TRIANGLE"),
    ("F", "Y", "TRIANGLE"),
    ("E", "LB", "L1"),
    ("Q", "UP", "UP"),
    ("C", "DOWN", "DOWN"),
    ("G", "RIGHT", "RIGHT"),
    ("R", "VIEW", "CREATE"),
    ("T", "LEFT", "LEFT"),
];
/// The same for the menus (see `MENU`).
const MENU_KEYS: [(&str, &str, &str); 7] =
    [("ENTER", "A", "X"), ("H", "Y", "TRIANGLE"), ("J", "VIEW", "CREATE"), ("C", "X", "SQUARE"), ("R", "LB", "L1"), ("X", "RB", "R1"), ("V", "RT", "R2")];

fn look_up(table: &[(&'static str, &'static str, &'static str)], kind: Kind, key: &str) -> Option<&'static str> {
    table.iter().find(|k| k.0 == key).map(|k| match kind {
        Kind::Keys => k.0,
        Kind::Xbox => k.1,
        Kind::PlayStation => k.2,
    })
}

/// What to press instead of this key, in a race.
pub fn button(kind: Kind, key: &'static str) -> &'static str {
    look_up(&KEYS, kind, key).unwrap_or(key)
}

/// Any "[KEY]" in a line becomes the button.
pub fn say(kind: Kind, line: &str) -> String {
    let mut s = String::new();
    for (i, part) in line.split('[').enumerate() {
        match part.split_once(']') {
            Some((key, rest)) if i > 0 => s += &format!("[{}]{rest}", look_up(&KEYS, kind, key).unwrap_or(key)),
            _ => s += part,
        }
    }
    s
}

/// The row of controls along the bottom: "KEY WHAT IT DOES   KEY WHAT IT DOES".
fn row(kind: Kind, line: &str) -> String {
    let one = |p: &str| p.split_once(' ').map_or(p.into(), |(key, what)| format!("{} {what}", look_up(&KEYS, kind, key).unwrap_or(key)));
    line.split("   ").map(one).collect::<Vec<_>>().join("   ")
}

/// Text that names a key: as written, and as it reads now.
#[derive(Component)]
struct Label {
    key: String,
    now: String,
}

/// Buttons instead of keys while there's a controller.
fn labels(mut commands: Commands, pads: Query<&Gamepad>, state: Res<State<GameState>>, fresh: Query<(Entity, &Text), (Added<Text>, Without<Label>)>, mut all: Query<(&mut Label, &mut Text)>) {
    let racing = *state.get() == GameState::Race;
    let table: &[_] = if racing { &KEYS } else { &MENU_KEYS };
    for (e, t) in &fresh {
        if table.iter().any(|k| k.0 == t.0) || racing && (t.0.contains('[') || t.0.starts_with("W/S ")) {
            commands.entity(e).try_insert(Label { key: t.0.clone(), now: t.0.clone() });
        }
    }
    let kind = kind(&pads);
    for (mut l, mut t) in &mut all {
        let want = match look_up(table, kind, &l.key) {
            Some(b) => b.into(),
            None if l.key.contains('[') => say(kind, &l.key),
            None => row(kind, &l.key),
        };
        if want != l.now && t.0 == l.now {
            t.0 = want.clone();
            l.now = want;
        }
    }
}

/// HORSE_PAD=1: an imaginary controller that starts a race and tries every button.
fn ghost_pad(time: Res<Time>, state: Res<State<GameState>>, mut pad: Local<Option<Entity>>, mut commands: Commands, mut out: MessageWriter<bevy::input::gamepad::RawGamepadEvent>, mut plug: MessageWriter<bevy::input::gamepad::GamepadConnectionEvent>, mut since: Local<(f32, usize)>) {
    use bevy::input::gamepad::*;
    let e = *pad.get_or_insert_with(|| {
        let e = commands.spawn_empty().id();
        plug.write(GamepadConnectionEvent::new(e, GamepadConnection::Connected { name: "ghost".into(), vendor_id: std::env::var("HORSE_PAD").is_ok_and(|v| v == "ps").then_some(0x054c), product_id: None }));
        e
    });
    let mut press = |b: GamepadButton, v: f32| {
        out.write(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(e, b, v)));
    };
    since.0 += time.delta_secs();
    if *state.get() != GameState::Race {
        // down, up, then A
        let k = (since.0 / 1.5) as usize;
        if k != since.1 {
            since.1 = k;
            press([GamepadButton::DPadRight, GamepadButton::South][k % 2], 1.0);
        } else if since.0 % 1.5 > 0.2 {
            press([GamepadButton::DPadRight, GamepadButton::South][k % 2], 0.0);
        }
        return;
    }
    use GamepadButton::*;
    const TRY: [GamepadButton; 10] = [South, East, West, North, DPadUp, DPadDown, DPadLeft, DPadRight, LeftTrigger, RightTrigger];
    press(RightTrigger2, 1.0);
    let k = since.0 as usize;
    if k != since.1 {
        since.1 = k;
        println!("[horse] pad: {:?}", TRY[k % TRY.len()]);
        press(TRY[k % TRY.len()], 1.0);
    } else if since.0.fract() > 0.6 {
        press(TRY[k % TRY.len()], 0.0);
    }
}
