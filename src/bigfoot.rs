//! Bigfoot's looks: the rigged Man model, bulked up, given long arms and enormous feet, and covered in
//! real (geometry) fur that moves with the skeleton. Where he runs and who he flattens: props.rs.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::gltf::{Gltf, GltfAssetLabel, GltfMaterialName};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use rand::{Rng, SeedableRng};

use crate::props::Bigfoot;

const FILE: &str = "models/rider.glb";
/// Clips: chasing / running off, celebrating.
const CLIPS: [&str; 2] = ["HumanArmature|Man_Run", "HumanArmature|Man_Clapping"];

pub struct BigfootPlugin;

impl Plugin for BigfootPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Model>()
            .add_systems(PostUpdate, (hook, fur, proportions).before(bevy::app::AnimationSystems))
            .add_systems(Update, act);
    }
}

#[derive(Resource)]
struct Model {
    gltf: Handle<Gltf>,
    graph: Option<(Handle<AnimationGraph>, Vec<AnimationNodeIndex>)>,
    coat: Handle<StandardMaterial>,
    meshes: HashMap<AssetId<Mesh>, Handle<Mesh>>,
}

impl FromWorld for Model {
    fn from_world(w: &mut World) -> Self {
        let coat = w.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.9, reflectance: 0.2, emissive: LinearRgba::rgb(0.016, 0.009, 0.005), cull_mode: None, ..default() });
        Model { gltf: w.resource::<AssetServer>().load(FILE), graph: None, coat, meshes: default() }
    }
}

/// The scene hangs off this, under the Bigfoot entity.
#[derive(Component)]
struct Body;

/// His animation player: the Bigfoot it belongs to and the clip it's on.
#[derive(Component)]
struct Player(Entity, usize);

pub fn build(c: &mut ChildSpawnerCommands, server: &AssetServer) {
    c.spawn((
        WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(FILE))),
        // he runs hunched forward
        Transform::from_rotation(Quat::from_rotation_x(0.22)).with_scale(Vec3::splat(1.1)),
        Visibility::default(),
        Body,
    ));
}

fn owner(mut e: Entity, parents: &Query<&ChildOf>, bodies: &Query<&ChildOf, With<Body>>) -> Option<Entity> {
    loop {
        if let Ok(root) = bodies.get(e) {
            return Some(root.parent());
        }
        e = parents.get(e).ok()?.parent();
    }
}

fn hook(mut commands: Commands, mut m: ResMut<Model>, gltfs: Res<Assets<Gltf>>, mut graphs: ResMut<Assets<AnimationGraph>>, added: Query<Entity, Added<AnimationPlayer>>, parents: Query<&ChildOf>, bodies: Query<&ChildOf, With<Body>>) {
    if m.graph.is_none() {
        let Some(g) = gltfs.get(&m.gltf) else { return };
        let clips: Vec<_> = CLIPS.iter().map(|n| g.named_animations.get(*n).cloned().unwrap_or_default()).collect();
        let (graph, nodes) = AnimationGraph::from_clips(clips);
        m.graph = Some((graphs.add(graph), nodes));
    }
    let Some((graph, nodes)) = &m.graph else { return };
    for p in &added {
        let Some(root) = owner(p, &parents, &bodies) else { continue };
        let mut player = AnimationPlayer::default();
        player.play(nodes[0]).repeat().set_speed(1.5);
        commands.entity(p).insert((AnimationGraphHandle(graph.clone()), player, Player(root, 0)));
    }
}

/// Run after them, applaud himself over the body, run off.
fn act(m: Res<Model>, feet: Query<&Bigfoot>, mut players: Query<(&mut AnimationPlayer, &mut Player)>) {
    let Some((_, nodes)) = &m.graph else { return };
    for (mut ap, mut p) in &mut players {
        let Ok(b) = feet.get(p.0) else { continue };
        let want = b.celebrating() as usize;
        if want != p.1 {
            p.1 = want;
            ap.stop_all();
            ap.play(nodes[want]).repeat().set_speed(if want == 0 { 1.5 } else { 1.8 });
        }
    }
}

/// Long heavy arms, enormous feet, small head. (The clips don't animate bone scale.)
fn proportions(mut bones: Query<(Entity, &Name, &mut Transform), Added<Name>>, parents: Query<&ChildOf>, bodies: Query<&ChildOf, With<Body>>) {
    for (e, name, mut tr) in &mut bones {
        let k = match name.as_str() {
            "UpperArm.L" | "UpperArm.R" => 1.28,
            "Foot.L" | "Foot.R" => 1.7,
            "Head" => 0.92,
            _ => continue,
        };
        if owner(e, &parents, &bodies).is_some() {
            tr.scale = Vec3::splat(k);
        }
    }
}

fn fur(mut commands: Commands, mut m: ResMut<Model>, mut meshes: ResMut<Assets<Mesh>>, added: Query<(Entity, &GltfMaterialName, &Mesh3d), Added<GltfMaterialName>>, parents: Query<&ChildOf>, bodies: Query<&ChildOf, With<Body>>) {
    for (e, name, mesh) in &added {
        if owner(e, &parents, &bodies).is_none() {
            continue;
        }
        let id = mesh.0.id();
        let hairy = match m.meshes.get(&id) {
            Some(h) => h.clone(),
            None => {
                let Some(out) = meshes.get(&mesh.0).and_then(|src| coat(src, &name.0)) else { continue };
                let h = meshes.add(out);
                m.meshes.insert(id, h.clone());
                h
            }
        };
        commands.entity(e).insert((Mesh3d(hairy), MeshMaterial3d(m.coat.clone()), bevy::camera::visibility::NoFrustumCulling));
    }
}

