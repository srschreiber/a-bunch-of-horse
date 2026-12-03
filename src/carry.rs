//! The item you're holding hangs off the back of your horse on a rope, where everyone can see it.
//! Using it throws it, drops it or feeds it to the horse, with a burst and a sound to match.
//!
//! All of this is driven by the replicated item slot and timers, so it looks the same online. What the
//! items actually do: items.rs.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use rand::Rng;

use crate::audio::{buf, lowpass, normalize, play, t_of, wav, Noise};
use crate::model::{HorseAnim, ModelAssets};
use crate::race::{spawn_dust, CamShake, FxAssets, Horse, Item, RaceSet};
use crate::GameState;

pub struct CarryPlugin;

impl Plugin for CarryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Kit>()
            .add_systems(Update, (watch, swing, rings).chain().in_set(RaceSet::Visual).after(crate::items::spin_visual));
    }
}

/// Where the rope is tied (horse space) and where the item hangs from there.
const TIE: Vec3 = Vec3::new(0.0, 1.75, -1.55);
const HANG: Vec3 = Vec3::new(0.0, -0.05, -1.25);
/// How long the item takes to fly off once used.
const FLING: f32 = 0.34;
/// The HUD spins through the items first; yours appears on the rope when it stops.
const ROULETTE: f32 = 0.85;

#[derive(Clone, Copy, PartialEq)]
enum How {
    /// Over the horse's head and away up the track.
    Throw,
    /// Cut loose behind.
    Drop,
    /// Into the horse.
    Eat,
}

fn how(i: Item) -> How {
    match i {
        Item::Lasso | Item::Tornado | Item::Ram | Item::Pigeon | Item::Ufo | Item::Firecracker | Item::Stampede => How::Throw,
        Item::BearTrap | Item::Haybale | Item::PoopBomb | Item::FlySwarm | Item::WhoopieCushion => How::Drop,
        _ => How::Eat,
    }
}

#[derive(Clone, Copy)]
enum C {
    Steel,
    Dark,
    Red,
    Gold,
    Leaf,
    Brown,
    Straw,
    Rope,
    Pink,
    White,
    Grey,
    Purple,
    Glass,
    Flame,
    Alien,
}

#[derive(Resource)]
pub struct Kit {
    mats: Vec<Handle<StandardMaterial>>,
    glow: Vec<Handle<StandardMaterial>>,
    torus: Handle<Mesh>,
    ring: Handle<Mesh>,
    whoosh: Handle<AudioSource>,
    drop: Handle<AudioSource>,
    gulp: Handle<AudioSource>,
    got: Handle<AudioSource>,
}

impl FromWorld for Kit {
    fn from_world(w: &mut World) -> Self {
        let mut m = w.resource_mut::<Assets<StandardMaterial>>();
        let mut lit = |r: f32, g: f32, b: f32, rough: f32, metal: f32| m.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: rough, metallic: metal, ..default() });
        let mut mats = vec![
            lit(0.75, 0.77, 0.8, 0.3, 0.5),
            lit(0.1, 0.1, 0.12, 0.6, 0.2),
            lit(0.86, 0.1, 0.07, 0.4, 0.0),
            lit(1.0, 0.7, 0.12, 0.28, 0.3),
            lit(0.2, 0.62, 0.18, 0.7, 0.0),
            lit(0.36, 0.2, 0.1, 0.65, 0.0),
            lit(0.93, 0.78, 0.36, 0.95, 0.0),
            lit(0.72, 0.55, 0.3, 0.9, 0.0),
            lit(0.96, 0.45, 0.58, 0.4, 0.0),
            lit(0.97, 0.97, 1.0, 0.7, 0.0),
            lit(0.55, 0.58, 0.62, 0.8, 0.0),
        ];
        mats.push(m.add(StandardMaterial { base_color: Color::srgb(0.5, 0.2, 0.85), emissive: LinearRgba::rgb(1.6, 0.3, 3.6), ..default() }));
        mats.push(m.add(StandardMaterial { base_color: Color::srgba(0.75, 0.92, 1.0, 0.28), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.05, ..default() }));
        mats.push(m.add(StandardMaterial { base_color: Color::srgb(1.0, 0.55, 0.12), emissive: LinearRgba::rgb(14.0, 4.5, 0.5), unlit: true, ..default() }));
        mats.push(m.add(StandardMaterial { base_color: Color::srgb(0.4, 1.0, 0.4), emissive: LinearRgba::rgb(2.0, 9.0, 2.0), unlit: true, ..default() }));
        let mut glow = |r: f32, g: f32, b: f32| m.add(StandardMaterial { base_color: Color::linear_rgba(r, g, b, 0.85), alpha_mode: AlphaMode::Add, unlit: true, cull_mode: None, ..default() });
        // gold, orange, green, purple, white
        let glow = vec![glow(1.3, 0.7, 0.1), glow(1.5, 0.38, 0.04), glow(0.25, 1.0, 0.08), glow(0.6, 0.12, 1.3), glow(0.35, 0.5, 0.75)];
        let mut me = w.resource_mut::<Assets<Mesh>>();
        let torus = me.add(Torus { minor_radius: 0.12, major_radius: 0.4 });
        let ring = me.add(Torus { minor_radius: 0.022, major_radius: 1.0 });
        let mut a = w.resource_mut::<Assets<AudioSource>>();
        let mut add = |s: Vec<f32>| a.add(AudioSource { bytes: Arc::from(wav(&s).into_boxed_slice()) });
        Kit { mats, glow, torus, ring, whoosh: add(whoosh()), drop: add(clunk()), gulp: add(gulp()), got: add(got()) }
    }
}

