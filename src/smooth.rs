//! Load-time mesh refinement for the low-poly animal / rider models.
//!
//! The Quaternius models are flat-shaded and a few thousand triangles. This welds each primitive,
//! gives it smooth normals, then runs curved PN-triangle subdivision (interpolating: original vertices
//! stay put, so hooves stay on the ground and nothing shrinks) and carries the skin weights along.
//! Two levels = 16x the triangles with rounded silhouettes instead of facets.
//! Optionally bakes a subtle dappled coat into vertex colours.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

struct Verts {
    pos: Vec<Vec3>,
    nrm: Vec<Vec3>,
    uv: Option<Vec<Vec2>>,
    col: Option<Vec<Vec4>>,
    joints: Option<Vec<[u16; 4]>>,
    weights: Option<Vec<Vec4>>,
}

/// Refine `src` by `levels` PN-triangle subdivisions. `dapple` > 0 bakes coat variation into
/// vertex colours (multiplied with the material colour). Returns None for meshes we can't handle.
pub fn refine(src: &Mesh, levels: u32, dapple: f32, paint: Option<Paint>) -> Option<Mesh> {
    if src.primitive_topology() != PrimitiveTopology::TriangleList {
        return None;
    }
    let pos: Vec<Vec3> = match src.attribute(Mesh::ATTRIBUTE_POSITION)? {
        VertexAttributeValues::Float32x3(p) => p.iter().map(|a| Vec3::from_array(*a)).collect(),
        _ => return None,
    };
    let idx: Vec<u32> = match src.indices() {
        Some(Indices::U16(i)) => i.iter().map(|&x| x as u32).collect(),
        Some(Indices::U32(i)) => i.clone(),
        None => (0..pos.len() as u32).collect(),
    };
    let uv = match src.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(u)) => Some(u.iter().map(|a| Vec2::from_array(*a)).collect::<Vec<_>>()),
        _ => None,
    };
    let col = match src.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(c)) => Some(c.iter().map(|a| Vec4::from_array(*a)).collect::<Vec<_>>()),
        _ => None,
    };
    let joints = match src.attribute(Mesh::ATTRIBUTE_JOINT_INDEX) {
        Some(VertexAttributeValues::Uint16x4(j)) => Some(j.clone()),
        _ => None,
    };
    let weights = match src.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT) {
        Some(VertexAttributeValues::Float32x4(w)) => Some(w.iter().map(|a| Vec4::from_array(*a)).collect::<Vec<_>>()),
        _ => None,
    };
    if joints.is_some() != weights.is_some() {
        return None;
    }

    // ---- weld by position (flat shading duplicates every corner)
    let mut map: HashMap<[i32; 3], u32> = HashMap::new();
    let mut remap = vec![0u32; pos.len()];
    let mut v = Verts { pos: vec![], nrm: vec![], uv: uv.as_ref().map(|_| vec![]), col: col.as_ref().map(|_| vec![]), joints: joints.as_ref().map(|_| vec![]), weights: weights.as_ref().map(|_| vec![]) };
    for (i, p) in pos.iter().enumerate() {
        let key = [(p.x * 1e4).round() as i32, (p.y * 1e4).round() as i32, (p.z * 1e4).round() as i32];
        let n = *map.entry(key).or_insert_with(|| {
            v.pos.push(*p);
            if let (Some(d), Some(s)) = (v.uv.as_mut(), uv.as_ref()) {
                d.push(s[i]);
            }
            if let (Some(d), Some(s)) = (v.col.as_mut(), col.as_ref()) {
                d.push(s[i]);
            }
            if let (Some(d), Some(s)) = (v.joints.as_mut(), joints.as_ref()) {
                d.push(s[i]);
            }
            if let (Some(d), Some(s)) = (v.weights.as_mut(), weights.as_ref()) {
                d.push(s[i]);
            }
            (v.pos.len() - 1) as u32
        });
        remap[i] = n;
    }
    let mut tris: Vec<[u32; 3]> = idx
        .chunks_exact(3)
        .map(|t| [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]])
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .collect();
    v.nrm = normals(&v.pos, &tris);

    for _ in 0..levels {
        tris = subdivide(&mut v, &tris);
        v.nrm = normals(&v.pos, &tris);
    }

    if dapple > 0.0 {
        let (lo, hi) = v.pos.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
        let scale = 9.0 / (hi - lo).length().max(1e-4);
        let cols = v.col.get_or_insert_with(|| vec![Vec4::ONE; v.pos.len()]);
        for (c, p) in cols.iter_mut().zip(&v.pos) {
            let q = (*p - lo) * scale;
            let n = noise3(q) * 0.6 + noise3(q * 2.7 + 11.0) * 0.4; // 0..1
            let k = 1.0 + (n - 0.5) * 2.0 * dapple;
            *c = Vec4::new(c.x * k, c.y * k, c.z * k, c.w);
        }
    }

    if let Some(pt) = paint {
        let cols = v.col.get_or_insert_with(|| vec![Vec4::ONE; v.pos.len()]);
        for (c, p) in cols.iter_mut().zip(&v.pos) {
            let k = c.x; // dapple shade from above (grey)
            let rgb = pt.color_at(*p) * k;
            *c = Vec4::new(rgb.x, rgb.y, rgb.z, c.w);
        }
    }

    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, v.pos.iter().map(|p| p.to_array()).collect::<Vec<_>>());
    out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, v.nrm.iter().map(|p| p.to_array()).collect::<Vec<_>>());
    if let Some(u) = v.uv {
        out.insert_attribute(Mesh::ATTRIBUTE_UV_0, u.iter().map(|p| p.to_array()).collect::<Vec<_>>());
    }
    if let Some(c) = v.col {
        out.insert_attribute(Mesh::ATTRIBUTE_COLOR, c.iter().map(|p| p.to_array()).collect::<Vec<_>>());
    }
    if let (Some(j), Some(w)) = (v.joints, v.weights) {
        out.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(j));
        out.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, w.iter().map(|p| p.to_array()).collect::<Vec<_>>());
    }
    out.insert_indices(Indices::U32(tris.into_iter().flatten().collect()));
    Some(out)
}

