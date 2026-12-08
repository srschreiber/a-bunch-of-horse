//! Real rigged + animated animal models under the (still procedural, still large) rider.
//!
//! Models: "Horse", "Donkey" and "Stag" by Quaternius, CC0 / public domain, from poly.pizza
//! (Ultimate Animated Animal Pack). Files live in assets/models/. Breeds recolour the horse.
//!
//! The procedural body built in model.rs stays as the fallback: when a real model is available for the
//! breed, its scene is spawned under the HorseGroup pivot and the procedural shapes there are hidden
//!
//! The rider is Quaternius' "Man" (CC0, poly.pizza), recoloured per RiderLook and dressed with procedural
//! hats / moustaches / bandana / flintlock attached to its bones, posed into a riding seat on top of the
//! "Man_Sitting" clip.

use std::time::Duration;

use bevy::gltf::{Gltf, GltfAssetLabel, GltfMaterialName};
use bevy::math::Affine3A;
use bevy::prelude::*;

use crate::data::{Breed, RiderLook, BODY_HOBBIT, BODY_HOTDOG};
use crate::model::{rider_hop, whip_arm, HorseAnim, ModelAssets, Part};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Species {
    Horse,
    Donkey,
    Stag,
    /// Cape Buffalo form (Quaternius "Bull", recoloured).
    Bull,
    /// Road cows (Quaternius "Cow").
    Cow,
    /// Seahorse breed ("Seahorse" by Poly by Google, CC-BY 3.0, via poly.pizza). Not rigged: it hops.
    Seahorse,
    /// Moose form: the stag, bigger and darker, with pale antlers.
    Moose,
    /// Quaternius dinosaurs and animals (CC0, poly.pizza): T-Rex form, and the Horse (raptor),
    /// Tricera-Hoss, Alpaca and Good Boy (Shiba Inu) breeds.
    TRex,
    Raptor,
    Triceratops,
    Alpaca,
    Shiba,
    /// Rhino form: the bull, grey and squat, with nose horns instead.
    Rhino,
    /// The horse, with more neck (hair.rs).
    Giraffe,
    /// The horse, with more horse.
    Long,
}

impl Species {
    /// Cut from the horse model: breed colours, markings and hair.
    pub fn horsey(self) -> bool {
        matches!(self, Species::Horse | Species::Giraffe | Species::Long)
    }
}

const N_SPECIES: usize = 15;

const FILES: [&str; N_SPECIES] = [
    "models/horse.glb", "models/donkey.glb", "models/stag.glb", "models/bull.glb", "models/cow.glb", "models/seahorse.glb", "models/stag.glb",
    "models/trex.glb", "models/raptor.glb", "models/triceratops.glb", "models/alpaca.glb", "models/shiba.glb", "models/bull.glb",
    "models/horse.glb", "models/horse.glb",
];
/// Clip order in each animation graph.
const CLIPS: [&str; 7] = ["Idle", "Walk", "Gallop", "Gallop_Jump", "Attack_Kick", "Death", "Eating"];
const EATING: usize = 6;
const IDLE: usize = 0;
const WALK: usize = 1;
const GALLOP: usize = 2;
const JUMP: usize = 3;
const KICK: usize = 4;
const DEATH: usize = 5;

/// Uniform scale and offset that fit the models to the rig the rider was built for.
const FIT_SCALE: f32 = 0.75;
const FIT_OFFSET: Vec3 = Vec3::new(0.0, 0.0, -0.45);

fn species_for(b: Breed) -> Species {
    match b {
        Breed::Donkey => Species::Donkey,
        Breed::Deer => Species::Stag,
        Breed::Seahorse => Species::Seahorse,
        Breed::Raptor => Species::Raptor,
        Breed::Triceratops => Species::Triceratops,
        Breed::Alpaca => Species::Alpaca,
        Breed::Shiba => Species::Shiba,
        Breed::Giraffe => Species::Giraffe,
        Breed::Long => Species::Long,
        Breed::Bull => Species::Bull,
        _ => Species::Horse,
    }
}

#[derive(Resource)]
pub struct RealModels {
    gltf: [Handle<Gltf>; N_SPECIES],
    scenes: [Handle<WorldAsset>; N_SPECIES],
    graphs: [Option<(Handle<AnimationGraph>, Vec<AnimationNodeIndex>)>; N_SPECIES],
    rider_gltf: Handle<Gltf>,
    rider_scene: Handle<WorldAsset>,
    rider_graph: Option<(Handle<AnimationGraph>, AnimationNodeIndex)>,
    /// Cowgirl: Quaternius' "Woman" (CC0, poly.pizza), same rig as the Man.
    rider_f_gltf: Handle<Gltf>,
    rider_f_scene: Handle<WorldAsset>,
    rider_f_graph: Option<(Handle<AnimationGraph>, AnimationNodeIndex)>,
    torus: Handle<Mesh>,
    /// For the skateboard horse's boards.
    cube: Handle<Mesh>,
    wheel: Handle<Mesh>,
    board_deck: Handle<StandardMaterial>,
    board_grip: Handle<StandardMaterial>,
    board_wheel: Handle<StandardMaterial>,
    board_truck: Handle<StandardMaterial>,
}

impl RealModels {
    pub fn horse(&self) -> &Handle<Gltf> {
        &self.gltf[Species::Horse as usize]
    }
}

impl FromWorld for RealModels {
    fn from_world(world: &mut World) -> Self {
        let torus = world.resource_mut::<Assets<Mesh>>().add(Torus::new(0.42, 0.5));
        let (cube, wheel) = {
            let mut m = world.resource_mut::<Assets<Mesh>>();
            (m.add(Cuboid::new(1.0, 1.0, 1.0)), m.add(Cylinder::new(1.0, 1.0)))
        };
        let [board_deck, board_grip, board_wheel, board_truck] = {
            let mut m = world.resource_mut::<Assets<StandardMaterial>>();
            [(Color::srgb(0.75, 0.2, 0.12), 0.6, 0.0), (Color::srgb(0.06, 0.06, 0.06), 0.95, 0.0), (Color::srgb(1.0, 0.85, 0.2), 0.4, 0.0), (Color::srgb(0.7, 0.7, 0.72), 0.3, 0.9)]
                .map(|(c, r, metal)| m.add(StandardMaterial { base_color: c, perceptual_roughness: r, metallic: metal, ..default() }))
        };
        let server = world.resource::<AssetServer>();
        RealModels {
            gltf: FILES.map(|f| server.load(f)),
            scenes: FILES.map(|f| server.load(GltfAssetLabel::Scene(0).from_asset(f))),
            graphs: Default::default(),
            rider_gltf: server.load(RIDER_FILE),
            rider_scene: server.load(GltfAssetLabel::Scene(0).from_asset(RIDER_FILE)),
            rider_graph: None,
            rider_f_gltf: server.load(RIDER_F_FILE),
            rider_f_scene: server.load(GltfAssetLabel::Scene(0).from_asset(RIDER_F_FILE)),
            rider_f_graph: None,
            torus,
            cube,
            wheel,
            board_deck,
            board_grip,
            board_wheel,
            board_truck,
        }
    }
}

/// Put on the HorseGroup pivot by model.rs: "give this horse a real body if we have one".
#[derive(Component)]
pub struct WantsReal {
    pub breed: Breed,
    pub coat: Color,
    pub mane: Color,
    /// Override the breed's species (buffalo form, road cows).
    pub species: Option<Species>,
}

/// On the spawned scene root.
#[derive(Component)]
pub struct RealBody {
    pub root: Entity,
    pub breed: Breed,
    pub species: Species,
    coat: Color,
    mane: Color,
}

/// On the scene's AnimationPlayer entity.
#[derive(Component)]
struct RealPlayer {
    root: Entity,
    species: Species,
    current: usize,
}

pub struct RealModelsPlugin;

impl Plugin for RealModelsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RealModels>()
            .init_resource::<crate::costume::Costume>()
            .add_systems(Update, crate::costume::sew)
            // PostUpdate: after menus/race despawn horses this frame, so we never attach to a dead entity.
            .add_systems(PostUpdate, (build_graphs, attach_real, attach_rider, hook_players, recolor, tag_bones, dress_rider, drive_anims).chain().before(bevy::app::AnimationSystems))
            .add_systems(PostUpdate, (reveal_static, hop_seahorses).chain().after(attach_real).before(bevy::transform::TransformSystems::Propagate))
            .add_systems(Update, (lace_up, show_sneakers, fit_blinders, (show_blinders, gild), saw_off, find_necks))
            .add_systems(PostUpdate, (turn_heads, pose_rider, (tag_stumps, shrink_stumps).chain()).after(bevy::app::AnimationSystems).before(bevy::transform::TransformSystems::Propagate));
    }
}

/// Once each glTF has loaded, build its animation graph from the clips we use.
fn build_graphs(mut rm: ResMut<RealModels>, gltfs: Res<Assets<Gltf>>, mut graphs: ResMut<Assets<AnimationGraph>>) {
    for i in 0..N_SPECIES {
        if rm.graphs[i].is_some() {
            continue;
        }
        let Some(g) = gltfs.get(&rm.gltf[i]) else { continue };
        let clips: Vec<Handle<AnimationClip>> = CLIPS
            .iter()
            .map(|n| {
                    // the animal pack uses our names; the dinosaurs are "Armature|TRex_Run" etc.
                    let alias = match *n { "Gallop" => "Run", "Gallop_Jump" => "Jump", "Attack_Kick" => "Attack", "Eating" => "Idle", other => other };
                    g.named_animations
                        .get(*n)
                        .cloned()
                        .or_else(|| g.named_animations.get(format!("AnimalArmature|{n}").as_str()).cloned())
                        .or_else(|| (*n == "Attack_Kick").then(|| g.named_animations.get("Attack").cloned()).flatten())
                        .or_else(|| g.named_animations.iter().find(|(k, _)| k.ends_with(&format!("_{alias}"))).map(|(_, h)| h.clone()))
                        .unwrap_or_default()
                })
            .collect();
        let (graph, nodes) = AnimationGraph::from_clips(clips);
        rm.graphs[i] = Some((graphs.add(graph), nodes));
    }
    if rm.rider_graph.is_none() {
        if let Some(g) = gltfs.get(&rm.rider_gltf) {
            let clip = g.named_animations.get(RIDER_CLIP).cloned().unwrap_or_default();
            let (graph, node) = AnimationGraph::from_clip(clip);
            rm.rider_graph = Some((graphs.add(graph), node));
        }
    }
    if rm.rider_f_graph.is_none() {
        if let Some(g) = gltfs.get(&rm.rider_f_gltf) {
            let clip = g.named_animations.get(RIDER_F_CLIP).cloned().unwrap_or_default();
            let (graph, node) = AnimationGraph::from_clip(clip);
            rm.rider_f_graph = Some((graphs.add(graph), node));
        }
    }
}

fn attach_real(
    mut commands: Commands,
    rm: Res<RealModels>,
    wants: Query<(Entity, &WantsReal, &Part, Option<&Children>)>,
) {
    for (e, w, part, kids) in &wants {
        let sp = w.species.unwrap_or(species_for(w.breed));
        let i = sp as usize;
        if rm.graphs[i].is_none() {
            continue; // still loading: keep the procedural horse for now
        }
        // Hide the whole procedural horse body.
        let _ = kids; // the procedural body stays visible until the real scene is in (hook_players)
        let Ok(mut ec) = commands.get_entity(e) else { continue };
        ec.remove::<WantsReal>().with_children(|c| {
            let tf = match sp {
                Species::Bull if w.breed == Breed::Bull => Transform::from_xyz(0.0, 0.0, -0.25).with_scale(Vec3::splat(0.58)),
                Species::Bull => Transform::from_xyz(0.0, 0.0, -0.2).with_scale(Vec3::splat(0.68)),
                Species::Rhino => Transform::from_xyz(0.0, 0.0, -0.2).with_scale(Vec3::new(0.8, 0.62, 0.7)),
                Species::Cow => Transform::from_scale(Vec3::splat(0.8)),
                // a moose is a stag that ate the other stags
                // the new animals, fitted so they stand about horse-sized under the rider
                Species::Triceratops => Transform::from_translation(FIT_OFFSET).with_scale(Vec3::splat(FIT_SCALE * 0.38)),
                Species::TRex => Transform::from_translation(FIT_OFFSET).with_scale(Vec3::splat(FIT_SCALE * 0.3)),
                Species::Raptor => Transform::from_translation(FIT_OFFSET).with_scale(Vec3::splat(FIT_SCALE * 0.75)),
                Species::Shiba => Transform::from_translation(FIT_OFFSET).with_scale(Vec3::splat(FIT_SCALE * 1.3)),
                Species::Moose => Transform::from_translation(FIT_OFFSET * 1.2).with_scale(Vec3::new(FIT_SCALE * 1.15, FIT_SCALE * 1.3, FIT_SCALE * 1.2)),
                Species::Seahorse => seahorse_fit(),
                // the extra goes out the back
                Species::Long => Transform::from_translation(FIT_OFFSET - Vec3::Z * crate::hair::LONG).with_scale(Vec3::splat(FIT_SCALE)),
                // stubby: the rider's boots nearly touch the ground
                // no legs: down on the boards
                _ if w.breed == Breed::Skater => Transform::from_translation(FIT_OFFSET - Vec3::Y * crate::model::SKATER_DROP).with_scale(Vec3::splat(FIT_SCALE)),
                _ if w.breed == Breed::MiniHorse => Transform::from_translation(FIT_OFFSET).with_scale(FIT_SCALE * Vec3::new(1.0, 0.64, 0.88)),
                _ => Transform::from_translation(FIT_OFFSET).with_scale(Vec3::splat(FIT_SCALE)),
            };
            let mut body = c.spawn((WorldAssetRoot(rm.scenes[i].clone()), tf, RealBody { root: part.root, breed: w.breed, species: sp, coat: w.coat, mane: w.mane }));
            if w.breed == Breed::Skater {
                // (under the body itself: the old procedural parts get hidden)
                let inv = tf.compute_affine().inverse();
                body.with_children(|b| skateboards(b, &rm, inv));
            }
            if sp == Species::Seahorse {
                body.insert(Hopper { base: tf, phase: rand::random::<f32>() * 6.28, shown: false });
            }
        });
    }
}

// ------------------------------------------------------------ seahorse (static mesh, hops)

/// Model is 6 units tall, standing on y≈2.96. Scaled so the rider sits on its back.
const SEA_SCALE: f32 = 0.56;
/// Faces +Z already; pushed forward so the head is in front of the rider and he sits on its back.
const SEA_YAW: f32 = 0.0;
const SEA_OFFSET: Vec3 = Vec3::new(0.0, -2.96 * SEA_SCALE, 1.5);

