//! Low-poly horse (+ chunky rider, + Cape Buffalo form) built from scaled unit shapes,
//! and the procedural animation that makes it gallop, fold its legs, fall over, etc.

use std::f32::consts::PI;

use bevy::prelude::*;

use crate::data::{Breed, RiderLook, RIG, RIG_CATCHER, RIG_PIPES, RIG_SPOILER, RIG_WHEELS};

#[derive(Resource)]
pub struct ModelAssets {
    pub cube: Handle<Mesh>,
    pub sphere: Handle<Mesh>,
    pub cone: Handle<Mesh>,
    pub cyl: Handle<Mesh>,
    /// Unit capsule: radius 0.5, total height 2 (scale y by height/2).
    pub capsule: Handle<Mesh>,
    pub rock: Handle<Mesh>,
    /// Draped over a horse's back (a saddle blanket), and a plain strap the same shape.
    pub blanket: Handle<Mesh>,
    pub strap: Handle<Mesh>,
    /// A metre of carrot, hanging point down.
    pub carrot: Handle<Mesh>,
    /// Red blanket, hanging in folds.
    pub cape: Handle<Mesh>,
}

impl FromWorld for ModelAssets {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        ModelAssets {
            cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
            sphere: meshes.add(Sphere::new(0.5).mesh().uv(32, 18)),
            cone: meshes.add(Cone { radius: 0.5, height: 1.0 }),
            cyl: meshes.add(Cylinder::new(0.5, 1.0)),
            capsule: meshes.add(Capsule3d::new(0.5, 1.0).mesh().rings(4).latitudes(16).longitudes(24)),
            rock: meshes.add(Sphere::new(0.5).mesh().ico(1).unwrap()),
            blanket: meshes.add(drape(1.25, true)),
            strap: meshes.add(drape(0.16, false)),
            carrot: meshes.add(sheet(40, 48, |u, v| {
                // broad shoulders, a long taper, and creases all the way down
                let r = 0.5 * (1.0 - (1.0 - (v / 0.09).min(1.0)).powi(2)).sqrt() * (1.0 - v.powf(1.7)).powf(0.8);
                let crease = 1.0 - 0.07 * (0.5 + 0.5 * (v * 52.0 + 2.0 * (u * 6.28).sin()).sin()).powi(6);
                let (s, c) = (u * std::f32::consts::TAU).sin_cos();
                Vec3::new(c * r * crease, 0.02 - v, s * r * crease)
            })),
            cape: meshes.add(sheet(60, 16, |u, v| {
                let x = u * 2.0 - 1.0;
                let fold = (u * 34.0 + 1.5 * v).sin() * (0.025 + 0.085 * v) + 0.05 * (u * 11.0).sin() * v;
                Vec3::new(x * (1.0 - 0.05 * v) + 0.03 * v * (u * 34.0).cos(), -v * (1.35 + 0.06 * (u * 17.0).sin()), fold)
            })),
        }
    }
}

/// A surface, from a function of two 0..1 coordinates.
fn sheet(nu: usize, nv: usize, f: impl Fn(f32, f32) -> Vec3) -> Mesh {
    let (mut pos, mut nor, mut idx) = (vec![], vec![], vec![]);
    for j in 0..=nv {
        for i in 0..=nu {
            let (u, v) = (i as f32 / nu as f32, j as f32 / nv as f32);
            let e = 0.004;
            let n = (f(u + e, v) - f(u - e, v)).cross(f(u, (v + e).min(1.0)) - f(u, (v - e).max(0.0)));
            pos.push(f(u, v).to_array());
            nor.push(n.normalize_or(Vec3::Y).to_array());
            if i < nu && j < nv {
                let a = (j * (nu + 1) + i) as u32;
                let b = a + nu as u32 + 1;
                idx.extend([a, a + 1, b, b, a + 1, b + 1]);
            }
        }
    }
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_indices(bevy::mesh::Indices::U32(idx))
}

/// A strip of cloth hung over a horse: the middle of its back is the origin, `len` along the spine.
fn drape(len: f32, stripes: bool) -> Mesh {
    const ACROSS: usize = 24;
    let along = if stripes { 40 } else { 1 };
    let (mut pos, mut nor, mut col, mut idx) = (vec![], vec![], vec![], vec![]);
    for k in 0..=along {
        let u = k as f32 / along as f32;
        // navajo-ish bands, mirrored front to back
        let band = ((u - 0.5).abs() * 18.0) as usize;
        let c = match band {
            _ if !stripes => [1.0, 1.0, 1.0, 1.0],
            0 | 4 => [0.5, 0.03, 0.03, 1.0],
            1 | 8 => [0.02, 0.02, 0.03, 1.0],
            2 | 6 => [0.8, 0.7, 0.5, 1.0],
            3 | 7 => [0.03, 0.22, 0.28, 1.0],
            _ => [0.75, 0.3, 0.04, 1.0],
        };
        for j in 0..=ACROSS {
            let a = (j as f32 / ACROSS as f32 * 2.0 - 1.0) * 1.75;
            let (s, co) = a.sin_cos();
            pos.push([s * 0.54, (co - 1.0) * 0.56, (u - 0.5) * len]);
            nor.push(Vec3::new(s, co, 0.0).normalize().to_array());
            col.push(c);
        }
        if k < along {
            for j in 0..ACROSS as u32 {
                let i = (k * (ACROSS + 1)) as u32 + j;
                let n = i + ACROSS as u32 + 1;
                idx.extend([i, n, i + 1, i + 1, n, n + 1]);
            }
        }
    }
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(bevy::mesh::Indices::U32(idx))
}

/// How high the middle of each breed's back is.
fn back_height(b: Breed) -> f32 {
    match b {
        Breed::Donkey | Breed::Alpaca | Breed::Shiba | Breed::Raptor | Breed::Triceratops | Breed::Seahorse => 2.2,
        Breed::Deer => 2.38,
        Breed::MiniHorse => 1.67,
        Breed::Bull | Breed::Costume => 2.15,
        _ => 2.62,
    }
}

/// The skateboard horse: how much lower it sits than a horse with legs.
pub const SKATER_DROP: f32 = 1.35;

/// How much lower than usual the rider sits.
fn sunk(b: Breed) -> f32 {
    match b {
        Breed::Bull => 0.45,
        Breed::Costume => 0.5,
        Breed::Triceratops => 0.5,
        Breed::Raptor => 0.55,
        Breed::Shiba => 0.35,
        Breed::MiniHorse => 0.95,
        Breed::Skater => SKATER_DROP,
        _ => 0.0,
    }
}

/// Animation inputs, written by the race sim (or the showroom) on the root entity.
#[derive(Component, Default, Clone)]
pub struct HorseAnim {
    pub phase: f32,
    pub speed: f32,
    pub fold: f32,
    pub fall: f32,
    /// 0..1 while the rider is airborne after a fall, negative otherwise.
    pub pop: f32,
    pub lean: f32,
    pub nitro: bool,
    pub buffalo: f32,
    pub kick: f32,
    /// 1 right after firing the pistol, decays to 0 (recoil).
    pub shoot: f32,
    /// Height mid hurdle-jump.
    pub air: f32,
    /// Wearing the Sneakers upgrade.
    pub sneakers: bool,
    /// How much of that height is a deck under the hooves (sky road, ramp): galloping, not jumping.
    pub deck: f32,
    /// Road cows: grazing / knocked over.
    pub graze: bool,
    pub dead: bool,
    /// 1 while a dancing leprechaun is aboard.
    pub lep: f32,
    /// Golden Carrot: horse and rider are solid gold.
    pub gold: bool,
    /// Spur kick: 1 at the jab, decays to 0.
    pub spur: f32,
    /// 0..1: carrot-on-a-stick held out (Shift boost).
    pub carrot: f32,
    /// 0..1: Mule Curse (swaps the body for a donkey).
    pub mule: f32,
    /// Levels of the parts bolted on (RIG_*, 0 = not fitted).
    pub rig: [u8; RIG],
    /// What else it's wearing.
    pub saddle: bool,
    pub blinders: bool,
    /// Saddle bags: 0 = none, 1 = empty, 2 = something stashed.
    pub bags: u8,
    /// How much carrot is left (energy fraction): the carrot on the pole shrinks as you boost.
    pub carrot_len: f32,
    /// 0..1: rearing up on the hind legs (start-line trick).
    pub rear: f32,
    /// 0..1: Pegasus wings out.
    pub wings: f32,
    /// Which creature [Q] turns this horse into (FORM_*): buffalo, rhino, T-rex, moose.
    pub form: u8,
    /// Jousting Pole level (0 = none): the lance gets longer each level.
    pub lance: u8,
    /// Where the horse's head is turned (radians, + = its left) and how far it's nodding down.
    pub look: f32,
    pub nod: f32,
    /// Little hop going into a drift.
    pub hop: f32,
    /// Nose up under power, down on the brakes.
    pub surge: f32,
    /// Squash and stretch: + = squashed. A spring, kicked by landings, boosts and bumps.
    pub squash: f32,
    pub squash_v: f32,
    pub speed_avg: f32,
    /// Extra horse behind the saddle (the Long Horse).
    pub long: f32,
    /// Nothing much between the rider's knees.
    pub thin: bool,
    pub boosting: bool,
    pub bumped: bool,
    /// What the rider's holding (Horse.stats.weapon), where it's pointed (radians, + = left of the horse),
    /// how far it's raised (0..1), and 0..1 for: reloading, can't see, just been hit, won something.
    pub weapon: u8,
    pub aim: f32,
    pub aiming: f32,
    pub reload: f32,
    pub blind: f32,
    pub hurt: f32,
    pub cheer: f32,
    /// Stood up on the saddle, side on, hands on head, hips going round.
    pub dance: f32,
    /// Or an air trick instead (Horse.trick).
    pub trick: u8,
    /// Pulling a chariot: which way that points (world), and how far off the horse's line it has swung.
    pub chariot: bool,
    pub tow_h: f32,
    pub tow: f32,
}

#[derive(Clone, Copy)]
pub enum PartKind {
    Model,
    HorseGroup,
    BuffaloGroup,
    /// Other [Q] transformations (same as the buffalo, different look): rhino, T-rex, moose.
    FormGroup(u8),
    /// Mule Curse body (hidden unless cursed).
    MuleGroup,
    /// A part bolted on (RIG_*), shown from this level up.
    Rig(usize, u8),
    Saddle,
    Bags,
    /// Fire out of an exhaust pipe while boosting.
    PipeFire,
    Leg { off: f32, front: bool },
    Tail,
    Rider,
    /// The second rider, on a horse with room for one.
    Passenger,
    Flame,
    Nitro,
    /// Fishing pole with a carrot (Shift boost), from the rider's left hand.
    Carrot,
    /// The same, long enough to reach from the chariot.
    ChariotCarrot,
    /// The line + carrot at the pole tip, swinging.
    CarrotSwing,
    /// The carrot itself, hanging from its leafy top; its length is the boost left.
    CarrotBody,
    /// The dancing leprechaun (hidden unless summoned).
    Leprechaun,
    Pupil(f32),
    /// Pegasus wing on this side (+1 left, -1 right): grows out and flaps while flying.
    Wing(f32),
    /// Steam train: a driving wheel, and the rod cranking round between them.
    TrainWheel,
    TrainRod,
    /// Everything on wheels behind the horse (chariot races), hitched at the rump.
    Chariot,
    ChariotWheel,
    /// Fire out of the chariot's rockets while boosting.
    RocketFire,
    /// The driver's whip: only out while it's cracking.
    Whip,
    /// One length of the whip, and how far along it is.
    WhipLash(f32),
    /// The jousting lance, couched under the rider's right arm.
    Lance,
}

