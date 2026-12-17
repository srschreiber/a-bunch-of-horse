//! The race itself: horse sim, AI, pickups, traps, farts, abilities, camera, effects.

use std::f32::consts::{PI, TAU};

use bevy::mesh::MeshTag;
use bevy::prelude::*;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::data::*;
use crate::model::*;
use crate::track::*;
use crate::audio::{Sfx, SfxQueue};
use crate::net::Net;
use crate::{AutoPlay, GameState, MainCamera, SkyMat};

pub const FALL_TIME: f32 = 2.0;
pub const NUM_RACERS: usize = 20;
/// Global pace multiplier: everything goes this much faster than the breed stats say.
pub const PACE: f32 = 0.81;
/// Momentum: speed above this many times your gallop drops off quickly; below it, it bleeds away slowly.
const COAST: f32 = 1.7;
/// Top-speed loss when fully out on the grass.
const OFFROAD_SLOW: f32 = 0.38;
/// Running onto the grass faster than you can go on it: how quickly you come down to its top speed (m/s per second).
const GRASS_DECEL: f32 = 6.0;
/// Extra slowdown in the deep rough, well off the road (on top of the grass): a full 1.0 of `offroad` costs OFFROAD_SLOW.
const DEEP_ROUGH: f32 = 0.45;
/// How far from the middle of the map you can ride.
const WORLD_EDGE: f32 = 1150.0;
/// Ground steeper than this (rise per metre) is a cliff: you can't ride up it.
const CLIFF: f32 = 1.1;

pub struct RacePlugin;

impl Plugin for RacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RaceState>()
            .init_resource::<Callout>()
            .init_resource::<Feed>()
            .init_resource::<CamShake>()
            .init_resource::<MouseLook>()
            .add_systems(Startup, (init_fx, soft_fx).chain())
            .add_systems(OnEnter(GameState::Race), setup_race)
            .init_resource::<NextRoster>()
            .configure_sets(
                Update,
                (RaceSet::Input, RaceSet::Net, RaceSet::Sim, RaceSet::Visual).chain().run_if(in_state(GameState::Race)),
            )
            .add_systems(Update, (countdown, player_input, ai_control).chain().in_set(RaceSet::Input))
            .add_systems(
                Update,
                (
                    crate::items::pre_physics,
                    update_locks,
                    (soften_hits, leaps, horse_physics, note_speed).chain(),
                    crate::items::apply_item_uses,
                    crate::items::item_sim,
                    hurdle_hits,
                    cow_hits,
                    crate::rail::train_hits,
                    horse_collisions,
                    interactions,
                    guns,
                    flies_and_poop,
                    score_points,
                    eliminator_tick,
                    spook_fear,
                )
                    .chain()
                    .in_set(RaceSet::Sim)
                    .run_if(is_authority),
            )
            .add_systems(
                Update,
                (
                    update_standings,
                    check_finish.run_if(is_authority),
                    fly_visuals,
                    sync_anim,
                    crate::items::spin_visual,
                    crate::items::item_visuals,
                    effects,
                    camera_follow,
                    host_snapshot,
                )
                    .chain()
                    .in_set(RaceSet::Visual),
            )
            .add_systems(Update, (host_apply_inputs, client_send_input, client_apply_snapshot, crate::items::client_items).chain().in_set(RaceSet::Net))
            .add_systems(Update, (bounce_spectators, animate_pickups, animate_hurdles).run_if(in_state(GameState::Race)))
            .add_systems(Update, grab_cursor)
            .add_systems(Update, hide_eliminated.run_if(in_state(GameState::Race)));
    }
}

/// Race frame order. The net layer slots in between input and simulation.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum RaceSet {
    Input,
    Net,
    Sim,
    Visual,
}

/// Offline and the host run the simulation; clients only render snapshots.
pub fn is_authority(net: Res<Net>) -> bool {
    !net.is_client()
}

// ============================================================ types

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    BearTrap,
    BeanCan,
    GoldenCarrot,
    FlySwarm,
    PoopBomb,
    /// Rare, only for riders outside the top 3: rainbow farts, huge speed, drives itself.
    Leprechaun,
    /// Rope the nearest rival ahead: you slingshot forward, they get yanked back.
    Lasso,
    /// A dust devil runs down the track ahead and launches anyone it catches.
    Tornado,
    /// Back-of-the-pack only: a herd of buffalo tramples everyone between you and the leader.
    Stampede,
    /// Fire-breath boosts (charges left); each leaves a burning patch behind.
    GhostPepper(u8),
    /// Three haybales dropped behind you.
    Haybale,
    /// Homes in on the leader and explodes (jump to dodge).
    Pigeon,
    /// Huge speed, drunken steering.
    Moonshine,
    /// Back-of-the-pack: everyone else turns into a slow, stubborn mule for a while.
    MuleCurse,
    /// Heat-seeking battering ram: charges down the track at the rider just ahead of you.
    Ram,
    /// Sprout wings: fly 10 ft up over everything for a few seconds, a bit quicker. Can't bump anyone.
    Pegasus,
    /// A deafening firecracker: every horse nearby panics and swerves about on its own.
    Firecracker,
    /// A UFO flies over the leader and drops a gigantic cow on them. Can't miss. Anyone close by is also under the cow.
    Ufo,
    /// Does nothing. Makes a fart noise. That's the item.
    WhoopieCushion,
}

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::BearTrap => "BEAR TRAP",
            Item::BeanCan => "CAN OF BEANS",
            Item::GoldenCarrot => "GOLDEN CARROT",
            Item::FlySwarm => "HORSE FLIES",
            Item::PoopBomb => "EXPLOSIVE POOP",
            Item::Leprechaun => "DANCING LEPRECHAUN",
            Item::Lasso => "LASSO",
            Item::Tornado => "TORNADO IN A JAR",
            Item::Stampede => "STAMPEDE",
            Item::GhostPepper(3) => "GHOST PEPPER x3",
            Item::GhostPepper(2) => "GHOST PEPPER x2",
            Item::GhostPepper(_) => "GHOST PEPPER",
            Item::Haybale => "HAYBALE WALL",
            Item::Pigeon => "DYNAMITE PIGEON",
            Item::Moonshine => "MOONSHINE",
            Item::MuleCurse => "MULE CURSE",
            Item::Ram => "BATTERING RAM",
            Item::Pegasus => "PEGASUS WINGS",
            Item::Firecracker => "FIRECRACKERS",
            Item::Ufo => "UFO (COW DELIVERY)",
            Item::WhoopieCushion => "WHOOPIE CUSHION",
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct Control {
    pub throttle: f32,
    pub steer: f32,
    pub spur: bool,
    pub nitrous: bool,
    pub use_item: bool,
    pub buffalo: bool,
    pub kick: bool,
    pub reset: bool,
    pub shoot: bool,
    pub drift: bool,
    pub jump: bool,
    pub dance: bool,
}

/// How long a dance on the saddle goes on.
const DANCE_TIME: f32 = 4.0;
/// The same in the air: 1 is a handstand on the horse's neck, 2 is flying along behind it, holding on.
const TRICK_TIME: f32 = 1.3;
const TRICKS: u8 = 2;
/// Style: extra cash for each finished dance, and how many count.
pub const STYLE_CASH: f32 = 0.02;
const STYLE_MAX: u8 = 5;
pub const RELOAD_TIME: f32 = 6.5;
pub const GUN_DAMAGE: f32 = 35.0;
/// Seconds between shots for each weapon (WEAPON_NAMES order).
pub fn reload_time(weapon: u8) -> f32 {
    match weapon {
        1 => 5.0,
        2 => 2.2,
        3 | 4 => 7.0,
        _ => RELOAD_TIME,
    }
}
const BULLET_SPEED: f32 = 170.0;
/// Hurdle jumps: airtime, peak height, and how high you must be to clear a hurdle.
pub const JUMP_TIME: f32 = 0.75;
const LEP_TIME: f32 = 6.0;

/// Drift charge tier from how long you've held it: 0 none, 1 dirt, 2 rock, 3 lava.
pub fn drift_tier(t: f32) -> u8 {
    if t >= 1.7 {
        3
    } else if t >= 1.0 {
        2
    } else if t >= 0.4 {
        1
    } else {
        0
    }
}

pub fn drift_color(tier: u8) -> Color {
    match tier {
        1 => Color::srgb(0.75, 0.55, 0.32),
        2 => Color::srgb(0.72, 0.74, 0.78),
        _ => Color::srgb(1.0, 0.38, 0.08),
    }
}
/// Spur charges you can bank.
pub const SPUR_MAX: u8 = 3;
/// Launch: hold the gas during the countdown and the bar climbs (the horse rears up with it), let go and it
/// drops. In this window when the race starts, you slam down and go.
pub const LAUNCH: (f32, f32) = (0.68, 0.84);
/// Spurs: up to this much over your gallop, very quickly.
const SPUR_BONUS: f32 = 0.2;
/// Chariot races: the carrot comes with rockets.
const ROCKET_BONUS: f32 = 0.2;
/// How much faster chariot races are than plain ones (deathmatch chariots go at horse speed).
const CHARIOT_PACE: f32 = 1.87;
/// Carrot-on-a-stick boost: energy burned per second, energy needed to start (see HorseStats::carrot_power).
/// Cornering grip: flat out, the tighter bends are too tight. Brake for them, or drift.
const CORNER_GRIP: f32 = 15.6;

/// How fast a horse can turn (radians a second). `pace` is how much faster than usual this kind of race is.
fn turn_rate(handling: f32, speed: f32, drifting: bool, pace: f32) -> f32 {
    let v = speed.abs();
    let free = handling * (1.0 - 0.35 * (v / (70.0 * PACE)).clamp(0.0, 1.0));
    if drifting { free } else { free.min(CORNER_GRIP * handling * pace / v.max(1.0)) }
}

/// How hard a transformed horse throws whoever it hits.
const PLOW_TOSS: f32 = 34.0;
/// The boosters before the big jump keep adding up: this much of your gallop by the lip.
const SURGE: f32 = 1.2;
const CARROT_DRAIN: f32 = 38.0;
const CARROT_MIN: f32 = 15.0;
/// Once a leprechaun rider climbs into the top 3, the jig ends within this many seconds.
const LEP_TOP3_GRACE: f32 = 2.0;
const BRAKE_DECEL: f32 = 48.0;
const JUMP_PEAK: f32 = 1.9;
const HURDLE_CLEAR: f32 = 0.5;
/// Pegasus cruising height: 10 feet.
pub const PEGASUS_ALT: f32 = 3.0;
/// Seconds after a hit during which other rivals can't hit you.
pub const MERCY: f32 = 20.0;
/// Pegasus Wings item: flight time.
pub const WINGS_TIME: f32 = 6.0;
/// Golden Carrot: seconds of being solid gold (fast, and nothing can hurt you).
pub const GOLD_TIME: f32 = 5.0;
/// Trampoline launch: airtime and peak height (the sky road deck sits ~11 m up).
pub const LAUNCH_TIME: f32 = 2.2;
pub const LAUNCH_PEAK: f32 = 15.0;
/// Firecracker: how long the horses within earshot panic.
pub const PANIC_TIME: f32 = 3.0;
const HURDLE_DAMAGE: f32 = 18.0;

/// A cow grazing on the racing line. Jump it or go around; hit it and it's knocked over (stays down) and you hurt.
#[derive(Component)]
pub struct RoadCow {
    pub index: usize,
    pos: Vec2,
    pub down: bool,
}
const COW_R: f32 = 2.4;
const COW_CLEAR: f32 = 0.9;
/// Share of its top speed a horse needs to jump hurdles and cows by itself. Any slower and it crashes into them.
const LEAP_SPEED: f32 = 0.6;
const COW_DAMAGE: f32 = 38.0;

/// One section of a hurdle row. Rows span the whole track; knocked sections stay down for the race.
#[derive(Component)]
pub struct Hurdle {
    pub index: usize,
    /// Distance along the track (same units as Track::cum).
    s: f32,
    pos: Vec2,
    tan: Vec2,
    /// Lateral extent of this section from the row centre.
    lo: f32,
    hi: f32,
    pub down: bool,
    yaw: f32,
    fall: f32,
}

#[derive(Component)]
pub struct Bullet {
    pub id: u32,
    owner: Entity,
    pos: Vec3,
    vel: Vec3,
    life: f32,
    dmg: f32,
}

/// A lobbed weapon riding the poop-bomb physics: 3 = dynamite, 4 = stun grenade.
#[derive(Component)]
pub struct Thrown(pub u8);

pub const SABRE_DAMAGE: f32 = 60.0;

#[derive(Default)]
pub struct Brain {
    lane: f32,
    lane_target: f32,
    timer: f32,
    nitro_hold: bool,
    item_timer: f32,
    seed: f32,
    stuck: f32,
    /// Per-horse jump timing error (m), re-rolled after each jump.
    /// Shortcut decision: (lap, branch) last decided, and the branch being aimed for.
    shortcut_lap: (i32, i32),
    take: Option<usize>,
    /// Deathmatch: who this rider is after (index into the field), for how long, and a pickup to grab first.
    prey: usize,
    prey_t: f32,
    loot: Option<Vec2>,
}

#[derive(Component)]
pub struct Horse {
    pub name: String,
    /// The horse this screen follows (camera, HUD, audio).
    pub is_player: bool,
    /// Driven by a person (locally or over the network) rather than the AI.
    pub human: bool,
    /// Human player slot (0 = host / single player, 1.. = network clients, 255 = AI).
    pub slot: u8,
    /// Position in the race roster; network snapshots are ordered by this.
    pub roster_idx: usize,
    /// Bonus bookkeeping: [farts on rivals, traps sprung, shots/poop hits].
    pub dealt: [u32; 3],
    pub falls: u32,
    pub breed: Breed,
    pub stats: HorseStats,
    pub ctl: Control,
    brain: Brain,
    pub pos: Vec2,
    pub heading: f32,
    pub speed: f32,
    pub idx: usize,
    pub lap: i32,
    pub progress: f32,
    pub finished: Option<f32>,
    pub place: usize,
    pub health: f32,
    pub energy: f32,
    pub gas: f32,
    pub spur_t: f32,
    /// Time until the next spur charge comes back.
    pub spur_cd: f32,
    /// Spur charges in the bank (up to SPUR_MAX), so you can kick back to back.
    pub spur_n: u8,
    /// Airborne timer (counts down from JUMP_TIME).
    pub jump_t: f32,
    /// Dancing leprechaun active.
    pub lep_t: f32,
    /// On a shortcut (branch index) and where along it.
    pub on: Option<usize>,
    pub bidx: usize,
    bridge_done: bool,
    /// Last (lap, branch) we warned this rider about.
    warned: (i32, i32),
    /// Lap-relative progress last frame, for hurdle crossing.
    prev_prog: f32,
    /// Can't take another wall-crash hit until this runs out.
    wall_cd: f32,
    pub fart_t: f32,
    pub pad_t: f32,
    /// On the boosters before the big jump: how far along them (0 to 1).
    pub surge: f32,
    pub rocket_t: f32,
    pub nitrous_on: bool,
    /// How far up the launch bar you are before the start (and, after it, how long you're still up there).
    pub rev: f32,
    /// Where an AI rider tries to get it to.
    rev_aim: f32,
    launched: bool,
    pub blind_t: f32,
    pub trap_t: f32,
    pub fall_t: f32,
    pub(crate) invuln_t: f32,
    /// Who last hurt this horse (and for how much longer that counts), for scoring.
    hit_by: Option<Entity>,
    hit_by_t: f32,
    prev_health: f32,
    prev_down: bool,
    /// Mule Curse: turned into a slow mule until this runs out.
    pub mule_t: f32,
    /// Race points: damage dealt to rivals, knockdowns, and the finishing bonus.
    pub score: u32,
    score_frac: f32,
    fresh_hit: bool,
    hit_cd: f32,
    pub item: Option<Item>,
    /// Saddle Bags: the item behind this one.
    pub item2: Option<Item>,
    /// Deathmatch: when this rider was knocked out of the match for good.
    pub eliminated: Option<f32>,
    /// Eliminator: picked as last place; Bigfoot is on the way.
    pub doomed: bool,
    /// Sideways slide from being bumped (m/s), bleeding off quickly.
    pub shove: Vec2,
    /// Who bumped us last, and for how much longer it counts: if we crash into something while
    /// this is running, the crash scores for them (a bump on its own scores nothing).
    pub bumped_by: Option<Entity>,
    pub bumped_t: f32,
    /// Just got hit by a rival: other rivals' attacks miss until this runs out (not in deathmatch).
    pub mercy_t: f32,
    /// Boosted the carrot bar empty: no more boost until Shift is let go.
    pub carrot_spent: bool,
    pub buffalo_t: f32,
    pub buffalo_cd: f32,
    pub kick_cd: f32,
    kick_now: bool,
    pub(crate) kick_anim: f32,
    rubber: f32,
    puff_t: f32,
    pub gun_cd: f32,
    fire_now: bool,
    shoot_anim: f32,
    pub drifting: bool,
    drift_dir: f32,
    pub drift_t: f32,
    /// Direction of travel; lags `heading` while drifting so the horse slides sideways.
    pub move_h: f32,
    /// Swarmed by flies: steering goes haywire.
    pub flies_t: f32,
    poop_now: bool,
    /// Spinning out (tornado, trample, pigeon): no steering.
    pub spin_t: f32,
    /// How fast a knock from a rival is turning the horse (rad/s, + = clockwise); grip stops it.
    pub yaw: f32,
    /// Last time you were on the course: track point, shortcut and its point, lap (R puts you back there).
    good: Option<(usize, Option<usize>, usize, i32)>,
    /// Speed a hit is still taking off you, bit by bit, and the speed you had before it (see soften_hits).
    jolt: f32,
    was_speed: f32,
    /// Moonshine: big speed, wobbly steering.
    pub drunk_t: f32,
    /// Slipstream charge (negative = cooldown).
    pub draft_t: f32,
    /// Critic timing: (branch, race time at its mouth, went down the shortcut) for the stretch a shortcut skips.
    pub seg: Option<(usize, f32, bool)>,
    /// 0 on the dirt, rising to 1 a few metres out onto the grass (slows you down).
    pub offroad: f32,
    /// Cooldown for the "wrong field" callout at the run-off limit.
    pub out_warn_t: f32,
    /// Seconds spent mostly on the grass this race (critic stat).
    pub grass_t: f32,
    /// Launch arc (trampoline, big-air ramp): time left, total time, peak height, and the height it
    /// started from (the ramp lip), which it glides down from.
    pub launch_t: f32,
    pub launch_dur: f32,
    pub launch_peak: f32,
    pub launch_base: f32,
    /// Height of the sky road deck above the ground under you (0 when not on it).
    pub deck: f32,
    /// Firecracker panic: the horse ignores the rider and swerves about.
    pub panic_t: f32,
    /// Nerves: tumbleweeds and snakes wind the horse up; at 1 it goes haywire (panic).
    pub fear: f32,
    /// Pegasus Wings item: seconds of flight left.
    pub wings_t: f32,
    pub gold_t: f32,
    /// Dancing on the saddle.
    pub dance_t: f32,
    /// Which air trick (0 is the ordinary dance).
    pub trick: u8,
    /// Dances finished without being interrupted: each is worth a bit more cash.
    pub style: u8,
    /// Where the gun points, relative to the horse's heading (the mouse swings it).
    pub aim: f32,
    /// Camera pitch: the horse nods along.
    pub nod: f32,
    /// Lock-on: the rival in the sights and how far the circle has closed (1 = locked, fire guided).
    pub lock: Option<Entity>,
    pub lock_k: f32,
    /// Seconds left of the current panic swerve, and which way.
    pub panic_swerve: (f32, f32),
}

#[derive(Component)]
pub struct Fly {
    target: Entity,
    phase: f32,
    r: f32,
}

#[derive(Component)]
pub struct Poop {
    pub id: u32,
    owner: Entity,
    pos: Vec3,
    vel: Vec3,
    life: f32,
    /// Heat-seeking: the rival it locked onto at launch (host only).
    target: Option<Entity>,
}

/// Poop bombs lock onto the nearest rival within this many metres.
const POOP_LOCK: f32 = 70.0;

impl Horse {
    /// Height above the ground mid-jump.
    pub fn air(&self) -> f32 {
        let fly = if self.flying() {
            // climb to cruising height over half a second, glide down over the last second
            PEGASUS_ALT * ((WINGS_TIME - self.wings_t) * 2.0).min(self.wings_t).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut up = fly.max(self.deck);
        if self.launch_t > 0.0 {
            up = up.max(self.launch_arc());
        }
        if self.jump_t <= 0.0 {
            return up;
        }
        let x = 1.0 - self.jump_t / JUMP_TIME;
        up.max(self.deck + 4.0 * JUMP_PEAK * x * (1.0 - x))
    }
    /// Height on the current launch arc.
    pub fn launch_arc(&self) -> f32 {
        let x = (1.0 - self.launch_t / self.launch_dur.max(0.1)).clamp(0.0, 1.0);
        self.launch_base * (1.0 - x) + 4.0 * self.launch_peak * x * (1.0 - x)
    }
    /// Going fast enough to jump things (and not tangled up in something).
    pub fn can_leap(&self) -> bool {
        self.speed > LEAP_SPEED * self.stats.top_speed * PACE && self.trap_t <= 0.0
    }
    /// Carrot or spurs: too quick for a ram or a pigeon.
    pub fn boosted(&self) -> bool {
        self.nitrous_on || self.spur_t > 0.0
    }
    /// Transformed (buffalo / rhino / T-rex: all the same, just looks): plows whoever it touches.
    pub fn plowing(&self) -> bool {
        self.buffalo_t > 0.0
    }
    /// Pegasus Wings item: airborne, over everything, touches nobody.
    pub fn flying(&self) -> bool {
        self.wings_t > 0.0
    }
}

#[derive(Resource, Default)]
pub struct RaceState {
    pub countdown: f32,
    pub time: f32,
    pub started: bool,
    pub finish_timer: Option<f32>,
    pub farts_on_rivals: u32,
    pub traps_sprung: u32,
    pub shots_hit: u32,
    pub falls: u32,
    last_count: i32,
    pub map_name: String,
    pub player: Option<Entity>,
    pub order: Vec<Entity>,
    next_id: u32,
    /// When the first human crossed the line (MP: everyone else gets a grace period).
    first_human_finish: Option<f32>,
    /// Deathmatch: no laps, eliminations, last one standing wins.
    pub deathmatch: bool,
    /// Deathmatch / eliminator: riders still in it.
    pub alive: usize,
    /// Cloud Nine: everyone flies, and fast.
    pub cloud: bool,
    /// Everyone's in a chariot (see GameMode::chariots).
    pub chariot: bool,
    /// Eliminator: last place is knocked out every ELIM_EVERY seconds.
    pub eliminator: bool,
    pub elim_t: f32,
}

/// Eliminator: seconds between eliminations.
pub const ELIM_EVERY: f32 = 12.0;

impl RaceState {
    /// How much faster than a plain race this one is.
    pub fn pace(&self) -> f32 {
        if self.chariot && !self.deathmatch { CHARIOT_PACE } else if self.cloud { 1.45 } else { 1.0 }
    }
    pub fn alloc_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }
}

#[derive(Resource, Default)]
pub struct Callout {
    pub text: String,
    pub t: f32,
    pub color: Color,
    /// Which human slot this screen belongs to.
    pub local_slot: u8,
    /// Callouts meant for other (networked) players: (slot, text, color, secs). Drained by the net layer.
    pub remote: Vec<(u8, String, Color, f32)>,
    /// Good news that came in while a warning was up.
    pub later: Option<(String, Color, f32)>,
}

impl Callout {
    pub fn say(&mut self, s: impl Into<String>, c: Color, t: f32) {
        // a warning stays up until it's over: chatter is dropped, anything important waits its turn
        if self.color == RED && self.t > 0.3 && c != RED {
            if t >= 2.0 {
                self.later = Some((s.into(), c, t));
            }
            return;
        }
        self.text = s.into();
        self.color = c;
        self.t = t;
    }

    /// Show a message to one specific human (255 = AI: dropped).
    pub fn say_to(&mut self, slot: u8, s: impl Into<String>, c: Color, t: f32) {
        if slot == self.local_slot {
            self.say(s, c, t);
        } else if slot != 255 {
            self.remote.push((slot, s.into(), c, t));
        }
    }
}

#[derive(Resource, Default)]
pub struct Feed {
    pub lines: Vec<(String, f32)>,
    /// New lines this frame, for broadcasting to clients.
    pub out: Vec<String>,
}

impl Feed {
    pub fn push(&mut self, s: impl Into<String>) {
        let s = s.into();
        self.out.push(s.clone());
        self.lines.push((s, 6.0));
        if self.lines.len() > 6 {
            self.lines.remove(0);
        }
    }
}

/// Camera shake: .0 local amount, .1 local slot, .2 pending shake for networked players by slot.
#[derive(Resource, Default)]
pub struct CamShake(pub f32, pub u8, pub [f32; 8]);

impl CamShake {
    pub fn add(&mut self, slot: u8, a: f32) {
        if slot == self.1 {
            self.0 += a;
        } else if (slot as usize) < 8 {
            self.2[slot as usize] += a;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum PickupKind {
    Beans,
    Corn,
    Burrito,
    Cabbage,
    Carrot,
    ItemBox,
    BoostPad,
    /// Deathmatch: a crate with a different gun in it.
    WeaponCrate,
}

#[derive(Component)]
pub struct Pickup {
    pub index: usize,
    kind: PickupKind,
    pos: Vec2,
    active: bool,
    respawn: f32,
    base_y: f32,
    yaw: f32,
}

#[derive(Component)]
pub struct Trap {
    pub id: u32,
    owner: Entity,
    pos: Vec2,
    arm: f32,
}

#[derive(Component)]
pub struct Cloud {
    owner: Entity,
    pos: Vec2,
    y: f32,
    r: f32,
    max_r: f32,
    life: f32,
    blind: f32,
    hit: Vec<Entity>,
}

/// One billowing lobe of a fart cloud (child of the Cloud).
#[derive(Component)]
pub struct CloudPuff {
    dir: Vec3,
    phase: f32,
    size: f32,
}

#[derive(Component)]
pub struct Dust {
    vel: Vec3,
    life: f32,
    max_life: f32,
    size: f32,
    gravity: f32,
}

#[derive(Component)]
pub struct Streak {
    life: f32,
}

#[derive(Resource)]
pub struct FxAssets {
    pub(crate) dust: Handle<StandardMaterial>,
    pub(crate) debris: Handle<StandardMaterial>,
    pub(crate) cloud: Handle<StandardMaterial>,
    pub(crate) streak: Handle<StandardMaterial>,
    pub(crate) metal: Handle<StandardMaterial>,
    pub(crate) teeth: Handle<StandardMaterial>,
    pub(crate) fire: Handle<StandardMaterial>,
    pub(crate) smoke: Handle<StandardMaterial>,
    pub(crate) spark2: Handle<StandardMaterial>,
    /// White-hot flash.
    pub(crate) hot: Handle<StandardMaterial>,
    pub(crate) poop: Handle<StandardMaterial>,
    pub(crate) fly: Handle<StandardMaterial>,
    pub(crate) clods: Vec<Handle<StandardMaterial>>,
    pub(crate) puff: Handle<StandardMaterial>,
    pub(crate) cloud2: Handle<StandardMaterial>,
    pub(crate) stink: Handle<StandardMaterial>,
    pub(crate) rainbow: Vec<Handle<StandardMaterial>>,
    pub(crate) gold: Handle<StandardMaterial>,
    pub blood: Vec<Handle<StandardMaterial>>,
    pub(crate) dynamite: Handle<StandardMaterial>,
    pub(crate) steel: Handle<StandardMaterial>,
    pub(crate) stone: Handle<StandardMaterial>,
    pub(crate) lava: Handle<StandardMaterial>,
}

fn init_fx(mut commands: Commands, mut mats: ResMut<Assets<StandardMaterial>>) {
    let unlit = |c: Color| StandardMaterial { base_color: c, unlit: true, alpha_mode: AlphaMode::Blend, ..default() };
    commands.insert_resource(FxAssets {
        dust: mats.add(unlit(Color::srgba(0.75, 0.62, 0.45, 0.7))),
        dynamite: mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.08, 0.05), perceptual_roughness: 0.5, ..default() }),
        stone: mats.add(StandardMaterial { base_color: Color::srgb(0.5, 0.5, 0.52), perceptual_roughness: 0.9, ..default() }),
        lava: mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.35, 0.05), emissive: LinearRgba::rgb(18.0, 4.0, 0.3), ..default() }),
        steel: mats.add(StandardMaterial { base_color: Color::srgb(0.35, 0.38, 0.36), metallic: 0.8, perceptual_roughness: 0.4, ..default() }),
        clods: [Color::srgb(0.42, 0.27, 0.14), Color::srgb(0.55, 0.38, 0.2), Color::srgb(0.33, 0.22, 0.12)]
            .into_iter()
            .map(|c| mats.add(StandardMaterial { base_color: c, perceptual_roughness: 0.95, ..default() }))
            .collect(),
        // lit, soft, semi-transparent dust so it picks up sun + shadow instead of glowing
        puff: mats.add(StandardMaterial {
            base_color: Color::srgba(0.78, 0.66, 0.5, 0.2),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 1.0,
            ..default()
        }),
        debris: mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.95, 0.9), ..default() }),
        smoke: mats.add(unlit(Color::srgba(0.85, 0.85, 0.85, 0.6))),
        poop: mats.add(StandardMaterial { base_color: Color::srgb(0.36, 0.22, 0.1), perceptual_roughness: 0.3, ..default() }),
        fly: mats.add(StandardMaterial { base_color: Color::srgb(0.02, 0.02, 0.02), unlit: true, ..default() }),
        hot: mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.95, 0.8), emissive: LinearRgba::rgb(30.0, 24.0, 12.0), unlit: true, ..default() }),
        spark2: mats.add(StandardMaterial {
            base_color: Color::srgb(0.3, 0.6, 1.0),
            emissive: LinearRgba::rgb(1.0, 4.0, 12.0),
            unlit: true,
            ..default()
        }),
        cloud: mats.add(StandardMaterial { base_color: Color::srgba(0.5, 0.72, 0.18, 0.32), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, emissive: LinearRgba::rgb(0.05, 0.1, 0.0), ..default() }),
        cloud2: mats.add(StandardMaterial { base_color: Color::srgba(0.66, 0.68, 0.22, 0.26), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() }),
        stink: mats.add(unlit(Color::srgba(0.75, 0.9, 0.2, 0.75))),
        rainbow: [[1.0, 0.1, 0.1], [1.0, 0.55, 0.0], [1.0, 0.95, 0.1], [0.15, 0.9, 0.2], [0.15, 0.45, 1.0], [0.6, 0.2, 0.95]]
            .into_iter()
            .map(|c| mats.add(StandardMaterial { base_color: Color::srgba(c[0], c[1], c[2], 0.85), emissive: LinearRgba::rgb(c[0] * 3.0, c[1] * 3.0, c[2] * 3.0), unlit: true, alpha_mode: AlphaMode::Blend, ..default() }))
            .collect(),
        gold: mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.85, 0.2), emissive: LinearRgba::rgb(6.0, 4.5, 0.6), unlit: true, ..default() }),
        blood: [[0.55, 0.0, 0.02], [0.75, 0.02, 0.04], [0.4, 0.0, 0.0]]
            .into_iter()
            .map(|c| mats.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), perceptual_roughness: 0.2, reflectance: 0.6, ..default() }))
            .collect(),
        streak: mats.add(unlit(Color::srgba(1.0, 1.0, 1.0, 0.55))),
        metal: mats.add(StandardMaterial { base_color: Color::srgb(0.25, 0.25, 0.27), metallic: 0.8, ..default() }),
        teeth: mats.add(StandardMaterial { base_color: Color::srgb(0.8, 0.8, 0.85), metallic: 0.9, ..default() }),
        fire: mats.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.6, 0.1),
            emissive: LinearRgba::rgb(10.0, 3.0, 0.3),
            unlit: true,
            ..default()
        }),
    });
}

