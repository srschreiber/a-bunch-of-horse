//! Horse hair: manes, forelocks and tails made of real strands, hung on extra bones that swing on springs
//! (they stream back at speed and bounce with the gallop). And the tailoring for breeds cut from the same
//! horse: the Giraffe's neck and the Long Horse's middle are the horse's skeleton pulled apart, with the
//! skin stretched evenly between the bones.
//!
//! Everything is in the Quaternius horse's own space: x = side, -y = forward, z = up, 0.048 to the ears.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::gltf::GltfMaterialName;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use rand::{Rng, SeedableRng};

use crate::data::Breed;
use crate::model::HorseAnim;
use crate::real::{find_body, RealBody, Species};

pub struct HairPlugin;

impl Plugin for HairPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (pull_apart, grow).chain())
            .add_systems(PostUpdate, (hold_apart, flow).after(bevy::app::AnimationSystems).before(bevy::transform::TransformSystems::Propagate));
    }
}

// ============================================================ stretched breeds

/// How much longer the Long Horse is, in world units.
pub const LONG: f32 = 1.75;

/// How far the far end of the stretched part moves.
fn reach(sp: Species) -> Option<Vec3> {
    match sp {
        Species::Long => Some(Vec3::new(0.0, -LONG / 75.0, 0.0)),
        Species::Giraffe => Some(Vec3::new(0.0, -0.007, 0.034)),
        _ => None,
    }
}

/// How much of that each bone (by its place in the skeleton) moves.
fn bone_share(sp: Species, j: usize) -> f32 {
    match (sp, j) {
        (Species::Long, 2) => 0.29,
        (Species::Long, 3) => 0.62,
        // chest, neck, head, front legs and the front feet
        (Species::Long, 4..=22 | 44 | 45 | 48 | 49) => 1.0,
        (Species::Giraffe, 6) => 0.25,
        (Species::Giraffe, 7) => 0.62,
        (Species::Giraffe, 8..=16) => 1.0,
        _ => 0.0,
    }
}

/// How much of it the skin at `p` should move, along the stretched part.
fn skin_share(sp: Species, p: Vec3) -> f32 {
    match sp {
        Species::Long => ((0.0095 - p.y) / 0.019).clamp(0.0, 1.0),
        Species::Giraffe => ((p - Vec3::new(0.0, -0.0149, 0.0289)).dot(Vec3::new(0.0, -0.63, 0.777)) / 0.0166).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

/// Where a stretched breed's coat markings are painted from, so they aren't stretched too.
pub fn unrolled(sp: Species, p: Vec3) -> Vec3 {
    reach(sp).map_or(p, |r| p + r * skin_share(sp, p))
}

/// Share of the stretch at a point of the skin, given the bones it hangs on.
fn share(sp: Species, p: Vec3, j: [u16; 4], w: [f32; 4]) -> f32 {
    (0..4)
        .map(|k| {
            let b = j[k] as usize;
            let along = matches!((sp, b), (Species::Long, 0..=4) | (Species::Giraffe, 5..=7));
            w[k] * if along { skin_share(sp, p) } else { bone_share(sp, b) }
        })
        .sum()
}

#[allow(clippy::type_complexity)]
fn skin(m: &Mesh) -> Option<(&Vec<[f32; 3]>, &Vec<[u16; 4]>, &Vec<[f32; 4]>)> {
    match (m.attribute(Mesh::ATTRIBUTE_POSITION)?, m.attribute(Mesh::ATTRIBUTE_JOINT_INDEX)?, m.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)?) {
        (VertexAttributeValues::Float32x3(p), VertexAttributeValues::Uint16x4(j), VertexAttributeValues::Float32x4(w)) => Some((p, j, w)),
        _ => None,
    }
}

/// The bones carry the skin along in steps; this makes up the difference so it stretches smoothly.
pub fn tailor(m: &mut Mesh, sp: Species) {
    let Some(r) = reach(sp) else { return };
    let Some((p, j, w)) = skin(m) else { return };
    let out: Vec<[f32; 3]> = (0..p.len())
        .map(|i| {
            let at = Vec3::from_array(p[i]);
            let carried: f32 = (0..4).map(|k| w[i][k] * bone_share(sp, j[i][k] as usize)).sum();
            (at + r * (share(sp, at, j[i], w[i]) - carried)).to_array()
        })
        .collect();
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, out);
}