#[derive(Component)]
pub struct Part {
    pub root: Entity,
    pub kind: PartKind,
}

#[derive(Component)]
pub struct PartBase(pub Transform);

fn mat(mats: &mut Assets<StandardMaterial>, c: Color) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial { base_color: c, perceptual_roughness: 0.6, reflectance: 0.35, ..default() })
}

fn glow(mats: &mut Assets<StandardMaterial>, c: Color, e: LinearRgba) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial { base_color: c, emissive: e, unlit: true, ..default() })
}

fn tf(x: f32, y: f32, z: f32, sx: f32, sy: f32, sz: f32) -> Transform {
    Transform::from_xyz(x, y, z).with_scale(Vec3::new(sx, sy, sz))
}

struct Builder<'a> {
    a: &'a ModelAssets,
    root: Entity,
}

impl Builder<'_> {
    fn shape(&self, c: &mut ChildSpawnerCommands, mesh: &Handle<Mesh>, m: &Handle<StandardMaterial>, t: Transform) -> Entity {
        c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(m.clone()), t)).id()
    }
    fn cube(&self, c: &mut ChildSpawnerCommands, m: &Handle<StandardMaterial>, t: Transform) -> Entity {
        self.shape(c, &self.a.cube, m, t)
    }
    fn ball(&self, c: &mut ChildSpawnerCommands, m: &Handle<StandardMaterial>, t: Transform) -> Entity {
        self.shape(c, &self.a.sphere, m, t)
    }
    /// Capsule of total length `len` along local Y.
    #[allow(clippy::too_many_arguments)]
    fn cap<'c>(&self, c: &'c mut ChildSpawnerCommands, m: &Handle<StandardMaterial>, x: f32, y: f32, z: f32, r: f32, len: f32) -> EntityCommands<'c> {
        let t = Transform::from_xyz(x, y, z).with_scale(Vec3::new(r * 2.0, len / 2.0, r * 2.0));
        c.spawn((Mesh3d(self.a.capsule.clone()), MeshMaterial3d(m.clone()), t))
    }
    fn pivot<'c>(&self, c: &'c mut ChildSpawnerCommands, kind: PartKind, t: Transform) -> EntityCommands<'c> {
        c.spawn((t, Visibility::default(), Part { root: self.root, kind }, PartBase(t)))
    }
}

/// A per-horse coat: the breed's colour, nudged in hue, saturation and brightness. Plain horse breeds
/// sometimes get a different natural coat entirely (bay, chestnut, black, grey, palomino, dun, cream).
pub fn vary_coat(breed: Breed, coat: Color, mane: Color, pick: u8) -> (Color, Color) {
    use rand::{Rng, SeedableRng};
    let mut rng = rand::rngs::StdRng::seed_from_u64(pick as u64 * 977 + breed as u64);
    let plain = matches!(breed, Breed::Thoroughbred | Breed::Mustang | Breed::Clydesdale | Breed::Long);
    if matches!(breed, Breed::MiniHorse | Breed::Greaser | Breed::Costume | Breed::Bull) {
        return (coat, mane);
    }
    if plain && rng.gen_bool(0.45) {
        let coats = [
            (Color::srgb(0.42, 0.24, 0.12), Color::srgb(0.08, 0.06, 0.05)), // bay
            (Color::srgb(0.6, 0.3, 0.13), Color::srgb(0.5, 0.25, 0.1)),    // chestnut
            (Color::srgb(0.1, 0.09, 0.08), Color::srgb(0.05, 0.05, 0.05)), // black
            (Color::srgb(0.62, 0.62, 0.6), Color::srgb(0.85, 0.85, 0.83)), // grey
            (Color::srgb(0.85, 0.68, 0.38), Color::srgb(0.96, 0.92, 0.8)), // palomino
            (Color::srgb(0.66, 0.54, 0.36), Color::srgb(0.15, 0.12, 0.09)), // dun
            (Color::srgb(0.92, 0.88, 0.78), Color::srgb(0.95, 0.93, 0.88)), // cream
        ];
        return coats[rng.gen_range(0..coats.len())];
    }
    if breed == Breed::Giraffe {
        return (coat.mix(&Color::BLACK, rng.gen_range(0.0..0.35)), mane);
    }
    let h = Hsla::from(coat);
    let jitter = |c: Hsla, rng: &mut rand::rngs::StdRng| Hsla::new((c.hue + rng.gen_range(-14.0..14.0)).rem_euclid(360.0), (c.saturation * rng.gen_range(0.75..1.25)).clamp(0.0, 1.0), (c.lightness * rng.gen_range(0.72..1.28)).clamp(0.03, 0.95), 1.0);
    let mh = Hsla::from(mane);
    (Color::from(jitter(h, &mut rng)), Color::from(jitter(mh, &mut rng)))
}