fn seahorse_fit() -> Transform {
    Transform::from_translation(SEA_OFFSET).with_rotation(Quat::from_rotation_y(SEA_YAW)).with_scale(Vec3::splat(SEA_SCALE))
}

/// A seahorse body: no skeleton, so it pogo-hops on its tail instead of galloping.
#[derive(Component)]
struct Hopper {
    base: Transform,
    phase: f32,
    shown: bool,
}

/// Unrigged models never get an AnimationPlayer, so hide the procedural stand-in once the scene is in.
fn reveal_static(
    mut commands: Commands,
    mut hoppers: Query<(Entity, &mut Hopper, &ChildOf, Option<&Children>)>,
    children: Query<&Children>,
) {
    for (e, mut h, parent, kids) in &mut hoppers {
        if h.shown || kids.map_or(true, |k| k.is_empty()) {
            continue;
        }
        h.shown = true;
        if let Ok(sibs) = children.get(parent.parent()) {
            for s in sibs.iter().filter(|s| *s != e) {
                if let Ok(mut ec) = commands.get_entity(s) {
                    ec.try_insert(Visibility::Hidden);
                }
            }
        }
    }
}

fn hop_seahorses(time: Res<Time>, roots: Query<&HorseAnim>, mut q: Query<(&RealBody, &mut Hopper, &mut Transform)>) {
    let dt = time.delta_secs();
    for (body, mut h, mut tf) in &mut q {
        let Ok(a) = roots.get(body.root) else { continue };
        let base = h.base;
        if a.dead || a.fall > 0.3 {
            // keels over sideways, fins up
            let k = a.fall.clamp(0.0, 1.0).max(if a.dead { 1.0 } else { 0.0 });
            tf.translation = base.translation + Vec3::new(0.0, -0.3 * k, 0.0);
            tf.rotation = Quat::from_rotation_z(1.45 * k) * base.rotation;
            continue;
        }
        let run = (a.speed / 30.0).clamp(0.0, 1.0);
        h.phase += dt * (2.2 + a.speed * 0.32);
        let s = h.phase.sin();
        // pogo bounce: sharp contact at the bottom, floaty at the top
        let hop = s.abs().powf(0.7) * (0.06 + 0.42 * run);
        // squash on landing, stretch in the air
        let squash = 1.0 + (s.abs() - 0.5) * 0.12 * (0.3 + run);
        // lean into the run, rock fore/aft with each hop, a little side wiggle
        let lean = -0.35 * run + 0.12 * (h.phase * 2.0).cos() * (0.3 + run);
        let wiggle = 0.08 * (h.phase * 0.5).sin();
        tf.translation = base.translation + Vec3::Y * hop;
        tf.rotation = Quat::from_rotation_x(lean) * Quat::from_rotation_z(wiggle) * base.rotation;
        tf.scale = base.scale * Vec3::new(1.0 / squash.sqrt(), squash, 1.0 / squash.sqrt());
    }
}

/// The skateboard horse's legs: shrunk to nothing every frame, after the gallop has posed them.
#[derive(Component)]
struct Stump;
#[derive(Component)]
struct StumpChecked;

fn tag_stumps(mut commands: Commands, skins: Query<(Entity, &bevy::mesh::skinning::SkinnedMesh), Without<StumpChecked>>, names: Query<&Name>, parents: Query<&ChildOf>, bodies: Query<&RealBody>) {
    for (e, sk) in &skins {
        let Some(body) = find_body(e, &parents, &bodies) else { continue };
        commands.entity(e).try_insert(StumpChecked);
        if body.breed != Breed::Skater {
            continue;
        }
        for j in &sk.joints {
            if names.get(*j).is_ok_and(|n| n.contains("Leg") || n.starts_with("FF") || n.starts_with("PoleTarget")) {
                commands.entity(*j).try_insert(Stump);
            }
        }
    }
}

fn shrink_stumps(mut q: Query<&mut Transform, With<Stump>>) {
    for mut tr in &mut q {
        tr.scale = Vec3::splat(0.02);
    }
}

/// Two skateboards, front and back, under a horse with no legs (horse space: +Z forward, ground at 0).
fn skateboards(c: &mut ChildSpawnerCommands, rm: &RealModels, inv: bevy::math::Affine3A) {
    let (deck, grip, wheel, truck) = (rm.board_deck.clone(), rm.board_grip.clone(), rm.board_wheel.clone(), rm.board_truck.clone());
    for z in [0.75f32, -0.95] {
        c.spawn((Transform::from_matrix(Mat4::from(inv) * Mat4::from_translation(Vec3::new(0.0, 0.0, z))), Visibility::default())).with_children(|b| {
            b.spawn((Mesh3d(rm.cube.clone()), MeshMaterial3d(deck.clone()), Transform::from_xyz(0.0, 0.2, 0.0).with_scale(Vec3::new(0.62, 0.05, 1.45))));
            b.spawn((Mesh3d(rm.cube.clone()), MeshMaterial3d(grip.clone()), Transform::from_xyz(0.0, 0.228, 0.0).with_scale(Vec3::new(0.6, 0.01, 1.4))));
            for zz in [-0.5f32, 0.5] {
                b.spawn((Mesh3d(rm.cube.clone()), MeshMaterial3d(truck.clone()), Transform::from_xyz(0.0, 0.14, zz).with_scale(Vec3::new(0.5, 0.05, 0.08))));
                for x in [-0.27f32, 0.27] {
                    b.spawn((Mesh3d(rm.wheel.clone()), MeshMaterial3d(wheel.clone()), Transform::from_xyz(x, 0.08, zz).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)).with_scale(Vec3::new(0.16, 0.08, 0.16))));
                }
            }
        });
    }
}

pub fn find_body<'a>(mut e: Entity, parents: &Query<&ChildOf>, bodies: &'a Query<&RealBody>) -> Option<&'a RealBody> {
    for _ in 0..32 {
        if let Ok(b) = bodies.get(e) {
            return Some(b);
        }
        e = parents.get(e).ok()?.parent();
    }
    None
}

fn hook_players(
    mut commands: Commands,
    rm: Res<RealModels>,
    players: Query<Entity, Added<AnimationPlayer>>,
    parents: Query<&ChildOf>,
    bodies: Query<&RealBody>,
    riders: Query<&RiderBody>,
    children: Query<&Children>,
) {
    for p in &players {
        // The real scene has spawned: now hide the procedural stand-in it replaces (its siblings).
        let body = find_up_entity(p, &parents, &riders).or_else(|| find_up_entity(p, &parents, &bodies));
        if let Some(body) = body {
            if let Some(kids) = parents.get(body).ok().and_then(|pv| children.get(pv.parent()).ok()) {
                for k in kids.iter().filter(|k| *k != body) {
                    if let Ok(mut ec) = commands.get_entity(k) {
                        ec.try_insert(Visibility::Hidden);
                    }
                }
            }
        }
        if let Some(r) = find_up(p, &parents, &riders) {
            let rg = if r.look.body == 1 { &rm.rider_f_graph } else { &rm.rider_graph };
            let Some((graph, node)) = rg else { continue };
            let mut player = AnimationPlayer::default();
            player.play(*node).repeat();
            if let Ok(mut ec) = commands.get_entity(p) {
                ec.try_insert((AnimationGraphHandle(graph.clone()), player));
            }
            continue;
        }
        let Some(body) = find_body(p, &parents, &bodies) else { continue };
        let Some((graph, _)) = &rm.graphs[body.species as usize] else { continue };
        let Ok(mut ec) = commands.get_entity(p) else { continue };
        ec.try_insert((
            AnimationGraphHandle(graph.clone()),
            AnimationTransitions::new(),
            RealPlayer { root: body.root, species: body.species, current: usize::MAX },
        ));
    }
}

/// Breeds share the horse model: repaint its coat/mane materials per horse.
fn recolor(
    mut commands: Commands,
    meshes: Query<(Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>, Option<&Mesh3d>), Added<GltfMaterialName>>,
    parents: Query<&ChildOf>,
    bodies: Query<&RealBody>,
    riders: Query<&RiderBody>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut mesh_assets: ResMut<Assets<Mesh>>,
    mut cache: Local<std::collections::HashMap<(AssetId<Mesh>, String), Handle<Mesh>>>,
) {
    // Swap the low-poly mesh for a smoothed, subdivided copy (computed once per source mesh).
    let mut hi_res = |commands: &mut Commands, e: Entity, mesh: Option<&Mesh3d>, levels: u32, dapple: f32, paint: Option<crate::smooth::Paint>, sp: Species| {
        let Some(mesh) = mesh else { return };
        if std::env::var("HORSE_LOWPOLY").is_ok() {
            return;
        }
        let key = (mesh.0.id(), format!("{levels} {dapple} {paint:?} {sp:?}"));
        let h = match cache.get(&key) {
            Some(h) => h.clone(),
            None => {
                let Some(src) = mesh_assets.get(&mesh.0) else { return };
                let before = src.indices().map_or(0, |i| i.len() / 3);
                let Some(mut out) = crate::smooth::refine(src, levels, dapple, paint) else { return };
                crate::hair::tailor(&mut out, sp);
                let after = out.indices().map_or(0, |i| i.len() / 3);
                info!("[horse] refined mesh: {before} -> {after} tris");
                let h = mesh_assets.add(out);
                cache.insert(key, h.clone());
                h
            }
        };
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.try_insert(Mesh3d(h));
        }
    };
    for (e, name, m, mesh) in &meshes {
        if let Some(r) = find_up(e, &parents, &riders) {
            hi_res(&mut commands, e, mesh, 2, 0.0, None, Species::Horse);
            let Some(orig) = mats.get(&m.0).cloned() else { continue };
            let mut new = orig.clone();
            new.perceptual_roughness = 0.8;
            new.reflectance = 0.25;
            let l = r.look;
            match name.0.as_str() {
                "Shirt" | "Pants" | "Skin" | "Hair" | "Eyes" if r.costume.is_some() => new.base_color = r.costume.unwrap().0,
                "Socks" | "Shoes" if r.costume.is_some() => new.base_color = Color::srgb(0.05, 0.04, 0.035),
                "Shirt" => new.base_color = l.shirt_c(),
                "Skin" => {
                    new.base_color = l.skin_c();
                    new.perceptual_roughness = 0.55;
                }
                "Pants" => new.base_color = l.pants_c(),
                "Hair" | "HairBase" | "Eyebrows" => new.base_color = l.hair_c(),
                "Socks" | "Shoes" => new.base_color = Color::srgb(0.22, 0.13, 0.07), // riding boots
                // the cowgirl's jacket follows the shirt colour, a shade darker
                "Jacket" | "LightJacket" => new.base_color = l.shirt_c().mix(&Color::BLACK, 0.25),
                "Eyes" => new.perceptual_roughness = 0.15,
                _ => {}
            }
            if let Ok(mut ec) = commands.get_entity(e) {
                // Skinned-mesh bounds come from the bind pose; don't let them cull the seated rider.
                ec.try_insert((MeshMaterial3d(mats.add(new)), bevy::camera::visibility::NoFrustumCulling));
            }
            continue;
        }
        let Some(body) = find_body(e, &parents, &bodies) else { continue };
        let Some(orig) = mats.get(&m.0).cloned() else { continue };
        let coat_part = matches!(name.0.as_str(), "Main" | "Main_Light" | "Main_Dark");
        let levels = if body.species == Species::Seahorse { 1 } else { 2 };
        // Horse coats: breed markings painted into vertex colours over a white material.
        let paint = (body.species.horsey() && coat_part).then(|| {
            use crate::smooth::{Paint, Pattern};
            let c = body.coat.to_linear();
            let k = match name.0.as_str() { "Main_Light" => 1.35, "Main_Dark" => 0.6, _ => 1.0 };
            let base = Vec3::new(c.red, c.green, c.blue) * k;
            let white = Vec3::splat(0.82);
            let (pattern, mark) = match body.breed {
                Breed::Zebra => (Pattern::Stripes, Vec3::splat(0.012)),
                Breed::Mustang => (Pattern::Pinto, white),
                Breed::Clydesdale => (Pattern::Socks { tall: true, blaze: true, hind_only: false }, white),
                Breed::Thoroughbred => (Pattern::Socks { tall: false, blaze: false, hind_only: true }, white),
                Breed::MiniHorse => {
                    // white, with patches to match its hair
                    let m = body.mane.to_linear();
                    (Pattern::Pinto, Vec3::new(m.red, m.green, m.blue))
                },
                Breed::Giraffe => (Pattern::Giraffe, Vec3::new(0.72, 0.5, 0.25)),
                Breed::Long => (Pattern::Socks { tall: false, blaze: true, hind_only: false }, white),
                _ => (Pattern::Plain, base),
            };
            Paint { base, mark, pattern }
        });
        // (hair.rs does the hair)
        if !(body.species.horsey() && name.0 == "Hair") {
            hi_res(&mut commands, e, mesh, levels, if coat_part { 0.08 } else { 0.0 }, paint, body.species);
        }
        let mut new = orig.clone();
        // Fur, not plastic: rough, with a faint groomed sheen on the coat.
        new.perceptual_roughness = 0.62;
        new.reflectance = 0.3;
        if coat_part {
            new.clearcoat = 0.12;
            new.clearcoat_perceptual_roughness = 0.45;
        }
        if body.species.horsey() {
            let c = body.coat.to_linear();
            let shade = |k: f32| Color::LinearRgba(LinearRgba::rgb(c.red * k, c.green * k, c.blue * k));
            match name.0.as_str() {
                "Main" => new.base_color = shade(1.0),
                "Main_Light" => new.base_color = shade(1.35),
                "Main_Dark" => new.base_color = shade(0.6),
                "Muzzle" => new.base_color = shade(0.45),
                "Hair" => {
                    new.base_color = body.mane;
                    new.perceptual_roughness = 0.45;
                    new.cull_mode = None;
                }
                _ => {}
            }
            if paint.is_some() {
                // colour + markings live in the vertex colours
                new.base_color = Color::WHITE;
            }
        }
        if body.species == Species::Bull && body.breed == Breed::Bull {
            match name.0.as_str() {
                "Main" => new.base_color = body.coat,
                "Main_Light" => new.base_color = body.coat.mix(&Color::WHITE, 0.25),
                "Horns" => new.base_color = Color::srgb(0.93, 0.88, 0.75),
                _ => {}
            }
        } else if body.species == Species::Bull {
            // Cape buffalo: near-black hide, pale worn horns.
            match name.0.as_str() {
                "Main" => new.base_color = Color::srgb(0.09, 0.075, 0.065),
                "Main_Light" => new.base_color = Color::srgb(0.16, 0.13, 0.11),
                "Muzzle" => new.base_color = Color::srgb(0.05, 0.045, 0.04),
                "Horns" => new.base_color = Color::srgb(0.42, 0.38, 0.32),
                _ => {}
            }
        }
        if body.species == Species::Rhino {
            match name.0.as_str() {
                "Main" => new.base_color = Color::srgb(0.36, 0.35, 0.34),
                "Main_Light" => new.base_color = Color::srgb(0.45, 0.43, 0.41),
                "Muzzle" => new.base_color = Color::srgb(0.3, 0.28, 0.27),
                "Hooves" => new.base_color = Color::srgb(0.22, 0.21, 0.2),
                // the bull's horns come off
                "Horns" => {
                    new.base_color = Color::NONE;
                    new.alpha_mode = AlphaMode::Mask(0.5);
                }
                _ => {}
            }
        }
        if body.species == Species::Raptor {
            // a warmer, lighter brown than the model ships with (reads as an animal, not a silhouette)
            match name.0.as_str() {
                "Brown" => new.base_color = Color::srgb(0.5, 0.36, 0.22),
                "LightBrown" => new.base_color = Color::srgb(0.78, 0.62, 0.42),
                _ => {}
            }
        }
        if body.species == Species::Moose {
            // dark brown hide, near-black legs and muzzle, bleached antlers
            match name.0.as_str() {
                "Material" => new.base_color = Color::srgb(0.26, 0.16, 0.09),
                "Material.003" => new.base_color = Color::srgb(0.36, 0.26, 0.17),
                "Material.010" | "Material.001" => new.base_color = Color::srgb(0.07, 0.05, 0.04),
                _ => {}
            }
        }
        if body.species == Species::Cow {
            match name.0.as_str() {
                "Main" => new.base_color = Color::srgb(0.93, 0.92, 0.9),
                "Main_Light" => new.base_color = Color::srgb(0.1, 0.09, 0.09),
                _ => {}
            }
        }
        if body.species == Species::Seahorse {
            // wet, glossy fish skin
            new.perceptual_roughness = 0.3;
            new.reflectance = 0.5;
            new.clearcoat = 0.6;
            new.clearcoat_perceptual_roughness = 0.2;
        }
        if name.0.starts_with("Eye_White") {
            new.perceptual_roughness = 0.2;
        }
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.try_insert(MeshMaterial3d(mats.add(new)));
        }
    }
}

