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
        app.init_resource::<ItemUses>().add_systems(Startup, init_item_mats);
    }
}

/// Items used this frame (filled by horse_physics, consumed by apply_item_uses).
#[derive(Resource, Default)]
pub struct ItemUses(pub Vec<(Entity, Item)>);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FxKind {
    Rope,
    Tornado,
    Bull,
    Fire,
    Bale,
    Pigeon,
    Ram,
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
    /// Rope: owner roster idx * 16 + target roster idx. Others: free.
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
    rope: Handle<StandardMaterial>,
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
    dynamite: Handle<StandardMaterial>,
    scorch: Handle<StandardMaterial>,
    flame: Handle<StandardMaterial>,
}

fn init_item_mats(mut commands: Commands, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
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
    commands.insert_resource(ItemMats {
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
    });
}

// ============================================================ item roll

/// Position-weighted item box: the further back you are, the bigger the toys.
pub fn roll_item(place: usize, rng: &mut impl Rng) -> Item {
    // Debug: HORSE_ITEM_CYCLE=1 hands out the new items in turn (for testing them all).
    if std::env::var("HORSE_ITEM_CYCLE").is_ok() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        const ALL: [Item; 9] = [Item::Ram, Item::MuleCurse, Item::Stampede, Item::Tornado, Item::Lasso, Item::Pigeon, Item::GhostPepper(3), Item::Haybale, Item::Moonshine];
        return ALL[N.fetch_add(1, Ordering::Relaxed) % ALL.len()];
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
    let table: &[(Item, f32)] = match place {
        0..=2 => &[
            (Item::BearTrap, 18.0),
            (Item::BeanCan, 14.0),
            (Item::Haybale, 22.0),
            (Item::Lasso, 16.0),
            (Item::GoldenCarrot, 12.0),
            (Item::PoopBomb, 12.0),
            (Item::Tornado, 6.0),
            (Item::Ram, 8.0),
        ],
        3..=4 => &[
            (Item::Lasso, 18.0),
            (Item::Tornado, 15.0),
            (Item::GhostPepper(3), 15.0),
            (Item::PoopBomb, 12.0),
            (Item::GoldenCarrot, 10.0),
            (Item::BeanCan, 8.0),
            (Item::Moonshine, 10.0),
            (Item::Haybale, 6.0),
            (Item::BearTrap, 6.0),
            (Item::Ram, 14.0),
        ],
        _ => &[
            (Item::GhostPepper(3), 16.0),
            (Item::Moonshine, 15.0),
            (Item::Tornado, 13.0),
            (Item::Lasso, 12.0),
            (Item::Stampede, 11.0),
            (Item::Pigeon, 11.0),
            (Item::GoldenCarrot, 8.0),
            (Item::PoopBomb, 6.0),
            (Item::Ram, 12.0),
            (Item::MuleCurse, if place >= 6 { 12.0 } else { 7.0 }),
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
    for mut h in &mut q {
        if h.spin_t > 0.0 {
            h.ctl.steer = 0.0;
            h.ctl.drift = false;
            h.ctl.throttle = h.ctl.throttle.min(0.3);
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
            .map(|(oe, h)| Who { e: oe, pos: h.pos, prog: h.progress, speed: h.speed, place: h.place, down: h.fall_t > 0.0, roster: h.roster_idx, idx: h.idx, name: h.name.clone() })
            .collect();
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
                    .filter(|w| w.e != e && !w.down && w.prog - me.prog > 1.5 && w.prog - me.prog < 90.0 && w.pos.distance(me.pos) < 85.0)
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
                        ent.aux = (me.roster * 16 + troster) as f32;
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
                let n = 9;
                let gap = who.iter().map(|w| w.prog).fold(me.prog, f32::max) - me.prog;
                for k in 0..n {
                    let lat = (-0.8 + 1.6 * k as f32 / (n - 1) as f32) * track.half_w + rng.gen_range(-1.0..1.0);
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
                    mh.item = Some(Item::GhostPepper(n - 1));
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
                        callout.say_to(th.slot, "A DYNAMITE PIGEON IS COMING FOR YOU. JUMP WHEN IT DIVES!", RED, 2.5);
                    }
                }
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
                    if oe == e || oh.fall_t > 0.0 || oh.lep_t > 0.0 || oh.finished.is_some() {
                        continue;
                    }
                    n += 1;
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
                                callout.say_to(th.slot, "A RAM IS CHARGING AT YOU. JUMP!", RED, 2.0);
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
        let drafting = h.speed > 25.0
            && h.fall_t <= 0.0
            && bodies.iter().any(|(oe, p, sp)| {
                let rel = *p - h.pos;
                let ahead = rel.dot(f);
                *oe != e && *sp > 15.0 && ahead > 3.0 && ahead < 16.0 && rel.dot(n).abs() < 2.0
            });
        if drafting {
            h.draft_t += dt;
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
                    if it.hit.contains(&he) || h.fall_t > 0.0 || h.invuln_t > 0.0 || h.lep_t > 0.0 || h.air() > min_air {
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
                    let dmg = if h.buffalo_t > 0.0 { dmg * 0.4 } else { dmg };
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
            FxKind::Fire => {
                let p2 = Vec2::new(it.pos.x, it.pos.z);
                for (he, mut h) in &mut horses {
                    if (Some(he) == it.owner && it.age < 1.5) || h.fall_t > 0.0 || h.air() > 0.8 || h.lep_t > 0.0 || h.pos.distance(p2) > 3.4 {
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
                    if (Some(he) == it.owner && it.age < 1.0) || h.fall_t > 0.0 || h.air() > 0.9 || h.pos.distance(p2) > 1.4 + 0.6 * h.stats.scale {
                        continue;
                    }
                    let h = &mut *h;
                    gone = true;
                    sfx.0.push((Sfx::Thud, p2));
                    if h.buffalo_t <= 0.0 && h.lep_t <= 0.0 {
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
                    Some((_, tp, tprog, _)) if tprog - (it.s + it.aux) < 24.0 => {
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
                    if h.air() > 1.0 || h.invuln_t > 0.0 || h.lep_t > 0.0 {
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
                        callout.say_to(th.slot, "PIGEON DIVING!! JUMP NOW!!", RED, 1.2);
                    }
                }
                if to.length() < 2.6 {
                    gone = true;
                    let p2 = th.pos;
                    sfx.0.push((Sfx::Boom, p2));
                    let th = &mut *th;
                    if th.air() > 0.6 || th.invuln_t > 0.0 || th.lep_t > 0.0 {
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
        FxKind::Fire => {
            ec.with_children(|c| {
                c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(im.scorch.clone()), Transform::from_scale(Vec3::new(6.4, 0.04, 6.4)), bevy::light::NotShadowCaster));
                for k in 0..9 {
                    let a = k as f32 / 9.0 * TAU;
                    let rr = if k == 0 { 0.0 } else { 1.9 };
                    c.spawn((
                        Mesh3d(ma.cone.clone()),
                        MeshMaterial3d(im.flame.clone()),
                        Transform::from_xyz(a.cos() * rr, 0.6, a.sin() * rr).with_scale(Vec3::new(0.7, 1.4, 0.7)),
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
                let a = (it.aux as usize) / 16;
                let b = (it.aux as usize) % 16;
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
                spawn_dust(&mut commands, &ma.cube, &fx.fire, p + off, v, rng.gen_range(0.15..0.35), 0.6, -2.0);
                if rng.gen_bool(0.3) {
                    spawn_dust(&mut commands, &ma.sphere, &fx.smoke, p + off + Vec3::Y * 2.0, v * 0.4, 0.8, 1.4, -0.5);
                }
            }
            FxKind::Pigeon if rng.gen::<f32>() < 40.0 * dt => {
                spawn_dust(&mut commands, &ma.cube, &fx.fire, p - Vec3::Y * 0.5, Vec3::new(rng.gen_range(-1.0..1.0), 1.0, rng.gen_range(-1.0..1.0)), 0.07, 0.3, 0.0);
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
                let fl = 1.0 + 0.35 * (t * 17.0 + i * 2.1).sin();
                let fade = (it.life / 1.0).clamp(0.0, 1.0);
                tr.scale = Vec3::new(0.7, 1.4 * fl, 0.7) * fade.max(0.05);
            }
            4 => {
                let s = if pt.i == 0 { 1.0 } else { -1.0 };
                tr.rotation = Quat::from_rotation_z(s * (t * 24.0).sin() * 0.7);
            }
            5 => {
                tr.scale = Vec3::splat(0.1 + 0.06 * (t * 30.0).sin().abs());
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