/// Spawns the model as children of `root`.
pub fn spawn_horse_model(
    commands: &mut Commands,
    root: Entity,
    a: &ModelAssets,
    mats: &mut Assets<StandardMaterial>,
    breed: Breed,
    look: &RiderLook,
    spur_size: f32,
) {
    let info = breed.info();
    // every horse its own shade (and some plain horses a different coat altogether)
    let (coat_c, mut mane_c) = vary_coat(breed, info.coat, info.mane, look.coat);
    if breed == Breed::MiniHorse && (look.shirt + look.hat) % 2 == 1 {
        // half of them are white and green (the same ones on everybody's screen)
        mane_c = Color::srgb(0.2, 0.85, 0.45);
    }
    let coat = mat(mats, coat_c);
    let mane = mat(mats, mane_c);
    let dark = mat(mats, Color::srgb(0.08, 0.06, 0.05));
    let white = mat(mats, Color::srgb(1.0, 1.0, 1.0));
    let cs = coat_c.to_srgba();
    let muzzle = mat(mats, Color::srgb(cs.red * 0.72, cs.green * 0.72, cs.blue * 0.72));
    let shirt_m = mat(mats, look.shirt_c());
    let skin = mat(mats, look.skin_c());
    let jeans = mat(mats, look.pants_c());
    let hat = mat(mats, look.hat_c());
    let buff = mat(mats, Color::srgb(0.13, 0.11, 0.1));
    let horn = mat(mats, Color::srgb(0.55, 0.52, 0.45));
    let red_eye = glow(mats, Color::srgb(1.0, 0.1, 0.0), LinearRgba::rgb(8.0, 0.3, 0.0));
    let flame = glow(mats, Color::srgb(1.0, 0.55, 0.1), LinearRgba::rgb(12.0, 4.0, 0.5));
    let nitro = glow(mats, Color::srgb(0.5, 1.0, 0.2), LinearRgba::rgb(2.0, 8.0, 0.5));
    let long = if breed == Breed::Long { crate::hair::LONG } else { 0.0 };
    let b = Builder { a, root };

    commands.entity(root).with_children(|c| {
        b.pivot(c, PartKind::Model, Transform::IDENTITY).with_children(|m| {
            // ---------------- horse body
            b.pivot(m, PartKind::HorseGroup, Transform::IDENTITY)
                .insert_if(crate::real::WantsReal { breed, coat: coat_c, mane: mane_c, species: None }, || breed != Breed::Costume)
                .insert_if(crate::real::WantsRider { look: crate::real::costume_look(look), spur: 1.0, passenger: false, costume: Some((coat_c, mane_c)) }, || breed == Breed::Costume)
                .with_children(|h| {
                b.ball(h, &coat, tf(0.0, 1.65, 0.0, 1.12, 1.09, 2.5));
                b.ball(h, &coat, tf(0.0, 1.35, 0.0, 1.0, 0.66, 1.9));
                b.cap(h, &coat, 0.0, 2.35, 1.05, 0.26, 1.4).insert(Transform::from_xyz(0.0, 2.35, 1.05).with_rotation(Quat::from_rotation_x(0.55)).with_scale(Vec3::new(0.52, 0.7, 0.6)));
                b.ball(h, &coat, tf(0.0, 2.97, 1.55, 0.58, 0.6, 1.15).with_rotation(Quat::from_rotation_x(0.3)));
                b.ball(h, &muzzle, tf(0.0, 2.74, 2.0, 0.56, 0.48, 0.5));
                for s in [-1.0f32, 1.0] {
                    b.ball(h, &dark, tf(0.12 * s, 2.8, 2.24, 0.1, 0.12, 0.06)); // nostrils
                }
                b.cube(h, &dark, tf(0.0, 2.6, 2.2, 0.3, 0.05, 0.05)); // grin
                b.cube(h, &mane, tf(0.0, 2.6, 0.85, 0.15, 1.25, 0.3).with_rotation(Quat::from_rotation_x(0.55)));
                for s in [-1.0f32, 1.0] {
                    if info.big_ears {
                        b.ball(h, &coat, tf(0.24 * s, 3.55, 1.2, 0.2, 0.85, 0.26).with_rotation(Quat::from_rotation_z(-0.35 * s)));
                    } else {
                        b.shape(h, &a.cone, &coat, tf(0.16 * s, 3.36, 1.3, 0.18, 0.4, 0.14));
                    }
                    // googly eyes
                    b.shape(h, &a.sphere, &white, tf(0.27 * s, 3.08, 1.6, 0.3, 0.3, 0.3));
                    b.pivot(h, PartKind::Pupil(s * 3.0), tf(0.39 * s, 3.08, 1.66, 0.15, 0.15, 0.15))
                        .with_children(|p| {
                            p.spawn((Mesh3d(a.sphere.clone()), MeshMaterial3d(dark.clone()), Transform::IDENTITY));
                        });
                    if info.antlers {
                        b.cube(h, &horn, tf(0.25 * s, 3.7, 1.2, 0.1, 0.9, 0.1).with_rotation(Quat::from_rotation_z(-0.4 * s)));
                        b.cube(h, &horn, tf(0.5 * s, 4.05, 1.25, 0.08, 0.5, 0.08).with_rotation(Quat::from_rotation_z(-1.0 * s)));
                        b.cube(h, &horn, tf(0.42 * s, 4.15, 1.1, 0.08, 0.5, 0.08).with_rotation(Quat::from_rotation_x(-0.6)));
                    }
                }
                if info.stripes {
                    for k in 0..6 {
                        let z = -0.95 + k as f32 * 0.38;
                        b.cube(h, &dark, tf(0.0, 1.7, z, 1.04, 0.99, 0.12));
                    }
                    for k in 0..3 {
                        let y = 2.1 + k as f32 * 0.35;
                        b.cube(h, &dark, tf(0.0, y, 0.8 + k as f32 * 0.22, 0.49, 0.1, 0.6).with_rotation(Quat::from_rotation_x(0.55)));
                    }
                }
                for (x, z, off, front) in [
                    (-0.33, 0.85, 0.0, true),
                    (0.33, 0.85, 0.6, true),
                    (-0.33, -0.85, PI, false),
                    (0.33, -0.85, PI + 0.6, false),
                ] {
                    b.pivot(h, PartKind::Leg { off, front }, Transform::from_xyz(x, 1.25, z)).with_children(|l| {
                        b.cap(l, &coat, 0.0, -0.55, 0.0, 0.14, 1.2);
                        b.shape(l, &a.cyl, &dark, tf(0.0, -1.14, 0.02, 0.32, 0.2, 0.34));
                    });
                }
                b.pivot(h, PartKind::Tail, Transform::from_xyz(0.0, 1.95, -1.15)).with_children(|t| {
                    b.cap(t, &mane, 0.0, -0.5, 0.0, 0.14, 1.1);
                    b.ball(t, &mane, tf(0.0, -1.05, 0.0, 0.34, 0.5, 0.34));
                });
            });

            // ---------------- Cape Buffalo form (hidden until summoned)
            b.pivot(m, PartKind::BuffaloGroup, Transform::IDENTITY)
                .insert((Visibility::Hidden, crate::real::WantsReal { breed, coat: info.coat, mane: info.mane, species: Some(crate::real::Species::Bull) }))
                .with_children(|h| {
                b.ball(h, &buff, tf(0.0, 1.95, 0.0, 2.2, 2.0, 3.4));
                b.ball(h, &buff, tf(0.0, 2.8, 0.6, 1.8, 1.1, 1.6));
                b.ball(h, &buff, tf(0.0, 1.8, 1.95, 1.3, 1.2, 1.3));
                b.cube(h, &horn, tf(0.0, 2.45, 1.9, 1.5, 0.35, 0.7));
                for s in [-1.0f32, 1.0] {
                    b.cube(h, &horn, tf(1.05 * s, 2.25, 1.9, 1.0, 0.28, 0.32).with_rotation(Quat::from_rotation_z(0.45 * s)));
                    b.cube(h, &horn, tf(1.5 * s, 2.7, 1.95, 0.25, 0.8, 0.25).with_rotation(Quat::from_rotation_z(-0.3 * s)));
                    b.shape(h, &a.sphere, &red_eye, tf(0.5 * s, 2.0, 2.5, 0.22, 0.22, 0.22));
                }
                for (x, z, off, front) in [
                    (-0.6, 1.0, 0.0, true),
                    (0.6, 1.0, 0.6, true),
                    (-0.6, -1.0, PI, false),
                    (0.6, -1.0, PI + 0.6, false),
                ] {
                    b.pivot(h, PartKind::Leg { off, front }, Transform::from_xyz(x, 1.2, z)).with_children(|l| {
                        b.cap(l, &buff, 0.0, -0.55, 0.0, 0.28, 1.25);
                    });
                }
            });

            // ---------------- Rhino form
            {
                let hide = mat(mats, Color::srgb(0.5, 0.5, 0.52));
                let horn_m = mat(mats, Color::srgb(0.85, 0.8, 0.7));
                b.pivot(m, PartKind::FormGroup(2), Transform::IDENTITY).insert((Visibility::Hidden, crate::real::WantsReal { breed, coat: info.coat, mane: info.mane, species: Some(crate::real::Species::Rhino) })).with_children(|h| {
                    b.ball(h, &hide, tf(0.0, 1.9, 0.0, 2.0, 1.9, 3.3));
                    b.ball(h, &hide, tf(0.0, 1.8, 1.95, 1.1, 1.0, 1.5).with_rotation(Quat::from_rotation_x(0.25)));
                    b.shape(h, &a.cone, &horn_m, tf(0.0, 2.25, 2.55, 0.4, 1.1, 0.4).with_rotation(Quat::from_rotation_x(0.45)));
                    b.shape(h, &a.cone, &horn_m, tf(0.0, 2.3, 2.15, 0.25, 0.55, 0.25).with_rotation(Quat::from_rotation_x(0.3)));
                    for s in [-1.0f32, 1.0] {
                        b.shape(h, &a.cone, &hide, tf(0.32 * s, 2.45, 1.55, 0.2, 0.4, 0.15));
                        b.shape(h, &a.sphere, &red_eye, tf(0.45 * s, 2.05, 2.15, 0.14, 0.14, 0.14));
                    }
                    for (x, z, off, front) in [(-0.6, 1.0, 0.0, true), (0.6, 1.0, 0.6, true), (-0.6, -1.0, PI, false), (0.6, -1.0, PI + 0.6, false)] {
                        b.pivot(h, PartKind::Leg { off, front }, Transform::from_xyz(x, 1.2, z)).with_children(|l| {
                            b.cap(l, &hide, 0.0, -0.55, 0.0, 0.3, 1.25);
                        });
                    }
                });
            }
            // ---------------- T-Rex form: big head, tiny arms, two legs, a tail
            {
                let scales = mat(mats, Color::srgb(0.3, 0.5, 0.22));
                let belly = mat(mats, Color::srgb(0.75, 0.72, 0.45));
                b.pivot(m, PartKind::FormGroup(3), Transform::IDENTITY)
                    .insert((Visibility::Hidden, crate::real::WantsReal { breed, coat: Color::srgb(0.3, 0.5, 0.22), mane: Color::srgb(0.2, 0.3, 0.15), species: Some(crate::real::Species::TRex) }))
                    .with_children(|h| {
                    b.ball(h, &scales, tf(0.0, 2.6, 0.0, 1.6, 1.8, 3.0).with_rotation(Quat::from_rotation_x(-0.25)));
                    b.ball(h, &belly, tf(0.0, 2.35, 0.25, 1.3, 1.3, 2.3).with_rotation(Quat::from_rotation_x(-0.25)));
                    b.cube(h, &scales, tf(0.0, 3.75, 2.05, 1.0, 0.85, 1.8));
                    b.cube(h, &scales, tf(0.0, 3.15, 2.0, 0.9, 0.3, 1.55).with_rotation(Quat::from_rotation_x(0.3)));
                    for k in 0..5 {
                        let z = 1.45 + k as f32 * 0.3;
                        for s in [-1.0f32, 1.0] {
                            b.shape(h, &a.cone, &white, tf(0.36 * s, 3.25, z, 0.1, 0.22, 0.1).with_rotation(Quat::from_rotation_x(PI)));
                        }
                    }
                    for s in [-1.0f32, 1.0] {
                        b.shape(h, &a.sphere, &red_eye, tf(0.45 * s, 4.0, 2.4, 0.15, 0.15, 0.15));
                        b.cap(h, &scales, 0.45 * s, 2.55, 1.35, 0.09, 0.55).insert(Transform::from_xyz(0.45 * s, 2.55, 1.35).with_rotation(Quat::from_rotation_x(1.0)).with_scale(Vec3::new(0.18, 0.28, 0.18)));
                    }
                    b.ball(h, &scales, tf(0.0, 2.5, -2.6, 0.8, 0.75, 3.4).with_rotation(Quat::from_rotation_x(0.15)));
                    for (x, off, front) in [(-0.6f32, 0.0f32, true), (0.6, PI, false)] {
                        b.pivot(h, PartKind::Leg { off, front }, Transform::from_xyz(x, 2.0, -0.2)).with_children(|l| {
                            b.cap(l, &scales, 0.0, -0.95, 0.0, 0.32, 2.0);
                            b.cube(l, &scales, tf(0.0, -1.9, 0.3, 0.5, 0.2, 0.9));
                        });
                    }
                });
            }
            // ---------------- Moose form: tall legs, droopy nose, big flat antlers
            {
                let fur = mat(mats, Color::srgb(0.33, 0.21, 0.12));
                let antler = mat(mats, Color::srgb(0.85, 0.78, 0.6));
                b.pivot(m, PartKind::FormGroup(4), Transform::IDENTITY)
                    .insert((Visibility::Hidden, crate::real::WantsReal { breed, coat: Color::srgb(0.2, 0.12, 0.07), mane: Color::srgb(0.1, 0.07, 0.05), species: Some(crate::real::Species::Moose) }))
                    .with_children(|h| {
                    b.ball(h, &fur, tf(0.0, 2.4, 0.0, 1.7, 1.8, 3.2));
                    b.ball(h, &fur, tf(0.0, 3.0, 0.9, 1.4, 1.3, 1.4));
                    b.ball(h, &fur, tf(0.0, 3.05, 2.05, 0.75, 0.85, 1.5).with_rotation(Quat::from_rotation_x(0.35)));
                    b.ball(h, &fur, tf(0.0, 2.6, 1.7, 0.25, 0.6, 0.25));
                    for s in [-1.0f32, 1.0] {
                        b.cube(h, &antler, tf(1.0 * s, 3.85, 1.6, 1.5, 0.12, 0.9).with_rotation(Quat::from_rotation_z(0.35 * s)));
                        for k in 0..4 {
                            b.cube(h, &antler, tf((0.55 + 0.35 * k as f32) * s, 4.1 + 0.12 * k as f32, 1.25 + 0.2 * (k % 2) as f32, 0.12, 0.55, 0.12));
                        }
                        b.shape(h, &a.sphere, &dark, tf(0.38 * s, 3.3, 2.2, 0.14, 0.14, 0.14));
                    }
                    for (x, z, off, front) in [(-0.5, 1.0, 0.0, true), (0.5, 1.0, 0.6, true), (-0.5, -1.0, PI, false), (0.5, -1.0, PI + 0.6, false)] {
                        b.pivot(h, PartKind::Leg { off, front }, Transform::from_xyz(x, 1.7, z)).with_children(|l| {
                            b.cap(l, &fur, 0.0, -0.8, 0.0, 0.2, 1.75);
                        });
                    }
                });
            }

            // ---------------- Steam train form
            {
                let boiler = mats.add(StandardMaterial { base_color: Color::srgb(0.05, 0.13, 0.1), metallic: 0.5, perceptual_roughness: 0.35, ..default() });
                let black = mats.add(StandardMaterial { base_color: Color::srgb(0.03, 0.03, 0.035), metallic: 0.4, perceptual_roughness: 0.5, ..default() });
                let red = mat(mats, Color::srgb(0.6, 0.06, 0.04));
                let brass = mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.7, 0.25), metallic: 1.0, perceptual_roughness: 0.25, ..default() });
                let steel = mats.add(StandardMaterial { base_color: Color::srgb(0.75, 0.77, 0.8), metallic: 0.9, perceptual_roughness: 0.3, ..default() });
                let lamp = glow(mats, Color::srgb(1.0, 0.9, 0.6), LinearRgba::rgb(9.0, 7.0, 3.5));
                let along = Quat::from_rotation_x(PI / 2.0);
                b.pivot(m, PartKind::FormGroup(5), Transform::IDENTITY).insert(Visibility::Hidden).with_children(|h| {
                    // boiler, smokebox, brass bands, door
                    b.shape(h, &a.cyl, &boiler, tf(0.0, 1.75, 0.3, 1.5, 3.0, 1.5).with_rotation(along));
                    b.shape(h, &a.cyl, &black, tf(0.0, 1.75, 2.05, 1.6, 0.6, 1.6).with_rotation(along));
                    b.shape(h, &a.cyl, &brass, tf(0.0, 1.75, 2.37, 0.95, 0.06, 0.95).with_rotation(along));
                    b.shape(h, &a.cyl, &black, tf(0.0, 1.75, 2.4, 0.8, 0.06, 0.8).with_rotation(along));
                    for z in [-0.7f32, 0.1, 0.9, 1.7] {
                        b.shape(h, &a.cyl, &brass, tf(0.0, 1.75, z, 1.54, 0.07, 1.54).with_rotation(along));
                    }
                    // chimney, steam dome, headlamp
                    b.shape(h, &a.cyl, &black, tf(0.0, 2.95, 2.0, 0.36, 1.1, 0.36));
                    b.shape(h, &a.cyl, &brass, tf(0.0, 3.5, 2.0, 0.6, 0.16, 0.6));
                    b.ball(h, &brass, tf(0.0, 2.5, 1.0, 0.6, 0.75, 0.6));
                    b.shape(h, &a.cyl, &brass, tf(0.0, 2.65, 2.45, 0.46, 0.3, 0.46).with_rotation(along));
                    b.ball(h, &lamp, tf(0.0, 2.65, 2.6, 0.36, 0.36, 0.14));
                    // frame, buffer beam, cowcatcher
                    b.cube(h, &red, tf(0.0, 0.92, 0.2, 1.25, 0.28, 4.6));
                    b.cube(h, &red, tf(0.0, 0.92, 2.5, 1.7, 0.4, 0.16));
                    for k in -4..=4 {
                        let x = k as f32 * 0.19;
                        b.cube(h, &red, tf(x, 0.45, 2.95 - x.abs() * 0.55, 0.08, 0.95, 0.08).with_rotation(Quat::from_rotation_x(-0.6)));
                    }
                    // cab behind the rider
                    for s in [-1.0f32, 1.0] {
                        b.cube(h, &boiler, tf(0.78 * s, 1.75, -1.75, 0.08, 1.5, 1.2));
                        b.cube(h, &steel, tf(0.7 * s, 3.0, -2.25, 0.07, 1.2, 0.07));
                        b.cube(h, &steel, tf(0.7 * s, 3.0, -1.3, 0.07, 1.2, 0.07));
                    }
                    b.cube(h, &boiler, tf(0.0, 1.75, -2.3, 1.6, 1.5, 0.08));
                    b.cube(h, &black, tf(0.0, 3.62, -1.8, 1.95, 0.12, 1.5));
                    // driving wheels, rods
                    for s in [-1.0f32, 1.0] {
                        for z in [-1.2f32, 0.0, 1.2] {
                            b.pivot(h, PartKind::TrainWheel, Transform::from_xyz(0.74 * s, 0.56, z)).with_children(|w| {
                                let across = Quat::from_rotation_z(PI / 2.0);
                                b.shape(w, &a.cyl, &black, Transform::from_rotation(across).with_scale(Vec3::new(1.12, 0.14, 1.12)));
                                b.shape(w, &a.cyl, &red, Transform::from_rotation(across).with_scale(Vec3::new(0.94, 0.17, 0.94)));
                                for k in 0..4 {
                                    b.cube(w, &steel, Transform::from_rotation(Quat::from_rotation_x(k as f32 * PI / 4.0)).with_scale(Vec3::new(0.2, 0.9, 0.06)));
                                }
                            });
                        }
                        b.pivot(h, PartKind::TrainRod, Transform::from_xyz(0.89 * s, 0.56, 0.0)).with_children(|r| {
                            b.cube(r, &steel, Transform::from_scale(Vec3::new(0.07, 0.13, 2.65)));
                        });
                        b.shape(h, &a.cyl, &black, tf(0.82 * s, 0.75, 2.05, 0.5, 0.75, 0.5).with_rotation(along));
                    }
                });
            }

            // ---------------- jousting lance: striped shaft, steel tip, a round guard
            {
                let red = mats.add(StandardMaterial { base_color: Color::srgb(0.8, 0.1, 0.08), perceptual_roughness: 0.4, ..default() });
                let ivory = mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.92, 0.84), perceptual_roughness: 0.4, ..default() });
                let steel = mats.add(StandardMaterial { base_color: Color::srgb(0.8, 0.82, 0.86), metallic: 0.9, perceptual_roughness: 0.25, ..default() });
                let gold = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.78, 0.25), metallic: 1.0, perceptual_roughness: 0.3, ..default() });
                b.pivot(m, PartKind::Lance, Transform::from_xyz(-0.75, 2.9, 0.2)).insert(Visibility::Hidden).with_children(|l| {
                    // shaft along +Z, tapering, in alternating stripes
                    for k in 0..8 {
                        let z = 0.3 + k as f32 * 0.5;
                        let r = 0.13 - 0.011 * k as f32;
                        l.spawn((Mesh3d(a.cyl.clone()), MeshMaterial3d(if k % 2 == 0 { red.clone() } else { ivory.clone() }), Transform::from_xyz(0.0, 0.0, z).with_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(r * 2.0, 0.5, r * 2.0))));
                    }
                    l.spawn((Mesh3d(a.cone.clone()), MeshMaterial3d(steel.clone()), Transform::from_xyz(0.0, 0.0, 4.35).with_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(0.16, 0.5, 0.16))));
                    // the vamplate (hand guard)
                    l.spawn((Mesh3d(a.cone.clone()), MeshMaterial3d(gold.clone()), Transform::from_xyz(0.0, 0.0, 0.25).with_rotation(Quat::from_rotation_x(-PI / 2.0)).with_scale(Vec3::new(0.6, 0.35, 0.6))));
                    l.spawn((Mesh3d(a.cyl.clone()), MeshMaterial3d(ivory.clone()), Transform::from_xyz(0.0, 0.0, -0.4).with_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(0.12, 0.9, 0.12))));
                });
            }

            // ---------------- Pegasus wings (hidden until summoned): three rows of feathers off the shoulders
            {
                let feather = mats.add(StandardMaterial { base_color: Color::srgb(0.98, 0.97, 0.93), emissive: LinearRgba::rgb(0.08, 0.08, 0.07), perceptual_roughness: 0.7, cull_mode: None, ..default() });
                let tip = mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.88, 0.96), perceptual_roughness: 0.7, cull_mode: None, ..default() });
                for s in [1.0f32, -1.0] {
                    b.pivot(m, PartKind::Wing(s), Transform::from_xyz(0.45 * s, 2.35, 0.35)).insert(Visibility::Hidden).with_children(|w| {
                        // arm of the wing
                        b.ball(w, &feather, tf(0.9 * s, 0.1, 0.0, 1.9, 0.22, 0.6));
                        // long flight feathers, fanning back
                        for k in 0..6 {
                            let x = (0.35 + 0.42 * k as f32) * s;
                            let len = 1.0 + 0.18 * k as f32 - 0.03 * (k * k) as f32;
                            b.ball(w, if k >= 4 { &tip } else { &feather }, tf(x, -0.02, -0.45 - len * 0.35, 0.36, 0.08, len).with_rotation(Quat::from_rotation_y(-0.18 * s * k as f32 / 5.0)));
                        }
                    });
                }
            }

            // ---------------- Mule Curse form: a scruffy grey donkey (hidden until cursed)
            b.pivot(m, PartKind::MuleGroup, Transform::from_scale(Vec3::splat(0.9)))
                .insert((Visibility::Hidden, crate::real::WantsReal { breed: Breed::Donkey, coat: Color::srgb(0.48, 0.44, 0.4), mane: Color::srgb(0.2, 0.18, 0.16), species: Some(crate::real::Species::Donkey) }));

            // ---------------- tack: blanket and saddle, saddle bags
            {
                let leather = mats.add(StandardMaterial { base_color: Color::srgb(0.36, 0.17, 0.07), perceptual_roughness: 0.45, ..default() });
                let worn = mats.add(StandardMaterial { base_color: Color::srgb(0.52, 0.29, 0.13), perceptual_roughness: 0.6, ..default() });
                let wool = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, cull_mode: None, ..default() });
                let strap = mats.add(StandardMaterial { base_color: Color::srgb(0.3, 0.14, 0.06), perceptual_roughness: 0.5, cull_mode: None, ..default() });
                let brass = mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.72, 0.28), metallic: 1.0, perceptual_roughness: 0.25, ..default() });
                let top = back_height(breed);
                b.pivot(m, PartKind::Saddle, Transform::from_xyz(0.0, top, 0.05)).insert(Visibility::Hidden).with_children(|s| {
                    b.shape(s, &a.blanket, &wool, Transform::from_xyz(0.0, 0.02, -0.15));
                    b.ball(s, &leather, tf(0.0, 0.0, 0.1, 0.82, 0.3, 1.1));
                    // cantle behind the rider, horn in front
                    b.ball(s, &leather, tf(0.0, 0.2, -0.36, 0.86, 0.62, 0.2).with_rotation(Quat::from_rotation_x(-0.35)));
                    b.ball(s, &worn, tf(0.0, 0.2, -0.3, 0.7, 0.48, 0.16).with_rotation(Quat::from_rotation_x(-0.35)));
                    b.shape(s, &a.cyl, &leather, tf(0.0, 0.32, 0.78, 0.13, 0.5, 0.13).with_rotation(Quat::from_rotation_x(0.3)));
                    b.ball(s, &worn, tf(0.0, 0.57, 0.86, 0.3, 0.12, 0.3));
                    for x in [-1.0f32, 1.0] {
                        b.cube(s, &leather, tf(0.57 * x, -0.62, 0.2, 0.05, 0.85, 0.42));
                        b.ball(s, &brass, tf(0.6 * x, -0.3, 0.2, 0.05, 0.14, 0.14));
                        b.ball(s, &brass, tf(0.42 * x, 0.2, -0.46, 0.09, 0.12, 0.09));
                    }
                });
                b.pivot(m, PartKind::Bags, Transform::from_xyz(0.0, top, -0.72)).insert(Visibility::Hidden).with_children(|s| {
                    b.shape(s, &a.strap, &strap, Transform::from_xyz(0.0, 0.05, -0.12));
                    b.shape(s, &a.strap, &strap, Transform::from_xyz(0.0, 0.05, 0.2));
                    for x in [-1.0f32, 1.0] {
                        b.ball(s, &worn, tf(0.68 * x, -0.62, 0.04, 0.42, 0.82, 0.82));
                        b.ball(s, &leather, tf(0.72 * x, -0.42, 0.04, 0.42, 0.52, 0.88));
                        for z in [-0.14f32, 0.22] {
                            b.cube(s, &strap, tf(0.92 * x, -0.62, z, 0.04, 0.36, 0.07));
                            b.cube(s, &brass, tf(0.935 * x, -0.72, z, 0.04, 0.1, 0.12));
                        }
                    }
                });
            }

            // ---------------- car parts, bolted straight onto the horse
            {
                let paint = mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.05, 0.04), perceptual_roughness: 0.25, clearcoat: 1.0, ..default() });
                let carbon = mats.add(StandardMaterial { base_color: Color::srgb(0.06, 0.06, 0.07), perceptual_roughness: 0.35, ..default() });
                let chrome = mats.add(StandardMaterial { base_color: Color::srgb(0.9, 0.91, 0.94), metallic: 1.0, perceptual_roughness: 0.12, ..default() });
                let steel = mats.add(StandardMaterial { base_color: Color::srgb(0.35, 0.36, 0.4), metallic: 0.7, perceptual_roughness: 0.45, ..default() });
                let across = Quat::from_rotation_z(PI / 2.0);

                // spoiler: two struts off the rump, a wing with end plates; a second wing from level 3
                b.pivot(m, PartKind::Rig(RIG_SPOILER, 1), Transform::from_xyz(0.0, 2.0, -1.3 - long)).insert(Visibility::Hidden).with_children(|s| {
                    for x in [-0.34f32, 0.34] {
                        b.cube(s, &carbon, tf(x, 0.4, 0.0, 0.07, 0.95, 0.26).with_rotation(Quat::from_rotation_x(-0.2)));
                    }
                    b.cube(s, &paint, tf(0.0, 0.88, -0.1, 2.0, 0.07, 0.6).with_rotation(Quat::from_rotation_x(0.2)));
                    b.cube(s, &carbon, tf(0.0, 0.99, -0.38, 2.0, 0.1, 0.05));
                    for x in [-1.0f32, 1.0] {
                        b.cube(s, &carbon, tf(x, 0.9, -0.1, 0.05, 0.4, 0.72));
                    }
                });
                b.pivot(m, PartKind::Rig(RIG_SPOILER, 3), Transform::from_xyz(0.0, 2.0, -1.3 - long)).insert(Visibility::Hidden).with_children(|s| {
                    for x in [-0.34f32, 0.34] {
                        b.cube(s, &carbon, tf(x, 1.12, -0.12, 0.06, 0.5, 0.2));
                    }
                    b.cube(s, &paint, tf(0.0, 1.38, -0.18, 1.6, 0.06, 0.45).with_rotation(Quat::from_rotation_x(0.25)));
                });

                // exhaust pipes down both flanks, a second pair from level 3
                for (lvl, y) in [(1u8, 1.2f32), (3, 1.48)] {
                    b.pivot(m, PartKind::Rig(RIG_PIPES, lvl), Transform::from_xyz(0.0, y, -long)).insert(Visibility::Hidden).with_children(|p| {
                        for x in [-0.66f32, 0.66] {
                            let back = Quat::from_rotation_x(-PI / 2.0 - 0.14);
                            let dir = back * Vec3::Y;
                            let at = Vec3::new(x, 0.0, -0.75);
                            b.shape(p, &a.cyl, &chrome, Transform::from_translation(at).with_rotation(back).with_scale(Vec3::new(0.15, 1.9, 0.15)));
                            b.shape(p, &a.cyl, &chrome, Transform::from_translation(at + dir * 0.95).with_rotation(back).with_scale(Vec3::new(0.23, 0.26, 0.23)));
                            b.shape(p, &a.cyl, &carbon, Transform::from_translation(at + dir * 1.075).with_rotation(back).with_scale(Vec3::new(0.18, 0.02, 0.18)));
                            b.pivot(p, PartKind::PipeFire, Transform::from_translation(at + dir * 1.4).with_rotation(back).with_scale(Vec3::new(0.2, 0.7, 0.2))).insert(Visibility::Hidden).with_children(|f| {
                                f.spawn((Mesh3d(a.cone.clone()), MeshMaterial3d(flame.clone()), Transform::IDENTITY));
                            });
                        }
                    });
                }

                // training wheels either side of the back legs
                b.pivot(m, PartKind::Rig(RIG_WHEELS, 1), Transform::from_xyz(0.0, 0.0, -1.1 - long)).insert(Visibility::Hidden).with_children(|w| {
                    b.shape(w, &a.cyl, &steel, tf(0.0, 1.3, 0.0, 0.09, 1.5, 0.09).with_rotation(across));
                    for x in [-1.0f32, 1.0] {
                        let (top, hub) = (Vec3::new(0.72 * x, 1.3, 0.0), Vec3::new(1.02 * x, 0.36, 0.0));
                        b.shape(w, &a.cyl, &steel, Transform::from_translation((top + hub) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, (top - hub).normalize())).with_scale(Vec3::new(0.08, top.distance(hub), 0.08)));
                        b.pivot(w, PartKind::TrainWheel, Transform::from_xyz(1.08 * x, 0.36, 0.0)).with_children(|r| {
                            b.shape(r, &a.cyl, &dark, Transform::from_rotation(across).with_scale(Vec3::new(0.72, 0.14, 0.72)));
                            b.shape(r, &a.cyl, &white, Transform::from_rotation(across).with_scale(Vec3::new(0.5, 0.16, 0.5)));
                            for k in 0..3 {
                                b.cube(r, &paint, Transform::from_rotation(Quat::from_rotation_x(k as f32 * PI / 3.0)).with_scale(Vec3::new(0.18, 0.48, 0.06)));
                            }
                        });
                    }
                });

                // cow catcher: a wedge of steel bars in front of the chest
                b.pivot(m, PartKind::Rig(RIG_CATCHER, 1), Transform::from_xyz(0.0, 0.0, 1.35)).insert(Visibility::Hidden).with_children(|c| {
                    let tip = Vec3::new(0.0, 0.3, 0.95);
                    let bar = |c: &mut ChildSpawnerCommands, m: &Handle<StandardMaterial>, p: Vec3, q: Vec3, r: f32| {
                        b.shape(c, &a.cyl, m, Transform::from_translation((p + q) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, (q - p).normalize())).with_scale(Vec3::new(r, p.distance(q), r)));
                    };
                    for s in [-1.0f32, 1.0] {
                        let out = Vec3::new(0.85 * s, 0.3, 0.1);
                        bar(c, &paint, tip, out, 0.13);
                        bar(c, &steel, Vec3::new(0.0, 1.3, 0.35), Vec3::new(0.6 * s, 1.3, 0.0), 0.11);
                        bar(c, &steel, Vec3::new(0.5 * s, 1.3, 0.05), Vec3::new(0.45 * s, 1.55, -0.45), 0.08);
                        for k in 1..4 {
                            let u = k as f32 / 3.0;
                            bar(c, &steel, tip.lerp(out, u), Vec3::new(0.6 * s * u, 1.3, 0.35 * (1.0 - u)), 0.08);
                        }
                    }
                    bar(c, &steel, tip, Vec3::new(0.0, 1.3, 0.35), 0.08);
                });
            }

            // ---------------- butt rocket + nitrous exhaust
            b.pivot(m, PartKind::Flame, tf(0.0, 1.55, -2.4 - long, 0.9, 2.5, 0.9).with_rotation(Quat::from_rotation_x(-PI / 2.0)))
                .insert(Visibility::Hidden)
                .with_children(|f| {
                    f.spawn((Mesh3d(a.cone.clone()), MeshMaterial3d(flame.clone()), Transform::IDENTITY));
                });
            b.pivot(m, PartKind::Nitro, tf(0.0, 1.7, -1.9, 0.5, 1.4, 0.5).with_rotation(Quat::from_rotation_x(-PI / 2.0)))
                .insert(Visibility::Hidden)
                .with_children(|f| {
                    f.spawn((Mesh3d(a.cone.clone()), MeshMaterial3d(nitro.clone()), Transform::IDENTITY));
                });

            // ---------------- carrot on a stick: a fishing pole out over the horse's head (Shift boost)
            {
                fishing_rod(&b, m, mats, PartKind::Carrot, breed, Vec3::new(0.2, 2.96 - sunk(breed), 0.36), Vec3::new(0.12, 7.9, 4.4));
            }

            // ---------------- dancing leprechaun on the rump (catch-up item)
            let lgreen = mat(mats, Color::srgb(0.05, 0.55, 0.15));
            let lgold = glow(mats, Color::srgb(1.0, 0.85, 0.2), LinearRgba::rgb(3.0, 2.2, 0.3));
            let beard = mat(mats, Color::srgb(0.85, 0.35, 0.05));
            let lskin = mat(mats, Color::srgb(1.0, 0.8, 0.65));
            b.pivot(m, PartKind::Leprechaun, Transform::from_xyz(0.0, 2.45, -0.95 - long)).insert(Visibility::Hidden).with_children(|l| {
                b.cap(l, &lgreen, 0.0, 0.55, 0.0, 0.22, 0.75);
                b.ball(l, &lskin, tf(0.0, 1.05, 0.0, 0.34, 0.34, 0.34));
                b.ball(l, &beard, tf(0.0, 0.92, 0.1, 0.36, 0.32, 0.26));
                b.shape(l, &a.cyl, &lgreen, tf(0.0, 1.38, 0.0, 0.32, 0.36, 0.32));
                b.shape(l, &a.cyl, &lgreen, tf(0.0, 1.21, 0.0, 0.55, 0.04, 0.55));
                b.shape(l, &a.cyl, &dark, tf(0.0, 1.27, 0.0, 0.33, 0.07, 0.33));
                b.cube(l, &lgold, tf(0.0, 1.27, 0.16, 0.1, 0.08, 0.03));
                b.cube(l, &lgold, tf(0.0, 0.42, 0.21, 0.12, 0.08, 0.03));
                for s in [-1.0f32, 1.0] {
                    b.cap(l, &lgreen, s * 0.1, 0.12, 0.0, 0.07, 0.42);
                    b.ball(l, &dark, tf(s * 0.1, -0.1, 0.06, 0.12, 0.08, 0.2));
                    b.cap(l, &lgreen, s * 0.28, 0.8, 0.0, 0.06, 0.4).insert(Transform::from_xyz(s * 0.3, 0.85, 0.0).with_rotation(Quat::from_rotation_z(s * 2.4)).with_scale(Vec3::new(0.12, 0.2, 0.12)));
                }
            });

            // ---------------- the other rider: whoever they could find
            if long > 0.0 {
                let mate = RiderLook {
                    body: 1 - look.body.min(1),
                    shirt: look.shirt.wrapping_add(3),
                    pants: look.pants.wrapping_add(2),
                    hat: (look.hat + 2) % 5,
                    hat_color: look.hat_color.wrapping_add(2),
                    hair: (look.hair + 3) % 6,
                    ..*look
                };
                b.pivot(m, PartKind::Passenger, Transform::from_xyz(0.0, 2.15, -0.15 - long))
                    .insert(crate::real::WantsRider { look: mate, spur: spur_size, passenger: true, costume: None })
                    .with_children(|r| {
                        b.ball(r, &shirt_m, tf(0.0, 0.8, 0.1, 0.8, 1.2, 0.75));
                        b.ball(r, &skin, tf(0.0, 1.5, 0.0, 0.48, 0.48, 0.48));
                    });
            }

            // ---------------- the rider (large, proud)
            let w = 1.0f32;
            b.pivot(m, PartKind::Rider, Transform::from_xyz(0.0, 2.15 - sunk(breed), -0.15)).insert(crate::real::WantsRider { look: *look, spur: spur_size, passenger: false, costume: None }).with_children(|r| {
                b.shape(r, &a.sphere, &shirt_m, tf(0.0, 0.55, 0.12, 0.8 * w, 0.75 * (0.6 + 0.4 * w), 0.75 * w));
                b.ball(r, &shirt_m, tf(0.0, 1.0, -0.02, 0.7, 0.6, 0.5));
                b.shape(r, &a.sphere, &skin, tf(0.0, 1.45, 0.0, 0.48, 0.48, 0.48));
                b.shape(r, &a.sphere, &skin, tf(0.0, 1.27, 0.08, 0.36 * (0.7 + 0.3 * w), 0.22, 0.3)); // chins
                b.cube(r, &dark, tf(0.0, 1.38, 0.24, 0.32, 0.07, 0.06));
                b.shape(r, &a.cyl, &hat, tf(0.0, 1.66, 0.0, 0.95, 0.06, 0.95));
                b.shape(r, &a.cyl, &hat, tf(0.0, 1.84, 0.0, 0.5, 0.36, 0.5));
                for s in [-1.0f32, 1.0] {
                    b.cap(r, &jeans, s * (0.38 * w + 0.1), 0.15, 0.15, 0.15, 0.8);
                    b.ball(r, &dark, tf(s * (0.38 * w + 0.1), -0.27, 0.28, 0.3, 0.24, 0.45));
                    b.cap(r, &shirt_m, s * 0.38, 0.95, 0.38, 0.11, 0.7)
                        .insert(Transform::from_xyz(s * 0.38, 0.95, 0.38).with_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(0.22, 0.35, 0.22)));
                    b.ball(r, &skin, tf(s * 0.38, 0.95, 0.74, 0.16, 0.16, 0.16));
                }
                // flintlock pistol in the right hand (local -X is the right side)
                b.cube(r, &dark, tf(-0.38, 1.02, 0.9, 0.09, 0.09, 0.55));
                b.cube(r, &hat, tf(-0.38, 0.9, 0.66, 0.1, 0.26, 0.13).with_rotation(Quat::from_rotation_x(0.4)));
            });
        });
    });
}