/// The model's bind pose: 0.0485 tall, Z up, facing -Y, arms straight out along X.
fn coat(src: &Mesh, part: &str) -> Option<Mesh> {
    let m = crate::smooth::refine(src, 1, 0.0, None)?;
    let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { return None };
    let Some(VertexAttributeValues::Float32x3(n)) = m.attribute(Mesh::ATTRIBUTE_NORMAL) else { return None };
    let Some(VertexAttributeValues::Uint16x4(j)) = m.attribute(Mesh::ATTRIBUTE_JOINT_INDEX) else { return None };
    let Some(VertexAttributeValues::Float32x4(w)) = m.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT) else { return None };
    let idx: Vec<u32> = match m.indices()? {
        Indices::U16(i) => i.iter().map(|&x| x as u32).collect(),
        Indices::U32(i) => i.clone(),
    };
    let nor: Vec<Vec3> = n.iter().map(|a| Vec3::from_array(*a).normalize_or_zero()).collect();
    let eyes = |p: Vec3| part == "Eyes" && p.z > 0.03;
    // bare, leathery: face, palms, feet
    let bare = |p: Vec3| eyes(p) || p.z < 0.0022 || p.x.abs() > 0.0215 || (part == "Skin" && p.z > 0.0420 && p.z < 0.0456 && p.y < -0.0012 && p.x.abs() < 0.0021);
    let mut pos: Vec<Vec3> = p
        .iter()
        .zip(&nor)
        .map(|(a, n)| {
            let a = Vec3::from_array(*a);
            if bare(a) {
                return a;
            }
            // no neck to speak of
            let neck = (1.0 - ((a.z - 0.0385) / 0.0025).abs()).clamp(0.0, 1.0) * (1.0 - (a.x.abs() - 0.0025) / 0.0015).clamp(0.0, 1.0);
            if a.z > 0.0385 {
                return a + *n * (0.0003 + 0.0011 * neck);
            }
            // barrel chest, thick limbs
            let chest = (1.0 - ((a.z - 0.033) / 0.011).abs()).clamp(0.0, 1.0) * (1.0 - ((a.x.abs() - 0.005) / 0.005).clamp(0.0, 1.0));
            a + *n * (0.0006 + 0.0008 * neck) + Vec3::new(a.x * 0.2, a.y * 0.45, 0.0) * chest
        })
        .collect();
    let mut col: Vec<[f32; 4]> = p
        .iter()
        .map(|a| {
            let a = Vec3::from_array(*a);
            if eyes(a) {
                [2.2, 1.3, 0.25, 1.0]
            } else if bare(a) {
                [0.16, 0.10, 0.075, 1.0]
            } else {
                [0.052, 0.026, 0.014, 1.0]
            }
        })
        .collect();
    let (mut nor_o, mut jo, mut we, mut ix) = (nor.clone(), j.clone(), w.clone(), idx.clone());
    let mut rng = rand::rngs::StdRng::seed_from_u64(1967);
    for t in idx.chunks_exact(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let src_mid = (Vec3::from_array(p[a]) + Vec3::from_array(p[b]) + Vec3::from_array(p[c])) / 3.0;
        if bare(src_mid) {
            continue;
        }
        let area = (pos[b] - pos[a]).cross(pos[c] - pos[a]).length() * 0.5;
        let want = area * 1.1e7;
        let count = want as usize + (rng.gen::<f32>() < want.fract()) as usize;
        for _ in 0..count {
            let (mut u, mut v) = (rng.gen::<f32>(), rng.gen::<f32>());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            let k = 1.0 - u - v;
            let at = pos[a] * k + pos[b] * u + pos[c] * v;
            let n = (nor[a] * k + nor[b] * u + nor[c] * v).normalize_or_zero();
            // hangs down the body, and down the arms toward the hands
            let arm = ((at.x.abs() - 0.006) / 0.003).clamp(0.0, 1.0);
            // (swept back off the brow)
            let brow = at.z > 0.0445;
            let flow = if brow { Vec3::new(0.0, 0.9, 0.5) } else { Vec3::new(at.x.signum() * arm, 0.0, -(1.0 - arm * 0.6)) };
            let jitter = Vec3::new(rng.gen_range(-0.35..0.35), rng.gen_range(-0.35..0.35), rng.gen_range(-0.35..0.35));
            let dir = (n * 0.55 + flow * 0.9 + jitter).normalize_or_zero();
            // shaggier on the forearms, shoulders and back; short on the head
            let len = rng.gen_range(0.0014..0.0030) * if at.z > 0.041 { 0.75 } else { 1.0 };
            let side = dir.cross(n).normalize_or_zero() * rng.gen_range(0.00016..0.00030);
            let i = pos.len() as u32;
            pos.extend([at - side, at + side, at + dir * len]);
            nor_o.extend([n; 3]);
            let near = if k > u && k > v { a } else if u > v { b } else { c };
            jo.extend([j[near]; 3]);
            we.extend([w[near]; 3]);
            let shade = rng.gen_range(0.75..1.35f32);
            let root = [0.06 * shade, 0.03 * shade, 0.016 * shade, 1.0];
            let tip = [0.20 * shade, 0.10 * shade, 0.048 * shade, 1.0];
            col.extend([root, root, tip]);
            ix.extend([i, i + 1, i + 2]);
        }
    }
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor_o)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
            .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(jo))
            .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, we)
            .with_inserted_indices(Indices::U32(ix)),
    )
}