fn drive_anims(
    rm: Res<RealModels>,
    roots: Query<&HorseAnim>,
    mut players: Query<(&mut RealPlayer, &mut AnimationPlayer, &mut AnimationTransitions)>,
) {
    for (mut rp, mut player, mut tr) in &mut players {
        let Ok(a) = roots.get(rp.root) else { continue };
        let Some((_, nodes)) = &rm.graphs[rp.species as usize] else { continue };
        let (want, speed, looped) = if a.dead || a.fall > 0.3 {
            (DEATH, 1.2, false)
        } else if a.graze {
            (EATING, 1.0, true)
        } else if a.fall > 0.3 {
            (DEATH, 1.4, false)
        } else if a.kick > 0.1 {
            // quick into it, hold the pose with both legs out, then down
            (KICK, if a.kick > 0.68 { 2.2 } else if a.kick > 0.42 { 0.25 } else { 1.5 }, false)
        } else if a.fold > 0.5 || (a.air - a.deck > 0.15 && a.wings < 0.5) || a.rear > 0.3 {
            (JUMP, 1.6, true)
        } else if a.speed > 12.0 {
            (GALLOP, (a.speed / 32.0).clamp(0.7, 2.4), true)
        } else if a.speed > 1.2 {
            (WALK, (a.speed / 5.0).clamp(0.6, 2.0), true)
        } else {
            (IDLE, 1.0, true)
        };
        let node = nodes[want];
        if rp.current != want {
            rp.current = want;
            let fade = if want == DEATH || want == KICK { 120 } else { 220 };
            let anim = tr.play(&mut player, node, Duration::from_millis(fade));
            if looped {
                anim.repeat();
            }
        }
        if let Some(anim) = player.animation_mut(node) {
            anim.set_speed(speed);
        }
    }
}

// ============================================================ rider

const RIDER_FILE: &str = "models/rider.glb";
const RIDER_CLIP: &str = "HumanArmature|Man_Sitting";
const RIDER_F_FILE: &str = "models/rider_female.glb";
const RIDER_F_CLIP: &str = "HumanArmature|Female_Sitting";
/// Fit of the Man model onto the Rider pivot (tuned by eye against the saddle).
const RIDER_SCALE: f32 = 0.5;
/// Where the rider's hips go, relative to the Rider pivot (the saddle).
const SEAT: Vec3 = Vec3::new(0.0, 0.34, 0.1);
/// The man in the horse costume: big enough to sit on, and where his hips go.
const COSTUME_SCALE: f32 = 0.92;
const RUMP: Vec3 = Vec3::new(0.0, 1.72, -0.95);

/// Whoever's in there isn't the rider.
pub fn costume_look(rider: &RiderLook) -> RiderLook {
    RiderLook { body: 0, skin: rider.skin.wrapping_add(2), hat: 99, face: 0, back: 0, ..*rider }
}
/// The Man model already faces +Z like the horse. Poses are written in the rider's frame (+Z forward,
/// +X left) and converted to the model's frame with this (identity for this model).
fn flip() -> Quat {
    Quat::IDENTITY
}

/// Put on the Rider pivot by model.rs.
#[derive(Component)]
pub struct WantsRider {
    pub look: RiderLook,
    /// Spur size: 1.0 = stock (huge, jagged); upgrades shrink them toward dainty.
    pub spur: f32,
    /// Along for the ride: both hands in the air.
    pub passenger: bool,
    /// Not the rider at all: the man inside the horse (costume colour, mane colour).
    pub costume: Option<(Color, Color)>,
}

/// On the rider's scene root.
#[derive(Component)]
struct RiderBody {
    root: Entity,
    look: RiderLook,
    spur: f32,
    passenger: bool,
    costume: Option<(Color, Color)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum BoneKind {
    Head,
    Hips,
    Torso,
    UpperLeg(f32),
    LowerLeg(f32),
    Foot(f32),
    UpperArm(f32),
    LowerArm(f32),
    PalmR,
    /// The whole man, above the feet (only the costumed one needs turning over).
    Body,
    /// Fingers, closed round something.
    Fist,
}

#[derive(Component)]
struct RiderBone {
    root: Entity,
    scene: Entity,
    kind: BoneKind,
    passenger: bool,
    costume: bool,
    head: f32,
    /// The clip's (static) rotation for this bone, captured once; poses are applied on top of it.
    base: Option<Quat>,
    seen: u8,
    /// Feet are loose bones in this skeleton: where this one sits on its shin.
    on_shin: Option<(Entity, Affine3A)>,
}

#[derive(Component)]
struct Dressed;

/// In the rider's right hand: turned each frame to point where they're aiming.
#[derive(Component)]
struct InHand {
    root: Entity,
    scene: Entity,
}

/// One of the things they might be holding (a weapon number), or the flash at the muzzle.
#[derive(Component)]
struct Held(u8);
const FLASH: u8 = 99;

fn find_up<'a, T: Component>(mut e: Entity, parents: &Query<&ChildOf>, q: &'a Query<&T>) -> Option<&'a T> {
    for _ in 0..40 {
        if let Ok(b) = q.get(e) {
            return Some(b);
        }
        e = parents.get(e).ok()?.parent();
    }
    None
}

fn find_up_entity<T: Component>(mut e: Entity, parents: &Query<&ChildOf>, q: &Query<&T>) -> Option<Entity> {
    for _ in 0..40 {
        if q.get(e).is_ok() {
            return Some(e);
        }
        e = parents.get(e).ok()?.parent();
    }
    None
}

fn attach_rider(mut commands: Commands, rm: Res<RealModels>, wants: Query<(Entity, &WantsRider, &Part, &Children)>) {
    if rm.rider_graph.is_none() || rm.rider_f_graph.is_none() {
        return; // keep the procedural rider until the models have loaded
    }
    for (e, w, part, kids) in &wants {
        let _ = kids; // the procedural body stays visible until the real scene is in (hook_players)
        let Ok(mut ec) = commands.get_entity(e) else { continue };
        ec.remove::<WantsRider>().with_children(|c| {
            c.spawn((
                WorldAssetRoot(if w.look.body == 1 { rm.rider_f_scene.clone() } else { rm.rider_scene.clone() }),
                // (hobbits are smaller)
                Transform::from_translation(SEAT).with_rotation(flip()).with_scale(Vec3::splat(if w.costume.is_some() { COSTUME_SCALE } else if w.look.body == BODY_HOBBIT { RIDER_SCALE * 0.74 } else { RIDER_SCALE })),
                RiderBody { root: part.root, look: w.look.dressed(), spur: w.spur, passenger: w.passenger, costume: w.costume },
            ));
        });
    }
}

fn tag_bones(
    mut commands: Commands,
    names: Query<(Entity, &Name), Added<Name>>,
    parents: Query<&ChildOf>,
    riders: Query<&RiderBody>,
) {
    for (e, n) in &names {
        let kind = match n.as_str() {
            "Head" => BoneKind::Head,
            "Hips" => BoneKind::Hips,
            "Torso" => BoneKind::Torso,
            "UpperLeg.L" => BoneKind::UpperLeg(1.0),
            "UpperLeg.R" => BoneKind::UpperLeg(-1.0),
            "LowerLeg.L" => BoneKind::LowerLeg(1.0),
            "LowerLeg.R" => BoneKind::LowerLeg(-1.0),
            "Foot.L" => BoneKind::Foot(1.0),
            "Foot.R" => BoneKind::Foot(-1.0),
            "UpperArm.L" => BoneKind::UpperArm(1.0),
            "UpperArm.R" => BoneKind::UpperArm(-1.0),
            "LowerArm.L" => BoneKind::LowerArm(1.0),
            "LowerArm.R" => BoneKind::LowerArm(-1.0),
            "Palm.R" => BoneKind::PalmR,
            "Body" => BoneKind::Body,
            "MiddleHand.L" | "MiddleHand.R" | "Fingers.L" | "Fingers.R" => BoneKind::Fist,
            _ => continue,
        };
        let Some(scene) = find_up_entity(e, &parents, &riders) else { continue };
        let Ok(body) = riders.get(scene) else { continue };
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.try_insert(RiderBone { root: body.root, scene, kind, passenger: body.passenger, costume: body.costume.is_some(), head: if body.costume.is_some() { 1.0 } else { body.look.head_size() }, base: None, seen: 0, on_shin: None });
        }
    }
}

/// The bone's transform in its scene root's space, composed from local transforms (valid before propagation).
fn in_scene(e: Entity, scene: Entity, parents: &Query<&ChildOf>, tfs: &Query<&mut Transform>) -> Affine3A {
    let mut acc = Affine3A::IDENTITY;
    let mut cur = e;
    for _ in 0..40 {
        if cur == scene {
            break;
        }
        let Ok(t) = tfs.get(cur) else { break };
        acc = t.compute_affine() * acc;
        let Ok(p) = parents.get(cur) else { break };
        cur = p.parent();
    }
    acc
}

fn parent_rot(e: Entity, scene: Entity, parents: &Query<&ChildOf>, tfs: &Query<&mut Transform>) -> Quat {
    let Ok(p) = parents.get(e) else { return Quat::IDENTITY };
    if p.parent() == scene {
        return Quat::IDENTITY;
    }
    let (_, r, _) = in_scene(p.parent(), scene, parents, tfs).to_scale_rotation_translation();
    r
}

/// Rotate a bone by `r`, expressed in the scene root's axes (+Y up, +Z forward, +X rider's left).
fn rotate_in_scene(e: Entity, scene: Entity, r: Quat, parents: &Query<&ChildOf>, tfs: &mut Query<&mut Transform>) {
    let pr = parent_rot(e, scene, parents, tfs);
    if let Ok(mut t) = tfs.get_mut(e) {
        t.rotation = (pr.inverse() * r * pr) * t.rotation;
    }
}

/// An entity under `bone` whose local frame is upright in scene axes, at `offset` (scene units) from the bone,
/// with `size` scene units per accessory unit.
fn anchor(bone: Entity, scene: Entity, offset: Vec3, size: f32, parents: &Query<&ChildOf>, tfs: &Query<&mut Transform>) -> Transform {
    let b = in_scene(bone, scene, parents, tfs);
    let (_, _, pos) = b.to_scale_rotation_translation();
    let want = Affine3A::from_scale_rotation_translation(Vec3::splat(size), flip(), pos + offset);
    Transform::from_matrix(Mat4::from(b.inverse() * want))
}