/// Dust, smoke and flame get the smoke shader instead of these flat materials.
fn soft_fx(fx: Res<FxAssets>, mut soft: ResMut<crate::gfx::Soft>, mut mats: ResMut<Assets<crate::gfx::SmokeMaterial>>) {
    let mut add = |h: &Handle<StandardMaterial>, r: f32, g: f32, b: f32, a: f32, glow: f32| soft.add(&mut mats, h, Color::srgba(r, g, b, a), glow);
    add(&fx.puff, 0.74, 0.63, 0.5, 0.5, 0.0);
    add(&fx.dust, 0.75, 0.62, 0.45, 0.7, 0.0);
    add(&fx.smoke, 0.8, 0.8, 0.82, 0.75, 0.0);
    add(&fx.cloud, 0.5, 0.74, 0.16, 0.8, 0.0);
    add(&fx.cloud2, 0.68, 0.7, 0.2, 0.7, 0.0);
    add(&fx.stink, 0.7, 0.9, 0.2, 0.8, 0.0);
    add(&fx.fire, 1.0, 0.5, 0.1, 1.0, 2.2);
    add(&fx.hot, 1.0, 0.93, 0.7, 1.0, 5.0);
}

pub(crate) fn pick<'a>(xs: &[&'a str]) -> &'a str {
    xs.choose(&mut rand::thread_rng()).copied().unwrap_or("")
}

pub(crate) fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

fn fwd(h: f32) -> Vec2 {
    Vec2::new(h.sin(), h.cos())
}

const GOLD: Color = Color::srgb(1.0, 0.85, 0.2);
const GREEN: Color = Color::srgb(0.5, 1.0, 0.3);
const RED: Color = Color::srgb(1.0, 0.3, 0.25);
const WHITE: Color = Color::srgb(1.0, 1.0, 1.0);

// ============================================================ setup

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RosterEntry {
    pub name: String,
    pub breed: Breed,
    pub stats: HorseStats,
    pub look: RiderLook,
    pub human: bool,
    pub slot: u8,
}

/// Roster for the next race. The net layer fills it (host builds, clients receive); offline builds its own.
#[derive(Resource, Default)]
pub struct NextRoster(pub Option<Vec<RosterEntry>>);

/// Humans fill the back of the grid (they have to earn it), AI rivals fill the rest.
pub fn build_roster(humans: &[(String, Breed, HorseStats, u8, RiderLook)], race_index: usize) -> Vec<RosterEntry> {
    let mut rng = rand::thread_rng();
    let mut names: Vec<&str> = RIVAL_NAMES.to_vec();
    names.shuffle(&mut rng);
    let ri = race_index as f32;
    // humans start mid-grid: the middle row of 5, then the rows around it
    let mut grid_for_humans: Vec<usize> = (0..NUM_RACERS).collect();
    grid_for_humans.sort_by_key(|g| (*g as i32 - 9).abs());
    let mut out: Vec<Option<RosterEntry>> = vec![None; NUM_RACERS];
    for (k, (name, breed, stats, slot, look)) in humans.iter().take(NUM_RACERS).enumerate() {
        out[grid_for_humans[k]] = Some(RosterEntry {
            name: name.clone(),
            breed: *breed,
            stats: *stats,
            look: look.sanitized(),
            human: true,
            slot: *slot,
        });
    }
    let mut ai_k = 0;
    // Every field has a spread of riders, from hopeless to sharp, so skill decides more than luck.
    // A full field runs 0.05 (hopeless) to 0.95 (Political Pete). Each human who joins takes the place
    // of the least skilled rival, so the sharp ones are always there.
    let n_ai = NUM_RACERS - humans.len().min(NUM_RACERS);
    let full = NUM_RACERS - 1;
    let mut skills: Vec<f32> = (0..full).map(|k| 0.95 - 0.9 * k as f32 / (full - 1).max(1) as f32).take(n_ai.max(1)).collect();
    skills.shuffle(&mut rng);
    for o in out.iter_mut() {
        if o.is_some() {
            continue;
        }
        let breed = *BREEDS.choose(&mut rng).unwrap();
        let mut st = HorseStats::base(breed);
        // Rivals start on exactly your horse and improve
        // at about the rate race winnings buy upgrades. What separates them is how well they ride.
        st.top_speed *= crate::data::gallop(ri);
        st.carrot_power += 0.012 * ri;
        st.accel *= 1.0 + 0.045 * ri;
        st.handling *= 1.0 + 0.022 * ri;
        st.max_health += 6.0 * ri;
        st.max_energy += 6.0 * ri;
        st.buffalo_recharge = 45.0;
        st.form = rng.gen_range(FORM_BUFFALO..=FORM_TRAIN);
        // some rivals bring a lance later in the season
        st.joust = if race_index >= 2 && rng.gen_bool(0.3) { rng.gen_range(1..=(race_index as u8).min(5)) } else { 0 };
        // and parts bolted on
        for p in &mut st.rig {
            if rng.gen_bool((0.12 * ri as f64).min(0.5)) {
                *p = rng.gen_range(1..=(race_index as u8).clamp(1, 3));
            }
        }
        st.ai_skill = skills[ai_k % skills.len()];
        // the two sharpest riders in every field have names
        st.kick_recharge = if rng.gen_bool(0.5) { 24.0 } else { 0.0 };
        // From race 2 they start showing up armed and armoured.
        if race_index >= 1 && rng.gen_bool((0.25 + 0.15 * ri as f64).min(0.85)) {
            st.weapon = *[1u8, 2, 3, 4].choose(&mut rng).unwrap();
        }
        if race_index >= 2 && rng.gen_bool(0.4) {
            st.armor = [0.4, 0.8];
        }
        if race_index >= 2 && rng.gen_bool(0.5) {
            st.spur_max = 4;
        }
        let top = skills.iter().cloned().fold(f32::MIN, f32::max);
        let second = skills.iter().cloned().filter(|&x| x < top).fold(f32::MIN, f32::max);
        *o = Some(RosterEntry {
            name: if st.ai_skill >= top { "Political Pete".to_string() } else if st.ai_skill >= second { "Abraham Lincoln".to_string() } else { names[ai_k % names.len()].to_string() },
            breed,
            stats: st,
            look: RiderLook::random(&mut rng),
            human: false,
            slot: 255,
        });
        ai_k += 1;
    }
    let mut out: Vec<RosterEntry> = out.into_iter().map(|o| o.unwrap()).collect();
    // somewhere in every field: a hobbit on a pony
    let named = ["Political Pete", "Abraham Lincoln"];
    let mut extras = out.iter_mut().filter(|r| !r.human && !named.contains(&r.name.as_str()));
    if let Some(r) = extras.nth(5) {
        r.name = "Hobbit on a Pony".into();
        r.look.body = crate::data::BODY_HOBBIT;
        r.stats.scale *= 0.8;
    }
    out
}

fn setup_race(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    run: Res<Run>,
    ma: Res<ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut fog: Query<&mut DistanceFog>,
    mut sun: Query<&mut DirectionalLight>,
    mut images: ResMut<Assets<Image>>,
    sky: Res<SkyMat>,
    (net, mut next_roster, mut shake): (Res<Net>, ResMut<NextRoster>, ResMut<CamShake>),
) {
    let mode = run.mode(net.active());
    let dm = mode == GameMode::Deathmatch;
    let chariot = mode.chariots();
    let mut map = if dm { arena_map() } else { map_for(if run.solo.is_some() { run.seed as usize } else { run.track }) };
    map.chariot = chariot;
    crate::items::set_deathmatch(dm);
    let track = Track::generate(&map);
    spawn_track(&mut commands, &mut meshes, &mut mats, &mut images, &ma, &track, &map);
    crate::props::spawn_props(&mut commands, &mut meshes, &mut mats, &track, map.cloud);
    crate::rail::spawn(&mut commands, &mut meshes, &mut mats, &track);
    if let Some(mut m) = mats.get_mut(&sky.0) {
        m.base_color = map.sky;
    }
    spawn_pickups(&mut commands, &ma, &mut mats, &track, dm);
    if !dm && !map.cloud && !chariot {
        spawn_hurdles(&mut commands, &ma, &mut mats, &track);
        spawn_cows(&mut commands, &track);
    }

    clear.0 = map.sky;
    ambient.brightness = 400.0 * map.light;
    ambient.color = Color::srgb(0.8, 0.88, 1.0);
    for mut f in &mut fog {
        f.color = map.sky.mix(&Color::srgb(0.75, 0.8, 0.9), 0.5);
        f.falloff = crate::haze();
    }
    for mut s in &mut sun {
        s.illuminance = 11000.0 * map.light;
    }

    let local_slot = net.local_slot();
    let roster = next_roster
        .0
        .take()
        .unwrap_or_else(|| build_roster(&[("YOU".to_string(), run.breed, run.player_stats(), 0, run.look)], run.race_index));
    callout.local_slot = local_slot;
    callout.remote.clear();
    *shake = CamShake(0.0, local_slot, [0.0; 8]);
    let mut rng = rand::thread_rng();
    let mut player_e = None;
    for (slot, r) in roster.iter().enumerate() {
        // rows of four, staggered
        let row = slot / 4;
        let col = slot % 4;
        let s = 48.0 - row as f32 * if chariot { 10.5 } else { 7.5 } - col as f32 * 1.2;
        let lat = [-9.6, -3.2, 3.2, 9.6][col];
        let (p, t) = track.point_at(s);
        // deathmatch: spread round the arena, facing the middle
        let (pos, t) = if dm {
            let out = Vec2::from_angle(slot as f32 / NUM_RACERS as f32 * std::f32::consts::TAU);
            (out * (ARENA_R - 22.0), -out)
        } else {
            (p + normal(t) * lat, t)
        };
        let is_player = r.human && r.slot == local_slot;
        let (breed, mut stats, name, shirt) = (r.breed, r.stats, r.name.clone(), r.look);
        if chariot {
            stats.form = FORM_NONE;
            // (deathmatch chariots go at horse speed)
            if !dm {
                stats.accel *= 2.6;
                stats.handling *= 1.75;
            }
        }
        let heading = heading_of(t);
        let idx = track.nearest_global(pos);
        let root = commands
            .spawn((
                Transform::from_translation(gv3(pos, 0.0))
                    .with_rotation(Quat::from_rotation_y(heading))
                    .with_scale(Vec3::splat(stats.scale)),
                Visibility::default(),
                HorseAnim::default(),
                Horse {
                    name,
                    is_player,
                    human: r.human,
                    slot: if r.human { r.slot } else { 255 },
                    roster_idx: slot,
                    dealt: [0; 3],
                    falls: 0,
                    breed,
                    stats,
                    ctl: Control::default(),
                    brain: Brain {
                        lane: lat,
                        lane_target: lat,
                        timer: rng.gen_range(1.0..3.0),
                        seed: rng.gen_range(0.0..100.0),
                        item_timer: 1.0,
                        ..default()
                    },
                    pos,
                    heading,
                    speed: 0.0,
                    idx,
                    lap: 0,
                    progress: s,
                    finished: None,
                    place: slot + 1,
                    health: stats.max_health,
                    energy: stats.max_energy,
                    gas: 0.0,
                    spur_t: 0.0,
                    spur_cd: 0.0,
                    spur_n: stats.spur_max,
                    hit_by: None,
                    hit_by_t: 0.0,
                    prev_health: stats.max_health,
                    prev_down: false,
                    score: 0,
                    mule_t: 0.0,
                    score_frac: 0.0,
                    fresh_hit: false,
                    jump_t: 0.0,
                    lep_t: 0.0,
                    on: None,
                    bidx: 0,
                    bridge_done: false,
                    warned: (-9, -9),
                    prev_prog: -1.0,
                    wall_cd: 0.0,
                    fart_t: 0.0,
                    pad_t: 0.0,
                    surge: 0.0,
                    rocket_t: 0.0,
                    nitrous_on: false,
                    rev: 0.0,
                    // (some don't bother)
                    rev_aim: if rand::random::<f32>() < 0.75 - 0.45 * stats.ai_skill { 0.4 } else { 0.76 + (rand::random::<f32>() - 0.5) * (0.6 - 0.4 * stats.ai_skill) },
                    launched: false,
                    blind_t: 0.0,
                    trap_t: 0.0,
                    fall_t: 0.0,
                    invuln_t: 0.0,
                    hit_cd: 0.0,
                    item: None,
                    item2: None,
                    eliminated: None,
                    doomed: false,
                    shove: Vec2::ZERO,
                    bumped_by: None,
                    bumped_t: 0.0,
                    mercy_t: 0.0,
                    carrot_spent: false,
                    buffalo_t: 0.0,
                    buffalo_cd: if r.human { 8.0 } else { rng.gen_range(12.0..30.0) },
                    kick_cd: 5.0,
                    kick_now: false,
                    kick_anim: 0.0,
                    rubber: 1.0,
                    puff_t: 0.0,
                    gun_cd: if r.human { 2.0 } else { rng.gen_range(4.0..10.0) },
                    fire_now: false,
                    shoot_anim: 0.0,
                    drifting: false,
                    drift_dir: 0.0,
                    drift_t: 0.0,
                    move_h: heading,
                    flies_t: 0.0,
                    poop_now: false,
                    spin_t: 0.0,
                    yaw: 0.0,
                    good: None,
                    jolt: 0.0,
                    was_speed: 0.0,
                    drunk_t: 0.0,
                    draft_t: 0.0,
                    seg: None,
                    offroad: 0.0,
                    out_warn_t: 0.0,
                    grass_t: 0.0,
                    launch_t: 0.0,
                    launch_dur: LAUNCH_TIME,
                    launch_peak: LAUNCH_PEAK,
                    launch_base: 0.0,
                    deck: 0.0,
                    panic_t: 0.0,
                    fear: 0.0,
                    wings_t: 0.0,
                    gold_t: 0.0,
                    dance_t: 0.0,
                    trick: 0,
                    style: 0,
                    aim: 0.0,
                    nod: 0.0,
                    lock: None,
                    lock_k: 0.0,
                    panic_swerve: (0.0, 1.0),
                },
                DespawnOnExit(GameState::Race),
            ))
            .id();
        spawn_horse_model(&mut commands, root, &ma, &mut mats, breed, &shirt, spur_size(&stats));
        if chariot {
            spawn_chariot(&mut commands, root, &ma, &mut mats, breed, &shirt);
        }
        if is_player {
            player_e = Some(root);
        }
    }
    commands.insert_resource(track);
    *race = RaceState {
        countdown: 3.99,
        map_name: map.name.to_string(),
        player: player_e,
        last_count: 99,
        deathmatch: dm,
        cloud: map.cloud,
        chariot,
        eliminator: mode == GameMode::Eliminator,
        // (time to sort yourselves out before the first one goes)
        elim_t: ELIM_EVERY + 18.0,
        alive: NUM_RACERS,
        ..default()
    };
    if mode == GameMode::Eliminator {
        callout.say(format!("ELIMINATION ROUND! last place is OUT every {} seconds", ELIM_EVERY as i32), RED, 3.5);
    } else if chariot && !dm {
        callout.say("CHARIOT RACE! [V] whip  [SHIFT] carrot and rockets", GOLD, 3.5);
    } else if dm {
        callout.say("CHARIOT DEATHMATCH: last one standing wins. grab guns, hurt people.", WHITE, 2.6);
    } else {
        callout.say(format!("RACE {} / {}: {}", run.race_index + 1, RACES_PER_RUN, map.name), WHITE, 2.0);
    }
    feed.lines.clear();
}

fn spawn_pickups(commands: &mut Commands, ma: &ModelAssets, mats: &mut Assets<StandardMaterial>, track: &Track, deathmatch: bool) {
    let m = |mats: &mut Assets<StandardMaterial>, c: Color| mats.add(StandardMaterial { base_color: c, ..default() });
    let can = m(mats, Color::srgb(0.6, 0.22, 0.12));
    let label = m(mats, Color::srgb(0.95, 0.9, 0.7));
    let corn = m(mats, Color::srgb(1.0, 0.85, 0.15));
    let leaf = m(mats, Color::srgb(0.2, 0.7, 0.2));
    let burrito = m(mats, Color::srgb(0.88, 0.75, 0.5));
    let cabbage = m(mats, Color::srgb(0.6, 0.9, 0.45));
    let carrot = m(mats, Color::srgb(1.0, 0.5, 0.1));
    // item pickups: lucky gold horseshoes (opening up, so the luck doesn't fall out)
    let gold = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.78, 0.25),
        metallic: 1.0,
        perceptual_roughness: 0.22,
        reflectance: 0.9,
        emissive: LinearRgba::rgb(0.9, 0.55, 0.05),
        ..default()
    });
    let nail = m(mats, Color::srgb(0.35, 0.22, 0.05));
    let glint = mats.add(StandardMaterial { base_color: Color::WHITE, emissive: LinearRgba::rgb(6.0, 5.0, 2.0), unlit: true, ..default() });
    let pad = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.9, 0.1),
        emissive: LinearRgba::rgb(2.0, 1.6, 0.0),
        ..default()
    });
    let chev = m(mats, Color::srgb(0.9, 0.2, 0.1));
    let crate_m = m(mats, Color::srgb(0.62, 0.45, 0.25));
    let crate_dark = m(mats, Color::srgb(0.35, 0.24, 0.12));
    let gun_red = m(mats, Color::srgb(0.85, 0.12, 0.08));

    // Seeded from the track so every networked peer gets the same pickups in the same order.
    let mut rng = rand::rngs::StdRng::seed_from_u64((track.len * 1000.0) as u64);
    let mut s = 70.0;
    let mut k = 0;
    let mut index = 0;
    while s < track.len - 25.0 {
        let (p, t) = track.point_at(s);
        let n = normal(t);
        let mut items: Vec<(PickupKind, f32)> = vec![];
        let in_tunnel = track.tunnel.is_some_and(|(a, b)| s >= a && s <= b);
        // the arena: scattered across the whole ring, guns and nasty items mostly
        if deathmatch {
            let w = track.hw_s(s) - 3.0;
            match k % 3 {
                0 => items.extend((0..3).map(|_| (PickupKind::WeaponCrate, rng.gen_range(-w..w)))),
                1 => items.extend((0..4).map(|_| (PickupKind::ItemBox, rng.gen_range(-w..w)))),
                _ => items.extend([(PickupKind::Carrot, rng.gen_range(-w..w)), (PickupKind::BoostPad, rng.gen_range(-w..w))]),
            }
        } else {
        match k % 6 {
            // the tunnel: carrots and boosters all the way through, one each side. Weave between them and you never
            // stop boosting
            _ if in_tunnel => {
                let side = if k % 2 == 0 { 1.0 } else { -1.0 };
                items.extend([(PickupKind::Carrot, 4.5 * side), (PickupKind::BoostPad, -4.0 * side)]);
            }
            // (the run-up to the big jump is one long booster already)
            _ if track.ramp.is_some_and(|(r, l)| s > r - track.run && s < r + l) => {}
            // open country: boosters down one side, carrots down the other, horseshoes spread across the middle
            _ if track.hw_s(s) > 32.0 => {
                let w = track.hw_s(s) * if track.open.iter().position(|(a, b)| s > *a && s < *b).unwrap_or(0) % 2 == 0 { 0.62 } else { -0.62 };
                match k % 3 {
                    0 => items.extend([(PickupKind::BoostPad, w), (PickupKind::Carrot, -w)]),
                    1 => items.extend([-0.36, -0.12, 0.12, 0.36].map(|l| (PickupKind::ItemBox, l * w))),
                    _ => items.push((PickupKind::BoostPad, w * 0.85)),
                }
                for (_, l) in &mut items {
                    *l = track.dodge(s - 4.0, 8.0, *l, *l);
                }
            }
            // (one booster every so often, over at one side: you have to go and get it)
            0 => items.push((PickupKind::BoostPad, (track.hw_s(s) - 4.0) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 })),
            3 | 4 => {}
            2 => items.push((PickupKind::Carrot, rng.gen_range(-6.0..6.0))),
            // a full field: two rows of horseshoes a lap section (fewer items flying about)
            // racing first: one row of horseshoes per section, not a carpet of them
            1 => items.extend([-5.0, 0.0, 5.0].map(|l| (PickupKind::ItemBox, l))),
            _ => items.extend([(PickupKind::Carrot, -4.0), (PickupKind::Carrot, 4.0)]),
        }
        }
        for (kind, lat) in items {
            let pos = p + n * lat;
            let yaw = heading_of(t);
            let base_y = match kind {
                PickupKind::BoostPad => 0.16,
                PickupKind::ItemBox => 1.4,
                PickupKind::WeaponCrate => 0.7,
                _ => 1.0,
            };
            // pads lie flat on the slope
            let pitch = if kind == PickupKind::BoostPad { (ground(pos - t * 2.0) - ground(pos + t * 2.0)).atan2(4.0) } else { 0.0 };
            let mut e = commands.spawn((
                Transform::from_translation(gv3(pos, base_y)).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch)),
                Visibility::default(),
                Pickup { index, kind, pos, active: true, respawn: 0.0, base_y, yaw },
                DespawnOnExit(GameState::Race),
            ));
            index += 1;
            let sc = |x: f32, y: f32, z: f32| Transform::from_scale(Vec3::new(x, y, z));
            e.with_children(|c| match kind {
                PickupKind::Beans => {
                    sh(c, &ma.cyl, &can, sc(0.8, 1.0, 0.8));
                    sh(c, &ma.cyl, &label, sc(0.84, 0.5, 0.84));
                }
                PickupKind::Corn => {
                    sh(c, &ma.sphere, &corn, sc(0.55, 1.4, 0.55));
                    sh(c, &ma.cube, &leaf, sc(0.12, 1.0, 0.6).with_translation(Vec3::new(0.25, -0.2, 0.0)));
                }
                PickupKind::Burrito => sh(c, &ma.sphere, &burrito, sc(0.75, 0.75, 1.6)),
                PickupKind::Cabbage => sh(c, &ma.sphere, &cabbage, sc(1.1, 1.0, 1.1)),
                PickupKind::Carrot => {
                    sh(c, &ma.cone, &carrot, sc(0.45, 1.3, 0.45).with_rotation(Quat::from_rotation_x(PI)));
                    sh(c, &ma.cube, &leaf, sc(0.3, 0.5, 0.1).with_translation(Vec3::new(0.0, 0.85, 0.0)));
                }
                PickupKind::ItemBox => {
                    // U of gold segments around the bottom, open at the top
                    let (r0, segs) = (0.78f32, 14);
                    let (a0, a1) = (0.5 * PI + 0.62, 2.5 * PI - 0.62);
                    for i in 0..segs {
                        let a = a0 + (a1 - a0) * (i as f32 + 0.5) / segs as f32;
                        let p = Vec3::new(a.cos() * r0, a.sin() * r0, 0.0);
                        let len = (a1 - a0) / segs as f32 * r0 * 1.2;
                        // a touch wider at the toe (the bottom)
                        let w = 0.3 + 0.08 * (-a.sin()).max(0.0);
                        sh(c, &ma.cube, &gold, Transform::from_translation(p).with_rotation(Quat::from_rotation_z(a + PI / 2.0)).with_scale(Vec3::new(len, w, 0.24)));
                        // nail holes on both faces
                        if i % 2 == 1 && i > 1 && i < segs - 2 {
                            for z in [-0.13f32, 0.13] {
                                sh(c, &ma.cube, &nail, Transform::from_translation(p + Vec3::new(0.0, 0.0, z)).with_scale(Vec3::new(0.08, 0.08, 0.02)));
                            }
                        }
                    }
                    // heel caulks at the two tips
                    for a in [a0, a1] {
                        sh(c, &ma.cube, &gold, Transform::from_translation(Vec3::new(a.cos() * r0, a.sin() * r0 + 0.05, 0.0)).with_scale(Vec3::new(0.36, 0.22, 0.3)));
                    }
                    // sparkles
                    for (x, y) in [(0.55f32, 0.75f32), (-0.7, -0.35), (0.15, -1.05)] {
                        sh(c, &ma.cube, &glint, Transform::from_xyz(x, y, 0.0).with_rotation(Quat::from_rotation_z(0.785)).with_scale(Vec3::splat(0.09)));
                    }
                }
                PickupKind::WeaponCrate => {
                    // wooden crate with a pistol painted on the side
                    sh(c, &ma.cube, &crate_m, sc(1.4, 1.1, 1.4));
                    for y in [-0.35f32, 0.35] {
                        sh(c, &ma.cube, &crate_dark, sc(1.45, 0.12, 1.45).with_translation(Vec3::new(0.0, y, 0.0)));
                    }
                    for s in [-1.0f32, 1.0] {
                        sh(c, &ma.cube, &gun_red, sc(0.7, 0.18, 0.05).with_translation(Vec3::new(0.05, 0.12, 0.72 * s)));
                        sh(c, &ma.cube, &gun_red, sc(0.18, 0.4, 0.05).with_translation(Vec3::new(-0.2, -0.08, 0.72 * s)).with_rotation(Quat::from_rotation_z(0.3)));
                    }
                }
                PickupKind::BoostPad => {
                    sh(c, &ma.cube, &pad, sc(3.6, 0.06, 4.6));
                    for z in [-1.2, 0.3] {
                        for s in [-1.0f32, 1.0] {
                            sh(
                                c,
                                &ma.cube,
                                &chev,
                                sc(0.35, 0.08, 1.6)
                                    .with_translation(Vec3::new(0.55 * s, 0.01, z))
                                    .with_rotation(Quat::from_rotation_y(-0.7 * s)),
                            );
                        }
                    }
                }
            });
        }
        let next = s + if in_tunnel { 24.0 } else { rng.gen_range(45.0..62.0) };
        s = match track.tunnel {
            Some((a, _)) if s < a && next > a + 10.0 => a + 10.0,
            _ => next,
        };
        k += 1;
    }
}

fn spawn_cows(commands: &mut Commands, track: &Track) {
    // Seeded like the pickups so networked peers see the same cows.
    let mut rng = rand::rngs::StdRng::seed_from_u64((track.len * 7.0) as u64 + 3);
    let hurdle_s: Vec<f32> = vec![track.hurdle_s()];
    let mut placed: Vec<f32> = vec![];
    let mut index = 0;
    let mut tries = 0;
    while index < 2 && tries < 200 {
        tries += 1;
        let s = rng.gen_range(0.1..0.95) * track.len;
        if track.jumping(s) || track.twisty(s) || hurdle_s.iter().chain(placed.iter()).any(|h| (h - s).abs() < 45.0) {
            continue;
        }
        placed.push(s);
        let (p, t) = track.point_at(s);
        let lat = rng.gen_range(-0.6..0.6) * track.hw_s(s);
        let pos = p + normal(t) * lat;
        let yaw = heading_of(t) + rng.gen_range(0.9..2.2) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        let cow = commands
            .spawn((
                Transform::from_translation(gv3(pos, 0.0)).with_rotation(Quat::from_rotation_y(yaw)),
                Visibility::default(),
                HorseAnim { graze: true, pop: -1.0, ..default() },
                RoadCow { index, pos, down: false },
                DespawnOnExit(GameState::Race),
            ))
            .id();
        commands.entity(cow).with_children(|c| {
            let t = Transform::IDENTITY;
            c.spawn((
                t,
                Visibility::default(),
                Part { root: cow, kind: PartKind::HorseGroup },
                PartBase(t),
                crate::real::WantsReal { breed: Breed::Mustang, coat: Color::WHITE, mane: Color::BLACK, species: Some(crate::real::Species::Cow) },
            ));
        });
        index += 1;
    }
}

fn spawn_hurdles(commands: &mut Commands, ma: &ModelAssets, mats: &mut Assets<StandardMaterial>, track: &Track) {
    let white = mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.95, 0.92), perceptual_roughness: 0.5, ..default() });
    let red = mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.1, 0.08), perceptual_roughness: 0.5, ..default() });
    let mut index = 0;
    // A few rows per lap, deterministic so every networked peer agrees.
    for s in [track.hurdle_s()] {
        // spans the dirt only: you can swing wide round it on the grass, at the grass's price
        let hw = track.hw_s(s);
        let sections = ((2.0 * hw) / 3.4).ceil().max(1.0) as usize;
        let w = 2.0 * hw / sections as f32;
        let (p, t) = track.point_at(s);
        let n = normal(t);
        let yaw = heading_of(t);
        for k in 0..sections {
            let lo = -hw + k as f32 * w;
            let hi = lo + w;
            let pos = p + n * (lo + hi) * 0.5;
            commands
                .spawn((
                    Transform::from_translation(gv3(pos, 0.0)).with_rotation(Quat::from_rotation_y(yaw)),
                    Visibility::default(),
                    Hurdle { index, s, pos, tan: t, lo, hi, down: false, yaw, fall: 0.0 },
                    DespawnOnExit(GameState::Race),
                ))
                .with_children(|c| {
                    for x in [-0.45f32, 0.45] {
                        sh(c, &ma.cyl, &white, Transform::from_xyz(x * w, 0.6, 0.0).with_scale(Vec3::new(0.14, 1.2, 0.14)));
                        sh(c, &ma.cube, &white, Transform::from_xyz(x * w, 0.04, 0.0).with_scale(Vec3::new(0.18, 0.08, 1.1)));
                    }
                    // striped top rail + plain lower rail
                    let stripes = 6;
                    for i in 0..stripes {
                        let sx = 0.9 * w / stripes as f32;
                        let x = -0.45 * w + (i as f32 + 0.5) * sx;
                        sh(c, &ma.cube, if i % 2 == 0 { &red } else { &white }, Transform::from_xyz(x, 1.1, 0.0).with_scale(Vec3::new(sx, 0.16, 0.1)));
                    }
                    sh(c, &ma.cube, &white, Transform::from_xyz(0.0, 0.62, 0.0).with_scale(Vec3::new(0.9 * w, 0.08, 0.06)));
                });
            index += 1;
        }
    }
}

fn sh(c: &mut ChildSpawnerCommands, mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, t: Transform) {
    c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), t));
}

pub(crate) fn spawn_trap(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, id: u32, owner: Entity, pos: Vec2) {
    commands
        .spawn((
            Transform::from_translation(gv3(pos, 0.05)),
            Visibility::default(),
            Trap { id, owner, pos, arm: 0.7 },
            DespawnOnExit(GameState::Race),
        ))
        .with_children(|c| {
            c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(fx.metal.clone()), Transform::from_scale(Vec3::new(1.8, 0.12, 1.8))));
            for k in 0..10 {
                let a = k as f32 / 10.0 * TAU;
                c.spawn((
                    Mesh3d(ma.cone.clone()),
                    MeshMaterial3d(fx.teeth.clone()),
                    Transform::from_xyz(a.cos() * 0.8, 0.25, a.sin() * 0.8).with_scale(Vec3::new(0.18, 0.4, 0.18)),
                ));
            }
        });
}

fn spawn_cloud(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, owner: Entity, pos: Vec2, max_r: f32, life: f32, blind: f32) {
    let y = (max_r * 0.4).max(1.0) + ground(pos);
    let mut rng = rand::thread_rng();
    // Collision stays a simple circle (Cloud::r); the look is a clump of lobes that billow and waft.
    commands
        .spawn((
            Transform::from_translation(v3(pos, y)),
            Visibility::default(),
            Cloud { owner, pos, y, r: 0.5, max_r, life, blind, hit: vec![] },
            DespawnOnExit(GameState::Race),
        ))
        .with_children(|c| {
            let n = 7 + (max_r as usize).min(5);
            for k in 0..n {
                let dir = Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(-0.35..0.7), rng.gen_range(-1.0..1.0)).normalize_or_zero() * rng.gen_range(0.2..0.75);
                c.spawn((
                    Mesh3d(ma.sphere.clone()),
                    MeshMaterial3d(if k % 3 == 0 { fx.cloud2.clone() } else { fx.cloud.clone() }),
                    Transform::from_scale(Vec3::splat(0.01)),
                    CloudPuff { dir, phase: rng.gen_range(0.0..TAU), size: rng.gen_range(0.65..1.05) },
                ));
            }
        });
}