/// On the rope's knot; the item and the rope are its children.
#[derive(Component)]
struct Carried {
    horse: Entity,
    item: Item,
    age: f32,
    /// Counts up once used.
    used: Option<f32>,
    off: Vec3,
    vel: Vec3,
    heading: f32,
}

#[derive(Component)]
struct Dangler;

#[derive(Component)]
struct Tether;

#[derive(Component)]
struct Ring {
    t: f32,
    dur: f32,
    size: f32,
    /// Keeps up with whoever set it off.
    vel: Vec3,
}

#[derive(Default, Clone, Copy)]
struct Seen {
    item: Option<Item>,
    prop: Option<Entity>,
    mule: f32,
    wings: f32,
    panic: f32,
}

/// Somebody picked up or used an item, or something just happened to a horse.
#[allow(clippy::too_many_arguments)]
fn watch(
    mut commands: Commands,
    kit: Res<Kit>,
    ma: Res<ModelAssets>,
    fx: Res<FxAssets>,
    horses: Query<(Entity, &Horse, &Transform)>,
    mut carried: Query<&mut Carried>,
    mut shake: ResMut<CamShake>,
    mut seen: Local<HashMap<Entity, Seen>>,
) {
    let me = horses.iter().find(|(_, h, _)| h.is_player).map(|(_, h, _)| h.pos).unwrap_or_default();
    seen.retain(|e, _| horses.contains(*e));
    for (e, h, tr) in &horses {
        let s = seen.entry(e).or_default();
        let att = if h.is_player { 1.0 } else { (1.0 - h.pos.distance(me) / 55.0).max(0.0).powi(2) * 0.6 };
        let at = |v: Vec3| tr.transform_point(v + Vec3::Y * h.air());
        if h.item != s.item {
            if let Some(p) = s.prop.take() {
                let used = s.item.unwrap_or(Item::WhoopieCushion);
                // (eliminated riders just lose it)
                if let Ok(mut c) = carried.get_mut(p) {
                    (c.used, c.age) = (Some(0.0), c.age.max(1.0));
                }
                let g = glow_of(used);
                match how(used) {
                    How::Throw => {
                        play(&mut commands, &kit.whoosh, 0.7 * att, 1.0);
                        ring(&mut commands, &kit, g, h, at(Vec3::new(0.0, 1.2, 0.4)), 3.2, 0.35);
                    }
                    How::Drop => {
                        play(&mut commands, &kit.drop, 0.75 * att, 1.0);
                        ring(&mut commands, &kit, g, h, at(Vec3::new(0.0, 0.25, -3.0)), 2.6, 0.35);
                    }
                    How::Eat => {
                        play(&mut commands, &kit.gulp, 0.8 * att, 1.0);
                        ring(&mut commands, &kit, g, h, at(Vec3::new(0.0, 0.3, 0.0)), 4.0, 0.5);
                    }
                }
                if att > 0.05 {
                    sparks(&mut commands, &kit, &ma, g, at(Vec3::new(0.0, 1.4, if how(used) == How::Eat { 2.4 } else { -2.4 })), h, 14);
                }
                if h.is_player {
                    shake.0 += 0.3;
                }
            }
            if let Some(i) = h.item {
                s.prop = Some(tie_on(&mut commands, &kit, &ma, e, i, h.heading, if s.item.is_some() { ROULETTE } else { 0.0 }));
                if h.is_player && s.item.is_none() {
                    play(&mut commands, &kit.got, 0.4, 1.0);
                }
            }
            s.item = h.item;
        }
        // what it does to them
        if att > 0.02 {
            if h.mule_t > s.mule + 1.0 {
                ring(&mut commands, &kit, 3, h, at(Vec3::new(0.0, 0.4, 0.0)), 4.5, 0.6);
                sparks(&mut commands, &kit, &ma, 3, at(Vec3::Y * 1.6), h, 26);
            }
            if h.wings_t > s.wings + 1.0 && s.wings <= 0.0 {
                let mut rng = rand::thread_rng();
                for _ in 0..22 {
                    let v = Vec3::new(rng.gen_range(-5.0..5.0), rng.gen_range(1.0..5.0), rng.gen_range(-5.0..5.0));
                    spawn_dust(&mut commands, &ma.cube, &kit.mats[C::White as usize], at(Vec3::Y * 2.0), v, rng.gen_range(0.08..0.2), rng.gen_range(0.8..1.5), 4.0);
                }
            }
            if h.panic_t > s.panic + 1.0 {
                ring(&mut commands, &kit, 1, h, at(Vec3::new(0.0, 3.2, 1.6)), 1.6, 0.35);
            }
        }
        (s.mule, s.wings, s.panic) = (h.mule_t, h.wings_t, h.panic_t);
        let _ = &fx;
    }
}