#[allow(clippy::too_many_arguments)]
fn dress_rider(
    mut commands: Commands,
    (rm, kit): (Res<RealModels>, Res<crate::costume::Costume>),
    ma: Res<ModelAssets>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    bones: Query<(Entity, &RiderBone), Without<Dressed>>,
    all_bones: Query<(Entity, &RiderBone)>,
    riders: Query<&RiderBody>,
    parents: Query<&ChildOf>,
    tfs: Query<&mut Transform>,
) {
    for (e, bone) in &bones {
        if !matches!(bone.kind, BoneKind::Head | BoneKind::PalmR | BoneKind::LowerLeg(_) | BoneKind::Body | BoneKind::Torso) {
            continue;
        }
        let Ok(body) = riders.get(bone.scene) else { continue };
        // Head size from the skeleton itself, so the hats fit whatever units the model uses.
        let torso = all_bones.iter().find(|(_, b)| b.scene == bone.scene && b.kind == BoneKind::Torso).map(|(t, _)| t);
        let Some(torso) = torso else { continue };
        let head_p = in_scene(match bone.kind {
            BoneKind::Head => e,
            _ => all_bones.iter().find(|(_, b)| b.scene == bone.scene && b.kind == BoneKind::Head).map(|(h, _)| h).unwrap_or(e),
        }, bone.scene, &parents, &tfs).translation;
        let torso_p = in_scene(torso, bone.scene, &parents, &tfs).translation;
        let unit = (head_p - torso_p).length() * 0.62;
        if unit <= 0.0 {
            continue;
        }
        if std::env::var("HORSE_RIDER_DEBUG").is_ok() {
            println!("[horse] rider bones: head {head_p:?} torso {torso_p:?} unit {unit}");
        }
        let l = body.look;
        let m = |mats: &mut Assets<StandardMaterial>, c: Color, rough: f32| mats.add(StandardMaterial { base_color: c, perceptual_roughness: rough, reflectance: 0.3, ..default() });
        let hat = m(&mut mats, l.hat_c(), 0.85);
        let band = m(&mut mats, Color::srgb(0.12, 0.08, 0.05), 0.7);
        let hair = m(&mut mats, l.hair_c(), 0.9);
        let metal = mats.add(StandardMaterial { base_color: Color::srgb(0.25, 0.25, 0.27), metallic: 0.9, perceptual_roughness: 0.35, ..default() });
        let wood = m(&mut mats, Color::srgb(0.4, 0.22, 0.1), 0.6);
        let p = |c: &mut ChildSpawnerCommands, mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, t: Transform| {
            c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), t));
        };
        let t = |x: f32, y: f32, z: f32, sx: f32, sy: f32, sz: f32| Transform::from_xyz(x, y, z).with_scale(Vec3::new(sx, sy, sz));
        let torus = rm.torus.clone();
        match bone.kind {
            BoneKind::LowerLeg(_) | BoneKind::PalmR if body.costume.is_some() => {
                commands.entity(e).insert(Dressed);
            }
            BoneKind::Head | BoneKind::Body if body.costume.is_some() && kit.mask.is_empty() => {}
            BoneKind::Head if body.costume.is_some() => {
                let (coat, mane) = body.costume.unwrap_or_default();
                let mut rubber = |c: Color, rough: f32| mats.add(StandardMaterial { base_color: c, perceptual_roughness: rough, reflectance: 0.45, cull_mode: None, double_sided: true, ..default() });
                // (the model's parts, in order: coat, hair, dark, muzzle, hooves, light, eyes)
                let skins = [coat, mane, coat.mix(&Color::BLACK, 0.35), Color::srgb(0.16, 0.1, 0.08), mane, coat.mix(&Color::WHITE, 0.15), Color::srgb(0.01, 0.01, 0.01), Color::srgb(0.95, 0.95, 0.93)];
                let skins = skins.map(|c| rubber(c, 0.5));
                let hair = rubber(mane, 0.75);
                let a = anchor(e, bone.scene, Vec3::Y * unit * 0.12, unit, &parents, &tfs);
                commands.entity(e).insert(Dressed).with_children(|c| {
                    c.spawn((a, Visibility::default())).with_children(|c| {
                        for (i, mesh) in &kit.mask {
                            p(c, mesh, &skins[(*i).min(7)], Transform::IDENTITY);
                        }
                        p(c, &kit.mane, &hair, Transform::IDENTITY);
                    });
                });
            }
            BoneKind::Body => {
                commands.entity(e).insert(Dressed);
                let Some((_, mane)) = body.costume else { continue };
                let hair = mats.add(StandardMaterial { base_color: mane, perceptual_roughness: 0.75, cull_mode: None, double_sided: true, ..default() });
                // (he's upright here: his back is -Z, and the tail goes on what will be the rear end)
                let a = anchor(e, bone.scene, Vec3::ZERO, unit, &parents, &tfs);
                commands.entity(e).with_children(|c| {
                    c.spawn((a, Visibility::default())).with_children(|c| {
                        p(c, &kit.tail, &hair, Transform::from_xyz(0.0, -0.2, -0.45));
                    });
                });
            }
            BoneKind::Torso if body.costume.is_none() && l.body == BODY_HOTDOG => {
                commands.entity(e).insert(Dressed);
                let a = anchor(e, bone.scene, Vec3::ZERO, unit, &parents, &tfs);
                // (torso space: +Y up, +Z forward; the head sits about 1.6 up)
                    // a person in a hot dog: sausage round them, bun either side, face out the front, mustard down the back
                    let sausage = m(&mut mats, Color::srgb(0.72, 0.26, 0.15), 0.45);
                    let bun = m(&mut mats, Color::srgb(0.93, 0.72, 0.42), 0.8);
                    let mustard = m(&mut mats, Color::srgb(1.0, 0.82, 0.08), 0.35);
                    commands.entity(e).with_children(|c| {
                        c.spawn((a, Visibility::default())).with_children(|c| {
                            p(c, &ma.capsule, &sausage, t(0.0, 0.55, -0.35, 1.75, 2.0, 1.5));
                            for s in [-1.0f32, 1.0] {
                                p(c, &ma.capsule, &bun, t(s * 0.85, 0.3, -0.4, 0.85, 1.65, 1.7).with_rotation(Quat::from_rotation_z(s * 0.05)));
                            }
                            for k in 0..12 {
                                let tilt = if k % 2 == 0 { -1.1 } else { 1.1 };
                                p(c, &ma.capsule, &mustard, t(0.0, -0.9 + k as f32 * 0.27, -1.1, 0.12, 0.22, 0.12).with_rotation(Quat::from_rotation_z(tilt)));
                            }
                        });
                    });
            }
            BoneKind::Torso => {
                commands.entity(e).insert(Dressed);
                if body.costume.is_some() || l.back == 0 {
                    continue;
                }
                let cloth = mats.add(StandardMaterial { base_color: l.bandana_c().unwrap_or(Color::srgb(0.75, 0.02, 0.05)), perceptual_roughness: 0.85, cull_mode: None, double_sided: true, ..default() });
                let white = m(&mut mats, Color::srgb(0.96, 0.96, 0.94), 0.8);
                let green = m(&mut mats, Color::srgb(0.2, 0.42, 0.14), 0.55);
                let red = m(&mut mats, Color::srgb(0.8, 0.06, 0.04), 0.4);
                let a = anchor(e, bone.scene, Vec3::ZERO, unit, &parents, &tfs);
                let q = |x: f32, y: f32, z: f32| Quat::from_euler(EulerRot::XYZ, x, y, z);
                // (between the shoulder blades is about 0, 0.95, -0.42)
                commands.entity(e).with_children(|c| {
                    c.spawn((a, Visibility::default())).with_children(|c| match l.back {
                        1 => p(c, &ma.cape, &cloth, t(0.0, 1.3, -0.42, 0.75, 1.5, 1.6).with_rotation(q(0.75, 0.0, 0.0))),
                        2 => {
                            let r = q(0.0, 0.0, 0.75);
                            p(c, &ma.cyl, &wood, t(-0.35, 0.35, -0.6, 0.95, 0.24, 0.95).with_rotation(q(std::f32::consts::FRAC_PI_2, 0.0, 0.0)));
                            p(c, &ma.cyl, &wood, t(0.1, 0.83, -0.6, 0.72, 0.24, 0.72).with_rotation(q(std::f32::consts::FRAC_PI_2, 0.0, 0.0)));
                            p(c, &ma.cyl, &band, t(-0.02, 0.7, -0.74, 0.28, 0.03, 0.28).with_rotation(q(std::f32::consts::FRAC_PI_2, 0.0, 0.0)));
                            p(c, &ma.cube, &band, t(0.75, 1.5, -0.6, 0.15, 1.5, 0.1).with_rotation(r.inverse()));
                            p(c, &ma.cube, &wood, t(1.3, 2.1, -0.6, 0.24, 0.35, 0.12).with_rotation(r.inverse()));
                        }
                        3 => {
                            for s in [-1.0f32, 1.0] {
                                for k in 0..7 {
                                    let u = k as f32 / 6.0;
                                    p(c, &ma.sphere, &white, t(s * (0.3 + 1.15 * u), 1.35 + 0.45 * (u * 2.6).sin() - 0.5 * u, -0.55 - 0.25 * u, 0.4, 1.35 - 0.6 * u, 0.12).with_rotation(q(0.0, 0.0, s * (0.15 + 0.75 * u))));
                                }
                            }
                        }
                        4 => {
                            for s in [-1.0f32, 1.0] {
                                p(c, &ma.cyl, &metal, t(s * 0.3, 0.8, -0.72, 0.48, 1.1, 0.48));
                                p(c, &ma.sphere, &red, t(s * 0.3, 1.35, -0.72, 0.48, 0.6, 0.48));
                                p(c, &ma.cone, &band, t(s * 0.3, 0.15, -0.72, 0.5, 0.35, 0.5));
                            }
                        }
                        5 => {
                            p(c, &ma.sphere, &green, t(0.0, 0.8, -0.5, 1.45, 1.75, 1.0));
                            for (x, y) in [(0.0f32, 0.8f32), (-0.38, 1.15), (0.38, 1.15), (-0.38, 0.45), (0.38, 0.45)] {
                                p(c, &ma.sphere, &wood, t(x, y, -0.88 + 0.5 * x.abs(), 0.42, 0.42, 0.22));
                            }
                        }
                        _ => {
                            for s in [-1.0f32, 1.0] {
                                let r = q(0.0, 0.0, s * 0.6);
                                p(c, &ma.cube, &band, t(0.0, 0.75, -0.55 - 0.06 * s, 0.14, 1.9, 0.07).with_rotation(r));
                                p(c, &ma.cube, &red, Transform { translation: Vec3::new(0.0, 0.75, -0.55 - 0.06 * s) + r * Vec3::Y * 1.2, rotation: r, scale: Vec3::new(0.11, 0.5, 0.11) });
                                p(c, &ma.cube, &metal, Transform { translation: Vec3::new(0.0, 0.75, -0.55 - 0.06 * s) + r * Vec3::Y * 0.95, rotation: r, scale: Vec3::new(0.34, 0.05, 0.16) });
                            }
                        }
                    });
                });
            }
            BoneKind::Head => {
                // Accessory space: head centre at origin, head ~1 unit tall, +Z = face.
                let a = anchor(e, bone.scene, Vec3::Y * unit * 0.12, unit, &parents, &tfs);
                let red = m(&mut mats, Color::srgb(0.85, 0.05, 0.05), 0.45);
                let white = m(&mut mats, Color::srgb(0.96, 0.96, 0.94), 0.5);
                let shade = m(&mut mats, Color::srgb(0.015, 0.015, 0.02), 0.12);
                let gold = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.75, 0.2), metallic: 1.0, perceptual_roughness: 0.22, ..default() });
                let glow = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.95, 0.6), emissive: LinearRgba::rgb(9.0, 7.5, 2.5), ..default() });
                let bandana = l.bandana_c().map(|c| m(&mut mats, c, 0.9));
                commands.entity(e).insert(Dressed).with_children(|c| {
                    c.spawn((a, Visibility::default())).with_children(|c| {
                        match l.body {
                            // curls
                            BODY_HOBBIT => {
                                for k in 0..22 {
                                    let (u, v) = (k as f32 * 2.4, (k as f32 / 22.0) * 1.3);
                                    let d = Vec3::new(u.sin() * v.sin(), v.cos(), u.cos() * v.sin() - 0.25).normalize();
                                    if d.z > 0.45 && d.y < 0.55 {
                                        continue;
                                    }
                                    p(c, &ma.sphere, &hair, Transform::from_translation(d * 0.5 + Vec3::Y * 0.05).with_scale(Vec3::splat(0.26)));
                                }
                            }
                            _ => {}
                        }
                        match l.hat {
                            0 | 1 => {
                                let tall = if l.hat == 1 { 1.6 } else { 1.0 };
                                let wide = if l.hat == 1 { 1.2 } else { 1.0 };
                                p(c, &ma.cyl, &hat, t(0.0, 0.42 + 0.2 * tall, -0.02, 0.86, 0.4 * tall, 0.94));
                                p(c, &ma.sphere, &hat, t(0.0, 0.42 + 0.4 * tall, -0.02, 0.86, 0.22, 0.94));
                                p(c, &ma.cyl, &band, t(0.0, 0.47, -0.02, 0.88, 0.09, 0.96));
                                p(c, &ma.cyl, &hat, t(0.0, 0.42, 0.0, 1.75 * wide, 0.04, 1.9 * wide));
                            }
                            2 => {
                                p(c, &ma.sphere, &hat, t(0.0, 0.52, 0.0, 0.9, 0.72, 0.98));
                                p(c, &ma.cyl, &band, t(0.0, 0.43, 0.0, 0.92, 0.1, 1.0));
                                p(c, &ma.cyl, &hat, t(0.0, 0.38, 0.0, 1.2, 0.04, 1.3));
                            }
                            3 => {
                                p(c, &ma.cyl, &hat, t(0.0, 0.95, 0.0, 0.82, 1.1, 0.82));
                                p(c, &ma.cyl, &band, t(0.0, 0.52, 0.0, 0.84, 0.16, 0.84));
                                p(c, &ma.cyl, &hat, t(0.0, 0.42, 0.0, 1.3, 0.04, 1.3));
                            }
                            4 => {
                                p(c, &ma.cone, &hat, t(0.0, 0.85, 0.0, 0.85, 0.9, 0.85));
                                p(c, &ma.cyl, &band, t(0.0, 0.5, 0.0, 0.85, 0.12, 0.85));
                                p(c, &ma.cyl, &hat, t(0.0, 0.44, 0.0, 3.4, 0.04, 3.4));
                                p(c, &torus, &hat, t(0.0, 0.5, 0.0, 3.4, 1.0, 3.4));
                            }
                            6 => {
                                let (orange, white) = (m(&mut mats, Color::srgb(1.0, 0.35, 0.03), 0.5), m(&mut mats, Color::srgb(0.96, 0.96, 0.94), 0.5));
                                p(c, &ma.cube, &orange, t(0.0, 0.42, 0.0, 1.25, 0.07, 1.25));
                                p(c, &ma.cone, &orange, t(0.0, 1.15, 0.0, 0.98, 1.45, 0.98));
                                p(c, &ma.cyl, &white, t(0.0, 0.92, 0.0, 0.69, 0.16, 0.69));
                            }
                            7 => {
                                p(c, &ma.sphere, &hat, t(0.0, 0.36, 0.0, 0.96, 0.72, 1.02));
                                p(c, &ma.cyl, &metal, t(0.0, 0.8, 0.0, 0.05, 0.25, 0.05));
                                for r in [0.4f32, 0.4 + std::f32::consts::FRAC_PI_2] {
                                    p(c, &ma.cube, &red, t(0.0, 0.92, 0.0, 1.3, 0.03, 0.14).with_rotation(Quat::from_rotation_y(r)));
                                }
                            }
                            8 => {
                                let bone = m(&mut mats, Color::srgb(0.93, 0.89, 0.76), 0.5);
                                p(c, &ma.sphere, &metal, t(0.0, 0.34, 0.0, 1.02, 0.85, 1.08));
                                p(c, &ma.cyl, &wood, t(0.0, 0.3, 0.0, 1.05, 0.12, 1.1));
                                for s in [-1.0f32, 1.0] {
                                    p(c, &ma.cone, &bone, t(s * 0.62, 0.58, 0.0, 0.24, 0.5, 0.24).with_rotation(Quat::from_rotation_z(-s * 1.05)));
                                    p(c, &ma.cone, &bone, t(s * 0.88, 0.9, 0.0, 0.17, 0.5, 0.17).with_rotation(Quat::from_rotation_z(-s * 0.25)));
                                }
                            }
                            9 => {
                                p(c, &ma.cyl, &gold, t(0.0, 0.5, 0.0, 0.96, 0.26, 1.0));
                                for k in 0..8 {
                                    let w = k as f32 * std::f32::consts::FRAC_PI_4;
                                    p(c, &ma.cone, &gold, t(w.cos() * 0.4, 0.78, w.sin() * 0.42, 0.22, 0.42, 0.22));
                                    p(c, &ma.sphere, &red, t(w.cos() * 0.48, 0.5, w.sin() * 0.5, 0.09, 0.09, 0.09));
                                }
                            }
                            10 => {
                                let white = m(&mut mats, Color::srgb(0.97, 0.97, 0.95), 0.9);
                                p(c, &ma.cyl, &white, t(0.0, 0.62, 0.0, 0.86, 0.55, 0.9));
                                for k in 0..7 {
                                    let w = k as f32 * 0.8976;
                                    p(c, &ma.sphere, &white, t(w.cos() * 0.36, 1.08, w.sin() * 0.36, 0.62, 0.55, 0.62));
                                }
                                p(c, &ma.sphere, &white, t(0.0, 1.2, 0.0, 0.75, 0.6, 0.75));
                            }
                            11 => {
                                p(c, &ma.cyl, &red, t(0.0, 0.72, 0.0, 0.72, 0.6, 0.72));
                                p(c, &ma.cyl, &band, t(0.22, 1.03, 0.0, 0.5, 0.03, 0.03));
                                p(c, &ma.cyl, &gold, t(0.45, 0.85, 0.0, 0.09, 0.36, 0.09));
                            }
                            12 => {
                                p(c, &ma.cyl, &metal, t(0.0, 0.5, 0.0, 1.04, 0.95, 1.08));
                                p(c, &torus, &metal, t(0.0, 0.05, 0.0, 1.12, 0.9, 1.16));
                                p(c, &torus, &band, t(0.0, 0.1, 0.08, 1.2, 0.35, 1.2).with_rotation(Quat::from_rotation_x(1.25)));
                            }
                            13 => {
                                let (a, b) = (m(&mut mats, Color::srgb(0.95, 0.2, 0.6), 0.4), m(&mut mats, Color::srgb(0.2, 0.8, 0.9), 0.4));
                                p(c, &ma.cone, &a, t(0.0, 0.95, 0.0, 0.72, 1.15, 0.72));
                                p(c, &ma.cyl, &b, t(0.0, 0.66, 0.0, 0.57, 0.1, 0.57));
                                p(c, &ma.cyl, &b, t(0.0, 0.96, 0.0, 0.38, 0.1, 0.38));
                                p(c, &ma.sphere, &gold, t(0.0, 1.55, 0.0, 0.24, 0.24, 0.24));
                            }
                            14 => p(c, &torus, &glow, t(0.0, 1.05, -0.05, 0.95, 0.8, 0.95)),
                            15 => {
                                p(c, &ma.cyl, &metal, t(0.0, 0.55, 0.0, 1.05, 0.5, 1.08));
                                p(c, &ma.cube, &band, t(0.95, 0.72, 0.0, 1.0, 0.1, 0.16));
                            }
                            _ => {}
                        }
                        match l.face {
                            1 => {
                                for s in [-1.0f32, 1.0] {
                                    p(c, &ma.sphere, &shade, t(s * 0.17, 0.05, 0.42, 0.32, 0.24, 0.1));
                                    p(c, &ma.cube, &shade, t(s * 0.43, 0.08, 0.2, 0.03, 0.05, 0.55));
                                }
                                p(c, &ma.cube, &shade, t(0.0, 0.09, 0.48, 0.2, 0.05, 0.05));
                            }
                            2 => {
                                p(c, &ma.sphere, &shade, t(0.16, 0.05, 0.39, 0.28, 0.26, 0.12));
                                p(c, &torus, &band, t(0.0, 0.1, 0.0, 0.97, 0.3, 1.03).with_rotation(Quat::from_rotation_z(0.25)));
                            }
                            3 => {
                                p(c, &torus, &gold, t(0.17, 0.05, 0.44, 0.32, 0.32, 0.32).with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)));
                                p(c, &ma.cyl, &gold, t(0.33, -0.22, 0.45, 0.02, 0.45, 0.02));
                            }
                            4 => {
                                let (r, b) = (m(&mut mats, Color::srgb(0.9, 0.05, 0.05), 0.2), m(&mut mats, Color::srgb(0.05, 0.3, 0.95), 0.2));
                                for (s, lens) in [(-1.0f32, &r), (1.0, &b)] {
                                    p(c, &ma.cube, &white, t(s * 0.22, 0.06, 0.47, 0.42, 0.3, 0.05));
                                    p(c, &ma.cube, lens, t(s * 0.22, 0.06, 0.49, 0.32, 0.2, 0.05));
                                    p(c, &ma.cube, &white, t(s * 0.44, 0.1, 0.2, 0.03, 0.06, 0.55));
                                }
                            }
                            5 => p(c, &ma.sphere, &red, t(0.0, -0.06, 0.56, 0.3, 0.3, 0.3)),
                            6 => {
                                let skin = m(&mut mats, l.skin_c(), 0.55);
                                p(c, &ma.sphere, &skin, t(0.0, -0.08, 0.68, 0.26, 0.28, 0.85));
                            }
                            7 => {
                                p(c, &ma.cube, &red, t(0.0, 0.06, 0.4, 0.88, 0.36, 0.2));
                                p(c, &ma.sphere, &gold, t(0.0, 0.06, 0.49, 0.78, 0.28, 0.14));
                                p(c, &torus, &band, t(0.0, 0.06, 0.0, 0.98, 0.8, 1.02));
                            }
                            _ => {}
                        }
                        match l.stache {
                            5 => {
                                for s in [-1.0f32, 1.0] {
                                    p(c, &ma.sphere, &hair, t(s * 0.38, -0.18, 0.16, 0.2, 0.6, 0.42));
                                }
                            }
                            6 => p(c, &ma.cone, &hair, t(0.0, -0.5, 0.36, 0.26, 0.4, 0.2).with_rotation(Quat::from_rotation_x(std::f32::consts::PI))),
                            7 => {
                                p(c, &ma.sphere, &hair, t(0.0, -0.21, 0.44, 0.5, 0.15, 0.16));
                                p(c, &ma.sphere, &hair, t(0.0, -0.45, 0.28, 0.8, 0.6, 0.5));
                                p(c, &ma.cone, &hair, t(0.0, -1.2, 0.42, 0.7, 1.5, 0.35).with_rotation(Quat::from_rotation_x(std::f32::consts::PI)));
                            }

                            1 => {
                                p(c, &ma.sphere, &hair, t(0.0, -0.18, 0.46, 0.34, 0.09, 0.12));
                                for s in [-1.0f32, 1.0] {
                                    p(c, &ma.capsule, &hair, t(s * 0.22, -0.13, 0.43, 0.06, 0.09, 0.06).with_rotation(Quat::from_rotation_z(s * 0.9)));
                                }
                            }
                            2 => p(c, &ma.sphere, &hair, t(0.0, -0.21, 0.44, 0.48, 0.17, 0.16)),
                            3 => {
                                p(c, &ma.sphere, &hair, t(0.0, -0.21, 0.44, 0.46, 0.13, 0.15));
                                p(c, &ma.sphere, &hair, t(0.0, -0.42, 0.26, 0.82, 0.62, 0.55));
                            }
                            4 => p(c, &ma.cube, &hair, t(0.0, -0.18, 0.47, 0.34, 0.07, 0.08)),
                            _ => {}
                        }
                        if let Some(bm) = &bandana {
                            p(c, &ma.cyl, bm, t(0.0, -0.62, -0.02, 0.62, 0.14, 0.62));
                            p(c, &ma.cone, bm, t(0.0, -0.78, 0.26, 0.5, 0.36, 0.22).with_rotation(Quat::from_rotation_x(std::f32::consts::PI - 0.3)));
                        }
                    });
                });
            }
            BoneKind::LowerLeg(side) => {
                // Spur on the heel: find this leg's foot to know where the heel is.
                let foot = all_bones.iter().find(|(_, b)| b.scene == bone.scene && b.kind == BoneKind::Foot(side)).map(|(f, _)| f);
                let Some(foot) = foot else { continue };
                let leg_p = Vec3::from(in_scene(e, bone.scene, &parents, &tfs).translation);
                let foot_p = Vec3::from(in_scene(foot, bone.scene, &parents, &tfs).translation);
                if l.body == BODY_HOBBIT {
                    // no boots: big bare hairy feet
                    let a = anchor(e, bone.scene, foot_p - leg_p, unit, &parents, &tfs);
                    let skin = m(&mut mats, l.skin_c(), 0.7);
                    commands.entity(e).insert(Dressed).with_children(|c| {
                        c.spawn((a, Visibility::default())).with_children(|c| {
                            p(c, &ma.sphere, &skin, t(0.0, -0.05, 0.3, 0.62, 0.34, 1.25));
                            for k in 0..5 {
                                p(c, &ma.sphere, &hair, t((k as f32 - 2.0) * 0.1, 0.1, 0.2 + 0.12 * (k % 2) as f32, 0.2, 0.14, 0.2));
                            }
                        });
                    });
                    continue;
                }
                let k = body.spur.clamp(0.25, 1.0);
                let a = anchor(e, bone.scene, foot_p - leg_p + Vec3::new(0.0, unit * 0.12, -unit * 0.15), unit, &parents, &tfs);
                // Stock spurs: big, black iron, jagged. Upgraded: small, polished, dainty.
                let iron = mats.add(StandardMaterial {
                    base_color: if k > 0.7 { Color::srgb(0.16, 0.15, 0.15) } else { Color::srgb(0.8, 0.8, 0.84) },
                    metallic: 0.9,
                    perceptual_roughness: if k > 0.7 { 0.55 } else { 0.2 },
                    ..default()
                });
                let strap = m(&mut mats, Color::srgb(0.25, 0.14, 0.06), 0.7);
                let boot = m(&mut mats, Color::srgb(0.2, 0.11, 0.05), 0.55);
                // Riding boots up the shin (the model wears shorts; cowboys do not).
                let shin = (leg_p - foot_p) / unit;
                let shin_len = shin.length();
                let shin_dir = shin.normalize_or(Vec3::Y);
                let up = Vec3::new(0.0, -unit * 0.12, unit * 0.15) / unit;
                let spikes = if k > 0.7 { 10 } else if k > 0.45 { 8 } else { 6 };
                commands.entity(e).insert(Dressed).with_children(|c| {
                    c.spawn((a, Visibility::default())).with_children(|c| {
                        let mid = up + shin_dir * shin_len * 0.42;
                        p(c, &ma.capsule, &boot, Transform::from_translation(mid).with_rotation(Quat::from_rotation_arc(Vec3::Y, shin_dir)).with_scale(Vec3::new(0.36, shin_len * 0.42, 0.4)));
                        p(c, &ma.cube, &boot, t(0.0, up.y - 0.02, up.z + 0.22, 0.3, 0.2, 0.62));
                        p(c, &ma.cube, &band, t(0.0, up.y - 0.14, up.z + 0.12, 0.32, 0.06, 0.66));
                        p(c, &ma.cyl, &strap, t(0.0, 0.0, 0.05, 0.42, 0.08, 0.42));
                        p(c, &ma.cube, &iron, t(0.0, 0.0, -0.22 * k - 0.05, 0.05, 0.05, 0.44 * k));
                        let hub = Vec3::new(0.0, 0.0, -0.44 * k - 0.07);
                        p(c, &ma.cyl, &iron, Transform::from_translation(hub).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)).with_scale(Vec3::new(0.12 * k, 0.03, 0.12 * k)));
                        for i in 0..spikes {
                            let ang = i as f32 / spikes as f32 * std::f32::consts::TAU;
                            let dir = Vec3::new(0.0, ang.cos(), ang.sin());
                            let len = 0.32 * k * k + 0.06;
                            p(c, &ma.cone, &iron, Transform::from_translation(hub + dir * len * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir)).with_scale(Vec3::new(0.035 + 0.03 * k, len, 0.035 + 0.03 * k)));
                        }
                    });
                });
            }
            BoneKind::PalmR if body.passenger => {
                commands.entity(e).insert(Dressed);
            }
            BoneKind::PalmR => {
                let a = anchor(e, bone.scene, Vec3::ZERO, unit, &parents, &tfs);
                let red = m(&mut mats, Color::srgb(0.8, 0.08, 0.05), 0.6);
                let steel = mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.87, 0.9), metallic: 1.0, perceptual_roughness: 0.18, ..default() });
                let brass = mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.7, 0.25), metallic: 1.0, perceptual_roughness: 0.3, ..default() });
                let hot = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.85, 0.4), emissive: LinearRgba::rgb(40.0, 22.0, 5.0), unlit: true, ..default() });
                let along = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
                commands.entity(e).insert(Dressed).with_children(|c| {
                    c.spawn((a, Visibility::default(), InHand { root: bone.root, scene: bone.scene })).with_children(|c| {
                        // +Z is down the barrel
                        c.spawn((Transform::from_scale(Vec3::splat(1.35)), Visibility::Hidden, Held(0))).with_children(|c| {
                            // a revolver the size of a dog
                            p(c, &ma.cyl, &metal, t(0.0, 0.46, 1.7, 0.36, 2.3, 0.36).with_rotation(along));
                            p(c, &ma.cyl, &band, t(0.0, 0.46, 2.83, 0.24, 0.08, 0.24).with_rotation(along));
                            p(c, &ma.cyl, &brass, t(0.0, 0.46, 2.72, 0.46, 0.2, 0.46).with_rotation(along));
                            p(c, &ma.cube, &metal, t(0.0, 0.2, 1.4, 0.16, 0.16, 1.6));
                            p(c, &ma.cube, &brass, t(0.0, 0.72, 2.68, 0.07, 0.2, 0.2));
                            p(c, &ma.cyl, &steel, t(0.0, 0.42, 0.42, 0.66, 0.66, 0.66).with_rotation(along));
                            for k in 0..6 {
                                let q = k as f32 * 1.047;
                                p(c, &ma.cyl, &brass, t(q.cos() * 0.21, 0.42 + q.sin() * 0.21, 0.42, 0.17, 0.72, 0.17).with_rotation(along));
                            }
                            p(c, &ma.cube, &metal, t(0.0, 0.4, -0.08, 0.26, 0.6, 0.34));
                            p(c, &ma.cube, &metal, t(0.0, 0.8, -0.2, 0.1, 0.34, 0.16).with_rotation(Quat::from_rotation_x(-0.5)));
                            p(c, &ma.cube, &wood, t(0.0, -0.12, -0.1, 0.18, 0.66, 0.26).with_rotation(Quat::from_rotation_x(0.35)));
                        });
                        c.spawn((Transform::from_scale(Vec3::splat(1.35)), Visibility::Hidden, Held(1))).with_children(|c| {
                            // two drainpipes and a plank
                            for x in [-0.2f32, 0.2] {
                                p(c, &ma.cyl, &metal, t(x, 0.44, 1.9, 0.38, 3.2, 0.38).with_rotation(along));
                                p(c, &ma.cyl, &brass, t(x, 0.44, 3.45, 0.48, 0.18, 0.48).with_rotation(along));
                                p(c, &ma.cyl, &band, t(x, 0.44, 3.56, 0.28, 0.06, 0.28).with_rotation(along));
                                p(c, &ma.cube, &metal, t(x * 0.6, 0.72, 0.2, 0.1, 0.3, 0.16).with_rotation(Quat::from_rotation_x(-0.5)));
                            }
                            p(c, &ma.cube, &wood, t(0.0, 0.16, 1.5, 0.56, 0.26, 1.3));
                            p(c, &ma.cube, &metal, t(0.0, 0.36, 0.2, 0.6, 0.5, 0.5));
                            p(c, &ma.cube, &wood, t(0.0, -0.02, -0.45, 0.22, 0.4, 1.1).with_rotation(Quat::from_rotation_x(-0.25)));
                        });
                        c.spawn((Transform::from_scale(Vec3::new(2.4, 2.4, 2.1)), Visibility::Hidden, Held(2))).with_children(|c| {
                            for k in 0..6 {
                                let z = 0.3 + 0.3 * k as f32;
                                let bend = 0.02 * (k * k) as f32;
                                p(c, &ma.cube, &steel, t(0.0, 0.05 + bend, z, 0.06, 0.26 - 0.02 * k as f32, 0.36).with_rotation(Quat::from_rotation_x(-(0.133 * k as f32).atan())));
                            }
                            p(c, &ma.cyl, &brass, t(0.0, 0.05, 0.12, 0.34, 0.05, 0.34).with_rotation(along));
                            p(c, &ma.cyl, &wood, t(0.0, 0.0, -0.06, 0.1, 0.36, 0.1).with_rotation(along));
                        });
                        c.spawn((Transform::from_scale(Vec3::splat(2.0)), Visibility::Hidden, Held(3))).with_children(|c| {
                            for (x, y) in [(-0.08f32, 0.0f32), (0.08, 0.0), (0.0, 0.14)] {
                                p(c, &ma.cyl, &red, t(x, y, 0.1, 0.16, 0.7, 0.16).with_rotation(along));
                            }
                            p(c, &ma.cyl, &band, t(0.0, 0.05, 0.1, 0.36, 0.08, 0.34).with_rotation(along));
                            p(c, &ma.cyl, &band, t(0.0, 0.06, 0.55, 0.03, 0.25, 0.03).with_rotation(along));
                            p(c, &ma.sphere, &hot, t(0.0, 0.06, 0.68, 0.1, 0.1, 0.1));
                        });
                        c.spawn((Transform::from_scale(Vec3::splat(2.0)), Visibility::Hidden, Held(4))).with_children(|c| {
                            p(c, &ma.cyl, &metal, t(0.0, 0.05, 0.1, 0.28, 0.5, 0.28).with_rotation(along));
                            p(c, &ma.cyl, &steel, t(0.0, 0.05, 0.1, 0.3, 0.1, 0.3).with_rotation(along));
                            p(c, &ma.cyl, &brass, t(0.0, 0.05, 0.4, 0.14, 0.14, 0.14).with_rotation(along));
                            p(c, &torus, &steel, t(0.14, 0.12, 0.42, 0.2, 0.2, 0.2));
                        });
                        for (w, z) in [(0u8, 3.9f32), (1, 4.9)] {
                            c.spawn((t(0.0, 0.6, z, 2.6, 2.6, 2.6), Visibility::Hidden, Held(FLASH + w))).with_children(|c| {
                            p(c, &ma.sphere, &hot, t(0.0, 0.0, 0.1, 0.45, 0.45, 0.45));
                            p(c, &ma.cone, &hot, t(0.0, 0.0, 0.6, 0.5, 1.2, 0.5).with_rotation(along));
                            for k in 0..5 {
                                let r = Quat::from_rotation_z(k as f32 * 1.257);
                                p(c, &ma.cone, &hot, Transform::from_translation(r * Vec3::Y * 0.4 + Vec3::Z * 0.2).with_rotation(r).with_scale(Vec3::new(0.16, 0.8, 0.16)));
                            }
                            });
                        }
                    });
                });
            }
            _ => {}
        }
    }
}

