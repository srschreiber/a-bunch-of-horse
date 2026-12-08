//! The party items: Lasso, Tornado in a Jar, Stampede, Ghost Pepper, Haybale Wall, Dynamite Pigeon,
//! Moonshine. Plus slipstream drafting and the position-weighted item roll.
//!
//! Gameplay runs on the authority (offline / host). Every live item thing is an `ItemEnt`; the host sends
//! them in the snapshot and clients spawn matching visuals, so effects look the same everywhere.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::audio::{Sfx, SfxQueue};
use crate::data::Breed;
use crate::model::{HorseAnim, ModelAssets, Part, PartBase, PartKind};
use crate::net::Net;
use crate::race::*;
use crate::track::*;
use crate::GameState;

const GOLD: Color = Color::srgb(1.0, 0.85, 0.2);
const RED: Color = Color::srgb(1.0, 0.3, 0.25);
const ORANGE: Color = Color::srgb(1.0, 0.55, 0.15);
const WHITE: Color = Color::srgb(1.0, 1.0, 1.0);

pub struct ItemsPlugin;

impl Plugin for ItemsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ItemUses>()
            .add_systems(Startup, init_item_mats)
            .add_systems(Update, (ufo_strikes.run_if(crate::race::is_authority), client_ufos).run_if(in_state(GameState::Race)));
    }
}

/// Items used this frame (filled by horse_physics, consumed by apply_item_uses).
#[derive(Resource, Default)]
pub struct ItemUses(pub Vec<(Entity, Item)>);

/// Horse flies: how long the cloud hangs about, how big it is, and how long the flies stay on you.
const FLY_CLOUD_LIFE: f32 = 15.0;
const FLY_CLOUD_R: f32 = 6.5;
const FLY_TIME: f32 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FxKind {
    Rope,
    Tornado,
    Bull,
    Fire,
    Bale,
    Pigeon,
    Ram,
    Crackers,
    Cushion,
    /// A cloud of horse flies hanging over the road.
    Flies,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct ItemSnap {
    pub id: u32,
    pub kind: FxKind,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub aux: f32,
}

#[derive(Component)]
pub struct ItemEnt {
    pub id: u32,
    pub kind: FxKind,
    pub pos: Vec3,
    pub yaw: f32,
    /// Rope: owner roster idx * 32 + target roster idx. Others: free.
    pub aux: f32,
    owner: Option<Entity>,
    target: Option<Entity>,
    s: f32,
    lat: f32,
    speed: f32,
    life: f32,
    age: f32,
    hit: Vec<Entity>,
    warned: bool,
}

impl ItemEnt {
    fn new(id: u32, kind: FxKind, pos: Vec3, yaw: f32) -> Self {
        ItemEnt { id, kind, pos, yaw, aux: 0.0, owner: None, target: None, s: 0.0, lat: 0.0, speed: 0.0, life: 5.0, age: 0.0, hit: vec![], warned: false }
    }
    pub fn snap(&self) -> ItemSnap {
        ItemSnap { id: self.id, kind: self.kind, pos: self.pos.to_array(), yaw: self.yaw, aux: self.aux }
    }
}

/// A sub-part of an item visual that animates (tornado rings, pigeon wings, the rope, flames).
#[derive(Component)]
pub struct ItemPart {
    k: u8,
    i: usize,
}

#[derive(Resource)]
pub struct ItemMats {
    twister: Handle<StandardMaterial>,
    twister2: Handle<StandardMaterial>,
    pub(crate) rope: Handle<StandardMaterial>,
    hay: Handle<StandardMaterial>,
    twine: Handle<StandardMaterial>,
    straw: Handle<StandardMaterial>,
    straw_end: Handle<StandardMaterial>,
    tuft: Handle<StandardMaterial>,
    tuft2: Handle<StandardMaterial>,
    horn: Handle<StandardMaterial>,
    pigeon: Handle<StandardMaterial>,
    pigeon_dark: Handle<StandardMaterial>,
    beak: Handle<StandardMaterial>,
    pub(crate) dynamite: Handle<StandardMaterial>,
    scorch: Handle<StandardMaterial>,
    flame: Handle<StandardMaterial>,
    ufo_metal: Handle<StandardMaterial>,
    ufo_glass: Handle<StandardMaterial>,
    ufo_light: Handle<StandardMaterial>,
    alien: Handle<StandardMaterial>,
    pub beam: Handle<StandardMaterial>,
    cow_white: Handle<StandardMaterial>,
    cow_black: Handle<StandardMaterial>,
    cow_pink: Handle<StandardMaterial>,
}

fn init_item_mats(mut soft: ResMut<crate::gfx::Soft>, mut smokes: ResMut<Assets<crate::gfx::SmokeMaterial>>, mut commands: Commands, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
    let lit = |c: Color, r: f32| StandardMaterial { base_color: c, perceptual_roughness: r, ..default() };
    // Straw: long thin strands running along u, light and dark, with the odd green-ish stalk.
    let straw_tex = make_texture(&mut images, 256, 7, |u, v| {
        let a = vnoise(u * 0.12, v, 96, 11);
        let b = vnoise(u * 0.3, v, 48, 12);
        let c = vnoise(u * 2.0, v * 0.5, 16, 13);
        let s = (a * 0.55 + b * 0.35 + c * 0.1).clamp(0.0, 1.0);
        let dark = [0.55, 0.4, 0.16];
        let light = [1.0, 0.9, 0.55];
        let mut col = [0.0; 3];
        for i in 0..3 {
            col[i] = dark[i] + (light[i] - dark[i]) * s.powf(1.4);
        }
        if a > 0.82 {
            col = [col[0] * 0.85, col[1] * 0.95, col[2] * 0.6];
        }
        col
    });
    // Cut end of a bale: short chopped stalks, more speckled.
    let end_tex = make_texture(&mut images, 128, 8, |u, v| {
        let s = (vnoise(u, v, 40, 21) * 0.6 + vnoise(u, v, 80, 22) * 0.4).clamp(0.0, 1.0);
        let k = 0.5 + 0.55 * s;
        [0.92 * k, 0.76 * k, 0.36 * k]
    });
    let straw = mats.add(StandardMaterial { base_color: Color::WHITE, base_color_texture: Some(straw_tex), perceptual_roughness: 0.92, reflectance: 0.3, ..default() });
    let straw_end = mats.add(StandardMaterial { base_color: Color::WHITE, base_color_texture: Some(end_tex), perceptual_roughness: 0.95, ..default() });
    let tuft = mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.82, 0.42), perceptual_roughness: 0.9, double_sided: true, cull_mode: None, ..default() });
    let tuft2 = mats.add(StandardMaterial { base_color: Color::srgb(0.75, 0.58, 0.25), perceptual_roughness: 0.9, double_sided: true, cull_mode: None, ..default() });
    let im = ItemMats {
        straw,
        straw_end,
        tuft,
        tuft2,
        horn: mats.add(StandardMaterial { base_color: Color::srgb(0.72, 0.62, 0.45), perceptual_roughness: 0.6, ..default() }),
        twister: mats.add(StandardMaterial { base_color: Color::srgba(0.72, 0.6, 0.45, 0.55), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() }),
        twister2: mats.add(StandardMaterial { base_color: Color::srgba(0.55, 0.47, 0.38, 0.4), alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, ..default() }),
        rope: mats.add(lit(Color::srgb(0.72, 0.55, 0.3), 0.9)),
        hay: mats.add(lit(Color::srgb(0.88, 0.74, 0.32), 0.95)),
        twine: mats.add(lit(Color::srgb(0.45, 0.3, 0.15), 0.9)),
        pigeon: mats.add(lit(Color::srgb(0.55, 0.58, 0.64), 0.7)),
        pigeon_dark: mats.add(lit(Color::srgb(0.28, 0.33, 0.38), 0.6)),
        beak: mats.add(lit(Color::srgb(0.95, 0.65, 0.2), 0.5)),
        dynamite: mats.add(lit(Color::srgb(0.8, 0.08, 0.06), 0.5)),
        scorch: mats.add(StandardMaterial {
            base_color: Color::srgba(0.15, 0.05, 0.02, 0.85),
            emissive: LinearRgba::rgb(6.0, 1.4, 0.15),
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
        flame: mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.5, 0.1), emissive: LinearRgba::rgb(14.0, 4.0, 0.4), unlit: true, ..default() }),
        ufo_metal: mats.add(StandardMaterial { base_color: Color::srgb(0.72, 0.74, 0.78), metallic: 0.9, perceptual_roughness: 0.25, ..default() }),
        ufo_glass: mats.add(StandardMaterial { base_color: Color::srgba(0.6, 0.9, 1.0, 0.35), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.05, ..default() }),
        ufo_light: mats.add(StandardMaterial { base_color: Color::srgb(0.4, 1.0, 0.4), emissive: LinearRgba::rgb(2.0, 9.0, 2.0), unlit: true, ..default() }),
        alien: mats.add(lit(Color::srgb(0.45, 0.9, 0.35), 0.5)),
        beam: mats.add(StandardMaterial { base_color: Color::srgba(0.7, 1.0, 0.5, 0.22), emissive: LinearRgba::rgb(0.6, 1.2, 0.4), alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, ..default() }),
        cow_white: mats.add(lit(Color::srgb(0.97, 0.97, 0.95), 0.8)),
        cow_black: mats.add(lit(Color::srgb(0.07, 0.07, 0.07), 0.8)),
        cow_pink: mats.add(lit(Color::srgb(0.95, 0.62, 0.66), 0.7)),
    };
    soft.add(&mut smokes, &im.twister, Color::srgba(0.72, 0.6, 0.45, 0.8), 0.0);
    soft.add(&mut smokes, &im.twister2, Color::srgba(0.5, 0.42, 0.34, 0.75), 0.0);
    soft.add(&mut smokes, &im.flame, Color::srgba(1.0, 0.5, 0.1, 1.0), 2.2);
    commands.insert_resource(im);
}

// ============================================================ item roll

static DEATHMATCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Deathmatch item boxes only hold things that hurt people.
pub fn is_deathmatch() -> bool {
    DEATHMATCH.load(std::sync::atomic::Ordering::Relaxed)
}
/// Deathmatch stand-in for the gap in race progress: how far `other` is in front of you (negative =
/// behind). Anyone well off to the side counts as far behind.
pub fn lead_in_arena(pos: Vec2, heading: f32, other: Vec2) -> f32 {
    let d = other - pos;
    let f = Vec2::new(heading.sin(), heading.cos());
    let along = d.dot(f);
    if d.perp_dot(f).abs() > along.abs() + 5.0 { -500.0 } else { along }
}
pub fn set_deathmatch(on: bool) {
    DEATHMATCH.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Position-weighted item box: the further back you are, the bigger the toys.
pub fn roll_item(place: usize, rng: &mut impl Rng) -> Item {
    if DEATHMATCH.load(std::sync::atomic::Ordering::Relaxed) {
        let table: &[(Item, f32)] = &[
            (Item::PoopBomb, 16.0),
            (Item::Pigeon, 14.0),
            (Item::Ram, 14.0),
            (Item::Tornado, 12.0),
            (Item::GhostPepper(3), 10.0),
            (Item::BearTrap, 10.0),
            (Item::Stampede, 8.0),
            (Item::Ufo, 7.0),
        ];
        let total: f32 = table.iter().map(|x| x.1).sum();
        let mut r = rng.gen::<f32>() * total;
        for (it, w) in table {
            if r < *w {
                return *it;
            }
            r -= w;
        }
        return table[0].0;
    }
    // tables are written for a field of 6: map the real place onto that scale
    let place = 1 + (place.max(1) - 1) * 6 / NUM_RACERS;
    // Debug: HORSE_ITEM_CYCLE=1 hands out the new items in turn (for testing them all).
    if std::env::var("HORSE_ITEM_CYCLE").is_ok() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        const ALL: [Item; 14] = [Item::Ufo, Item::Pegasus, Item::Firecracker, Item::Ram, Item::MuleCurse, Item::Stampede, Item::Tornado, Item::Lasso, Item::Pigeon, Item::GhostPepper(3), Item::Haybale, Item::Moonshine, Item::WhoopieCushion, Item::FlySwarm];
        // (HORSE_ITEM_CYCLE=c2: always that one)
        let only = std::env::var("HORSE_ITEM_CYCLE").ok().and_then(|s| s.strip_prefix('c')?.parse::<usize>().ok());
        return ALL[only.unwrap_or_else(|| N.fetch_add(1, Ordering::Relaxed)) % ALL.len()];
    }
    let lep_odds = match place {
        0..=3 => 0.0,
        4 => 0.05,
        5 => 0.08,
        _ => 0.12,
    };
    if rng.gen::<f32>() < lep_odds {
        return Item::Leprechaun;
    }
    // Up front you mostly get junk (and the odd whoopie cushion); the big, nasty stuff is rare and
    // only really turns up for the riders at the very back.
    let table: &[(Item, f32)] = match place {
        0..=2 => &[
            (Item::WhoopieCushion, 12.0),
            (Item::BeanCan, 14.0),
            (Item::Haybale, 7.0),
            (Item::GoldenCarrot, 10.0),
            (Item::BearTrap, 12.0),
            (Item::PoopBomb, 3.0),
            (Item::Lasso, 5.0),
            (Item::Firecracker, 2.5),
            (Item::Ram, 2.0),
        ],
        3..=4 => &[
            (Item::WhoopieCushion, 6.0),
            (Item::GoldenCarrot, 10.0),
            (Item::BeanCan, 10.0),
            (Item::GhostPepper(3), 4.0),
            (Item::Pegasus, 11.0),
            (Item::Moonshine, 8.0),
            (Item::Lasso, 8.0),
            (Item::PoopBomb, 4.0),
            (Item::Firecracker, 4.0),
            (Item::Tornado, 5.0),
            (Item::Haybale, 3.0),
            (Item::BearTrap, 4.0),
            (Item::Ram, 4.0),
            (Item::Ufo, 2.0),
        ],
        _ => &[
            (Item::GhostPepper(3), 5.0),
            (Item::Pegasus, 17.0),
            (Item::Moonshine, 12.0),
            (Item::GoldenCarrot, 11.0),
            (Item::Lasso, 8.0),
            (Item::Firecracker, 4.0),
            (Item::Tornado, 5.0),
            (Item::Ram, 5.0),
            (Item::PoopBomb, 5.0),
            (Item::WhoopieCushion, 3.0),
            (Item::Pigeon, 4.0),
            (Item::Stampede, 4.0),
            (Item::MuleCurse, if place >= 6 { 4.0 } else { 2.0 }),
            (Item::Ufo, if place >= 6 { 7.0 } else { 4.0 }),
        ],
    };
    let total: f32 = table.iter().map(|x| x.1).sum();
    let mut r = rng.gen::<f32>() * total;
    for (it, w) in table {
        if r < *w {
            return *it;
        }
        r -= w;
    }
    table[0].0
}

// ============================================================ pre-physics: spins and drunk steering

/// Runs right before horse_physics (after network inputs are applied).
pub fn pre_physics(time: Res<Time>, mut q: Query<&mut Horse>) {
    let t = time.elapsed_secs();
    let dt = time.delta_secs();
    let mut rng = rand::thread_rng();
    for mut h in &mut q {
        // Firecracker panic: the horse bolts and jinks left and right, whatever the rider wants.
        // (once it's on the grass you get the reins back)
        if h.panic_t > 0.0 && h.offroad < 0.5 {
            h.panic_swerve.0 -= dt;
            if h.panic_swerve.0 <= 0.0 {
                h.panic_swerve = (rng.gen_range(0.25..0.7), -h.panic_swerve.1.signum() * rng.gen_range(0.6..1.0));
            }
            h.ctl.steer = h.panic_swerve.1;
            h.ctl.throttle = 1.0;
            h.ctl.drift = false;
            h.ctl.nitrous = false;
            continue;
        }
        // transformed: it drives itself (see horse_physics), flat out, and you can't shoot, carrot or spur
        if h.plowing() {
            h.ctl.throttle = 1.0;
            h.ctl.shoot = false;
            h.ctl.nitrous = false;
            h.ctl.spur = false;
            h.ctl.drift = false;
        }
        // horse flies: the horse flinches about (not much: still yours to steer)
        if h.flies_t > 0.0 {
            let ph = h.roster_idx as f32 * 2.3;
            let twitch = (t * 4.1 + ph).sin() * 0.16 + (t * 9.7 + ph).sin() * 0.08;
            h.ctl.steer = (h.ctl.steer * 0.85 + twitch).clamp(-1.0, 1.0);
        }
        if h.spin_t > 0.0 {
            h.ctl.steer = 0.0;
            h.ctl.drift = false;
            h.ctl.throttle = h.ctl.throttle.min(0.8);
        }
        if h.drunk_t > 0.0 {
            let ph = h.roster_idx as f32 * 1.7;
            let wob = (t * 2.3 + ph).sin() * 0.36 + (t * 5.1 + ph * 2.0).sin() * 0.15;
            h.ctl.steer = (h.ctl.steer * 0.85 + wob).clamp(-1.0, 1.0);
            h.ctl.throttle = 1.0;
        }
    }
}

// ============================================================ using items

struct Who {
    e: Entity,
    pos: Vec2,
    prog: f32,
    speed: f32,
    place: usize,
    down: bool,
    safe: bool,
    roster: usize,
    idx: usize,
    name: String,
}