/// A bone moved further from its parent.
#[derive(Component)]
struct Pulled {
    by: Vec3,
    /// The clip's position, and what we left it at (a clip that doesn't move this bone won't reset it).
    base: Vec3,
    left: Vec3,
}

#[derive(Component)]
struct Measured;

fn pull_apart(
    mut commands: Commands,
    skins: Query<(Entity, &SkinnedMesh), Without<Measured>>,
    binds: Res<Assets<SkinnedMeshInverseBindposes>>,
    parents: Query<&ChildOf>,
    bodies: Query<&RealBody>,
) {
    for (e, sk) in &skins {
        let Some(ib) = binds.get(&sk.inverse_bindposes) else { continue };
        commands.entity(e).try_insert(Measured);
        let Some(sp) = find_body(e, &parents, &bodies).map(|b| b.species) else { continue };
        let Some(r) = reach(sp) else { continue };
        commands.entity(e).try_insert(NoFrustumCulling);
        for (i, j) in sk.joints.iter().enumerate() {
            let up = parents.get(*j).ok().and_then(|p| sk.joints.iter().position(|x| *x == p.parent()));
            let more = bone_share(sp, i) - up.map_or(0.0, |u| bone_share(sp, u));
            if more.abs() < 1e-3 {
                continue;
            }
            let by = up.and_then(|u| ib.get(u)).map_or(r, |m| m.transform_vector3(r)) * more;
            // (several mesh pieces share these bones: inserting it again changes nothing yet)
            commands.entity(*j).try_insert_if_new(Pulled { by, base: Vec3::ZERO, left: Vec3::NAN });
        }
    }
}

fn hold_apart(mut q: Query<(&mut Pulled, &mut Transform)>) {
    for (mut p, mut t) in &mut q {
        if t.translation != p.left {
            p.base = t.translation;
        }
        t.translation = p.base + p.by;
        p.left = t.translation;
    }
}

// ============================================================ hair

/// The swinging bones: which bone they hang from (or which other swinging bone), and where.
const LOCKS: [(usize, Option<usize>, Vec3); 7] = [
    (5, None, Vec3::new(0.0, -0.0130, 0.0372)),
    (6, None, Vec3::new(0.0, -0.0160, 0.0390)),
    (7, None, Vec3::new(0.0, -0.0205, 0.0420)),
    (8, None, Vec3::new(0.0, -0.0260, 0.0458)),
    // the tail, in three lengths
    (33, None, Vec3::new(0.0, 0.0200, 0.0315)),
    (33, Some(4), Vec3::new(0.0, 0.0215, 0.0240)),
    (33, Some(5), Vec3::new(0.0, 0.0215, 0.0165)),
];
/// Bones in the horse's skeleton; the swinging ones are added after them.
const BONES: usize = 50;

#[derive(Component)]
struct Groomed;

/// A lock of hair's bone.
#[derive(Component)]
struct Lock {
    root: Entity,
    i: usize,
    rest: Quat,
    /// Which way it hangs (world space), and how fast that's changing.
    dir: Vec3,
    vel: Vec3,
}

/// Zebras keep their own short, bristly mane.
fn flowing(b: Breed) -> bool {
    b != Breed::Zebra
}