/// Area-weighted smooth vertex normals.
fn normals(pos: &[Vec3], tris: &[[u32; 3]]) -> Vec<Vec3> {
    let mut n = vec![Vec3::ZERO; pos.len()];
    for t in tris {
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let f = (b - a).cross(c - a);
        for &i in t {
            n[i as usize] += f;
        }
    }
    n.into_iter().map(|x| x.normalize_or(Vec3::Y)).collect()
}

/// One PN-triangle level: each edge gets a midpoint lifted onto the cubic patch implied by its
/// endpoint normals (boundary edges stay straight so neighbouring primitives still meet).
fn subdivide(v: &mut Verts, tris: &[[u32; 3]]) -> Vec<[u32; 3]> {
    let key = |a: u32, b: u32| if a < b { (a, b) } else { (b, a) };
    let mut count: HashMap<(u32, u32), u8> = HashMap::new();
    for t in tris {
        for k in 0..3 {
            *count.entry(key(t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    let mut mid: HashMap<(u32, u32), u32> = HashMap::with_capacity(count.len());
    let mut out = Vec::with_capacity(tris.len() * 4);
    for t in tris {
        let mut m = [0u32; 3];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let e = key(a, b);
            m[k] = *mid.entry(e).or_insert_with(|| {
                let (ia, ib) = (a as usize, b as usize);
                let (pa, pb, na, nb) = (v.pos[ia], v.pos[ib], v.nrm[ia], v.nrm[ib]);
                let mut p = (pa + pb) * 0.5;
                if count[&e] == 2 {
                    let w_ab = (pb - pa).dot(na);
                    let w_ba = (pa - pb).dot(nb);
                    p -= (na * w_ab + nb * w_ba) / 8.0;
                }
                v.pos.push(p);
                v.nrm.push((na + nb).normalize_or(na));
                if let Some(u) = v.uv.as_mut() {
                    let x = (u[ia] + u[ib]) * 0.5;
                    u.push(x);
                }
                if let Some(c) = v.col.as_mut() {
                    let x = (c[ia] + c[ib]) * 0.5;
                    c.push(x);
                }
                if let (Some(j), Some(w)) = (v.joints.as_mut(), v.weights.as_mut()) {
                    let (nj, nw) = blend_skin(j[ia], w[ia], j[ib], w[ib]);
                    j.push(nj);
                    w.push(nw);
                }
                (v.pos.len() - 1) as u32
            });
        }
        let [a, b, c] = *t;
        let [ab, bc, ca] = m;
        out.push([a, ab, ca]);
        out.push([ab, b, bc]);
        out.push([ca, bc, c]);
        out.push([ab, bc, ca]);
    }
    out
}

/// Average two skin influences: union of joints, half of each weight, keep the strongest 4.
fn blend_skin(ja: [u16; 4], wa: Vec4, jb: [u16; 4], wb: Vec4) -> ([u16; 4], Vec4) {
    let mut acc: Vec<(u16, f32)> = Vec::with_capacity(8);
    for (j, w) in ja.iter().zip(wa.to_array()).chain(jb.iter().zip(wb.to_array())) {
        if w <= 0.0 {
            continue;
        }
        match acc.iter_mut().find(|(x, _)| x == j) {
            Some(e) => e.1 += w * 0.5,
            None => acc.push((*j, w * 0.5)),
        }
    }
    acc.sort_by(|a, b| b.1.total_cmp(&a.1));
    acc.truncate(4);
    let sum: f32 = acc.iter().map(|e| e.1).sum::<f32>().max(1e-6);
    let mut j = [0u16; 4];
    let mut w = [0f32; 4];
    for (i, (jj, ww)) in acc.iter().enumerate() {
        j[i] = *jj;
        w[i] = ww / sum;
    }
    if acc.is_empty() {
        return (ja, wa);
    }
    (j, Vec4::from_array(w))
}

fn hash3(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841) ^ (z as u32).wrapping_mul(0xcb1ab31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// Smooth 3D value noise in 0..1.
fn noise3(p: Vec3) -> f32 {
    let i = p.floor();
    let f = p - i;
    let s = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let c = |dx, dy, dz| hash3(x + dx, y + dy, z + dz);
    l(
        l(l(c(0, 0, 0), c(1, 0, 0), s.x), l(c(0, 1, 0), c(1, 1, 0), s.x), s.y),
        l(l(c(0, 0, 1), c(1, 0, 1), s.x), l(c(0, 1, 1), c(1, 1, 1), s.x), s.y),
        s.z,
    )
}

/// Breed coat markings, baked into vertex colours (the coat material is set to white).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pattern {
    Plain,
    /// Zebra: vertical body stripes, horizontal leg bands.
    Stripes,
    /// Pinto (paint horse): big irregular white patches.
    Pinto,
    /// White stockings; `tall` for feathered draft-horse feet; `blaze` = white stripe down the face, else a star.
    Socks { tall: bool, blaze: bool, hind_only: bool },
    /// Dappled: light rings over a darker coat.
    Dapple,
    /// Giraffe: brown patches with pale lines between them, pale shins.
    Giraffe,
}

#[derive(Clone, Copy, Debug)]
pub struct Paint {
    /// Linear coat colour for this primitive.
    pub base: Vec3,
    /// Linear marking colour (white patches, black stripes).
    pub mark: Vec3,
    pub pattern: Pattern,
}

impl Paint {
    /// Mesh space of the Quaternius horse: x = side, -y = forward (head), z = up, hooves at z = 0,
    /// about 0.048 tall at the ears. Everything here is in units of that height.
    fn color_at(&self, p: Vec3) -> Vec3 {
        let h = 0.048;
        let (x, y, z) = (p.x / h, p.y / h, p.z / h);
        let ss = |a: f32, b: f32, t: f32| {
            let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        let head = ss(-0.42, -0.5, y) * ss(0.55, 0.65, z);
        let m = match self.pattern {
            Pattern::Plain => 0.0,
            Pattern::Stripes => {
                // body: near-vertical stripes that bend over the back; legs: horizontal bands
                let body = (y * 50.0 + (z * 9.0).sin() * 1.3 + x * 6.0).sin();
                let legs = (z * 75.0).sin();
                let face = (z * 60.0 + y * 20.0).sin();
                let leg_k = ss(0.42, 0.3, z);
                let s = body * (1.0 - leg_k) * (1.0 - head) + legs * leg_k + face * head;
                // white belly underneath, black muzzle area handled by the Muzzle material
                let belly = ss(0.47, 0.42, z) * (1.0 - leg_k) * ss(0.12, 0.05, x.abs());
                ss(-0.05, 0.25, s) * (1.0 - belly)
            }
            Pattern::Pinto => {
                let q = p / h * 3.2 + Vec3::new(3.7, 1.3, 9.1);
                let n = noise3(q) * 0.7 + noise3(q * 2.3) * 0.3;
                let patch = ss(0.5, 0.56, n);
                // white lower legs and a bald face are common on paints
                let legs = ss(0.2, 0.14, z);
                let face = head * ss(0.06, 0.03, x.abs());
                patch.max(legs).max(face)
            }
            Pattern::Socks { tall, blaze, hind_only } => {
                let top = if tall { 0.3 } else { 0.17 };
                let hind = ss(-0.05, 0.05, y); // rump side (+y)
                let sock = ss(top, top - 0.04, z) * if hind_only { hind } else { 1.0 };
                let face = if blaze {
                    head * ss(0.05, 0.03, x.abs())
                } else {
                    // small star between the eyes
                    head * ss(0.04, 0.02, x.abs()) * ss(0.86, 0.9, z) * ss(-0.66, -0.6, y)
                };
                sock.max(face)
            }
            Pattern::Giraffe => {
                // the two nearest of a jittered grid of points: close to a tie = the line between two patches
                let q = crate::hair::unrolled(crate::real::Species::Giraffe, p) / h * 9.5;
                let cell = q.floor();
                let (mut a, mut b) = (9.0f32, 9.0f32);
                for i in 0..27 {
                    let c = cell + Vec3::new((i % 3 - 1) as f32, (i / 3 % 3 - 1) as f32, (i / 9 - 1) as f32);
                    let (cx, cy, cz) = (c.x as i32, c.y as i32, c.z as i32);
                    let at = c + Vec3::new(hash3(cx, cy, cz), hash3(cx + 57, cy, cz), hash3(cx, cy + 91, cz)) * 0.8 + 0.1;
                    let d = at.distance(q);
                    if d < a {
                        (a, b) = (d, a);
                    } else {
                        b = b.min(d);
                    }
                }
                ss(0.17, 0.07, b - a).max(ss(0.3, 0.2, z)).max(head * 0.55)
            }
            Pattern::Dapple => {
                let q = p / h * 14.0;
                let n = noise3(q);
                // ring-ish light spots on the barrel and rump, fading toward the legs and head
                let spots = ss(0.55, 0.68, n) * ss(0.4, 0.55, z) * (1.0 - head);
                spots * 0.55
            }
        };
        self.base.lerp(self.mark, m)
    }
}