/// Where the horse's whole body is on its root: bobbing, leaning, jumping, rearing.
fn body_pose(a: &HorseAnim, t: f32) -> Transform {
    let run = (a.speed / 18.0).clamp(0.0, 1.0);
    let ph = a.stride();
    let bob = ph.sin().abs() * 0.22 * run * (1.0 - a.fold);
    let pitch = ph.cos() * 0.07 * run * (1.0 - a.fold) - 0.12 * a.fold;
    let buzz = a.fold * (t * 45.0).sin() * 0.05;
    let y = bob - 0.75 * a.fold * (1.0 - a.buffalo) + buzz + 2.2 * a.fall + a.air + a.hop;
    let jump_pitch = if a.air > a.deck && a.wings < 0.5 { -0.25 * ((a.air - a.deck) / 1.9).min(1.0) } else { 0.0 };
    let mut tr = Transform::from_xyz(0.0, y, 0.0);
    tr.rotation = Quat::from_rotation_z(a.fall * PI + a.lean * (1.0 - a.fall)) * Quat::from_rotation_x(pitch + jump_pitch - a.surge * (1.0 - a.fall));
    if a.rear > 0.0 {
        // rear up around the hind hooves
        let pivot = Vec3::new(0.0, 0.0, -1.5 - a.long);
        let r = Quat::from_rotation_x(-0.95 * a.rear / (1.0 + 0.3 * a.long));
        tr.translation += pivot - r * pivot;
        tr.rotation = r * tr.rotation;
    }
    let k = bucking(a);
    if k > 0.0 {
        // up on the front hooves, both hind legs out behind
        let pivot = Vec3::new(0.0, 0.0, 1.3);
        let r = Quat::from_rotation_x(0.5 * k / (1.0 + 0.3 * a.long));
        tr.translation += pivot - r * pivot;
        tr.rotation = r * tr.rotation;
    }
    tr.scale = Vec3::new(1.0 + 0.5 * a.squash, 1.0 - a.squash, 1.0 + 0.5 * a.squash) * (1.0 + 0.74 * a.buffalo);
    tr
}