pub(crate) fn spawn_dust(commands: &mut Commands, mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, p: Vec3, vel: Vec3, size: f32, life: f32, gravity: f32) {
    commands.spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(mat.clone()),
        Transform::from_translation(p).with_scale(Vec3::splat(size)),
        Dust { vel, life, max_life: life, size, gravity },
        bevy::light::NotShadowCaster,
        MeshTag::new(255 | (rand::random::<u8>() as u32) << 8),
        DespawnOnExit(GameState::Race),
    ));
}

/// Front hooves hitting the dirt at the start: a ring of dust.
fn slam(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, at: Vec2) {
    for i in 0..16 {
        let d = fwd(i as f32 * 0.393);
        spawn_dust(commands, &ma.sphere, &fx.smoke, gv3(at + d * 1.2, 0.5), v3(d * 9.0, 1.5), 0.9, 0.8, 0.0);
    }
}

pub(crate) fn debris_burst(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, at: Vec3, n: usize, power: f32) {
    let mut rng = rand::thread_rng();
    for _ in 0..n {
        let v = Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(0.6..1.5), rng.gen_range(-1.0..1.0)) * power;
        let m = &fx.clods[rng.gen_range(0..fx.clods.len())];
        spawn_dust(commands, &ma.rock, m, at, v, rng.gen_range(0.07..0.24), rng.gen_range(0.6..1.2), 25.0);
        if rng.gen_bool(0.5) {
            spawn_dust(commands, &ma.sphere, &fx.puff, at, v * 0.35, rng.gen_range(0.8..1.6), rng.gen_range(0.5..0.9), 0.0);
        }
    }
}

// ============================================================ sim

pub(crate) fn auto_log() -> bool {
    std::env::var("HORSE_AUTOPLAY").is_ok() || std::env::var("HORSE_WATCH").is_ok()
}

/// Points per point of damage dealt to a rival, and for knocking one off their horse.
pub const PTS_PER_DMG: f32 = 3.0;
pub const PTS_KNOCKDOWN: u32 = 150;
/// Flat bonus for landing any hit (shot, kick, haybale, trap, ram...).
pub const PTS_HIT: u32 = 60;
/// Finishing bonus by place.
/// Finishing bonus by place (0 = 1st): 3000 for the win, tapering to 250 at the back.
pub fn place_points(i: usize) -> u32 {
    let k = (i as f32 / (NUM_RACERS - 1) as f32).clamp(0.0, 1.0);
    (250.0 + 2750.0 * (1.0 - k).powf(1.6)).round() as u32
}
/// Race points convert to cash at this rate.
pub const POINTS_PER_DOLLAR: u32 = 5;

impl Horse {
    /// Inside the mercy window after a hit. The first half second doesn't count, so one attack's
    /// pellets or flames all land.
    pub fn safe(&self) -> bool {
        // (nobody touches you once you've crossed the line)
        self.finished.is_some() || self.mercy_t > 0.0 && self.mercy_t < MERCY - 0.5 && !crate::items::is_deathmatch()
    }
    /// Remember who's hurting us, so the damage that follows scores for them.
    #[track_caller]
    pub(crate) fn tag_hit(&mut self, by: Option<Entity>) {
        let from = std::panic::Location::caller();
        if by.is_some() {
            // a new hit (not the same attacker still burning you) earns a flat bonus on top of damage
            if self.hit_by_t <= 0.0 || self.hit_by != by {
                self.fresh_hit = true;
                if self.mercy_t <= 0.0 {
                    self.mercy_t = MERCY;
                }
                if auto_log() {
                    println!("[horse] hit: {} place={} src={}:{}", self.name, self.place, from.file(), from.line());
                }
            }
            self.hit_by = by;
            self.hit_by_t = 1.0;
        }
    }
}

/// Authority: turn damage dealt to rivals into race points for whoever dealt it.
fn score_points(time: Res<Time>, race: Res<RaceState>, mut q: Query<(Entity, &mut Horse)>) {
    let dt = time.delta_secs().min(0.05);
    let mut gains: Vec<(Entity, f32)> = vec![];
    for (e, mut h) in &mut q {
        let drop = h.prev_health - h.health.max(0.0);
        let down = h.fall_t > 0.0;
        if let Some(by) = h.hit_by.filter(|b| *b != e && h.hit_by_t > 0.0) {
            if drop > 0.0 && race.started {
                gains.push((by, drop * PTS_PER_DMG));
            }
            if down && !h.prev_down {
                gains.push((by, PTS_KNOCKDOWN as f32));
            }
            if h.fresh_hit && race.started {
                gains.push((by, PTS_HIT as f32));
            }
        }
        if h.dance_t > 0.0 && (h.fresh_hit || drop > 3.0 || down) {
            h.dance_t = 0.0;
        }
        h.fresh_hit = false;
        h.prev_health = h.health.max(0.0);
        h.prev_down = down;
        h.hit_by_t = (h.hit_by_t - dt).max(0.0);
    }
    for (by, pts) in gains {
        if let Ok((_, mut a)) = q.get_mut(by) {
            if a.finished.is_none() {
                a.score_frac += pts * a.stats.bounty;
                let whole = a.score_frac.floor();
                a.score += whole as u32;
                a.score_frac -= whole;
            }
        }
    }
}

/// A shove of `f` landing at `at` (on our circle `mine`, from their circle `theirs`: 0 is the nose) sets us rotating.
fn twist(h: &mut Horse, f: Vec2, at: Vec2, mine: usize, theirs: usize) {
    if h.lep_t > 0.0 || h.safe() || h.speed < 8.0 {
        return;
    }
    let r = (at - h.pos).clamp_length_max(2.0);
    // (heading runs clockwise, so a turning force anticlockwise takes it down)
    let torque = r.x * f.y - r.y * f.x;
    let k = if mine > 0 && theirs == 0 { 1.0 } else { 0.4 };
    let kick = -YAW_KICK * k * torque / h.stats.scale;
    h.yaw = (h.yaw + kick).clamp(-YAW_MAX, YAW_MAX);
}

pub(crate) fn knock_down(h: &mut Horse, race: &mut RaceState, callout: &mut Callout, feed: &mut Feed) {
    if h.fall_t > 0.0 {
        return;
    }
    // deathmatch: run out of health and you're out of the match
    if race.deathmatch && h.health <= 0.0 && h.eliminated.is_none() {
        eliminate(h, race, callout, feed);
        return;
    }
    h.fall_t = FALL_TIME;
    if !race.deathmatch {
        h.health = 0.0;
    }
    h.nitrous_on = false;
    h.spur_t = 0.0;
    h.rocket_t = 0.0;
    h.buffalo_t = 0.0;
    h.drifting = false;
    h.falls += 1;
    if h.human {
        callout.say_to(h.slot,
            pick(&[
                "HORSE.EXE HAS STOPPED WORKING",
                "NEIGH-VER AGAIN",
                "horse has left the chat",
                "it's fine. it's just resting its eyes.",
                "should've stuck to carrots, cowboy",
                "BONK. horse is now a table.",
            ]),
            RED,
            2.6,
        );
    } else {
        feed.push(format!("{} fell over. {}", h.name, pick(&["Tragic.", "Classic.", "lol.", "Horse is fine.", "Rider is not."])));
    }
}

/// Out of the match (deathmatch death, eliminator last place): down for good, ranked by when.
pub(crate) fn eliminate(h: &mut Horse, race: &mut RaceState, callout: &mut Callout, feed: &mut Feed) {
    h.eliminated = Some(race.time);
    h.fall_t = 1.0e6;
    h.health = 0.0;
    h.speed = 0.0;
    h.nitrous_on = false;
    h.buffalo_t = 0.0;
    h.wings_t = 0.0;
    h.falls += 1;
    if h.human {
        callout.say_to(h.slot, "ELIMINATED. the horse is going to a farm upstate.", RED, 4.0);
    }
    feed.push(format!("{} is OUT", h.name));
}

/// Spooks: near a tumbleweed or a rattlesnake the horse's nerves wind up (faster if you're yanking
/// the reins, slower with Blinders). Full nerves: it goes haywire for a couple of seconds.
fn spook_fear(time: Res<Time>, race: Res<RaceState>, track: Res<Track>, mut callout: ResMut<Callout>, mut q: Query<&mut Horse>) {
    let dt = time.delta_secs().min(0.05);
    if !race.started || race.cloud {
        return;
    }
    let spooks = crate::props::spook_spots(&track, race.time);
    for mut h in &mut q {
        if h.fall_t > 0.0 || h.eliminated.is_some() || h.flying() || h.air() > 2.0 {
            h.fear = (h.fear - dt * 0.3).max(0.0);
            continue;
        }
        let f = fwd(h.heading);
        // the closer it is, the worse it gets
        let near = spooks
            .iter()
            .map(|(p, r)| {
                let d = *p - h.pos;
                if d.dot(f) > -2.0 { 1.0 - d.length() / *r } else { 0.0 }
            })
            .fold(0.0, f32::max);
        if near > 0.0 {
            let yank = if h.ctl.steer.abs() > 0.5 || h.drifting { 1.6 } else { 0.6 };
            let calm = if h.human { h.stats.calm } else { h.stats.calm.max(0.3 * h.stats.ai_skill) };
            h.fear += dt * 0.9 * (0.45 + near).min(1.1) * yank * (1.0 - calm.min(0.75));
            // a nervous horse shies sideways a little
            if h.fear > 0.4 {
                let side = Vec2::new(-f.y, f.x) * if (race.time * 3.0 + h.roster_idx as f32).sin() > 0.0 { 1.0 } else { -1.0 };
                h.shove += side * dt * 6.0;
            }
        } else {
            h.fear = (h.fear - dt * 0.25).max(0.0);
        }
        if h.fear >= 1.0 && h.panic_t <= 0.0 {
            h.fear = 0.35;
            h.panic_t = 2.0;
            h.panic_swerve = (0.0, 1.0);
            if h.human {
                callout.say_to(h.slot, pick(&["SPOOKED", "it saw a tumbleweed. it's over.", "horse has left the conversation"]), RED, 1.4);
            }
        }
    }
}

/// Eliminated riders lie there a moment, then vanish (no bodies littering the track all race).
fn hide_eliminated(race: Res<RaceState>, cam: Query<&Transform, (With<MainCamera>, Without<Horse>)>, mut q: Query<(&Horse, &Transform, &mut Visibility)>) {
    let eye = cam.single().map(|t| t.translation).unwrap_or(Vec3::splat(1.0e6));
    let me = q.iter().find(|x| x.0.is_player).map(|(h, t, _)| t.translation + Vec3::Y * (2.8 + h.air()));
    for (h, tr, mut vis) in &mut q {
        let gone = h.eliminated.is_some_and(|t| race.time - t > 1.6);
        // or sitting right between you and your own horse (nose, saddle or backside)
        let blocks = me.is_some_and(|m| {
            let (line, r) = (m - eye, if *vis == Visibility::Hidden { 2.1 } else { 1.6 });
            let len = line.length().max(0.1);
            len < 25.0 && [-2.0f32, 0.0, 2.0].iter().any(|o| {
                let p = tr.translation + v3(fwd(h.heading), 0.0) * *o + Vec3::Y * (2.8 + h.air()) - eye;
                let along = p.dot(line / len);
                along > -1.0 && along < len * 0.75 && (p - line / len * along).length() < r
            })
        });
        // somebody riding right through the camera: get them out of the way
        let d = (tr.translation + Vec3::Y * (2.0 + h.air())).distance(eye);
        let near = if h.plowing() { 7.2 } else { 4.4 } + if *vis == Visibility::Hidden { 0.7 } else { 0.0 };
        // or poking a giant carrot into it
        let carrot = h.nitrous_on && (tr.translation + v3(fwd(h.heading), 0.0) * 4.5 + Vec3::Y * (4.5 + h.air())).distance(eye) < 4.0;
        let want = if gone || (!h.is_player && (d < near || carrot || blocks)) { Visibility::Hidden } else { Visibility::Inherited };
        if *vis != want {
            *vis = want;
        }
    }
}

/// Eliminator: every ELIM_EVERY seconds, whoever is last among the riders still racing is out.
fn eliminator_tick(time: Res<Time>, mut commands: Commands, mut race: ResMut<RaceState>, mut callout: ResMut<Callout>, mut feed: ResMut<Feed>, mut q: Query<(Entity, &mut Horse)>) {
    if !race.eliminator || !race.started || race.finish_timer.is_some() {
        return;
    }
    race.elim_t -= time.delta_secs();
    if race.elim_t > 0.0 {
        return;
    }
    race.elim_t = ELIM_EVERY;
    let racing = q.iter().filter(|(_, h)| h.eliminated.is_none() && h.finished.is_none() && !h.doomed).count();
    if racing < 2 {
        return;
    }
    // last place doesn't just vanish: Bigfoot comes out of the woods for them
    if let Some((e, mut h)) = q.iter_mut().filter(|(_, h)| h.eliminated.is_none() && h.finished.is_none() && !h.doomed).min_by(|a, b| a.1.progress.total_cmp(&b.1.progress)) {
        h.doomed = true;
        if auto_log() {
            println!("[horse] eliminated: {} at {:.0}s (bigfoot dispatched)", h.name, race.time);
        }
        if h.human {
            callout.say_to(h.slot, "BIGFOOT IS COMING. PASS SOMEBODY. he's not picky.", RED, 3.0);
        }
        feed.push(format!("{} is last. BIGFOOT has been released.", h.name));
        let f = fwd(h.heading);
        let side = Vec2::new(-f.y, f.x) * if rand::thread_rng().gen_bool(0.5) { 1.0 } else { -1.0 };
        crate::props::send_bigfoot(&mut commands, e, h.pos - f * 50.0 + side * 45.0);
    }
}

fn reset_to_track(h: &mut Horse, track: &Track) {
    h.on = None;
    h.deck = 0.0;
    h.launch_t = 0.0;
    let i = h.idx;
    h.pos = track.pts[i] + normal(track.tan[i]) * h.brain.lane.clamp(-3.0, 3.0) * if h.human { 0.0 } else { 1.0 };
    h.heading = heading_of(track.tan[i]);
    h.move_h = h.heading;
    h.drifting = false;
    // (already trotting)
    h.speed = 14.0;
    h.jolt = 0.0;
    h.invuln_t = 1.5;
    h.trap_t = 0.0;
    h.blind_t = 0.0;
    h.brain.stuck = 0.0;
}

/// R: back to the last bit of road you were on, shortcuts and the Sky Road included.
fn reset_to_last(h: &mut Horse, track: &Track) {
    let Some((idx, on, bidx, lap)) = h.good else { return reset_to_track(h, track) };
    h.idx = idx;
    h.lap = lap;
    reset_to_track(h, track);
    if let Some(br) = on.and_then(|b| track.branches.get(b)) {
        h.on = on;
        h.bidx = bidx;
        h.pos = br.pts[bidx];
        h.heading = heading_of(br.tan[bidx]);
        h.move_h = h.heading;
        if br.kind == Shortcut::SkyRoad {
            h.deck = (br.elev[bidx] - ground(h.pos)).max(0.0);
        }
    }
}

fn countdown(
    time: Res<Time>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
) {
    let dt = time.delta_secs();
    for l in feed.lines.iter_mut() {
        l.1 -= dt;
    }
    feed.lines.retain(|l| l.1 > 0.0);
    if race.started {
        race.time += dt;
        return;
    }
    race.countdown -= dt;
    let c = race.countdown.ceil() as i32;
    if c != race.last_count && c <= 3 {
        race.last_count = c;
        if c >= 1 {
            callout.say(c.to_string(), GOLD, 1.0);
        }
    }
    if race.countdown <= 0.0 {
        race.started = true;
        callout.say("NEIGH!!! GO GO GO!", GREEN, 1.3);
    }
}

/// Buttons pressed this long (s) before they'd work still count.
const EARLY: f32 = 0.22;

fn player_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    auto: Res<AutoPlay>,
    pads: Query<&Gamepad>,
    mut q: Query<&mut Horse>,
    look: Res<MouseLook>,
    time: Res<Time>,
    mut wheel: Local<f32>,
    mut held: Local<[f32; 3]>,
) {
    let dt = time.delta_secs().min(0.05);
    if auto.0 {
        return;
    }
    let pad = crate::pad::read_race(&pads).unwrap_or_default();
    for mut h in &mut q {
        if !h.is_player || h.finished.is_some() {
            continue;
        }
        let any = |k: &[KeyCode]| keys.any_pressed(k.iter().copied());
        let up = any(&[KeyCode::KeyW, KeyCode::ArrowUp]);
        let down = any(&[KeyCode::KeyS, KeyCode::ArrowDown]);
        let left = any(&[KeyCode::KeyA, KeyCode::ArrowLeft]) as i32 as f32;
        let right = any(&[KeyCode::KeyD, KeyCode::ArrowRight]) as i32 as f32;
        // keyboard + controller, whichever is doing something
        let kb_throttle = if up { 1.0 } else if down { -1.0 } else { 0.0 };
        // keys are all or nothing: ease into the turn so a tap is a nudge, but let go (or swap sides) at once
        let want = right - left;
        if want * *wheel < 0.0 {
            *wheel = 0.0;
        }
        *wheel += (want - *wheel).clamp(-1.0, 1.0) * (if want == 0.0 { 20.0 } else { 13.0 } * dt).min(1.0);
        if want == 0.0 && wheel.abs() < 0.02 {
            *wheel = 0.0;
        }
        let kb_steer = *wheel;
        // pressed a hair too early (still landing, still reloading)? It counts as soon as it can.
        let pressed = [
            keys.just_pressed(KeyCode::KeyF) || mouse.just_pressed(MouseButton::Left) || pad.shoot,
            keys.just_pressed(KeyCode::KeyV) || pad.spur,
            keys.just_pressed(KeyCode::KeyC) || pad.kick,
        ];
        let soon = |t: f32| t > 0.0 && t < EARLY;
        let wait = [soon(h.gun_cd), h.spur_n > 0 && h.spur_t >= 1.15, soon(h.kick_cd)];
        let mut go = [false; 3];
        for k in 0..3 {
            held[k] = if pressed[k] { EARLY + 0.05 } else { (held[k] - dt).max(0.0) };
            go[k] = held[k] > 0.0 && !wait[k];
            if go[k] {
                held[k] = 0.0;
            }
        }
        h.ctl = Control {
            throttle: if kb_throttle != 0.0 { kb_throttle } else { pad.throttle },
            steer: if kb_steer != 0.0 { kb_steer } else { pad.steer },
            spur: go[1],
            jump: false,
            nitrous: any(&[KeyCode::ShiftLeft, KeyCode::ShiftRight]) || pad.carrot,
            use_item: keys.just_pressed(KeyCode::KeyE) || pad.item,
            shoot: go[0],
            drift: any(&[KeyCode::ControlLeft, KeyCode::ControlRight]) || mouse.pressed(MouseButton::Right) || pad.drift,
            buffalo: keys.just_pressed(KeyCode::KeyQ) || pad.buffalo,
            kick: go[2],
            reset: keys.just_pressed(KeyCode::KeyR) || pad.reset,
            dance: keys.just_pressed(KeyCode::KeyG) || pad.dance,
        };
        // the gun points where the camera looks (mouse)
        h.aim = look.0;
        h.nod = look.1;
    }
}