#[allow(clippy::too_many_arguments)]
fn grow(
    mut commands: Commands,
    q: Query<(Entity, &SkinnedMesh, &GltfMaterialName, &Mesh3d), Without<Groomed>>,
    mut binds: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    parents: Query<&ChildOf>,
    bodies: Query<&RealBody>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cache: Local<HashMap<(Species, bool), Handle<Mesh>>>,
    mut poses: Local<Option<Handle<SkinnedMeshInverseBindposes>>>,
) {
    for (e, sk, name, mesh) in &q {
        let body = if name.0 == "Hair" { find_body(e, &parents, &bodies) } else { None };
        let Some(body) = body.filter(|b| b.species.horsey()) else {
            commands.entity(e).try_insert(Groomed);
            continue;
        };
        let Some(ib) = binds.get(&sk.inverse_bindposes).map(|b| b.to_vec()) else { continue };
        commands.entity(e).try_insert(Groomed);
        if ib.len() != BONES {
            warn!("[horse] the horse model has {} bones, not {BONES}: no hair", ib.len());
            continue;
        }
        let key = (body.species, flowing(body.breed));
        let hair = match cache.get(&key) {
            Some(h) => h.clone(),
            None => {
                let Some(m) = meshes.get(&mesh.0).and_then(|src| style(src, key.0, key.1)) else { continue };
                let h = meshes.add(m);
                cache.insert(key, h.clone());
                h
            }
        };
        let pose = poses
            .get_or_insert_with(|| {
                let mut all = ib.clone();
                all.extend(LOCKS.iter().map(|l| Mat4::from_translation(-l.2)));
                binds.add(SkinnedMeshInverseBindposes::from(all))
            })
            .clone();
        let mut joints = sk.joints.clone();
        for (i, (bone, up, at)) in LOCKS.iter().enumerate() {
            let t = match up {
                Some(u) => Transform::from_translation(*at - LOCKS[*u].2),
                None => Transform::from_matrix(ib[*bone] * Mat4::from_translation(*at)),
            };
            let lock = commands.spawn((t, Visibility::default(), Lock { root: body.root, i, rest: t.rotation, dir: Vec3::NEG_Y, vel: Vec3::ZERO })).id();
            let onto = up.map_or(joints[*bone], |u| joints[BONES + u]);
            commands.entity(onto).add_child(lock);
            joints.push(lock);
        }
        commands.entity(e).try_insert((Mesh3d(hair), SkinnedMesh { inverse_bindposes: pose, joints }, NoFrustumCulling));
    }
}

/// Gravity, wind and the bounce of the gallop.
fn flow(time: Res<Time>, roots: Query<(&HorseAnim, &GlobalTransform)>, globals: Query<&GlobalTransform>, mut q: Query<(&mut Lock, &mut Transform, &ChildOf)>) {
    let dt = time.delta_secs().min(0.033);
    let t = time.elapsed_secs();
    for (mut l, mut tr, up) in &mut q {
        let Ok((a, g)) = roots.get(l.root) else { continue };
        let Ok(bone) = globals.get(up.parent()) else { continue };
        let turn = g.rotation();
        let (back, side) = (turn * Vec3::NEG_Z, turn * Vec3::X);
        let run = (a.speed / 30.0).clamp(0.0, 1.5);
        let tail = l.i >= 4;
        let far = if tail { (l.i - 4) as f32 } else { 0.0 };
        let wind = if tail { 1.15 + 0.3 * far } else { 0.95 };
        let k = l.i as f32;
        let flap = (t * 11.0 - k * 1.1).sin() * 0.14 * run;
        let sway = (t * 7.3 - far * 1.2 + k * 0.4).sin() * (0.05 + 0.13 * run) - a.lean * 0.8;
        let bounce = (a.phase * 2.0 - far * 0.9).sin() * 0.28 * run.min(1.0);
        let want = (Vec3::NEG_Y * (1.0 - bounce) + back * (wind * run + flap) + side * sway).normalize();
        let stiff = if tail { 70.0 - 16.0 * far } else { 80.0 };
        let (d, v) = (l.dir, l.vel);
        l.vel += ((want - d) * stiff - v * 7.0) * dt;
        let v = l.vel;
        l.dir = (d + v * dt).normalize_or(Vec3::NEG_Y);
        let local = (bone.rotation() * l.rest).inverse() * l.dir;
        tr.rotation = l.rest * Quat::from_rotation_arc(Vec3::NEG_Z, local.normalize_or(Vec3::NEG_Z));
    }
}