/// A mule kick, 0 (all four down) to 1 (standing on the front hooves): up fast, hangs there, drops.
pub fn bucking(a: &HorseAnim) -> f32 {
    let u = 1.0 - a.kick;
    if a.kick <= 0.0 || a.fall > 0.0 {
        return 0.0;
    }
    let e = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
    e(u / 0.22) * (1.0 - e((u - 0.5) / 0.5)) * if a.chariot { 0.5 } else { 1.0 }
}

/// The chariot, from its hitch: swings out in turns, rattles over the ruts, tips up on one wheel when pushed.
fn chariot_pose(a: &HorseAnim, t: f32) -> Transform {
    let rattle = (a.speed / 60.0).min(1.0);
    let y = a.air + a.hop * 0.6 + 0.05 * rattle * (t * 31.0).sin().abs();
    let roll = a.tow * 0.35 * rattle + 0.02 * rattle * (t * 23.0).sin();
    Transform::from_xyz(0.0, y, -1.4 - a.long).with_rotation(Quat::from_rotation_y(a.tow) * Quat::from_rotation_z(roll))
}

impl HorseAnim {
    /// One bounce per stride. (The man in the costume is all short quick steps.)
    pub fn stride(&self) -> f32 {
        self.phase * if self.thin { 1.0 } else { 0.36 }
    }
}