/// Deathmatch riding: pick somebody (near, not already mobbed), go and get them, grabbing items on the
/// way. Returns (steer, throttle).
#[allow(clippy::too_many_arguments)]
fn hunt(me_i: usize, pos: Vec2, heading: f32, speed: f32, hp: f32, want_item: bool, sk: f32, b: &mut Brain, others: &[(Vec2, bool)], hunted: &[u32], pickups: &Query<&Pickup>, dt: f32, rng: &mut impl Rng) -> (f32, f32) {
    b.prey_t -= dt;
    if b.prey_t <= 0.0 || others.get(b.prey).is_none_or(|o| o.1) {
        let best = others
            .iter()
            .enumerate()
            .filter(|(i, o)| *i != me_i && !o.1)
            .map(|(i, o)| (i, o.0.distance(pos) + 45.0 * hunted[i] as f32 + rng.gen_range(0.0..50.0)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        b.prey = best.map_or(me_i, |x| x.0);
        b.prey_t = rng.gen_range(5.0..10.0);
        // nothing to throw (or hurting): go shopping first
        b.loot = (want_item || hp < 0.35)
            .then(|| {
                pickups
                    .iter()
                    .filter(|p| p.active && if hp < 0.35 { p.kind == PickupKind::Carrot } else { matches!(p.kind, PickupKind::ItemBox | PickupKind::WeaponCrate) })
                    .map(|p| p.pos)
                    .min_by(|x, y| x.distance(pos).total_cmp(&y.distance(pos)))
            })
            .flatten();
    }
    if b.loot.is_some_and(|l| l.distance(pos) < 4.0) {
        b.loot = None;
    }
    let mut goal = match b.loot {
        Some(l) => l,
        None => {
            let p = others.get(b.prey).map_or(Vec2::ZERO, |o| o.0);
            let d = p - pos;
            // close in, then ride past one side of them instead of sitting on top of them
            let off = normal(d.normalize_or_zero()) * if b.seed > 50.0 { 5.0 } else { -5.0 };
            if d.length() < 12.0 { pos + d + d.normalize_or_zero() * 14.0 + off } else { p + off * 0.4 }
        }
    };
    // stay off the fence
    if goal.length() > ARENA_R - 10.0 {
        goal = goal.normalize() * (ARENA_R - 10.0);
    }
    let diff = wrap(heading_of(goal - pos) - heading);
    let wobble = (b.seed + b.prey_t * 1.7).sin() * 0.3 * (1.0 - sk);
    let throttle = if diff.abs() > 1.0 && speed > 13.0 { 0.0 } else { 1.0 };
    ((-diff * 2.5 + wobble).clamp(-1.0, 1.0), throttle)
}

fn ai_control(time: Res<Time>, track: Res<Track>, race: Res<RaceState>, auto: Res<AutoPlay>, net: Res<Net>, mut q: Query<&mut Horse>, hurdles: Query<&Hurdle>, cows: Query<&RoadCow>, pickups: Query<&Pickup>) {
    let dt = time.delta_secs().min(0.05);
    // Rubber-band against the leading human.
    let player_prog = q.iter().filter(|h| h.human).map(|h| h.progress).fold(f32::MIN, f32::max).max(0.0);
    let progs: Vec<f32> = q.iter().map(|h| h.progress).collect();
    let avg_hand = q.iter().map(|h| h.stats.handling).sum::<f32>() / q.iter().count().max(1) as f32;
    let avg_top = q.iter().map(|h| h.stats.top_speed).sum::<f32>() / q.iter().count().max(1) as f32;
    // the leading AI rival (pack pressure: the rest of the AI field won't let it vanish up the road)
    let ai_lead = q.iter().filter(|h| !h.human && h.finished.is_none()).map(|h| h.progress).fold(f32::MIN, f32::max);
    // Human pressure: the higher the best human is running (and the bigger their lead), the harder the AI
    // field rides: sharper lines and a bit more pace. Nothing when the humans are mid-pack or behind.
    let best_human = q.iter().filter(|h| h.human && h.finished.is_none()).map(|h| h.place).min().unwrap_or(99);
    let press = if best_human <= 3 {
        let base = (4 - best_human) as f32 / 3.0;
        let lead = if best_human == 1 { ((player_prog - ai_lead) / 250.0).clamp(0.0, 1.0) } else { 0.0 };
        base * (0.6 + 0.4 * lead)
    } else {
        0.0
    };
    let others: Vec<(Vec2, bool)> = q.iter().map(|h| (h.pos, h.fall_t > 0.0)).collect();
    let ahead_of: Vec<(Vec2, f32)> = q.iter().map(|h| (h.pos, h.progress)).collect();
    let mut rng = rand::thread_rng();
    // deathmatch: how many riders are after each horse (so nobody gets dogpiled)
    let mut hunted = vec![0u32; others.len()];
    if race.deathmatch {
        for h in q.iter().filter(|h| h.fall_t <= 0.0 && h.brain.prey_t > 0.0) {
            if let Some(n) = hunted.get_mut(h.brain.prey) {
                *n += 1;
            }
        }
    }
    for (me_i, mut h) in q.iter_mut().enumerate() {
        let local_auto = h.is_player && auto.0;
        // Clients only ever drive their own horse (and only in autoplay); the host drives everything else.
        if net.is_client() && !local_auto {
            continue;
        }
        if h.human && h.finished.is_none() && !local_auto {
            h.rubber = 1.0;
            continue;
        }
        let h = &mut *h;
        // the dirt's half-width here (it varies along the lap)
        // (and where it narrows again up ahead: get back over in good time)
        let hw = track.hw[h.idx].min(track.hw_s(track.cum[h.idx] + 30.0 + h.speed.abs()));
        // (rivals ride sharper when a human is out front: see press)
        let sk = (h.stats.ai_skill + 0.25 * press).clamp(0.0, 1.0);
        let b = &mut h.brain;
        b.timer -= dt;
        if b.timer <= 0.0 {
            // sloppy riders pick lines that wander right out to (and over) the edge of the dirt
            let spread = 0.55 + 0.6 * (1.0 - sk);
            b.lane_target = rng.gen_range(-hw * spread..hw * spread);
            b.timer = rng.gen_range(1.5..4.0);
            // open country: pick a line and stick to it
            if hw > 22.0 {
                b.lane_target = rng.gen_range(-0.7..0.7) * if rng.gen_bool(0.5) { hw } else { 18.0 };
                b.timer += 3.0;
            }
            // sharp riders sometimes look for a tow: line up behind a rival a few lengths ahead
            // (not always: right behind a rival is where its haybales and mule kicks land)
            if rng.gen::<f32>() < 0.4 * sk {
                if let Some((p, _)) = ahead_of.iter().find(|(_, pr)| {
                    let g = pr - h.progress;
                    g > 5.0 && g < 30.0
                }) {
                    let (_, l) = track.project(*p, h.idx);
                    b.lane_target = l.clamp(-hw * 0.6, hw * 0.6);
                    b.timer = rng.gen_range(1.0..2.0);
                }
            }
        }
        b.lane += (b.lane_target - b.lane) * dt * 0.8;
        let (along, lat) = track.project(h.pos, h.idx);
        let s_main = track.cum[h.idx] + along;
        // Shortcuts: once per lap, decide whether this build should take the one coming up.
        if h.on.is_none() {
            for (bi, br) in track.branches.iter().enumerate() {
                let to_mouth = br.s_a - s_main;
                if (0.0..160.0).contains(&to_mouth) && b.shortcut_lap != (h.lap, bi as i32) {
                    b.shortcut_lap = (h.lap, bi as i32);
                    let suits = match br.kind {
                        // twisty: for horses that corner better than the field
                        Shortcut::GoatTrail => h.stats.handling >= avg_hand,
                        // quick for this field: faster than the average horse here
                        Shortcut::Highway => h.stats.top_speed >= avg_top,
                        // hitting a trampoline at speed takes nerve (and timing)
                        Shortcut::SkyRoad => rng.gen::<f32>() < 0.3 + 0.6 * sk,
                    };
                    b.take = (suits && rng.gen_bool(0.7)).then_some(bi);
                }
            }
        }
        let on_br = h.on.map(|bi| &track.branches[bi]);
        // (online, the host says which shortcut we're on but not how far along)
        if let Some(br) = on_br.filter(|br| br.pts[h.bidx.min(br.n() - 1)].distance(h.pos) > 20.0) {
            h.bidx = (0..br.n()).min_by(|&a, &b| br.pts[a].distance_squared(h.pos).total_cmp(&br.pts[b].distance_squared(h.pos))).unwrap_or(0);
        }
        let s_br0 = on_br.map(|br| br.cum[h.bidx] + br.project(h.pos, h.bidx).0).unwrap_or(0.0);
        let path_at = |d: f32| -> (Vec2, Vec2) {
            match on_br {
                Some(br) => {
                    let s = s_br0 + d;
                    if s <= br.len {
                        br.point_at(s)
                    } else {
                        track.point_at(br.s_b + (s - br.len))
                    }
                }
                None => track.point_at(s_main + d),
            }
        };
        // Heading for a shortcut mouth: aim off the side of the track into the gap.
        let mut lane_now = b.lane;
        let mut tramp_jump = false;
        if let (None, Some(bi)) = (h.on, b.take) {
            let br = &track.branches[bi];
            let to_mouth = br.s_a - s_main;
            if br.kind == Shortcut::SkyRoad {
                // line up on the trampoline and jump onto it
                let (tp, _) = track.trampoline(br);
                let to_tramp = to_mouth - 22.0;
                if (-3.0..110.0).contains(&to_tramp) {
                    lane_now = track.project(tp, h.idx).1;
                }
                if h.launch_t <= 0.0 && tp.distance(h.pos) < 2.0 + h.speed.abs() * 0.12 {
                    tramp_jump = true;
                }
            } else if (-(2.0 * br.half_w + 30.0)..90.0).contains(&to_mouth) {
                lane_now = br.side * (hw + 10.0);
            }
        }
        if on_br.is_some() {
            lane_now = 0.0;
        } else if lat.abs() > hw * 0.55 && lane_now.abs() <= hw * 1.2 && rng.gen::<f32>() < 0.25 + 0.75 * sk {
            // Running wide: get back onto the dirt before the grass bites (sharp riders do it at once,
            // sloppy ones dither).
            b.lane = b.lane * 0.9 + lat * 0.1 - lat.signum() * hw * 0.1;
            b.lane_target = b.lane_target.clamp(-hw * 0.3, hw * 0.3);
            lane_now = b.lane;
        }
        let look = 8.0 + h.speed.abs() * if on_br.is_some() { 0.25 } else { 0.45 };
        let (p, t) = path_at(look);
        // Racing line: the sharper the rider, the more they cut to the inside of the next bend.
        if on_br.is_none() && b.take.is_none() && lane_now.abs() <= hw * 0.6 {
            let (p2, _) = path_at(look + 25.0);
            let bend = (p2 - p).normalize_or_zero().dot(normal(t));
            if bend.abs() > 0.08 {
                let inside = bend.signum() * hw * 0.45;
                let k = (0.75 * sk) * ((bend.abs() - 0.08) * 4.0).min(1.0);
                lane_now += (inside - lane_now) * k;
            }
        }
        if on_br.is_none() && b.take.is_none() {
            lane_now = track.dodge(s_main, 20.0 + h.speed.abs(), lane_now, lat);
        }
        let target = p + normal(t) * lane_now;
        let desired = heading_of(target - h.pos);
        let diff = wrap(desired - h.heading);
        let mut steer = (-diff * 2.5).clamp(-1.0, 1.0);
        // weaker riders wander off the racing line
        steer += ((race.time * 1.3 + b.seed).sin() * 0.6 + (race.time * 2.9 + b.seed * 1.7).sin() * 0.4) * 0.45 * (1.0 - sk);
        if h.blind_t > 0.0 {
            steer += (race.time * 6.0 + b.seed).sin() * 0.9;
        }
        // Brake for corners: how fast can this horse turn vs. how much the track bends in the next second?
        let st = h.stats;
        let turn_rate = turn_rate(st.handling, h.speed, h.drifting, race.pace()) * if h.drifting { 1.7 } else { 1.0 } * if h.rocket_t > 0.0 { 0.65 } else { 1.0 } * if h.buffalo_t > 0.0 { 0.8 } else { 1.0 };
        // For each bend in the next ~2 s: the fastest we can be going now and still brake down to its corner speed.
        let mut v_allow = f32::MAX;
        for k in 0..10 {
            let d = 3.0 + k as f32 * (h.speed.abs() * 0.22).max(5.0);
            let (_, ta) = path_at(d);
            let (_, tb) = path_at(d + 10.0);
            let curv = wrap(heading_of(tb) - heading_of(ta)).abs() / 10.0;
            // sharp riders carry more speed into bends, but never so much they slide off onto the grass;
            // sloppy ones overcook it (and pay on the grass) or brake far too early
            let safe = turn_rate * (0.62 + 0.2 * sk + 0.12 * (1.0 - sk) * (race.time * 0.7 + b.seed).sin()) / curv.max(1e-4);
            v_allow = v_allow.min((safe * safe + 2.0 * BRAKE_DECEL * 0.8 * d).sqrt());
        }
        let over = h.speed - v_allow;
        let throttle = if over > 4.0 { -1.0 } else if over > 0.0 || (diff.abs() > 0.45 && h.speed > 30.0) { 0.0 } else { 1.0 };
        let mut c = Control { throttle, steer: steer.clamp(-1.0, 1.0), jump: tramp_jump, ..default() };
        // a train coming: wait for it (the dim ones don't look)
        let mut waiting = false;
        if race.started && h.on.is_none() && (sk > 0.35 || (b.seed * 3.0).fract() > 0.5) {
            for cr in &track.crossings {
                let d = (cr.s - 7.0 - h.progress).rem_euclid(track.len);
                if d < 110.0 && cr.doomed(race.time, d + 7.0, h.speed) {
                    waiting = true;
                    c.throttle = if h.speed > (2.0 * BRAKE_DECEL * 0.7 * d).sqrt().min(40.0) { -1.0 } else if h.speed < 4.0 && d < 6.0 { 0.0 } else { c.throttle.min(0.5) };
                }
            }
        }
        // showing off when there's nobody near enough to punish it
        c.dance = h.place <= 2 && !race.deathmatch && rng.gen::<f32>() < dt * 0.04;
        // (nobody can resist showing off over the big jump)
        c.dance |= h.launch_t > TRICK_TIME + 0.2 && h.on.is_none() && rng.gen::<f32>() < dt * 1.5;
        if race.deathmatch {
            let (steer, throttle) = hunt(me_i, h.pos, h.heading, h.speed, h.health / h.stats.max_health, h.item.is_none(), sk, b, &others, &hunted, &pickups, dt, &mut rng);
            c.steer = steer;
            c.throttle = throttle;
        }
        // in the arena "ahead" and "behind" are about which way the horse is facing
        let local: Vec<f32>;
        let progs: &[f32] = if race.deathmatch {
            local = others.iter().enumerate().map(|(i, (p, down))| if i == me_i { h.progress } else if *down { f32::MIN } else { h.progress + crate::items::lead_in_arena(h.pos, h.heading, *p) }).collect();
            &local
        } else {
            &progs
        };
        // AI: poop bombs and flies get used when someone is ahead
        let rival_ahead = progs.iter().any(|&o| {
            let g = o - h.progress;
            g > 8.0 && g < 60.0
        });
        // Drift through bends: start on a sharp corner, hold while still turning.
        c.drift = !race.deathmatch && sk > 0.25 && on_br.is_none() && h.speed > 28.0 && lat.abs() < hw * 0.5 && (diff.abs() > 0.2 || (h.drifting && diff.abs() > 0.06));
        c.spur = h.spur_n > 0 && h.spur_t < 0.9 && rng.gen::<f32>() < dt * if over < -10.0 { 2.0 } else { 0.35 };
        // Carrot boost: dangle it in bursts once the energy bar is healthy.
        // sharp riders save the carrot for straights; weak ones waste it in corners
        let straight = over < -10.0 && diff.abs() < 0.15;
        if !b.nitro_hold && h.energy > 45.0 && rng.gen::<f32>() < dt * if straight { 0.4 + 1.2 * sk } else { 0.6 * (1.0 - sk) } {
            b.nitro_hold = true;
        }
        if h.energy < 8.0 {
            b.nitro_hold = false;
        }
        c.nitrous = b.nitro_hold && c.throttle > 0.0;
        if h.item.is_none() {
            // everyone gets to see what they've picked up before it's used on them
            b.item_timer = rng.gen_range(2.0..4.0);
        }
        if let Some(item) = h.item {
            b.item_timer -= dt;
            if b.item_timer <= 0.0 {
                c.use_item = match item {
                    Item::PoopBomb => rival_ahead && rng.gen::<f32>() < dt * 3.0,
                    Item::Leprechaun => true,
                    Item::Lasso => rival_ahead,
                    Item::Tornado => rival_ahead || rng.gen::<f32>() < dt * 0.3,
                    Item::Haybale => progs.iter().any(|&o| {
                        let g = h.progress - o;
                        g > 4.0 && g < 30.0
                    }) || rng.gen::<f32>() < dt * 0.15,
                    Item::Stampede | Item::Pigeon | Item::Moonshine | Item::GhostPepper(_) | Item::MuleCurse => true,
                    Item::Ram => rival_ahead || rng.gen::<f32>() < dt * 0.5,
                    Item::Pegasus => true,
                    Item::Ufo => h.place > 1,
                    Item::WhoopieCushion => true,
                    // wait until there's a crowd to scare
                    Item::Firecracker => progs.iter().filter(|&&o| (o - h.progress).abs() < 30.0).count() >= 2 || rng.gen::<f32>() < dt * 0.2,
                    // (a cloud left behind you: for whoever's on your tail)
                    Item::FlySwarm => progs.iter().any(|&o| {
                        let g = h.progress - o;
                        g > 4.0 && g < 40.0
                    }) || rng.gen::<f32>() < dt * 0.15,
                    Item::BearTrap => progs.iter().any(|&o| {
                        let g = h.progress - o;
                        g > 5.0 && g < 35.0
                    }) || rng.gen::<f32>() < dt * 0.1,
                    _ => rng.gen::<f32>() < dt * 0.6,
                };
                // weak riders sometimes fire items off at random instead of waiting for a target
                if rng.gen::<f32>() > sk && rng.gen::<f32>() < dt * 0.3 {
                    c.use_item = true;
                }
                if c.use_item {
                    b.item_timer = rng.gen_range(0.5..2.0);
                }
            }
        }
        c.buffalo = h.buffalo_cd <= 0.0 && (local_auto && std::env::var("HORSE_FORM").is_ok() || rng.gen::<f32>() < dt * if race.deathmatch { 0.3 } else { 0.016 });
        // AI holds fire for the opening seconds: the pack is bunched up and humans start at the back.
        let opening = race.time < 5.0;
        c.shoot = !opening
            && h.gun_cd <= 0.0
            // AI riders wait for the lock-on circle to close too (sharp ones don't wait for long: see lock_time)
            && (h.lock_k >= 1.0 || h.stats.weapon == 2)
            && rng.gen::<f32>() < dt * if race.deathmatch { 4.0 } else { 0.045 }
            && others.iter().any(|(p, down)| {
                let d = *p - h.pos;
                let (lo, hi, cone) = match h.stats.weapon {
                    1 => (1.0, 22.0, 0.4),
                    2 => (0.5, 4.0, 1.6),
                    _ => (2.0, 45.0, 0.3),
                };
                !*down && d.length() > lo && d.length() < hi && wrap(heading_of(d) - h.heading).abs() < cone
            });
        c.kick = !opening
            && h.stats.kick_recharge > 0.0
            && h.kick_cd <= 0.0
            && rng.gen::<f32>() < dt * if race.deathmatch { 3.0 } else { 0.06 }
            && progs.iter().any(|&o| {
                let g = h.progress - o;
                g > 1.0 && g < 9.0
            });
        if race.started && !waiting && h.speed.abs() < 3.0 && h.trap_t <= 0.0 && h.fall_t <= 0.0 {
            b.stuck += dt;
            if b.stuck > 2.5 {
                c.reset = true;
            }
        } else {
            b.stuck = 0.0;
        }
        h.ctl = c;
        h.rubber = if h.human || race.deathmatch {
            1.0
        } else {
            let gap = player_prog - h.progress;
            // Rubber band: well behind the human, a real push to get back in it; well ahead, ease right off, so
            // there's nearly always someone to race. Ramps in over a few hundred metres, so close racing is
            // still down to who rides better.
            let band = if gap > 0.0 { (gap - 60.0).max(0.0) / 300.0 * 0.06 } else { 0.0 };
            // Pack pressure: AI riders well behind the leading AI dig in a little, so an all-AI front
            // doesn't string out. Small, so the sharper rider still pulls clear.
            let pack = ((ai_lead - h.progress - 40.0) / 1800.0).clamp(0.0, 0.035);
            let push = (gap / 900.0).clamp(-0.025 * (1.0 - press), 0.055 + 0.055 * press) + 0.025 * press;
            // better riders are simply a touch quicker
            (1.0 + push + band.min(0.06) + pack + 0.03 * h.stats.ai_skill) * if h.blind_t > 0.0 { 0.85 } else { 1.0 }
        };
    }
}

/// How hard a knock from a rival turns you (rad/s per unit of turning force), the most it can, and how fast the
/// hooves' grip stops the turn (1/s). Hit square on, nothing; on the corner of the rump, a good nudge round.
const YAW_KICK: f32 = 0.35;
const YAW_MAX: f32 = 1.6;
const YAW_GRIP: f32 = 3.5;

/// A chariot comes round in a long, wide slide, not on the spot.
const CHARIOT_SLIDE: f32 = 0.55;

/// How much of the speed a hit would take actually goes.
const HIT_SLOW: f32 = 0.45;

/// Getting hit is a shove, not a wall: whatever took speed off you since the last frame takes less than half
/// of it, over a moment. (Knocked right off is still knocked right off.)
fn soften_hits(time: Res<Time>, mut q: Query<&mut Horse>) {
    let dt = time.delta_secs().min(0.05);
    for mut h in &mut q {
        if h.fall_t > 0.0 || h.eliminated.is_some() {
            h.jolt = 0.0;
            continue;
        }
        let loss = h.was_speed - h.speed;
        if loss > 1.0 && h.speed >= 0.0 {
            h.speed = h.was_speed;
            h.jolt = h.jolt.max(loss * HIT_SLOW);
        }
        if h.jolt > 0.0 {
            let d = (h.jolt * 7.0 * dt + 2.0 * dt).min(h.jolt);
            h.speed = (h.speed - d).max(0.0);
            h.jolt -= d;
        }
    }
}

fn note_speed(mut q: Query<&mut Horse>) {
    for mut h in &mut q {
        h.was_speed = h.speed;
    }
}

#[allow(clippy::too_many_arguments)]
/// Horses jump hurdles and cows on their own, if they're moving.
fn leaps(track: Res<Track>, race: Res<RaceState>, mut horses: Query<&mut Horse>, hurdles: Query<&Hurdle>, cows: Query<&RoadCow>) {
    if !race.started {
        return;
    }
    for mut h in &mut horses {
        if h.jump_t > 0.0 || h.air() > 0.1 || !h.can_leap() {
            continue;
        }
        // take off so the top of the jump is over it
        let lead = h.speed * JUMP_TIME * 0.5;
        let here = h.progress.rem_euclid(track.len);
        let (f, pos) = (fwd(h.move_h), h.pos);
        let cow = cows.iter().filter(|c| !c.down).any(|c| {
            let rel = c.pos - pos;
            (0.0..lead).contains(&rel.dot(f)) && rel.dot(normal(f)).abs() < COW_R + 1.0
        });
        let hurdle = h.on.is_none()
            && hurdles.iter().filter(|x| !x.down).any(|x| {
                let lat = (pos - x.pos).dot(normal(x.tan)) + (x.lo + x.hi) * 0.5;
                (x.s - here).rem_euclid(track.len) < lead && lat > x.lo - 1.5 && lat < x.hi + 1.5
            });
        if cow || hurdle {
            h.ctl.jump = true;
        }
    }
}

fn horse_physics(
    mut commands: Commands,
    time: Res<Time>,
    track: Res<Track>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut q: Query<(Entity, &mut Horse)>,
    mut uses: ResMut<crate::items::ItemUses>,
    auto: Res<AutoPlay>,
    mut sfx: ResMut<SfxQueue>,
) {
    let dt = time.delta_secs().min(0.05);
    let n = track.n() as i32;
    let mut rng = rand::thread_rng();
    let mut finished_count = q.iter().filter(|(_, h)| h.finished.is_some()).count();
    for (e, mut h) in &mut q {
        let h = &mut *h;
        let st = h.stats;
        let ctl = h.ctl;
        h.kick_now = false;
        h.kick_anim = (h.kick_anim - dt / 0.85).max(0.0);
        h.shoot_anim = (h.shoot_anim - dt * 1.8).max(0.0);
        h.fire_now = false;
        h.poop_now = false;
        if race.started {
            h.gun_cd = (h.gun_cd - dt).max(0.0);
        }
        if race.started && h.fall_t <= 0.0 && ctl.shoot {
            if h.gun_cd <= 0.0 && h.trap_t <= 0.0 {
                h.gun_cd = reload_time(st.weapon);
                h.fire_now = true;
                h.shoot_anim = 1.0;
                if h.human {
                    shake.add(h.slot, 0.5);
                }
            } else if h.human && h.gun_cd > 0.0 {
                callout.say_to(h.slot, 
                    pick(&["still reloading (it's a flintlock)", "*pours powder* *tamps* *tamps*", "patience, it's 1780"]),
                    WHITE,
                    0.8,
                );
            }
        }
        // ---- launch: rev up during the countdown, be in the window at GO
        if !race.started {
            if race.countdown < 3.6 {
                let gas = if h.human && !auto.0 { ctl.throttle > 0.0 } else { h.rev < h.rev_aim };
                h.rev = (h.rev + if gas { 0.75 } else { -0.6 } * dt).clamp(0.0, 1.0);
            }
            h.launched = false;
        } else if !h.launched {
            h.launched = true;
            let (msg, col) = if h.rev > LAUNCH.1 {
                ("TOO MUCH! still up on two legs", RED)
            } else if h.rev < LAUNCH.0 {
                h.rev = 0.0;
                ("", WHITE)
            } else {
                h.rev = 0.0;
                h.speed = 0.8 * st.top_speed * PACE * race.pace();
                ("PERFECT LAUNCH!", GOLD)
            };
            if h.human && !msg.is_empty() {
                callout.say_to(h.slot, msg, col, 1.4);
            }
            if h.speed > 1.0 {
                sfx.0.push((Sfx::Thud, h.pos));
                slam(&mut commands, &fx, &ma, h.pos);
                shake.add(h.slot, 0.8);
            }
            if auto_log() {
                println!("[horse] launch {}: rev={:.2} {}", h.name, h.rev, if msg.is_empty() { "ordinary start" } else { msg });
            }
        } else {
            h.rev = (h.rev - 1.6 * dt).max(0.0);
        }
        if !race.started {
            continue;
        }
        let dancing = h.dance_t > 0.0;
        for t in [
            &mut h.spur_t,
            &mut h.spur_cd,
            &mut h.fart_t,
            &mut h.pad_t,
            &mut h.rocket_t,
            &mut h.blind_t,
            &mut h.trap_t,
            &mut h.invuln_t,
            &mut h.hit_cd,
            &mut h.wall_cd,
            &mut h.jump_t,
            &mut h.lep_t,
            &mut h.buffalo_t,
            &mut h.buffalo_cd,
            &mut h.kick_cd,
            &mut h.flies_t,
            &mut h.spin_t,
            &mut h.drunk_t,
            &mut h.mule_t,
            &mut h.launch_t,
            &mut h.panic_t,
            &mut h.wings_t,
            &mut h.gold_t,
            &mut h.dance_t,
            &mut h.bumped_t,
            &mut h.mercy_t,
        ] {
            *t = (*t - dt).max(0.0);
        }
        if dancing && h.dance_t <= 0.0 && h.finished.is_none() && h.fall_t <= 0.0 {
            let full = h.style >= STYLE_MAX;
            h.style = (h.style + 1).min(STYLE_MAX);
            if h.human {
                callout.say_to(h.slot, if full { "MAXIMUM STYLE".into() } else { format!("STYLE +1!  (+{:.0}% cash)", h.style as f32 * STYLE_CASH * 100.0) }, GOLD, 1.8);
            }
        }
        // exhaust pipes: boosts run on a bit; training wheels: hits wear off sooner
        if h.pad_t > 0.0 {
            h.pad_t += 0.08 * h.stats.rig[RIG_PIPES] as f32 * dt;
        }
        h.trap_t = (h.trap_t - 0.2 * h.stats.rig[RIG_WHEELS] as f32 * dt).max(0.0);
        // Cloud Nine: wings out the whole race
        if race.cloud && h.eliminated.is_none() {
            h.wings_t = h.wings_t.max(3.0);
        }
        // Leprechaun is a catch-up ride, not a win button: in the top 3 it starts winding down.
        if h.lep_t > LEP_TOP3_GRACE && h.place <= 3 {
            h.lep_t = LEP_TOP3_GRACE;
            h.invuln_t = h.invuln_t.min(LEP_TOP3_GRACE);
            if h.human {
                callout.say_to(h.slot, "the leprechaun is getting tired...", GREEN, 1.2);
            }
        }

        if h.fall_t > 0.0 {
            h.fall_t -= dt;
            h.speed *= (1.0 - 2.5 * dt).max(0.0);
            if h.fall_t <= 0.0 {
                h.fall_t = 0.0;
                // (deathmatch: getting knocked down doesn't heal you)
                if !race.deathmatch {
                    h.health = st.max_health * 0.6;
                }
                reset_to_track(h, &track);
                if h.human {
                    callout.say_to(h.slot, "back on the horse! (literally)", WHITE, 1.2);
                }
            }
        } else {
            if ctl.reset {
                if h.human && !race.deathmatch { reset_to_last(h, &track) } else { reset_to_track(h, &track) }
            }
            h.energy = (h.energy + st.energy_regen * dt).min(st.max_energy);
            if !race.deathmatch {
                h.health = (h.health + st.health_regen * dt).min(st.max_health);
            }

            // ---- jump (see leaps)
            if ctl.jump && h.jump_t <= 0.0 && h.trap_t <= 0.0 {
                h.jump_t = JUMP_TIME;
            }
            // ---- trampoline: hit it at a gallop and it fires you up onto the sky road
            if h.on.is_none() && h.launch_t <= 0.0 && h.deck <= 0.0 {
                for (bi, br) in track.branches.iter().enumerate().filter(|(_, b)| b.kind == Shortcut::SkyRoad) {
                    let (tp, _) = track.trampoline(br);
                    if h.pos.distance(tp) > 3.4 || h.air() > 2.5 {
                        continue;
                    }
                    if h.jump_t > 0.0 || h.human && h.can_leap() {
                        h.jump_t = 0.0;
                        h.launch_t = LAUNCH_TIME;
                        h.launch_dur = LAUNCH_TIME;
                        h.launch_peak = LAUNCH_PEAK;
                        h.launch_base = 0.0;
                        h.on = Some(bi);
                        h.bidx = 0;
                        h.bridge_done = false;
                        if auto_log() {
                            println!("[horse] {} took the {}", h.name, br.kind.name());
                        }
                        if h.human {
                            shake.add(h.slot, 0.6);
                            callout.say_to(h.slot, "BOING!!  SKY ROAD: stay off the edges", GOLD, 2.0);
                        } else {
                            feed.push(format!("{} hit the trampoline. BOING.", h.name));
                        }
                    } else if h.human && h.out_warn_t <= 0.0 {
                        h.out_warn_t = 2.0;
                        callout.say_to(h.slot, "too slow for the trampoline", GOLD, 1.0);
                    }
                }
            }

            // ---- dancing on the saddle: for no reason
            let aloft = h.launch_t > 0.0 || h.flying();
            if h.dance_t <= 0.0 && !aloft {
                h.trick = 0;
            }
            if ctl.dance && h.dance_t <= 0.0 && aloft {
                h.trick = h.trick % TRICKS + 1;
                h.dance_t = TRICK_TIME;
                if h.human {
                    callout.say_to(h.slot, ["HANDSTAND!!", "SUPERCOWBOY!!"][h.trick as usize - 1], GOLD, 1.0);
                }
            } else if h.trick > 0 && h.dance_t > 0.0 && !aloft {
                h.dance_t = 0.0;
                if h.human {
                    callout.say_to(h.slot, "landed on your face. no style.", WHITE, 1.1);
                }
            } else if ctl.dance && h.dance_t <= 0.0 {
                h.dance_t = DANCE_TIME;
                if h.human {
                    callout.say_to(h.slot, pick(&["DANCE BREAK", "hips don't neigh", "this is not helping", "the horse is embarrassed"]), GOLD, 1.2);
                }
            }
            if h.dance_t > 0.0 && (ctl.shoot || ctl.spur || ctl.kick || ctl.nitrous || h.trap_t > 0.0 || h.spin_t > 0.0) {
                h.dance_t = 0.0;
                if h.human {
                    callout.say_to(h.slot, "dance interrupted. no style.", WHITE, 0.9);
                }
            }

            // ---- spurs: a bank of charges that refill one at a time; no harm to the horse.
            if h.spur_n < st.spur_max && h.spur_cd <= 0.0 {
                h.spur_n += 1;
                if h.spur_n < st.spur_max {
                    h.spur_cd = st.spur_cooldown;
                } else if h.human {
                    callout.say_to(h.slot, if race.chariot { "WHIP ARM 100% RESTED  [V]" } else { "SPURS 100% CHARGED  [V]" }, GOLD, 1.1);
                }
            }
            // A short gap between kicks so a stack doesn't vanish on one key-mash frame.
            if ctl.spur && h.spur_n > 0 && h.spur_t < 1.15 {
                let chain = h.spur_t > 0.0;
                if h.spur_n == st.spur_max {
                    h.spur_cd = st.spur_cooldown;
                }
                h.spur_n -= 1;
                h.spur_t = 1.4;
                // (shakes off whatever was slowing you down)
                h.trap_t = 0.0;
                spur_fx(&mut commands, &fx, &ma, h.pos, h.heading);
                if h.human {
                    shake.add(h.slot, if chain { 0.4 } else { 0.25 });
                    if chain {
                        callout.say_to(h.slot, if race.chariot { pick(&["WHAP!", "MUSH! (wrong animal)", "*whip crack*", "FASTER, BEAUTIFUL HORSE"]) } else { pick(&["DOUBLE SPUR!", "YEEHAW YEEHAW!", "HYAH! HYAH!", "GIDDY UP AGAIN!"]) }, GOLD, 0.8);
                    }
                }
            }

            // ---- abilities
            if ctl.buffalo && st.form == FORM_NONE && h.human && h.out_warn_t <= 0.0 {
                h.out_warn_t = 2.0;
                callout.say_to(h.slot, if race.chariot { "no transforming. you are wearing a chariot" } else { "no transformation yet (the outfitter sells them)" }, GOLD, 1.6);
            }
            if ctl.buffalo && st.form != FORM_NONE && h.buffalo_cd <= 0.0 && h.fall_t <= 0.0 {
                h.buffalo_t = st.buffalo_time;
                h.buffalo_cd = st.buffalo_recharge;
                h.speed += 6.0 * PACE;
                debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 1.5), 14, 8.0);
                if h.human {
                    shake.add(h.slot, 0.8);
                    callout.say_to(h.slot, match st.form { FORM_RHINO => "RHINO MODE: HORN FIRST", FORM_TREX => "T-REX MODE: RAAAWR", FORM_MOOSE => "MOOSE MODE: ANTLERS OUT", FORM_TRAIN => "YOU ARE NOW A TRAIN", _ => "CAPE BUFFALO MODE: PLOW EVERYTHING" }, RED, 1.8);
                } else {
                    feed.push(format!("{} has become a {}. run.", h.name, FORM_NAMES[st.form as usize % FORM_NAMES.len()].to_uppercase()));
                }
            }
            if ctl.kick && st.kick_recharge > 0.0 && h.kick_cd <= 0.0 {
                h.kick_cd = st.kick_recharge;
                h.kick_now = true;
                h.kick_anim = 1.0;
                if h.human {
                    callout.say_to(h.slot, "MULE KICK!", GOLD, 1.0);
                }
            }

            // ---- items
            if ctl.use_item {
                if let Some(item) = h.item.take() {
                    // next one out of the saddle bag
                    h.item = h.item2.take();
                    if auto_log() {
                        println!("[horse] item used: {} {:?} place={}", h.name, item, h.place);
                    }
                    match item {
                        Item::BearTrap => {
                            let p = h.pos - fwd(h.heading) * (2.5 + st.scale);
                            let id = race.alloc_id();
                            spawn_trap(&mut commands, &fx, &ma, id, e, p);
                            if h.human {
                                callout.say_to(h.slot, "bear trap deployed (no bears were harmed)", WHITE, 1.0);
                            }
                        }
                        Item::BeanCan => eat(PickupKind::Beans, h, e, &mut commands, &fx, &ma, &mut callout, &mut shake),
                        Item::PoopBomb => {
                            h.poop_now = true;
                            h.kick_anim = 1.0;
                            if h.human {
                                callout.say_to(h.slot, pick(&["EXPLOSIVE POOP: LAUNCHED", "FIRE IN THE HOLE (literally)", "*plop* ...*fwoosh*"]), Color::srgb(0.8, 0.5, 0.2), 1.2);
                            }
                        }
                        Item::Leprechaun => {
                            h.lep_t = LEP_TIME;
                            h.invuln_t = h.invuln_t.max(LEP_TIME);
                            h.speed += 20.0 * PACE;
                            h.trap_t = 0.0;
                            if h.human {
                                shake.add(h.slot, 1.0);
                                callout.say_to(h.slot, "A DANCING LEPRECHAUN!! hold onto your hat (it drives now)", GREEN, 2.0);
                            } else {
                                feed.push(format!("{} summoned a dancing leprechaun. RUN.", h.name));
                            }
                        }
                        Item::GoldenCarrot => {
                            h.energy = st.max_energy;
                            h.health = (h.health + 40.0).min(st.max_health);
                            h.gold_t = GOLD_TIME;
                            h.invuln_t = h.invuln_t.max(GOLD_TIME);
                            h.trap_t = 0.0;
                            h.speed += 14.0 * PACE;
                            if h.human {
                                callout.say_to(h.slot, "SOLID GOLD HORSE! nothing can hurt you", GOLD, 1.8);
                                shake.add(h.slot, 0.7);
                            } else {
                                feed.push(format!("{} is made of GOLD now", h.name));
                            }
                        }
                        other => uses.0.push((e, other)),
                    }
                }
            }

            // ---- carrot on a stick (hold Shift): the horse chases it, burning energy fast.
            // (an empty bar ends the boost for good: the trickle of recharge used to keep it going forever
            // for as long as you held the button)
            if !ctl.nitrous {
                h.carrot_spent = false;
            }
            let can_start = !h.carrot_spent && (h.nitrous_on || h.energy >= CARROT_MIN);
            h.nitrous_on = ctl.nitrous && can_start && h.energy > 0.0 && h.trap_t <= 0.0 && h.spin_t <= 0.0;
            if h.nitrous_on {
                h.energy = (h.energy - CARROT_DRAIN * dt).max(0.0);
                if h.energy <= 0.0 {
                    h.carrot_spent = true;
                    h.nitrous_on = false;
                }
            }
        }

        // ---- speed
        let mut cap = st.top_speed * h.rubber;
        // Old Highway: smooth asphalt, a real top-speed gain to pay for the longer way round.
        if h.on.is_some_and(|bi| track.branches[bi].kind == Shortcut::Highway) {
            cap *= 1.55;
        }
        // Boosts, as shares of your own gallop. The best one counts in full and the rest only a little, so stacking
        // them doesn't triple your speed.
        let (mut best, mut rest) = (0.0f32, 0.0f32);
        for (on, k) in [
            (h.spur_t > 0.0, SPUR_BONUS * st.spur_power),
            // (the horse chases the carrot whether you ask it to or not, but only flat out with the gas down)
            (h.nitrous_on, st.carrot_power * if ctl.throttle > 0.0 { 1.0 } else { 0.5 } + if race.chariot && !race.deathmatch { ROCKET_BONUS } else { 0.0 }),
            (h.fart_t > 0.0, 0.4),
            (h.surge > 0.0, 0.3 + SURGE * h.surge),
            (h.rocket_t > 0.0, 0.9),
            (h.plowing(), 0.4),
            // (on Cloud Nine everybody has wings all race: no extra there)
            (h.flying(), if race.cloud { 0.15 } else { 0.6 }),
            (h.gold_t > 0.0, 0.55),
            (h.lep_t > 0.0, 0.8),
            (h.drunk_t > 0.0, 0.5),
        ] {
            if on {
                best = best.max(k);
                rest += k;
            }
        }
        // (boosters always count in full: hit one mid-boost and you go past your usual top)
        cap *= 1.0 + best + 0.2 * (rest - best) + if h.pad_t > 0.0 { 0.25 } else { 0.0 };
        // tucked into a slipstream: less air to push (the burst comes after ~1 s, see items.rs)
        if h.draft_t > 0.15 {
            cap *= 1.07;
        }
        if h.health < st.max_health * 0.25 {
            cap *= 0.9;
        }
        if h.mule_t > 0.0 {
            cap = cap.min(st.top_speed * 0.78);
        }
        // grass off the dirt: a lower top speed (and slower to pick up speed). Run onto it fast and you
        // ease down to that, not stop dead, so a well-timed corner cut can pay.
        cap *= 1.0 - OFFROAD_SLOW * h.offroad;
        cap *= PACE;
        cap *= race.pace();
        // Hit by a trap / kick / shot / poop: slowed hard for a moment, never fully stopped.
        let slowed = h.trap_t > 0.0;
        if slowed {
            cap *= 0.8;
        }
        // revved too high: stuck on the hind legs until it comes down
        if h.rev > 0.0 {
            cap = 0.0;
            h.speed = 0.0;
        }
        let boosting = h.drunk_t > 0.0 || h.gold_t > 0.0 || h.flying() || h.lep_t > 0.0 || h.spur_t > 0.0 || h.nitrous_on || h.fart_t > 0.0 || h.pad_t > 0.0 || h.rocket_t > 0.0;
        let throttle = if h.rocket_t > 0.0 || h.lep_t > 0.0 || (h.nitrous_on && ctl.throttle >= 0.0) { 1.0 } else { ctl.throttle };
        if h.fall_t <= 0.0 {
            if throttle > 0.0 {
                let target = cap * throttle;
                if h.speed < target {
                    // Hills change how fast you pick up speed, not your top speed:
                    // climbing is a slog, running downhill you fly up to speed.
                    let fh = fwd(h.heading);
                    let grade = if h.jump_t > 0.0 { 0.0 } else { (ground(h.pos + fh * 2.0) - ground(h.pos - fh * 2.0)) / 4.0 };
                    let hill = (1.0 - grade * 6.0).clamp(0.3, 2.2);
                    let grass = 1.0 - 0.4 * h.offroad.min(1.0);
                    h.speed += grass * st.accel * PACE * if h.spur_t > 0.0 || h.surge > 0.0 { 8.0 } else if boosting { 3.0 } else if h.mercy_t > MERCY - 4.0 { 2.2 } else { 1.0 } * hill * dt;
                    h.speed = h.speed.min(target);
                } else if h.launch_t <= 0.0 || h.on.is_some() {
                    // momentum: what a boost gave you bleeds away slowly, over several seconds (slower still in a well-handled drift)
                    let keep = if h.drifting { 1.0 - 0.3 - 0.5 * ((st.handling - 1.8) / 2.4 + st.drift_grip).clamp(0.0, 1.0) } else { 1.0 };
                    let fast = slowed || h.mule_t > 0.0 || h.speed > COAST * st.top_speed * PACE * race.pace();
                    let drop = if fast { 18.0 } else if h.offroad > 0.3 { GRASS_DECEL } else { (0.6 + 0.12 * (h.speed - target)) * keep };
                    h.speed = (h.speed - drop * dt).max(target);
                }
            } else if throttle < 0.0 {
                h.speed = (h.speed - BRAKE_DECEL * dt).max(-6.0);
            } else {
                let s = h.speed.signum();
                h.speed = (h.speed.abs() - 8.0 * dt).max(0.0) * s;
            }


            // ---- steering
            let mut turn = turn_rate(st.handling, h.speed, h.drifting, race.pace());
            if h.rocket_t > 0.0 {
                turn *= 0.65;
            }
            if h.plowing() {
                turn *= 0.8;
            }
            // ---- drift: hold to slide, release for a mini-boost scaled by drift time
            let can_drift = ctl.drift && h.speed > 18.0 && h.trap_t <= 0.0 && h.rocket_t <= 0.0;
            if can_drift && !h.drifting && ctl.steer != 0.0 {
                h.drifting = true;
                h.drift_dir = ctl.steer.signum();
                h.drift_t = 0.0;
            }
            if h.drifting && !can_drift {
                h.drifting = false;
                // Mario Kart style: the longer you hold, the bigger the tier (blue, orange, purple).
                let tier = drift_tier(h.drift_t);
                if tier > 0 && h.trap_t <= 0.0 {
                    let (kick, pad, msg) = match tier {
                        1 => (9.0, 0.8, "DIRT DRIFT BOOST"),
                        2 => (14.0, 1.25, "ROCK DRIFT BOOST!"),
                        _ => (20.0, 1.8, "LAVA DRIFT BOOST!! (hooves on fire)"),
                    };
                    // a kick past what you could otherwise do, but tapping it can't pile up for ever
                    h.speed = h.speed.max((h.speed + kick * PACE).min(cap + 0.6 * kick * PACE));
                    h.pad_t = h.pad_t.max(pad);
                    if h.human {
                        shake.add(h.slot, 0.2 + 0.2 * tier as f32);
                        callout.say_to(h.slot, msg, drift_color(tier), 0.9);
                    }
                }
                h.drift_t = 0.0;
            }
            // drift quality comes from handling: 0 = a barge (wide, loose, scrubs speed), 1 = on rails
            let dq = ((st.handling - 1.8) / 2.4 + st.drift_grip).clamp(0.0, 1.0);
            let steer = if h.drifting {
                h.drift_t += dt * st.drift_charge.max(0.5);
                // good handling carries its speed through the slide
                h.speed -= (0.5 + 6.0 * (1.0 - dq).powf(1.5)) * dt;
                // Steer into the drift to pivot hard (tight hairpins); counter-steer to widen it.
                turn *= (0.95 + 1.0 * dq) * if race.chariot { CHARIOT_SLIDE } else { 1.0 };
                (h.drift_dir * (0.18 + 0.35 * dq) + ctl.steer * (0.6 + 0.3 * dq)).clamp(-1.5, 1.5)
            } else {
                ctl.steer
            };
            let dir = if h.speed >= 0.0 { 1.0 } else { -1.0 };
            let grip = ((h.speed.abs() + 2.0) / 8.0).min(1.0);
            h.heading -= steer * turn * dt * dir * grip;
        }

        // Leprechaun: on rails. It knows the way (it's magic). (So does a transformed horse: it just charges.)
        if (h.lep_t > 0.0 || h.plowing() && h.on.is_none()) && h.fall_t <= 0.0 {
            let (al, _) = track.project(h.pos, h.idx);
            let (p, _) = track.point_at(track.cum[h.idx] + al + 12.0 + h.speed.abs() * 0.15);
            let want = heading_of(p - h.pos);
            h.heading += wrap(want - h.heading) * (10.0 * dt).min(1.0);
            h.move_h = h.heading;
            h.drifting = false;
        }
        // Travel direction chases the facing direction: instantly with grip, lazily mid-drift.
        // poor handling: the slide hangs on longer and swings wider before the hooves bite
        let dq = ((st.handling - 1.8) / 2.4 + st.drift_grip).clamp(0.0, 1.0);
        // a knock from a rival turns you a bit (see twist); the hooves grip and stop it
        h.heading += h.yaw * dt;
        h.yaw *= (-YAW_GRIP * dt).exp();
        if h.yaw.abs() < 0.02 {
            h.yaw = 0.0;
        }
        let grip_rate = if h.drifting { (1.1 + 2.2 * dq) * if race.chariot { 0.75 } else { 1.0 } } else { 14.0 };
        let slip = wrap(h.heading - h.move_h);
        h.move_h += slip * (grip_rate * dt).min(1.0);
        let max_slip = if h.drifting { 1.0 - 0.3 * dq } else { 0.7 };
        let slip = wrap(h.heading - h.move_h).clamp(-max_slip, max_slip);
        h.move_h = h.heading - slip;
        let f = fwd(h.move_h);
        let was = h.pos;
        h.pos += f * h.speed * dt;
        // being bumped: slide sideways, bleeding it off
        let sh = h.shove;
        h.pos += sh * dt;
        h.shove *= (-3.5 * dt).exp();
        // a cliff stops you (crags, mountainsides): no riding up a wall
        let step = h.pos.distance(was);
        if step > 1e-3 && h.on.is_none() && h.air() < 0.5 && !h.flying() && h.offroad > 1.0 && ground(h.pos) - ground(was) > CLIFF * step {
            h.pos = was;
            h.speed *= (1.0 - 4.0 * dt).max(0.0);
            h.shove = Vec2::ZERO;
        }

        // ---- track (main loop or a shortcut)
        let mut contact: Option<(f32, f32, Vec2, Vec2)> = None; // (lat, lim, normal, tangent) of the path we're on
        let mut along_main = 0.0;
        let ni = if let Some(bi) = h.on {
            let br = &track.branches[bi];
            let k = br.nearest(h.pos, h.bidx);
            h.bidx = k;
            let (al, lat) = br.project(h.pos, k);
            let s_br = br.cum[k] + al;
            contact = Some((lat, br.half_w - 0.9 * st.scale, normal(br.tan[k]), br.tan[k]));
            if br.kind == Shortcut::SkyRoad {
                let f = ((s_br - br.cum[k]) / (br.cum[(k + 1).min(br.n() - 1)] - br.cum[k]).max(1e-3)).clamp(0.0, 1.0);
                let deck_y = br.elev[k] + (br.elev[(k + 1).min(br.n() - 1)] - br.elev[k]) * f;
                let target = (deck_y - ground(h.pos)).max(0.0);
                if h.launch_t > 0.0 {
                    // still in the air off the trampoline: home in on the road, land once the arc comes down to it
                    let x = 1.0 - h.launch_t / h.launch_dur.max(0.1);
                    let arc = h.launch_arc();
                    let pull = (5.0 * dt).min(1.0);
                    h.pos -= normal(br.tan[k]) * lat * pull;
                    let want = heading_of(br.tan[k]);
                    h.heading += wrap(want - h.heading) * pull;
                    h.move_h += wrap(want - h.move_h) * pull;
                    if x > 0.5 && arc <= target {
                        h.launch_t = 0.0;
                        h.deck = target;
                        if h.human {
                            shake.add(h.slot, 0.5);
                        }
                    } else {
                        h.deck = target.min(arc);
                    }
                } else if lat.abs() > br.half_w + 0.6 && h.fall_t <= 0.0 && !h.flying() {
                    // over the edge: a long way down
                    if auto_log() {
                        println!("[horse] {} fell off the SKY ROAD at {:.0}/{:.0} m", h.name, s_br, br.len);
                    }
                    h.on = None;
                    h.deck = 0.0;
                    if h.human {
                        shake.add(h.slot, 1.5);
                        callout.say_to(h.slot, "FELL OFF THE SKY ROAD", RED, 2.0);
                    } else {
                        feed.push(format!("{} fell off the sky road. the balloons did not help.", h.name));
                    }
                    debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 0.5), 16, 9.0);
                    knock_down(h, &mut race, &mut callout, &mut feed);
                } else {
                    h.deck = target;
                }
            }
            // the rickety bridge complains about big horses, but it holds
            if br.kind == Shortcut::GoatTrail && !h.bridge_done && s_br > br.len * 0.48 && h.fall_t <= 0.0 {
                h.bridge_done = true;
                if h.human && !h.flying() {
                    callout.say_to(h.slot, if h.plowing() { "the bridge did not enjoy that" } else { "bridge holds. (barely)" }, GOLD, 1.0);
                }
            }
            let ms = br.main_s(s_br, track.len);
            if k + 2 >= br.n() {
                // out the far end: back on the main track
                h.on = None;
                h.deck = 0.0;
                track.nearest(h.pos, track.cum.partition_point(|&c| c <= br.s_b).min(track.n() - 1))
            } else {
                along_main = 0.0;
                track.cum.partition_point(|&c| c <= ms).saturating_sub(1)
            }
        } else {
            track.nearest(h.pos, h.idx)
        };
        let delta = if race.deathmatch { 0 } else { ni as i32 - h.idx as i32 };
        if delta < -n / 2 {
            h.lap += 1;
            if h.human && h.lap < LAPS && h.lap > 0 {
                callout.say_to(h.slot, 
                    if h.lap == LAPS - 1 { "FINAL LAP! (spur responsibly)".to_string() } else { format!("LAP {} / {}", h.lap + 1, LAPS) },
                    WHITE,
                    1.5,
                );
            }
        } else if delta > n / 2 {
            h.lap -= 1;
        }
        if h.offroad <= 0.0 && h.fall_t <= 0.0 && h.launch_t <= 0.0 && !h.flying() {
            h.good = Some((ni, h.on, h.bidx, h.lap));
        }
        h.idx = ni;
        let (mut along, mut lat, mut lim, mut nn, mut tan_here) = {
            let (a, l) = track.project(h.pos, ni);
            (a, l, track.hw_s(track.cum[ni] + a) - 0.9 * st.scale, normal(track.tan[ni]), track.tan[ni])
        };
        if let (Some((bl, blim, bn, bt)), Some(_)) = (contact, h.on) {
            lat = bl;
            lim = blim;
            nn = bn;
            tan_here = bt;
            along = along_main;
        } else if lat.abs() > lim && h.fall_t <= 0.0 {
            // Off the edge into a shortcut mouth? Take it.
            let s_here = track.cum[ni] + along;
            if let Some(bi) = track.branch_mouth(s_here, lat.signum()) {
                let br = &track.branches[bi];
                // (the sky road is only reachable off the trampoline)
                if br.kind != Shortcut::SkyRoad && (s_here - br.s_a) > -6.0 && (s_here - br.s_a) < 2.0 * br.half_w + 34.0 {
                    h.on = Some(bi);
                    h.bidx = br.nearest(h.pos, 0);
                    if auto_log() {
                        println!("[horse] {} took the {}", h.name, br.kind.name());
                    }
                    h.bridge_done = false;
                    if h.human {
                        callout.say_to(h.slot, format!("{}: {}", br.kind.name(), br.kind.blurb()), GOLD, 2.2);
                    }
                    let (_, bl) = br.project(h.pos, h.bidx);
                    lat = bl;
                    lim = br.half_w - 0.9 * st.scale;
                    nn = normal(br.tan[h.bidx]);
                    tan_here = br.tan[h.bidx];
                }
            }
        }
        let _ = &tan_here;
        // ---- boulders: you go round them, one way or another
        if h.on.is_none() && h.lep_t <= 0.0 && h.fall_t <= 0.0 {
            for rock in &track.rocks {
                let d = h.pos - rock.pos;
                let reach = rock.r * 0.95 + 0.8 * st.scale;
                if d.length_squared() > reach * reach || h.air() > rock.r * 1.3 {
                    continue;
                }
                let out = d.normalize_or(nn);
                h.pos = rock.pos + out * reach;
                let into = -fwd(h.move_h).dot(out) * h.speed.signum();
                if into > 0.0 {
                    let side = normal(out);
                    let along = side * if fwd(h.move_h).dot(side) >= 0.0 { 1.0 } else { -1.0 };
                    let th = heading_of(along + out * 0.2);
                    h.heading = th;
                    h.move_h = th;
                    h.drifting = false;
                    if into > 0.35 && h.speed > 12.0 {
                        h.speed *= 1.0 - 0.7 * into;
                        sfx.0.push((Sfx::Thud, h.pos));
                        debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 0.8), 8, 6.0);
                        if h.human {
                            shake.add(h.slot, 1.0 * into);
                            callout.say_to(h.slot, pick(&["the rock won", "ROCK: 1. HORSE: 0.", "that rock has been there for 10,000 years"]), RED, 1.0);
                        }
                    }
                }
            }
        }
        // ---- big-air ramp: boosters all the way up, then off the lip and a long, long way through the air
        if let (None, Some((s0, rlen))) = (h.on, track.ramp) {
            let s_here = track.cum[ni] + along;
            let rh = track.ramp_h(s_here);
            let on_run = s_here > s0 - track.run && s_here < s0 + rlen && lat.abs() < track.hw_s(s_here) + 1.0 && h.launch_t <= 0.0 && h.fall_t <= 0.0;
            if on_run && h.surge <= 0.0 && h.human {
                callout.say_to(h.slot, pick(&["OH NO. SO MANY BOOSTERS", "HOLD ON TO YOUR HAT", "THIS CAN'T BE LEGAL"]), GOLD, 1.6);
            }
            h.surge = if on_run { ((s_here - s0 + track.run) / (track.run + rlen)).clamp(0.01, 1.0) } else { 0.0 };
            if on_run {
                h.pad_t = h.pad_t.max(0.35);
                if h.human {
                    shake.add(h.slot, 0.9 * h.surge * dt * 5.0);
                }
            }
            if h.launch_t <= 0.0 {
                if rh > 0.0 && lat.abs() < track.hw_s(s_here) + 1.0 {
                    h.deck = rh;
                    h.pad_t = h.pad_t.max(0.35);
                    if s_here > s0 + rlen - 2.0 && h.speed > 5.0 && h.fall_t <= 0.0 {
                        let sp = h.speed.max(0.0);
                        // long, but not off the end of the straight
                        h.launch_dur = (1.2 + sp / 20.0).min(5.5).min(track.flight / sp.max(1.0));
                        h.launch_peak = (4.0 + sp * 0.35).min(42.0);
                        h.launch_base = rh;
                        h.launch_t = h.launch_dur;
                        h.deck = 0.0;
                        if auto_log() {
                            println!("[horse] big air: {} speed={:.1} flight={:.1}s (~{:.0} m)", h.name, sp, h.launch_dur, sp * h.launch_dur);
                        }
                        if h.human {
                            shake.add(h.slot, 0.8);
                            callout.say_to(h.slot, pick(&["BIG AIR!!", "YEEEEEHAAAAW", "the horse is flying. the horse did not consent.", "SEND IT"]), GOLD, 1.8);
                        }
                    }
                } else {
                    h.deck = 0.0;
                }
            }
            // wiped out on the ramp: back to the run-up, so you can get the speed again
            if h.fall_t > 0.0 && s_here > s0 - 10.0 && s_here < s0 + rlen {
                let back = s0 - track.run.clamp(50.0, 140.0);
                let (p, t) = track.point_at(back);
                h.pos = p;
                h.heading = heading_of(t);
                h.move_h = h.heading;
                h.speed = 0.0;
                h.deck = 0.0;
                h.launch_t = 0.0;
                h.idx = track.cum.partition_point(|&c| c <= back).saturating_sub(1);
                if h.human {
                    callout.say_to(h.slot, "back to the run-up. GET SOME SPEED THIS TIME", GOLD, 1.8);
                }
            }
        }
        if race.deathmatch {
            // ---- the arena: go where you like, the fence turns you back
            h.offroad = 0.0;
            let d = h.pos.length();
            let lim = ARENA_R - 1.5;
            if d > lim {
                let out = h.pos / d;
                h.pos = out * lim;
                let v = fwd(h.move_h) * h.speed.signum();
                if v.dot(out) > 0.0 {
                    let along = v - out * v.dot(out);
                    let th = heading_of(if along.length() > 0.15 { along - out * 0.2 } else { -out });
                    h.heading += wrap(th - h.heading) * (6.0 * dt).min(1.0);
                    h.move_h += wrap(th - h.move_h) * (6.0 * dt).min(1.0);
                    h.speed *= (1.0 - 1.2 * dt).max(0.0);
                }
            }
        } else if h.on.is_none() {
            // ---- open course: no fence, go wherever you like. Past the dirt edge you're on the grass, which
            // slows you (see `offroad` in the speed section); out past the run-off (or into the woods in the
            // twisty bits) it's deep rough, slower again, so cutting across the infield doesn't pay.
            let out = lat.abs() - lim;
            let s_here = track.cum[h.idx];
            let deep = ((out - track.runoff(s_here)) / 25.0).clamp(0.0, 1.0);
            // flying: the grass can't touch you (except on Cloud Nine)
            h.offroad = if h.flying() && !race.cloud { 0.0 } else { (out / 3.0).clamp(0.0, 1.0) + DEEP_ROUGH * deep };
            h.out_warn_t -= dt;
            if h.offroad > 0.5 && h.finished.is_none() {
                h.grass_t += dt;
            }
            // the only walls are real ones: inside a tunnel, and the edge of the world
            let walled = track.tunnel.iter().any(|&(a, b)| s_here > a - 5.0 && s_here < b + 5.0);
            let hard = if walled { lim + track.runoff(s_here) } else { f32::MAX };
            if h.pos.length() > WORLD_EDGE {
                h.pos = h.pos.normalize() * WORLD_EDGE;
                h.speed *= (1.0 - 3.0 * dt).max(0.0);
            }
            if lat.abs() > hard {
                h.pos -= nn * (lat - lat.signum() * hard);
                // (slower, never stuck: it points you back at the road, and you can always trot)
                if h.speed > 0.5 * h.stats.top_speed * PACE {
                    h.speed *= (1.0 - 3.0 * dt).max(0.0);
                }
                let th = heading_of(tan_here - nn * lat.signum() * 0.6);
                h.heading += wrap(th - h.heading) * (3.0 * dt).min(1.0);
                h.move_h += wrap(th - h.move_h) * (3.0 * dt).min(1.0);
                if h.human && h.out_warn_t <= 0.0 {
                    h.out_warn_t = 4.0;
                    callout.say_to(h.slot, pick(&["WRONG FIELD, PARTNER", "the race is THAT way", "you're grazing. RACE."]), RED, 1.2);
                }
            }
            // never turned round for you: just told how to get back
            if h.human && h.out_warn_t <= 0.0 && h.finished.is_none() && h.fall_t <= 0.0 {
                let backwards = fwd(h.heading).dot(tan_here) < -0.4 && h.speed.abs() > 3.0;
                if backwards || deep > 0.9 {
                    h.out_warn_t = 4.0;
                    callout.say_to(h.slot, if backwards { "WRONG WAY  -  [R] to reset" } else { "lost?  [R] puts you back on the road" }, RED, 1.6);
                }
            }
            if h.human && h.offroad > 0.5 && h.speed > 12.0 {
                shake.add(h.slot, 0.25 * dt);
                if rng.gen::<f32>() < dt * 3.0 {
                    debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 0.4), 2, 3.0);
                }
            }
        } else {
            // ---- shortcut trails: open edges too. Off the trail is rough scrub (slower), and a few
            // metres out the trail's edge posts turn you back. No crash damage: the grass is the price.
            let out = lat.abs() - lim;
            h.offroad = if h.flying() { 0.0 } else { (out / 2.0).clamp(0.0, 1.0) };
            let hard = lim + 5.0;
            if lat.abs() > hard {
                // (the posts stop you; they don't steer you)
                h.pos -= nn * (lat - lat.signum() * hard);
                h.speed *= (1.0 - 3.0 * dt).max(0.0);
            }
            if h.human && h.offroad > 0.5 && h.speed > 12.0 {
                shake.add(h.slot, 0.25 * dt);
            }
        }
        // Heads-up for upcoming shortcuts.
        if h.human && h.on.is_none() {
            let s_here = track.cum[ni];
            for (bi, br) in track.branches.iter().enumerate() {
                let d = br.s_a - s_here;
                if (60.0..170.0).contains(&d) && h.warned != (h.lap, bi as i32) {
                    h.warned = (h.lap, bi as i32);
                    let dir = if br.side > 0.0 { "LEFT" } else { "RIGHT" };
                    callout.say_to(h.slot, format!("{} AHEAD ON THE {}: {}", br.kind.name(), dir, br.kind.blurb()), GOLD, 2.2);
                }
            }
        }
        h.progress = match h.on {
            Some(bi) => {
                let br = &track.branches[bi];
                h.lap as f32 * track.len + br.main_s(br.cum[h.bidx] + br.project(h.pos, h.bidx).0, track.len)
            }
            None => h.lap as f32 * track.len + track.cum[ni] + along,
        };
        // Critic: time every horse over each shortcut's stretch, by whichever way it went.
        if auto_log() && race.started {
            let s_lap = h.progress.rem_euclid(track.len);
            match h.seg {
                None => {
                    for (bi, br) in track.branches.iter().enumerate() {
                        // (sky road riders are already on it before the mouth: they launch off the trampoline)
                        let w0 = if br.kind == Shortcut::SkyRoad { 30.0 } else { 8.0 };
                        if (h.on.is_none() || h.on == Some(bi)) && (br.s_a - w0..br.s_a + 1.0).contains(&s_lap) {
                            h.seg = Some((bi, race.time, h.on == Some(bi)));
                        }
                    }
                }
                Some((bi, t0, via)) => {
                    let br = &track.branches[bi];
                    let via = via || h.on == Some(bi);
                    h.seg = Some((bi, t0, via));
                    if h.on.is_none() && s_lap >= br.s_b - 1.0 && s_lap < br.s_b + 30.0 {
                        h.seg = None;
                        let way = if via { "shortcut" } else { "main" };
                        println!("[horse] segment {} via={} t={:.2} top={:.1} skill={:.1} human={}", br.kind.name(), way, race.time - t0, st.top_speed, st.ai_skill, h.human);
                    } else if race.time - t0 > 60.0 || s_lap < br.s_a - 10.0 {
                        h.seg = None;
                    }
                }
            }
        }

        if h.finished.is_none() && h.lap >= LAPS && !race.deathmatch && h.eliminated.is_none() {
            h.finished = Some(race.time);
            finished_count += 1;
            if h.human {
                let msg = match finished_count {
                    1 => "1st!!! glue factory: postponed",
                    2 => "2nd! a respectable amount of horse",
                    3 => "3rd! bronze is just brown gold",
                    6 => "last... the glue factory called",
                    _ => "finished! the horse would like to sit down",
                };
                callout.say_to(h.slot, format!("FINISH - {msg}"), GOLD, 4.0);
            } else {
                feed.push(format!("{} finished {}", h.name, ordinal(finished_count)));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn eat(
    kind: PickupKind,
    h: &mut Horse,
    e: Entity,
    commands: &mut Commands,
    fx: &FxAssets,
    ma: &ModelAssets,
    callout: &mut Callout,
    shake: &mut CamShake,
) {
    let p = h.human;
    match kind {
        PickupKind::Beans => {
            h.fart_t = 1.2;
            h.speed += 14.0 * PACE * h.stats.fart_scale;
            let at = h.pos - fwd(h.heading) * 3.0;
            spawn_cloud(commands, fx, ma, e, at, 4.5 * h.stats.fart_scale, 5.0, 2.8);
            if p {
                shake.add(h.slot, 0.6);
                callout.say_to(h.slot, pick(&["BEAN BLAST!  *pfffrrrrrt*", "FART-ASSISTED ACCELERATION", "beans beans the magical fruit"]), GREEN, 1.3);
            }
        }

        PickupKind::Carrot => {
            h.energy = h.stats.max_energy;
            // (still holding the button? straight back to it)
            h.carrot_spent = false;
            h.health = (h.health + 20.0).min(h.stats.max_health);
        }
        _ => {}
    }
}

fn horse_collisions(
    mut commands: Commands,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut q: Query<(Entity, &mut Horse)>,
) {
    // Mule kicks
    let kickers: Vec<(Entity, Vec2, f32, f32, String, bool)> = q
        .iter()
        .filter(|(_, h)| h.kick_now)
        .map(|(e, h)| (e, h.pos, h.heading, h.progress, h.name.clone(), h.human))
        .collect();
    let dm = race.deathmatch;
    for (ke, kp, kh, kprog, kname, kplayer) in &kickers {
        // how far behind the kicker a horse is
        let behind = |h: &Horse| if dm { -crate::items::lead_in_arena(*kp, *kh, h.pos) } else { kprog - h.progress };
        // a kick lands on one horse: the nearest one right behind you
        let victim = q.iter().filter(|(_, h)| { let g = behind(h); g > 0.5 && g < 12.0 && h.pos.distance(*kp) < 12.0 && h.fall_t <= 0.0 && !h.safe() }).min_by(|a, b| a.1.pos.distance(*kp).total_cmp(&b.1.pos.distance(*kp))).map(|(e, _)| e);
        for (ve, mut h) in &mut q {
            let gap = behind(&h);
            // everyone else back there gets the shock wave
            if Some(ve) != victim && ve != *ke && gap > 0.5 && gap < 12.0 && h.pos.distance(*kp) < 12.0 && h.fall_t <= 0.0 && !h.safe() {
                h.speed *= 0.82;
                h.tag_hit(Some(*ke));
                if h.human {
                    shake.add(h.slot, 0.7);
                }
            }
            if Some(ve) == victim && gap > 0.5 && gap < 12.0 && h.pos.distance(*kp) < 12.0 && h.fall_t <= 0.0 {
                h.speed *= 0.45;
                h.trap_t = 0.8;
                h.tag_hit(Some(*ke));
                h.health -= 12.0 * h.stats.armor[1];
                debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 2.0), 8, 9.0);
                if h.human {
                    shake.add(h.slot, 1.0);
                    callout.say_to(h.slot, format!("{kname} MULE KICKED YOU"), RED, 1.5);
                } else if *kplayer {
                    feed.push(format!("{kname} kicked {} into next week", h.name));
                }
                if h.health <= 0.0 {
                    knock_down(&mut h, &mut race, &mut callout, &mut feed);
                }
            }
        }
    }

    // Bumping + buffalo plowing
    let mut combos = q.iter_combinations_mut();
    while let Some([(ea, mut a), (eb, mut b)]) = combos.fetch_next() {
        // a pegasus flies over the pack: it can't bump or plow anyone, and nobody can touch it
        // (and horses up on the sky road don't bump the ones underneath it)
        // (on Cloud Nine everyone flies, so flyers bump each other there)
        if a.fall_t > 0.0 || b.fall_t > 0.0 || ((a.flying() || b.flying()) && !race.cloud) || (a.air() - b.air()).abs() > 2.5 {
            continue;
        }
        // Each horse is two circles, chest and rump, so a long horse is solid along its whole body.
        let ra = 0.8 * a.stats.scale * if a.plowing() { 1.95 } else if a.lep_t > 0.0 { 1.6 } else { 1.0 };
        let rb = 0.8 * b.stats.scale * if b.plowing() { 1.95 } else if b.lep_t > 0.0 { 1.6 } else { 1.0 };
        let (fa, fb) = (fwd(a.heading) * 0.95 * a.stats.scale, fwd(b.heading) * 0.95 * b.stats.scale);
        let mut best: Option<(Vec2, f32, usize, usize, Vec2)> = None;
        // (and in a chariot race the chariot is a third one)
        let tail = if race.chariot { 3.6 } else { 1.0 };
        for (ia, ca) in [a.pos + fa, a.pos - fa, a.pos - fa * tail].into_iter().enumerate() {
            for (ib, cb) in [b.pos + fb, b.pos - fb, b.pos - fb * tail].into_iter().enumerate() {
                let d = cb - ca;
                let dist = d.length();
                let ov = ra + rb - dist;
                if ov > 0.0 && dist > 1e-4 && best.map_or(true, |(_, o, ..)| ov > o) {
                    best = Some((d / dist, ov, ia, ib, (ca + cb) * 0.5));
                }
            }
        }
        let Some((nrm, overlap, ia, ib, at)) = best else { continue };
        // Bump: an impulse from how fast you're closing on them, shared between the two. Hit a slow horse
        // at speed and it gets sent sideways (onto the grass, into a sign) and hurt; same speed, a nudge.
        let va = fwd(a.move_h) * a.speed + a.shove;
        let vb = fwd(b.move_h) * b.speed + b.shove;
        let closing = (va - vb).dot(nrm);
        if closing > 0.5 && (a.hit_cd <= 0.0 || b.hit_cd <= 0.0) {
            let (ma_, mb_) = (a.stats.scale, b.stats.scale);
            // a jousting pole makes your side of the bump count for more
            let j = closing * 1.25;
            let (ka, kb) = (1.0 + 0.3 * a.stats.joust as f32, 1.0 + 0.3 * b.stats.joust as f32);
            b.shove += nrm * j * ka * ma_ / (ma_ + mb_);
            a.shove -= nrm * j * kb * mb_ / (ma_ + mb_);
            // ... and twists them (see TRACTION): your nose into their back end, off-centre, swings it right out
            twist(&mut a, -nrm * j * kb * mb_ / (ma_ + mb_), at, ia, ib);
            twist(&mut b, nrm * j * ka * ma_ / (ma_ + mb_), at, ib, ia);
            // the one shoved harder (the lighter one, or whoever got rammed) remembers who did it: a bump
            // itself does no damage and scores nothing, but run them into a sign and that crash is yours
            // (whoever was moving into the other is the one doing the shoving)
            let a_hurt = -vb.dot(nrm) > va.dot(nrm);
            let (hitter_e, victim) = if a_hurt { (eb, &mut a) } else { (ea, &mut b) };
            if j > 6.0 {
                victim.bumped_by = Some(hitter_e);
                victim.bumped_t = 2.5;
                if victim.human && j > 12.0 {
                    shake.add(victim.slot, 0.5);
                    callout.say_to(victim.slot, pick(&["SHOVED", "rubbin's racin'", "that was a bump. that was intentional."]), RED, 0.9);
                }
            }
        }
        let (ab, bb) = (a.plowing() || a.lep_t > 0.0, b.plowing() || b.lep_t > 0.0);
        if ab != bb {
            let (plow, victim, pe) = if ab { (&mut a, &mut b, ea) } else { (&mut b, &mut a, eb) };
            if victim.hit_cd <= 0.0 && victim.invuln_t <= 0.0 && !victim.safe() {
                victim.hit_cd = 1.5;
                victim.speed *= 0.5;
                victim.trap_t = 0.7;
                victim.tag_hit(Some(pe));
                let side = if ab { nrm } else { -nrm };
                victim.pos += side * 3.5;
                if plow.plowing() {
                    // sent flying: up, sideways, and some way down the road
                    victim.health -= 30.0 * victim.stats.armor[1];
                    victim.shove += side * PLOW_TOSS + fwd(plow.heading) * 0.4 * PLOW_TOSS;
                    victim.jump_t = JUMP_TIME;
                    victim.bumped_by = Some(pe);
                    victim.bumped_t = 2.5;
                } else {
                    victim.health -= 15.0 * victim.stats.armor[1];
                }
                debris_burst(&mut commands, &fx, &ma, gv3(victim.pos, 2.0), 12, 10.0);
                if victim.human {
                    shake.add(victim.slot, 1.2);
                    callout.say_to(victim.slot, format!("PLOWED by {} ({})", plow.name, if plow.lep_t > 0.0 { "a leprechaun" } else { "a buffalo" }), RED, 1.5);
                } else if plow.human {
                    shake.add(plow.slot, 0.5);
                    callout.say_to(plow.slot, pick(&["PLOWED!", "OUTTA THE WAY", "BUFFALO'D", "moo? (aggressive)"]), RED, 0.9);
                } else {
                    feed.push(format!("{} got plowed by {}", victim.name, plow.name));
                }
                if victim.health <= 0.0 {
                    knock_down(victim, &mut race, &mut callout, &mut feed);
                }
            }
            continue;
        }
        // trade paint: shove apart, nudge headings away from each other, swap a little speed; whoever
        // ran into the other from behind loses a bit more
        a.pos -= nrm * overlap * 0.55;
        b.pos += nrm * overlap * 0.55;
        let avg = (a.speed + b.speed) * 0.5;
        a.speed = a.speed * 0.85 + avg * 0.15;
        b.speed = b.speed * 0.85 + avg * 0.15;
        let rear_a = (b.pos - a.pos).dot(fwd(a.heading)) > 0.5; // a is behind b
        if rear_a {
            a.speed *= 0.97;
        } else {
            b.speed *= 0.97;
        }
        let push = (overlap * 0.6).min(0.12);
        a.heading -= push * nrm.perp_dot(fwd(a.heading)).signum() * 0.5;
        b.heading += push * nrm.perp_dot(fwd(b.heading)).signum() * 0.5;
        if overlap > 0.15 {
            shake.add(a.slot, 0.25);
            shake.add(b.slot, 0.25);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn interactions(
    mut commands: Commands,
    time: Res<Time>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut horses: Query<(Entity, &mut Horse)>,
    mut pickups: Query<(&mut Pickup, &mut Visibility)>,
    mut traps: Query<(Entity, &mut Trap)>,
    mut clouds: Query<&mut Cloud>,
    mut sfx: ResMut<SfxQueue>,
) {
    let dt = time.delta_secs();
    let mut credit: Vec<(Entity, u8)> = vec![];
    let mut rng = rand::thread_rng();

    for (mut pk, mut vis) in &mut pickups {
        if !pk.active {
            pk.respawn -= dt;
            if pk.respawn <= 0.0 {
                pk.active = true;
                *vis = Visibility::Inherited;
            }
            continue;
        }
        for (e, mut h) in &mut horses {
            if h.fall_t > 0.0 {
                continue;
            }
            let r = match pk.kind {
                PickupKind::BoostPad => 2.8,
                PickupKind::Carrot => 2.0 + 0.7 * h.stats.scale,
                _ => 1.4 + 0.7 * h.stats.scale,
            };
            if h.pos.distance(pk.pos) > r {
                continue;
            }
            let h = &mut *h;
            match pk.kind {
                PickupKind::BoostPad => {
                    if h.pad_t < 0.8 {
                        h.speed += 6.0 * PACE;
                        if h.human {
                            shake.add(h.slot, 0.4);
                        }
                    }
                    h.pad_t = 1.3;
                }
                PickupKind::WeaponCrate => {
                    let mut w = rng.gen_range(0..5u8);
                    if w == h.stats.weapon {
                        w = (w + 1) % 5;
                    }
                    h.stats.weapon = w;
                    h.gun_cd = 0.0;
                    if h.human {
                        callout.say_to(h.slot, format!("picked up: {}", WEAPON_NAMES[w as usize].to_uppercase()), GOLD, 1.2);
                    }
                }
                PickupKind::ItemBox => {
                    if h.item.is_none() || (h.stats.bags && h.item2.is_none()) {
                        // Position-weighted: the further back, the bigger the toys.
                        let it = crate::items::roll_item(h.place, &mut rng);
                        if h.item.is_none() {
                            h.item = Some(it);
                        } else {
                            h.item2 = Some(it);
                        }
                        if h.human {
                            callout.say_to(h.slot, if h.item2.is_some() { format!("got: {}  (in the saddle bag)", it.label()) } else { format!("got: {}  [E]", it.label()) }, WHITE, 1.0);
                        }
                    }
                }
                k => eat(k, h, e, &mut commands, &fx, &ma, &mut callout, &mut shake),
            }
            if pk.kind != PickupKind::BoostPad {
                pk.active = false;
                pk.respawn = match pk.kind {
                PickupKind::ItemBox | PickupKind::Carrot => 3.0,
                _ => 7.0,
            };
                *vis = Visibility::Hidden;
                break;
            }
        }
    }

    for (te, mut trap) in &mut traps {
        trap.arm -= dt;
        for (e, mut h) in &mut horses {
            if h.fall_t > 0.0 || h.invuln_t > 0.0 || h.safe() || h.air() > 0.6 || (e == trap.owner && trap.arm > 0.0) {
                continue;
            }
            if h.pos.distance(trap.pos) > 1.2 + 0.6 * h.stats.scale {
                continue;
            }
            commands.entity(te).despawn();
            sfx.0.push((Sfx::Snap, trap.pos));
            let h = &mut *h;
            if h.plowing() {
                debris_burst(&mut commands, &fx, &ma, gv3(trap.pos, 0.5), 10, 7.0);
                if h.human {
                    callout.say_to(h.slot, "CRUNCH. buffalo ate the bear trap", GOLD, 1.0);
                }
                break;
            }
            h.trap_t = 0.9;
            h.speed *= 0.6;
            h.tag_hit(Some(trap.owner));
            h.health -= 10.0 * h.stats.armor[1];
            if e != trap.owner {
                credit.push((trap.owner, 1));
            }
            feed.push(format!("{} got bear-trapped", h.name));
            if h.human {
                shake.add(h.slot, 1.0);
                callout.say_to(h.slot, "SNAP!  bear trap. (no bears involved)", RED, 1.4);
            }
            if h.health <= 0.0 {
                knock_down(h, &mut race, &mut callout, &mut feed);
            }
            break;
        }
    }

    for mut c in &mut clouds {
        for (e, mut h) in &mut horses {
            if e == c.owner || h.plowing() || h.flying() || h.pos.distance(c.pos) > c.r + 0.8 {
                continue;
            }
            if !c.hit.contains(&e) {
                c.hit.push(e);
                if c.blind >= 2.0 {
                    credit.push((c.owner, 0));
                    if h.human {
                        feed.push(format!("{} got farted on", h.name));
                    }
                }
            }
            h.blind_t = h.blind_t.max(c.blind);
        }
    }
    apply_credit(&mut horses, &credit);
}

/// Bonus-money bookkeeping per horse: 0 = fart on rival, 1 = trap sprung, 2 = shot/poop hit.
fn apply_credit(horses: &mut Query<(Entity, &mut Horse)>, credit: &[(Entity, u8)]) {
    for (owner, kind) in credit {
        if let Ok((_, mut o)) = horses.get_mut(*owner) {
            o.dealt[*kind as usize] += 1;
        }
    }
}

/// Who the flintlock would hit right now: nearest standing rival in a forward cone. Shared with the HUD crosshair.
pub fn aim_target(me: Entity, pos: Vec2, heading: f32, targets: &[(Entity, Vec2, bool)]) -> Option<(Entity, Vec2)> {
    let mut best: Option<(f32, Entity, Vec2)> = None;
    for (te, tp, down) in targets {
        if *te == me || *down {
            continue;
        }
        let d = *tp - pos;
        let dist = d.length();
        if dist < 1.0 || dist > AIM_RANGE || wrap(heading_of(d) - heading).abs() > AIM_CONE {
            continue;
        }
        if best.map_or(true, |(bd, _, _)| dist < bd) {
            best = Some((dist, *te, *tp));
        }
    }
    best.map(|(_, e, p)| (e, p))
}

pub const AIM_RANGE: f32 = 80.0;

/// How long you have to hold the sights on a rival before the circle closes (by weapon).
pub fn lock_time(weapon: u8) -> f32 {
    match weapon {
        1 => 0.45, // scattergun: close range, quick
        2 => 0.0,  // sabre: no aiming, just swing
        3 | 4 => 0.6,
        _ => 0.85, // flintlock
    }
}

/// Lock-on: keep a rival inside the sight cone (where the mouse points) and the circle closes on
/// them; let them drift out and it opens again. AI riders lock slower the sloppier they are.
fn update_locks(time: Res<Time>, race: Res<RaceState>, mut q: Query<(Entity, &mut Horse)>) {
    let dt = time.delta_secs().min(0.05);
    let all: Vec<(Entity, Vec2, bool, f32)> = q.iter().map(|(e, h)| (e, h.pos, h.fall_t > 0.0 || h.safe(), h.deck)).collect();
    let mut targets = Vec::with_capacity(all.len());
    for (e, mut h) in &mut q {
        // (not somebody on the ground way below the Sky Road)
        targets.clear();
        targets.extend(all.iter().map(|t| (t.0, t.1, t.2 || (t.3 - h.deck).abs() > 6.0)));
        if !race.started || h.fall_t > 0.0 {
            h.lock = None;
            h.lock_k = 0.0;
            continue;
        }
        let lt = lock_time(h.stats.weapon) * if h.human { 1.0 } else { 1.6 - 0.8 * h.stats.ai_skill.clamp(0.0, 1.0) };
        let cand = aim_target(e, h.pos, h.heading + h.aim, &targets).map(|(t, _)| t);
        if cand.is_some() && cand == h.lock {
            h.lock_k = if lt <= 0.0 { 1.0 } else { (h.lock_k + dt / lt).min(1.0) };
        } else if cand.is_some() {
            h.lock = cand;
            h.lock_k = 0.0;
        } else {
            // lost them: the circle opens back up (quickly) but remembers who it was on
            h.lock_k = (h.lock_k - dt * 2.5).max(0.0);
            if h.lock_k <= 0.0 {
                h.lock = None;
            }
        }
    }
}
pub const AIM_CONE: f32 = 0.4;

/// Flintlock pistols: spawn a ball toward the best target in a forward cone, fly it, apply hits.
#[allow(clippy::too_many_arguments)]
fn guns(
    mut commands: Commands,
    time: Res<Time>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut horses: Query<(Entity, &mut Horse)>,
    mut bullets: Query<(Entity, &mut Bullet, &mut Transform)>,
    mut sfx: ResMut<SfxQueue>,
) {
    let dt = time.delta_secs().min(0.05);
    let targets: Vec<(Entity, Vec2, bool)> = horses.iter().map(|(e, h)| (e, h.pos, h.fall_t > 0.0)).collect();
    let mut sabre_swings: Vec<Entity> = vec![];

    for (e, h) in &horses {
        if !h.fire_now {
            continue;
        }
        let f = fwd(h.heading);
        let side = Vec2::new(-f.y, f.x);
        // Gun is in the rider's right hand.
        let muzzle2 = h.pos + f * 2.6 * h.stats.scale - side * 0.5 * h.stats.scale;
        let muzzle = gv3(muzzle2 + Vec2::ZERO, 3.1 * h.stats.scale + h.air());
        // Locked on (the circle closed): the shot goes where the target is. Not locked: straight down the
        // sights, with a little wobble. It can still hit, if you're lined up.
        let locked = if h.lock_k >= 1.0 { h.lock.and_then(|le| targets.iter().find(|t| t.0 == le && !t.2).map(|t| (le, t.1))) } else { None };
        let fa = fwd(h.heading + h.aim + rand::thread_rng().gen_range(-0.04..0.04));
        let aim = match locked {
            Some((le, tp)) => (gv3(tp, 2.0 + horses.get(le).map(|(_, o)| o.air()).unwrap_or(0.0)) - muzzle).normalize(),
            None => v3(fa, 0.0).normalize(),
        };
        let carry = v3(f, 0.0) * h.speed.max(0.0);
        match h.stats.weapon {
            // Scattergun: a fan of buckshot that dies out after ~30 m.
            1 => {
                for k in -3..=3 {
                    let a = Quat::from_rotation_y(k as f32 * 0.07) * aim;
                    let id = race.alloc_id();
                    let be = spawn_bullet(&mut commands, &fx, &ma, id, e, muzzle, a * BULLET_SPEED + carry);
                    commands.entity(be).insert(Bullet { id, owner: e, pos: muzzle, vel: a * BULLET_SPEED + carry, life: 0.22, dmg: 14.0 }).insert(Transform::from_translation(muzzle).with_scale(Vec3::splat(0.2)));
                }
                muzzle_fx(&mut commands, &fx, &ma, muzzle, aim);
                muzzle_fx(&mut commands, &fx, &ma, muzzle, aim);
                if h.human {
                    callout.say_to(h.slot, pick(&["KA-BOOM (buckshot)", "*CHK-CHK* BLAM", "SCATTERGUN!"]), GOLD, 0.7);
                }
            }
            // Sabre: one big swing at anyone right alongside.
            2 => sabre_swings.push(e),
            // Dynamite / stun grenade: lobbed ahead, homes a little, goes off.
            3 | 4 => {
                let id = race.alloc_id();
                let target = locked.map(|(t, _)| t);
                let lob = v3(fwd(h.heading + h.aim), 0.0) * (h.speed.max(0.0) + 34.0 * PACE) + Vec3::Y * 13.0;
                spawn_poop(&mut commands, &fx, &ma, id, e, muzzle, lob, target, h.stats.weapon);
                if h.human {
                    callout.say_to(h.slot, if h.stats.weapon == 3 { "DYNAMITE! (lit, thrown, regretted)" } else { "FLASHBANG OUT!" }, GOLD, 0.8);
                }
            }
            _ => {
                let id = race.alloc_id();
                spawn_bullet(&mut commands, &fx, &ma, id, e, muzzle, aim * BULLET_SPEED + carry);
                muzzle_fx(&mut commands, &fx, &ma, muzzle, aim);
                if h.human {
                    callout.say_to(h.slot, pick(&["BANG!", "*KA-BLAM*", "PEW (historically accurate)", "BANG! (reload: forever)"]), GOLD, 0.7);
                }
            }
        }
    }

    // Sabre swings: massive damage, arm's reach only (beside or just ahead).
    for se in sabre_swings {
        let Ok((_, sh)) = horses.get(se) else { continue };
        let (sp, shd, sname, shuman, sslot) = (sh.pos, sh.heading, sh.name.clone(), sh.human, sh.slot);
        let f = fwd(shd);
        let mut hits = 0;
        for (e, mut h) in &mut horses {
            if e == se || h.fall_t > 0.0 || h.invuln_t > 0.0 || h.safe() {
                continue;
            }
            let rel = h.pos - sp;
            if rel.length() > 4.2 * h.stats.scale.max(1.0) || rel.dot(f) < -1.5 {
                continue;
            }
            let h = &mut *h;
            hits += 1;
            h.tag_hit(Some(se));
            h.health -= SABRE_DAMAGE * h.stats.armor[1];
            h.speed *= 0.5;
            h.spin_t = h.spin_t.max(0.6);
            h.trap_t = h.trap_t.max(0.5);
            debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 2.5), 14, 9.0);
            sfx.0.push((Sfx::Thud, h.pos));
            if h.human {
                shake.add(h.slot, 1.4);
                callout.say_to(h.slot, format!("SABRED by {sname}!"), RED, 1.4);
            }
            feed.push(format!("{} sabred {}. en garde.", sname, h.name));
            if h.health <= 0.0 {
                knock_down(h, &mut race, &mut callout, &mut feed);
            }
        }
        if shuman {
            shake.add(sslot, 0.6);
            callout.say_to(sslot, if hits > 0 { "SHING! (direct hit)" } else { "*swish* (missed, get closer)" }, if hits > 0 { GOLD } else { WHITE }, 0.7);
        }
    }

    let mut credit: Vec<(Entity, u8)> = vec![];
    for (be, mut b, mut tr) in &mut bullets {
        b.life -= dt;
        let step = b.vel * dt;
        let from = b.pos;
        b.pos += step;
        tr.translation = b.pos;
        if b.life <= 0.0 {
            commands.entity(be).despawn();
            continue;
        }
        // swept hit test (bullets move ~3 units per frame)
        let mut hit = None;
        for (e, h) in &horses {
            if e == b.owner || h.fall_t > 0.0 || h.invuln_t > 0.0 || h.safe() {
                continue;
            }
            let r = 1.3 * h.stats.scale * if h.plowing() { 1.95 } else { 1.0 };
            let a = Vec2::new(from.x, from.z);
            let s = Vec2::new(step.x, step.z);
            let t = ((h.pos - a).dot(s) / s.length_squared().max(1e-4)).clamp(0.0, 1.0);
            if (a + s * t).distance(h.pos) < r {
                hit = Some(e);
                break;
            }
        }
        let Some(victim) = hit else { continue };
        commands.entity(be).despawn();
        sfx.0.push((Sfx::Thud, Vec2::new(b.pos.x, b.pos.z)));
        let shooter_name = horses.get(b.owner).map(|(_, h)| h.name.clone()).unwrap_or_default();
        if let Ok((_, mut h)) = horses.get_mut(victim) {
            let h = &mut *h;
            let buff = h.plowing();
            h.tag_hit(Some(b.owner));
            h.health -= if buff { b.dmg * 0.4 } else { b.dmg } * h.stats.armor[0];
            h.speed *= 0.7;
            // the hit shoves the horse along the bullet's path: a square side-on hit knocks it
            // sideways hard, a shot up the tail barely moves it
            let dir = Vec2::new(b.vel.x, b.vel.z).normalize_or_zero();
            let side = dir.dot(Vec2::new(-h.heading.cos(), h.heading.sin())).abs();
            h.shove += dir * (3.0 + 11.0 * side) * if buff { 0.4 } else { 1.0 };
            h.trap_t = h.trap_t.max(0.35);
            debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 2.5), 10, 7.0);
            if h.human {
                shake.add(h.slot, 1.2);
                callout.say_to(h.slot, 
                    if buff {
                        format!("{shooter_name} shot your buffalo. it is ANGRY now")
                    } else {
                        format!("SHOT BY {shooter_name}! {}", pick(&["(flesh wound)", "(horse is upset)", "(rude)", "(it's 1780 out here)"]))
                    },
                    RED,
                    1.5,
                );
            }
            feed.push(format!("{} shot {}. {}", shooter_name, h.name, pick(&["yeehaw.", "outlaw behaviour.", "the sheriff is concerned.", ""])));
            if h.health <= 0.0 {
                knock_down(h, &mut race, &mut callout, &mut feed);
            }
        }
        credit.push((b.owner, 2));
    }
    apply_credit(&mut horses, &credit);
}

