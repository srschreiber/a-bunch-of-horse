//! Low-poly horse (+ chunky rider, + Cape Buffalo form) built from scaled unit shapes,
//! and the procedural animation that makes it gallop, fold its legs, fall over, etc.

use std::f32::consts::PI;

use bevy::prelude::*;

use crate::data::{Breed, RiderLook};

#[derive(Resource)]
pub struct ModelAssets {
    pub cube: Handle<Mesh>,
    pub sphere: Handle<Mesh>,
    pub cone: Handle<Mesh>,
    pub cyl: Handle<Mesh>,
    /// Unit capsule: radius 0.5, total height 2 (scale y by height/2).
    pub capsule: Handle<Mesh>,
    pub rock: Handle<Mesh>,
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
        }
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
    /// Spur kick: 1 at the jab, decays to 0.
    pub spur: f32,
    /// 0..1: carrot-on-a-stick held out (Shift boost).
    pub carrot: f32,
    /// 0..1: Mule Curse (swaps the body for a donkey).
    pub mule: f32,
    /// Sponsor Deal level (0 = no logos).
    pub sponsor: u8,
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
    pub boosting: bool,
    pub bumped: bool,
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
    /// Sponsor logo patch; shown once the Sponsor Deal reaches this level.
    Sponsor(u8),
    Leg { off: f32, front: bool },
    Tail,
    Rider,
    /// The second rider, on a horse with room for one.
    Passenger,
    Flame,
    Nitro,
    /// Fishing pole with a carrot (Shift boost), from the rider's left hand.
    Carrot,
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
fn vary_coat(breed: Breed, coat: Color, mane: Color) -> (Color, Color) {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let plain = matches!(breed, Breed::Thoroughbred | Breed::Mustang | Breed::Clydesdale | Breed::MiniHorse | Breed::Long);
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
    let jitter = |c: Hsla, rng: &mut rand::rngs::ThreadRng| Hsla::new((c.hue + rng.gen_range(-14.0..14.0)).rem_euclid(360.0), (c.saturation * rng.gen_range(0.75..1.25)).clamp(0.0, 1.0), (c.lightness * rng.gen_range(0.72..1.28)).clamp(0.03, 0.95), 1.0);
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
    let (coat_c, mane_c) = vary_coat(breed, info.coat, info.mane);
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
                .insert(crate::real::WantsReal { breed, coat: coat_c, mane: mane_c, species: None })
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

            // ---------------- sponsor patches: "BIG AL'S FEED & SEED" (a horseshoe on a yellow shield)
            {
                let patch_bg = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.82, 0.12), perceptual_roughness: 0.5, ..default() });
                let patch_red = mats.add(StandardMaterial { base_color: Color::srgb(0.75, 0.08, 0.06), perceptual_roughness: 0.5, ..default() });
                let patch_ink = mats.add(StandardMaterial { base_color: Color::srgb(0.08, 0.05, 0.04), perceptual_roughness: 0.6, ..default() });
                // (pivot position, rotation, min level): both flanks, then the rump at level 3+
                for (pos, rot, lvl) in [
                    (Vec3::new(0.66, 1.78, -0.25), Quat::from_rotation_y(PI / 2.0), 1u8),
                    (Vec3::new(-0.66, 1.78, -0.25), Quat::from_rotation_y(-PI / 2.0), 1),
                    (Vec3::new(0.0, 1.95, -1.22 - long), Quat::from_rotation_y(PI) * Quat::from_rotation_x(-0.25), 3),
                ] {
                    b.pivot(m, PartKind::Sponsor(lvl), Transform::from_translation(pos).with_rotation(rot)).insert(Visibility::Hidden).with_children(|s| {
                        // local +Z faces out of the horse; the patch lies in local XY
                        s.spawn((Mesh3d(a.cube.clone()), MeshMaterial3d(patch_red.clone()), Transform::from_scale(Vec3::new(0.78, 0.5, 0.02))));
                        s.spawn((Mesh3d(a.cube.clone()), MeshMaterial3d(patch_bg.clone()), Transform::from_xyz(0.0, 0.0, 0.012).with_scale(Vec3::new(0.7, 0.42, 0.02))));
                        // horseshoe: two legs and a rounded top
                        for x in [-0.09f32, 0.09] {
                            s.spawn((Mesh3d(a.cube.clone()), MeshMaterial3d(patch_red.clone()), Transform::from_xyz(x, -0.02, 0.025).with_scale(Vec3::new(0.05, 0.2, 0.02))));
                        }
                        s.spawn((Mesh3d(a.cyl.clone()), MeshMaterial3d(patch_red.clone()), Transform::from_xyz(0.0, 0.08, 0.025).with_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(0.23, 0.02, 0.12))));
                        s.spawn((Mesh3d(a.cyl.clone()), MeshMaterial3d(patch_bg.clone()), Transform::from_xyz(0.0, 0.06, 0.03).with_rotation(Quat::from_rotation_x(PI / 2.0)).with_scale(Vec3::new(0.13, 0.02, 0.07))));
                        // "text" bars either side of the shoe
                        for (x, w) in [(-0.24f32, 0.14f32), (0.24, 0.14)] {
                            for (k, y) in [0.08f32, 0.0, -0.08].iter().enumerate() {
                                let ww = if k == 1 { w * 0.7 } else { w };
                                s.spawn((Mesh3d(a.cube.clone()), MeshMaterial3d(patch_ink.clone()), Transform::from_xyz(x, *y, 0.025).with_scale(Vec3::new(ww, 0.035, 0.02))));
                            }
                        }
                    });
                }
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
                let wood = mat(mats, Color::srgb(0.42, 0.26, 0.12));
                let line = mat(mats, Color::srgb(0.9, 0.9, 0.85));
                let carrot = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.45, 0.05), emissive: LinearRgba::rgb(0.6, 0.15, 0.0), perceptual_roughness: 0.5, ..default() });
                let leaf = mat(mats, Color::srgb(0.2, 0.65, 0.15));
                let hand = Vec3::new(0.32, 3.05, 0.85);
                let tip = Vec3::new(0.12, 4.15, 4.35);
                let dir = (tip - hand).normalize();
                let len = (tip - hand).length();
                b.pivot(m, PartKind::Carrot, Transform::from_translation(hand)).insert(Visibility::Hidden).with_children(|p| {
                    p.spawn((Mesh3d(a.cyl.clone()), MeshMaterial3d(wood.clone()), Transform::from_translation(dir * len * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir)).with_scale(Vec3::new(0.06, len, 0.06))));
                    // reel near the hand
                    p.spawn((Mesh3d(a.cyl.clone()), MeshMaterial3d(line.clone()), Transform::from_translation(dir * 0.35 + Vec3::X * 0.06).with_rotation(Quat::from_rotation_z(PI / 2.0)).with_scale(Vec3::new(0.18, 0.06, 0.18))));
                    b.pivot(p, PartKind::CarrotSwing, Transform::from_translation(tip - hand)).with_children(|s| {
                        s.spawn((Mesh3d(a.cyl.clone()), MeshMaterial3d(line.clone()), Transform::from_xyz(0.0, -0.55, 0.0).with_scale(Vec3::new(0.015, 1.1, 0.015))));
                        // the carrot, point down, hanging from its leafy top: it gets shorter as you boost
                        b.pivot(s, PartKind::CarrotBody, Transform::from_xyz(0.0, -1.08, 0.0)).with_children(|cb| {
                            cb.spawn((Mesh3d(a.cone.clone()), MeshMaterial3d(carrot.clone()), Transform::from_xyz(0.0, -0.5, 0.0).with_rotation(Quat::from_rotation_x(PI)).with_scale(Vec3::new(0.24, 1.0, 0.24))));
                        });
                        for k in 0..3 {
                            let ang = k as f32 * 2.1;
                            s.spawn((Mesh3d(a.cone.clone()), MeshMaterial3d(leaf.clone()), Transform::from_xyz(ang.cos() * 0.05, -0.98, ang.sin() * 0.05).with_rotation(Quat::from_rotation_z(ang.cos() * 0.35) * Quat::from_rotation_x(ang.sin() * 0.35)).with_scale(Vec3::new(0.07, 0.32, 0.07))));
                        }
                    });
                });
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
                    .insert(crate::real::WantsRider { look: mate, spur: spur_size, passenger: true })
                    .with_children(|r| {
                        b.ball(r, &shirt_m, tf(0.0, 0.8, 0.1, 0.8, 1.2, 0.75));
                        b.ball(r, &skin, tf(0.0, 1.5, 0.0, 0.48, 0.48, 0.48));
                    });
            }

            // ---------------- the rider (large, proud)
            let w = 1.0f32;
            b.pivot(m, PartKind::Rider, Transform::from_xyz(0.0, 2.15, -0.15)).insert(crate::real::WantsRider { look: *look, spur: spur_size, passenger: false }).with_children(|r| {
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
            PartKind::Model => {
                let bob = a.phase.sin().abs() * 0.22 * run * (1.0 - a.fold);
                let pitch = a.phase.cos() * 0.07 * run * (1.0 - a.fold) - 0.12 * a.fold;
                let buzz = a.fold * (t * 45.0).sin() * 0.05;
                let y = bob - 0.75 * a.fold * (1.0 - a.buffalo) + buzz + 2.2 * a.fall + a.air + a.hop;
                tr.translation = b.translation + Vec3::Y * y;
                let jump_pitch = if a.air > a.deck && a.wings < 0.5 { -0.25 * ((a.air - a.deck) / 1.9).min(1.0) } else { 0.0 };
                tr.rotation = Quat::from_rotation_z(a.fall * PI + a.lean * (1.0 - a.fall)) * Quat::from_rotation_x(pitch + jump_pitch - a.surge * (1.0 - a.fall));
                if a.rear > 0.0 {
                    // rear up around the hind hooves
                    let pivot = Vec3::new(0.0, 0.0, -1.5 - a.long);
                    let r = Quat::from_rotation_x(-0.95 * a.rear / (1.0 + 0.3 * a.long));
                    tr.translation += pivot - r * pivot;
                    tr.rotation = r * tr.rotation;
                }
                tr.scale = Vec3::new(1.0 + 0.5 * a.squash, 1.0 - a.squash, 1.0 + 0.5 * a.squash) * (1.0 + 0.45 * a.buffalo);
            }
            PartKind::HorseGroup => {
                *vis = if a.buffalo < 0.5 && a.mule < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
            }
            PartKind::Sponsor(lvl) => {
                *vis = if a.sponsor >= lvl && a.buffalo < 0.5 && a.mule < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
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
            PartKind::Carrot => {
                *vis = if a.carrot > 0.02 && a.fall < 0.5 { Visibility::Inherited } else { Visibility::Hidden };
                // Swings out from the hand, then bobs with the gallop.
                let k = a.carrot;
                let ease = 1.0 - (1.0 - k).powi(3);
                let bob = (a.phase * 2.0).sin() * 0.05 * run;
                tr.translation = b.translation;
                tr.rotation = Quat::from_rotation_x(-(1.0 - ease) * 1.2 + bob);
                tr.scale = Vec3::splat(ease.max(0.01));
            }
            PartKind::CarrotBody => {
                // full bar = a whopping carrot; nearly empty = a nub
                let len = 0.12 + 1.1 * a.carrot_len.clamp(0.0, 1.0);
                let girth = 0.85 + 0.3 * a.carrot_len.clamp(0.0, 1.0);
                tr.scale = Vec3::new(girth, len, girth);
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
