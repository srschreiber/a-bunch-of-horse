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

use crate::data::{Breed, RiderLook};
use crate::model::{HorseAnim, ModelAssets, Part};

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
}

impl FromWorld for RealModels {
    fn from_world(world: &mut World) -> Self {
        let torus = world.resource_mut::<Assets<Mesh>>().add(Torus::new(0.42, 0.5));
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
            // PostUpdate: after menus/race despawn horses this frame, so we never attach to a dead entity.
            .add_systems(PostUpdate, (build_graphs, attach_real, attach_rider, hook_players, recolor, tag_bones, dress_rider, drive_anims).chain().before(bevy::app::AnimationSystems))
            .add_systems(PostUpdate, (reveal_static, hop_seahorses).chain().after(attach_real).before(bevy::transform::TransformSystems::Propagate))
            .add_systems(Update, (lace_up, show_sneakers, fit_blinders, (show_blinders, gild), saw_off, find_necks))
            .add_systems(PostUpdate, (turn_heads, pose_rider).after(bevy::app::AnimationSystems).before(bevy::transform::TransformSystems::Propagate));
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
                _ => Transform::from_translation(FIT_OFFSET).with_scale(Vec3::splat(FIT_SCALE)),
            };
            let mut body = c.spawn((WorldAssetRoot(rm.scenes[i].clone()), tf, RealBody { root: part.root, breed: w.breed, species: sp, coat: w.coat, mane: w.mane }));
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
                Breed::MiniHorse => (Pattern::Dapple, base * 1.5),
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
        if body.species == Species::Bull {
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
        } else if a.kick > 0.3 {
            (KICK, 1.6, false)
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
const SEAT: Vec3 = Vec3::new(0.0, 0.2, 0.55);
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
}

/// On the rider's scene root.
#[derive(Component)]
struct RiderBody {
    root: Entity,
    look: RiderLook,
    spur: f32,
    passenger: bool,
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
}

#[derive(Component)]
struct RiderBone {
    root: Entity,
    scene: Entity,
    kind: BoneKind,
    passenger: bool,
    /// The clip's (static) rotation for this bone, captured once; poses are applied on top of it.
    base: Option<Quat>,
    seen: u8,
}

#[derive(Component)]
struct Dressed;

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
                Transform::from_translation(SEAT).with_rotation(flip()).with_scale(Vec3::splat(RIDER_SCALE)),
                RiderBody { root: part.root, look: w.look, spur: w.spur, passenger: w.passenger },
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
            _ => continue,
        };
        let Some(scene) = find_up_entity(e, &parents, &riders) else { continue };
        let Ok(body) = riders.get(scene) else { continue };
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.try_insert(RiderBone { root: body.root, scene, kind, passenger: body.passenger, base: None, seen: 0 });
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
    rm: Res<RealModels>,
    ma: Res<ModelAssets>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    bones: Query<(Entity, &RiderBone), Without<Dressed>>,
    all_bones: Query<(Entity, &RiderBone)>,
    riders: Query<&RiderBody>,
    parents: Query<&ChildOf>,
    tfs: Query<&mut Transform>,
) {
    for (e, bone) in &bones {
        if !matches!(bone.kind, BoneKind::Head | BoneKind::PalmR | BoneKind::LowerLeg(_)) {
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
            BoneKind::Head => {
                // Accessory space: head centre at origin, head ~1 unit tall, +Z = face.
                let a = anchor(e, bone.scene, Vec3::Y * unit * 0.12, unit, &parents, &tfs);
                let bandana = l.bandana_c().map(|c| m(&mut mats, c, 0.9));
                commands.entity(e).insert(Dressed).with_children(|c| {
                    c.spawn((a, Visibility::default())).with_children(|c| {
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
                            _ => {}
                        }
                        match l.stache {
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
            BoneKind::PalmR => {
                let a = anchor(e, bone.scene, Vec3::ZERO, unit, &parents, &tfs);
                commands.entity(e).insert(Dressed).with_children(|c| {
                    c.spawn((a, Visibility::default())).with_children(|c| {
                        p(c, &ma.cube, &metal, t(0.0, 0.12, 0.38, 0.11, 0.11, 0.62));
                        p(c, &ma.cube, &wood, t(0.0, -0.04, 0.0, 0.13, 0.36, 0.17).with_rotation(Quat::from_rotation_x(0.35)));
                        p(c, &ma.cube, &metal, t(0.0, 0.2, -0.02, 0.05, 0.1, 0.12));
                    });
                });
            }
            _ => {}
        }
    }
}

/// After the sitting clip has been applied: straddle the horse, lean into the gallop, raise the pistol.
fn pose_rider(
    gts: Query<(&GlobalTransform, Option<&ViewVisibility>)>,
    time: Res<Time>,
    roots: Query<&HorseAnim>,
    mut bones: Query<(Entity, &mut RiderBone)>,
    parents: Query<&ChildOf>,
    mut tfs: Query<&mut Transform>,
) {
    let t = time.elapsed_secs();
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
        }
        let Ok(a) = roots.get(b.root) else { continue };
        let run = (a.speed / 18.0).clamp(0.0, 1.0);
        if b.kind == BoneKind::Head && std::env::var("HORSE_RIDER_DEBUG").is_ok() && (t * 2.0).fract() < 0.02 {
            println!("[horse] head world {:?} scene world {:?} root {:?}", gts.get(e).map(|g| g.0.translation()), gts.get(b.scene).map(|g| (g.0.translation(), g.1.map(|v| v.get()))), gts.get(b.root).map(|g| g.0.translation()));
        }
        let wave = (t * 9.0).sin() * 0.16 * run;
        let r = match b.kind {
            // the passenger is having the time of their life
            BoneKind::UpperArm(s) if b.passenger => Quat::from_rotation_z(s * (0.35 + wave)) * Quat::from_rotation_x(-0.6 - 1.7 * run),
            BoneKind::LowerArm(_) if b.passenger => Quat::from_rotation_x(-0.25 * (1.0 - run)),
            BoneKind::Head if b.passenger => Quat::from_rotation_y((t * 0.9).sin() * 0.7) * Quat::from_rotation_x(-0.15 * run),
            // Spurring: heels swing out, then jab in (a.spur: 1 at the kick, decaying).
            // driving a chariot: stood up, knees soft, whip hand up and over
            BoneKind::UpperLeg(s) if a.chariot => Quat::from_rotation_z(s * 0.12) * Quat::from_rotation_x(1.35),
            BoneKind::LowerLeg(_) if a.chariot => Quat::from_rotation_x(-1.2),
            BoneKind::UpperArm(s) if s > 0.0 && a.chariot => Quat::from_rotation_x(-0.5 - 1.9 * a.spur.max(0.45 * a.carrot)),
            BoneKind::UpperLeg(s) => {
                let ph = 1.0 - a.spur;
                let jab = if a.spur > 0.0 { (ph * std::f32::consts::TAU).sin() * 0.55 } else { 0.0 };
                Quat::from_rotation_z(s * (0.8 + jab)) * Quat::from_rotation_x(0.8)
            }
            BoneKind::LowerLeg(s) => Quat::from_rotation_z(-s * 0.35) * Quat::from_rotation_x(-0.55),
            BoneKind::Torso => Quat::from_rotation_y(0.2 * a.look) * Quat::from_rotation_x(0.08 + 0.18 * run + 0.05 * (a.phase * 2.0).sin() * run),
            BoneKind::Head => Quat::from_rotation_y((0.6 * a.look).clamp(-1.2, 1.2)) * Quat::from_rotation_x(-0.12 * run + 0.4 * a.nod),
            // Left hand on the reins, out in front.
            // ...or, holding out the carrot pole (Shift), arm reaching forward and up.
            BoneKind::UpperArm(s) if s > 0.0 => Quat::from_rotation_x(-0.35 - 0.95 * a.carrot),
            BoneKind::LowerArm(s) if s > 0.0 => Quat::from_rotation_x(-0.3 + 0.2 * a.carrot),
            // Right arm: pistol held up, snaps forward to aim and kicks back on firing.
            BoneKind::UpperArm(_) => Quat::from_rotation_x(-0.3 - 0.9 * a.shoot.min(1.0) + 0.04 * (t * 3.0).sin()),
            BoneKind::LowerArm(_) => Quat::from_rotation_x(-0.5 + 0.4 * a.shoot.min(1.0)),
            BoneKind::PalmR | BoneKind::Hips | BoneKind::Foot(_) => continue,
        };
        if std::env::var("HORSE_RAWPOSE").is_ok() {
            continue;
        }
        let q = flip();
        rotate_in_scene(e, b.scene, q * r * q.inverse(), &parents, &mut tfs);
    }
    // Park the hips on the saddle whatever the clip does with the root.
    for (e, b) in &bones {
        if b.kind != BoneKind::Hips || b.base.is_none() {
            continue;
        }
        let hips = in_scene(e, b.scene, &parents, &tfs).translation;
        if let Ok(mut st) = tfs.get_mut(b.scene) {
            let target = SEAT - st.rotation * (st.scale * Vec3::from(hips));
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