/// Jar of Flies (swarms every other horse) and Explosive Poop (lobbed forward, goes boom). Host/offline only.
#[allow(clippy::too_many_arguments)]
fn flies_and_poop(
    mut commands: Commands,
    time: Res<Time>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut horses: Query<(Entity, &mut Horse)>,
    mut poops: Query<(Entity, &mut Poop, &mut Transform, Option<&Thrown>)>,
    mut sfx: ResMut<SfxQueue>,
) {
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    // --- releases
    let bombers: Vec<(Entity, Vec2, f32, f32, f32)> = horses
        .iter()
        .filter(|(_, h)| h.poop_now)
        .map(|(e, h)| (e, h.pos, h.heading, h.speed, h.stats.scale))
        .collect();
    for (owner, pos, heading, speed, scale) in bombers {
        let f = fwd(heading);
        let start = gv3(pos - f * 1.6 * scale, 2.0 * scale);
        let id = race.alloc_id();
        // Auto-aim: lock onto the closest rival within range, ahead or behind.
        let target = horses
            .iter()
            .filter(|(e, h)| *e != owner && h.fall_t <= 0.0 && h.finished.is_none())
            .map(|(e, h)| (e, h.pos.distance(pos)))
            .filter(|(_, d)| *d < POOP_LOCK)
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|(e, _)| e);
        spawn_poop(&mut commands, &fx, &ma, id, owner, start, v3(f, 0.0) * (speed.max(0.0) + 42.0 * PACE) + Vec3::Y * 15.0, target, 0);
        if let (Some(tg), Ok((_, oh))) = (target, horses.get(owner)) {
            if oh.human {
                let name = horses.get(tg).map(|(_, h)| h.name.clone()).unwrap_or_default();
                callout.say_to(oh.slot, format!("POOP LOCKED ON: {name}"), Color::srgb(0.8, 0.5, 0.2), 1.0);
            }
        }
    }

    // --- poop flight + explosion
    let mut credit: Vec<(Entity, u8)> = vec![];
    for (pe, mut pp, mut tr, thrown) in &mut poops {
        let kind = thrown.map(|t| t.0).unwrap_or(0);
        pp.life -= dt;
        // Heat-seeking: steer at where the target will be; no gravity while it has a lock.
        let lock = pp.target.and_then(|tg| horses.get(tg).ok()).filter(|(_, h)| h.fall_t <= 0.0).map(|(_, h)| (h.pos, h.heading, h.speed));
        if let Some((tpos, th, tsp)) = lock {
            let lead = tpos + fwd(th) * tsp.max(0.0) * 0.12;
            let aim = gv3(lead, 1.6);
            let to = aim - pp.pos;
            let spd = pp.vel.length().max(tsp.abs() + 25.0);
            let want = to.normalize_or(Vec3::Y) * spd;
            let k = (6.0 * dt).min(1.0);
            pp.vel = pp.vel.lerp(want, k);
            pp.life = pp.life.max(0.5);
        } else {
            pp.vel.y -= 32.0 * dt;
        }
        let step = pp.vel * dt;
        pp.pos += step;
        tr.translation = pp.pos;
        tr.rotation = Quat::from_rotation_y(t * 9.0);
        let p2 = Vec2::new(pp.pos.x, pp.pos.z);
        let direct = horses
            .iter()
            .any(|(e, h)| e != pp.owner && h.fall_t <= 0.0 && pp.pos.y - ground(p2) < 4.0 && h.pos.distance(p2) < 1.6 * h.stats.scale);
        if !(direct || pp.pos.y - ground(p2) <= 0.3 || pp.life <= 0.0) {
            continue;
        }
        commands.entity(pe).despawn();
        sfx.0.push((if kind == 0 { Sfx::Poop } else { Sfx::Boom }, p2));
        let radius = match kind {
            3 => 9.0,
            4 => 10.0,
            _ => 7.0,
        };
        match kind {
            3 => {
                crate::crackers::blast(&mut commands, &fx, &ma, gv3(p2, 1.0), 1.0);
                debris_burst(&mut commands, &fx, &ma, gv3(p2, 1.0), 26, 16.0);
            }
            4 => crate::crackers::blast(&mut commands, &fx, &ma, gv3(p2, 1.0), 0.6),
            _ => {
                poop_blast_fx(&mut commands, &fx, &ma, p2);
                spawn_cloud(&mut commands, &fx, &ma, pp.owner, p2, 5.0, 3.0, 1.6);
            }
        }
        let owner_name = horses.get(pp.owner).map(|(_, h)| h.name.clone()).unwrap_or_default();
        for (e, mut h) in &mut horses {
            let d = h.pos.distance(p2);
            if h.fall_t > 0.0 || h.safe() || d > radius {
                if h.human && d < 30.0 {
                    shake.add(h.slot, 0.4);
                }
                continue;
            }
            let h = &mut *h;
            let k = 1.0 - d / radius;
            h.tag_hit(Some(pp.owner));
            match kind {
                3 => {
                    h.speed *= 0.35;
                    h.trap_t = h.trap_t.max(0.6 * k + 0.3);
                    h.jump_t = JUMP_TIME;
                    h.health -= (40.0 * k + 10.0) * h.stats.armor[1];
                }
                4 => {
                    // dazed: slowed hard, wobbling, eyes full of flash
                    h.speed *= 0.5;
                    h.trap_t = h.trap_t.max(1.6 * k + 0.6);
                    h.spin_t = h.spin_t.max(0.8);
                    h.blind_t = h.blind_t.max(1.0 * k + 0.3);
                    h.health -= 6.0 * h.stats.armor[1];
                }
                _ => {
                    h.speed *= 0.55;
                    h.trap_t = h.trap_t.max(0.5 * k + 0.2);
                    h.health -= (18.0 * k + 4.0) * h.stats.armor[1];
                }
            }
            let away = (h.pos - p2).normalize_or(fwd(h.heading));
            h.pos += away * 3.0 * k;
            if h.human {
                shake.add(h.slot, 1.5);
                callout.say_to(
                    h.slot,
                    match (kind, e == pp.owner) {
                        (_, true) => "you got caught in your own blast".to_string(),
                        (3, _) => format!("DYNAMITE! courtesy of {owner_name}"),
                        (4, _) => format!("FLASHBANGED by {owner_name}! (dazed)"),
                        _ => format!("POOPSPLOSION! courtesy of {owner_name}"),
                    },
                    Color::srgb(0.8, 0.5, 0.2),
                    1.6,
                );
            }
            if e != pp.owner {
                credit.push((pp.owner, 2));
                feed.push(match kind {
                    3 => format!("{} got dynamited by {}", h.name, owner_name),
                    4 => format!("{} got flashbanged by {}", h.name, owner_name),
                    _ => format!("{} ate {}'s explosive poop", h.name, owner_name),
                });
            }
            if h.health <= 0.0 {
                knock_down(h, &mut race, &mut callout, &mut feed);
            }
        }
    }
    apply_credit(&mut horses, &credit);
}