/// Where a limb bone points, in the rider's axes (+Y up, +Z forward, +X their left).
/// The man in the costume, galloping: hands together, feet together, giving it everything.
fn crawl(a: &HorseAnim, kind: BoneKind, t: f32) -> Option<Vec3> {
    let run = (a.speed / 14.0).clamp(0.0, 1.0);
    let w = a.phase * 0.8;
    let v = Vec3::new;
    let paw = if a.fall > 0.3 || a.rear > 0.3 { (t * 14.0).sin() } else { 0.0 };
    let jump = ((a.air - a.deck) / 1.9).clamp(0.0, 1.0);
    Some(match kind {
        BoneKind::UpperLeg(s) => v(s * 0.16, -1.0, 0.25 + 0.95 * run * (w + s * 0.25).sin() - 1.2 * jump - 2.0 * a.kick),
        BoneKind::LowerLeg(s) => v(s * 0.05, -1.0, -0.45 + 0.8 * run * (w - 0.9 + s * 0.25).sin() - 1.0 * jump - 2.0 * a.kick),
        BoneKind::UpperArm(s) => v(s * 0.2, -1.0, 0.1 + 0.95 * run * (w + 2.5 + s * 0.2).sin() + 1.2 * jump + paw),
        BoneKind::LowerArm(s) => v(s * 0.02, -1.0, 0.2 + 0.8 * run * (w + 1.9 + s * 0.2).sin() + 0.6 * jump + paw),
        _ => return None,
    })
}

