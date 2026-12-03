//! All audio: procedurally synthesized SFX + banjo hoedown music, placeholder announcer
//! voice clips (Windows TTS, embedded), and the systems that trigger them from game state.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use bevy::audio::{PlaybackMode, Volume};
use bevy::prelude::*;
use rand::seq::SliceRandom;
use rand::Rng;

use crate::data::LAPS;
use crate::model::HorseAnim;
use crate::race::{Callout, Feed, Horse, RaceState, NUM_RACERS};
use crate::GameState;

const SR: u32 = 22050;

pub struct AudioFxPlugin;

impl Plugin for AudioFxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Sounds>()
            .init_resource::<SfxQueue>()
            .init_resource::<Announcer>()
            .add_systems(Startup, start_muted)
            .add_systems(Update, (music, toggle_mute))
            .add_systems(Update, title_speech.run_if(in_state(GameState::BreedSelect)))
            .add_systems(OnEnter(GameState::Race), reset_race_audio)
            .add_systems(Update, (race_sounds, taunts, rival_replies).run_if(in_state(GameState::Race)));
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sfx {
    Boom,
    /// A poop bomb lands: less bang, more splat.
    Poop,
    Snap,
    Thud,
    /// You ran into a hurdle / cow: "That's a bunch of horse."
    Bunch,
    /// Whoopie cushion.
    Fart,
}

/// Sounds requested by gameplay code that can't be inferred from horse state.
/// The first list is the simulation's: online, the host plays it and sends it to everyone (a client's own
/// guesses are ignored). The second is only ever heard on this machine.
#[derive(Resource, Default)]
pub struct SfxQueue(pub Vec<(Sfx, Vec2)>, pub Vec<(Sfx, Vec2)>, pub SfxLog);

#[derive(Default)]
pub struct SfxLog {
    next: u32,
    /// Host: the last moment's sounds, repeated in every snapshot so a lost packet can't swallow one.
    recent: Vec<(u32, Sfx, Vec2, f32)>,
    /// Client: the newest one already heard.
    heard: u32,
}

impl SfxQueue {
    pub fn to_send(&self) -> Vec<(u32, Sfx, [f32; 2])> {
        self.2.recent.iter().map(|(i, k, p, _)| (*i, *k, p.to_array())).collect()
    }
    pub fn receive(&mut self, list: &[(u32, Sfx, [f32; 2])]) {
        for (i, k, p) in list {
            if *i > self.2.heard {
                self.1.push((*k, Vec2::from_array(*p)));
            }
        }
        self.2.heard = list.iter().map(|x| x.0).fold(self.2.heard, u32::max);
    }
}

#[derive(Resource, Default)]
struct Announcer {
    cooldown: f32,
}

#[derive(Component)]
struct MusicPlayer;

pub const TAUNTS: [&str; 10] = [
    "Eat my dust, city slicker!",
    "Your horse runs like a three-legged coffee table!",
    "I've seen faster molasses in January!",
    "Y'all better go get a tractor!",
    "YEE HAW! Kiss my saddle!",
    "My grandma's mule could whoop you!",
    "That horse ain't fast, it's just loud!",
    "Well, bless your heart.",
    "Hold my beer and watch this!",
    "Nice horse. Did it come with training wheels?",
];

#[derive(Resource)]
pub struct Sounds {
    farts: Vec<Handle<AudioSource>>,
    fart_small: Vec<Handle<AudioSource>>,
    rocket: Handle<AudioSource>,
    gun: Vec<Handle<AudioSource>>,
    boom: Vec<Handle<AudioSource>>,
    whip: Handle<AudioSource>,
    whinny: Vec<Handle<AudioSource>>,
    clops: Vec<Handle<AudioSource>>,
    whoosh: Handle<AudioSource>,
    buzz: Handle<AudioSource>,
    snap: Handle<AudioSource>,
    munch: Handle<AudioSource>,
    bling: Handle<AudioSource>,
    carrot: Handle<AudioSource>,
    beep: Handle<AudioSource>,
    go: Handle<AudioSource>,
    moo: Vec<Handle<AudioSource>>,
    scream: Vec<Handle<AudioSource>>,
    ricochet: Handle<AudioSource>,
    yip: Handle<AudioSource>,
    bray: Handle<AudioSource>,
    screech: Handle<AudioSource>,
    bell: Handle<AudioSource>,
    cheer: Handle<AudioSource>,
    thud: Handle<AudioSource>,
    /// Country records (assets/music): races shuffle through `RACE_MUSIC`, the menus through `MENU_MUSIC`.
    race_music: Vec<(Handle<AudioSource>, f32)>,
    menu_music: Vec<(Handle<AudioSource>, f32)>,
    voice: HashMap<&'static str, Handle<AudioSource>>,
    taunts: Vec<Handle<AudioSource>>,
    /// Rivals' catchphrases, by RIVAL_PHRASES index.
    rivals: Vec<Handle<AudioSource>>,
}

macro_rules! voice {
    ($name:literal) => {
        ($name, &include_bytes!(concat!("../assets/voice/", $name, ".wav"))[..])
    };
}