fn glow_of(i: Item) -> usize {
    match i {
        Item::GoldenCarrot | Item::Lasso | Item::Haybale => 0,
        Item::GhostPepper(_) | Item::Firecracker | Item::Pigeon | Item::PoopBomb | Item::Stampede | Item::Moonshine => 1,
        Item::BeanCan | Item::FlySwarm | Item::Leprechaun | Item::Ufo | Item::WhoopieCushion => 2,
        Item::MuleCurse => 3,
        _ => 4,
    }
}

fn ring(commands: &mut Commands, kit: &Kit, g: usize, h: &Horse, at: Vec3, size: f32, dur: f32) {
    let vel = Vec3::new(h.move_h.sin(), 0.0, h.move_h.cos()) * h.speed;
    commands.spawn((Mesh3d(kit.ring.clone()), MeshMaterial3d(kit.glow[g].clone()), Transform::from_translation(at).with_scale(Vec3::splat(0.01)), Ring { t: 0.0, dur, size, vel }, NotShadowCaster, DespawnOnExit(GameState::Race)));
}

fn sparks(commands: &mut Commands, kit: &Kit, ma: &ModelAssets, g: usize, at: Vec3, h: &Horse, n: usize) {
    let mut rng = rand::thread_rng();
    let along = Vec3::new(h.heading.sin(), 0.0, h.heading.cos()) * h.speed * 0.8;
    for _ in 0..n {
        let v = Vec3::new(rng.gen_range(-1.0..1.0), rng.gen_range(-0.2..1.4), rng.gen_range(-1.0..1.0)) * 6.5 + along;
        spawn_dust(commands, &ma.sphere, &kit.glow[g], at, v, rng.gen_range(0.07..0.18), rng.gen_range(0.25..0.6), 12.0);
    }
}

fn rings(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Ring, &mut Transform)>) {
    for (e, mut r, mut tr) in &mut q {
        r.t += time.delta_secs();
        tr.translation += r.vel * time.delta_secs();
        let k = r.t / r.dur;
        if k >= 1.0 {
            commands.entity(e).despawn();
            continue;
        }
        // fast out, then thins away to nothing
        let s = r.size * (1.0 - (1.0 - k).powi(3));
        tr.scale = Vec3::new(s, r.size * 1.6 * (1.0 - k).powi(2), s);
    }
}

