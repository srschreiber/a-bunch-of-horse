//! "Real Horse": a man on all fours in a brown body suit and a rubber horse mask. The mask is the game's own
//! horse's head, cut off at the neck (mane included); so is the tail.

use bevy::asset::RenderAssetUsages;
use bevy::gltf::{Gltf, GltfMesh};
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

use crate::real::Species;

/// What the pieces of the horse model are, in the file's order.
const HAIR: usize = 1;
const HOOVES: usize = 4;

#[derive(Resource, Default)]
pub struct Costume {
    /// The mask's pieces, with which part of the horse each one is.
    pub mask: Vec<(usize, Handle<Mesh>)>,
    pub mane: Handle<Mesh>,
    pub tail: Handle<Mesh>,
}

/// Cuts them out once the horse model has loaded.
pub fn sew(mut kit: ResMut<Costume>, rm: Res<crate::real::RealModels>, gltfs: Res<Assets<Gltf>>, parts: Res<Assets<GltfMesh>>, mut meshes: ResMut<Assets<Mesh>>) {
    if !kit.mask.is_empty() {
        return;
    }
    let Some(prims) = gltfs.get(rm.horse()).and_then(|g| g.meshes.first()).and_then(|m| parts.get(m)) else { return };
    // through the neck, square to it
    let neck = (Vec3::new(0.0, -0.0185, 0.0365), Vec3::new(0.0, -0.83, 0.55).normalize());
    // the poll goes where his own head is, muzzle forward
    let onto_head = Affine3A::from_scale_rotation_translation(Vec3::splat(175.0), Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2), Vec3::ZERO) * Affine3A::from_translation(-Vec3::new(0.0, -0.0268, 0.0410));
    let mut mask = vec![];
    for (i, p) in prims.primitives.iter().enumerate() {
        let Some(src) = meshes.get(&p.mesh) else { return };
        if i == HAIR {
            let Some(hair) = crate::hair::style(src, Species::Horse, true) else { return };
            let mane = cut(&hair, neck, onto_head);
            let dock = Vec3::new(0.0, 0.0196, 0.0310);
            let onto_rump = Affine3A::from_scale_rotation_translation(Vec3::splat(95.0), Quat::from_rotation_x(std::f32::consts::PI), Vec3::ZERO) * Affine3A::from_translation(-dock);
            let tail = cut(&hair, (Vec3::new(0.0, 0.014, 0.0), Vec3::Y), onto_rump);
            (kit.mane, kit.tail) = (meshes.add(mane), meshes.add(tail));
        } else if i != HOOVES {
            let Some(m) = crate::smooth::refine(src, 2, 0.0, None) else { return };
            let m = cut(&m, neck, onto_head);
            if m.count_vertices() > 0 {
                mask.push((i, m));
            }
        }
    }
    kit.mask = mask.into_iter().map(|(i, m)| (i, meshes.add(m))).collect();
}

/// The part of a mesh on the far side of a plane, moved somewhere else. No skeleton.
fn cut(m: &Mesh, (at, up): (Vec3, Vec3), to: Affine3A) -> Mesh {
    let v3 = |a| match m.attribute(a) {
        Some(VertexAttributeValues::Float32x3(v)) => v.iter().map(|p| Vec3::from_array(*p)).collect::<Vec<_>>(),
        _ => vec![],
    };
    let (p, n) = (v3(Mesh::ATTRIBUTE_POSITION), v3(Mesh::ATTRIBUTE_NORMAL));
    let col = match m.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(c)) => c.iter().map(|c| Vec4::from_array(*c)).collect(),
        _ => vec![Vec4::ONE; p.len()],
    };
    let all: Vec<usize> = m.indices().map(|i| i.iter().collect()).unwrap_or_default();
    let (mut op, mut on, mut oc, mut oi) = (vec![], vec![], vec![], vec![]);
    for t in all.chunks_exact(3) {
        let mut ring: Vec<(Vec3, Vec3, Vec4)> = vec![];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (da, db) = ((p[a] - at).dot(up), (p[b] - at).dot(up));
            if da >= 0.0 {
                ring.push((p[a], n[a], col[a]));
            }
            if (da >= 0.0) != (db >= 0.0) {
                let f = da / (da - db);
                ring.push((p[a].lerp(p[b], f), n[a].lerp(n[b], f), col[a].lerp(col[b], f)));
            }
        }
        let first = op.len() as u32;
        for (q, r, c) in &ring {
            op.push(to.transform_point3(*q).to_array());
            on.push(to.transform_vector3(*r).normalize_or(Vec3::Y).to_array());
            oc.push(c.to_array());
        }
        for k in 2..ring.len() as u32 {
            oi.extend([first, first + k - 1, first + k]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, op)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, on)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, oc)
        .with_inserted_indices(Indices::U32(oi))
}