/// How loud the music plays.
const MUSIC_DB: f32 = -18.0;
/// Tracks and their average level in dB, so they can all play equally loud (the 1925 records are very quiet).
const RACE_MUSIC: [(&str, f32); 11] = [
    ("hillbilly_swing", -16.7),
    ("guts_and_bourbon", -10.4),
    ("river_valley_breakdown", -13.4),
    ("corncob", -14.8),
    ("fireflies_and_stardust", -15.1),
    ("hyperfun", -24.6),
    ("still_pickin", -16.5),
    ("bama_country", -19.3),
    ("cripple_creek", -42.1),
    ("dixie_division", -34.4),
    ("sour_wood_mountains", -41.1),
];
const MENU_MUSIC: [(&str, f32); 5] = [("drankin_song", -17.8), ("cattails", -16.2), ("bama_country", -19.3), ("still_pickin", -16.5), ("sour_wood_mountains", -41.1)];

impl FromWorld for Sounds {

    fn from_world(world: &mut World) -> Self {
        // music and recorded effects (loaded before the synthesized sounds borrow the store)
        let server = world.resource::<AssetServer>().clone();
        let records = |names: &[(&str, f32)]| names.iter().map(|(n, db)| (server.load(format!("music/{n}.mp3")), 10f32.powf((MUSIC_DB - db) / 20.0))).collect::<Vec<(Handle<AudioSource>, f32)>>();
        let sfx = |n: &str| server.load(format!("sfx/{n}.wav"));
        let some = |n: &str, k: usize| (0..k).map(|i| sfx(&format!("{n}{i}"))).collect::<Vec<Handle<AudioSource>>>();
        let rivals: Vec<Handle<AudioSource>> = (0..crate::data::RIVAL_PHRASES.len()).map(|i| world.resource::<AssetServer>().load(format!("voice/rivals/{i}.wav"))).collect();
        let mut a = world.resource_mut::<Assets<AudioSource>>();
        let mut add = |s: Vec<f32>| a.add(AudioSource { bytes: Arc::from(wav(&s).into_boxed_slice()) });
        let farts = some("fart", 3);
        let fart_small = (0..3).map(|i| add(fart(0.18, 110.0 + 30.0 * i as f32, 10 + i))).collect();
        let rocket = add(rocket_roar());
        let gun = some("gun", 2);
        let boom = some("boom", 3);
        let whip = sfx("whip");
        let whinny = some("whinny", 4);
        let clops = (0..4).map(|i| add(clop(i))).collect();
        let whoosh = add(whoosh());
        let buzz = add(buzz());
        let snap = add(snap());
        let munch = sfx("munch");
        let bling = add(bling());
        let carrot = add(carrot_ready());
        let beep = add(tone(660.0, 0.18));
        let go = add(tone(990.0, 0.5));
        let moo = some("moo", 2);
        let screech = add(screech());
        let bell = sfx("bell");
        let cheer = sfx("cheer");
        let thud = sfx("fall");
        let mut voice = HashMap::new();
        let mut taunts = vec![];
        for (name, bytes) in [
            voice!("go"),
            voice!("fall1"),
            voice!("fall2"),
            voice!("rocket"),
            voice!("buffalo"),
            voice!("poop"),
            voice!("flies"),
            voice!("shot"),
            voice!("finallap"),
            voice!("win"),
            voice!("lose"),
            voice!("finish"),
            voice!("kick"),
            voice!("bunch"),
            voice!("carrot"),
            voice!("carrot2"),
        ] {
            voice.insert(name, a.add(AudioSource { bytes: Arc::from(bytes) }));
        }
        for bytes in [
            voice!("taunt0"),
            voice!("taunt1"),
            voice!("taunt2"),
            voice!("taunt3"),
            voice!("taunt4"),
            voice!("taunt5"),
            voice!("taunt6"),
            voice!("taunt7"),
            voice!("taunt8"),
            voice!("taunt9"),
        ] {
            taunts.push(a.add(AudioSource { bytes: Arc::from(bytes.1) }));
        }
        Sounds {
            farts,
            fart_small,
            rocket,
            gun,
            boom,
            whip,
            whinny,
            clops,
            whoosh,
            buzz,
            snap,
            munch,
            bling,
            carrot,
            beep,
            go,
            moo,
            screech,
            bell,
            cheer,
            thud,
            race_music: records(&RACE_MUSIC),
            menu_music: records(&MENU_MUSIC),
            scream: some("scream", 4),
            ricochet: sfx("ricochet"),
            yip: sfx("yip"),
            bray: sfx("bray"),
            voice,
            taunts,
            rivals,
        }
    }
}

pub(crate) fn play(commands: &mut Commands, h: &Handle<AudioSource>, vol: f32, speed: f32) {
    if vol < 0.03 {
        return;
    }
    commands.spawn((
        AudioPlayer::new(h.clone()),
        PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(vol), speed, ..default() },
    ));
}

fn rnd<T: Clone>(v: &[T]) -> T {
    v.choose(&mut rand::thread_rng()).unwrap().clone()
}

// ============================================================ systems

/// Autoplay test runs (and HORSE_MUTE=1) start silent.
fn start_muted(mut gv: ResMut<GlobalVolume>) {
    if std::env::var("HORSE_AUTOPLAY").is_ok() || std::env::var("HORSE_MUTE").is_ok() {
        gv.volume = Volume::Linear(0.0);
    }
}