#[allow(clippy::too_many_arguments)]
pub fn apply_item_uses(
    mut commands: Commands,
    mut uses: ResMut<ItemUses>,
    track: Res<Track>,
    ma: Res<ModelAssets>,
    im: Res<ItemMats>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut sfx: ResMut<SfxQueue>,
    mut horses: Query<(Entity, &mut Horse)>,
) {
    if uses.0.is_empty() {
        return;
    }
    let mut rng = rand::thread_rng();
    let list = std::mem::take(&mut uses.0);
    for (e, item) in list {
        let who: Vec<Who> = horses
            .iter()
            .map(|(oe, h)| Who { e: oe, pos: h.pos, prog: h.progress, speed: h.speed, place: h.place, down: h.fall_t > 0.0, safe: h.safe(), roster: h.roster_idx, idx: h.idx, name: h.name.clone() })
            .collect();
        // no laps in the arena: "ahead" means in front of your horse
        let who: Vec<Who> = match horses.get(e) {
            Ok((_, mh)) if is_deathmatch() => {
                let (mp, mhd, mprog) = (mh.pos, mh.heading, mh.progress);
                who.into_iter().map(|mut w| { w.prog = if w.e == e { mprog } else { mprog + lead_in_arena(mp, mhd, w.pos) }; w }).collect()
            }
            _ => who,
        };
        let Some(me) = who.iter().find(|w| w.e == e) else { continue };
        let me_s = track.cum[me.idx.min(track.cum.len() - 1)];
        let Ok((_, mh)) = horses.get(e) else { continue };
        let (slot, human, heading, my_name) = (mh.slot, mh.human, mh.heading, mh.name.clone());
        let f = Vec2::new(heading.sin(), heading.cos());
        let side = Vec2::new(-f.y, f.x);
        match item {
            Item::Lasso => {
                let tgt = who
                    .iter()
                    .filter(|w| w.e != e && !w.down && !w.safe && w.prog - me.prog > 1.5 && w.prog - me.prog < 90.0 && w.pos.distance(me.pos) < 85.0)
                    .min_by(|a, b| (a.prog - me.prog).total_cmp(&(b.prog - me.prog)));
                match tgt {
                    Some(t) => {
                        let (te, tname, tspeed, troster) = (t.e, t.name.clone(), t.speed, t.roster);
                        if let Ok((_, mut mh)) = horses.get_mut(e) {
                            mh.speed = mh.speed.max(tspeed) + 14.0 * PACE;
                            mh.pad_t = mh.pad_t.max(1.4);
                            mh.dealt[2] += 1;
                        }
                        sfx.0.push((Sfx::Snap, me.pos));
                        if human {
                            shake.add(slot, 0.6);
                            callout.say_to(slot, format!("YEEHAW! LASSOED {}", tname.to_uppercase()), GOLD, 1.4);
                        }
                        feed.push(format!("{my_name} lassoed {tname}"));
                        let mid = (me.pos + t.pos) * 0.5;
                        let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Rope, gv3(mid, 1.8), 0.0);
                        ent.aux = (me.roster * 32 + troster) as f32;
                        ent.life = 0.9;
                        spawn_visual(&mut commands, &ma, &im, ent);
                        if let Ok((_, mut th)) = horses.get_mut(te) {
                            if th.invuln_t <= 0.0 && th.lep_t <= 0.0 {
                                th.speed *= 0.5;
                                th.trap_t = th.trap_t.max(0.7);
                                if th.human {
                                    shake.add(th.slot, 0.8);
                                    callout.say_to(th.slot, format!("LASSOED by {my_name}! (yoink)"), RED, 1.4);
                                }
                            }
                        }
                    }
                    None => {
                        if human {
                            callout.say_to(slot, "lasso missed. it's a belt now.", WHITE, 1.2);
                        }
                    }
                }
            }
            Item::Tornado => {
                let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Tornado, gv3(me.pos + f * 14.0, 0.0), 0.0);
                ent.owner = Some(e);
                ent.s = me_s + 14.0;
                ent.lat = rng.gen_range(-0.3..0.3) * track.half_w;
                ent.speed = 58.0;
                ent.life = 7.0;
                spawn_visual(&mut commands, &ma, &im, ent);
                if human {
                    callout.say_to(slot, "TORNADO IN A JAR: uncorked. (sorry, Kansas)", ORANGE, 1.6);
                } else {
                    feed.push(format!("{my_name} uncorked a TORNADO"));
                }
            }
            Item::Stampede => {
                // three bulls in random lanes: dodgeable
                let n = 3;
                let gap = who.iter().map(|w| w.prog).fold(me.prog, f32::max) - me.prog;
                for k in 0..n {
                    let _ = k;
                    let lat = rng.gen_range(-0.85..0.85) * if is_deathmatch() { track.hw[0] } else { track.half_w };
                    let s = me_s - 30.0 - rng.gen_range(0.0..18.0);
                    let (p, t) = track.point_at(s.rem_euclid(track.len));
                    let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Bull, gv3(p + normal(t) * lat, 0.0), heading_of(t));
                    ent.owner = Some(e);
                    ent.s = s;
                    ent.lat = lat;
                    ent.speed = 82.0 + rng.gen_range(0.0..10.0);
                    ent.life = ((gap + 90.0) / ent.speed).clamp(3.0, 11.0);
                    spawn_visual(&mut commands, &ma, &im, ent);
                }
                sfx.0.push((Sfx::Thud, me.pos));
                feed.push(format!("{my_name} started a STAMPEDE"));
                if human {
                    shake.add(slot, 1.2);
                    callout.say_to(slot, "STAMPEDE!!! (they're on your side. probably.)", RED, 1.8);
                }
                for w in who.iter().filter(|w| w.prog > me.prog) {
                    if let Ok((_, h)) = horses.get(w.e) {
                        if h.human {
                            shake.add(h.slot, 0.6);
                            callout.say_to(h.slot, "STAMPEDE INCOMING!! (look behind you)", RED, 2.0);
                        }
                    }
                }
            }
            Item::GhostPepper(n) => {
                let Ok((_, mut mh)) = horses.get_mut(e) else { continue };
                mh.speed += 16.0 * PACE;
                mh.pad_t = mh.pad_t.max(1.1);
                if n > 1 {
                    // (the bagged item, if it moved up, goes back in the bag)
                    if let Some(cur) = mh.item.replace(Item::GhostPepper(n - 1)) {
                        mh.item2 = Some(cur);
                    }
                }
                let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Fire, gv3(me.pos - f * 4.0, 0.05), heading);
                ent.owner = Some(e);
                ent.life = 6.0;
                spawn_visual(&mut commands, &ma, &im, ent);
                if human {
                    shake.add(slot, 0.7);
                    let left = n.saturating_sub(1);
                    callout.say_to(slot, format!("GHOST PEPPER! *breathes fire*  ({left} left)"), ORANGE, 1.1);
                }
            }
            Item::Haybale => {
                for k in [-1.0f32, 0.0, 1.0] {
                    let p = me.pos - f * 7.0 + side * k * 3.2;
                    let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Bale, gv3(p, 0.0), heading + rng.gen_range(-0.2..0.2));
                    ent.owner = Some(e);
                    ent.life = 30.0;
                    spawn_visual(&mut commands, &ma, &im, ent);
                }
                if human {
                    callout.say_to(slot, "HAYBALE WALL: deployed. (farm defense system)", GOLD, 1.2);
                }
            }
            Item::Pigeon => {
                let tgt = who
                    .iter()
                    .filter(|w| w.e != e && !w.down)
                    .min_by_key(|w| if w.place == 1 { 0 } else { w.place + 1 });
                let Some(t) = tgt else { continue };
                let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Pigeon, gv3(me.pos, 5.0), heading);
                ent.owner = Some(e);
                ent.target = Some(t.e);
                ent.life = 14.0;
                ent.speed = 75.0;
                spawn_visual(&mut commands, &ma, &im, ent);
                feed.push(format!("{my_name} sent a DYNAMITE PIGEON after {}", t.name));
                if human {
                    callout.say_to(slot, format!("DYNAMITE PIGEON: delivering to {}", t.name.to_uppercase()), ORANGE, 1.5);
                }
                if let Ok((_, th)) = horses.get(t.e) {
                    if th.human {
                        callout.say_to(th.slot, "A DYNAMITE PIGEON IS COMING FOR YOU. BOOST WHEN IT DIVES!", RED, 2.5);
                    }
                }
            }
            Item::FlySwarm => {
                // a cloud of horse flies, left hanging over the road behind you
                let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Flies, gv3(me.pos - f * 6.0, 0.0), heading);
                ent.owner = Some(e);
                ent.life = FLY_CLOUD_LIFE;
                spawn_visual(&mut commands, &ma, &im, ent);
                if human {
                    callout.say_to(slot, "HORSE FLIES: released behind you", Color::srgb(0.5, 1.0, 0.3), 1.2);
                } else {
                    feed.push(format!("{my_name} let the horse flies out"));
                }
            }
            Item::WhoopieCushion => {
                // left in the road. somebody will sit on it eventually.
                let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Cushion, gv3(me.pos - f * 5.0, 0.0), heading);
                ent.owner = Some(e);
                ent.life = 45.0;
                spawn_visual(&mut commands, &ma, &im, ent);
                if human {
                    callout.say_to(slot, "whoopie cushion: armed", WHITE, 1.2);
                }
            }
            Item::Pegasus => {
                let Ok((_, mut mh)) = horses.get_mut(e) else { continue };
                mh.wings_t = WINGS_TIME;
                mh.speed += 20.0 * PACE;
                if human {
                    shake.add(slot, 0.6);
                    callout.say_to(slot, "PEGASUS WINGS: HOOVES UP, YOU'RE FLYING", GOLD, 1.8);
                } else {
                    feed.push(format!("{my_name} sprouted WINGS. that's allowed apparently."));
                }
            }
            Item::Ufo => {
                // the leader (or 2nd, if that's you): a UFO is on its way with a cow
                let tgt = who.iter().filter(|w| w.e != e && !w.down).min_by_key(|w| w.place).map(|w| (w.e, w.name.clone(), w.pos));
                let Some((te, tname, tpos)) = tgt else { continue };
                let start = gv3(me.pos - f * 30.0, 35.0);
                let id = race.alloc_id();
                spawn_ufo(&mut commands, &ma, &im, UfoStrike { id, owner: e, owner_name: my_name.clone(), target: te, t: 0.0, pos: start, aim: tpos, cow: None, cow_y: 0.0, cow_v: 0.0, landed: -1.0 });
                feed.push(format!("{my_name} called in a UFO. it is carrying a cow. it is coming for {tname}"));
                if human {
                    callout.say_to(slot, format!("UFO INBOUND: one (1) cow for {}", tname.to_uppercase()), GOLD, 1.8);
                }
                if let Ok((_, th)) = horses.get(te) {
                    if th.human {
                        callout.say_to(th.slot, "...why is it getting dark? (LOOK UP)", RED, 2.2);
                    }
                }
            }
            Item::Firecracker => {
                // BANG. Every horse within earshot loses its mind for a few seconds.
                sfx.0.push((Sfx::Boom, me.pos));
                let mut n = 0;
                for (oe, mut oh) in &mut horses {
                    if oe == e || oh.fall_t > 0.0 || oh.lep_t > 0.0 || oh.safe() || oh.invuln_t > 0.0 || oh.finished.is_some() || oh.pos.distance(me.pos) > 45.0 {
                        continue;
                    }
                    n += 1;
                    oh.tag_hit(Some(e));
                    oh.panic_t = PANIC_TIME;
                    oh.fear = 0.9;
                    oh.panic_swerve = (0.0, if rng.gen_bool(0.5) { 1.0 } else { -1.0 });
                    oh.nitrous_on = false;
                    if oh.human {
                        shake.add(oh.slot, 1.2);
                        callout.say_to(oh.slot, "FIRECRACKERS!! your horse has PANICKED", RED, 1.8);
                    }
                }
                // the rest of the string lies in the road and goes off for ages
                let (p, t) = if is_deathmatch() { (me.pos + f * 22.0, f) } else { track.point_at(me_s + 35.0) };
                let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Crackers, gv3(p, 0.0), heading_of(t));
                ent.owner = Some(e);
                ent.life = crate::crackers::BURN;
                spawn_visual(&mut commands, &ma, &im, ent);
                if human {
                    shake.add(slot, 0.9);
                    callout.say_to(slot, format!("BANG!! {n} horse{} spooked", if n == 1 { "" } else { "s" }), GOLD, 1.5);
                }
                feed.push(format!("{my_name} lit the firecrackers. {n} horse{} panicked", if n == 1 { "" } else { "s" }));
            }
            Item::Moonshine => {
                let Ok((_, mut mh)) = horses.get_mut(e) else { continue };
                mh.drunk_t = 5.5;
                mh.speed += 8.0 * PACE;
                if human {
                    shake.add(slot, 0.5);
                    callout.say_to(slot, "MOONSHINE! *hic* steering is now a suggestion", GOLD, 1.6);
                } else {
                    feed.push(format!("{my_name} drank the MOONSHINE"));
                }
            }
            Item::MuleCurse => {
                let mut n = 0;
                for (oe, mut oh) in &mut horses {
                    if oe == e || oh.fall_t > 0.0 || oh.lep_t > 0.0 || oh.safe() || oh.invuln_t > 0.0 || oh.finished.is_some() {
                        continue;
                    }
                    n += 1;
                    oh.tag_hit(Some(e));
                    oh.mule_t = MULE_TIME;
                    oh.nitrous_on = false;
                    if oh.human {
                        shake.add(oh.slot, 0.8);
                        callout.say_to(oh.slot, format!("{my_name} CURSED YOU INTO A MULE. *hee-haw*"), RED, 2.0);
                    }
                }
                sfx.0.push((Sfx::Thud, me.pos));
                feed.push(format!("{my_name} turned {n} riders into MULES"));
                if human {
                    shake.add(slot, 0.6);
                    callout.say_to(slot, "MULE CURSE! everybody else: hee-haw", GOLD, 1.6);
                }
            }
            Item::Ram => {
                // Lock onto whoever is directly ahead (by race progress); leader fires it blind down the track.
                let tgt = who
                    .iter()
                    .filter(|w| w.e != e && !w.down && w.prog > me.prog)
                    .min_by(|a, b| (a.prog - me.prog).total_cmp(&(b.prog - me.prog)));
                let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Ram, gv3(me.pos + f * 3.0, 0.0), heading);
                ent.owner = Some(e);
                ent.target = tgt.map(|t| t.e);
                // s runs on the track; aux maps it back to race progress for the homing check.
                ent.s = me_s + 3.0;
                ent.aux = me.prog - me_s;
                ent.speed = 38.0;
                ent.life = 12.0;
                spawn_visual(&mut commands, &ma, &im, ent);
                sfx.0.push((Sfx::Thud, me.pos));
                match tgt {
                    Some(t) => {
                        feed.push(format!("{my_name} sent a BATTERING RAM after {}", t.name));
                        if human {
                            callout.say_to(slot, format!("BATTERING RAM: locked on {}", t.name.to_uppercase()), GOLD, 1.4);
                        }
                        if let Ok((_, th)) = horses.get(t.e) {
                            if th.human {
                                callout.say_to(th.slot, "A RAM IS CHARGING AT YOU. BOOST!", RED, 2.0);
                            }
                        }
                    }
                    None => {
                        if human {
                            callout.say_to(slot, "BATTERING RAM: released into the wild", GOLD, 1.2);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// How long the Mule Curse lasts.
pub const MULE_TIME: f32 = 6.0;

// ============================================================ item things in the world (authority)

#[track_caller]
fn hurt(h: &mut Horse, by: Option<Entity>, dmg: f32, race: &mut RaceState, callout: &mut Callout, feed: &mut Feed) {
    h.tag_hit(by);
    h.health -= dmg * h.stats.armor[1];
    if h.health <= 0.0 && h.fall_t <= 0.0 {
        knock_down(h, race, callout, feed);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn item_sim(
    mut commands: Commands,
    time: Res<Time>,
    track: Res<Track>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut sfx: ResMut<SfxQueue>,
    mut ents: Query<(Entity, &mut ItemEnt)>,
    mut horses: Query<(Entity, &mut Horse)>,
) {
    let dt = time.delta_secs().min(0.05);
    if !race.started {
        return;
    }
    let mut rng = rand::thread_rng();

    // ---- slipstream: tuck in behind a rival to charge a draft boost
    let bodies: Vec<(Entity, Vec2, f32)> = horses.iter().map(|(e, h)| (e, h.pos, h.speed)).collect();
    for (e, mut h) in &mut horses {
        if h.draft_t < 0.0 {
            h.draft_t = (h.draft_t + dt).min(0.0);
            continue;
        }
        let f = Vec2::new(h.heading.sin(), h.heading.cos());
        let n = Vec2::new(-f.y, f.x);
        // a spoiler grabs the air from further back, and sooner
        let wing = h.stats.rig[crate::data::RIG_SPOILER] as f32;
        let drafting = h.speed > 25.0
            && h.fall_t <= 0.0
            && bodies.iter().any(|(oe, p, sp)| {
                let rel = *p - h.pos;
                let ahead = rel.dot(f);
                *oe != e && *sp > 15.0 && ahead > 3.0 && ahead < 22.0 + 4.0 * wing && rel.dot(n).abs() < 3.0 + 0.5 * wing
            });
        if drafting {
            h.draft_t += dt * (1.0 + 0.25 * wing);
            if h.draft_t > 1.1 {
                h.draft_t = -2.5;
                h.speed += 7.0 * PACE;
                h.pad_t = h.pad_t.max(1.0);
                if h.human {
                    shake.add(h.slot, 0.4);
                    callout.say_to(h.slot, "SLIPSTREAM!", Color::srgb(0.6, 0.85, 1.0), 0.9);
                }
            }
        } else {
            h.draft_t = (h.draft_t - 2.0 * dt).max(0.0);
        }
    }

    for (ee, mut it) in &mut ents {
        it.age += dt;
        it.life -= dt;
        let mut gone = it.life <= 0.0;
        match it.kind {
            FxKind::Rope => {}
            FxKind::Tornado | FxKind::Bull => {
                let sp = it.speed;
                it.s += sp * dt;
                if it.kind == FxKind::Tornado {
                    it.lat = (it.lat + (it.age * 1.7).sin() * 6.0 * dt).clamp(-track.half_w * 0.85, track.half_w * 0.85);
                }
                let (p, t) = track.point_at(it.s.rem_euclid(track.len));
                let p2 = p + normal(t) * it.lat;
                it.pos = gv3(p2, 0.0);
                it.yaw = heading_of(t);
                let (r, min_air) = if it.kind == FxKind::Tornado { (4.0, 1.2) } else { (2.6, 1.3) };
                for (he, mut h) in &mut horses {
                    if it.hit.contains(&he) || h.safe() || h.fall_t > 0.0 || h.invuln_t > 0.0 || h.lep_t > 0.0 || h.air() > min_air {
                        continue;
                    }
                    if Some(he) == it.owner && (it.kind == FxKind::Bull || it.age < 1.5) {
                        continue;
                    }
                    if h.pos.distance(p2) > r {
                        continue;
                    }
                    it.hit.push(he);
                    let h = &mut *h;
                    h.spin_t = if it.kind == FxKind::Tornado { 1.5 } else { 1.0 };
                    h.jump_t = JUMP_TIME;
                    let (keep, dmg) = if it.kind == FxKind::Tornado { (0.45, 12.0) } else { (0.25, 28.0) };
                    let dmg = if h.plowing() { dmg * 0.4 } else { dmg };
                    h.speed *= keep;
                    sfx.0.push((Sfx::Thud, h.pos));
                    debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 1.5), 10, 9.0);
                    if h.human {
                        shake.add(h.slot, 1.2);
                        callout.say_to(
                            h.slot,
                            if it.kind == FxKind::Tornado { "CAUGHT IN THE TORNADO! *spins*" } else { "TRAMPLED! (by a lot of buffalo)" },
                            RED,
                            1.3,
                        );
                    }
                    feed.push(format!("{} got {}", h.name, if it.kind == FxKind::Tornado { "twistered" } else { "trampled" }));
                    hurt(h, it.owner, dmg, &mut race, &mut callout, &mut feed);
                }
            }
            FxKind::Crackers => {
                it.aux = it.age;
                let p2 = Vec2::new(it.pos.x, it.pos.z);
                for (he, mut h) in &mut horses {
                    if it.hit.contains(&he) || Some(he) == it.owner || h.safe() || h.fall_t > 0.0 || h.lep_t > 0.0 || h.air() > 0.8 || h.pos.distance(p2) > 6.5 {
                        continue;
                    }
                    it.hit.push(he);
                    h.tag_hit(it.owner);
                    h.panic_t = h.panic_t.max(1.4);
                    h.fear = 0.9;
                    h.jump_t = JUMP_TIME;
                    h.speed *= 0.9;
                    if h.human {
                        shake.add(h.slot, 0.9);
                        callout.say_to(h.slot, "POP POP POP POP POP", ORANGE, 1.2);
                    }
                }
                if gone {
                    sfx.0.push((Sfx::Boom, p2));
                }
            }
            FxKind::Flies => {
                // ride into it and they come with you: flies on your screen, and the horse twitchy for a bit
                let p2 = Vec2::new(it.pos.x, it.pos.z);
                for (he, mut h) in &mut horses {
                    if Some(he) == it.owner && it.age < 3.0 || h.safe() || h.fall_t > 0.0 || h.air() > 3.0 || h.pos.distance(p2) > FLY_CLOUD_R {
                        continue;
                    }
                    h.flies_t = h.flies_t.max(FLY_TIME);
                    if !it.hit.contains(&he) {
                        it.hit.push(he);
                        if h.human {
                            shake.add(h.slot, 0.3);
                            callout.say_to(h.slot, ["BZZZZZZZ", "HORSE FLIES. on the horse. and you.", "the flies have chosen you"][rng.gen_range(0..3)], Color::srgb(0.2, 0.2, 0.2), 1.4);
                        }
                    }
                }
            }
            FxKind::Cushion => {
                let p2 = Vec2::new(it.pos.x, it.pos.z);
                for (he, mut h) in &mut horses {
                    if it.hit.contains(&he) || Some(he) == it.owner && it.age < 2.0 || h.fall_t > 0.0 || h.air() > 0.8 || h.pos.distance(p2) > 3.2 {
                        continue;
                    }
                    it.hit.push(he);
                    h.jump_t = JUMP_TIME;
                    sfx.0.push((Sfx::Fart, p2));
                    if h.human {
                        shake.add(h.slot, 0.4);
                        callout.say_to(h.slot, ["PFFFFBBBBT.", "everyone heard that.", "that was the cushion. sure."][rng.gen_range(0..3)], ORANGE, 1.3);
                    }
                }
                // three good ones and it's flat
                gone |= it.hit.len() >= 3;
            }
            FxKind::Fire => {
                let p2 = Vec2::new(it.pos.x, it.pos.z);
                for (he, mut h) in &mut horses {
                    if (Some(he) == it.owner && it.age < 1.5) || h.safe() || h.fall_t > 0.0 || h.air() > 0.8 || h.lep_t > 0.0 || h.pos.distance(p2) > 3.4 {
                        continue;
                    }
                    let h = &mut *h;
                    h.speed *= 1.0 - 0.9 * dt;
                    if !it.hit.contains(&he) {
                        it.hit.push(he);
                        if h.human {
                            shake.add(h.slot, 0.5);
                            callout.say_to(h.slot, "HOT HOT HOT HOT", ORANGE, 1.0);
                        }
                    }
                    hurt(h, it.owner, 24.0 * dt, &mut race, &mut callout, &mut feed);
                }
            }
            FxKind::Bale => {
                let p2 = Vec2::new(it.pos.x, it.pos.z);
                for (he, mut h) in &mut horses {
                    if (Some(he) == it.owner && it.age < 1.0) || h.safe() || h.fall_t > 0.0 || h.air() > 0.9 || h.pos.distance(p2) > 1.4 + 0.6 * h.stats.scale {
                        continue;
                    }
                    let h = &mut *h;
                    gone = true;
                    sfx.0.push((Sfx::Thud, p2));
                    if !h.plowing() && h.lep_t <= 0.0 {
                        h.speed *= 0.5;
                        h.trap_t = h.trap_t.max(0.35);
                        if h.human {
                            shake.add(h.slot, 0.7);
                            callout.say_to(h.slot, "HAYBALE TO THE FACE", RED, 1.0);
                        }
                        hurt(h, it.owner, 8.0, &mut race, &mut callout, &mut feed);
                    }
                    break;
                }
            }
            FxKind::Ram => 'rm: {
                let tgt = it.target.and_then(|t| horses.get(t).ok()).filter(|(_, h)| h.fall_t <= 0.0).map(|(te, h)| (te, h.pos, h.progress, h.speed));
                let sp = it.speed + tgt.map(|t| t.3.max(0.0)).unwrap_or(32.0);
                let here = Vec2::new(it.pos.x, it.pos.z);
                match tgt {
                    // close: go straight for them
                    Some((_, tp, tprog, _)) if is_deathmatch() || tprog - (it.s + it.aux) < 24.0 => {
                        let to = tp - here;
                        let d = to.length().max(0.01);
                        let step = (sp * dt).min(d);
                        let np = here + to / d * step;
                        it.pos = gv3(np, 0.0);
                        it.yaw = heading_of(to);
                        it.s += step;
                    }
                    // far: run the racing line, drifting toward the middle
                    _ => {
                        it.s += sp * dt;
                        it.lat *= 1.0 - (1.5 * dt).min(1.0);
                        let (p, t) = track.point_at(it.s.rem_euclid(track.len));
                        it.pos = gv3(p + normal(t) * it.lat, 0.0);
                        it.yaw = heading_of(t);
                    }
                }
                let here = Vec2::new(it.pos.x, it.pos.z);
                for (he, mut h) in &mut horses {
                    if (Some(he) == it.owner && it.age < 1.5) || h.fall_t > 0.0 || h.pos.distance(here) > 2.2 * h.stats.scale.max(1.0) {
                        continue;
                    }
                    gone = true;
                    let h = &mut *h;
                    if h.boosted() && h.jump_t <= 0.0 {
                        h.jump_t = JUMP_TIME;
                    }
                    if h.boosted() || h.air() > 1.0 || h.safe() || h.invuln_t > 0.0 || h.lep_t > 0.0 {
                        if h.human {
                            callout.say_to(h.slot, "HURDLED THE RAM!", GOLD, 1.2);
                        }
                        break 'rm;
                    }
                    h.speed *= 0.2;
                    h.spin_t = 1.3;
                    h.jump_t = JUMP_TIME;
                    sfx.0.push((Sfx::Thud, h.pos));
                    debris_burst(&mut commands, &fx, &ma, gv3(h.pos, 1.5), 14, 10.0);
                    if h.human {
                        shake.add(h.slot, 1.6);
                        callout.say_to(h.slot, "RAMMED! (baaaa)", RED, 1.4);
                    }
                    feed.push(format!("{} got rammed", h.name));
                    hurt(h, it.owner, 30.0, &mut race, &mut callout, &mut feed);
                    break;
                }
            }
            FxKind::Pigeon => 'pg: {
                let Some(te) = it.target else {
                    gone = true;
                    break 'pg;
                };
                let Ok((_, mut th)) = horses.get_mut(te) else {
                    gone = true;
                    break 'pg;
                };
                let aim = gv3(th.pos, 1.6);
                let to = aim - it.pos;
                let d = Vec2::new(to.x, to.z).length();
                // cruise high, then dive
                let cruise = gv3(th.pos, if d > 22.0 { 7.0 } else { 1.6 });
                let dir = (cruise - it.pos).normalize_or_zero();
                let sp = it.speed + th.speed.max(0.0);
                it.pos += dir * sp * dt;
                it.yaw = dir.x.atan2(dir.z);
                if !it.warned && d < 40.0 {
                    it.warned = true;
                    if th.human {
                        callout.say_to(th.slot, "PIGEON DIVING!! BOOST NOW!!", RED, 1.2);
                    }
                }
                if to.length() < 2.6 {
                    gone = true;
                    let p2 = th.pos;
                    sfx.0.push((Sfx::Boom, p2));
                    let th = &mut *th;
                    if th.boosted() || th.air() > 0.6 || th.safe() || th.invuln_t > 0.0 || th.lep_t > 0.0 {
                        if th.human {
                            callout.say_to(th.slot, "DODGED THE PIGEON! (it exploded anyway)", GOLD, 1.4);
                        }
                    } else {
                        th.speed *= 0.15;
                        th.jump_t = JUMP_TIME;
                        th.spin_t = 1.2;
                        if th.human {
                            shake.add(th.slot, 1.6);
                            callout.say_to(th.slot, "KA-BOOM. (pigeon delivered)", RED, 1.5);
                        }
                        feed.push(format!("{} got pigeon'd", th.name));
                        hurt(th, it.owner, 30.0, &mut race, &mut callout, &mut feed);
                    }
                }
            }
        }
        if gone {
            end_fx(&mut commands, &fx, &ma, &mut sfx, it.kind, it.pos, &mut rng);
            commands.entity(ee).despawn();
        }
    }
}

/// The poof when an item thing goes away (also played by clients when it vanishes from the snapshot).
fn end_fx(commands: &mut Commands, fx: &FxAssets, ma: &ModelAssets, sfx: &mut SfxQueue, kind: FxKind, pos: Vec3, rng: &mut impl Rng) {
    let p2 = Vec2::new(pos.x, pos.z);
    match kind {
        FxKind::Crackers => crate::crackers::blast(commands, fx, ma, pos + Vec3::Y, 1.2),
        FxKind::Pigeon => {
            poop_blast_fx(commands, fx, ma, p2);
            debris_burst(commands, fx, ma, pos, 16, 12.0);
        }
        FxKind::Bale => {
            for _ in 0..26 {
                let v = Vec3::new(rng.gen_range(-6.0..6.0), rng.gen_range(3.0..9.0), rng.gen_range(-6.0..6.0));
                spawn_dust(commands, &ma.cube, &fx.clods[1], pos + Vec3::Y * 0.8, v, rng.gen_range(0.08..0.2), rng.gen_range(0.6..1.2), 18.0);
            }
            debris_burst(commands, fx, ma, pos + Vec3::Y, 6, 6.0);
        }
        FxKind::Tornado => {
            for _ in 0..14 {
                let v = Vec3::new(rng.gen_range(-4.0..4.0), rng.gen_range(1.0..6.0), rng.gen_range(-4.0..4.0));
                spawn_dust(commands, &ma.sphere, &fx.puff, pos + Vec3::Y * rng.gen_range(0.5..5.0), v, rng.gen_range(1.0..2.0), 1.2, 0.0);
            }
        }
        _ => {}
    }
    let _ = sfx;
}

// ============================================================ visuals (everyone)

pub fn spawn_visual(commands: &mut Commands, ma: &ModelAssets, im: &ItemMats, ent: ItemEnt) -> Entity {
    let kind = ent.kind;
    let tf = Transform::from_translation(ent.pos).with_rotation(Quat::from_rotation_y(ent.yaw));
    let mut ec = commands.spawn((tf, Visibility::default(), DespawnOnExit(GameState::Race)));
    let id = ec.id();
    match kind {
        FxKind::Rope => {
            ec.with_children(|c| {
                c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(im.rope.clone()), Transform::from_scale(Vec3::new(0.07, 1.0, 0.07)), ItemPart { k: 0, i: 0 }));
                // the loop around the target's neck
                c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(im.rope.clone()), Transform::from_xyz(0.0, 0.5, 0.0).with_scale(Vec3::new(0.8, 0.06, 0.8)), ItemPart { k: 1, i: 0 }));
            });
        }
        FxKind::Tornado => {
            ec.with_children(|c| {
                for k in 0..10 {
                    let y = 0.4 + k as f32 * 1.05;
                    let r = 0.8 + (k as f32).powf(1.35) * 0.55;
                    let m = if k % 2 == 0 { &im.twister } else { &im.twister2 };
                    c.spawn((
                        Mesh3d(ma.sphere.clone()),
                        MeshMaterial3d(m.clone()),
                        Transform::from_xyz(0.0, y, 0.0).with_scale(Vec3::new(r, 0.75, r)),
                        ItemPart { k: 2, i: k },
                        bevy::light::NotShadowCaster,
                    ));
                }
            });
        }
        FxKind::Bull => {
            ec.insert(HorseAnim { speed: 55.0, pop: -1.0, ..default() });
            ec.with_children(|c| {
                let t = Transform::from_scale(Vec3::splat(1.15));
                c.spawn((
                    t,
                    Visibility::default(),
                    Part { root: id, kind: PartKind::HorseGroup },
                    PartBase(t),
                    crate::real::WantsReal { breed: Breed::Mustang, coat: Color::BLACK, mane: Color::BLACK, species: Some(crate::real::Species::Bull) },
                ));
            });
        }
        FxKind::Ram => {
            // A shaggy grey ram: the bull body, smaller and woolly, with big curled horns.
            ec.insert(HorseAnim { speed: 55.0, pop: -1.0, ..default() });
            ec.with_children(|c| {
                let t = Transform::from_scale(Vec3::splat(0.8));
                c.spawn((
                    t,
                    Visibility::default(),
                    Part { root: id, kind: PartKind::HorseGroup },
                    PartBase(t),
                    crate::real::WantsReal { breed: Breed::Mustang, coat: Color::srgb(0.82, 0.8, 0.74), mane: Color::srgb(0.55, 0.52, 0.48), species: Some(crate::real::Species::Bull) },
                ));
                for s in [-1.0f32, 1.0] {
                    for k in 0..5 {
                        let a = k as f32 * 0.9;
                        let p = Vec3::new(s * (0.55 + 0.25 * a.cos()), 1.95 + 0.3 * a.sin(), 1.75 - 0.18 * k as f32);
                        c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(im.horn.clone()), Transform::from_translation(p).with_scale(Vec3::splat(0.36 - 0.04 * k as f32))));
                    }
                }
            });
        }
        FxKind::Flies => {
            ec.with_children(|c| {
                for k in 0..60 {
                    c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(im.cow_black.clone()), Transform::from_scale(Vec3::splat(0.16)), bevy::light::NotShadowCaster, ItemPart { k: 6, i: k }));
                }
            });
        }
        FxKind::Cushion => {
            ec.with_children(|c| {
                c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(im.cow_pink.clone()), Transform::from_xyz(0.0, 0.45, 0.0).with_scale(Vec3::new(4.2, 1.1, 4.2))));
                c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(im.cow_pink.clone()), Transform::from_xyz(0.0, 0.5, -2.5).with_rotation(Quat::from_rotation_x(1.5)).with_scale(Vec3::new(0.9, 1.5, 0.9))));
                c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(im.cow_black.clone()), Transform::from_xyz(0.0, 0.5, -3.2).with_scale(Vec3::new(0.7, 0.35, 0.3))));
            });
        }
        FxKind::Crackers => {
            ec.with_children(|c| crate::crackers::string(c, ma, im));
        }
        FxKind::Fire => {
            ec.with_children(|c| {
                c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(im.scorch.clone()), Transform::from_scale(Vec3::new(6.4, 0.04, 6.4)), bevy::light::NotShadowCaster));
                for k in 0..9 {
                    let a = k as f32 / 9.0 * TAU;
                    let rr = if k == 0 { 0.0 } else { 1.9 };
                    c.spawn((
                        Mesh3d(ma.sphere.clone()),
                        MeshMaterial3d(im.flame.clone()),
                        Transform::from_xyz(a.cos() * rr, 0.9, a.sin() * rr).with_scale(Vec3::new(1.7, 2.6, 1.7)),
                        bevy::mesh::MeshTag::new(255 | ((k as u32 * 23 + 7) << 8)),
                        ItemPart { k: 3, i: k },
                        bevy::light::NotShadowCaster,
                    ));
                }
                c.spawn((PointLight { color: Color::srgb(1.0, 0.5, 0.15), intensity: 600_000.0, range: 14.0, ..default() }, Transform::from_xyz(0.0, 1.5, 0.0)));
            });
        }
        FxKind::Bale => {
            // A proper square bale: textured straw body with rounded edges, chopped ends, two twine bands,
            // strands poking out everywhere and a skirt of loose straw on the ground.
            let mut r = rand::rngs::StdRng::seed_from_u64(ent.id as u64 * 7919 + 3);
            let (w, hgt, d) = (1.7f32, 1.05f32, 1.0f32);
            let y0 = hgt * 0.5 + 0.02;
            let tilt = Quat::from_rotation_y(r.gen_range(-0.08..0.08)) * Quat::from_rotation_z(r.gen_range(-0.03..0.03));
            ec.with_children(|c| {
                c.spawn((Transform::from_xyz(0.0, y0, 0.0).with_rotation(tilt), Visibility::default())).with_children(|b| {
                    let cube = |b: &mut ChildSpawnerCommands, m: &Handle<StandardMaterial>, t: Transform| {
                        b.spawn((Mesh3d(ma.cube.clone()), MeshMaterial3d(m.clone()), t));
                    };
                    // core (a bit inset) + rounded long edges
                    let rr = 0.14;
                    cube(b, &im.straw, Transform::from_scale(Vec3::new(w, hgt - rr * 2.0, d)));
                    cube(b, &im.straw, Transform::from_scale(Vec3::new(w, hgt, d - rr * 2.0)));
                    for (sy, sz) in [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                        b.spawn((
                            Mesh3d(ma.capsule.clone()),
                            MeshMaterial3d(im.straw.clone()),
                            Transform::from_xyz(0.0, sy * (hgt * 0.5 - rr), sz * (d * 0.5 - rr))
                                .with_rotation(Quat::from_rotation_z(PI / 2.0))
                                // unit capsule is 2 long; squash the round caps so the ends stay flat-ish
                                .with_scale(Vec3::new(rr * 2.0, w * 0.5 - rr * 0.5, rr * 2.0)),
                        ));
                    }
                    // chopped ends
                    for sx in [-1.0f32, 1.0] {
                        cube(b, &im.straw_end, Transform::from_xyz(sx * (w * 0.5 + 0.005), 0.0, 0.0).with_scale(Vec3::new(0.02, hgt - 0.12, d - 0.12)));
                    }
                    // twine bands, wrapping round the short way
                    for x in [-0.42f32, 0.42] {
                        cube(b, &im.twine, Transform::from_xyz(x, 0.0, 0.0).with_scale(Vec3::new(0.045, hgt + 0.025, d - 0.1)));
                        cube(b, &im.twine, Transform::from_xyz(x, 0.0, 0.0).with_scale(Vec3::new(0.045, hgt - 0.1, d + 0.025)));
                    }
                    // stray strands poking out of every face
                    for k in 0..34 {
                        let face = k % 5;
                        let (p, n) = match face {
                            0 => (Vec3::new(r.gen_range(-0.8..0.8), hgt * 0.5, r.gen_range(-0.45..0.45)), Vec3::Y),
                            1 => (Vec3::new(w * 0.5, r.gen_range(-0.45..0.45), r.gen_range(-0.45..0.45)), Vec3::X),
                            2 => (Vec3::new(-w * 0.5, r.gen_range(-0.45..0.45), r.gen_range(-0.45..0.45)), -Vec3::X),
                            3 => (Vec3::new(r.gen_range(-0.8..0.8), r.gen_range(-0.45..0.45), d * 0.5), Vec3::Z),
                            _ => (Vec3::new(r.gen_range(-0.8..0.8), r.gen_range(-0.45..0.45), -d * 0.5), -Vec3::Z),
                        };
                        let dir = (n + Vec3::new(r.gen_range(-0.9..0.9), r.gen_range(-0.6..0.9), r.gen_range(-0.9..0.9))).normalize();
                        let len = r.gen_range(0.18..0.45);
                        let m = if r.gen_bool(0.6) { &im.tuft } else { &im.tuft2 };
                        cube(b, m, Transform::from_translation(p + dir * len * 0.4).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir)).with_scale(Vec3::new(0.025, len, 0.012)));
                    }
                });
                // loose straw scattered on the ground
                for _ in 0..22 {
                    let a = r.gen_range(0.0..TAU);
                    let dist = r.gen_range(0.7..1.5);
                    let p = Vec3::new(a.cos() * dist * 1.1, 0.03, a.sin() * dist * 0.8);
                    let m = if r.gen_bool(0.5) { &im.tuft } else { &im.tuft2 };
                    c.spawn((
                        Mesh3d(ma.cube.clone()),
                        MeshMaterial3d(m.clone()),
                        Transform::from_translation(p).with_rotation(Quat::from_rotation_y(r.gen_range(0.0..TAU)) * Quat::from_rotation_z(PI / 2.0 + r.gen_range(-0.2..0.2))).with_scale(Vec3::new(0.02, r.gen_range(0.25..0.5), 0.012)),
                        bevy::light::NotShadowCaster,
                    ));
                }
            });
        }
        FxKind::Pigeon => {
            ec.with_children(|c| {
                c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(im.pigeon.clone()), Transform::from_scale(Vec3::new(0.5, 0.45, 0.8))));
                c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(im.pigeon_dark.clone()), Transform::from_xyz(0.0, 0.25, 0.45).with_scale(Vec3::splat(0.32))));
                c.spawn((
                    Mesh3d(ma.cone.clone()),
                    MeshMaterial3d(im.beak.clone()),
                    Transform::from_xyz(0.0, 0.22, 0.68).with_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(0.08, 0.18, 0.08)),
                ));
                for (i, s) in [(0usize, 1.0f32), (1, -1.0)] {
                    c.spawn((
                        Mesh3d(ma.cube.clone()),
                        MeshMaterial3d(im.pigeon_dark.clone()),
                        Transform::from_xyz(s * 0.55, 0.1, 0.0).with_scale(Vec3::new(0.9, 0.05, 0.45)),
                        ItemPart { k: 4, i },
                    ));
                }
                // the dynamite, dangling
                c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(im.dynamite.clone()), Transform::from_xyz(0.0, -0.55, 0.0).with_rotation(Quat::from_rotation_z(PI / 2.0)).with_scale(Vec3::new(0.18, 0.7, 0.18))));
                c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(im.flame.clone()), Transform::from_xyz(0.38, -0.5, 0.0).with_scale(Vec3::splat(0.12)), ItemPart { k: 5, i: 0 }));
            });
        }
    }
    ec.insert(ent);
    id
}