fn limb(a: &HorseAnim, kind: BoneKind, t: f32) -> Option<Vec3> {
    let d = riding(a, kind, t)?;
    if a.dance < 0.01 || a.pop >= 0.0 {
        return Some(d);
    }
    // feet planted, hips going round over them, hands on head
    let hips = hula(t);
    // (air tricks: one straight line from hands to feet, the whole rider is turned over in pose_rider)
    let kick = (t * 6.0).sin();
    let step = match kind {
        BoneKind::UpperLeg(s) | BoneKind::LowerLeg(s) if a.trick == 1 => Vec3::new(s * 0.22, -1.0, s * 0.45 * kick),
        BoneKind::UpperLeg(s) | BoneKind::LowerLeg(s) if a.trick == 2 => Vec3::new(s * 0.12, -1.0, s * 0.15 * kick),
        BoneKind::UpperArm(s) | BoneKind::LowerArm(s) if a.trick > 0 => Vec3::new(s * 0.14, 1.0, 0.0),
        BoneKind::UpperLeg(s) => Vec3::new(s * 0.1 - hips.x, -1.0, 0.14 - hips.z),
        BoneKind::LowerLeg(s) => Vec3::new(s * 0.04 - hips.x, -1.0, -0.14 - hips.z),
        BoneKind::UpperArm(s) => Vec3::new(s, 0.45, -0.1),
        BoneKind::LowerArm(s) => Vec3::new(-s * 0.9, 0.6, 0.15),
        _ => d,
    };
    Some(d.normalize_or_zero().lerp(step.normalize(), a.dance))
}

/// Where the hips are, dancing: round and round.
fn hula(t: f32) -> Vec3 {
    Vec3::new((t * 7.5).cos() * 0.3, 0.0, (t * 7.5).sin() * 0.3)
}

fn riding(a: &HorseAnim, kind: BoneKind, t: f32) -> Option<Vec3> {
    use std::f32::consts::{PI, TAU};
    let v = Vec3::new;
    let run = (a.speed / 18.0).clamp(0.0, 1.0) * (1.0 - a.fold);
    let up = (a.stride() - 0.6).sin().abs() * run;
    let mix = |x: Vec3, y: Vec3, k: f32| x.lerp(y, k.clamp(0.0, 1.0));
    let u = 1.0 - a.spur;
    let spurring = a.spur > 0.0;
    let ahead = v(a.aim.sin(), 0.0, a.aim.cos());
    let thrown = a.weapon >= 3;
    // the left hand doesn't let go of the carrot for anything
    let free = 1.0 - a.carrot;
    let flinch = v(-0.8, 0.3 * (t * 13.0).sin(), 0.4);
    // thrown off: all four limbs going round
    if a.pop >= 0.0 {
        let s = match kind {
            BoneKind::UpperLeg(s) | BoneKind::LowerLeg(s) | BoneKind::UpperArm(s) | BoneKind::LowerArm(s) => s,
            _ => return None,
        };
        let w = t * 17.0 + s * 1.3;
        return Some(match kind {
            BoneKind::UpperLeg(_) => v(s * 0.6, -0.8, 0.7 * w.sin()),
            BoneKind::LowerLeg(_) => v(s * 0.3, -0.8, 0.8 * (w + 1.0).cos()),
            BoneKind::UpperArm(_) => v(s * 0.8, w.sin(), w.cos()),
            _ => v(s * 0.5, (w + 0.7).sin(), (w + 0.7).cos()),
        });
    }
    Some(match kind {
        // ---- legs
        BoneKind::UpperLeg(s) if a.chariot => v(s * 0.16, -1.0, 0.2 + 0.3 * up),
        BoneKind::LowerLeg(s) if a.chariot => v(s * 0.04, -1.0, -0.1 - 0.3 * up),
        BoneKind::UpperLeg(s) => {
            // knees ride up and out as they come out of the saddle
            let ride = if a.thin { v(0.85 * s, -0.35 - 0.2 * up, 0.6) } else { v(s, -0.32 - 0.2 * up, 0.42) };
            mix(ride, v(s, 0.12, 0.3), kick_out(u) * spurring as u8 as f32)
        }
        BoneKind::LowerLeg(s) => {
            // feet flap out on the way up and slap back in on the way down
            let ride = v(s * (0.18 + 0.75 * up * if a.thin { 0.4 } else { 1.0 }), -0.95, -0.25);
            if spurring {
                // heels: way out, then jammed into the ribs. Twice.
                let k = kick_out(u);
                mix(v(s * 0.02, -0.75, -0.6), v(s * 1.0, -0.3, 0.15), k)
            } else {
                ride
            }
        }
        // ---- left arm: the reins, pumping with the stride
        BoneKind::UpperArm(s) if s > 0.0 => {
            let pump = a.stride().sin() * run;
            let mut d = v(0.3, -0.8, 0.45 + 0.3 * pump);
            if !thrown && a.weapon != 2 {
                d = mix(d, v(0.2, -0.75, 0.55), a.reload);
            }
            if a.weapon < 2 {
                // the other hand holds the gun up
                d = mix(d, ahead + v(-0.25, -0.45, 0.0), a.aiming * (1.0 - a.reload));
            }
            d = mix(d, v(0.15, -0.2, 1.0), a.carrot);
            if spurring && a.carrot < 0.5 {
                d = if a.chariot { whip_arm(a.spur) } else { mix(d, v(0.75, 0.75, 0.0), (a.spur * PI).sin() * 1.6) };
            }
            d = mix(d, v(0.35, 0.15, 0.95), a.blind * free);
            d = mix(d, v(0.8, 0.8, 0.3 * (t * 13.0).sin()), a.hurt * free);
            mix(d, v(0.45, 1.0, 0.0), a.cheer * free)
        }
        BoneKind::LowerArm(s) if s > 0.0 => {
            let mut d = v(-0.3, 0.05, 1.0);
            if !thrown && a.weapon != 2 {
                // ramming the next one down the barrel
                d = mix(d, v(-0.7, 0.45 + 0.45 * (t * 11.0).sin(), 0.75), a.reload);
            }
            if a.weapon < 2 {
                d = mix(d, ahead + v(-0.75, -0.1, 0.0), a.aiming * (1.0 - a.reload));
            }
            d = mix(d, v(0.05, 0.1, 1.0), a.carrot);
            if spurring && a.carrot < 0.5 {
                // yee, and indeed, haw
                d = if a.chariot { whip_arm(a.spur) } else { mix(d, v(0.5 * (t * 22.0).sin(), 1.0, 0.1), (a.spur * PI).sin() * 1.6) };
            }
            // forearm across the eyes
            d = mix(d, v(-1.0, 0.45, 0.05), a.blind * free);
            d = mix(d, v(0.3 * (t * 17.0).sin(), 1.0, 0.2), a.hurt * free);
            mix(d, v(0.0, 1.0, 0.35 * (t * 9.0).sin()), a.cheer * free)
        }
        // ---- right arm: whatever's in the hand
        BoneKind::UpperArm(_) => {
            let carry = v(-0.4, -0.85, 0.25 + 0.15 * a.stride().sin() * run);
            let d = match a.weapon {
                2 if a.shoot > 0.0 => slash(a.shoot),
                2 => mix(carry, v(-0.85, -0.2, 0.2), a.aiming),
                3 | 4 if a.shoot > 0.0 => lob(a.shoot, ahead),
                3 | 4 => mix(carry, v(-0.65, 0.35, -0.45), a.aiming),
                _ => mix(carry, ahead + v(-0.05, -0.12 + 0.75 * recoil(a.shoot), 0.0), a.aiming),
            };
            let d = mix(d, v(-0.25, -0.85, 0.4), a.reload);
            let d = mix(d, flinch, 0.7 * a.blind);
            let d = mix(d, v(-0.8, 0.7, 0.3 * (t * 13.0).cos()), a.hurt);
            mix(d, v(-0.45, 1.0, 0.0), a.cheer)
        }
        BoneKind::LowerArm(_) => {
            let carry = v(-0.05, 0.55, 0.8);
            let d = match a.weapon {
                2 if a.shoot > 0.0 => slash(a.shoot),
                2 => mix(carry, v(-0.25, 0.9, 0.2), a.aiming),
                3 | 4 if a.shoot > 0.0 => lob((a.shoot - 0.08).max(0.0), ahead),
                3 | 4 => mix(carry, v(0.1, 1.0, -0.15), a.aiming),
                _ => mix(carry, ahead + v(0.0, 0.03 + 1.5 * recoil(a.shoot), 0.0), a.aiming),
            };
            let d = mix(d, v(0.4, 0.3, 0.85), a.reload);
            let d = mix(d, flinch, 0.7 * a.blind);
            let d = mix(d, v(0.3 * (t * 15.0).sin(), 1.0, 0.2), a.hurt);
            mix(d, v(0.0, 1.0, 0.1), a.cheer)
        }
        // the weapon itself: where the business end points
        BoneKind::PalmR => {
            let d = match a.weapon {
                2 if a.shoot > 0.0 => slash((a.shoot - 0.15).max(0.0)),
                2 => v(0.15, 1.0, 0.3),
                3 | 4 => v(0.1, 0.9, 0.4),
                _ => mix(v(0.1, 0.8, 0.6), ahead + v(0.0, 1.8 * recoil(a.shoot), 0.0), a.aiming),
            };
            let d = mix(d, v(0.45, 0.85, 0.35), if a.weapon < 2 { a.reload } else { 0.0 });
            let d = mix(d, flinch, 0.7 * a.blind);
            mix(d, v(0.1 * (t * TAU).sin(), 1.0, 0.1), a.cheer.max(a.hurt))
        }
        _ => return None,
    })
}