/// M: mute / unmute everything, including sounds already playing.
fn toggle_mute(
    keys: Res<ButtonInput<KeyCode>>,
    mut gv: ResMut<GlobalVolume>,
    cp: Res<crate::catchphrase::Catchphrase>,
    state: Res<State<GameState>>,
    mut sinks: Query<(Entity, &mut AudioSink, Option<&MusicPlayer>)>,
    mut saved: Local<HashMap<Entity, Volume>>,
) {
    // M is a letter you might type into your catchphrase
    if !keys.just_pressed(KeyCode::KeyM) || cp.editing {
        return;
    }
    let muting = gv.volume.to_linear() > 0.0;
    if muting {
        gv.volume = Volume::Linear(0.0);
        saved.clear();
        for (e, mut s, _) in &mut sinks {
            saved.insert(e, s.volume());
            s.set_volume(Volume::Linear(0.0));
        }
    } else {
        gv.volume = Volume::Linear(1.0);
        for (e, mut s, music) in &mut sinks {
            if let Some(v) = saved.get(&e) {
                s.set_volume(*v);
            } else if music.is_some() {
                s.set_volume(Volume::Linear(if *state.get() == GameState::Race { 0.32 } else { 0.4 }));
            }
        }
        saved.clear();
    }
}

/// One record after another, shuffled, never the same one twice running.
fn music(mut commands: Commands, state: Res<State<GameState>>, sounds: Res<Sounds>, playing: Query<Entity, With<MusicPlayer>>, mut last: Local<(Option<bool>, Option<AssetId<AudioSource>>)>) {
    let is_race = *state.get() == GameState::Race;
    if last.0 == Some(is_race) {
        // (the player entity goes away when its record ends)
        if !playing.is_empty() {
            return;
        }
    } else {
        for e in &playing {
            commands.entity(e).despawn();
        }
    }
    last.0 = Some(is_race);
    let fresh: Vec<_> = if is_race { &sounds.race_music } else { &sounds.menu_music }.iter().filter(|(h, _)| Some(h.id()) != last.1).cloned().collect();
    let (track, gain) = rnd(&fresh);
    last.1 = Some(track.id());
    commands.spawn((
        AudioPlayer::new(track),
        PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(gain), ..default() },
        MusicPlayer,
    ));
}

#[derive(Default, Clone, Copy)]
struct Snap {
    spur_t: f32,
    fart_t: f32,
    gun_cd: f32,
    trap_t: f32,
    fall_t: f32,
    rocket_t: f32,
    buffalo_t: f32,
    flies_t: f32,
    mule_t: f32,
    pad_t: f32,
    kick_anim: f32,
    gas: f32,
    has_item: bool,
    carrot_full: bool,
    lap: i32,
    finished: bool,
}

#[derive(Default)]
struct RaceAudioState {
    snaps: HashMap<Entity, Snap>,
    last_count: i32,
    last_out: i32,
    started: bool,
    clop_step: i64,
    nitro_t: f32,
    screech_t: f32,
    buzz_t: f32,
}

fn reset_race_audio(mut ann: ResMut<Announcer>, mut q: ResMut<SfxQueue>) {
    ann.cooldown = 0.0;
    *q = SfxQueue(vec![], vec![], SfxLog { next: q.2.next, ..default() });
}