/// Hang everything off the horses, after they've been placed for this frame.
fn swing(
    mut commands: Commands,
    time: Res<Time>,
    mut horses: Query<(&Horse, &Transform, &mut HorseAnim), Without<Carried>>,
    mut q: Query<(Entity, &mut Carried, &mut Transform, &mut Visibility, &Children)>,
    mut parts: Query<(&mut Transform, Has<Dangler>), (Or<(With<Dangler>, With<Tether>)>, Without<Carried>, Without<Horse>)>,
) {
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    for (e, mut c, mut tr, mut vis, kids) in &mut q {
        let Ok((h, ht, mut a)) = horses.get_mut(c.horse) else {
            commands.entity(e).despawn();
            continue;
        };
        c.age += dt;
        let turn = crate::race::wrap(h.heading - c.heading) / dt.max(1e-3);
        c.heading = h.heading;
        let run = (a.speed / 18.0).clamp(0.0, 1.0);
        // a springy rope: swings wide in corners, bounces with the gallop, trails back at speed
        let rest = HANG + Vec3::new((turn * 0.5 * run).clamp(-1.0, 1.0), a.phase.sin().abs() * 0.3 * run + 0.25 * run, -0.35 * run) ;
        let (o, v) = (c.off, c.vel);
        c.vel += ((rest - o) * 95.0 - v * 8.0) * dt;
        let v = c.vel;
        c.off += v * dt;
        // it dangles, it doesn't orbit
        c.off = rest + (c.off - rest).clamp_length_max(1.4);
        let big = 1.0 + 0.45 * a.buffalo;
        tr.translation = ht.transform_point((TIE - Vec3::Z * a.long * (1.0 - a.buffalo.max(a.mule))) * big + Vec3::Y * (a.air + a.hop));
        tr.rotation = ht.rotation;
        tr.scale = Vec3::splat(h.stats.scale);

        let mut size = {
            // pops in with a bit of overshoot
            let k = (c.age / 0.35).clamp(0.0, 1.0);
            1.0 + 2.7 * (k - 1.0).powi(3) + 1.7 * (k - 1.0).powi(2)
        };
        let mut at = c.off;
        let mut spin = Quat::from_rotation_y(0.35 * (t * 1.7 + c.age).sin()) * Quat::from_rotation_z(-c.off.x * 0.5) * Quat::from_rotation_x(v.y * 0.06);
        let mut rope = c.used.is_none();
        if let Some(u) = c.used.as_mut() {
            *u += dt;
            let k = (*u / FLING).clamp(0.0, 1.0);
            let to = match how(c.item) {
                How::Throw => Vec3::new(0.0, 1.6, 9.0),
                How::Drop => Vec3::new(0.0, -1.6, -2.4),
                How::Eat => Vec3::new(0.0, 0.9, 3.9),
            };
            let up = match how(c.item) {
                How::Throw => 2.6,
                How::Drop => 0.5,
                How::Eat => 2.4,
            };
            let e2 = if how(c.item) == How::Drop { k } else { k * k * (3.0 - 2.0 * k) };
            at = c.off.lerp(to, e2) + Vec3::Y * up * (PI * k).sin();
            spin = Quat::from_rotation_x(k * TAU * 1.5) * spin;
            // swells as it leaves your hand, gone by the time it lands
            size = (1.0 + 0.5 * (PI * k).sin()) * (1.0 - k.powi(4));
            rope = false;
            // the rider's arm goes with it
            a.shoot = a.shoot.max(1.0 - k);
            if k >= 1.0 {
                commands.entity(e).despawn();
                continue;
            }
        }
        let hidden = h.eliminated.is_some() || h.fall_t > 0.0 || c.age <= 0.0;
        *vis = if hidden { Visibility::Hidden } else { Visibility::Inherited };
        for k in kids.iter() {
            let Ok((mut pt, item)) = parts.get_mut(k) else { continue };
            if item {
                pt.translation = at;
                pt.rotation = spin;
                pt.scale = Vec3::splat(size.max(0.001));
            } else {
                let end = at + Vec3::Y * 0.4;
                let l = end.length().max(0.05);
                pt.translation = end * 0.5;
                pt.rotation = Quat::from_rotation_arc(Vec3::Y, end / l);
                pt.scale = if rope { Vec3::new(0.05, l, 0.05) } else { Vec3::splat(0.0001) };
            }
        }
    }
}

// ============================================================ the items themselves