/// How far each finger joint bends round what it's holding.
const CURL: f32 = 1.1;

/// Spurring, 0..1 through it: how far out the heels are. Two kicks: a slow swing out, a quick jab in.
fn kick_out(u: f32) -> f32 {
    let w = (u * 2.0).fract();
    if w < 0.55 { (w / 0.55 * std::f32::consts::FRAC_PI_2).sin() } else { (1.0 - (w - 0.55) / 0.16).clamp(0.0, 1.0) }
}

/// Guns: the shot goes off on target, then the barrel goes up.
fn recoil(shoot: f32) -> f32 {
    let u = 1.0 - shoot;
    ((u - 0.12) / 0.13).clamp(0.0, 1.0) * (1.0 - u)
}

/// The sabre (from 1 to 0 through the swing): round from behind the right shoulder to the far side of the horse.
fn slash(shoot: f32) -> Vec3 {
    let u = ((0.8 - shoot) / 0.6).clamp(0.0, 1.0);
    let th = -2.6 + 4.6 * u * u * (3.0 - 2.0 * u);
    Vec3::new(th.sin(), 0.35 - 0.5 * u, th.cos())
}

/// Throwing something (from 1 to 0): wound up behind the head, over the top, and away.
fn lob(shoot: f32, ahead: Vec3) -> Vec3 {
    let u = ((1.0 - shoot) * 2.2).min(1.0);
    let th = -0.9 + 2.6 * u * u;
    Vec3::Y * th.cos() + ahead * th.sin() + Vec3::X * -0.2
}

/// After the sitting clip has been applied: the riding, shooting, spurring and falling off.
fn pose_rider(
    time: Res<Time>,
    roots: Query<&HorseAnim>,
    mut bones: Query<(Entity, &mut RiderBone)>,
    mut hands: Query<(Entity, &InHand, &Children)>,
    mut held: Query<(&Held, &mut Visibility)>,
    parents: Query<&ChildOf>,
    mut tfs: Query<&mut Transform>,
    mut order: Local<Vec<(u8, Entity)>>,
) {
    let t = time.elapsed_secs();
    // everything back to the clip's pose first, then posed from the body outwards
    order.clear();
    for (e, mut b) in &mut bones {
        // Let the sitting clip settle for a few frames, then remember its pose for this bone.
        if b.seen < 4 {
            b.seen += 1;
            continue;
        }
        if b.base.is_none() {
            b.base = tfs.get(e).ok().map(|t| t.rotation);
        }
        let Some(base) = b.base else { continue };
        if let Ok(mut tr) = tfs.get_mut(e) {
            tr.rotation = base;
            if b.kind == BoneKind::Head {
                tr.scale = Vec3::splat(b.head);
            }
        }
        order.push((
            match b.kind {
                BoneKind::Hips | BoneKind::Body => 0,
                BoneKind::Torso => 1,
                BoneKind::Head | BoneKind::UpperArm(_) | BoneKind::UpperLeg(_) => 2,
                BoneKind::LowerArm(_) | BoneKind::LowerLeg(_) => 3,
                BoneKind::PalmR | BoneKind::Foot(_) | BoneKind::Fist => 4,
            },
            e,
        ));
    }
    order.sort_unstable();
    // feet: note where they sit on the shins while the legs are still as the clip left them
    let feet: Vec<(Entity, Entity, f32)> = bones.iter().filter(|(_, b)| b.on_shin.is_none() && b.base.is_some()).filter_map(|(e, b)| if let BoneKind::Foot(s) = b.kind { Some((e, b.scene, s)) } else { None }).collect();
    for (e, scene, s) in feet {
        let shin = bones.iter().find(|(_, b)| b.scene == scene && b.kind == BoneKind::LowerLeg(s) && b.base.is_some()).map(|(l, _)| l);
        if let Some(shin) = shin {
            let rel = in_scene(shin, scene, &parents, &tfs).inverse() * in_scene(e, scene, &parents, &tfs);
            if let Ok((_, mut b)) = bones.get_mut(e) {
                b.on_shin = Some((shin, rel));
            }
        }
    }
    for &(_, e) in order.iter() {
        let Ok((_, b)) = bones.get(e) else { continue };
        let Ok(a) = roots.get(b.root) else { continue };
        let run = (a.speed / 18.0).clamp(0.0, 1.0);
        let wave = (t * 9.0).sin() * 0.16 * run;
        match b.kind {
            BoneKind::Foot(_) => {
                let Some((shin, rel)) = b.on_shin else { continue };
                let want = in_scene(shin, b.scene, &parents, &tfs) * rel;
                let Ok(p) = parents.get(e) else { continue };
                let local = in_scene(p.parent(), b.scene, &parents, &tfs).inverse() * want;
                if let Ok(mut tr) = tfs.get_mut(e) {
                    *tr = Transform::from_matrix(Mat4::from(local));
                }
                continue;
            }
            BoneKind::Fist => {
                // (local: the fingers fold the same way wherever the hand is)
                if !b.costume {
                    if let Ok(mut tr) = tfs.get_mut(e) {
                        tr.rotation *= Quat::from_rotation_x(CURL);
                    }
                }
                continue;
            }
            BoneKind::Body if b.costume => {
                let gallop = (a.speed / 14.0).clamp(0.0, 1.0) * 0.2 * (a.phase * 0.8 + 1.0).sin();
                rotate_in_scene(e, b.scene, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2 + gallop - 0.06), &parents, &mut tfs);
                continue;
            }
            BoneKind::Torso if b.costume => continue,
            BoneKind::Head if b.costume => {
                rotate_in_scene(e, b.scene, Quat::from_rotation_y(a.look * 0.6) * Quat::from_rotation_x(-1.85 + 0.3 * a.nod), &parents, &mut tfs);
                continue;
            }
            BoneKind::Hips | BoneKind::PalmR | BoneKind::Body => continue,
            _ => {}
        }
        let turn = match b.kind {
            // the passenger is having the time of their life
            BoneKind::UpperArm(s) if b.passenger => Quat::from_rotation_z(s * (0.35 + wave)) * Quat::from_rotation_x(-0.6 - 1.7 * run),
            BoneKind::LowerArm(_) if b.passenger => Quat::from_rotation_x(-0.25 * (1.0 - run)),
            BoneKind::Head if b.passenger => Quat::from_rotation_y((t * 0.9).sin() * 0.7) * Quat::from_rotation_x(-0.15 * run),
            BoneKind::Torso => {
                // forward with the gallop, round to the target, back with the recoil or a knock
                let beat = (a.stride() - 0.6).sin().abs() * run;
                let twist = 0.2 * a.look + 0.4 * a.aim * a.aiming;
                let pitch = 0.06 + 0.3 * run - 0.2 * beat - 0.4 * recoil(a.shoot) * a.aiming - 0.45 * a.hurt - 0.4 * a.blind - 0.3 * (a.spur * std::f32::consts::PI).sin() - 0.15 * a.cheer;
                let ride = Quat::from_rotation_y(twist) * Quat::from_rotation_z(0.07 * a.stride().sin() * run) * Quat::from_rotation_x(pitch);
                // shoulders stay put while the hips go round: the body leans back over them
                let hips = hula(t);
                ride.slerp(if a.trick > 0 { Quat::IDENTITY } else { Quat::from_rotation_z(hips.x * 1.3) * Quat::from_rotation_x(-hips.z * 1.3) }, a.dance)
            }
            BoneKind::Head => {
                let dazed = a.blind * (t * 11.0).sin() * 0.35;
                let look = if a.aiming > 0.5 { a.aim * 0.5 } else { 0.6 * a.look };
                Quat::from_rotation_y((look + dazed).clamp(-1.2, 1.2)) * Quat::from_rotation_x(-0.2 * run + 0.12 * (a.stride() - 0.6).sin().abs() * run + 0.4 * a.nod + 0.35 * a.blind)
            }
            _ => {
                let Some(dir) = if b.costume { crawl(a, b.kind, t) } else { limb(a, b.kind, t) }.and_then(|d| d.try_normalize()) else { continue };
                let (_, now, _) = in_scene(e, b.scene, &parents, &tfs).to_scale_rotation_translation();
                Quat::from_rotation_arc(now * Vec3::Y, dir)
            }
        };
        rotate_in_scene(e, b.scene, turn, &parents, &mut tfs);
    }
    // what's in the hand
    for (e, hand, kids) in &mut hands {
        let Ok(a) = roots.get(hand.root) else { continue };
        let Some(dir) = limb(a, BoneKind::PalmR, t).and_then(|d| d.try_normalize()) else {
            continue;
        };
        let palm = parent_rot(e, hand.scene, &parents, &tfs);
        if let Ok(mut tr) = tfs.get_mut(e) {
            tr.rotation = palm.inverse() * Quat::from_rotation_arc(Vec3::Z, dir);
            // in the fist, not on the wrist
            tr.translation = Vec3::Y * 0.0032;
        }
        for k in kids {
            let Ok((h, mut vis)) = held.get_mut(*k) else { continue };
            let gone = a.weapon >= 3 && (a.reload > 0.1 || a.shoot > 0.0 && a.shoot < 0.72);
            let show = match h.0 {
                w if w >= FLASH => a.weapon == w - FLASH && a.shoot > 0.82,
                w => w == a.weapon && !gone,
            };
            vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
        }
    }
    // Park the hips on the saddle whatever the clip does with the root.
    for (e, b) in &bones {
        if b.kind != BoneKind::Hips || b.base.is_none() {
            continue;
        }
        let Ok(a) = roots.get(b.root) else { continue };
        let hips = in_scene(e, b.scene, &parents, &tfs).translation;
        if b.costume {
            if let Ok(mut st) = tfs.get_mut(b.scene) {
                let bob = (a.speed / 14.0).clamp(0.0, 1.0) * 0.16 * (a.phase * 0.8).sin();
                st.translation = RUMP + Vec3::Y * bob - st.rotation * (st.scale * Vec3::from(hips));
            }
            continue;
        }
        let hop = if a.pop >= 0.0 { 0.0 } else if a.chariot { -0.12 * (a.stride() - 0.6).sin().abs() * (a.speed / 18.0).min(1.0) } else { rider_hop(a) };
        if let Ok(mut st) = tfs.get_mut(b.scene) {
            // dancing: up on their feet, turned side on
            // (or turned over: hands on the horse's neck and feet in the air, or streaming out behind)
            use std::f32::consts::{FRAC_PI_2, PI};
            let (turn, stood, ahead) = match a.trick {
                1 => (Quat::from_rotation_x(PI * a.dance), 2.05, 0.75),
                2 => (Quat::from_rotation_x(FRAC_PI_2 * a.dance), 0.75, -0.75),
                _ => (Quat::from_rotation_y(a.dance * FRAC_PI_2), if a.chariot { 0.0 } else { 0.95 }, 0.0),
            };
            st.rotation = flip() * turn;
            let hop = hop * (1.0 - a.dance) + stood * a.dance;
            let round = if a.trick > 0 { Vec3::Z * ahead } else { st.rotation * hula(t) } * a.dance;
            let target = SEAT + Vec3::Y * hop + round - st.rotation * (st.scale * Vec3::from(hips));
            st.translation = target;
        }
    }
}

// ============================================================ heads

/// A neck or head bone, with its share of the turn.
#[derive(Component)]
struct NeckBone {
    root: Entity,
    scene: Entity,
    turn: f32,
    nod: f32,
    /// The clip's pose, and what we left it at (a clip that doesn't move this bone won't reset it for us).
    base: Quat,
    left: Quat,
}

fn find_necks(mut commands: Commands, names: Query<(Entity, &Name), Added<Name>>, parents: Query<&ChildOf>, bodies: Query<&RealBody>) {
    for (e, n) in &names {
        let (turn, nod) = match n.as_str() {
            "Neck1" => (0.14, 0.1),
            "Neck2" => (0.2, 0.15),
            "Neck3" => (0.26, 0.15),
            "Neck" => (0.45, 0.3),
            "Head" => (0.4, 0.6),
            _ => continue,
        };
        let Some(scene) = find_up_entity(e, &parents, &bodies) else { continue };
        let Ok(b) = bodies.get(scene) else { continue };
        commands.entity(e).try_insert(NeckBone { root: b.root, scene, turn, nod, base: Quat::IDENTITY, left: Quat::IDENTITY });
    }
}

/// Horses look where their rider's camera looks, owl-style if need be.
fn turn_heads(roots: Query<&HorseAnim>, mut bones: Query<(Entity, &mut NeckBone)>, parents: Query<&ChildOf>, mut tfs: Query<&mut Transform>) {
    for (e, mut b) in &mut bones {
        let Ok(a) = roots.get(b.root) else { continue };
        let Ok(mut t) = tfs.get_mut(e) else { continue };
        if t.rotation != b.left {
            b.base = t.rotation;
        }
        t.rotation = b.base;
        if a.look.abs() > 0.01 || a.nod.abs() > 0.01 {
            let r = Quat::from_rotation_y(a.look.clamp(-2.5, 2.5) * b.turn) * Quat::from_rotation_x(a.nod * b.nod);
            rotate_in_scene(e, b.scene, r, &parents, &mut tfs);
        }
        if let Ok(t) = tfs.get(e) {
            b.left = t.rotation;
        }
    }
}

// ============================================================ sneakers

/// Four actual sneakers, one per hoof, shown when the Sneakers upgrade is owned.
#[derive(Component)]
struct Sneaker {
    root: Entity,
}

#[derive(Component)]
struct Laced;

/// Where the feet are in each model's own (Z up, -Y forward) space: front x, front y, back x, back y, shoe size.
fn feet(sp: Species) -> Option<(f32, f32, f32, f32, f32)> {
    Some(match sp {
        Species::Horse | Species::Giraffe | Species::Long => (0.004, -0.015, 0.004, 0.0165, 1.0),
        Species::Donkey => (0.0035, -0.0115, 0.0035, 0.014, 0.8),
        Species::Stag => (0.004, -0.0125, 0.004, 0.0145, 0.85),
        Species::Alpaca => (0.0035, -0.0115, 0.004, 0.0135, 0.8),
        Species::Shiba => (0.003, -0.0125, 0.004, 0.0085, 1.0),
        Species::Raptor => (0.0, 0.0, 0.003, -0.001, 0.95),
        _ => return None,
    })
}