/// Visual side of the flies (runs on clients too): spawn a swarm on anyone with flies, buzz it around their face.
fn fly_visuals(
    mut commands: Commands,
    time: Res<Time>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    horses: Query<(Entity, &Horse)>,
    mut flies: Query<(Entity, &mut Fly, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    let mut rng = rand::thread_rng();
    for (e, h) in &horses {
        if h.flies_t > 0.3 && h.fall_t <= 0.0 && !flies.iter().any(|(_, f, _)| f.target == e) {
            for _ in 0..16 {
                commands.spawn((
                    Mesh3d(ma.sphere.clone()),
                    MeshMaterial3d(fx.fly.clone()),
                    Transform::from_translation(gv3(h.pos, 3.0)).with_scale(Vec3::splat(0.14)),
                    Fly { target: e, phase: rng.gen_range(0.0..TAU), r: rng.gen_range(0.6..2.2) },
                    DespawnOnExit(GameState::Race),
                ));
            }
        }
    }
    for (fe, mut fly, mut tr) in &mut flies {
        let Ok((_, h)) = horses.get(fly.target) else {
            commands.entity(fe).despawn();
            continue;
        };
        if h.flies_t <= 0.0 || h.fall_t > 0.0 {
            commands.entity(fe).despawn();
            continue;
        }
        fly.phase += dt * rng.gen_range(8.0..16.0);
        let f = fwd(h.heading);
        let center = gv3(h.pos + f * 1.8 * h.stats.scale, 3.3 * h.stats.scale);
        let p = fly.phase;
        let off = Vec3::new((p * 1.3).sin() * fly.r, (p * 2.1).cos() * 0.8 + (t * 30.0 + p).sin() * 0.1, (p * 0.9).cos() * fly.r);
        tr.translation = center + off;
    }
}

pub(crate) fn poop_blast_fx(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, p2: Vec2) {
    let mut rng = rand::thread_rng();
    let at = gv3(p2, 0.8);
    for _ in 0..30 {
        let v = Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(0.5..1.8), rng.gen_range(-1.0..1.0)) * 14.0;
        spawn_dust(commands, &ma.sphere, &fx.poop, at, v, rng.gen_range(0.3..0.7), 1.6, 28.0);
    }
    for _ in 0..8 {
        let v = Vec3::new(rng.gen_range(-6.0..6.0), rng.gen_range(2.0..8.0), rng.gen_range(-6.0..6.0));
        spawn_dust(commands, &ma.sphere, &fx.fire, at, v, 0.5, 0.3, 0.0);
    }
}

pub(crate) fn muzzle_fx(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, muzzle: Vec3, aim: Vec3) {
    let mut rng = rand::thread_rng();
    // muzzle flash + big ol' cloud of black-powder smoke
    for _ in 0..4 {
        let v = aim * 10.0 + Vec3::new(rng.gen_range(-2.0..2.0), rng.gen_range(-1.0..2.0), rng.gen_range(-2.0..2.0));
        spawn_dust(commands, &ma.sphere, &fx.fire, muzzle, v, 0.3, 0.15, 0.0);
    }
    for _ in 0..7 {
        let v = Vec3::new(rng.gen_range(-1.5..1.5), rng.gen_range(0.5..2.0), rng.gen_range(-1.5..1.5)) - Vec3::new(aim.x, 0.0, aim.z) * 3.0;
        spawn_dust(commands, &ma.sphere, &fx.smoke, muzzle, v, rng.gen_range(0.7..1.3), 1.4, 0.0);
    }
}