#[allow(clippy::too_many_arguments)]
fn race_sounds(
    mut commands: Commands,
    time: Res<Time>,
    sounds: Res<Sounds>,
    race: Res<RaceState>,
    mut queue: ResMut<SfxQueue>,
    mut ann: ResMut<Announcer>,
    horses: Query<(Entity, &Horse, &HorseAnim)>,
    mut st: Local<RaceAudioState>,
    net: Res<crate::net::Net>,
) {
    let dt = time.delta_secs();
    ann.cooldown -= dt;
    let announce = |commands: &mut Commands, key: &str, force: bool, ann: &mut Announcer| {
        if ann.cooldown > 0.0 && !force {
            return;
        }
        if let Some(h) = sounds.voice.get(key) {
            ann.cooldown = 4.0;
            play(commands, h, 1.0, 0.93);
        }
    };

    // countdown + start
    if !race.started {
        if race.time == 0.0 && race.countdown > 3.5 {
            st.snaps.clear();
            st.last_count = 99;
            st.started = false;
        }
        let c = race.countdown.ceil() as i32;
        if c != st.last_count && c <= 3 && c >= 1 {
            st.last_count = c;
            play(&mut commands, &sounds.beep, 0.6, 1.0);
        }
    } else if !st.started {
        st.started = true;
        play(&mut commands, &sounds.go, 0.6, 1.0);
        play(&mut commands, &sounds.yip, 0.6, 1.0);
        play(&mut commands, &rnd(&sounds.whinny), 0.5, 1.0);
        announce(&mut commands, "go", true, &mut ann);
    }

    // elimination round: the last five seconds tick down out loud
    let out = race.elim_t.ceil() as i32;
    if race.eliminator && race.started && race.finish_timer.is_none() && out != st.last_out {
        st.last_out = out;
        if (1..=5).contains(&out) {
            play(&mut commands, &sounds.beep, 0.45, 1.3);
        }
    }

    let player = horses.iter().find(|(_, h, _)| h.is_player).map(|(e, h, a)| (e, h.pos, h.place, a.phase, h.speed));
    let log = std::env::var_os("HORSE_SNDLOG").is_some();
    let Some((pe, ppos, pplace, _, _)) = player else { return };
    let mut rng = rand::thread_rng();


    for (e, h, _) in &horses {
        let is_p = e == pe;
        let d = h.pos.distance(ppos);
        let att = if is_p { 1.0 } else { (1.0 - d / 90.0).clamp(0.0, 1.0).powf(1.5) * 0.8 };
        let cur = Snap {
            spur_t: h.spur_t,
            fart_t: h.fart_t,
            gun_cd: h.gun_cd,
            trap_t: h.trap_t,
            fall_t: h.fall_t,
            rocket_t: h.rocket_t,
            buffalo_t: h.buffalo_t,
            flies_t: h.flies_t,
            mule_t: h.mule_t,
            pad_t: h.pad_t,
            kick_anim: h.kick_anim,
            gas: h.gas,
            has_item: h.item.is_some(),
            carrot_full: h.energy >= h.stats.max_energy,
            lap: h.lap,
            finished: h.finished.is_some(),
        };
        let Some(prev) = st.snaps.insert(e, cur) else { continue };
        let pitch = 1.0 / h.stats.scale.sqrt();
        if log {
            // for comparing what each player in an online race hears
            for (what, yes) in [
                ("spur", cur.spur_t > prev.spur_t + 0.5),
                ("fart", cur.fart_t > prev.fart_t + 0.5),
                ("gun", race.started && cur.gun_cd > prev.gun_cd + 1.0),
                ("hurt", cur.trap_t > prev.trap_t + 0.25),
                ("fall", cur.fall_t > 0.0 && prev.fall_t <= 0.0),
                ("rocket", cur.rocket_t > prev.rocket_t + 0.5),
                ("transform", cur.buffalo_t > prev.buffalo_t + 0.5),
                ("kick", cur.kick_anim <= 0.78 && prev.kick_anim > 0.78),
                ("mule", cur.mule_t > prev.mule_t + 0.5),
                ("flies", cur.flies_t > prev.flies_t + 0.5),
                ("pad", cur.pad_t > prev.pad_t + 0.3),
                ("gas", cur.gas > prev.gas + 5.0),
                ("item", cur.has_item && !prev.has_item),
                ("lap", cur.lap > prev.lap),
                ("finish", cur.finished && !prev.finished),
            ] {
                if yes {
                    println!("[snd] {what}");
                }
            }
        }

        if cur.spur_t > prev.spur_t + 0.5 && (is_p || d < 22.0) {
            play(&mut commands, &sounds.whip, 0.6 * att, rng.gen_range(0.9..1.1));
            if is_p || rng.gen_bool(0.3) {
                play(&mut commands, &rnd(&sounds.whinny), 0.45 * att, pitch * rng.gen_range(0.9..1.15));
            }
        }
        if cur.fart_t > prev.fart_t + 0.5 {
            play(&mut commands, &rnd(&sounds.farts), 0.9 * att, rng.gen_range(0.8..1.2));
        }
        if race.started && cur.gun_cd > prev.gun_cd + 1.0 {
            play(&mut commands, &rnd(&sounds.gun), 0.85 * att.max(if d < 150.0 { 0.25 } else { 0.0 }), rng.gen_range(0.9..1.1));
            if rng.gen_bool(0.4) {
                play(&mut commands, &sounds.ricochet, 0.4 * att, rng.gen_range(0.9..1.2));
            }
            if is_p && rng.gen_bool(0.35) {
                announce(&mut commands, "shot", false, &mut ann);
            }
        }
        if cur.trap_t > prev.trap_t + 0.25 && cur.fall_t <= 0.0 {
            play(&mut commands, &sounds.thud, 0.6 * att, rng.gen_range(0.85..1.1));
        }
        if cur.fall_t > 0.0 && prev.fall_t <= 0.0 {
            // the Wilhelm scream, obviously
            play(&mut commands, &rnd(&sounds.scream), 0.7 * att, rng.gen_range(0.95..1.08));
            play(&mut commands, &sounds.thud, 0.9 * att, 0.7);
            play(&mut commands, &rnd(&sounds.whinny), 0.6 * att, pitch * 0.7);
            if is_p || rng.gen_bool(0.25) {
                announce(&mut commands, if rng.gen_bool(0.5) { "fall1" } else { "fall2" }, is_p, &mut ann);
            }
        }
        if cur.rocket_t > prev.rocket_t + 0.5 {
            play(&mut commands, &sounds.rocket, 1.0 * att, rng.gen_range(0.9..1.05));
            if is_p || rng.gen_bool(0.3) {
                announce(&mut commands, "rocket", is_p, &mut ann);
            }
        }
        if cur.buffalo_t > prev.buffalo_t + 0.5 {
            // (the T-Rex and the train make their own noise: foley.rs)
            if !matches!(h.stats.form, crate::data::FORM_TREX | crate::data::FORM_TRAIN) {
                play(&mut commands, &rnd(&sounds.moo), 1.0 * att.max(0.3), if h.stats.form == crate::data::FORM_MOOSE { 1.35 } else { 1.0 });
            }
            if h.stats.form == crate::data::FORM_BUFFALO {
                announce(&mut commands, "buffalo", is_p, &mut ann);
            }
        }
        if cur.kick_anim > prev.kick_anim + 0.5 && is_p {
            announce(&mut commands, "kick", true, &mut ann);
        }
        // the hooves land a moment after the kick starts
        if cur.kick_anim <= 0.78 && prev.kick_anim > 0.78 {
            play(&mut commands, &sounds.thud, 1.0 * att, 0.55);
            play(&mut commands, &rnd(&sounds.boom), 0.35 * att, 1.6);
            play(&mut commands, &rnd(&sounds.whinny), 0.6 * att, pitch);
        }
        if cur.mule_t > prev.mule_t + 0.5 && (is_p || rng.gen_bool(0.25)) {
            play(&mut commands, &sounds.bray, 0.7 * att, rng.gen_range(0.9..1.15));
        }
        if is_p && cur.flies_t > prev.flies_t + 0.5 {
            announce(&mut commands, "flies", false, &mut ann);
            st.buzz_t = 0.0;
        }
        if is_p && cur.pad_t > prev.pad_t + 0.3 {
            play(&mut commands, &sounds.whoosh, 0.6, rng.gen_range(0.9..1.2));
        }
        if is_p && cur.gas > prev.gas + 5.0 {
            play(&mut commands, &sounds.munch, 1.5, rng.gen_range(0.9..1.2));
        }
        // carrot fully charged: crunch + rising two-note chime, so you know SHIFT is worth pressing
        if is_p && cur.carrot_full && !prev.carrot_full {
            play(&mut commands, &sounds.carrot, 0.6, 1.0);
            // (somebody small and excited, not the announcer)
            if let Some(v) = sounds.voice.get(if rng.gen_bool(0.5) { "carrot" } else { "carrot2" }) {
                play(&mut commands, v, 1.0, 1.0);
            }
        }
        if is_p && cur.has_item && !prev.has_item {
            play(&mut commands, &sounds.bling, 0.45, 1.0);
        }
        if is_p && cur.lap > prev.lap && cur.lap > 0 && cur.lap < LAPS {
            play(&mut commands, &sounds.bell, 1.2, 1.0);
            if cur.lap == LAPS - 1 {
                announce(&mut commands, "finallap", true, &mut ann);
            }
        }
        if is_p && cur.finished && !prev.finished {
            play(&mut commands, &sounds.cheer, 0.8, 1.0);
            let key = match pplace {
                1 => "win",
                p if p == NUM_RACERS => "lose",
                _ => "finish",
            };
            announce(&mut commands, key, true, &mut ann);
        }
    }

    // continuous-ish player sounds
    if let Some((_, h, _)) = horses.iter().find(|(e, _, _)| *e == pe) {
        st.nitro_t -= dt;
        if h.nitrous_on && st.nitro_t <= 0.0 {
            if race.chariot {
                st.nitro_t = 0.9;
                play(&mut commands, &sounds.rocket, 0.8, rng.gen_range(0.75..0.85));
            } else {
                st.nitro_t = 0.16;
                play(&mut commands, &rnd(&sounds.fart_small), 0.55, rng.gen_range(0.8..1.3));
            }
        }
        st.screech_t -= dt;
        st.buzz_t -= dt;
        if h.flies_t > 0.0 && st.buzz_t <= 0.0 {
            st.buzz_t = 1.4;
            play(&mut commands, &sounds.buzz, 0.5, rng.gen_range(0.95..1.1));
        }
    }

    let now = time.elapsed_secs();
    let q = &mut *queue;
    let mut heard = std::mem::take(&mut q.1);
    if net.is_client() {
        q.0.clear();
    }
    q.2.recent.retain(|r| now - r.3 < 0.4);
    for (kind, at) in q.0.drain(..) {
        q.2.next += 1;
        q.2.recent.push((q.2.next, kind, at, now));
        heard.push((kind, at));
    }
    for (kind, at) in heard {
        if log {
            println!("[snd] {kind:?}");
        }
        let d = at.distance(ppos);
        let att = (1.0 - d / 120.0).clamp(0.15, 1.0);
        match kind {
            Sfx::Boom => {
                let far = (1.0 - d / 170.0).clamp(0.0, 1.0);
                play(&mut commands, &rnd(&sounds.boom), 1.0 * far, rng.gen_range(0.9..1.1));
            }
            Sfx::Poop => {
                let att = (1.0 - d / 130.0).clamp(0.0, 1.0);
                play(&mut commands, &rnd(&sounds.boom), 0.6 * att, 1.2);
                play(&mut commands, &rnd(&sounds.farts), 0.9 * att, 0.6);
                if d < 60.0 && rng.gen_bool(0.5) {
                    announce(&mut commands, "poop", false, &mut ann);
                }
            }
            Sfx::Snap => play(&mut commands, &sounds.snap, 0.8 * att, rng.gen_range(0.95..1.05)),
            Sfx::Fart => play(&mut commands, &rnd(&sounds.farts), 1.0 * att, rng.gen_range(0.85..1.3)),
            Sfx::Thud => play(&mut commands, &sounds.thud, 0.7 * att, 1.0),
            Sfx::Bunch if d > 9.0 => {} // somebody else's hurdle
            Sfx::Bunch => announce(&mut commands, "bunch", true, &mut ann),
        }
    }
}