/// One sneaker as a single vertex-coloured mesh.
fn sneaker_mesh() -> Mesh {
    let white = [0.95, 0.95, 0.93, 1.0];
    let red = [0.75, 0.04, 0.04, 1.0];
    let dark = [0.03, 0.03, 0.04, 1.0];
    // (centre, size, colour), in thousandths of a model unit
    let boxes: [([f32; 3], [f32; 3], [f32; 4]); 9] = [
        ([0.0, -0.5, 0.45], [3.3, 6.4, 0.9], white),
        ([0.0, -0.1, 1.7], [2.9, 5.2, 1.8], red),
        ([0.0, 1.2, 3.1], [2.8, 2.7, 1.3], red),
        ([0.0, 1.2, 3.8], [2.9, 2.8, 0.3], dark),
        ([0.0, -2.9, 1.2], [2.9, 1.2, 1.0], white),
        ([0.0, -1.5, 2.7], [2.2, 0.35, 0.3], white),
        ([0.0, -0.8, 2.75], [2.2, 0.35, 0.3], white),
        ([0.0, 0.1, 1.5], [3.05, 2.4, 0.4], white),
        ([0.0, -0.5, 0.05], [3.2, 6.2, 0.15], dark),
    ];
    let mut out: Option<Mesh> = None;
    for (c, s, col) in boxes {
        let mut m = Mesh::from(Cuboid::new(s[0], s[1], s[2])).translated_by(Vec3::from(c)).scaled_by(Vec3::splat(0.001));
        let n = m.count_vertices();
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![col; n]);
        match &mut out {
            Some(o) => {
                let _ = o.merge(&m);
            }
            None => out = Some(m),
        }
    }
    out.unwrap()
}

/// Hang a (hidden) sneaker on each foot bone as horses load. The bone's inverse bind matrix takes the
/// shoe from the model's rest pose into the bone's space, so it moves exactly like the hoof.
#[allow(clippy::too_many_arguments)]
fn lace_up(
    mut commands: Commands,
    skins: Query<(Entity, &bevy::mesh::skinning::SkinnedMesh), Without<Laced>>,
    binds: Res<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    names: Query<&Name>,
    shod: Query<(), With<Laced>>,
    parents: Query<&ChildOf>,
    bodies: Query<&RealBody>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut kit: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
) {
    let mut done: Vec<Entity> = vec![];
    for (e, sk) in &skins {
        let Some(ib) = binds.get(&sk.inverse_bindposes) else { continue };
        commands.entity(e).try_insert(Laced);
        let Some(body) = find_body(e, &parents, &bodies) else { continue };
        // head parts for the transformations
        if matches!(body.species, Species::Moose | Species::Rhino | Species::Giraffe) {
            for (j, m) in sk.joints.iter().zip(ib.iter()) {
                if names.get(*j).is_ok_and(|n| n.as_str() == "Head") && !shod.contains(*j) && !done.contains(j) {
                    done.push(*j);
                    let (mesh, c) = match body.species {
                        Species::Moose => (palmate_antlers(), Color::srgb(0.72, 0.62, 0.45)),
                        Species::Giraffe => (ossicones(), Color::srgb(0.3, 0.17, 0.08)),
                        _ => (rhino_horns(), Color::srgb(0.62, 0.57, 0.5)),
                    };
                    commands.entity(*j).try_insert(Laced).with_child((
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(mats.add(StandardMaterial { base_color: c, perceptual_roughness: 0.7, ..default() })),
                        Transform::from_matrix(*m),
                    ));
                }
            }
            if body.species != Species::Giraffe {
                continue;
            }
        }
        let Some((fx, fy, bx, by, size)) = feet(body.species) else { continue };
        let (mesh, mat) = kit
            .get_or_insert_with(|| (meshes.add(sneaker_mesh()), mats.add(StandardMaterial { perceptual_roughness: 0.6, ..default() })))
            .clone();
        for (j, m) in sk.joints.iter().zip(ib.iter()) {
            let Ok(n) = names.get(*j) else { continue };
            let (x, y) = match n.as_str() {
                "FF.L" => (fx, fy),
                "FF.R" => (-fx, fy),
                "FFB.L" | "BackFoot.L" => (bx, by),
                "FFB.R" | "BackFoot.R" => (-bx, by),
                _ => continue,
            };
            // several mesh pieces share one skeleton: one shoe per foot
            if shod.contains(*j) || done.contains(j) {
                continue;
            }
            done.push(*j);
            let at = *m * Mat4::from_scale_rotation_translation(Vec3::splat(size), Quat::IDENTITY, Vec3::new(x, y, 0.0));
            commands.entity(*j).try_insert(Laced).with_child((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_matrix(at),
                Visibility::Hidden,
                Sneaker { root: body.root },
            ));
        }
    }
}

// ============================================================ blinders

#[derive(Component)]
struct Blinder {
    root: Entity,
}

#[derive(Component)]
struct Fitted;

/// Where each model's eyes are (thousandths of a unit, its own space), and how big to make its blinders.
fn eyes(sp: Species) -> Option<(Vec3, f32)> {
    Some(match sp {
        Species::Horse | Species::Giraffe | Species::Long => (Vec3::new(2.8, -29.2, 41.4), 1.0),
        Species::Donkey => (Vec3::new(2.7, -24.6, 31.4), 1.0),
        Species::Stag => (Vec3::new(3.4, -24.5, 38.6), 1.0),
        Species::Alpaca => (Vec3::new(2.6, -20.6, 47.9), 0.9),
        Species::Shiba => (Vec3::new(2.7, -20.2, 27.1), 0.75),
        Species::Raptor => (Vec3::new(1.2, -11.6, 14.2), 0.5),
        _ => return None,
    })
}

/// Leather cups beside the eyes, flared at the front, on a bridle.
fn blinders_mesh(eye: Vec3, k: f32) -> Mesh {
    let mut v = vec![];
    let paint = |m: Mesh, c: [f32; 4]| {
        let n = m.count_vertices();
        m.with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![c; n])
    };
    let (black, brass) = ([0.02, 0.012, 0.01, 1.0], [0.85, 0.55, 0.12, 1.0]);
    for s in [-1.0f32, 1.0] {
        let at = Vec3::new(s * (eye.x + 0.75 * k), eye.y + 0.1 * k, eye.z + 0.1 * k);
        // hinged at the cheek, open toward the nose
        let turn = Quat::from_rotation_z(-s * 0.5);
        v.push(paint(Mesh::from(Cuboid::new(0.35 * k, 3.4 * k, 3.6 * k)).rotated_by(turn).translated_by(at), black));
        v.push(paint(Mesh::from(Sphere::new(0.55 * k)).scaled_by(Vec3::new(0.5, 1.0, 1.0)).translated_by(at + Vec3::X * s * 0.25 * k), brass));
        // cheek strap down to the bit
        v.push(paint(Mesh::from(Cuboid::new(0.3 * k, 0.55 * k, 4.6 * k)).rotated_by(Quat::from_rotation_x(-0.5)).translated_by(at + Vec3::new(-s * 0.7, -1.2, -3.2) * k), black));
    }
    join(v).scaled_by(Vec3::splat(0.001))
}

#[allow(clippy::too_many_arguments)]
fn fit_blinders(
    mut commands: Commands,
    skins: Query<(Entity, &bevy::mesh::skinning::SkinnedMesh), Without<Fitted>>,
    binds: Res<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    names: Query<&Name>,
    fitted: Query<(), With<Fitted>>,
    parents: Query<&ChildOf>,
    bodies: Query<&RealBody>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut kit: Local<std::collections::HashMap<Species, (Handle<Mesh>, Handle<StandardMaterial>)>>,
) {
    let mut done: Vec<Entity> = vec![];
    for (e, sk) in &skins {
        let Some(ib) = binds.get(&sk.inverse_bindposes) else { continue };
        commands.entity(e).try_insert(Fitted);
        let Some(body) = find_body(e, &parents, &bodies) else { continue };
        let Some((eye, k)) = eyes(body.species) else { continue };
        let Some((j, m)) = sk.joints.iter().zip(ib.iter()).find(|(j, _)| names.get(**j).is_ok_and(|n| n.as_str() == "Head")) else { continue };
        // several mesh pieces share one head
        if fitted.contains(*j) || done.contains(j) {
            continue;
        }
        done.push(*j);
        let (mesh, mat) = kit
            .entry(body.species)
            .or_insert_with(|| (meshes.add(blinders_mesh(eye, k)), mats.add(StandardMaterial { perceptual_roughness: 0.4, ..default() })))
            .clone();
        if body.breed == Breed::Greaser {
            let hair = mats.add(StandardMaterial { base_color: Color::srgb(0.045, 0.04, 0.05), perceptual_roughness: 0.42, reflectance: 0.45, cull_mode: None, double_sided: true, ..default() });
            commands.entity(*j).with_child((Mesh3d(meshes.add(crate::hair::pompadour())), MeshMaterial3d(hair), Transform::from_matrix(*m), Visibility::Inherited));
        }
        commands.entity(*j).try_insert(Fitted).with_child((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_matrix(*m), Visibility::Hidden, Blinder { root: body.root }));
    }
}

fn show_blinders(roots: Query<&HorseAnim>, mut q: Query<(&Blinder, &mut Visibility)>) {
    for (s, mut v) in &mut q {
        let want = if roots.get(s.root).is_ok_and(|a| a.blinders) { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
}

fn show_sneakers(roots: Query<&HorseAnim>, mut q: Query<(&Sneaker, &mut Visibility)>) {
    for (s, mut v) in &mut q {
        let on = roots.get(s.root).is_ok_and(|a| a.sneakers);
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
}

fn join(parts: Vec<Mesh>) -> Mesh {
    let mut it = parts.into_iter();
    let mut out = it.next().unwrap();
    for m in it {
        let _ = out.merge(&m);
    }
    out
}

/// A cone from `base` along `dir` (model space: Z up, -Y forward; thousandths of a unit).
fn spike(base: Vec3, dir: Vec3, h: f32, r: f32) -> Mesh {
    let d = dir.normalize();
    Mesh::from(Cone { radius: r, height: h }).rotated_by(Quat::from_rotation_arc(Vec3::Y, d)).translated_by(base + d * h * 0.5)
}

/// A giraffe's two knobbly horns.
fn ossicones() -> Mesh {
    let mut v = vec![];
    for s in [-1.0f32, 1.0] {
        let at = Vec3::new(1.1 * s, -27.2, 45.0);
        let tip = Vec3::new(1.5 * s, -26.4, 50.6);
        v.push(Mesh::from(Cylinder::new(0.45, (tip - at).length())).rotated_by(Quat::from_rotation_arc(Vec3::Y, (tip - at).normalize())).translated_by((at + tip) * 0.5));
        v.push(Mesh::from(Sphere::new(0.85)).translated_by(tip));
    }
    join(v).scaled_by(Vec3::splat(0.001))
}

fn rhino_horns() -> Mesh {
    join(vec![spike(Vec3::new(0.0, -49.3, 31.0), Vec3::new(0.0, -0.45, 1.0), 12.0, 2.0), spike(Vec3::new(0.0, -46.8, 34.0), Vec3::new(0.0, -0.2, 1.0), 6.0, 1.6)]).scaled_by(Vec3::splat(0.001))
}

/// Moose antlers: a short beam each side, a broad cupped palm, a row of points along its edge.
fn palmate_antlers() -> Mesh {
    let mut v = vec![];
    for s in [-1.0f32, 1.0] {
        v.push(spike(Vec3::new(1.5 * s, -22.5, 40.0), Vec3::new(s, 0.0, 0.5), 6.0, 0.9));
        let tilt = Quat::from_rotation_y(-0.6 * s);
        v.push(Mesh::from(Sphere::new(1.0)).scaled_by(Vec3::new(4.0, 5.4, 0.6)).rotated_by(tilt).translated_by(Vec3::new(8.0 * s, -21.5, 44.0)));
        for k in 0..6 {
            let a = -1.25 + k as f32 * 0.5;
            let edge = Vec3::new(3.5 * a.cos() * s, 4.9 * a.sin(), 0.0);
            let out = tilt * Vec3::new(a.cos() * s, 0.7 * a.sin(), 0.0) + Vec3::Z * 0.7;
            v.push(spike(Vec3::new(8.0 * s, -21.5, 44.0) + tilt * edge, out, 3.0, 0.7));
        }
    }
    join(v).scaled_by(Vec3::splat(0.001))
}

/// The moose is built on the stag: take the stag's own antlers off.
fn saw_off(mut commands: Commands, q: Query<(Entity, &Name), Added<Name>>, parents: Query<&ChildOf>, bodies: Query<&RealBody>) {
    for (e, n) in &q {
        if n.as_str() == "Stag_Horns" && find_body(e, &parents, &bodies).is_some_and(|b| b.species == Species::Moose) {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
    }
}

/// What a gilded part looks like when it isn't gold.
#[derive(Component)]
struct Plain(Handle<StandardMaterial>);

/// Golden Carrot: horse, rider and everything bolted to them turn solid gold, then turn back.
fn gild(
    mut commands: Commands,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut gold: Local<Option<Handle<StandardMaterial>>>,
    mut is_gold: Local<std::collections::HashSet<Entity>>,
    horses: Query<(Entity, &HorseAnim)>,
    kids: Query<&Children>,
    parts: Query<(&MeshMaterial3d<StandardMaterial>, Option<&Plain>)>,
) {
    is_gold.retain(|e| horses.contains(*e));
    for (e, a) in &horses {
        if a.gold == is_gold.contains(&e) {
            continue;
        }
        let m = gold
            .get_or_insert_with(|| mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.74, 0.16), metallic: 0.85, perceptual_roughness: 0.25, emissive: LinearRgba::rgb(0.5, 0.26, 0.02), ..default() }))
            .clone();
        for k in kids.iter_descendants(e) {
            let Ok((now, plain)) = parts.get(k) else { continue };
            match plain {
                None if a.gold => {
                    commands.entity(k).try_insert((Plain(now.0.clone()), MeshMaterial3d(m.clone())));
                }
                Some(p) if !a.gold => {
                    commands.entity(k).try_insert(MeshMaterial3d(p.0.clone())).try_remove::<Plain>();
                }
                _ => {}
            }
        }
        if a.gold {
            is_gold.insert(e);
        } else {
            is_gold.remove(&e);
        }
    }
}