/// How far the rider is out of the saddle: up with every stride, higher over a jump, a hop on the spurs.
pub fn rider_hop(a: &HorseAnim) -> f32 {
    let run = (a.speed / 18.0).clamp(0.0, 1.0);
    let jump = ((a.air - a.deck) / 1.9).clamp(0.0, 1.0);
    run * (0.04 + 0.3 * (a.stride() - 0.6).sin().abs()) * (1.0 - a.fold) + 0.3 * jump + 0.22 * (a.spur * PI).sin()
}

/// Which way the whip arm points, through a stroke: back over the shoulder, then out over the horse.
pub fn whip_arm(spur: f32) -> Vec3 {
    let ang = -0.75 + 2.2 * whip_swing(spur);
    Vec3::new(0.22, ang.cos(), ang.sin()).normalize()
}

/// Whip stroke, 0 (drawn back) to 1 (landed), from the spur timer (1 at the crack of it, falling to 0).
fn whip_swing(spur: f32) -> f32 {
    let u = ((1.0 - spur) / 0.45).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Where the driver stands in the chariot, from the hitch.
const DRIVER: Vec3 = Vec3::new(0.0, 1.72, -2.4);

/// A chariot for this horse to pull, in its rider's colours: drawbar, tub, two wheels and two rockets.
pub fn spawn_chariot(commands: &mut Commands, root: Entity, a: &ModelAssets, mats: &mut Assets<StandardMaterial>, breed: Breed, look: &RiderLook) {
    let long = if breed == Breed::Long { crate::hair::LONG } else { 0.0 };
    let b = Builder { a, root };
    let paint = mats.add(StandardMaterial { base_color: look.shirt_c(), perceptual_roughness: 0.35, clearcoat: 0.8, ..default() });
    let gold = mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.7, 0.25), metallic: 1.0, perceptual_roughness: 0.28, ..default() });
    let wood = mat(mats, Color::srgb(0.36, 0.2, 0.1));
    let steel = mats.add(StandardMaterial { base_color: Color::srgb(0.78, 0.79, 0.83), metallic: 0.8, perceptual_roughness: 0.3, ..default() });
    let red = mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.06, 0.04), perceptual_roughness: 0.3, ..default() });
    let fire = glow(mats, Color::srgb(1.0, 0.5, 0.1), LinearRgba::rgb(14.0, 5.0, 0.6));
    let core = glow(mats, Color::srgb(1.0, 0.95, 0.7), LinearRgba::rgb(16.0, 13.0, 7.0));
    let along = Quat::from_rotation_x(PI / 2.0);
    let across = Quat::from_rotation_z(PI / 2.0);
    commands.entity(root).with_children(|c| {
        b.pivot(c, PartKind::Chariot, Transform::IDENTITY).with_children(|m| {
            // shafts either side of the horse, meeting the floor
            for s in [-1.0f32, 1.0] {
                b.shape(m, &a.cyl, &wood, tf(0.72 * s, 1.15, 0.0, 0.1, 4.0, 0.1).with_rotation(along));
                b.ball(m, &gold, tf(0.72 * s, 1.15, 2.0, 0.2, 0.2, 0.2));
            }
            // floor, and a curved front rising to a rail
            b.cube(m, &wood, tf(0.0, 0.95, -2.55, 1.6, 0.12, 1.7));
            for k in -4..=4 {
                let ang = k as f32 * 0.39;
                let (x, z) = (ang.sin() * 0.88, -2.5 + ang.cos() * 0.8);
                let h = 1.15 - 0.05 * (k * k) as f32 * 0.5;
                let turn = Quat::from_rotation_y(ang);
                b.cube(m, &paint, tf(x, 1.0 + h * 0.5, z, 0.37, h, 0.08).with_rotation(turn));
                b.cube(m, &gold, tf(x, 1.0 + h, z, 0.39, 0.09, 0.14).with_rotation(turn));
            }
            for s in [-1.0f32, 1.0] {
                b.cube(m, &paint, tf(0.86 * s, 1.3, -2.95, 0.08, 0.6, 0.85));
                b.cube(m, &gold, tf(0.86 * s, 1.62, -2.95, 0.14, 0.08, 0.85));
            }
            // a gold horseshoe of studs on the front
            for k in 0..7 {
                let ang = (k as f32 - 3.0) * 0.6;
                b.ball(m, &gold, tf(ang.sin() * 0.26, 1.6 - ang.cos() * 0.26, -1.63, 0.1, 0.1, 0.1));
            }
            // axle and spoked wheels
            b.shape(m, &a.cyl, &steel, tf(0.0, 0.85, -2.6, 0.12, 2.5, 0.12).with_rotation(across));
            for s in [-1.0f32, 1.0] {
                b.pivot(m, PartKind::ChariotWheel, Transform::from_xyz(1.15 * s, 0.85, -2.6)).with_children(|w| {
                    let n = 12;
                    for k in 0..n {
                        let ang = k as f32 / n as f32 * 2.0 * PI;
                        let r = Quat::from_rotation_x(ang);
                        b.cube(w, &wood, Transform::from_translation(r * Vec3::Y * 0.78).with_rotation(r).with_scale(Vec3::new(0.14, 0.12, 0.45)));
                        b.cube(w, &steel, Transform::from_translation(r * Vec3::Y * 0.85).with_rotation(r).with_scale(Vec3::new(0.16, 0.05, 0.48)));
                        if k % 2 == 0 {
                            b.cube(w, &gold, Transform::from_translation(r * Vec3::Y * 0.4).with_rotation(r).with_scale(Vec3::new(0.07, 0.75, 0.07)));
                        }
                    }
                    b.shape(w, &a.cyl, &gold, tf(0.0, 0.0, 0.0, 0.3, 0.26, 0.3).with_rotation(across));
                    // hub spike, for the look of the thing
                    b.shape(w, &a.cone, &steel, tf(0.3 * s, 0.0, 0.0, 0.16, 0.45, 0.16).with_rotation(Quat::from_rotation_z(-s * PI / 2.0)));
                });
                // a rocket strapped along each side
                b.shape(m, &a.cyl, &red, tf(0.62 * s, 0.68, -2.9, 0.36, 1.6, 0.36).with_rotation(along));
                b.shape(m, &a.cyl, &steel, tf(0.62 * s, 0.68, -3.78, 0.42, 0.2, 0.42).with_rotation(along));
                for z in [-3.4f32, -2.5] {
                    b.shape(m, &a.cyl, &steel, tf(0.62 * s, 0.68, z, 0.39, 0.07, 0.39).with_rotation(along));
                }
                b.pivot(m, PartKind::RocketFire, Transform::from_xyz(0.62 * s, 0.68, -3.85).with_rotation(Quat::from_rotation_x(-PI / 2.0))).insert(Visibility::Hidden).with_children(|f| {
                    b.shape(f, &a.cone, &fire, tf(0.0, 0.9, 0.0, 0.45, 1.8, 0.45));
                    b.shape(f, &a.cone, &core, tf(0.0, 0.5, 0.0, 0.26, 1.0, 0.26));
                });
            }
            // the carrot still has to get past the horse's nose: a much longer rod
            fishing_rod(&b, m, mats, PartKind::ChariotCarrot, breed, Vec3::new(0.2, 2.56, -1.9), Vec3::new(0.12, 8.4, 6.0 + long));
            // the whip, in the driver's left hand
            let leather = mat(mats, Color::srgb(0.12, 0.07, 0.04));
            b.pivot(m, PartKind::Whip, Transform::from_xyz(0.2, 2.55, -2.3)).insert(Visibility::Hidden).with_children(|w| {
                b.shape(w, &a.cyl, &wood, tf(0.0, 0.35, 0.0, 0.08, 0.8, 0.08));
                lash(&b, w, &leather, 0);
            });
        });
    });
}