pub(crate) fn spawn_bullet(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, id: u32, owner: Entity, pos: Vec3, vel: Vec3) -> Entity {
    commands.spawn((
        Mesh3d(ma.sphere.clone()),
        MeshMaterial3d(fx.fire.clone()),
        Transform::from_translation(pos).with_scale(Vec3::splat(0.35)),
        Bullet { id, owner, pos, vel, life: 0.7, dmg: GUN_DAMAGE },
        DespawnOnExit(GameState::Race),
    )).id()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_poop(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, id: u32, owner: Entity, start: Vec3, vel: Vec3, target: Option<Entity>, kind: u8) -> Entity {
    let mut ec = commands
        .spawn((
            Transform::from_translation(start),
            Visibility::default(),
            Poop { id, owner, pos: start, vel, life: 3.0, target },
            DespawnOnExit(GameState::Race),
        ))
        ;
    ec.with_children(|c| {
        match kind {
            // a bundle of red dynamite sticks with a sparking fuse
            3 => {
                for (x, z) in [(-0.18f32, 0.0f32), (0.18, 0.0), (0.0, 0.2)] {
                    c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(fx.dynamite.clone()), Transform::from_xyz(x, 0.4, z).with_scale(Vec3::new(0.32, 0.9, 0.32))));
                }
                c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(fx.fire.clone()), Transform::from_xyz(0.0, 1.0, 0.0).with_scale(Vec3::splat(0.22))));
            }
            // a dull grey canister with a bright pin
            4 => {
                c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(fx.steel.clone()), Transform::from_xyz(0.0, 0.35, 0.0).with_scale(Vec3::new(0.45, 0.7, 0.45))));
                c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(fx.spark2.clone()), Transform::from_xyz(0.0, 0.8, 0.0).with_scale(Vec3::splat(0.16))));
            }
            // soft-serve swirl, the internationally recognised shape
            _ => {
                for (y, s) in [(0.0, 1.0), (0.35, 0.75), (0.62, 0.5), (0.82, 0.25)] {
                    c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(fx.poop.clone()), Transform::from_xyz(0.0, y, 0.0).with_scale(Vec3::new(s, s * 0.6, s))));
                }
                c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(fx.fire.clone()), Transform::from_xyz(0.0, 1.0, 0.0).with_scale(Vec3::splat(0.18))));
            }
        }
    });
    if kind > 0 {
        ec.insert(Thrown(kind));
    }
    ec.id()
}
fn sync_anim(time: Res<Time>, race: Res<RaceState>, auto: Res<AutoPlay>, mut q: Query<(Entity, &Horse, &mut Transform, &mut HorseAnim)>) {
    let t = time.elapsed_secs();
    let spots: Vec<(Entity, Vec2, bool)> = q.iter().map(|(e, h, ..)| (e, h.pos, h.fall_t > 0.0)).collect();
    let all: Vec<Vec2> = q.iter().map(|(_, h, ..)| if h.fall_t > 0.0 { Vec2::splat(1.0e6) } else { h.pos }).collect();
    let dt = time.delta_secs();
    let k = |rate: f32| (rate * dt).min(1.0);
    for (me, h, mut tr, mut a) in &mut q {
        tr.translation = gv3(h.pos, 0.0);
        // Pitch with the hill: nose up climbing, down on the descent.
        let fh = fwd(h.heading);
        let grade = if h.deck > 0.3 || h.launch_t > 0.0 { 0.0 } else { (ground(h.pos + fh * 1.6) - ground(h.pos - fh * 1.6)) / 3.2 };
        tr.rotation = Quat::from_rotation_y(h.heading) * Quat::from_rotation_x(-grade.atan());
        tr.scale = Vec3::splat(h.stats.scale);
        a.speed = h.speed.abs();
        a.thin = h.breed == Breed::Costume;
        a.long = if h.breed == Breed::Long { crate::hair::LONG } else { 0.0 };
        let rate = if h.plowing() { 0.35 } else { 0.5 };
        a.phase += dt * (h.speed.abs() * rate).min(26.0);
        let fold = if h.rocket_t > 0.0 { 1.0 } else { 0.0 };
        a.fold += (fold - a.fold) * k(7.0);
        let fall = if h.fall_t > 0.0 { 1.0 } else { 0.0 };
        a.fall += (fall - a.fall) * k(6.0);
        a.pop = if h.fall_t > 0.0 { 1.0 - h.fall_t / FALL_TIME } else { -1.0 };
        // laid right over in a drift, further if you steer into it
        let lean = if h.drifting { h.drift_dir * (0.3 + 0.1 * h.ctl.steer * h.drift_dir) } else { h.ctl.steer * (h.speed / 40.0).clamp(0.0, 1.0) * 0.18 };
        // a hop into the slide
        a.hop = if h.drifting && h.drift_t < 0.24 { 0.55 * (PI * h.drift_t / 0.24).sin() } else { a.hop * (1.0 - k(14.0)) };
        // weight shifts back when it digs in, forward when it brakes
        let shove = ((h.speed.abs() - a.speed_avg) / 22.0).clamp(-1.0, 1.0);
        a.speed_avg += (h.speed.abs() - a.speed_avg) * k(3.5);
        a.surge += (shove * 0.15 - a.surge) * k(7.0);
        // squash and stretch: landings and knocks squash it, a fresh boost stretches it
        let air = h.air() - h.deck;
        if a.air - a.deck > 0.5 && air <= 0.2 {
            a.squash_v += 3.2;
        }
        let boost = h.pad_t > 0.0 || h.spur_t > 0.0 || h.nitrous_on || h.buffalo_t > 0.0;
        if boost && !a.boosting {
            a.squash_v -= 1.5;
        }
        if h.bumped_t > 0.0 && !a.bumped {
            a.squash_v += 1.8;
        }
        (a.boosting, a.bumped) = (boost, h.bumped_t > 0.0);
        let (s, v) = (a.squash, a.squash_v);
        a.squash_v += (-s * 260.0 - v * 17.0) * dt.min(0.03);
        let v = a.squash_v;
        a.squash = (s + v * dt.min(0.03)).clamp(-0.2, 0.25);
        // heads: people's horses look where the camera looks; the AI's have a nosy look at whoever's close
        let (look, nod) = if h.fall_t > 0.0 {
            (0.0, 0.0)
        } else if h.human && !(h.is_player && auto.0) {
            (h.aim, h.nod)
        } else {
            let near = all.iter().filter(|p| **p != h.pos && p.distance(h.pos) < 11.0).min_by(|a, b| a.distance(h.pos).total_cmp(&b.distance(h.pos)));
            match near {
                Some(p) if (t * 0.6 + h.roster_idx as f32 * 1.9).sin() > -0.1 => (wrap(heading_of(*p - h.pos) - h.heading).clamp(-1.7, 1.7), 0.1),
                _ => (0.0, 0.0),
            }
        };
        a.look += (look - a.look) * k(9.0);
        a.nod += (nod - a.nod) * k(9.0);
        a.shoot = h.shoot_anim;
        a.weapon = h.stats.weapon;
        // the gun follows whoever the circle's on; otherwise wherever the rider is looking
        let mark = h.lock.and_then(|le| spots.iter().find(|s| s.0 == le)).map(|s| s.1);
        let mark = mark.or_else(|| if h.lock_k > 0.0 { aim_target(me, h.pos, h.heading + h.aim, &spots).map(|(_, p)| p) } else { None });
        let at = mark.map_or(h.aim, |p| wrap(heading_of(p - h.pos) - h.heading));
        a.aim += wrap(at.clamp(-2.4, 2.4) - a.aim) * k(12.0);
        let up = h.fall_t <= 0.0 && (h.shoot_anim > 0.0 || h.gun_cd <= 0.0 && h.lock_k > 0.0);
        a.aiming += (if up { 1.0 } else { 0.0 } - a.aiming) * k(11.0);
        let flag = |b: bool| if b { 1.0f32 } else { 0.0 };
        a.reload += (flag(h.gun_cd > 0.0 && h.shoot_anim <= 0.05) - a.reload) * k(8.0);
        a.blind += (flag(h.blind_t > 0.0) - a.blind) * k(9.0);
        a.hurt += (flag(h.trap_t > 0.0 || h.spin_t > 0.0) - a.hurt) * k(10.0);
        // (whoever wins can't help themselves)
        let dancing = h.dance_t > 0.0 || h.finished.is_some() && h.place == 1;
        if h.dance_t > 0.0 || a.dance < 0.02 {
            a.trick = if h.dance_t > 0.0 { h.trick } else { 0 };
        }
        a.dance += (flag(dancing && h.fall_t <= 0.0) - a.dance) * k(7.0);
        a.cheer += (flag(h.finished.is_some() && h.place <= 3) - a.cheer) * k(5.0);
        a.lean += (lean - a.lean) * k(6.0);
        a.nitro = h.nitrous_on;
        a.rig = h.stats.rig;
        a.saddle = h.stats.drift_grip > 0.0;
        a.blinders = h.stats.calm > 0.0;
        a.bags = if !h.stats.bags { 0 } else if h.item2.is_some() { 2 } else { 1 };
        a.sneakers = h.stats.drift_charge > 1.01;
        a.carrot_len = h.energy / h.stats.max_energy.max(1.0);
        let mule = if h.mule_t > 0.0 { 1.0 } else { 0.0 };
        a.mule += (mule - a.mule) * k(10.0);
        if race.chariot {
            // a trailer: the hitch goes where the horse goes, and the chariot turns to follow it
            if !a.chariot {
                a.tow_h = h.heading;
            }
            a.tow_h += (wrap(h.move_h - a.tow_h).clamp(-1.5, 1.5).sin() * h.speed.abs() / 5.5 * dt).clamp(-0.5, 0.5);
            a.tow = wrap(a.tow_h - h.heading).clamp(-0.8, 0.8);
            a.tow_h = h.heading + a.tow;
        }
        a.chariot = race.chariot;
        let want = if h.nitrous_on { 1.0 } else { 0.0 };
        a.carrot += (want - a.carrot) * k(if h.nitrous_on { 9.0 } else { 5.0 });
        let bf = if h.plowing() { 1.0 } else { 0.0 };
        a.buffalo += (bf - a.buffalo) * k(8.0);
        a.form = h.stats.form;
        a.lance = h.stats.joust;
        let wf = if h.flying() { 1.0 } else { 0.0 };
        a.wings += (wf - a.wings) * k(5.0);
        a.kick = h.kick_anim;
        a.air = h.air();
        a.deck = h.deck;
        // rears up with the launch bar; comes down with a bang
        a.rear += (h.rev - a.rear) * k(if h.rev > 0.0 { 12.0 } else { 22.0 });
        if h.rev <= 0.0 && a.rear < 0.01 {
            a.rear = 0.0;
        }
        a.lep = if h.lep_t > 0.0 { 1.0 } else { 0.0 };
        // (flickers back to horse as it runs out)
        a.gold = h.gold_t > 1.0 || (h.gold_t * 8.0) as i32 % 2 == 1;
        // spur_t starts at 1.4 per spur: the first 0.7 s drives the kicking
        a.spur = ((h.spur_t - 0.7) / 0.7).clamp(0.0, 1.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn effects(
    mut commands: Commands,
    (track, race): (Res<Track>, Res<RaceState>),
    time: Res<Time>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut horses: Query<(Entity, &mut Horse)>,
    mut dust: Query<(Entity, &mut Dust, &mut Transform, &mut MeshTag)>,
    mut clouds: Query<(Entity, &mut Cloud, &mut Transform), (Without<Dust>, Without<CloudPuff>)>,
    mut streaks: Query<(Entity, &mut Streak), (Without<Dust>, Without<Cloud>)>,
    mut puffs: Query<(&CloudPuff, &ChildOf, &mut Transform), (Without<Dust>, Without<Cloud>)>,
) {
    let dt = time.delta_secs().min(0.05);
    let mut rng = rand::thread_rng();

    for (e, mut h) in &mut horses {
        let f = fwd(h.heading);
        let sp = h.speed.abs();
        let back = h.pos - f * 1.6 * h.stats.scale;
        let side = Vec2::new(-f.y, f.x);
        let sc = h.stats.scale;
        // not much to kick up on tarmac
        let paved = h.deck > 0.2 || h.on.is_some_and(|b| track.branches.get(b).is_some_and(|b| b.kind == Shortcut::Highway));
        let rate = if h.plowing() { 40.0 } else if paved { 4.0 } else { 20.0 } * (sp / 30.0).min(1.6);
        let running = sp > 6.0 && h.fall_t <= 0.0 && h.rocket_t <= 0.0 && !h.flying();
        // Billowing dust trail behind the horse
        if running && rng.gen::<f32>() < rate * dt {
            let p = back + side * rng.gen_range(-0.8..0.8) * sc;
            let v = Vec3::new(rng.gen_range(-1.5..1.5), rng.gen_range(1.0..3.5), rng.gen_range(-1.5..1.5)) - v3(f, 0.0) * (2.0 + sp * 0.05);
            let size = if h.plowing() { 2.2 } else { rng.gen_range(1.0..1.7) } * sc;
            spawn_dust(&mut commands, &ma.sphere, &fx.puff, gv3(p, 0.4), v, size, rng.gen_range(0.6..1.0), 0.0);
        }
        // Dirt clods flung up and back from each hoof
        if running {
            let n = if paved { 0 } else { (sp * 0.09 * 60.0 * dt * if h.plowing() { 2.0 } else { 1.0 }) as usize + (rng.gen::<f32>() < 0.5) as usize };
            for _ in 0..n {
                let front = rng.gen_bool(0.5);
                let along = if front { 1.1 } else { -1.1 } * sc;
                let p = h.pos + f * along + side * if rng.gen_bool(0.5) { 0.4 } else { -0.4 } * sc;
                let v = Vec3::new(rng.gen_range(-2.5..2.5), rng.gen_range(3.0..7.0) + sp * 0.06, rng.gen_range(-2.5..2.5)) - v3(f, 0.0) * (3.0 + sp * 0.22);
                let m = &fx.clods[rng.gen_range(0..fx.clods.len())];
                spawn_dust(&mut commands, &ma.rock, m, gv3(p, 0.15), v, rng.gen_range(0.09..0.22) * sc, rng.gen_range(0.5..0.9), 30.0);
            }
        }
        // Drift: big rooster-tail of dirt off the outside hooves
        if h.drifting && sp > 10.0 {
            let n = (90.0 * dt) as usize + 1;
            for _ in 0..n {
                let out = side * h.drift_dir * 0.8 * sc;
                let p = back + out;
                let v = v3(side * h.drift_dir, 0.0) * rng.gen_range(4.0..9.0)
                    + Vec3::new(rng.gen_range(-1.5..1.5), rng.gen_range(3.0..8.0), rng.gen_range(-1.5..1.5))
                    - v3(f, 0.0) * sp * 0.15;
                let m = &fx.clods[rng.gen_range(0..fx.clods.len())];
                spawn_dust(&mut commands, &ma.rock, m, gv3(p, 0.2), v, rng.gen_range(0.1..0.25) * sc, rng.gen_range(0.5..0.9), 28.0);
                if rng.gen_bool(0.5) {
                    spawn_dust(&mut commands, &ma.sphere, &fx.puff, gv3(p, 0.5), v * 0.3, rng.gen_range(1.2..2.2) * sc, 0.9, 0.0);
                }
            }
        }
        let tier = drift_tier(h.drift_t);
        if h.drifting && tier > 0 && rng.gen::<f32>() < (30.0 + 20.0 * tier as f32) * dt {
            // tier 1: dirt clods, tier 2: chunks of rock, tier 3: lava gobs that glow
            for s in [-1.0f32, 1.0] {
                let p = back + side * 0.5 * s;
                let v = Vec3::new(rng.gen_range(-3.0..3.0), rng.gen_range(2.5..6.0), rng.gen_range(-3.0..3.0)) - v3(f, 0.0) * 4.0;
                match tier {
                    1 => {
                        let m = &fx.clods[rng.gen_range(0..fx.clods.len())];
                        spawn_dust(&mut commands, &ma.rock, m, gv3(p, 0.2), v, rng.gen_range(0.14..0.24), 0.5, 22.0);
                    }
                    2 => spawn_dust(&mut commands, &ma.rock, &fx.stone, gv3(p, 0.2), v * 1.2, rng.gen_range(0.2..0.34), 0.6, 26.0),
                    _ => {
                        spawn_dust(&mut commands, &ma.sphere, &fx.lava, gv3(p, 0.25), v * 1.1, rng.gen_range(0.2..0.36), 0.55, 18.0);
                        if rng.gen_bool(0.4) {
                            spawn_dust(&mut commands, &ma.sphere, &fx.smoke, gv3(p, 0.8), v * 0.3, 0.6, 0.8, -0.5);
                        }
                    }
                }
            }
        }
        if h.lep_t > 0.0 && h.fall_t <= 0.0 && rng.gen::<f32>() < 70.0 * dt {
            // A proper rainbow ribbon out the back: six stacked bands, plus gold sparkles.
            for (k, m) in fx.rainbow.iter().enumerate() {
                let p = gv3(back - f * 0.6, 2.2 - k as f32 * 0.28);
                spawn_dust(&mut commands, &ma.sphere, m, p, Vec3::new(0.0, 0.4, 0.0), 0.42, 1.1, -0.3);
            }
            let v = Vec3::new(rng.gen_range(-3.0..3.0), rng.gen_range(1.0..5.0), rng.gen_range(-3.0..3.0));
            spawn_dust(&mut commands, &ma.sphere, &fx.gold, gv3(back, 1.5), v, 0.14, 0.7, 6.0);
        }
        if h.gold_t > 0.0 && rng.gen::<f32>() < 60.0 * dt {
            let v = Vec3::new(rng.gen_range(-3.0..3.0), rng.gen_range(1.0..5.0), rng.gen_range(-3.0..3.0));
            spawn_dust(&mut commands, &ma.sphere, &fx.gold, gv3(back + side * rng.gen_range(-0.8..0.8), rng.gen_range(0.4..2.4)), v, rng.gen_range(0.1..0.24), 0.8, 6.0);
        }
        h.puff_t -= dt;
        if h.puff_t <= 0.0 {
            if h.rocket_t > 0.0 {
                h.puff_t = 0.12;
                spawn_cloud(&mut commands, &fx, &ma, e, back - f * 2.0, 2.6 * h.stats.fart_scale, 3.0, 2.0);
                for _ in 0..3 {
                    let v = -v3(f, 0.0) * 12.0 + Vec3::new(rng.gen_range(-2.0..2.0), rng.gen_range(0.0..2.0), rng.gen_range(-2.0..2.0));
                    spawn_dust(&mut commands, &ma.sphere, &fx.fire, gv3(back, 1.3), v, 0.35, 0.35, 0.0);
                }
            } else if h.nitrous_on && race.chariot {
                // rocket exhaust: fire out of both tubes, smoke hanging behind
                h.puff_t = 0.03;
                let tail = h.pos - f * 5.2 * sc;
                for s in [-1.0f32, 1.0] {
                    let v = -v3(f, 0.0) * rng.gen_range(10.0..18.0) + Vec3::new(rng.gen_range(-1.5..1.5), rng.gen_range(-0.5..1.5), rng.gen_range(-1.5..1.5));
                    spawn_dust(&mut commands, &ma.sphere, &fx.fire, gv3(tail + side * s * 1.0 * sc, 1.3 * sc), v, rng.gen_range(0.25..0.5) * sc, 0.3, 0.0);
                }
                spawn_dust(&mut commands, &ma.sphere, &fx.smoke, gv3(tail - f, 1.2), Vec3::Y * 1.5, rng.gen_range(0.7..1.2), 0.8, -0.5);
            } else if h.nitrous_on {
                // Chasing the carrot: big dust plumes kicked off the back hooves, plus drool. Mostly dust.
                h.puff_t = 0.09;
                let p = back + side * rng.gen_range(-0.9..0.9) * sc;
                let v = -v3(f, 0.0) * rng.gen_range(4.0..8.0) + Vec3::new(rng.gen_range(-2.5..2.5), rng.gen_range(1.0..3.0), rng.gen_range(-2.5..2.5));
                spawn_dust(&mut commands, &ma.sphere, &fx.puff, gv3(p, 0.4), v, rng.gen_range(1.1..1.8) * sc, rng.gen_range(0.5..0.8), 0.0);
                if rng.gen_bool(0.3) {
                    let v = Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(0.0..1.5), rng.gen_range(-1.0..1.0)) - v3(f, 0.0) * 3.0;
                    spawn_dust(&mut commands, &ma.sphere, &fx.streak, gv3(h.pos + f * 2.3 * sc, 2.6 * sc), v, 0.08, 0.5, 18.0);
                }
            }
        }

        if h.is_player && h.speed > 36.0 {
            let n = ((h.speed - 36.0) * 0.1 * 60.0 * dt) as usize + (rng.gen::<f32>() < 0.5) as usize;
            for _ in 0..n {
                let p = h.pos + f * rng.gen_range(20.0..50.0) + side * rng.gen_range(-14.0..14.0);
                let len = 2.0 + h.speed * 0.07;
                commands.spawn((
                    Mesh3d(ma.cube.clone()),
                    MeshMaterial3d(fx.streak.clone()),
                    Transform::from_translation(gv3(p, rng.gen_range(0.3..7.0)))
                        .with_rotation(Quat::from_rotation_y(h.heading))
                        .with_scale(Vec3::new(0.05, 0.05, len)),
                    Streak { life: 0.45 },
                    bevy::light::NotShadowCaster,
                    DespawnOnExit(GameState::Race),
                ));
            }
        }
    }

    for (e, mut d, mut tr, mut tag) in &mut dust {
        d.life -= dt;
        if d.life <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        d.vel.y -= d.gravity * dt;
        tr.translation += d.vel * dt;
        let floor = ground(Vec2::new(tr.translation.x, tr.translation.z)) + 0.1;
        if tr.translation.y < floor && d.gravity > 0.0 {
            tr.translation.y = floor;
            d.vel *= 0.5;
        }
        let k = d.life / d.max_life;
        tag.value = (tag.value & 0xff00) | ((k * 254.0) as u32 + 1).min(255);
        tr.scale = Vec3::splat(d.size * (0.4 + 0.6 * k) * if d.gravity > 0.0 { 1.0 } else { 2.0 - k });
    }

    for (e, mut c, mut tr) in &mut clouds {
        c.life -= dt;
        if c.life <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        if c.r < c.max_r {
            c.r = (c.r + c.max_r * 2.5 * dt).min(c.max_r);
        }
        // Waft: drift downwind and rise a little as it ages.
        c.y += 0.35 * dt;
        tr.translation.y = c.y;
        tr.translation.x += 0.6 * dt;
        tr.translation.z += 0.25 * dt;
        // Stink motes rising off it.
        if rng.gen::<f32>() < c.r * 5.0 * dt {
            let off = Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(-0.3..0.6), rng.gen_range(-1.0..1.0)) * c.r;
            let v = Vec3::new(rng.gen_range(-0.4..0.4), rng.gen_range(0.6..1.6), rng.gen_range(-0.4..0.4));
            spawn_dust(&mut commands, &ma.sphere, &fx.stink, tr.translation + off, v, rng.gen_range(0.08..0.2), rng.gen_range(1.0..1.8), -0.6);
        }
    }
    let t = time.elapsed_secs();
    for (p, parent, mut tr) in &mut puffs {
        let Ok((_, c, _)) = clouds.get(parent.parent()) else { continue };
        let shrink = (c.life / 0.9).min(1.0);
        let w = Vec3::new((t * 1.1 + p.phase).sin(), 0.6 * (t * 0.8 + p.phase * 2.0).sin(), (t * 0.9 + p.phase).cos());
        tr.translation = (p.dir + w * 0.16) * c.r;
        tr.scale = Vec3::splat(p.size * c.r * 1.35 * shrink * (1.0 + 0.08 * (t * 2.3 + p.phase).sin()));
        tr.rotation = Quat::from_rotation_y(t * 0.3 + p.phase);
    }

    for (e, mut s) in &mut streaks {
        s.life -= dt;
        if s.life <= 0.0 {
            commands.entity(e).despawn();
        }
    }
}

/// Mouse look: the cursor is captured during a race; moving the mouse swings the camera around the
/// horse (and up/down). Let go of the mouse and it drifts back behind you. Esc frees the cursor,
/// a click captures it again.
/// Camera yaw offset from mouse look (radians, relative to the horse): the gun aims along it.
#[derive(Resource, Default)]
pub struct MouseLook(pub f32, pub f32);

fn grab_cursor(
    state: Res<State<GameState>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    auto: Res<AutoPlay>,
    mut windows: Query<&mut bevy::window::CursorOptions, With<bevy::window::PrimaryWindow>>,
    mut last: Local<Option<bool>>,
) {
    let racing = *state.get() == GameState::Race && !auto.0;
    let Ok(mut c) = windows.single_mut() else { return };
    let want = if !racing {
        false
    } else if keys.just_pressed(KeyCode::Escape) {
        false
    } else if mouse.just_pressed(MouseButton::Left) || *last != Some(racing) {
        true
    } else {
        c.grab_mode != bevy::window::CursorGrabMode::None
    };
    *last = Some(racing);
    let mode = if want { bevy::window::CursorGrabMode::Locked } else { bevy::window::CursorGrabMode::None };
    if c.grab_mode != mode {
        c.grab_mode = mode;
        c.visible = !want;
    }
}

fn camera_follow(
    time: Res<Time>,
    horses: Query<&Horse>,
    mut cam: Query<(&mut Transform, &mut Projection), With<MainCamera>>,
    mut shake: ResMut<CamShake>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    cursor: Query<&bevy::window::CursorOptions, With<bevy::window::PrimaryWindow>>,
    mut look: Local<(f32, f32, f32)>,
    mut mouse_look: ResMut<MouseLook>,
    pads: Query<&Gamepad>,
    // (yaw it follows, roll, last horse position)
    mut steady: Local<(f32, f32, Vec2)>,
    race: Res<RaceState>,
    track: Res<Track>,
) {
    let dt = time.delta_secs().min(0.05);
    let Some(me) = horses.iter().find(|h| h.is_player) else { return };
    // knocked out: after a moment to take it in, watch whoever's winning
    let out = me.eliminated.is_some_and(|t| race.time - t > 3.5);
    let h = if out { horses.iter().filter(|h| h.eliminated.is_none() && h.finished.is_none()).min_by_key(|h| h.place).unwrap_or(me) } else { me };
    let Ok((mut tr, mut proj)) = cam.single_mut() else { return };
    // mouse look: yaw (around the horse), pitch (higher / lower), idle time
    let grabbed = cursor.single().is_ok_and(|c| c.grab_mode != bevy::window::CursorGrabMode::None);
    let d = if grabbed { motion.delta } else { Vec2::ZERO };
    let stick = pads.iter().next().map(|g| g.right_stick()).unwrap_or_default();
    if stick.length() > 0.2 {
        let k = (8.0 * dt).min(1.0);
        look.0 += (-stick.x * 2.4 - look.0) * k;
        look.1 += (-stick.y * 0.5 - look.1) * k;
        look.2 = 0.0;
    } else if d.length_squared() > 0.01 {
        look.0 = (look.0 - d.x * 0.004).clamp(-2.6, 2.6);
        // mouse up lowers the camera, mouse down raises it
        look.1 = (look.1 + d.y * 0.004).clamp(-0.5, 0.9);
        look.2 = 0.0;
    } else {
        look.2 += dt;
        if look.2 > 1.2 {
            let k = (2.5 * dt).min(1.0);
            look.0 -= look.0 * k;
            look.1 -= look.1 * k;
        }
    }
    // Follow the way the horse is travelling more than the way it's pointing: in a drift you see it side on.
    let slip = wrap(h.heading - h.move_h);
    let want = h.heading - slip * if h.drifting { 0.6 } else { 0.3 };
    let dh = wrap(want - steady.0);
    if dh.abs() > 1.6 || steady.2.distance(h.pos) > 25.0 {
        steady.0 = want;
    } else {
        steady.0 += dh * (1.0 - (-12.0 * dt).exp());
    }
    steady.2 = h.pos;
    let yaw = steady.0 + look.0;
    // (the gun and the horse's head go where you're looking)
    mouse_look.0 = wrap(yaw - h.heading);
    mouse_look.1 = look.1;
    let f3 = v3(fwd(yaw), 0.0);
    // (the camera works in what the speeds were before they came down: it's how fast you feel you're going)
    let sp = h.speed.max(0.0) * (1.35 / PACE);
    let bf = if h.plowing() { 1.0 } else { 0.0 };
    // At speed the camera drops low and hangs back: the ground rushes by.
    let fast = ((sp - 35.0) / 55.0).clamp(0.0, 1.0);
    let boosting = h.pad_t > 0.0 || h.gold_t > 0.0 || h.flying() || h.spur_t > 0.0 || h.lep_t > 0.0 || h.drunk_t > 0.0 || h.fart_t > 0.0 || h.nitrous_on;
    let dist = if race.chariot { 11.5 } else { 8.5 } + sp * 0.02 + bf * 4.5 + if boosting { 0.8 } else { 0.0 };
    // High enough to see the road over the rider's hat, whatever they're riding.
    let height = if race.chariot { 6.3 } else { 6.2 } + bf * 5.2 - fast * 0.3 + look.1 * 6.0;
    let t = time.elapsed_secs();
    let side3 = Vec3::new(f3.z, 0.0, -f3.x);
    let drunk = h.drunk_t.min(1.0);
    // follow the horse up: trampoline launches, the sky road deck
    let lift = h.air();
    let mut desired = gv3(h.pos, lift) - f3 * dist + Vec3::Y * height + side3 * drunk * 1.6 * (t * 1.4).sin();
    if h.fall_t > 0.0 {
        desired += Vec3::Y * 5.0;
    }
    let lerp = 1.0 - (-14.0 * dt).exp();
    let mut base = tr.translation.lerp(desired, lerp);
    // on the Sky Road the deck behind you can be higher than you are: never look up at it from underneath
    if h.launch_t <= 0.0 && h.deck > 2.0 {
        if let Some(br) = h.on.and_then(|b| track.branches.get(b)).filter(|b| b.kind == Shortcut::SkyRoad) {
            let near = (0..=h.bidx.min(br.n() - 1)).rev().take(40).min_by(|a, b| br.pts[*a].distance_squared(base.xz()).total_cmp(&br.pts[*b].distance_squared(base.xz())));
            if let Some(k) = near {
                base.y = base.y.max(br.elev[k] + 3.2);
            }
        }
    }
    let mut rng = rand::thread_rng();
    let rumble = ((sp - 45.0) / 40.0).clamp(0.0, 1.5) * 0.07 + if boosting { 0.04 } else { 0.0 };
    let amt = shake.0.min(1.5) * 0.35 + rumble;
    let off = Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(-1.0..1.0), rng.gen_range(-1.0..1.0)) * amt;
    shake.0 *= (-5.0 * dt).exp();
    let target = gv3(h.pos, 1.8 - fast * 0.3 + lift) + f3 * (9.0 + fast * 5.0);
    *tr = Transform::from_translation(base).looking_at(target, Vec3::Y);
    tr.translation += off;
    // Lean into turns (and drift), sway when drunk.
    let steer = if h.drifting { h.drift_dir * 0.8 } else { h.ctl.steer };
    steady.1 += (-steer * (0.03 + 0.05 * fast) - steady.1) * (1.0 - (-7.0 * dt).exp());
    tr.rotate_local_z(steady.1 + drunk * 0.13 * (t * 1.9).sin());
    if let Projection::Perspective(p) = &mut *proj {
        let kick = if boosting { 10.0 } else { 0.0 };
        let fov = (67.0 + (sp - 25.0).max(0.0) * 0.4 + kick).min(108.0).to_radians();
        let rate = if fov > p.fov { 7.0 } else { 3.0 };
        p.fov += (fov - p.fov) * (rate * dt).min(1.0);
    }
}

fn update_standings(mut race: ResMut<RaceState>, mut q: Query<(Entity, &mut Horse)>) {
    // finished riders first (by time), then everyone still in it, then the eliminated (latest out first)
    let dm = race.deathmatch;
    let mut v: Vec<(Entity, Option<f32>, f32)> = q
        .iter()
        .map(|(e, h)| match h.eliminated {
            Some(t) => (e, None, -1.0e7 + t),
            // deathmatch: rank the living by points scored
            None => (e, h.finished, if dm { h.score as f32 } else { h.progress }),
        })
        .collect();
    race.alive = q.iter().filter(|(_, h)| h.eliminated.is_none()).count();
    v.sort_by(|a, b| match (a.1, b.1) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal),
    });
    race.order = v.iter().map(|x| x.0).collect();
    for (i, (e, _, _)) in v.iter().enumerate() {
        if let Ok((_, mut h)) = q.get_mut(*e) {
            h.place = i + 1;
        }
    }
}

/// Host/offline: end the race once every human is home (or time's up), pay out, and tell clients.
fn check_finish(
    time: Res<Time>,
    mut race: ResMut<RaceState>,
    mut run: ResMut<Run>,
    q: Query<&Horse>,
    mut net: ResMut<Net>,
    mut next: ResMut<NextState<GameState>>,
) {
    let done_h = |h: &Horse| h.finished.is_some() || h.eliminated.is_some();
    // (being knocked out doesn't start the clock on everyone else)
    let any_human_done = q.iter().any(|h| h.human && h.finished.is_some());
    let all_humans_done = q.iter().filter(|h| h.human).all(|h| done_h(h));
    // deathmatch / eliminator: over when one rider is left standing
    let last_one = (race.deathmatch || race.eliminator) && race.started && race.alive <= 1;
    if race.first_human_finish.is_none() && any_human_done {
        race.first_human_finish = Some(race.time);
    }
    // Multiplayer: stragglers get 30 s after the first human finishes.
    let grace_over = race.first_human_finish.is_some_and(|t| race.time - t > 30.0);
    if race.finish_timer.is_none() && (all_humans_done || grace_over || last_one || race.time > 420.0) {
        race.finish_timer = Some(3.5);
    }
    let dt = time.delta_secs();
    let done = match race.finish_timer.as_mut() {
        Some(t) => {
            *t -= dt;
            *t <= 0.0
        }
        None => false,
    };
    if !done {
        return;
    }
    race.finish_timer = Some(1e9);
    if auto_log() {
        // critic harness: one line per horse, in finishing order
        for (i, h) in race.order.iter().filter_map(|e| q.get(*e).ok()).enumerate() {
            println!("[horse] RESULT race={} place={} name={:?} player={} roster={} skill={:.1} time={:.1} combat={} falls={} hp={:.0} top={:.1} grass={:.1}", run.race_index + 1, i + 1, h.name, h.is_player, h.roster_idx, if h.is_player { -1.0 } else { h.stats.ai_skill }, h.finished.unwrap_or(-1.0), h.score, h.falls, h.health, h.stats.top_speed, h.grass_t);
        }
    }
    let standings: Vec<Standing> = race
        .order
        .iter()
        .filter_map(|e| q.get(*e).ok())
        .enumerate().map(|(i, h)| Standing { slot: if h.human { h.slot } else { 255 }, name: h.name.clone(), breed: h.breed, time: h.finished, is_player: h.is_player, score: h.score + place_points(i), out: h.eliminated.is_some() })
        .collect();
    net.race_over = Some(standings.clone());
    if let Some(me) = q.iter().find(|h| h.is_player) {
        finish_run(&mut run, &race, standings, me, net.active());
    }
    next.set(GameState::Results);
}