/// Horses spinning from a tornado / trample / pigeon: twirl the model on top of sync_anim's pose.
pub fn spin_visual(mut q: Query<(&Horse, &mut Transform)>) {
    for (h, mut tr) in &mut q {
        if h.spin_t > 0.0 {
            tr.rotate_y(h.spin_t * h.spin_t * 9.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn item_visuals(
    mut commands: Commands,
    time: Res<Time>,
    net: Res<Net>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    horses: Query<&Horse>,
    mut ents: Query<(&ItemEnt, &mut Transform, Option<&mut HorseAnim>), Without<ItemPart>>,
    mut parts: Query<(&ItemPart, &ChildOf, &mut Transform), Without<ItemEnt>>,
) {
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    let mut rng = rand::thread_rng();
    let k = if net.is_client() { 1.0 - (-18.0 * dt).exp() } else { 1.0 };
    for (it, mut tr, anim) in &mut ents {
        match it.kind {
            FxKind::Rope => {
                let a = (it.aux as usize) / 32;
                let b = (it.aux as usize) % 32;
                let pa = horses.iter().find(|h| h.roster_idx == a).map(|h| gv3(h.pos, 1.9));
                let pb = horses.iter().find(|h| h.roster_idx == b).map(|h| gv3(h.pos, 1.7));
                if let (Some(pa), Some(pb)) = (pa, pb) {
                    let d = pb - pa;
                    let len = d.length().max(0.1);
                    tr.translation = (pa + pb) * 0.5;
                    tr.rotation = Quat::from_rotation_arc(Vec3::Y, d / len);
                    tr.scale = Vec3::new(1.0, len, 1.0);
                }
            }
            _ => {
                tr.translation = tr.translation.lerp(it.pos, k);
                let want = Quat::from_rotation_y(it.yaw);
                tr.rotation = if it.kind == FxKind::Tornado { Quat::from_rotation_y(t * 7.0) } else { tr.rotation.slerp(want, k.max(0.25)) };
            }
        }
        if let Some(mut a) = anim {
            a.speed = 55.0;
        }
        let p = tr.translation;
        match it.kind {
            FxKind::Tornado if rng.gen::<f32>() < 50.0 * dt => {
                // dust and debris whipped around the base
                let ang = rng.gen_range(0.0..TAU);
                let off = Vec3::new(ang.cos(), 0.0, ang.sin()) * rng.gen_range(1.0..3.0);
                let v = Vec3::new(-ang.sin(), 0.0, ang.cos()) * 9.0 + Vec3::Y * rng.gen_range(2.0..8.0);
                if rng.gen_bool(0.5) {
                    spawn_dust(&mut commands, &ma.sphere, &fx.puff, p + off + Vec3::Y * 0.4, v * 0.5, rng.gen_range(0.8..1.6), 0.9, 0.0);
                } else {
                    let m = &fx.clods[rng.gen_range(0..fx.clods.len())];
                    spawn_dust(&mut commands, &ma.rock, m, p + off + Vec3::Y * 0.5, v, rng.gen_range(0.1..0.3), 1.0, 9.0);
                }
            }
            FxKind::Bull | FxKind::Ram if rng.gen::<f32>() < 20.0 * dt => {
                let v = Vec3::new(rng.gen_range(-1.5..1.5), rng.gen_range(1.0..3.0), rng.gen_range(-1.5..1.5));
                spawn_dust(&mut commands, &ma.sphere, &fx.puff, p + Vec3::Y * 0.5, v, rng.gen_range(1.0..1.8), 1.0, 0.0);
            }
            FxKind::Fire if rng.gen::<f32>() < 30.0 * dt => {
                let off = Vec3::new(rng.gen_range(-2.5..2.5), 0.3, rng.gen_range(-2.5..2.5));
                let v = Vec3::new(rng.gen_range(-0.5..0.5), rng.gen_range(3.0..6.0), rng.gen_range(-0.5..0.5));
                spawn_dust(&mut commands, &ma.sphere, &fx.fire, p + off, v, rng.gen_range(0.3..0.6), 0.6, -2.0);
                if rng.gen_bool(0.3) {
                    spawn_dust(&mut commands, &ma.sphere, &fx.smoke, p + off + Vec3::Y * 2.0, v * 0.4, 0.8, 1.4, -0.5);
                }
            }
            FxKind::Pigeon if rng.gen::<f32>() < 40.0 * dt => {
                spawn_dust(&mut commands, &ma.sphere, &fx.fire, p - Vec3::Y * 0.5, Vec3::new(rng.gen_range(-1.0..1.0), 1.0, rng.gen_range(-1.0..1.0)), 0.07, 0.3, 0.0);
            }
            _ => {}
        }
    }
    for (pt, parent, mut tr) in &mut parts {
        let Ok((it, _, _)) = ents.get(parent.parent()) else { continue };
        match pt.k {
            2 => {
                // tornado rings: wobble out of line, the funnel bends
                let i = pt.i as f32;
                let y = 0.4 + i * 1.05;
                let r = 0.8 + i.powf(1.35) * 0.55;
                tr.translation = Vec3::new((t * 3.0 + i * 0.6).sin() * i * 0.12, y, (t * 2.3 + i * 0.5).cos() * i * 0.12);
                tr.scale = Vec3::new(r * (1.0 + 0.08 * (t * 9.0 + i).sin()), 0.75, r * (1.0 + 0.08 * (t * 8.0 + i).cos()));
            }
            3 => {
                let i = pt.i as f32;
                let fl = 1.0 + 0.2 * (t * 11.0 + i * 2.1).sin();
                let fade = (it.life / 1.0).clamp(0.0, 1.0);
                tr.scale = Vec3::new(1.7, 2.6 * fl, 1.7) * fade.max(0.05);
            }
            4 => {
                let s = if pt.i == 0 { 1.0 } else { -1.0 };
                tr.rotation = Quat::from_rotation_z(s * (t * 24.0).sin() * 0.7);
            }
            5 => {
                tr.scale = Vec3::splat(0.1 + 0.06 * (t * 30.0).sin().abs());
            }
            6 => {
                // flies: each on its own buzzing loop round the cloud, thinning out at the end
                let i = pt.i as f32;
                let (a, b) = (i * 2.399, i * 0.731);
                let r = FLY_CLOUD_R * (0.25 + 0.75 * (b.sin() * 0.5 + 0.5));
                let sp = 1.5 + (i * 0.37).fract() * 2.5;
                tr.translation = Vec3::new((t * sp + a).cos() * r, 1.0 + 1.6 * (b.cos() * 0.5 + 0.5) + 0.4 * (t * 7.0 + a).sin(), (t * sp * 1.3 + a).sin() * r);
                let left = (it.life / 2.0).clamp(0.0, 1.0);
                tr.scale = Vec3::splat(if (i / 60.0) < left { 0.16 } else { 0.0 });
            }
            _ => {}
        }
    }
}

/// Client: mirror the host's item things.
#[allow(clippy::too_many_arguments)]
pub fn client_items(
    mut commands: Commands,
    mut net: ResMut<Net>,
    fx: Res<FxAssets>,
    ma: Res<ModelAssets>,
    im: Res<ItemMats>,
    mut sfx: ResMut<SfxQueue>,
    mut ents: Query<(Entity, &mut ItemEnt)>,
) {
    if !net.is_client() {
        return;
    }
    let Some(list) = net.item_snap.take() else { return };
    let mut rng = rand::thread_rng();
    for (e, mut it) in &mut ents {
        match list.iter().find(|s| s.id == it.id) {
            Some(s) => {
                it.pos = Vec3::from_array(s.pos);
                it.yaw = s.yaw;
                it.aux = s.aux;
            }
            None => {
                end_fx(&mut commands, &fx, &ma, &mut sfx, it.kind, it.pos, &mut rng);
                if it.kind == FxKind::Pigeon {
                    sfx.0.push((Sfx::Boom, Vec2::new(it.pos.x, it.pos.z)));
                }
                commands.entity(e).despawn();
            }
        }
    }
    for s in &list {
        if !ents.iter().any(|(_, it)| it.id == s.id) {
            let mut ent = ItemEnt::new(s.id, s.kind, Vec3::from_array(s.pos), s.yaw);
            ent.aux = s.aux;
            spawn_visual(&mut commands, &ma, &im, ent);
        }
    }
}

// ============================================================ UFO cow delivery

/// A saucer that chases the leader, then drops a gigantic cow on them (guided all the way down).
#[derive(Component)]
pub struct UfoStrike {
    id: u32,
    owner: Entity,
    owner_name: String,
    target: Entity,
    t: f32,
    pos: Vec3,
    aim: Vec2,
    cow: Option<Entity>,
    cow_y: f32,
    cow_v: f32,
    /// seconds since the cow landed (-1 = still falling / not dropped)
    landed: f32,
}

#[derive(Component)]
struct UfoCow;

#[derive(Component)]
struct UfoBeam;

const UFO_ARRIVE: f32 = 2.4;
const COW_SCALE: f32 = 3.6;
const SQUASH_R: f32 = 8.5;

impl UfoStrike {
    /// For the network snapshot: id, saucer position, falling cow, time since it landed.
    pub fn snap(&self) -> (u32, [f32; 3], Option<[f32; 3]>, f32) {
        let cow = self.cow.map(|_| [self.aim.x, self.cow_y, self.aim.y]);
        (self.id, self.pos.to_array(), cow, self.landed)
    }
}

/// Client-side copy of a host UFO (visual only).
#[derive(Component)]
pub struct UfoGhost {
    id: u32,
    cow: Option<Entity>,
    seen: bool,
}

fn spawn_ufo(commands: &mut Commands, ma: &ModelAssets, im: &ItemMats, s: UfoStrike) {
    let at = s.pos;
    let e = commands.spawn((Transform::from_translation(at), Visibility::default(), s, DespawnOnExit(GameState::Race))).id();
    ufo_body(commands, e, ma, im);
}

pub fn ufo_body(commands: &mut Commands, e: Entity, ma: &ModelAssets, im: &ItemMats) {
    commands.entity(e).with_children(|c| {
        let sh = |c: &mut ChildSpawnerCommands, m: &Handle<Mesh>, mat: &Handle<StandardMaterial>, t: Transform| {
            c.spawn((Mesh3d(m.clone()), MeshMaterial3d(mat.clone()), t));
        };
        // saucer + dome + a little alien inside, waving
        sh(c, &ma.sphere, &im.ufo_metal, Transform::from_scale(Vec3::new(8.0, 1.4, 8.0)));
        sh(c, &ma.sphere, &im.ufo_metal, Transform::from_xyz(0.0, -0.45, 0.0).with_scale(Vec3::new(4.0, 1.0, 4.0)));
        sh(c, &ma.sphere, &im.alien, Transform::from_xyz(0.0, 1.0, 0.0).with_scale(Vec3::new(0.9, 1.1, 0.9)));
        for s in [-1.0f32, 1.0] {
            sh(c, &ma.sphere, &im.cow_black, Transform::from_xyz(0.22 * s, 1.15, 0.38).with_scale(Vec3::new(0.25, 0.35, 0.12)));
            sh(c, &ma.capsule, &im.alien, Transform::from_xyz(0.15 * s, 1.75, 0.0).with_rotation(Quat::from_rotation_z(-0.4 * s)).with_scale(Vec3::new(0.06, 0.3, 0.06)));
            sh(c, &ma.sphere, &im.ufo_light, Transform::from_xyz(0.3 * s, 2.05, 0.0).with_scale(Vec3::splat(0.14)));
        }
        sh(c, &ma.sphere, &im.ufo_glass, Transform::from_xyz(0.0, 0.8, 0.0).with_scale(Vec3::new(3.0, 2.6, 3.0)));
        for k in 0..10 {
            let a = k as f32 / 10.0 * TAU;
            sh(c, &ma.sphere, &im.ufo_light, Transform::from_xyz(a.cos() * 3.7, -0.1, a.sin() * 3.7).with_scale(Vec3::splat(0.45)));
        }
        // tractor beam (shown while the cow is on its way down)
        c.spawn((Mesh3d(ma.cone.clone()), MeshMaterial3d(im.beam.clone()), Transform::from_xyz(0.0, -11.0, 0.0).with_scale(Vec3::new(9.0, 21.0, 9.0)), Visibility::Hidden, UfoBeam));
    });
}

fn spawn_cow(commands: &mut Commands, ma: &ModelAssets, im: &ItemMats, at: Vec3) -> Entity {
    commands
        .spawn((Transform::from_translation(at).with_scale(Vec3::splat(COW_SCALE)), Visibility::default(), UfoCow, DespawnOnExit(GameState::Race)))
        .with_children(|c| {
            let sh = |c: &mut ChildSpawnerCommands, m: &Handle<Mesh>, mat: &Handle<StandardMaterial>, t: Transform| {
                c.spawn((Mesh3d(m.clone()), MeshMaterial3d(mat.clone()), t));
            };
            sh(c, &ma.sphere, &im.cow_white, Transform::from_xyz(0.0, 0.0, 0.0).with_scale(Vec3::new(1.4, 1.25, 2.4)));
            sh(c, &ma.sphere, &im.cow_black, Transform::from_xyz(0.45, 0.2, 0.2).with_scale(Vec3::new(0.6, 0.6, 0.8)));
            sh(c, &ma.sphere, &im.cow_black, Transform::from_xyz(-0.4, 0.0, -0.5).with_scale(Vec3::new(0.7, 0.6, 0.7)));
            sh(c, &ma.sphere, &im.cow_white, Transform::from_xyz(0.0, 0.5, 1.35).with_scale(Vec3::new(0.8, 0.8, 0.95)));
            sh(c, &ma.sphere, &im.cow_pink, Transform::from_xyz(0.0, 0.35, 1.8).with_scale(Vec3::new(0.6, 0.45, 0.35)));
            sh(c, &ma.sphere, &im.cow_pink, Transform::from_xyz(0.0, -0.6, -0.4).with_scale(Vec3::new(0.5, 0.35, 0.5)));
            for s in [-1.0f32, 1.0] {
                // shocked eyes
                sh(c, &ma.sphere, &im.cow_white, Transform::from_xyz(0.25 * s, 0.75, 1.75).with_scale(Vec3::splat(0.3)));
                sh(c, &ma.sphere, &im.cow_black, Transform::from_xyz(0.25 * s, 0.78, 1.88).with_scale(Vec3::splat(0.1)));
            }
            // legs splayed out like a skydiver
            for (x, z) in [(-0.4f32, 0.8f32), (0.4, 0.8), (-0.4, -0.8), (0.4, -0.8)] {
                sh(c, &ma.capsule, &im.cow_white, Transform::from_xyz(x * 1.6, -0.3, z * 1.1).with_rotation(Quat::from_rotation_z(-x.signum() * 1.1) * Quat::from_rotation_x(z.signum() * 0.4)).with_scale(Vec3::new(0.3, 0.45, 0.3)));
            }
        })
        .id()
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn ufo_strikes(
    mut commands: Commands,
    time: Res<Time>,
    ma: Res<ModelAssets>,
    im: Res<ItemMats>,
    mut race: ResMut<RaceState>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut shake: ResMut<CamShake>,
    mut sfx: ResMut<SfxQueue>,
    mut ufos: Query<(Entity, &mut UfoStrike, &mut Transform, &Children), Without<UfoCow>>,
    mut cows: Query<&mut Transform, (With<UfoCow>, Without<UfoStrike>)>,
    mut beams: Query<&mut Visibility, With<UfoBeam>>,
    mut horses: Query<(Entity, &mut Horse)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (ue, mut u, mut tr, kids) in &mut ufos {
        u.t += dt;
        // keep tracking the target (it can't escape)
        // (it matches their speed as it closes in, so there's no outrunning it, and follows them up off a jump)
        let mut up = 0.0;
        if let Ok((_, th)) = horses.get(u.target) {
            let moved = th.pos - u.aim;
            u.aim = th.pos;
            up = th.air();
            // (it waits for you to come down off the big jump)
            if (th.surge > 0.0 || th.launch_t > 0.0) && u.cow.is_none() {
                u.t = u.t.min(UFO_ARRIVE - 0.9);
            }
            if moved.length() < 20.0 && u.landed < 0.0 {
                let k = (u.t / 1.2).min(1.0);
                u.pos += v3(moved * k, 0.0);
            }
        }
        let tgt3 = gv3(u.aim, 22.0 + up);
        let t = u.t;
        if u.cow.is_none() {
            // swoop in, overshoot a little, settle over them
            let k = (dt * if t < UFO_ARRIVE { 2.8 } else { 8.0 }).min(1.0);
            u.pos = u.pos.lerp(tgt3, k);
            if t >= UFO_ARRIVE {
                let at = u.pos - Vec3::Y * 3.0;
                u.cow = Some(spawn_cow(&mut commands, &ma, &im, at));
                u.cow_y = at.y;
                u.cow_v = 0.0;
                for k in kids.iter() {
                    if let Ok(mut v) = beams.get_mut(k) {
                        *v = Visibility::Inherited;
                    }
                }
            }
        } else if u.landed < 0.0 {
            u.pos = u.pos.lerp(tgt3, (dt * 10.0).min(1.0));
            u.cow_v += 38.0 * dt;
            u.cow_y -= u.cow_v * dt;
            let ground_y = gv3(u.aim, up).y;
            if let Some(ce) = u.cow {
                if let Ok(mut ct) = cows.get_mut(ce) {
                    ct.translation = Vec3::new(u.aim.x, u.cow_y.max(ground_y + 1.2 * COW_SCALE * 0.6), u.aim.y);
                    ct.rotate_y(dt * 5.0);
                    ct.rotate_local_z(dt * 2.0);
                }
            }
            if u.cow_y <= ground_y + 2.5 {
                u.landed = 0.0;
                // SPLAT: the target, and anyone close enough to be under a cow that size
                let mut n = 0;
                let (owner, oname) = (u.owner, u.owner_name.clone());
                for (oe, mut oh) in &mut horses {
                    if oh.finished.is_some() || oh.fall_t > 0.0 || oh.gold_t > 0.0 || (oe != u.target && oh.pos.distance(u.aim) > SQUASH_R) {
                        continue;
                    }
                    n += 1;
                    oh.tag_hit(Some(owner));
                    oh.health = 0.0;
                    oh.speed = 0.0;
                    if oh.human {
                        shake.add(oh.slot, 2.0);
                        callout.say_to(oh.slot, ["FLATTENED BY A COW FROM SPACE", "MOO. (you are dead)", "the cow is fine. you are not."][rand::thread_rng().gen_range(0..3)], RED, 2.5);
                    }
                    let oh = &mut *oh;
                    knock_down(oh, &mut race, &mut callout, &mut feed);
                    // (a cow is quick: up again in half the time)
                    if !race.deathmatch {
                        oh.fall_t = oh.fall_t.min(1.0);
                    }
                }
                sfx.0.push((Sfx::Boom, u.aim));
                sfx.0.push((Sfx::Thud, u.aim));
                for _ in 0..5 {
                    let o = Vec2::new(rand::thread_rng().gen_range(-5.0..5.0), rand::thread_rng().gen_range(-5.0..5.0));
                    let mut ent = ItemEnt::new(race.alloc_id(), FxKind::Fire, gv3(u.aim + o, 0.0), 0.0);
                    ent.life = 0.5;
                    spawn_visual(&mut commands, &ma, &im, ent);
                }
                feed.push(format!("COW DELIVERED. {n} flattened (courtesy of {oname})"));
                if let Ok((_, oh)) = horses.get(owner) {
                    if oh.human {
                        callout.say_to(oh.slot, format!("DELIVERY COMPLETE: {n} flattened"), GOLD, 1.8);
                    }
                }
                for k in kids.iter() {
                    if let Ok(mut v) = beams.get_mut(k) {
                        *v = Visibility::Hidden;
                    }
                }
            }
        } else {
            // the cow sits there squashed for a bit; the UFO leaves in a hurry
            u.landed += dt;
            let l = u.landed;
            if let Some(ce) = u.cow {
                if let Ok(mut ct) = cows.get_mut(ce) {
                    let squash = 1.0 - 0.35 * (l * 6.0).min(1.0) + 0.1 * (l * 18.0).sin() * (-l * 3.0).exp();
                    ct.scale = Vec3::new(COW_SCALE * (2.0 - squash), COW_SCALE * squash, COW_SCALE * (2.0 - squash));
                }
            }
            u.pos += Vec3::new(0.0, 30.0 * l, 12.0 * l) * dt;
            if l > 3.0 {
                if let Some(ce) = u.cow {
                    commands.entity(ce).despawn();
                }
                commands.entity(ue).despawn();
                continue;
            }
        }
        tr.translation = u.pos;
        tr.rotation = Quat::from_rotation_y(t * 4.0) * Quat::from_rotation_z((t * 3.0).sin() * 0.15) * Quat::from_rotation_x((t * 2.3).cos() * 0.1);
    }
}
/// Client: mirror the host's UFOs (saucer, falling cow, squash) from the snapshot.
#[allow(clippy::type_complexity)]
fn client_ufos(
    mut commands: Commands,
    time: Res<Time>,
    mut net: ResMut<Net>,
    ma: Res<ModelAssets>,
    im: Res<ItemMats>,
    mut ghosts: Query<(Entity, &mut UfoGhost, &mut Transform), Without<UfoCow>>,
    mut cows: Query<&mut Transform, (With<UfoCow>, Without<UfoGhost>)>,
) {
    if !net.is_client() {
        return;
    }
    let t = time.elapsed_secs();
    let Some(list) = net.ufo_snap.take() else { return };
    for (_, mut g, _) in &mut ghosts {
        g.seen = false;
    }
    for (id, pos, cow, landed) in list {
        let pos = Vec3::from_array(pos);
        let found = ghosts.iter_mut().find(|(_, g, _)| g.id == id).map(|(e, _, _)| e);
        let e = match found {
            Some(e) => e,
            None => {
                let e = commands.spawn((Transform::from_translation(pos), Visibility::default(), UfoGhost { id, cow: None, seen: true }, DespawnOnExit(GameState::Race))).id();
                ufo_body(&mut commands, e, &ma, &im);
                continue;
            }
        };
        let Ok((_, mut g, mut tr)) = ghosts.get_mut(e) else { continue };
        g.seen = true;
        tr.translation = pos;
        tr.rotation = Quat::from_rotation_y(t * 4.0) * Quat::from_rotation_z((t * 3.0).sin() * 0.15);
        if let Some(c) = cow {
            let c = Vec3::from_array(c);
            let ce = match g.cow {
                Some(ce) => ce,
                None => {
                    let ce = spawn_cow(&mut commands, &ma, &im, c);
                    g.cow = Some(ce);
                    ce
                }
            };
            if let Ok(mut ct) = cows.get_mut(ce) {
                ct.translation = c.max(Vec3::new(f32::MIN, gv3(Vec2::new(c.x, c.z), 1.2 * COW_SCALE * 0.6).y, f32::MIN));
                if landed >= 0.0 {
                    let squash = 1.0 - 0.35 * (landed * 6.0).min(1.0);
                    ct.scale = Vec3::new(COW_SCALE * (2.0 - squash), COW_SCALE * squash, COW_SCALE * (2.0 - squash));
                } else {
                    ct.rotate_y(0.08);
                }
            }
        }
    }
    for (e, g, _) in &ghosts {
        if !g.seen {
            if let Some(ce) = g.cow {
                commands.entity(ce).despawn();
            }
            commands.entity(e).despawn();
        }
    }
}