struct Wig {
    sp: Species,
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Wig {
    /// One tapering strand. `path(t)` is its middle, `hold(t)` the bones it follows there.
    fn strand(&mut self, width: f32, shade: f32, moved: Vec3, face: Vec3, path: impl Fn(f32) -> Vec3, hold: impl Fn(f32) -> ([u16; 4], [f32; 4])) {
        const N: usize = 6;
        let first = self.pos.len() as u32;
        let r = reach(self.sp).unwrap_or_default();
        for n in 0..=N {
            let t = n as f32 / N as f32;
            let p = path(t);
            let along = (path((t + 0.02).min(1.0)) - path((t - 0.02).max(0.0))).normalize_or(Vec3::NEG_Z);
            let side = along.cross(face).normalize_or(Vec3::Y) * width * (1.0 - t.powi(3)) * (0.7 + 0.6 * t);
            let (j, w) = hold(t);
            // the strand moves with its root; its bones may already take it part of the way
            let carried: f32 = (0..4)
                .map(|k| {
                    let b = j[k] as usize;
                    w[k] * bone_share(self.sp, if b >= BONES { LOCKS[b - BONES].0 } else { b })
                })
                .sum();
            let at = p + moved - r * carried;
            let c = shade * (0.72 + 0.4 * t);
            for s in [-1.0, 1.0] {
                self.pos.push((at + side * s).to_array());
                self.nor.push((face + side.normalize_or_zero() * s * 0.45).normalize().to_array());
                self.col.push([c, c, c, 1.0]);
                self.joints.push(j);
                self.weights.push(w);
            }
            if n < N {
                let i = first + 2 * n as u32;
                self.idx.extend([i, i + 1, i + 2, i + 2, i + 1, i + 3]);
            }
        }
    }
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The model's own mane stays as the thick part on the crest; its tail is cut off at the dock. Then the strands.
pub fn style(src: &Mesh, sp: Species, mane: bool) -> Option<Mesh> {
    let m = crate::smooth::refine(src, 2, 0.0, None)?;
    let (p, j, w) = skin(&m)?;
    let (p, j, w) = (p.clone(), j.clone(), w.clone());
    let VertexAttributeValues::Float32x3(n) = m.attribute(Mesh::ATTRIBUTE_NORMAL)? else { return None };
    let n = n.clone();
    let all: Vec<u32> = m.indices()?.iter().map(|i| i as u32).collect();
    let idx: Vec<u32> = all.chunks_exact(3).filter(|t| t.iter().all(|i| p[*i as usize][1] < 0.0 || p[*i as usize][2] > 0.0285)).flatten().copied().collect();
    let mut cut = m.clone();
    tailor(&mut cut, sp);
    let base = skin(&cut)?.0.clone();
    let mut wig = Wig { sp, pos: base, nor: n, col: vec![[0.75, 0.75, 0.75, 1.0]; p.len()], joints: j.clone(), weights: w.clone(), idx };
    let r = reach(sp).unwrap_or_default();
    let mut rng = rand::rngs::StdRng::seed_from_u64(1876);
    let nearest = |at: Vec3| (0..p.len()).min_by(|a, b| Vec3::from_array(p[*a]).distance_squared(at).total_cmp(&Vec3::from_array(p[*b]).distance_squared(at))).unwrap_or(0);

    if mane {
        // the crest, from the withers to between the ears
        const CREST: [Vec2; 5] = [Vec2::new(-0.0128, 0.0371), Vec2::new(-0.0160, 0.0392), Vec2::new(-0.0195, 0.0413), Vec2::new(-0.0232, 0.0437), Vec2::new(-0.0262, 0.0458)];
        let count = if sp == Species::Giraffe { 620 } else { 340 };
        for i in 0..count {
            let u = (i as f32 + rng.gen::<f32>()) / count as f32;
            let s = u * 3.999;
            let c = CREST[s as usize].lerp(CREST[s as usize + 1], s.fract());
            let root = Vec3::new(rng.gen_range(-0.0007..0.0007), c.x, c.y);
            let v = nearest(root);
            let (rj, rw) = (j[v], w[v]);
            let moved = r * share(sp, root, rj, rw);
            let lock = match u {
                u if u < 0.2 => 0usize,
                u if u < 0.5 => 1,
                u if u < 0.86 => 2,
                _ => 3,
            };
            // most of it falls on one side, like it's been brushed
            let side = if rng.gen_bool(0.72) { 1.0f32 } else { -1.0 };
            // strands gather into locks
            let clump = ((u * 46.0).floor() * 12.9898).sin() * 0.5 + 0.5;
            let len = (0.0085 + 0.0035 * clump + rng.gen_range(-0.0008..0.0008)) * (1.0 - 0.35 * ease((u - 0.75) * 4.0));
            let out = 0.0050 - 0.0014 * u + rng.gen_range(0.0..0.0007);
            let lean = rng.gen_range(0.0006..0.0022) + 0.0012 * (clump - 0.5);
            let big = rw.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |x| x.0);
            wig.strand(
                rng.gen_range(0.00022..0.00042),
                rng.gen_range(0.72..1.2) * (0.9 + 0.2 * clump),
                moved,
                Vec3::new(side * 0.85, 0.1, 0.5).normalize(),
                |t| root + Vec3::new(side * out * (1.0 - (1.0 - t).powi(3)), lean * t, 0.0016 * (t * 5.0).min(1.0) * (1.0 - t) - len * t.powf(1.3)),
                |t| {
                    let k = ease(t * 1.15 - 0.05) * 0.92;
                    ([rj[big], (BONES + lock) as u16, 0, 0], [1.0 - k, k, 0.0, 0.0])
                },
            );
        }
        // forelock
        for _ in 0..46 {
            let root = Vec3::new(rng.gen_range(-0.0011..0.0011), rng.gen_range(-0.0275..-0.0258), 0.0457);
            let (len, fan) = (rng.gen_range(0.004..0.0072), rng.gen_range(-0.0012..0.0012f32));
            wig.strand(
                rng.gen_range(0.0002..0.00036),
                rng.gen_range(0.75..1.2),
                r * bone_share(sp, 8),
                Vec3::new(fan * 200.0, -0.7, 0.7).normalize(),
                |t| root + Vec3::new(fan * t, -len * 0.85 * t, 0.0012 * (1.0 - t) * (t * 4.0).min(1.0) - len * 0.62 * t * t),
                |_| ([8, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]),
            );
        }
    }

    // tail
    for _ in 0..240 {
        let a = rng.gen_range(0.0..std::f32::consts::TAU);
        let q = rng.gen::<f32>().sqrt();
        let root = Vec3::new(a.cos() * 0.0013 * q, 0.0196 + a.sin() * 0.0009 * q, rng.gen_range(0.0290..0.0322));
        let len = rng.gen_range(0.0165..0.0255);
        let fan = Vec2::new(a.cos(), a.sin()) * 0.0019 * q;
        wig.strand(
            rng.gen_range(0.00024..0.00046),
            rng.gen_range(0.7..1.2),
            Vec3::ZERO,
            Vec3::new(a.cos(), a.sin() + 0.35, 0.25).normalize(),
            |t| root + Vec3::new(fan.x * (t * 2.6).sin().max(0.1 * t), 0.0016 * ease(t * 3.0) + fan.y * (t * 2.6).sin(), -len * t),
            |t| {
                // down the chain: the dock, then each length of tail in turn
                let f = ((0.0315 - (root.z - len * t)) / 0.0075 + 0.5).clamp(0.0, 3.0);
                let mut ww = [0f32; 4];
                let i = (f as usize).min(2);
                ww[i] = 1.0 - (f - i as f32);
                ww[i + 1] = f - i as f32;
                ([33, BONES as u16 + 4, BONES as u16 + 5, BONES as u16 + 6], ww)
            },
        );
    }
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, wig.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, wig.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, wig.col)
            .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(wig.joints))
            .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, wig.weights)
            .with_inserted_indices(Indices::U32(wig.idx)),
    )
}