fn tie_on(commands: &mut Commands, kit: &Kit, ma: &ModelAssets, horse: Entity, item: Item, heading: f32, skip: f32) -> Entity {
    commands
        .spawn((
            Transform::default(),
            Visibility::Hidden,
            Carried { horse, item, age: skip - ROULETTE, used: None, off: HANG, vel: Vec3::ZERO, heading },
            DespawnOnExit(GameState::Race),
        ))
        .with_children(|c| {
            c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(kit.mats[C::Rope as usize].clone()), Transform::default(), Tether));
            c.spawn((Transform::default(), Visibility::default(), Dangler)).with_children(|c| model(c, kit, ma, item));
        })
        .id()
}

/// About a metre across, made to read from a chase camera: chunky shapes, strong colours.
pub(crate) fn model(c: &mut ChildSpawnerCommands, kit: &Kit, ma: &ModelAssets, item: Item) {
    let mut p = |mesh: &Handle<Mesh>, m: C, at: [f32; 3], rot: [f32; 3], s: [f32; 3]| {
        c.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(kit.mats[m as usize].clone()),
            Transform { translation: Vec3::from(at), rotation: Quat::from_euler(EulerRot::YXZ, rot[1], rot[0], rot[2]), scale: Vec3::from(s) },
        ));
    };
    const O: [f32; 3] = [0.0; 3];
    let (cube, ball, cone, cyl, cap) = (&ma.cube, &ma.sphere, &ma.cone, &ma.cyl, &ma.capsule);
    match item {
        Item::BearTrap => {
            p(cyl, C::Steel, O, O, [0.6, 0.06, 0.6]);
            p(&kit.torus, C::Dark, [0.0, 0.05, 0.0], O, [1.1, 1.0, 1.1]);
            for k in 0..10 {
                let a = k as f32 / 10.0 * TAU;
                p(cone, C::Steel, [a.cos() * 0.44, 0.25, a.sin() * 0.44], O, [0.13, 0.36, 0.13]);
            }
        }
        Item::BeanCan => {
            p(cyl, C::Steel, O, O, [0.6, 0.8, 0.6]);
            p(cyl, C::Red, O, O, [0.63, 0.5, 0.63]);
            p(cyl, C::Gold, O, O, [0.64, 0.12, 0.64]);
            for k in 0..4 {
                let a = k as f32 * 1.6;
                p(ball, C::Brown, [a.cos() * 0.13, 0.42, a.sin() * 0.13], O, [0.22, 0.14, 0.16]);
            }
        }
        Item::GoldenCarrot => {
            p(cone, C::Gold, [0.0, -0.05, 0.0], [PI, 0.0, 0.0], [0.5, 1.2, 0.5]);
            for k in 0..4 {
                let a = k as f32 * PI / 2.0;
                p(cap, C::Leaf, [a.cos() * 0.1, 0.72, a.sin() * 0.1], [a.sin() * 0.4, 0.0, -a.cos() * 0.4], [0.1, 0.24, 0.1]);
            }
        }
        Item::FlySwarm | Item::Tornado => {
            p(cyl, C::Glass, O, O, [0.7, 0.85, 0.7]);
            p(cyl, C::Gold, [0.0, 0.48, 0.0], O, [0.6, 0.14, 0.6]);
            if item == Item::Tornado {
                for k in 0..5 {
                    let r = 0.12 + 0.1 * k as f32;
                    p(ball, C::Grey, [0.05 * (k as f32 * 2.0).sin(), -0.34 + 0.16 * k as f32, 0.0], O, [r, 0.13, r]);
                }
            } else {
                for k in 0..9 {
                    let a = k as f32 * 2.4;
                    p(ball, C::Dark, [a.cos() * 0.22, -0.3 + 0.07 * k as f32, a.sin() * 0.22], O, [0.09; 3]);
                }
            }
        }
        Item::PoopBomb => {
            for (y, s) in [(-0.25, 0.85), (0.02, 0.62), (0.25, 0.38)] {
                p(ball, C::Brown, [0.0, y, 0.0], O, [s, 0.42, s]);
            }
            p(cyl, C::Rope, [0.05, 0.5, 0.0], [0.0, 0.0, -0.3], [0.05, 0.28, 0.05]);
            p(ball, C::Flame, [0.1, 0.66, 0.0], O, [0.16; 3]);
        }
        Item::Leprechaun => {
            p(cyl, C::Leaf, [0.0, -0.3, 0.0], O, [1.05, 0.07, 1.05]);
            p(cyl, C::Leaf, [0.0, 0.05, 0.0], O, [0.66, 0.7, 0.66]);
            p(cyl, C::Dark, [0.0, -0.18, 0.0], O, [0.69, 0.16, 0.69]);
            p(cube, C::Gold, [0.0, -0.18, -0.34], O, [0.24, 0.22, 0.06]);
        }
        Item::Lasso => {
            for k in 0..4 {
                p(&kit.torus, C::Rope, [0.0, -0.12 + 0.09 * k as f32, 0.0], [0.08 * k as f32, 0.0, 0.06], [1.05, 0.5, 1.05]);
            }
        }
        Item::Stampede => {
            p(ball, C::Brown, O, O, [0.55, 0.62, 0.6]);
            p(ball, C::Pink, [0.0, -0.16, -0.28], O, [0.36, 0.28, 0.26]);
            for s in [-1.0f32, 1.0] {
                p(cone, C::White, [s * 0.42, 0.28, 0.0], [0.0, 0.0, -s * 0.9], [0.17, 0.6, 0.17]);
                p(ball, C::Dark, [s * 0.14, 0.08, -0.28], O, [0.09; 3]);
            }
        }
        Item::GhostPepper(n) => {
            for k in 0..n {
                let x = (k as f32 - (n as f32 - 1.0) * 0.5) * 0.36;
                p(cone, C::Red, [x, -0.1, 0.0], [PI, 0.0, x * 0.6], [0.32, 0.8, 0.32]);
                p(cap, C::Leaf, [x * 0.8, 0.36, 0.0], O, [0.1, 0.12, 0.1]);
            }
        }
        Item::Haybale => {
            p(cube, C::Straw, O, O, [1.1, 0.68, 0.66]);
            for x in [-0.28, 0.28] {
                p(cube, C::Brown, [x, 0.0, 0.0], O, [0.05, 0.71, 0.69]);
            }
        }
        Item::Pigeon => {
            p(ball, C::Grey, O, O, [0.5, 0.46, 0.75]);
            p(ball, C::Dark, [0.0, 0.28, 0.32], O, [0.32; 3]);
            p(cone, C::Gold, [0.0, 0.26, 0.52], [PI / 2.0, 0.0, 0.0], [0.1, 0.2, 0.1]);
            for s in [-1.0f32, 1.0] {
                p(ball, C::Dark, [s * 0.3, 0.06, -0.06], [0.0, 0.0, s * 0.3], [0.14, 0.36, 0.6]);
                p(cyl, C::Red, [s * 0.1, -0.34, 0.0], [PI / 2.0, 0.0, 0.0], [0.17, 0.56, 0.17]);
            }
        }
        Item::Moonshine => {
            p(ball, C::Brown, [0.0, -0.12, 0.0], O, [0.8, 0.85, 0.8]);
            p(cyl, C::Brown, [0.0, 0.36, 0.0], O, [0.26, 0.3, 0.26]);
            p(cyl, C::Straw, [0.0, 0.55, 0.0], O, [0.2, 0.16, 0.2]);
            p(cube, C::White, [0.0, -0.12, -0.37], O, [0.44, 0.26, 0.08]);
        }
        Item::MuleCurse => {
            // a mule's head with the wrong sort of eyes, in a purple halo
            p(ball, C::Grey, [0.0, 0.05, 0.0], O, [0.5, 0.58, 0.55]);
            p(ball, C::White, [0.0, -0.17, -0.27], O, [0.4, 0.36, 0.42]);
            for s in [-1.0f32, 1.0] {
                p(cap, C::Grey, [s * 0.2, 0.52, 0.0], [0.0, 0.0, -s * 0.3], [0.16, 0.36, 0.1]);
                p(ball, C::Purple, [s * 0.15, 0.12, -0.23], O, [0.14; 3]);
                p(ball, C::Dark, [s * 0.08, -0.14, -0.46], O, [0.07; 3]);
            }
            p(&kit.torus, C::Purple, [0.0, -0.42, 0.0], O, [0.95, 0.4, 0.95]);
        }
        Item::Ram => {
            p(ball, C::White, O, O, [0.6, 0.62, 0.72]);
            for s in [-1.0f32, 1.0] {
                p(&kit.torus, C::Straw, [s * 0.36, 0.08, 0.0], [0.0, 0.0, PI / 2.0], [0.68, 1.1, 0.68]);
                p(ball, C::Dark, [s * 0.14, 0.1, -0.34], O, [0.09; 3]);
            }
        }
        Item::Pegasus => {
            for s in [-1.0f32, 1.0] {
                for k in 0..4 {
                    let f = k as f32;
                    p(cap, C::White, [s * (0.22 + 0.15 * f), 0.2 - 0.06 * f, 0.0], [0.0, 0.0, -s * (0.25 + 0.28 * f)], [0.17, 0.42 - 0.05 * f, 0.09]);
                }
            }
            p(ball, C::Gold, [0.0, -0.1, 0.0], O, [0.24; 3]);
        }
        Item::Firecracker => {
            p(cyl, C::Red, O, O, [0.42, 0.85, 0.42]);
            p(cyl, C::White, O, O, [0.44, 0.2, 0.44]);
            p(cyl, C::Rope, [0.0, 0.54, 0.0], O, [0.05, 0.26, 0.05]);
            p(ball, C::Flame, [0.0, 0.7, 0.0], O, [0.17; 3]);
        }
        Item::Ufo => {
            p(ball, C::Steel, O, O, [1.2, 0.3, 1.2]);
            p(ball, C::Glass, [0.0, 0.14, 0.0], O, [0.56, 0.5, 0.56]);
            p(ball, C::Leaf, [0.0, 0.16, 0.0], O, [0.24, 0.3, 0.24]);
            for k in 0..6 {
                let a = k as f32 / 6.0 * TAU;
                p(ball, C::Alien, [a.cos() * 0.52, -0.03, a.sin() * 0.52], O, [0.11; 3]);
            }
        }
        Item::WhoopieCushion => {
            p(ball, C::Pink, O, O, [0.95, 0.4, 0.95]);
            p(cyl, C::Pink, [0.0, 0.0, -0.52], [PI / 2.0, 0.0, 0.0], [0.22, 0.34, 0.22]);
        }
    }
}