fn taunts(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    sounds: Res<Sounds>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut cd: Local<f32>,
    mut ai_t: Local<f32>,
    horses: Query<&Horse>,
    cp: Res<crate::catchphrase::Catchphrase>,
    bank: Res<crate::catchphrase::PhraseBank>,
    mut net: ResMut<crate::net::Net>,
    auto: Res<crate::AutoPlay>,
    mut auto_t: Local<f32>,
) {
    *cd -= time.delta_secs();
    let mut rng = rand::thread_rng();
    // Debug: autoplay with HORSE_PHRASE set shouts every ~8 s (to test online shouts).
    let mut auto_shout = false;
    if auto.0 && std::env::var("HORSE_PHRASE").is_ok() {
        *auto_t += time.delta_secs();
        if *auto_t > 8.0 {
            *auto_t = 0.0;
            auto_shout = true;
        }
    }
    // T: your own catchphrase (if you've recorded one), Y: a random stock taunt.
    // Online, the shout goes to everyone; they hear it in your voice clip, voiced on their machine.
    if (keys.just_pressed(KeyCode::KeyT) || auto_shout) && *cd <= 0.0 && cp.clip.is_some() {
        *cd = 2.5;
        let me = net.local_slot();
        net.shouted.push(me);
        callout.say(format!("\"{}\"", cp.text), Color::srgb(1.0, 0.75, 0.4), 2.5);
        cp.play(&mut commands);
        if net.active() {
            let slot = net.local_slot();
            net.out_shouts.push(crate::net::Shout { slot, taunt: None });
            println!("[horse] shout sent: catchphrase");
        }
    } else if keys.any_just_pressed([KeyCode::KeyT, KeyCode::KeyY]) && *cd <= 0.0 {
        *cd = 2.5;
        let me = net.local_slot();
        net.shouted.push(me);
        let i = rng.gen_range(0..TAUNTS.len());
        callout.say(format!("\"{}\"", TAUNTS[i]), Color::srgb(1.0, 0.75, 0.4), 2.2);
        play(&mut commands, &sounds.taunts[i], 1.0, rng.gen_range(0.96..1.04));
        if net.active() {
            let slot = net.local_slot();
            net.out_shouts.push(crate::net::Shout { slot, taunt: Some(i as u8) });
        }
    }
    // other riders shouting
    for sh in std::mem::take(&mut net.in_shouts) {
        net.shouted.push(sh.slot);
        let Some(p) = net.players.iter().find(|p| p.slot == sh.slot) else { continue };
        match sh.taunt {
            Some(i) if (i as usize) < TAUNTS.len() => {
                feed.lines.push((format!("{}: \"{}\"", p.name, TAUNTS[i as usize]), 6.0));
                play(&mut commands, &sounds.taunts[i as usize], 0.85, rng.gen_range(0.9..1.06));
            }
            Some(_) => {}
            None => {
                let text = crate::catchphrase::clean(&p.phrase);
                if text.is_empty() {
                    continue;
                }
                feed.lines.push((format!("{}: \"{}\"", p.name, text), 6.0));
                if let Some(h) = bank.clip(&text) {
                    crate::catchphrase::play_voice(&mut commands, h, 0.9);
                }
                println!("[horse] shout heard from {}: {}", p.name, text);
            }
        }
    }
    // rivals talk trash in the feed now and then
    *ai_t -= time.delta_secs();
    if *ai_t <= 0.0 {
        *ai_t = rng.gen_range(9.0..18.0);
        let rivals: Vec<&Horse> = horses.iter().filter(|h| !h.is_player && h.fall_t <= 0.0).collect();
        if let Some(h) = rivals.choose(&mut rng) {
            feed.push(format!("{}: \"{}\"", h.name, TAUNTS[rng.gen_range(0..TAUNTS.len())]));
        }
    }
}