/// Pay out the race for the horse this screen follows. Used by host/offline and by clients on RaceOver.
pub fn finish_run(run: &mut Run, race: &RaceState, mut standings: Vec<Standing>, me: &Horse, multiplayer: bool) {
    for s in standings.iter_mut() {
        s.is_player = s.slot != 255 && s.slot == me.slot;
    }
    let place = standings.iter().position(|s| s.is_player).unwrap_or(NUM_RACERS - 1) + 1;
    // Points are what matter: finishing bonus + everything you scored by hurting rivals. Points -> cash.
    let place_pts = place_points(place - 1);
    // the bookie settles up (odds were fixed before this race's result goes on your record)
    let odds = run.bet_odds();
    let staked: u32 = run.bets.iter().sum();
    let won = [place == 1, place <= 5];
    let bet_paid: u32 = (0..2).filter(|i| won[*i]).map(|i| (run.bets[i] as f32 * (1.0 + odds[i])) as u32).sum();
    run.bets = [0; 2];
    run.money += bet_paid;
    // quick play from the menu is a single race
    if run.solo.is_some() {
        run.race_index = RACES_PER_RUN;
    }
    let points = me.score + place_pts;
    let pm = place_pts / POINTS_PER_DOLLAR;
    // Everybody gets the same skill points.
    let psp = SP_PER_RACE;
    let [farts, traps, hits] = me.dealt;
    let style = me.style as f32 * STYLE_CASH;
    let total = ((points / POINTS_PER_DOLLAR) as f32 * (1.0 + style)).round() as i64;
    // No strikes in multiplayer: everybody plays the full series together.
    // the last four home is a strike
    let strike = !multiplayer && place > NUM_RACERS - 4;
    run.money += total as u32;
    run.skill_points += psp;
    if strike {
        run.strikes += 1;
    }
    run.placings.push(place);
    if !crate::items::is_deathmatch() && !run.played.contains(&run.track) {
        let t = run.track;
        run.played.push(t);
    }
    run.race_index += 1;
    println!(
        "[horse] race done: map={} place={} time={:.1}s earned=${} farts={} traps={} hits={} falls={} bank=${} sp={} mp={}",
        race.map_name, place, race.time, total, farts, traps, hits, me.falls, run.money, run.skill_points, multiplayer
    );
    run.last = Some(RaceResult {
        map_name: race.map_name.clone(),
        standings,
        player_place: place,
        place_money: pm,
        place_sp: psp,
        farts_on_rivals: farts,
        traps_sprung: traps,
        shots_hit: hits,
        falls: me.falls,
        total_money: total,
        style,
        points,
        combat_points: me.score,
        strike,
        bet_staked: staked,
        bet_paid,
    });
}
fn animate_pickups(time: Res<Time>, mut q: Query<(&Pickup, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (p, mut tr) in &mut q {
        if p.kind == PickupKind::BoostPad {
            continue;
        }
        tr.rotation = Quat::from_rotation_y(p.yaw + t * if p.kind == PickupKind::ItemBox { 3.2 } else { 2.0 });
        tr.translation.y = p.base_y + ground(p.pos) + (t * 3.0 + p.pos.x).sin() * 0.2;
    }
}

// ============================================================ network replication
// Host simulates; clients render. These live here because they touch the sim's private fields.

#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug)]
pub struct NetInput {
    pub throttle: f32,
    pub steer: f32,
    pub nitrous: bool,
    pub drift: bool,
    /// Edge-triggered buttons as wrapping counters (spur, item, buffalo, kick, reset, shoot, jump, dance), so a dropped packet can't eat a press.
    pub presses: [u8; 7],
    /// Where the gun points (mouse look), relative to the horse.
    #[serde(default)]
    pub aim: f32,
    #[serde(default)]
    pub nod: f32,
}

/// Newer per-horse state: flight, launches and decks, panic, lock-on, eliminations, the saddle bag,
/// and anything the host can change about a horse mid-race (weapon from a crate).
#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug)]
pub struct HorseSnapExtra {
    pub style: u8,
    pub rev: f32,
    pub wings_t: f32,
    pub dance_t: f32,
    pub trick: u8,
    pub gold_t: f32,
    pub launch: [f32; 4],
    pub deck: f32,
    pub bumped_t: f32,
    pub panic_t: f32,
    pub fear: f32,
    pub lock_k: f32,
    pub aim: f32,
    pub nod: f32,
    pub eliminated: Option<f32>,
    pub doomed: bool,
    pub item2: u8,
    pub weapon: u8,
    pub form: u8,
    pub on: Option<u8>,
    pub yaw: f32,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct HorseSnap {
    pub pos: [f32; 2],
    pub heading: f32,
    pub move_h: f32,
    pub speed: f32,
    pub health: f32,
    pub energy: f32,
    pub gas: f32,
    /// spur, fart, pad, rocket, blind, trap, fall, buffalo, buffalo_cd, kick_cd, kick_anim, shoot_anim, gun_cd, drift_t, flies, invuln, spur_cd, wall_cd
    pub t: [f32; 23],
    pub drift_dir: f32,
    pub steer: f32,
    pub progress: f32,
    pub flags: u8,
    pub item: u8,
    pub lap: i16,
    pub finished: Option<f32>,
    pub dealt: [u16; 3],
    pub falls: u16,
    pub human: bool,
    pub score: u32,
    #[serde(default)]
    pub x: HorseSnapExtra,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Snapshot {
    pub time: f32,
    pub countdown: f32,
    pub started: bool,
    pub horses: Vec<HorseSnap>,
    pub traps: Vec<(u32, [f32; 2])>,
    pub bullets: Vec<(u32, [f32; 3], [f32; 3])>,
    /// The last number: what was thrown (0 = poop, 3 = dynamite, 4 = flashbang).
    pub poops: Vec<(u32, [f32; 3], [f32; 3], u8)>,
    /// Bitmask (by pickup index) of eaten pickups.
    pub eaten: Vec<u8>,
    /// Bitmask (by hurdle index) of knocked-over hurdle sections.
    pub hurdles_down: Vec<u8>,
    /// Bitmask (by cow index) of knocked-over road cows.
    pub cows_down: u8,
    pub shake: [f32; 8],
    /// Live item things (tornadoes, bulls, pigeons, fire, bales, ropes).
    pub items: Vec<crate::items::ItemSnap>,
    /// Eliminator countdown.
    #[serde(default)]
    pub elim_t: f32,
    /// UFO cow deliveries: (id, saucer position, cow position if dropped, seconds since the cow landed).
    #[serde(default)]
    pub ufos: Vec<(u32, [f32; 3], Option<[f32; 3]>, f32)>,
    /// Sounds from the last moment, numbered.
    pub sounds: Vec<(u32, Sfx, [f32; 2])>,
}

fn item_code(i: Option<Item>) -> u8 {
    match i {
        None => 0,
        Some(Item::BearTrap) => 1,
        Some(Item::BeanCan) => 2,
        Some(Item::GoldenCarrot) => 3,
        Some(Item::FlySwarm) => 4,
        Some(Item::PoopBomb) => 5,
        Some(Item::Leprechaun) => 6,
        Some(Item::Lasso) => 7,
        Some(Item::Tornado) => 8,
        Some(Item::Stampede) => 9,
        Some(Item::Haybale) => 10,
        Some(Item::Pigeon) => 11,
        Some(Item::Moonshine) => 12,
        Some(Item::GhostPepper(n)) => 12 + n.clamp(1, 3),
        Some(Item::MuleCurse) => 16,
        Some(Item::Ram) => 17,
        Some(Item::Pegasus) => 18,
        Some(Item::Firecracker) => 19,
        Some(Item::Ufo) => 20,
        Some(Item::WhoopieCushion) => 21,
    }
}

fn item_from(c: u8) -> Option<Item> {
    match c {
        1 => Some(Item::BearTrap),
        2 => Some(Item::BeanCan),
        3 => Some(Item::GoldenCarrot),
        4 => Some(Item::FlySwarm),
        5 => Some(Item::PoopBomb),
        6 => Some(Item::Leprechaun),
        7 => Some(Item::Lasso),
        8 => Some(Item::Tornado),
        9 => Some(Item::Stampede),
        10 => Some(Item::Haybale),
        11 => Some(Item::Pigeon),
        12 => Some(Item::Moonshine),
        13..=15 => Some(Item::GhostPepper(c - 12)),
        16 => Some(Item::MuleCurse),
        17 => Some(Item::Ram),
        18 => Some(Item::Pegasus),
        19 => Some(Item::Firecracker),
        20 => Some(Item::Ufo),
        21 => Some(Item::WhoopieCushion),
        _ => None,
    }
}

impl Horse {
    fn snap(&self) -> HorseSnap {
        HorseSnap {
            pos: self.pos.to_array(),
            heading: self.heading,
            move_h: self.move_h,
            speed: self.speed,
            health: self.health,
            energy: self.energy,
            gas: self.gas,
            t: [
                self.spur_t,
                self.fart_t,
                self.pad_t,
                self.rocket_t,
                self.blind_t,
                self.trap_t,
                self.fall_t,
                self.buffalo_t,
                self.buffalo_cd,
                self.kick_cd,
                self.kick_anim,
                self.shoot_anim,
                self.gun_cd,
                self.drift_t,
                self.flies_t,
                self.invuln_t,
                self.spur_cd,
                self.wall_cd,
                self.jump_t,
                self.lep_t,
                self.spin_t,
                self.drunk_t,
                self.mule_t,
            ],
            drift_dir: self.drift_dir,
            steer: self.ctl.steer,
            progress: self.progress,
            flags: self.nitrous_on as u8 | (self.drifting as u8) << 1 | (self.spur_n.min(7)) << 2,
            item: item_code(self.item),
            lap: self.lap as i16,
            finished: self.finished,
            dealt: [self.dealt[0] as u16, self.dealt[1] as u16, self.dealt[2] as u16],
            falls: self.falls as u16,
            human: self.human,
            score: self.score,
            x: HorseSnapExtra {
                wings_t: self.wings_t,
                gold_t: self.gold_t,
                dance_t: self.dance_t,
                trick: self.trick,
                style: self.style,
                launch: [self.launch_t, self.launch_dur, self.launch_peak, self.launch_base],
                deck: self.deck,
                bumped_t: self.bumped_t,
                panic_t: self.panic_t,
                fear: self.fear,
                lock_k: self.lock_k,
                aim: self.aim,
                nod: self.nod,
                eliminated: self.eliminated,
                doomed: self.doomed,
                item2: item_code(self.item2),
                weapon: self.stats.weapon,
                form: self.stats.form,
                rev: self.rev,
                on: self.on.map(|b| b as u8),
                yaw: self.yaw,
            },
        }
    }

    /// Online, your own horse turns the moment you steer (same sums as horse_physics).
    fn steer_locally(&mut self, dt: f32, chariot: bool, pace: f32) {
        let st = self.stats;
        let mut turn = turn_rate(st.handling, self.speed, self.drifting, pace);
        if self.plowing() {
            turn *= 0.8;
        }
        let dq = ((st.handling - 1.8) / 2.4 + st.drift_grip).clamp(0.0, 1.0);
        let mut steer = self.ctl.steer;
        if self.drifting {
            turn *= (0.95 + dq) * if chariot { CHARIOT_SLIDE } else { 1.0 };
            steer = (self.drift_dir * (0.18 + 0.35 * dq) + steer * (0.6 + 0.3 * dq)).clamp(-1.5, 1.5);
        }
        let grip = ((self.speed.abs() + 2.0) / 8.0).min(1.0) * if self.speed >= 0.0 { 1.0 } else { -1.0 };
        self.heading -= steer * turn * dt * grip;
        let rate = if self.drifting { (1.1 + 2.2 * dq) * if chariot { 0.75 } else { 1.0 } } else { 14.0 };
        self.move_h += wrap(self.heading - self.move_h) * (rate * dt).min(1.0);
    }

    fn apply_snap(&mut self, s: &HorseSnap) {
        // Smoothly pull our dead-reckoned position toward the host's; snap if way off (resets, knockbacks).
        let target = Vec2::from_array(s.pos);
        let err = target - self.pos;
        if err.length() > 6.0 {
            self.pos = target;
        } else {
            self.pos += err * 0.5;
        }
        let pull = if self.is_player && wrap(s.heading - self.heading).abs() < 0.9 { 0.2 } else { 0.6 };
        self.heading += wrap(s.heading - self.heading) * pull;
        self.move_h += wrap(s.move_h - self.move_h) * pull;
        self.speed = s.speed;
        self.health = s.health;
        self.energy = s.energy;
        self.gas = s.gas;
        let t = s.t;
        self.spur_t = t[0];
        self.fart_t = t[1];
        self.pad_t = t[2];
        self.rocket_t = t[3];
        self.blind_t = t[4];
        self.trap_t = t[5];
        self.fall_t = t[6];
        self.buffalo_t = t[7];
        self.buffalo_cd = t[8];
        self.kick_cd = t[9];
        self.kick_anim = t[10];
        self.shoot_anim = t[11];
        self.gun_cd = t[12];
        self.drift_t = t[13];
        self.flies_t = t[14];
        self.invuln_t = t[15];
        self.spur_cd = t[16];
        self.wall_cd = t[17];
        self.jump_t = t[18];
        self.lep_t = t[19];
        self.spin_t = t[20];
        self.drunk_t = t[21];
        self.mule_t = t[22];
        self.drift_dir = s.drift_dir;
        if !self.is_player {
            self.ctl.steer = s.steer;
        }
        self.progress = s.progress;
        self.nitrous_on = s.flags & 1 != 0;
        self.drifting = s.flags & 2 != 0;
        self.spur_n = (s.flags >> 2) & 7;
        self.item = item_from(s.item);
        self.lap = s.lap as i32;
        self.finished = s.finished;
        self.dealt = [s.dealt[0] as u32, s.dealt[1] as u32, s.dealt[2] as u32];
        self.falls = s.falls as u32;
        self.human = s.human;
        self.score = s.score;
        let x = s.x;
        self.wings_t = x.wings_t;
        self.gold_t = x.gold_t;
        self.dance_t = x.dance_t;
        self.trick = x.trick;
        self.style = x.style;
        [self.launch_t, self.launch_dur, self.launch_peak, self.launch_base] = x.launch;
        self.deck = x.deck;
        self.bumped_t = x.bumped_t;
        self.panic_t = x.panic_t;
        self.fear = x.fear;
        self.lock_k = x.lock_k;
        if !self.is_player {
            self.aim = x.aim;
            self.nod = x.nod;
        }
        self.eliminated = x.eliminated;
        self.doomed = x.doomed;
        self.item2 = item_from(x.item2);
        self.stats.weapon = x.weapon;
        self.stats.form = x.form;
        self.rev = x.rev;
        self.on = x.on.map(|b| b as usize);
        self.yaw = x.yaw;
    }
}

/// Host: package the world ~30 times a second for the net layer to broadcast.
#[allow(clippy::too_many_arguments)]
pub fn host_snapshot(
    time: Res<Time>,
    mut net: ResMut<Net>,
    race: Res<RaceState>,
    horses: Query<&Horse>,
    traps: Query<&Trap>,
    bullets: Query<&Bullet>,
    poops: Query<(&Poop, Option<&Thrown>)>,
    pickups: Query<&Pickup>,
    hurdles: Query<&Hurdle>,
    cows: Query<&RoadCow>,
    mut shake: ResMut<CamShake>,
    mut timer: Local<f32>,
    item_ents: Query<&crate::items::ItemEnt>,
    ufos: Query<&crate::items::UfoStrike>,
    sfx: Res<SfxQueue>,
) {
    if !net.is_host() {
        return;
    }
    *timer += time.delta_secs();
    if *timer < 1.0 / 30.0 {
        return;
    }
    *timer = 0.0;
    let mut hs: Vec<(usize, HorseSnap)> = horses.iter().map(|h| (h.roster_idx, h.snap())).collect();
    hs.sort_by_key(|x| x.0);
    let n_pick = pickups.iter().map(|p| p.index + 1).max().unwrap_or(0);
    let mut eaten = vec![0u8; n_pick.div_ceil(8)];
    for p in &pickups {
        if !p.active {
            eaten[p.index / 8] |= 1 << (p.index % 8);
        }
    }
    net.outgoing_snapshot = Some(Snapshot {
        time: race.time,
        countdown: race.countdown,
        started: race.started,
        horses: hs.into_iter().map(|x| x.1).collect(),
        traps: traps.iter().map(|t| (t.id, t.pos.to_array())).collect(),
        bullets: bullets.iter().map(|b| (b.id, b.pos.to_array(), b.vel.to_array())).collect(),
        poops: poops.iter().map(|(p, k)| (p.id, p.pos.to_array(), p.vel.to_array(), k.map_or(0, |k| k.0))).collect(),
        eaten,
        hurdles_down: {
            let n = hurdles.iter().map(|h| h.index + 1).max().unwrap_or(0);
            let mut v = vec![0u8; n.div_ceil(8)];
            for h in hurdles.iter().filter(|h| h.down) {
                v[h.index / 8] |= 1 << (h.index % 8);
            }
            v
        },
        cows_down: cows.iter().filter(|c| c.down).fold(0u8, |m, c| m | (1 << c.index.min(7))),
        shake: shake.2,
        items: item_ents.iter().map(|i| i.snap()).collect(),
        elim_t: race.elim_t,
        ufos: ufos.iter().map(|u| u.snap()).collect(),
        sounds: sfx.to_send(),
    });
    shake.2 = [0.0; 8];
}

/// Host: turn the latest network input of each remote human into their horse's controls.
pub fn host_apply_inputs(mut net: ResMut<Net>, mut horses: Query<&mut Horse>) {
    if !net.is_host() {
        return;
    }
    for mut h in &mut horses {
        if !h.human || h.slot == net.local_slot() || h.finished.is_some() {
            continue;
        }
        let Some(inp) = net.inputs.get(&h.slot).copied() else { continue };
        let seen = net.seen_presses.entry(h.slot).or_insert(inp.presses);
        let edge = |k: usize| inp.presses[k] != seen[k];
        h.ctl = Control {
            throttle: inp.throttle,
            steer: inp.steer.clamp(-1.0, 1.0),
            nitrous: inp.nitrous,
            drift: inp.drift,
            spur: edge(0),
            use_item: edge(1),
            buffalo: edge(2),
            kick: edge(3),
            reset: edge(4),
            shoot: edge(5),
            jump: false,
            dance: edge(6),
        };
        h.aim = inp.aim.clamp(-3.0, 3.0);
        h.nod = inp.nod.clamp(-1.0, 1.0);
        *seen = inp.presses;
    }
}

/// Client: send our controls to the host (buttons as counters).
pub fn client_send_input(mut net: ResMut<Net>, horses: Query<&Horse>) {
    if !net.is_client() {
        return;
    }
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let c = h.ctl;
    for (k, on) in [c.spur, c.use_item, c.buffalo, c.kick, c.reset, c.shoot, c.dance].into_iter().enumerate() {
        if on {
            net.my_presses[k] = net.my_presses[k].wrapping_add(1);
        }
    }
    net.outgoing_input = Some(NetInput { throttle: c.throttle, steer: c.steer, nitrous: c.nitrous, drift: c.drift, presses: net.my_presses, aim: h.aim, nod: h.nod });
}

/// Client: dead-reckon between snapshots, then fold in the newest snapshot and spawn/despawn replicated things.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn client_apply_snapshot(
    mut commands: Commands,
    time: Res<Time>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut net: ResMut<Net>,
    mut race: ResMut<RaceState>,
    mut shake: ResMut<CamShake>,
    mut sfx: ResMut<SfxQueue>,
    mut horses: Query<(Entity, &mut Horse)>,
    traps: Query<(Entity, &Trap)>,
    mut bullets: Query<(Entity, &mut Bullet, &mut Transform), Without<Poop>>,
    mut poops: Query<(Entity, &mut Poop, &mut Transform, Option<&Thrown>), Without<Bullet>>,
    mut pickups: Query<(&mut Pickup, &mut Visibility)>,
    mut hurdles: Query<&mut Hurdle>,
    mut cows: Query<(&mut RoadCow, &mut HorseAnim), Without<Horse>>,
    track: Res<Track>,
) {
    if !net.is_client() {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    for (_, mut h) in &mut horses {
        if h.is_player && race.started && h.fall_t <= 0.0 && h.lep_t <= 0.0 && h.launch_t <= 0.0 {
            h.steer_locally(dt, race.chariot, race.pace());
        }
        if h.fall_t <= 0.0 && h.trap_t <= 0.0 {
            let f = fwd(h.move_h);
            let sp = h.speed;
            h.pos += f * sp * dt;
        }
        // keep the track index current (camera, AI autoplay and audio use it)
        let i = track.nearest(h.pos, h.idx);
        h.idx = i;
        if let Some(br) = h.on.and_then(|b| track.branches.get(b)) {
            h.bidx = br.nearest(h.pos, h.bidx);
        }
    }
    for (_, mut b, mut tr) in &mut bullets {
        let v = b.vel;
        b.pos += v * dt;
        tr.translation = b.pos;
    }
    let t = time.elapsed_secs();
    for (_, mut p, mut tr, _) in &mut poops {
        p.vel.y -= 32.0 * dt;
        let v = p.vel;
        p.pos += v * dt;
        tr.translation = p.pos;
        tr.rotation = Quat::from_rotation_y(t * 9.0);
    }

    let Some(snap) = net.incoming_snapshot.take() else { return };
    race.time = snap.time;
    race.countdown = snap.countdown;
    race.started = snap.started;
    race.elim_t = snap.elim_t;
    shake.0 += snap.shake[(net.local_slot() as usize).min(7)];
    net.item_snap = Some(snap.items.clone());
    net.ufo_snap = Some(snap.ufos.clone());
    sfx.receive(&snap.sounds);
    let mut by_idx: Vec<Entity> = vec![Entity::PLACEHOLDER; snap.horses.len()];
    for (e, mut h) in &mut horses {
        let Some(s) = snap.horses.get(h.roster_idx) else { continue };
        by_idx[h.roster_idx] = e;
        let (old_health, old_fart, old_buff, old_spur, old_rev) = (h.health, h.fart_t, h.buffalo_t, h.spur_t, h.rev);
        h.apply_snap(s);
        if old_rev > LAUNCH.0 - 0.1 && h.rev <= 0.0 && h.speed > 5.0 {
            slam(&mut commands, &fx, &ma, h.pos);
        }
        if h.health < old_health - 4.0 {
            debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 2.0), 8, 8.0);
        }
        if h.fart_t > old_fart + 0.5 {
            let at = h.pos - fwd(h.heading) * 3.0;
            spawn_cloud(&mut commands, &fx, &ma, e, at, 4.5 * h.stats.fart_scale, 5.0, 0.0);
        }
        if h.spur_t > old_spur + 0.5 {
            spur_fx(&mut commands, &fx, &ma, h.pos, h.heading);
        }
        if h.buffalo_t > old_buff + 1.0 {
            debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 1.5), 14, 8.0);
        }
    }
    let owner = by_idx.first().copied().unwrap_or(Entity::PLACEHOLDER);

    // traps
    for (e, tr) in &traps {
        if !snap.traps.iter().any(|(id, _)| *id == tr.id) {
            commands.entity(e).despawn();
            debris_burst(&mut commands, &fx, &ma, gv3(tr.pos, 0.5), 6, 6.0);
        }
    }
    for (id, p) in &snap.traps {
        if !traps.iter().any(|(_, t)| t.id == *id) {
            spawn_trap(&mut commands, &fx, &ma, *id, owner, Vec2::from_array(*p));
        }
    }
    // bullets
    for (e, mut b, _) in &mut bullets {
        match snap.bullets.iter().find(|x| x.0 == b.id) {
            Some((_, p, v)) => {
                b.pos = Vec3::from_array(*p);
                b.vel = Vec3::from_array(*v);
            }
            None => commands.entity(e).despawn(),
        }
    }
    for (id, p, v) in &snap.bullets {
        if !bullets.iter().any(|(_, b, _)| b.id == *id) {
            let pos = Vec3::from_array(*p);
            let vel = Vec3::from_array(*v);
            spawn_bullet(&mut commands, &fx, &ma, *id, owner, pos, vel);
            muzzle_fx(&mut commands, &fx, &ma, pos, vel.normalize_or_zero());
        }
    }
    // poops
    for (e, mut pp, _, thrown) in &mut poops {
        match snap.poops.iter().find(|x| x.0 == pp.id) {
            Some((_, p, v, _)) => {
                pp.pos = Vec3::from_array(*p);
                pp.vel = Vec3::from_array(*v);
            }
            None => {
                let p2 = Vec2::new(pp.pos.x, pp.pos.z);
                commands.entity(e).despawn();
                match thrown.map_or(0, |k| k.0) {
                    3 => crate::crackers::blast(&mut commands, &fx, &ma, gv3(p2, 1.0), 1.0),
                    4 => crate::crackers::blast(&mut commands, &fx, &ma, gv3(p2, 1.0), 0.6),
                    _ => {
                        poop_blast_fx(&mut commands, &fx, &ma, p2);
                        spawn_cloud(&mut commands, &fx, &ma, owner, p2, 5.0, 3.0, 0.0);
                    }
                }
            }
        }
    }
    for (id, p, v, kind) in &snap.poops {
        if !poops.iter().any(|(_, pp, ..)| pp.id == *id) {
            spawn_poop(&mut commands, &fx, &ma, *id, owner, Vec3::from_array(*p), Vec3::from_array(*v), None, *kind);
        }
    }
    // pickups
    for (mut pk, mut vis) in &mut pickups {
        let gone = snap.eaten.get(pk.index / 8).is_some_and(|b| b & (1 << (pk.index % 8)) != 0);
        pk.active = !gone;
        *vis = if gone { Visibility::Hidden } else { Visibility::Inherited };
    }
    for mut hd in &mut hurdles {
        let down = snap.hurdles_down.get(hd.index / 8).is_some_and(|b| b & (1 << (hd.index % 8)) != 0);
        if down && !hd.down {
            hd.down = true;
            debris_burst(&mut commands, &fx, &ma, gv3(hd.pos, 0.8), 8, 7.0);
        }
    }
    for (mut cow, mut anim) in &mut cows {
        if snap.cows_down & (1 << cow.index.min(7)) != 0 && !cow.down {
            cow.down = true;
            anim.graze = false;
            anim.dead = true;
            debris_burst(&mut commands, &fx, &ma, gv3(cow.pos, 1.2), 14, 9.0);
        }
    }
}
/// Crossing a standing hurdle section: clear it if high enough, otherwise flatten it (it stays down) and pay for it.
#[allow(clippy::too_many_arguments)]
fn hurdle_hits(
    mut commands: Commands,
    track: Res<Track>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    race: Res<RaceState>,
    mut callout: ResMut<Callout>,
    mut shake: ResMut<CamShake>,
    mut sfx: ResMut<SfxQueue>,
    mut horses: Query<&mut Horse>,
    mut hurdles: Query<&mut Hurdle>,
) {
    for mut h in &mut horses {
        let now = h.progress.rem_euclid(track.len);
        let prev = h.prev_prog;
        h.prev_prog = now;
        if !race.started || prev < 0.0 || now < prev || now - prev > 40.0 || h.fall_t > 0.0 || h.on.is_some() {
            continue;
        }
        for mut hd in &mut hurdles {
            if hd.down || !(prev < hd.s && now >= hd.s) {
                continue;
            }
            let lat = (h.pos - hd.pos).dot(normal(hd.tan)) + (hd.lo + hd.hi) * 0.5;
            if lat < hd.lo - 0.4 || lat > hd.hi + 0.4 {
                continue;
            }
            if h.air() > HURDLE_CLEAR || h.invuln_t > 0.0 {
                if h.human && h.air() > HURDLE_CLEAR {
                    callout.say_to(h.slot, pick(&["CLEAN JUMP!", "majestic.", "the horse has wings (it doesn't)", "HOOVES UP!"]), GOLD, 0.7);
                }
                continue;
            }
            hd.down = true;
            let ow = h.stats.ram();
            h.health -= HURDLE_DAMAGE * ow;
            h.speed *= 1.0 - 0.45 * ow;
            h.trap_t = h.trap_t.max(0.45 * ow);
            debris_burst(&mut commands, &fx, &ma, gv3(hd.pos, 0.8), 10, 8.0);
            sfx.0.push((Sfx::Snap, hd.pos));
            if h.human {
                sfx.0.push((Sfx::Bunch, hd.pos));
            }
            if h.human {
                shake.add(h.slot, 0.7);
                callout.say_to(h.slot, pick(&["TOO SLOW TO JUMP IT", "HURDLE: DEMOLISHED. (get a run-up)", "*clatter* OW", "that was a hurdle, not a suggestion"]), RED, 1.4);
            }
            if auto_log() {
                println!("[horse] hurdle knocked: {} air={:.2}", h.name, h.air());
            }
            break;
        }
    }
}

fn animate_hurdles(time: Res<Time>, mut q: Query<(&mut Hurdle, &mut Transform)>) {
    let dt = time.delta_secs();
    for (mut hd, mut tr) in &mut q {
        if hd.down && hd.fall < 1.0 {
            hd.fall = (hd.fall + dt * 5.0).min(1.0);
            // tips over forward, ends up flat on the dirt (and stays there)
            let a = hd.fall * 1.45;
            tr.rotation = Quat::from_rotation_y(hd.yaw) * Quat::from_rotation_x(a);
            tr.translation.y = ground(hd.pos) + 0.05 * hd.fall;
        }
    }
}
/// Ploughing into a grazing cow: big hit, big slowdown, cow keels over for the rest of the race.
#[allow(clippy::too_many_arguments)]
fn cow_hits(
    mut commands: Commands,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut sfx: ResMut<SfxQueue>,
    mut horses: Query<&mut Horse>,
    mut cows: Query<(&mut RoadCow, &mut HorseAnim), Without<Horse>>,
) {
    if !race.started {
        return;
    }
    for mut h in &mut horses {
        if h.fall_t > 0.0 {
            continue;
        }
        for (mut cow, mut anim) in &mut cows {
            if cow.down || h.pos.distance(cow.pos) > COW_R + 0.8 * h.stats.scale {
                continue;
            }
            if h.air() > COW_CLEAR || h.invuln_t > 0.0 {
                continue;
            }
            cow.down = true;
            anim.graze = false;
            anim.dead = true;
            let ow = h.stats.ram();
            h.health -= COW_DAMAGE * ow;
            h.speed *= 1.0 - 0.65 * ow;
            h.trap_t = h.trap_t.max(0.6 * ow);
            debris_burst(&mut commands, &fx, &ma, gv3(cow.pos, 1.2), 14, 9.0);
            sfx.0.push((Sfx::Boom, cow.pos));
            if h.human {
                sfx.0.push((Sfx::Bunch, cow.pos));
            }
            if h.human {
                shake.add(h.slot, 1.2);
                callout.say_to(h.slot, pick(&["TOO SLOW TO JUMP THE COW", "MOO-RDER", "the cow did not consent to this", "cow: tipped. horse: hurt."]), RED, 1.8);
            } else {
                feed.push(format!("{} ran over a cow. {}", h.name, pick(&["The cow is fine.", "Udderly tragic.", "Moo."])));
            }
            if auto_log() {
                println!("[horse] cow hit: {} air={:.2}", h.name, h.air());
            }
            if h.health <= 0.0 {
                knock_down(&mut h, &mut race, &mut callout, &mut feed);
            }
            break;
        }
    }
}
/// Spurred: blood flicks off both flanks. Bigger, nastier spurs = more of it.
/// Spurred: a jingle of gold sparks off both heels and a kick of dust behind.
fn spur_fx(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, pos: Vec2, heading: f32) {
    let mut rng = rand::thread_rng();
    let f = fwd(heading);
    let side = Vec2::new(-f.y, f.x);
    for k in 0..18 {
        let s = if k % 2 == 0 { 1.0 } else { -1.0 };
        let p = pos + side * 0.8 * s - f * 0.2;
        let v = v3(side * s, 0.0) * rng.gen_range(2.0..5.0) + Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(2.0..6.0), rng.gen_range(-1.0..1.0)) - v3(f, 0.0) * 4.0;
        let m = if k % 3 == 0 { &fx.spark2 } else { &fx.gold };
        spawn_dust(commands, &ma.sphere, m, gv3(p, 1.6), v, rng.gen_range(0.04..0.09), rng.gen_range(0.3..0.6), 14.0);
    }
    for _ in 0..5 {
        let p = pos - f * 1.8 + side * rng.gen_range(-0.8..0.8);
        let v = Vec3::new(rng.gen_range(-1.5..1.5), rng.gen_range(1.0..3.0), rng.gen_range(-1.5..1.5)) - v3(f, 0.0) * 5.0;
        spawn_dust(commands, &ma.sphere, &fx.puff, gv3(p, 0.5), v, rng.gen_range(0.7..1.1), 0.8, 0.0);
    }
}

#[allow(dead_code)]
fn blood_fx(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, pos: Vec2, heading: f32, amount: f32) {
    let mut rng = rand::thread_rng();
    let f = fwd(heading);
    let side = Vec2::new(-f.y, f.x);
    let n = (6.0 + 22.0 * amount.clamp(0.2, 1.2)) as usize;
    for k in 0..n {
        let s = if k % 2 == 0 { 1.0 } else { -1.0 };
        let p = pos + side * 0.75 * s - f * 0.2;
        let v = v3(side * s, 0.0) * rng.gen_range(2.0..6.0) + Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(1.5..5.0), rng.gen_range(-1.0..1.0)) - v3(f, 0.0) * 3.0;
        let m = &fx.blood[rng.gen_range(0..fx.blood.len())];
        spawn_dust(commands, &ma.sphere, m, gv3(p, 1.7), v, rng.gen_range(0.06..0.16) * (0.6 + 0.4 * amount), rng.gen_range(0.5..0.9), 22.0);
    }
}