/// A fishing pole with a carrot on the end, from the hand out past the horse's nose.
fn fishing_rod(b: &Builder, c: &mut ChildSpawnerCommands, mats: &mut Assets<StandardMaterial>, kind: PartKind, breed: Breed, hand: Vec3, tip: Vec3) {
    let wood = mat(mats, Color::srgb(0.42, 0.26, 0.12));
    let line = mat(mats, Color::srgb(0.9, 0.9, 0.85));
    let dir = (tip - hand).normalize();
    let len = (tip - hand).length();
    b.pivot(c, kind, Transform::from_translation(hand)).insert(Visibility::Hidden).with_children(|p| {
        p.spawn((Mesh3d(b.a.cyl.clone()), MeshMaterial3d(wood.clone()), Transform::from_translation(dir * len * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir)).with_scale(Vec3::new(0.09, len, 0.09))));
        // reel near the hand
        p.spawn((Mesh3d(b.a.cyl.clone()), MeshMaterial3d(line.clone()), Transform::from_translation(dir * 0.35 + Vec3::X * 0.06).with_rotation(Quat::from_rotation_z(PI / 2.0)).with_scale(Vec3::new(0.18, 0.06, 0.18))));
        b.pivot(p, PartKind::CarrotSwing, Transform::from_translation(tip - hand)).with_children(|s| {
            s.spawn((Mesh3d(b.a.cyl.clone()), MeshMaterial3d(line.clone()), Transform::from_xyz(0.0, -0.25, 0.0).with_scale(Vec3::new(0.03, 0.5, 0.03))));
            // the carrot, point down, hanging from its leafy top: it gets shorter as you boost
            b.pivot(s, PartKind::CarrotBody, Transform::from_xyz(0.0, -0.5, 0.0)).with_children(|cb| {
                // cartoonishly big
                cb.spawn((Transform::from_scale(Vec3::splat(3.0)), Visibility::default())).with_children(|cb| bait(b, cb, mats, breed));
            });
        });
    });
}

/// The "carrot": whatever this animal will actually chase. Hangs from the origin, about a metre long.
fn bait(b: &Builder, c: &mut ChildSpawnerCommands, mats: &mut Assets<StandardMaterial>, breed: Breed) {
    let a = b.a;
    let mut m = |r: f32, g: f32, bl: f32| mats.add(StandardMaterial { base_color: Color::srgb(r, g, bl), emissive: LinearRgba::rgb(r * r * 0.3, g * g * 0.3, bl * bl * 0.3), perceptual_roughness: 0.5, ..default() });
    let across = Quat::from_rotation_z(PI / 2.0);
    let face = Quat::from_rotation_x(PI / 2.0);
    match breed {
        Breed::Bull => {
            // a red blanket on a stick
            let wood = m(0.42, 0.26, 0.12);
            let red = mats.add(StandardMaterial { base_color: Color::srgb(0.75, 0.01, 0.02), perceptual_roughness: 0.85, cull_mode: None, double_sided: true, ..default() });
            b.shape(c, &a.cyl, &wood, tf(0.0, 0.0, 0.0, 0.07, 2.1, 0.07).with_rotation(across));
            b.shape(c, &a.cape, &red, Transform::IDENTITY);
        }
        Breed::Shiba => {
            let bone = m(0.95, 0.92, 0.82);
            b.shape(c, &a.cyl, &bone, tf(0.0, -0.5, 0.0, 0.16, 0.7, 0.16));
            for (x, y) in [(-0.11f32, -0.12f32), (0.11, -0.12), (-0.11, -0.88), (0.11, -0.88)] {
                b.ball(c, &bone, tf(x, y, 0.0, 0.26, 0.26, 0.2));
            }
        }
        Breed::Raptor => {
            let (meat, fat, bone) = (m(0.65, 0.08, 0.08), m(0.95, 0.8, 0.72), m(0.95, 0.93, 0.86));
            b.ball(c, &fat, tf(0.0, -0.5, 0.0, 0.72, 0.95, 0.16));
            b.ball(c, &meat, tf(0.0, -0.48, 0.0, 0.62, 0.84, 0.2));
            b.shape(c, &a.cyl, &bone, tf(0.08, -0.35, 0.0, 0.2, 0.24, 0.2).with_rotation(face));
        }
        Breed::Triceratops => {
            // an incoming meteor
            let rock = m(0.2, 0.15, 0.13);
            let fire = glow(mats, Color::srgb(1.0, 0.45, 0.1), LinearRgba::rgb(9.0, 3.0, 0.4));
            b.ball(c, &rock, tf(0.0, -0.65, 0.0, 0.6, 0.6, 0.6));
            b.shape(c, &a.cone, &fire, tf(0.0, -0.25, 0.0, 0.55, 0.9, 0.55));
        }
        Breed::Deer => {
            // headlights
            let (chrome, lamp) = (m(0.7, 0.72, 0.75), glow(mats, Color::srgb(1.0, 0.97, 0.8), LinearRgba::rgb(20.0, 18.0, 12.0)));
            b.cube(c, &chrome, tf(0.0, -0.45, 0.0, 1.1, 0.12, 0.1));
            for s in [-1.0f32, 1.0] {
                b.shape(c, &a.cyl, &chrome, tf(0.4 * s, -0.45, 0.0, 0.42, 0.2, 0.42).with_rotation(face));
                b.ball(c, &lamp, tf(0.4 * s, -0.45, -0.1, 0.36, 0.36, 0.14));
            }
        }
        Breed::Seahorse => {
            let (pink, pale) = (m(1.0, 0.45, 0.35), m(1.0, 0.75, 0.65));
            for k in 0..7 {
                let th = k as f32 * 0.45;
                let r = 0.34 - 0.025 * k as f32;
                b.ball(c, if k % 2 == 0 { &pink } else { &pale }, tf(0.34 * th.sin(), -0.45 - 0.36 * th.cos(), 0.0, r, r, r));
            }
        }
        Breed::Alpaca => {
            let (wool, stick) = (m(0.9, 0.2, 0.5), m(0.8, 0.7, 0.5));
            b.ball(c, &wool, tf(0.0, -0.5, 0.0, 0.75, 0.75, 0.75));
            for s in [-1.0f32, 1.0] {
                b.shape(c, &a.cyl, &stick, tf(0.0, -0.5, 0.0, 0.05, 1.5, 0.05).with_rotation(Quat::from_rotation_z(0.7 * s)));
            }
        }
        Breed::Giraffe => {
            let (leaf, wood) = (m(0.2, 0.62, 0.15), m(0.4, 0.25, 0.12));
            b.shape(c, &a.cyl, &wood, tf(0.0, -0.5, 0.0, 0.06, 1.0, 0.06));
            for k in 0..10 {
                let ang = k as f32 * 2.4;
                b.ball(c, &leaf, tf(ang.cos() * 0.24, -0.1 - 0.09 * k as f32, ang.sin() * 0.24, 0.34, 0.1, 0.2).with_rotation(Quat::from_rotation_y(-ang)));
            }
        }
        Breed::Costume => {
            // a wallet that won't shut
            let (hide, stitch, note, ink) = (m(0.33, 0.14, 0.05), m(0.75, 0.5, 0.25), m(0.4, 0.75, 0.38), m(0.1, 0.35, 0.13));
            for k in 0..9 {
                let lean = (k as f32 - 4.0) * 0.1;
                let r = Quat::from_rotation_z(-lean);
                let at = Vec3::new(lean * 0.9, -0.28 - 0.06 * (k as f32 * 2.3).sin(), 0.11 - 0.028 * k as f32);
                b.cube(c, &note, tf(at.x, at.y, at.z, 0.42, 0.75, 0.014).with_rotation(r));
                b.cube(c, &ink, tf(at.x, at.y, at.z, 0.34, 0.67, 0.018).with_rotation(r));
                b.shape(c, &a.cyl, &note, Transform { translation: at + r * Vec3::Y * 0.12, rotation: r * face, scale: Vec3::new(0.2, 0.024, 0.2) });
            }
            for s in [-1.0f32, 1.0] {
                let r = Quat::from_rotation_x(0.16 * s);
                b.cube(c, &hide, tf(0.0, -0.75, 0.17 * s, 1.06, 0.66, 0.07).with_rotation(r));
                for y in [-0.48f32, -1.0] {
                    b.cube(c, &stitch, tf(0.0, y, (0.17 + if y > -0.7 { 0.045 } else { -0.04 }) * s, 0.98, 0.025, 0.085).with_rotation(r));
                }
            }
            b.cube(c, &hide, tf(0.0, -1.07, 0.0, 1.06, 0.08, 0.3));
        }
        Breed::Zebra => {
            for k in 0..5 {
                let w = 0.3 - 0.055 * k as f32;
                let c_ = if k % 2 == 0 { m(0.03, 0.03, 0.03) } else { m(0.96, 0.96, 0.96) };
                b.shape(c, &a.cyl, &c_, tf(0.0, -0.1 - 0.2 * k as f32, 0.0, w, 0.2, w));
            }
        }
        _ => {
            // a carrot. (The Long Horse gets two; the Mini Horse's is bigger than it is)
            let (orange, leaf) = (m(1.0, 0.45, 0.05), m(0.2, 0.65, 0.15));
            let wide = if breed == Breed::MiniHorse { 0.6 } else { 0.4 };
            let at: &[f32] = if breed == Breed::Long { &[-0.2, 0.2] } else { &[0.0] };
            for x in at {
                b.shape(c, &a.carrot, &orange, tf(*x, 0.0, 0.0, wide, 1.0, wide));
                for k in 0..7 {
                    let ang = k as f32 * 2.4;
                    let r = Quat::from_rotation_y(ang) * Quat::from_rotation_z(0.22 + 0.07 * k as f32);
                    b.ball(c, &leaf, Transform { translation: Vec3::X * *x + r * Vec3::Y * 0.2, rotation: r, scale: Vec3::new(0.05, 0.46, 0.12) });
                }
            }
        }
    }
}