// ============================================================ synthesis

pub(crate) struct Noise(pub u32);
impl Noise {
    pub(crate) fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

pub(crate) fn buf(secs: f32) -> Vec<f32> {
    vec![0.0; (secs * SR as f32) as usize]
}

pub(crate) fn t_of(i: usize) -> f32 {
    i as f32 / SR as f32
}

/// One-pole low-pass in place.
pub(crate) fn lowpass(s: &mut [f32], k: f32) {
    let mut y = 0.0;
    for x in s.iter_mut() {
        y += k * (*x - y);
        *x = y;
    }
}

pub(crate) fn normalize(s: &mut [f32], peak: f32) {
    let m = s.iter().fold(0.0f32, |m, x| m.max(x.abs())).max(1e-6);
    for x in s.iter_mut() {
        *x *= peak / m;
    }
}

pub(crate) fn wav(s: &[f32]) -> Vec<u8> {
    let n = s.len() as u32;
    let mut out = Vec::with_capacity(44 + s.len() * 2);
    let w32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
    let w16 = |o: &mut Vec<u8>, v: u16| o.extend_from_slice(&v.to_le_bytes());
    out.extend_from_slice(b"RIFF");
    w32(&mut out, 36 + n * 2);
    out.extend_from_slice(b"WAVEfmt ");
    w32(&mut out, 16);
    w16(&mut out, 1);
    w16(&mut out, 1);
    w32(&mut out, SR);
    w32(&mut out, SR * 2);
    w16(&mut out, 2);
    w16(&mut out, 16);
    out.extend_from_slice(b"data");
    w32(&mut out, n * 2);
    for x in s {
        w16(&mut out, ((x.clamp(-1.0, 1.0) * 32000.0) as i16) as u16);
    }
    out
}

fn fart(len: f32, base: f32, seed: u32) -> Vec<f32> {
    let mut s = buf(len);
    let mut n = Noise(0x9E37 + seed * 7919);
    let mut ph = 0.0;
    let n_len = s.len();
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let k = i as f32 / n_len as f32;
        let f = base * (1.0 + 0.35 * (TAU * 6.0 * t).sin() + 0.2 * n.next()) * (1.0 - 0.35 * k);
        ph += TAU * f / SR as f32;
        let sq = if ph.sin() > 0.2 { 1.0 } else { -0.6 };
        let rasp = 0.6 + 0.4 * (TAU * 33.0 * t).sin();
        let env = (t * 60.0).min(1.0) * (1.0 - k).powf(0.7);
        *x = (sq * 0.75 + n.next() * 0.35) * rasp * env;
    }
    lowpass(&mut s, 0.18);
    normalize(&mut s, 0.9);
    s
}