// ============================================================ sounds

fn whoosh() -> Vec<f32> {
    let mut s = buf(0.38);
    let mut n = Noise(9001);
    let (mut y, mut z) = (0.0f32, 0.0f32);
    for (i, x) in s.iter_mut().enumerate() {
        let k = t_of(i) / 0.38;
        // the air brightens as it goes by
        let f = 0.06 + 0.34 * (PI * k).sin().powi(2);
        y += f * (n.next() - y);
        z += 0.03 * (y - z);
        *x = (y - z) * (PI * k.powf(0.6)).sin().max(0.0).powf(1.5);
    }
    normalize(&mut s, 0.85);
    s
}

fn clunk() -> Vec<f32> {
    let mut s = buf(0.3);
    let mut n = Noise(77);
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        *x = (TAU * 190.0 * t).sin() * (-t * 26.0).exp() + 0.5 * (TAU * 431.0 * t).sin() * (-t * 42.0).exp() + n.next() * 0.35 * (-t * 70.0).exp();
    }
    lowpass(&mut s, 0.6);
    normalize(&mut s, 0.8);
    s
}

/// Crunch, then down the hatch.
fn gulp() -> Vec<f32> {
    let mut s = buf(0.42);
    let mut n = Noise(1312);
    let mut ph = 0.0f32;
    for (i, x) in s.iter_mut().enumerate() {
        let t = t_of(i);
        let bite = n.next() * 0.5 * ((-t * 55.0).exp() + if t > 0.09 { (-(t - 0.09) * 60.0).exp() } else { 0.0 });
        let g = (t - 0.2).max(0.0);
        ph += TAU * (150.0 + 900.0 * g) / 22050.0;
        *x = bite + if g > 0.0 { ph.sin() * (-g * 18.0).exp() * (g * 90.0).min(1.0) } else { 0.0 };
    }
    lowpass(&mut s, 0.55);
    normalize(&mut s, 0.8);
    s
}

/// Two plucked banjo notes.
fn got() -> Vec<f32> {
    let mut s = buf(0.6);
    for (f, at) in [(587.3f32, 0.0f32), (880.0, 0.09)] {
        let period = (22050.0 / f) as usize;
        let mut n = Noise(f as u32);
        let mut line: Vec<f32> = (0..period).map(|_| n.next()).collect();
        let start = (at * 22050.0) as usize;
        for i in start..s.len() {
            let k = (i - start) % period;
            let next = line[(k + 1) % period];
            line[k] = 0.494 * (line[k] + next);
            s[i] += line[k];
        }
    }
    normalize(&mut s, 0.7);
    s
}