/// The whip's thong: each length hangs off the end of the one before.
fn lash(b: &Builder, c: &mut ChildSpawnerCommands, m: &Handle<StandardMaterial>, k: usize) {
    const N: usize = 7;
    let at = if k == 0 { 0.75 } else { 0.42 };
    b.pivot(c, PartKind::WhipLash((k + 1) as f32 / N as f32), Transform::from_xyz(0.0, at, 0.0)).with_children(|s| {
        let r = 0.07 - 0.007 * k as f32;
        b.shape(s, &b.a.cyl, m, tf(0.0, 0.21, 0.0, r, 0.44, r));
        if k + 1 < N {
            lash(b, s, m, k + 1);
        }
    });
}

pub fn animate_parts(
    time: Res<Time>,
    roots: Query<&HorseAnim>,
    mut parts: Query<(&Part, &PartBase, &mut Transform, &mut Visibility)>,
) {
    let t = time.elapsed_secs();
    for (part, base, mut tr, mut vis) in &mut parts {
        let Ok(a) = roots.get(part.root) else { continue };
        let b = base.0;
        let run = (a.speed / 18.0).clamp(0.0, 1.0);
        match part.kind {
            PartKind::Model => *tr = body_pose(a, t),
            PartKind::Chariot => *tr = chariot_pose(a, t),
            PartKind::ChariotWheel => tr.rotation = Quat::from_rotation_x(a.phase * 1.6),
            PartKind::RocketFire => {
                *vis = if a.nitro { Visibility::Inherited } else { Visibility::Hidden };
                tr.scale = b.scale * Vec3::new(1.0, 0.75 + 0.35 * (t * 51.0 + b.translation.x * 7.0).sin(), 1.0);
            }
            PartKind::Whip => {
                // over the shoulder, then down across the horse's back
                *vis = if a.spur > 0.0 { Visibility::Inherited } else { Visibility::Hidden };
                tr.translation = b.translation + whip_arm(a.spur) * 0.42;
                tr.rotation = Quat::from_rotation_x(whip_swing(a.spur) * 2.4 - 1.5);
            }
            PartKind::WhipLash(k) => {
                // the tip trails the handle, then snaps past it
                let s = whip_swing(a.spur);
                let lag = whip_swing((a.spur + 0.25 * k).min(1.0));
                tr.rotation = Quat::from_rotation_x((lag - s) * 1.1 + 0.12 * (s * PI * 2.0).sin());
            }
            PartKind::HorseGroup => {
                *vis = if a.buffalo < 0.5 && a.mule < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
            }
            PartKind::Rig(k, lvl) => {
                *vis = if a.rig[k] >= lvl && a.buffalo < 0.5 && a.mule < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
                // bigger every level
                let grow = 1.0 + 0.09 * (a.rig[k].max(1) - 1) as f32;
                tr.scale = match k {
                    RIG_SPOILER => Vec3::new(grow * grow, grow, grow),
                    RIG_CATCHER => Vec3::splat(grow),
                    _ => Vec3::ONE,
                };
            }
            PartKind::Saddle => {
                *vis = if a.saddle && a.buffalo < 0.5 && a.mule < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
            }
            PartKind::Bags => {
                *vis = if a.bags > 0 && a.buffalo < 0.5 && a.mule < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
                // they swell up with something in them, and slap about
                let full = if a.bags > 1 { 1.0 } else { 0.0 };
                let slap = (a.phase * 2.0).sin() * 0.07 * run;
                tr.scale = Vec3::new(1.0 + 0.12 * full, 1.0 + slap, 1.0 + 0.15 * full);
            }
            PartKind::PipeFire => {
                *vis = if a.boosting { Visibility::Inherited } else { Visibility::Hidden };
                tr.scale = b.scale * Vec3::new(1.0, 0.65 + 0.35 * (t * 43.0 + b.translation.x * 9.0).sin(), 1.0);
            }
            PartKind::MuleGroup => {
                *vis = if a.mule >= 0.5 && a.buffalo < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
            }
            PartKind::BuffaloGroup => {
                *vis = if a.buffalo >= 0.5 && a.form <= 1 { Visibility::Inherited } else { Visibility::Hidden };
            }
            PartKind::FormGroup(f) => {
                *vis = if a.buffalo >= 0.5 && a.form == f { Visibility::Inherited } else { Visibility::Hidden };
            }
            PartKind::TrainWheel => tr.rotation = Quat::from_rotation_x(a.phase * 1.3),
            PartKind::TrainRod => {
                let (s, c) = (a.phase * 1.3).sin_cos();
                tr.translation = b.translation + Vec3::new(0.0, c, s) * 0.28;
            }
            PartKind::Lance => {
                *vis = if a.lance > 0 && a.fall < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
                // longer every level; dips and bobs with the gallop
                let len = 0.8 + 0.12 * a.lance as f32;
                tr.scale = Vec3::new(1.0, 1.0, len);
                tr.rotation = Quat::from_rotation_x(0.06 + (a.phase).sin() * 0.03) * Quat::from_rotation_y(0.08);
            }
            PartKind::Wing(s) => {
                *vis = if a.wings > 0.02 { Visibility::Inherited } else { Visibility::Hidden };
                // big slow downstrokes, folded flat while they grow out
                let flap = (t * 7.5).sin();
                tr.rotation = Quat::from_rotation_z(s * (0.25 + 0.75 * flap) * a.wings) * Quat::from_rotation_x(-0.1 * flap);
                tr.scale = Vec3::splat(a.wings.max(0.01));
            }
            PartKind::Leg { off, front } => {
                let mut ang = (a.phase + off).sin() * 0.8 * run;
                ang = ang * (1.0 - a.fold) + a.fold * if front { 1.5 } else { -1.5 };
                ang = ang * (1.0 - a.fall) + a.fall * (t * 30.0 + off).sin() * 0.3;
                if !front {
                    ang += a.kick * 1.8;
                }
                tr.rotation = b.rotation * Quat::from_rotation_x(ang);
            }
            PartKind::Tail => {
                let ang = 0.45 + (a.phase * 0.5).sin() * 0.25 * run + a.fold * 1.1 + a.kick * 0.8;
                tr.rotation = Quat::from_rotation_x(ang) * Quat::from_rotation_z((t * 6.0).sin() * 0.25);
            }
            PartKind::Rider => {
                let mut p = b.translation + Vec3::Y * (a.phase.sin().abs() * 0.16 * run + 0.9 * a.buffalo);
                let mut r = Quat::from_rotation_x(-0.45 * a.fold - 0.4 * a.shoot);
                if a.pop >= 0.0 {
                    let s = (PI * a.pop).sin();
                    p += Vec3::new(0.0, 9.0 * s, -3.0 * s);
                    r = Quat::from_rotation_x(a.pop * 4.0 * PI) * Quat::from_rotation_z(a.pop * 2.0 * PI);
                }
                if a.chariot {
                    // standing in the chariot, not on the horse: undo the horse's own bobbing about
                    let stand = Transform { translation: DRIVER + (p - b.translation), rotation: r, scale: Vec3::ONE };
                    let g = body_pose(a, t).to_matrix().inverse() * chariot_pose(a, t).to_matrix() * stand.to_matrix();
                    *tr = Transform::from_matrix(g);
                    continue;
                }
                tr.translation = p;
                tr.rotation = r;
            }
            PartKind::Passenger => {
                // transformed or cursed, there's less room: they budge up
                let room = 1.0 - 0.45 * a.buffalo.max(a.mule);
                let mut p = Vec3::new(b.translation.x, b.translation.y, -0.15 + (b.translation.z + 0.15) * room);
                p.y += (a.phase - 0.9).sin().abs() * 0.22 * run + 0.9 * a.buffalo;
                let mut r = Quat::from_rotation_x(-0.45 * a.fold) * Quat::from_rotation_z((a.phase * 0.5).sin() * 0.07 * run);
                if a.pop >= 0.0 {
                    // leaves a moment later, and higher
                    let k = ((a.pop - 0.08) / 0.92).clamp(0.0, 1.0);
                    let s = (PI * k).sin();
                    p += Vec3::new(1.2 * s, 11.5 * s, -2.0 * s);
                    r = Quat::from_rotation_x(k * -4.0 * PI) * Quat::from_rotation_z(k * -2.0 * PI);
                }
                tr.translation = p;
                tr.rotation = r;
            }
            PartKind::Flame => {
                *vis = if a.fold > 0.15 { Visibility::Inherited } else { Visibility::Hidden };
                let f = 0.7 + 0.3 * (t * 47.0).sin().abs();
                tr.scale = b.scale * Vec3::new(1.0, f, 1.0) * a.fold.max(0.01);
            }
            PartKind::Leprechaun => {
                *vis = if a.lep > 0.5 { Visibility::Inherited } else { Visibility::Hidden };
                // a jig: hop, twirl, wiggle
                tr.translation = b.translation + Vec3::Y * (t * 11.0).sin().abs() * 0.35;
                tr.rotation = Quat::from_rotation_y(t * 5.0) * Quat::from_rotation_z((t * 9.0).sin() * 0.3);
            }
            PartKind::Nitro => {
                // (the old nitrous flame; Shift is the carrot now)
                *vis = Visibility::Hidden;
            }
            PartKind::Carrot | PartKind::ChariotCarrot => {
                let mine = a.chariot == matches!(part.kind, PartKind::ChariotCarrot) && a.dance < 0.3;
                *vis = if mine && a.carrot > 0.02 && a.fall < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
                // Swings out from the hand, then bobs with the gallop.
                let k = a.carrot;
                let ease = 1.0 - (1.0 - k).powi(3);
                let bob = (a.stride() * 2.0).sin() * 0.05 * run;
                tr.translation = b.translation + Vec3::Y * if a.chariot { 0.0 } else { rider_hop(a) };
                tr.rotation = Quat::from_rotation_x(-(1.0 - ease) * 1.2 + bob);
                tr.scale = Vec3::splat(ease.max(0.01));
            }
            PartKind::CarrotBody => {
                // full bar = a whopping carrot; nearly empty = a nub
                tr.scale = Vec3::splat(0.35 + 0.75 * a.carrot_len.clamp(0.0, 1.0));
            }
            PartKind::CarrotSwing => {
                // Pendulum: the carrot lags behind and swings side to side.
                let sw = (t * 5.3).sin() * 0.22 + (a.phase).sin() * 0.12 * run;
                let lag = 0.15 + 0.25 * run;
                tr.rotation = Quat::from_rotation_z(sw) * Quat::from_rotation_x(lag);
            }
            PartKind::Pupil(k) => {
                tr.translation = b.translation + Vec3::new(0.0, (t * 17.0 + k).sin() * 0.045, (t * 13.0 + k).cos() * 0.045);
            }
        }
    }
}