fn rocket_roar() -> Vec<f32> {
    let mut a = fart(2.2, 55.0, 99);
    let mut n = Noise(4242);
    let l = a.len();
    for (i, x) in a.iter_mut().enumerate() {
        let k = i as f32 / l as f32;
        *x += n.next() * 0.5 * (1.0 - k);
    }
    lowpass(&mut a, 0.25);
    normalize(&mut a, 0.95);
    a
}

fn clop(v: u32) -> Vec<f32> {
    let mut s = buf(0.09);
    let mut n = Noise(100 + v);
    let f = 240.0 + 45.0 * v as f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        *x = ((TAU * f * t).sin() * 0.7 + n.next() * 0.5) * (-t * 55.0).exp();
    }
    lowpass(&mut s, 0.5);
    normalize(&mut s, 0.8);
    s
}

fn whoosh() -> Vec<f32> {
    let mut s = buf(0.7);
    let mut n = Noise(9);
    let mut y = 0.0;
    let l = s.len();
    for (i, x) in s.iter_mut().enumerate() {
        let k = i as f32 / l as f32;
        let cut = 0.02 + 0.3 * (PI * k).sin();
        y += cut * (n.next() - y);
        *x = y * (PI * k).sin();
    }
    normalize(&mut s, 0.8);
    s
}

fn buzz() -> Vec<f32> {
    let mut s = buf(1.4);
    let mut n = Noise(13);
    let (mut p1, mut p2) = (0.0f32, 0.0f32);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let wob = 1.0 + 0.08 * (TAU * 3.0 * t).sin() + 0.03 * n.next();
        p1 = (p1 + 190.0 * wob / SR as f32).fract();
        p2 = (p2 + 197.0 * wob / SR as f32).fract();
        let am = 0.6 + 0.4 * (TAU * 5.0 * t + (TAU * 1.3 * t).sin()).sin();
        *x = ((p1 * 2.0 - 1.0) + (p2 * 2.0 - 1.0)) * am;
    }
    lowpass(&mut s, 0.35);
    normalize(&mut s, 0.6);
    s
}

fn snap() -> Vec<f32> {
    let mut s = buf(0.5);
    let mut n = Noise(1);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let metal = [1240.0, 1873.0, 2651.0, 3390.0].iter().map(|f| (TAU * f * t).sin()).sum::<f32>() * 0.25;
        *x = metal * (-t * 12.0).exp() + n.next() * (-t * 90.0).exp();
    }
    normalize(&mut s, 0.85);
    s
}

fn bling() -> Vec<f32> {
    let mut s = buf(0.45);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let f = if t < 0.08 { 880.0 } else if t < 0.16 { 1108.7 } else { 1318.5 };
        let lt = t % 0.08;
        *x = (TAU * f * t).sin() * (-lt * 10.0).exp() * if t > 0.16 { (-(t - 0.16) * 6.0).exp() } else { 1.0 };
    }
    normalize(&mut s, 0.6);
    s
}

/// Carrot charged: a crunchy bite, then a bright rising two-note ding.
fn carrot_ready() -> Vec<f32> {
    let mut s = buf(0.5);
    let mut seed: u32 = 0x9e37_79b9;
    let mut lp = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let n = (seed >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0;
        lp += (n - lp) * 0.35;
        // crunch: two quick noise bites
        let bite = |c: f32| if (t - c).abs() < 0.03 { (1.0 - (t - c).abs() / 0.03) * 0.9 } else { 0.0 };
        let mut v = lp * (bite(0.02) + bite(0.07));
        // ding-DING: G5 then D6, with a little square-ish edge
        for (start, f) in [(0.1f32, 784.0f32), (0.2, 1174.7)] {
            if t >= start {
                let lt = t - start;
                let ph = TAU * f * lt;
                v += (ph.sin() + 0.25 * (3.0 * ph).sin() + 0.4 * (2.0 * ph).sin()) * (-lt * 9.0).exp() * (lt * 400.0).min(1.0) * 0.7;
            }
        }
        *x = v;
    }
    normalize(&mut s, 0.6);
    s
}

fn tone(f: f32, len: f32) -> Vec<f32> {
    let mut s = buf(len);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        *x = ((TAU * f * t).sin() + 0.3 * (TAU * 2.0 * f * t).sin()) * (1.0 - t / len).powf(0.5) * (t * 200.0).min(1.0);
    }
    normalize(&mut s, 0.6);
    s
}