// ============================================================ the Greaser

/// The regent: hair combed up off the neck and forward into an enormous roll, every strand of it.
/// (Thousandths of a unit, in the horse's space, like the blinders.)
pub fn pompadour() -> Mesh {
    use std::f32::consts::{PI, TAU};
    // down the middle of the roll: where, how wide, how tall
    const SPINE: [(f32, f32, f32, f32); 7] = [
        (-17.0, 41.0, 2.4, 2.6),
        (-20.5, 44.6, 4.2, 4.4),
        (-26.0, 48.0, 5.5, 6.0),
        (-32.0, 51.4, 6.2, 6.6),
        (-38.0, 55.0, 6.2, 6.3),
        (-44.5, 56.4, 6.0, 6.1),
        (-50.5, 56.8, 5.3, 5.4),
    ];
    let at = |t: f32| {
        let s = t.clamp(0.0, 1.0) * (SPINE.len() - 1) as f32;
        let i = (s as usize).min(SPINE.len() - 2);
        let f = s - i as f32;
        let g = |k: usize| SPINE[k.min(SPINE.len() - 1)];
        let (a, b, c, d) = (g(i.saturating_sub(1)), g(i), g(i + 1), g(i + 2));
        let cr = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (c - a) * f + (2.0 * a - 5.0 * b + 4.0 * c - d) * f * f + (3.0 * b - a - 3.0 * c + d) * f * f * f);
        (Vec3::new(0.0, cr(a.0, b.0, c.0, d.0), cr(a.1, b.1, c.1, d.1)), cr(a.2, b.2, c.2, d.2), cr(a.3, b.3, c.3, d.3))
    };
    // comb marks: many fine ones, gathered into locks
    let comb = |th: f32| 0.5 * (th * 9.0 + 0.6).sin() + 0.3 * (th * 23.0 + 2.0).sin() + 0.2 * (th * 47.0).sin();
    // the surface: round the roll by `th`, along it by `t`, `lift` off it
    let skin = |t: f32, th: f32, lift: f32| {
        let (c, w, h) = at(t);
        // rolled under at the front
        let end = ((t - 0.86) / 0.14).clamp(0.0, 1.0);
        let round = (1.0 - end * end).max(0.0).sqrt();
        let r = round * (1.0 + 0.05 * comb(th)) + lift;
        let turn = th;
        c + Vec3::new(turn.sin() * w * r, 0.0, turn.cos() * h * r)
    };
    const A: usize = 220;
    const L: usize = 64;
    let (mut pos, mut nor, mut col, mut idx) = (vec![], vec![], vec![], vec![]);
    for l in 0..=L {
        // close together where it rounds off
        let t = 1.0 - (1.0 - l as f32 / L as f32).powf(1.6);
        for a in 0..=A {
            let th = a as f32 / A as f32 * TAU;
            let p = skin(t, th, 0.0);
            let (da, dl) = (skin(t, th + 0.006, 0.0) - skin(t, th - 0.006, 0.0), skin(t + 0.004, th, 0.0) - skin(t - 0.004, th, 0.0));
            let out = p - at(t).0;
            let n = da.cross(dl).normalize_or(Vec3::NEG_Y);
            pos.push(p.to_array());
            nor.push((if n.dot(out + Vec3::NEG_Y * 0.5) < 0.0 { -n } else { n }).to_array());
            let c = 0.75 + 0.55 * comb(th);
            col.push([c, c, c, 1.0]);
            if l < L && a < A {
                let i = (l * (A + 1) + a) as u32;
                let j = i + A as u32 + 1;
                idx.extend([i, i + 1, j, j, i + 1, j + 1]);
            }
        }
    }
    let mut rng = rand::rngs::StdRng::seed_from_u64(1957);
    const N: usize = 9;
    for k in 0..1500 {
        let th = rng.gen_range(-PI..PI);
        // some don't lie flat
        let stray = k % 16 == 0;
        let from = rng.gen_range(-0.05..0.7f32).max(0.0);
        let to = (from + rng.gen_range(0.25..0.55)).min(0.985);
        let (lift, drift, width, shade) = (rng.gen_range(0.004..0.03) + if stray { 0.05 } else { 0.0 }, rng.gen_range(-0.12..0.12f32), rng.gen_range(0.09..0.2), rng.gen_range(0.45..2.1f32));
        let first = pos.len() as u32;
        for n in 0..=N {
            let u = n as f32 / N as f32;
            let t = from + (to - from) * u;
            let th = th + drift * u;
            let p = skin(t, th, lift * (u * PI).sin().max(0.0) + if stray { 0.08 * u * u } else { 0.0 });
            let out = (p - at(t).0).normalize_or(Vec3::Z);
            let along = skin(t + 0.01, th, 0.0) - skin(t - 0.01, th, 0.0);
            let side = along.cross(out).normalize_or(Vec3::X);
            for s in [-1.0f32, 1.0] {
                pos.push((p + side * s * width * (1.0 - u.powi(4)) * (0.3 + 0.7 * (u * 6.0).min(1.0))).to_array());
                nor.push((out + side * s * 0.5).normalize().to_array());
                col.push([shade, shade, shade, 1.0]);
            }
            if n < N {
                let i = first + 2 * n as u32;
                idx.extend([i, i + 1, i + 2, i + 2, i + 1, i + 3]);
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
        .scaled_by(Vec3::splat(0.001))
}