fn screech() -> Vec<f32> {
    let mut s = buf(0.5);
    let mut n = Noise(8);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let f = 1500.0 + 120.0 * (TAU * 23.0 * t).sin();
        *x = ((TAU * f * t).sin() * 0.4 + n.next() * 0.3) * (PI * t / 0.5).sin();
    }
    normalize(&mut s, 0.5);
    s
}

const MAJOR: [f32; 7] = [0.0, 2.0, 4.0, 5.0, 7.0, 9.0, 11.0];

struct Section {
    /// (root midi, minor) per bar, before the key shift
    prog: &'static [(f32, bool)],
    /// semitones up from G (key change)
    key: f32,
    /// 0 = intro (banjo + washboard), 1 = verse, 2 = bridge, 3 = breakdown, 4 = all-in finale
    kind: u8,
}

/// Rivals say their catchphrase, each in their own voice: whenever they use an item near you, and (the few
/// nearest, one after another) when somebody shouts. Item use is read off the horses, so it works online too.
fn rival_replies(
    mut commands: Commands,
    time: Res<Time>,
    sounds: Res<Sounds>,
    mut net: ResMut<crate::net::Net>,
    mut feed: ResMut<Feed>,
    horses: Query<(Entity, &Horse)>,
    mut queue: Local<Vec<(f32, Entity, usize)>>,
    mut held: Local<std::collections::HashMap<Entity, (Option<crate::race::Item>, f32)>>,
) {
    let dt = time.delta_secs();
    let ear = horses.iter().find(|(_, h)| h.is_player).map(|(_, h)| h.pos).unwrap_or_default();
    held.retain(|e, _| horses.contains(*e));
    for (e, h) in horses.iter().filter(|(_, h)| !h.human) {
        let (was, cd) = held.entry(e).or_insert((h.item, 0.0));
        *cd -= dt;
        let used = was.is_some() && *was != h.item;
        *was = h.item;
        if used && *cd <= 0.0 && h.eliminated.is_none() && h.pos.distance(ear) < 70.0 && !queue.iter().any(|q| q.1 == e) {
            if let Some(i) = crate::data::RIVAL_PHRASES.iter().position(|p| p.0 == h.name) {
                *cd = 3.0;
                queue.push((0.15, e, i));
            }
        }
    }
    if !net.shouted.is_empty() {
        for slot in std::mem::take(&mut net.shouted) {
            let Some((_, me)) = horses.iter().find(|(_, h)| h.human && h.slot == slot) else { continue };
            let mut near: Vec<(f32, Entity, usize)> = horses
                .iter()
                .filter(|(_, h)| !h.human && h.eliminated.is_none() && h.pos.distance(me.pos) < 45.0)
                .filter_map(|(e, h)| crate::data::RIVAL_PHRASES.iter().position(|p| p.0 == h.name).map(|i| (h.pos.distance(me.pos), e, i)))
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (k, (_, e, i)) in near.into_iter().take(4).enumerate() {
                if !queue.iter().any(|q| q.1 == e) {
                    queue.push((1.3 + 1.1 * k as f32, e, i));
                }
            }
        }
    }
    queue.retain_mut(|(t, e, i)| {
        *t -= dt;
        if *t > 0.0 {
            return true;
        }
        if let Ok((_, h)) = horses.get(*e) {
            let (name, phrase, ..) = crate::data::RIVAL_PHRASES[*i];
            feed.lines.push((format!("{name}: \"{phrase}\""), 5.0));
            play(&mut commands, &sounds.rivals[*i], (1.0 - h.pos.distance(ear) / 90.0).clamp(0.2, 1.0), 1.0);
        }
        false
    });
}

/// Title screen: the commentator explains what the game is about, at length, forever.
fn title_speech(mut commands: Commands, time: Res<Time>, assets: Res<AssetServer>, mut clips: Local<Vec<Handle<AudioSource>>>, mut next: Local<usize>, mut gap: Local<f32>, mut reminder: Local<u32>, talking: Query<(), With<TitleSpeech>>) {
    if clips.is_empty() {
        *clips = (0..crate::data::INTRO_LINES.len()).map(|i| assets.load(format!("voice/intro/{i}.wav"))).collect();
        *gap = 1.5;
    }
    if !talking.is_empty() {
        return;
    }
    *gap -= time.delta_secs();
    // every 5 to 9 animals he reminds you what it IS about
    let remind = *reminder == 1 && *next > 1;
    let clip = if remind { clips.len() - 1 } else { *next };
    if *gap > 0.0 || !assets.is_loaded(&clips[clip]) {
        return;
    }
    commands.spawn((
        AudioPlayer::new(clips[clip].clone()),
        PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(1.0), ..default() },
        TitleSpeech,
        DespawnOnExit(GameState::BreedSelect),
    ));
    debug!("title speech: {}", crate::data::INTRO_LINES[clip]);
    *gap = if *next == 0 { 0.7 } else { 0.45 };
    if remind || *reminder == 0 {
        *reminder = rand::thread_rng().gen_range(6..=10);
    }
    *reminder = (*reminder - 1).max(1);
    if !remind {
        *next = (*next + 1) % (clips.len() - 1);
    }
}

#[derive(Component)]
struct TitleSpeech;
