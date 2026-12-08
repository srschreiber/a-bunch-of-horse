//! Procedural closed-loop race track: centreline samples + ribbon meshes + scenery.

use bevy::prelude::*;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::asset::RenderAssetUsages;
use rand::Rng;

use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::data::MapDef;
use crate::model::ModelAssets;
use crate::GameState;

pub const SAMPLES: usize = 1200;
/// Nominal half-width; the real one varies along the lap (`Track::hw`).
pub const HALF_WIDTH: f32 = 12.0;
/// Deathmatch: radius of the round arena (centred on the origin).
pub const ARENA_R: f32 = 130.0;
/// How far past the dirt edge you can run on the grass before an invisible limit turns you back.
pub const RUNOFF: f32 = 34.0;

#[derive(Resource)]
pub struct Track {
    pub pts: Vec<Vec2>,
    pub tan: Vec<Vec2>,
    pub cum: Vec<f32>,
    pub len: f32,
    /// Nominal half-width (HALF_WIDTH). Use `hw` / `hw_s` for the real, varying width.
    pub half_w: f32,
    /// Half-width of the dirt at each sample: it swells and pinches along the lap.
    pub hw: Vec<f32>,
    /// Height of the racing surface at each sample (hills along the lap).
    pub elev: Vec<f32>,
    /// Optional shortcuts off the main loop.
    pub branches: Vec<Branch>,
    /// Big-air ski jump on a long straight: (start s, length). Boosters up the ramp, a long flight off the lip.
    pub ramp: Option<(f32, f32)>,
    /// The boosters before it: how long the run-up is. And how far you can fly off the lip before the road bends away.
    pub run: f32,
    pub flight: f32,
    /// Where the road goes through the rock: (from, to).
    pub tunnel: Option<(f32, f32)>,
    pub crossings: Vec<crate::rail::Crossing>,
    /// Narrow stretches of hard bends: brake or drift. And wide open country, where all of it is the road.
    pub twists: Vec<(f32, f32)>,
    /// How far off the dirt you can go in the twisty bits (no cutting straight across the bends).
    pub verge: f32,
    pub open: Vec<(f32, f32)>,
    /// Crags and cliffs all round, instead of rolling hills.
    pub rugged: bool,
    /// Boulders out in the open country.
    pub rocks: Vec<Rock>,
}

pub struct Rock {
    pub pos: Vec2,
    pub r: f32,
    pub s: f32,
    pub lat: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shortcut {
    /// Much shorter but twisty, with a rickety bridge in the middle.
    GoatTrail,
    /// Longer, wide and gently curving: a top-speed build's dream.
    Highway,
    /// A plank road floating on balloons, straight across the infield. Only reachable by jumping
    /// on the trampoline beside the track; ride off its edge and you fall.
    SkyRoad,
}

impl Shortcut {
    pub fn name(self) -> &'static str {
        match self {
            Shortcut::GoatTrail => "GOAT TRAIL",
            Shortcut::Highway => "OLD HIGHWAY",
            Shortcut::SkyRoad => "SKY ROAD",
        }
    }
    pub fn blurb(self) -> &'static str {
        match self {
            Shortcut::GoatTrail => "no traffic, all corners. bring handling",
            Shortcut::Highway => "long + fast. bring top speed",
            Shortcut::SkyRoad => "no traffic up there. stay off the edges",
        }
    }
}

/// Sky road deck height above the main track where it takes off.
pub const SKY_H: f32 = 11.0;
/// Big-air ramp: length along the track and height at the lip.
pub const RAMP_LEN: f32 = 90.0;
pub const RAMP_H: f32 = 9.0;


/// A shortcut: its own (open) centreline that leaves the main track at s_a and rejoins at s_b, on side.
pub struct Branch {
    pub kind: Shortcut,
    pub pts: Vec<Vec2>,
    pub tan: Vec<Vec2>,
    pub cum: Vec<f32>,
    pub len: f32,
    pub elev: Vec<f32>,
    pub half_w: f32,
    pub s_a: f32,
    pub s_b: f32,
    pub side: f32,
}

impl Branch {
    pub fn n(&self) -> usize {
        self.pts.len()
    }
    pub fn nearest(&self, p: Vec2, hint: usize) -> usize {
        let n = self.n() as i32;
        let mut best = hint.min(self.n() - 1);
        let mut bd = f32::MAX;
        for k in -25..=25 {
            let i = hint as i32 + k;
            if i < 0 || i >= n {
                continue;
            }
            let d = self.pts[i as usize].distance_squared(p);
            if d < bd {
                bd = d;
                best = i as usize;
            }
        }
        best
    }
    pub fn project(&self, p: Vec2, i: usize) -> (f32, f32) {
        let d = p - self.pts[i];
        (d.dot(self.tan[i]), d.dot(normal(self.tan[i])))
    }
    /// Point + tangent at distance s along the branch (clamped to its ends).
    pub fn point_at(&self, s: f32) -> (Vec2, Vec2) {
        let s = s.clamp(0.0, self.len);
        let i = self.cum.partition_point(|&c| c <= s).saturating_sub(1).min(self.n() - 2);
        let f = ((s - self.cum[i]) / (self.cum[i + 1] - self.cum[i]).max(1e-4)).clamp(0.0, 1.0);
        (self.pts[i].lerp(self.pts[i + 1], f), self.tan[i].lerp(self.tan[i + 1], f).normalize())
    }
    /// Main-track distance equivalent to being s along this branch (for progress / standings).
    pub fn main_s(&self, s: f32, main_len: f32) -> f32 {
        let span = (self.s_b - self.s_a).rem_euclid(main_len);
        self.s_a + span * (s / self.len).clamp(0.0, 1.0)
    }
    /// The road surface from lateral offset a to b. It slips under the main track's dirt where they meet.
    pub fn ribbon(&self, main: Option<&Track>, a: f32, b: f32, y: f32) -> Mesh {
        let n = self.n();
        let cols = ((b - a) / 1.2).ceil().max(1.0) as u32;
        let (mut pos, mut nor, mut uv) = (vec![], vec![], vec![]);
        for i in 0..n {
            let nn = normal(self.tan[i]);
            for c in 0..=cols {
                let u = c as f32 / cols as f32;
                let q = self.pts[i] + nn * (a + (b - a) * u);
                let mut h = y + self.elev[i];
                if let Some(main) = main {
                    let j = main.nearest_global(q);
                    // how far inside the dirt's edge we are (negative = outside)
                    let d = q - main.pts[j];
                    let inside = main.hw[j] - d.dot(normal(main.tan[j])).abs();
                    if inside > -6.0 && d.length() < main.hw[j] + 8.0 {
                        // ease onto the dirt's own slope, a hair proud outside its edge and under it inside
                        let road = main.elev[j] + main.slope(j) * d.dot(main.tan[j]);
                        let k = (1.0 + inside / 6.0).clamp(0.0, 1.0);
                        h += (road + y - h) * k.sqrt() + (-inside * 0.12).clamp(-0.4, 0.06) * k.sqrt();
                    }
                }
                pos.push(v3(q, h).to_array());
                nor.push([0.0, 1.0, 0.0]);
                uv.push([u, self.cum[i] / 8.0]);
            }
        }
        let mut idx = vec![];
        let w = cols + 1;
        for k in 0..(n - 1) as u32 {
            for c in 0..cols {
                let (l0, r0, l1, r1) = (k * w + c, k * w + c + 1, (k + 1) * w + c, (k + 1) * w + c + 1);
                idx.extend_from_slice(&[l0, r0, l1, r0, r1, l1]);
            }
        }
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_indices(Indices::U32(idx))
    }
}

/// Resample a polyline at ~step m after a couple of rounds of corner-cutting smoothing.
/// A shortcut's rough outline (road edge, out, ..., back in, road edge) made smooth: it leaves and rejoins
/// running alongside the road (an S-bend out, not a kink), and the corners where it sets off across
/// country are rounded off.
fn soften(poly: Vec<Vec2>, t_in: Vec2, t_out: Vec2, step: f32) -> Vec<Vec2> {
    let n = poly.len();
    if n < 4 {
        return poly;
    }
    let (a0, b0) = (poly[0], poly[n - 1]);
    // a smooth curve (cubic B-spline) through the outline: through the road edge at each end, running along
    // the road there, and everywhere else as gentle as the outline's spacing allows
    let body = smooth_resample(poly[1..n - 1].to_vec(), step);
    let mut c = vec![a0 - t_in * 40.0, a0 - t_in * 20.0, a0, a0 + t_in * 20.0];
    c.extend(body.iter().filter(|p| p.distance(a0) > 45.0 && p.distance(b0) > 45.0));
    c.extend([b0 - t_out * 20.0, b0, b0 + t_out * 20.0, b0 + t_out * 40.0]);
    let (start, end) = (2, c.len() - 3);
    let mut v = vec![];
    for k in start..end {
        let (p0, p1, p2, p3) = (c[k - 1], c[k], c[k + 1], c[k + 2]);
        for q in 0..10 {
            let u = q as f32 / 10.0;
            let (u2, u3) = (u * u, u * u * u);
            v.push((p0 * (1.0 - u).powi(3) + p1 * (3.0 * u3 - 6.0 * u2 + 4.0) + p2 * (-3.0 * u3 + 3.0 * u2 + 3.0 * u + 1.0) + p3 * u3) / 6.0);
        }
    }
    v.push(b0);
    v
}

/// Radius of the tightest bend along a path (measured across about 12 m, so it's the bend you ride, not noise).
pub fn tightest_path(pts: &[Vec2]) -> f32 {
    let mut r = f32::MAX;
    let mut acc = vec![0.0];
    for w in pts.windows(2) {
        acc.push(acc.last().unwrap() + w[0].distance(w[1]));
    }
    let at = |s: f32| pts[acc.partition_point(|&c| c < s).min(pts.len() - 1)];
    let len = *acc.last().unwrap();
    let mut s = 6.0;
    while s < len - 6.0 {
        let (a, b, c) = (at(s - 6.0), at(s), at(s + 6.0));
        let (ab, bc, ca) = (a.distance(b), b.distance(c), c.distance(a));
        let area2 = ((b - a).perp_dot(c - a)).abs();
        if area2 > 1e-4 {
            r = r.min(ab * bc * ca / (2.0 * area2));
        }
        s += 2.0;
    }
    r
}

fn smooth_resample(mut v: Vec<Vec2>, step: f32) -> Vec<Vec2> {
    for _ in 0..3 {
        let mut o = vec![v[0]];
        for w in v.windows(2) {
            o.push(w[0].lerp(w[1], 0.25));
            o.push(w[0].lerp(w[1], 0.75));
        }
        o.push(*v.last().unwrap());
        v = o;
    }
    let mut cum = vec![0.0];
    for w in v.windows(2) {
        cum.push(cum.last().unwrap() + w[0].distance(w[1]));
    }
    let total = *cum.last().unwrap();
    let k = (total / step).ceil().max(2.0) as usize;
    (0..=k)
        .map(|j| {
            let s = total * j as f32 / k as f32;
            let i = cum.partition_point(|&c| c <= s).saturating_sub(1).min(v.len() - 2);
            let f = ((s - cum[i]) / (cum[i + 1] - cum[i]).max(1e-4)).clamp(0.0, 1.0);
            v[i].lerp(v[i + 1], f)
        })
        .collect()
}

/// Ground heights near the track, splatted from the centreline so lookups are O(1).
struct GroundGrid {
    origin: Vec2,
    cell: f32,
    n: usize,
    /// Track-surface height continued out from the nearest centreline sample.
    elev: Vec<f32>,
    /// Distance to the centreline.
    dist: Vec<f32>,
    half_w: f32,
    /// How high the crags stand at each cell (none if it isn't that sort of place).
    crags: Vec<f32>,
}

static GROUND: std::sync::RwLock<Option<std::sync::Arc<GroundGrid>>> = std::sync::RwLock::new(None);

impl GroundGrid {
    fn crag(&self, p: Vec2) -> f32 {
        let q = (p - self.origin) / self.cell;
        if self.crags.is_empty() || q.min_element() < 0.0 || q.max_element() >= self.n as f32 - 1.0 {
            return 0.0;
        }
        let (i, f) = (q.y as usize * self.n + q.x as usize, q.fract());
        let c = &self.crags;
        (c[i] + (c[i + 1] - c[i]) * f.x) * (1.0 - f.y) + (c[i + self.n] + (c[i + self.n + 1] - c[i + self.n]) * f.x) * f.y
    }

    fn sample(&self, p: Vec2) -> (f32, f32) {
        let q = (p - self.origin) / self.cell;
        let (x0, y0) = (q.x.floor(), q.y.floor());
        let (fx, fy) = (q.x - x0, q.y - y0);
        let n = self.n as i64;
        let at = |x: i64, y: i64| -> (f32, f32) {
            if x < 0 || y < 0 || x >= n || y >= n {
                return (0.0, f32::MAX);
            }
            let i = (y * n + x) as usize;
            (self.elev[i], self.dist[i])
        };
        let (x, y) = (x0 as i64, y0 as i64);
        let (e00, d00) = at(x, y);
        let (e10, d10) = at(x + 1, y);
        let (e01, d01) = at(x, y + 1);
        let (e11, d11) = at(x + 1, y + 1);
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let fin = |v: f32| if v == f32::MAX { 1e4 } else { v };
        (
            lerp(lerp(e00, e10, fx), lerp(e01, e11, fx), fy),
            lerp(lerp(fin(d00), fin(d10), fx), lerp(fin(d01), fin(d11), fx), fy),
        )
    }
}

/// Terrain height at p (racing surface on the track, hills beyond, mountains on the horizon).
pub fn ground(p: Vec2) -> f32 {
    let g = GROUND.read().ok().and_then(|g| g.clone());
    let Some(g) = g else { return 0.0 };
    let (te, d) = g.sample(p);
    terrain_height(p, te, d, g.half_w) + g.crag(p)
}

/// A point y above the ground at p.
pub fn gv3(p: Vec2, y: f32) -> Vec3 {
    Vec3::new(p.x, y + ground(p), p.y)
}

fn terrain_height(p: Vec2, te: f32, d: f32, hw: f32) -> f32 {
    let k = ((d - hw - 6.0) / 60.0).clamp(0.0, 1.0);
    let k = k * k * (3.0 - 2.0 * k);
    // out past the splat radius the track's height fades away
    let f = 1.0 - ((d - 80.0) / 50.0).clamp(0.0, 1.0);
    let hills = (wfbm(p.x / 140.0, p.y / 140.0, 71, 4) - 0.35) * 46.0;
    let r = p.length();
    let m = ((r - 900.0) / 300.0).clamp(0.0, 1.0);
    let ridge = 1.0 - (wfbm(p.x / 260.0, p.y / 260.0, 93, 5) * 2.0 - 1.0).abs();
    let mountains = m * m * (90.0 + 260.0 * ridge.powf(1.6));
    let near = te - 0.12;
    let far = hills.max(-2.0) + te * f;
    near + (far - near) * k + mountains
}

/// Round every corner of a closed polygon (x, z, corner radius) with a tangent arc; ~1 m spacing.
fn fillet_loop(poly: &[[f32; 3]]) -> (Vec<Vec2>, f32) {
    let n = poly.len();
    let mut out: Vec<Vec2> = vec![];
    let mut start_mid = 0.0;
    let mut acc = 0.0;
    let v = |i: usize| Vec2::new(poly[i % n][0], poly[i % n][1]);
    for i in 0..n {
        let (p, c, nx) = (v(i + n - 1), v(i), v(i + 1));
        let (la, lb) = ((c - p).length(), (nx - c).length());
        let a = (c - p) / la;
        let b = (nx - c) / lb;
        let th = a.perp_dot(b).atan2(a.dot(b));
        let mut r = poly[i][2];
        let mut t = r * (th.abs() / 2.0).tan();
        let tmax = 0.48 * la.min(lb);
        if t > tmax {
            r *= tmax / t;
            t = tmax;
        }
        // straight in from the previous corner's exit
        let st = c - a * t;
        if let Some(&last) = out.last() {
            let l = (st - last).length();
            let k = (l / 1.0).ceil().max(1.0) as usize;
            for j in 1..=k {
                let q = last.lerp(st, j as f32 / k as f32);
                acc += (q - *out.last().unwrap()).length();
                // remember where the middle of the first straight (V0 -> V1) is: that's the start line
                if i == 1 && j == k / 2 {
                    start_mid = acc;
                }
                out.push(q);
            }
        } else {
            out.push(st);
        }
        let steps = ((th.abs() * r) / 1.0).ceil().max(2.0) as usize;
        let h0 = a.y.atan2(a.x);
        let mut q = st;
        for k in 1..=steps {
            let hh = h0 + th * (k as f32 - 0.5) / steps as f32;
            let sg = th.abs() * r / steps as f32;
            q += Vec2::new(hh.cos(), hh.sin()) * sg;
            acc += sg;
            out.push(q);
        }
    }
    // close: straight from the last corner exit back to the first corner entry
    let (last, first) = (*out.last().unwrap(), out[0]);
    let l = (first - last).length();
    let k = l.ceil().max(1.0) as usize;
    for j in 1..k {
        let q = last.lerp(first, j as f32 / k as f32);
        acc += (q - *out.last().unwrap()).length();
        if n > 1 && start_mid == 0.0 && j == k / 2 {
            start_mid = acc;
        }
        out.push(q);
    }
    (out, start_mid)
}

/// Left-hand normal in the XZ plane (stored as Vec2(x, z)).
pub fn normal(t: Vec2) -> Vec2 {
    Vec2::new(-t.y, t.x)
}

pub fn v3(p: Vec2, y: f32) -> Vec3 {
    Vec3::new(p.x, y, p.y)
}

/// Heading angle whose forward vector (sin h, cos h) equals `t`.
pub fn heading_of(t: Vec2) -> f32 {
    t.x.atan2(t.y)
}

fn wrap_angle(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// The big jump's own straight: the run-up, the ramp, the flight, and room to slow down afterwards.
const RUN_UP: f32 = 240.0;
const FLIGHT: f32 = 300.0;
const LANDING: f32 = 230.0;

/// Pull the stretch of the lap that suits it best out straight, for the big jump. Returns where it starts.
fn straighten(pts: &mut Vec<Vec2>) -> Option<f32> {
    let n = pts.len();
    let total: f32 = (0..n).map(|i| pts[i].distance(pts[(i + 1) % n])).sum();
    let d = total / n as f32;
    let span = ((RUN_UP + RAMP_LEN + FLIGHT + LANDING) / d) as usize;
    // corners where it joins the rest of the lap are rounded off over this many samples
    let soft = (55.0 / d) as usize;
    let dir = |pts: &[Vec2], i: usize| (pts[(i + 3) % n] - pts[(i + n - 3) % n]).normalize_or_zero();
    let mut best: Option<(f32, usize, Vec<Vec2>)> = None;
    let mut i = (230.0 / d) as usize;
    while i + span + (230.0 / d) as usize <= n {
        let j = i + span;
        let (a, b) = (pts[i], pts[j]);
        let along = (b - a).normalize_or_zero();
        let kinks = [(along, dir(pts, i)), (along, dir(pts, j))].map(|(x, y)| x.angle_to(y).abs());
        let moved = (i..j).map(|k| (pts[k] - a).perp_dot(along).abs()).fold(0.0, f32::max);
        let score = kinks[0].max(kinks[1]) + 0.3 * (kinks[0] + kinks[1]) + moved / 250.0;
        if best.as_ref().is_none_or(|b| score < b.0) {
            let mut q = pts.clone();
            for k in i..=j {
                q[k] = a.lerp(b, (k - i) as f32 / span as f32);
            }
            // (well clear of the rest of the lap)
            let gap = (i..j).step_by(6).flat_map(|k| (0..n).step_by(4).map(move |o| (k, o))).filter(|(k, o)| { let g = k.abs_diff(*o); g.min(n - g) as f32 * d > 160.0 }).map(|(k, o)| q[k].distance(q[o])).fold(f32::MAX, f32::min);
            if gap > 85.0 {
                for _ in 0..2 {
                    let was = q.clone();
                    for k in 0..n {
                        let off = [i, j].iter().map(|e| k.abs_diff(*e)).min().unwrap();
                        let w = soft.saturating_sub(off / 2);
                        q[k] = (0..=2 * w).map(|m| was[(k + n + m - w) % n]).sum::<Vec2>() / (2 * w + 1) as f32;
                    }
                }
                best = Some((score, i, q));
            }
        }
        i += 4;
    }
    let (score, i, q) = best?;
    let cum = respace(pts, &q);
    println!("[horse] straight for the big jump from {:.0} m (score {score:.2}), tightest corner {:.0} m radius", cum[i], tightest(pts));
    Some(cum[i])
}

/// Make `pts` the loop `q`, evenly spaced again. Returns how far along the new lap each point of `q` is.
fn respace(pts: &mut Vec<Vec2>, q: &[Vec2]) -> Vec<f32> {
    let n = q.len();
    let mut cum = vec![0.0];
    for k in 0..n {
        cum.push(cum[k] + q[k].distance(q[(k + 1) % n]));
    }
    let len = cum[n];
    *pts = (0..n)
        .map(|k| {
            let s = len * k as f32 / n as f32;
            let i = cum.partition_point(|c| *c <= s).saturating_sub(1).min(n - 1);
            q[i].lerp(q[(i + 1) % n], (s - cum[i]) / (cum[i + 1] - cum[i]).max(1e-4))
        })
        .collect();
    cum
}

/// Ordinary corners are averaged over this many metres either way: you can ride them flat out (just).
const FLOW: f32 = 20.0;
/// The twisty bits swing this far either side of where the road would have gone, over this many metres a pair of bends.
const TWISTY: Bends = Bends { swing: 31.0, wave: 175.0, tight: 24.0, gap: 66.0 };
/// The same for chariots, at three times the speed: great long sweepers.
const SWEEPERS: Bends = Bends { swing: 62.0, wave: 430.0, tight: 72.0, gap: 100.0 };

struct Bends {
    swing: f32,
    wave: f32,
    /// Corner radius to aim for, and how near another bit of the lap may come.
    tight: f32,
    gap: f32,
}

/// Half the width of the open country.
const OPEN: f32 = 62.0;

/// Turn the stretch of the lap that suits it best into `waves` pairs of hard bends, keeping off the stretches in
/// `keep` (which move along as the lap gets longer).
fn twist(pts: &mut Vec<Vec2>, keep: &mut Vec<(f32, f32)>, waves: f32, how: Bends) -> Option<(f32, f32)> {
    let n = pts.len();
    let total: f32 = (0..n).map(|i| pts[i].distance(pts[(i + 1) % n])).sum();
    let d = total / n as f32;
    let span = (waves * how.wave / d) as usize;
    let dir = |i: usize| (pts[(i + 14) % n] - pts[(i + n - 14) % n]).normalize_or_zero();
    let mut best: Option<(f32, usize, Vec<Vec2>)> = None;
    let mut i = (170.0 / d) as usize;
    while i + span + (150.0 / d) as usize <= n {
        let (a, b) = (i as f32 * d, (i + span) as f32 * d);
        if keep.iter().any(|(x, y)| a < *y + 30.0 && b > *x - 30.0) {
            i += 4;
            continue;
        }
        let bent: f32 = (i..i + span).map(|k| dir(k).angle_to(dir(k + 1)).abs()).sum();
        for way in [1.0f32, -1.0] {
            let mut q = pts.clone();
            for k in i..=i + span {
                let u = (k - i) as f32 / span as f32;
                let env = (u.min(1.0 - u) * waves * 2.5).min(1.0);
                q[k] += normal(dir(k)) * way * how.swing * env * env * (3.0 - 2.0 * env) * (u * waves * std::f32::consts::TAU).sin();
            }
            let tight = (i..i + span).map(|k| { let (a, b, c) = (q[k - 5], q[k], q[k + 5]); a.distance(b) / (b - a).angle_to(c - b).abs().max(1e-4) }).fold(f32::MAX, f32::min);
            let gap = (i..i + span).step_by(5).flat_map(|k| (0..n).step_by(4).map(move |o| (k, o))).filter(|(k, o)| { let g = k.abs_diff(*o); g.min(n - g) as f32 * d > how.wave * 0.86 }).map(|(k, o)| q[k].distance(q[o])).fold(f32::MAX, f32::min);
            let score = (tight / how.tight - 1.0).abs() * if tight < how.tight { 24.0 } else { 2.4 } + bent;
            if gap > how.gap && tight > 0.7 * how.tight && best.as_ref().is_none_or(|b| score < b.0) {
                best = Some((score, i, q));
            }
        }
        i += 4;
    }
    let (_, i, q) = best?;
    let cum = respace(pts, &q);
    for (a, b) in keep.iter_mut() {
        (*a, *b) = (cum[((*a / d) as usize).min(n)], cum[((*b / d) as usize).min(n)]);
    }
    let new = (cum[i], cum[i + span]);
    keep.push(new);
    println!("[horse] twisty from {:.0} to {:.0} m", new.0, new.1);
    Some(new)
}

/// Chariot roads: corners are averaged over this many metres either way.
const EASE: f32 = 75.0;

/// Radius of a loop's tightest corner.
fn tightest(pts: &[Vec2]) -> f32 {
    let n = pts.len();
    let k = (n / 200).max(1);
    (0..n)
        .map(|i| {
            let (a, b, c) = (pts[(i + n - k) % n], pts[i], pts[(i + k) % n]);
            a.distance(b) / (b - a).angle_to(c - b).abs().max(1e-4)
        })
        .fold(f32::MAX, f32::min)
}

impl Track {
    pub fn generate(m: &MapDef) -> Self {
        let n = SAMPLES;
        // Dense filleted loop, then resample evenly by arc length starting mid-way down the main straight.
        let (dense, start) = fillet_loop(m.poly);
        let mut dcum = vec![0.0f32; dense.len() + 1];
        for i in 0..dense.len() {
            dcum[i + 1] = dcum[i] + dense[i].distance(dense[(i + 1) % dense.len()]);
        }
        let total = dcum[dense.len()];
        let at = |s: f32| -> Vec2 {
            let s = s.rem_euclid(total);
            let i = dcum.partition_point(|&c| c <= s).saturating_sub(1).min(dense.len() - 1);
            let seg = (dcum[i + 1] - dcum[i]).max(1e-4);
            dense[i].lerp(dense[(i + 1) % dense.len()], (s - dcum[i]) / seg)
        };
        let mut pts: Vec<Vec2> = (0..n).map(|k| at(start + total * k as f32 / n as f32)).collect();
        if m.chariot {
            // chariots don't do hairpins: iron the corners out
            let before = tightest(&pts);
            let w = (EASE / (total / n as f32)) as usize;
            for _ in 0..2 {
                pts = (0..n).map(|i| (0..=2 * w).map(|k| pts[(i + n + k - w) % n]).sum::<Vec2>() / (2 * w + 1) as f32).collect();
            }
            println!("[horse] chariot road: tightest corner {before:.0} m -> {:.0} m radius", tightest(&pts));
        }
        let mut jump = None;
        let mut twists = vec![];
        if !m.arena && !m.chariot {
            let w = (FLOW / (total / n as f32)) as usize;
            for _ in 0..2 {
                pts = (0..n).map(|i| (0..=2 * w).map(|k| pts[(i + n + k - w) % n]).sum::<Vec2>() / (2 * w + 1) as f32).collect();
            }
            jump = straighten(&mut pts);
            let mut keep: Vec<(f32, f32)> = jump.iter().map(|s| (*s, s + RUN_UP + RAMP_LEN + FLIGHT + LANDING)).collect();
            for waves in [2.5, 1.5] {
                twist(&mut pts, &mut keep, waves, TWISTY);
            }
            if jump.is_some() {
                jump = Some(keep.remove(0).0);
            }
            twists = keep;
        }
        if m.chariot {
            for waves in [1.5, 1.0, 1.0] {
                twist(&mut pts, &mut twists, waves, SWEEPERS);
            }
        }
        let mut tan = Vec::with_capacity(n);
        let mut cum = Vec::with_capacity(n);
        let mut acc = 0.0;
        for i in 0..n {
            let a = pts[(i + n - 1) % n];
            let b = pts[(i + 1) % n];
            tan.push((b - a).normalize());
            cum.push(acc);
            acc += pts[i].distance(pts[(i + 1) % n]);
        }
        // Hills along the lap: a few periodic swells, capped at each map's steepest grade.
        let tau = std::f32::consts::TAU;
        let raw = |s: f32| -> f32 {
            let u = s / acc * tau;
            0.55 * (u + m.hill_phase).sin() + 0.3 * (2.0 * u + m.hill_phase * 1.7).sin() + 0.15 * (3.0 * u + 0.5).sin()
        };
        let mut elev: Vec<f32> = cum.iter().map(|&s| raw(s)).collect();
        let mut max_slope: f32 = 1e-4;
        for i in 0..n {
            let d = (elev[(i + 1) % n] - elev[i]).abs() / pts[i].distance(pts[(i + 1) % n]).max(0.1);
            max_slope = max_slope.max(d);
        }
        let amp = (m.hills * 1.4).min(m.max_grade * 1.35 / max_slope);
        let base = elev.iter().cloned().fold(f32::MAX, f32::min);
        for e in elev.iter_mut() {
            *e = (*e - base) * amp;
        }
        // Rolling ground on top of the big swells: crests and dips every 100-200 m so the course
        // never reads as flat. Whole waves per lap (so it closes), level on the start straight.
        let k1 = (acc / 190.0).round().max(3.0);
        let k2 = (acc / 115.0).round().max(5.0);
        let roll = |s: f32| -> f32 {
            let u = s / acc * tau;
            let fade = ((s - 80.0) / 140.0).clamp(0.0, 1.0) * ((acc - 40.0 - s) / 80.0).clamp(0.0, 1.0);
            let fade = fade * fade * (3.0 - 2.0 * fade);
            (11.0 * (k1 * u + m.hill_phase * 2.3).sin() + 4.0 * (k2 * u + m.hill_phase * 0.7).sin()) * fade
        };
        let mut rolls: Vec<f32> = cum.iter().map(|&s| roll(s)).collect();
        // keep the combined grade sane: shrink the rolls (not the big hills) if they'd make it too steep
        for _ in 0..6 {
            let mut worst: f32 = 0.0;
            for i in 0..n {
                let j = (i + 1) % n;
                let run = pts[i].distance(pts[j]).max(0.1);
                worst = worst.max(((elev[j] + rolls[j]) - (elev[i] + rolls[i])).abs() / run);
            }
            // the rolls may go a good deal steeper than the big swells: short, punchy crests
            if worst <= m.max_grade * 1.35 + 0.17 {
                break;
            }
            for r in rolls.iter_mut() {
                *r *= 0.8;
            }
        }
        let lo = rolls.iter().cloned().fold(0.0f32, f32::min);
        for (e, r) in elev.iter_mut().zip(&rolls) {
            *e += r - lo;
        }
        if std::env::var("HORSE_TRACKCHECK").is_ok() || std::env::var("HORSE_AUTOPLAY").is_ok() {
            // closest approach between parts of the lap that are far apart along it (overlap check)
            let mut worst = (f32::MAX, 0usize, 0usize);
            for i in (0..n).step_by(4) {
                for j in (0..n).step_by(4) {
                    let along = (cum[i] - cum[j]).abs();
                    let along = along.min(acc - along);
                    if along > 120.0 {
                        let d = pts[i].distance(pts[j]);
                        if d < worst.0 {
                            worst = (d, i, j);
                        }
                    }
                }
            }
            let climb = elev.iter().cloned().fold(0.0f32, f32::max) - elev.iter().cloned().fold(f32::MAX, f32::min);
            println!("[horse] trackcheck {}: len={:.0}m min_gap={:.1}m (at {:?} / {:?}) climb={:.1}m tightest={:.0}m", m.name, acc, worst.0, pts[worst.1], pts[worst.2], climb, tightest(&pts));
        }
        // Width: swells and pinches along the lap, opens up through sharp bends, wide on the start straight.
        let mut hw: Vec<f32> = (0..n)
            .map(|i| {
                let u = cum[i] / acc * tau;
                let bend = wrap_angle(heading_of(tan[(i + 6) % n]) - heading_of(tan[(i + n - 6) % n])).abs();
                let w = HALF_WIDTH + 3.2 * (4.0 * u + m.hill_phase * 3.1).sin() + 1.6 * (9.0 * u + 1.3).sin() + (bend * 9.0).min(3.5);
                let s = cum[i];
                let start = 1.0 - ((s.min(acc - s) - 60.0) / 80.0).clamp(0.0, 1.0);
                (w + (15.0 - w) * start).clamp(8.0, 17.5)
            })
            .collect();
        // smooth so the edges flow instead of zig-zagging
        for _ in 0..8 {
            let prev = hw.clone();
            for i in 0..n {
                hw[i] = (prev[(i + n - 1) % n] + 2.0 * prev[i] + prev[(i + 1) % n]) * 0.25;
            }
        }
        for (i, w) in hw.iter_mut().enumerate() {
            for (a, b) in twists.iter().filter(|_| !m.chariot) {
                let k = 1.0 - ((a - cum[i]).max(cum[i] - b) / 40.0).clamp(0.0, 1.0);
                *w += (9.5 - *w) * k;
            }
        }
        // Open country: down the far side of the big jump, and along any other long straight.
        let mut open: Vec<(f32, f32)> = jump.iter().map(|s| (s + RUN_UP + RAMP_LEN + 25.0, s + RUN_UP + RAMP_LEN + FLIGHT + LANDING - 20.0)).collect();
        if !m.arena {
            let bend = |i: usize| { let k = (45.0 / (acc / n as f32)) as usize; tan[(i + n - k) % n].angle_to(tan[(i + k) % n]).abs() };
            let busy = |s: f32| s < 120.0 || s > acc - 110.0 || twists.iter().any(|(a, b)| s > a - 10.0 && s < b + 10.0) || jump.is_some_and(|j| s > j - 30.0 && s < j + RUN_UP + RAMP_LEN + FLIGHT + LANDING + 10.0);
            let mut from = None;
            for i in 0..n {
                if bend(i) < 0.2 && !busy(cum[i]) && i + 1 < n {
                    from = from.or(Some(cum[i]));
                } else if let Some(a) = from.take() {
                    if cum[i] - a > 230.0 {
                        open.push((a, cum[i]));
                    }
                }
            }
            for (a, b) in &open {
                for i in 0..n {
                    let k = ((cum[i] - a).min(b - cum[i]) / 100.0).clamp(0.0, 1.0);
                    if k > 0.0 {
                        // (as wide as there is room for)
                        let room = (0..n).step_by(3).filter(|o| { let g = (cum[*o] - cum[i]).abs(); g.min(acc - g) > 200.0 }).map(|o| pts[o].distance(pts[i])).fold(f32::MAX, f32::min);
                        let want = (OPEN + 7.0 * (cum[i] / 31.0).sin()).min(room - 48.0).max(hw[i]);
                        hw[i] += (want - hw[i]) * k * k * (3.0 - 2.0 * k);
                    }
                }
            }
            for _ in 0..12 {
                let prev = hw.clone();
                for i in 0..n {
                    hw[i] = (prev[(i + n - 1) % n] + 2.0 * prev[i] + prev[(i + 1) % n]) * 0.25;
                }
            }
            println!("[horse] open country {:?}, twisty {:?}", open.iter().map(|(a, b)| (*a as i32, *b as i32)).collect::<Vec<_>>(), twists.iter().map(|(a, b)| (*a as i32, *b as i32)).collect::<Vec<_>>());
        }
        // the arena is open ground: the "track" is as wide as the whole field
        let hw = if m.arena { vec![66.0; n] } else { hw };
        let elev = if m.arena { vec![0.0; n] } else { elev };
        let hw = if m.chariot { hw.iter().map(|w| w + 9.0).collect() } else { hw };
        let plain = m.arena || m.chariot;
        let mut track = Track { pts, tan, cum, len: acc, half_w: HALF_WIDTH, hw, elev, branches: vec![], ramp: None, run: 0.0, flight: 0.0, tunnel: None, crossings: vec![], twists, verge: if m.chariot { 24.0 } else { 9.0 }, rugged: m.cloud, open, rocks: vec![] };
        if let Some(s) = jump {
            (track.ramp, track.run, track.flight) = (Some((s + RUN_UP, RAMP_LEN)), RUN_UP - 20.0, FLIGHT);
        }
        if !plain {
            track.build_branches();
        }
        track.publish_ground();
        track.lift_sky_roads();
        if !m.arena && !m.cloud {
            crate::rail::place(&mut track);
        }
        // (nobody could steer a chariot round them in time)
        if !m.chariot {
            track.scatter_rocks();
        }
        track
    }

    /// Boulders across the open country, so there are lines to pick between. The same ones for everyone online.
    fn scatter_rocks(&mut self) {
        use rand::SeedableRng;
        let mut rng = rand::rngs::StdRng::seed_from_u64((self.len * 100.0) as u64 + 11);
        for (a, b) in self.open.clone() {
            for _ in 0..((b - a) / 6.0) as usize {
                let s = rng.gen_range(a + 45.0..b - 70.0);
                let w = self.hw_s(s) - 7.0;
                if w < 22.0 {
                    continue;
                }
                let (lat, r) = (rng.gen_range(-w..w), rng.gen_range(2.2..6.0f32));
                let (p, t) = self.point_at(s);
                let pos = p + normal(t) * lat;
                // (the way down from the big jump is clear down the middle, and there is always room to get between them)
                if (self.jumping(s) && lat.abs() < 15.0) || self.rocks.iter().any(|o| o.pos.distance(pos) < o.r + r + 14.0) {
                    continue;
                }
                self.rocks.push(Rock { pos, r, s, lat });
            }
        }
    }

    /// A way past any boulders between here and `s + far`, for someone riding along `lane`.
    pub fn dodge(&self, s: f32, far: f32, lane: f32, lat: f32) -> f32 {
        let next = self.rocks.iter().filter(|r| (-3.0..far).contains(&(r.s - s)) && (r.lat - lane).abs() < r.r + 3.0).min_by(|a, b| a.s.total_cmp(&b.s));
        next.map_or(lane, |r| r.lat + (r.r + 4.0) * if lat > r.lat { 1.0 } else { -1.0 })
    }

    /// Is this in one of the twisty bits?
    pub fn twisty(&self, s: f32) -> bool {
        self.twists.iter().any(|(a, b)| s > *a && s < *b)
    }

    /// Find room for shortcuts: a twisty goat trail across the inside of a big detour, and a long fast
    /// highway around a twisty section. Both must stay clear of the main track.
    fn build_branches(&mut self) {
        let n = self.n();
        // widest the dirt gets: shortcuts must clear it everywhere
        let step = 8;
        // (no shortcuts anywhere near the big jump)
        let mut taken: Vec<(f32, f32)> = self.ramp.iter().map(|(r, l)| (r - self.run, r + l + self.flight + LANDING - 60.0)).collect();
        let clear = |pts: &[Vec2], track: &Track| -> bool {
            let mut cum = 0.0;
            let total: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
            for (k, w) in pts.windows(2).enumerate() {
                cum += w[0].distance(w[1]);
                // (the lead-in and lead-out run alongside the track for a while: don't count them)
                if cum < 50.0 || cum > total - 50.0 || k % 3 != 0 {
                    continue;
                }
                let p = w[1];
                if (0..track.n()).step_by(2).any(|j| track.pts[j].distance_squared(p) < (track.hw[j].max(15.0) + 16.0).powi(2)) {
                    return false;
                }
            }
            true
        };
        let open = self.open.clone();
        let wide = move |s: f32| open.iter().any(|(a, b)| s > a - 30.0 && s < b + 30.0);
        let overlaps = |a: f32, b: f32, taken: &[(f32, f32)]| wide(a) || wide(b) || taken.iter().any(|(x, y)| a < *y + 60.0 && b > *x - 60.0);
        let edge = |track: &Track, i: usize, side: f32, off: f32| track.pts[i] + normal(track.tan[i]) * side * off;

        // Shortcuts are a different way round, not a faster one: a horse covers about 0.7 m of trail or
        // planks in the time it does 1 m of main road, so each one is as long as that makes it.
        let fair = |len: f32, arc: f32| (0.64..=0.76).contains(&(len / arc));
        // (the twisty bits take a good deal longer than their length, so skipping one costs more)
        let twists = self.twists.clone();
        let slow = move |a: f32, b: f32| b - a + 0.27 * twists.iter().map(|(x, y)| (b.min(*y) - a.max(*x)).max(0.0)).sum::<f32>();

        // ---- goat trail: twisty all the way, for horses that corner
        let mut cands: Vec<(f32, usize, usize, f32)> = vec![];
        for i in (0..n).step_by(step) {
            for j in ((i + step)..n).step_by(step) {
                let arc = self.cum[j] - self.cum[i];
                let chord = self.pts[j].distance(self.pts[i]);
                if !(120.0..=420.0).contains(&chord) || !(230.0..=620.0).contains(&arc) || self.cum[i] < 90.0 || self.cum[j] > self.len - 90.0 {
                    continue;
                }
                let side = (self.pts[j] - self.pts[i]).dot(normal(self.tan[i])).signum();
                // prefer the ones that need the least padding out
                cands.push(((slow(self.cum[i], self.cum[j]) * 0.7 - chord * 1.12).abs(), i, j, side));
            }
        }
        cands.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        'goat: for &(_, i, j, side) in cands.iter().take(500) {
            if overlaps(self.cum[i], self.cum[j], &taken) {
                continue;
            }
            let a0 = edge(self, i, side, self.hw[i] - 1.0);
            // peel off at a shallow angle (no handbrake turn to get in), rejoin the same way
            let a1 = edge(self, i, side, self.hw[i] + 22.0) + self.tan[i] * 60.0;
            let b1 = edge(self, j, side, self.hw[j] + 22.0) - self.tan[j] * 60.0;
            let b0 = edge(self, j, side, self.hw[j] - 1.0);
            let dir = (b1 - a1).normalize();
            let perp = Vec2::new(-dir.y, dir.x);
            let chord = a1.distance(b1);
            let waves = (chord / 46.0).round().max(3.0);
            let k = (chord / 4.0) as usize;
            for bulge in [0.0f32, 25.0, -25.0, 50.0, -50.0, 80.0, -80.0] {
                let mut poly = vec![a0, a1];
                for q in 1..k {
                    let u = q as f32 / k as f32;
                    let weave = (u * waves * std::f32::consts::PI).sin() * 9.0;
                    poly.push(a1.lerp(b1, u) + perp * (weave + bulge * (u * std::f32::consts::PI).sin()));
                }
                poly.push(b1);
                poly.push(b0);
                let pts = smooth_resample(soften(poly, self.tan[i], self.tan[j], 14.0), 2.0);
                if tightest_path(&pts) < 17.0 {
                    continue;
                }
                let len: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
                if !fair(len, slow(self.cum[i], self.cum[j])) || !clear(&pts, self) {
                    continue;
                }
                taken.push((self.cum[i], self.cum[j]));
                self.push_branch(Shortcut::GoatTrail, pts, i, j, side, 8.5);
                break 'goat;
            }
        }

        // ---- highway: around the twistiest stretch, wide and gentle, longer than what it skips
        let mut cands: Vec<(f32, usize, usize)> = vec![];
        for i in (0..n).step_by(step) {
            for j in ((i + step)..n).step_by(step) {
                let arc = self.cum[j] - self.cum[i];
                if !(220.0..=520.0).contains(&arc) || self.cum[i] < 90.0 || self.cum[j] > self.len - 90.0 {
                    continue;
                }
                let mut turning = 0.0;
                for k in i..j {
                    turning += wrap_angle(heading_of(self.tan[k + 1]) - heading_of(self.tan[k])).abs();
                }
                cands.push((turning, i, j));
            }
        }
        cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        'outer: for &(_, i, j) in cands.iter().take(1500) {
            if overlaps(self.cum[i], self.cum[j], &taken) {
                continue;
            }
            let arc = slow(self.cum[i], self.cum[j]);
            for side in [1.0f32, -1.0] {
                let a0 = edge(self, i, side, self.hw[i] - 1.0);
                let a1 = edge(self, i, side, self.hw[i] + 28.0) + self.tan[i] * 65.0;
                let b1 = edge(self, j, side, self.hw[j] + 28.0) - self.tan[j] * 65.0;
                let b0 = edge(self, j, side, self.hw[j] - 1.0);
                let mid = (a1 + b1) * 0.5;
                let out = (normal(self.tan[i]) * side + normal(self.tan[j]) * side).normalize_or_zero();
                for bulge in [20.0f32, 40.0, 60.0, 100.0, 140.0, 190.0, 240.0] {
                    // (a highway bends gently: no doubling back on itself)
                    if bulge > 0.5 * a1.distance(b1) {
                        continue;
                    }
                    let c = mid + out * bulge;
                    let mut poly = vec![a0, a1];
                    for q in 1..40 {
                        let u = q as f32 / 40.0;
                        let p = a1 * (1.0 - u) * (1.0 - u) + c * 2.0 * u * (1.0 - u) + b1 * u * u;
                        poly.push(p);
                    }
                    poly.push(b1);
                    poly.push(b0);
                    let pts = smooth_resample(soften(poly, self.tan[i], self.tan[j], 30.0), 2.0);
                    let r = tightest_path(&pts);
                    if r < 40.0 {
                        continue;
                    }
                    let len: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
                    if len < arc * 0.9 || len > arc * 1.06 || !clear(&pts, self) {
                        continue;
                    }
                    taken.push((self.cum[i], self.cum[j]));
                    self.push_branch(Shortcut::Highway, pts, i, j, side, 10.0);
                    break 'outer;
                }
            }
        }
        // ---- sky road: a straight-ish plank road on balloons across a big loop of the track.
        // Starts above the track edge (you get there off the trampoline) and ramps down at the far end.
        let mut cands: Vec<(f32, usize, usize, f32)> = vec![];
        for i in (0..n).step_by(step) {
            for j in ((i + step)..n).step_by(step) {
                let arc = self.cum[j] - self.cum[i];
                let chord = self.pts[j].distance(self.pts[i]);
                if !(140.0..=420.0).contains(&chord) || !(230.0..=700.0).contains(&arc) || self.cum[i] < 120.0 || self.cum[j] > self.len - 90.0 {
                    continue;
                }
                let side = (self.pts[j] - self.pts[i]).dot(normal(self.tan[i])).signum();
                cands.push(((slow(self.cum[i], self.cum[j]) * 0.7 - chord).abs(), i, j, side));
            }
        }
        cands.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        'sky: for &(_, i, j, side) in cands.iter().take(500) {
            if overlaps(self.cum[i], self.cum[j], &taken) {
                continue;
            }
            // take off right above the dirt edge, a few metres past the trampoline
            let a0 = edge(self, i, side, self.hw[i] - 2.0);
            let a1 = edge(self, i, side, self.hw[i] + 18.0) + self.tan[i] * 55.0;
            let b1 = edge(self, j, side, self.hw[j] + 22.0) - self.tan[j] * 60.0;
            let b0 = edge(self, j, side, self.hw[j] - 1.0);
            let perp = normal((b1 - a1).normalize());
            for bulge in [0.0f32, 25.0, -25.0, 50.0, -50.0, 80.0, -80.0] {
                let mut poly = vec![a0, a1];
                for q in 1..20 {
                    let u = q as f32 / 20.0;
                    poly.push(a1.lerp(b1, u) + perp * bulge * (u * std::f32::consts::PI).sin());
                }
                poly.push(b1);
                poly.push(b0);
                let pts = smooth_resample(soften(poly, self.tan[i], self.tan[j], 26.0), 2.0);
                let r = tightest_path(&pts);
                if r < 35.0 {
                    continue;
                }
                let len: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
                if !fair(len, slow(self.cum[i], self.cum[j])) || !clear(&pts, self) {
                    continue;
                }
                taken.push((self.cum[i], self.cum[j]));
                self.push_branch(Shortcut::SkyRoad, pts, i, j, side, 7.0);
                break 'sky;
            }
        }
        for b in &self.branches {
            println!("[horse] shortcut {:?}: {:.0} m (skips {:.0} m) side {} tightest {:.0} m", b.kind, b.len, b.s_b - b.s_a, b.side, tightest_path(&b.pts));
        }
    }

    /// After the ground exists: raise the sky road's deck well clear of the hills under it, with a
    /// ramp down onto the main track at the far end.
    fn lift_sky_roads(&mut self) {
        for b in self.branches.iter_mut().filter(|b| b.kind == Shortcut::SkyRoad) {
            let n = b.pts.len();
            let ea = b.elev[0];
            let eb = b.elev[n - 1];
            let ramp = 70.0;
            let mut e: Vec<f32> = (0..n)
                .map(|k| {
                    let u = b.cum[k] / b.len;
                    let float = (ground(b.pts[k]) + 8.0).max(ea + SKY_H + (eb - ea) * u);
                    // the last stretch ramps down to the track
                    let left = b.len - b.cum[k];
                    if left < ramp {
                        let f = (left / ramp).clamp(0.0, 1.0);
                        let f = f * f * (3.0 - 2.0 * f);
                        eb + (float - eb) * f
                    } else {
                        float
                    }
                })
                .collect();
            for _ in 0..12 {
                let prev = e.clone();
                for k in 1..n - 1 {
                    e[k] = (prev[k - 1] + 2.0 * prev[k] + prev[k + 1]) * 0.25;
                }
            }
            b.elev = e;
        }
    }

    /// Is this part of the big jump's straight? (From the first booster to where you've slowed down again.)
    pub fn jumping(&self, s: f32) -> bool {
        self.ramp.is_some_and(|(r, l)| s > r - self.run - 20.0 && s < r + l + self.flight + LANDING - 30.0)
    }

    /// Where the row of hurdles goes.
    pub fn hurdle_s(&self) -> f32 {
        let ok = |s: &f32| s.clamp(150.0, self.len - 80.0) == *s && [-40.0, 0.0, 40.0].iter().all(|d| !self.jumping(s + d) && !self.twisty(s + d) && self.hw_s(s + d) < 20.0);
        (0..400).map(|k| (self.len * 0.55 + 10.0 * k as f32) % self.len).find(ok).unwrap_or(self.len * 0.55)
    }

    /// Height of the ramp's surface above the track at distance s (0 off the ramp): a ski-jump curve.
    pub fn ramp_h(&self, s: f32) -> f32 {
        match self.ramp {
            Some((s0, len)) if s >= s0 && s <= s0 + len => {
                let u = (s - s0) / len;
                RAMP_H * u.powf(1.7)
            }
            _ => 0.0,
        }
    }

    /// How far off the dirt you can go here: all over the grass, except that a tunnel has walls.
    pub fn runoff(&self, s: f32) -> f32 {
        let near = |(a, b): &(f32, f32), room: f32| room + (RUNOFF - room) * ((a - s).max(s - b).max(0.0) / 70.0).min(1.0);
        self.tunnel.iter().map(|t| near(t, 1.0)).chain(self.twists.iter().map(|t| near(t, self.verge))).fold(RUNOFF, f32::min)
    }

    /// Would something solid here be in the way of a train?
    pub fn on_rails(&self, q: Vec2, room: f32) -> bool {
        self.crossings.iter().any(|c| c.near(q, room))
    }

    /// Where the trampoline sits for a sky road: on the dirt, near its edge, just before the take-off.
    pub fn trampoline(&self, b: &Branch) -> (Vec2, Vec2) {
        let s = b.s_a - 22.0;
        let (p, t) = self.point_at(s);
        (p + normal(t) * b.side * (self.hw_s(s) * 0.55), t)
    }

    fn push_branch(&mut self, kind: Shortcut, pts: Vec<Vec2>, i: usize, j: usize, side: f32, half_w: f32) {
        let m = pts.len();
        let mut tan = Vec::with_capacity(m);
        let mut cum = Vec::with_capacity(m);
        let mut acc = 0.0;
        for k in 0..m {
            let a = pts[k.saturating_sub(1)];
            let b = pts[(k + 1).min(m - 1)];
            tan.push((b - a).normalize_or_zero());
            cum.push(acc);
            if k + 1 < m {
                acc += pts[k].distance(pts[k + 1]);
            }
        }
        let (ea, eb) = (self.elev[i], self.elev[j]);
        let elev = cum.iter().map(|&c| ea + (eb - ea) * (c / acc)).collect();
        self.branches.push(Branch { kind, pts, tan, cum, len: acc, elev, half_w, s_a: self.cum[i], s_b: self.cum[j], side });
    }

    /// Is main-track distance `s` on `side` inside a shortcut mouth (fence gap)?
    pub fn branch_mouth(&self, s: f32, side: f32) -> Option<usize> {
        self.branches.iter().position(|b| {
            b.side == side && {
                let w = 2.0 * b.half_w + 30.0;
                (s >= b.s_a - 2.0 && s <= b.s_a + w) || (s >= b.s_b - w && s <= b.s_b + 2.0)
            }
        })
    }

    /// Build the ground grid and make it the current ground().
    fn publish_ground(&self) {
        let cell = 4.0;
        let size = 2600.0;
        let gn = (size / cell) as usize;
        let origin = Vec2::splat(-size * 0.5);
        let mut elev = vec![0.0f32; gn * gn];
        let mut dist = vec![f32::MAX; gn * gn];
        let mut near = vec![f32::MAX; gn * gn];
        let n = self.n();
        for i in 0..n {
            let r = 130.0 + (self.hw[i] - self.half_w).max(0.0);
            let p = self.pts[i];
            let t = self.tan[i];
            let slope = (self.elev[(i + 1) % n] - self.elev[(i + n - 1) % n]) / (self.pts[(i + 1) % n].distance(self.pts[(i + n - 1) % n])).max(0.1);
            let lo = ((p - Vec2::splat(r) - origin) / cell).floor();
            let hi = ((p + Vec2::splat(r) - origin) / cell).ceil();
            for y in (lo.y.max(0.0) as usize)..(hi.y.min(gn as f32 - 1.0) as usize) {
                for x in (lo.x.max(0.0) as usize)..(hi.x.min(gn as f32 - 1.0) as usize) {
                    let c = origin + Vec2::new(x as f32, y as f32) * cell;
                    // distance as if the track were nominal width, so terrain code can use one half-width
                    let off = c.distance(p);
                    let d = off + (self.half_w - self.hw[i]);
                    let k = y * gn + x;
                    dist[k] = dist[k].min(d);
                    // (the height comes from the nearest bit of road, however wide the rest of it is)
                    if off < near[k] {
                        near[k] = off;
                        elev[k] = self.elev[i] + slope * (c - p).dot(t);
                    }
                }
            }
        }
        let r = 130.0;
        // (the sky road floats: it doesn't shape the ground)
        for b in self.branches.iter().filter(|b| b.kind != Shortcut::SkyRoad) {
            for i in 0..b.n() {
                let p = b.pts[i];
                let lo = ((p - Vec2::splat(r) - origin) / cell).floor();
                let hi = ((p + Vec2::splat(r) - origin) / cell).ceil();
                for y in (lo.y.max(0.0) as usize)..(hi.y.min(gn as f32 - 1.0) as usize) {
                    for x in (lo.x.max(0.0) as usize)..(hi.x.min(gn as f32 - 1.0) as usize) {
                        let c = origin + Vec2::new(x as f32, y as f32) * cell;
                        let d = c.distance(p) + (self.half_w - b.half_w).max(0.0);
                        let k = y * gn + x;
                        if d < dist[k] {
                            dist[k] = d;
                            elev[k] = b.elev[i];
                        }
                    }
                }
            }
        }
        let mut crags = vec![];
        if self.rugged {
            // (the Sky Road needs clear air under it as well)
            let mut room = dist.clone();
            for p in self.branches.iter().filter(|b| b.kind == Shortcut::SkyRoad).flat_map(|b| b.pts.iter().step_by(3)) {
                let at = (*p - origin) / cell;
                for y in (at.y as usize - 24)..(at.y as usize + 24) {
                    for x in (at.x as usize - 24)..(at.x as usize + 24) {
                        let d = (origin + Vec2::new(x as f32, y as f32) * cell).distance(*p);
                        room[y * gn + x] = room[y * gn + x].min(d);
                    }
                }
            }
            crags = (0..gn * gn)
                .map(|k| {
                    let c = ((room[k] - self.half_w - RUNOFF - 1.0) / 38.0).clamp(0.0, 1.0);
                    if c <= 0.0 {
                        return 0.0;
                    }
                    let p = origin + Vec2::new((k % gn) as f32, (k / gn) as f32) * cell;
                    let ridge = 1.0 - (wfbm(p.x / 85.0, p.y / 85.0, 141, 4) * 2.0 - 1.0).abs();
                    c.powf(1.3) * (8.0 + 85.0 * ridge.powi(3))
                })
                .collect();
        }
        if let Ok(mut g) = GROUND.write() {
            *g = Some(std::sync::Arc::new(GroundGrid { origin, cell, n: gn, elev, dist, half_w: self.half_w, crags }));
        }
    }

    /// Track-surface height at distance s along the lap.
    pub fn elev_s(&self, s: f32) -> f32 {
        let s = s.rem_euclid(self.len);
        let n = self.n();
        let i = self.cum.partition_point(|&c| c <= s).saturating_sub(1);
        let j = (i + 1) % n;
        let seg_end = if j == 0 { self.len } else { self.cum[j] };
        let f = ((s - self.cum[i]) / (seg_end - self.cum[i]).max(1e-4)).clamp(0.0, 1.0);
        self.elev[i] + (self.elev[j] - self.elev[i]) * f
    }

    /// Dirt half-width at distance s along the lap.
    pub fn hw_s(&self, s: f32) -> f32 {
        let s = s.rem_euclid(self.len);
        let n = self.n();
        let i = self.cum.partition_point(|&c| c <= s).saturating_sub(1);
        let j = (i + 1) % n;
        let seg_end = if j == 0 { self.len } else { self.cum[j] };
        let f = ((s - self.cum[i]) / (seg_end - self.cum[i]).max(1e-4)).clamp(0.0, 1.0);
        self.hw[i] + (self.hw[j] - self.hw[i]) * f
    }

    /// A strip that follows the varying width: `f(half_width)` gives its (inner, outer) lateral offsets.
    pub fn ribbon_w(&self, f: impl Fn(f32) -> (f32, f32), y: f32) -> Mesh {
        let n = self.n();
        let mut pos = Vec::with_capacity((n + 1) * 2);
        let mut nor = Vec::with_capacity((n + 1) * 2);
        let mut uv = Vec::with_capacity((n + 1) * 2);
        for k in 0..=n {
            let i = k % n;
            let nn = normal(self.tan[i]);
            let s = if k == n { self.len } else { self.cum[i] };
            let (a, b) = f(self.hw[i]);
            pos.push(v3(self.pts[i] + nn * a, y + self.elev[i]).to_array());
            pos.push(v3(self.pts[i] + nn * b, y + self.elev[i]).to_array());
            nor.push([0.0, 1.0, 0.0]);
            nor.push([0.0, 1.0, 0.0]);
            // u runs 0..1 across the strip whatever its width, so the dirt's rut texture stays put
            uv.push([0.0, s / 8.0]);
            uv.push([1.0, s / 8.0]);
        }
        let mut idx = Vec::with_capacity(n * 6);
        for k in 0..n as u32 {
            let (l0, r0, l1, r1) = (2 * k, 2 * k + 1, 2 * k + 2, 2 * k + 3);
            idx.extend_from_slice(&[l0, r0, l1, r0, r1, l1]);
        }
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_indices(Indices::U32(idx))
    }

    /// The road itself. Where it opens up, the same dirt carries on across all of it.
    fn surface(&self) -> Mesh {
        const COLS: usize = 22;
        let n = self.n();
        let (mut pos, mut nor, mut uv, mut idx) = (vec![], vec![], vec![], vec![]);
        for k in 0..=n {
            let i = k % n;
            let s = if k == n { self.len } else { self.cum[i] };
            for c in 0..=COLS {
                let lat = self.hw[i] * (2.0 * c as f32 / COLS as f32 - 1.0);
                pos.push(v3(self.pts[i] + normal(self.tan[i]) * lat, self.elev[i]).to_array());
                nor.push([0.0, 1.0, 0.0]);
                uv.push([0.5 + 0.5 * lat / self.hw[i].min(15.0), s / 8.0]);
            }
        }
        let w = COLS as u32 + 1;
        for k in 0..n as u32 {
            for c in 0..COLS as u32 {
                let (l0, r0, l1, r1) = (k * w + c, k * w + c + 1, (k + 1) * w + c, (k + 1) * w + c + 1);
                idx.extend_from_slice(&[l0, r0, l1, r0, r1, l1]);
            }
        }
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_indices(Indices::U32(idx))
    }

    /// The highest the grass may be at q so it doesn't spill onto the dirt (a shortcut joining from above
    /// lifts the ground around it).
    fn grass_cap(&self, q: Vec2) -> f32 {
        let j = self.nearest_global(q);
        let d = q - self.pts[j];
        let out = d.length() - self.hw[j];
        let road = self.elev[j] + self.slope(j) * d.dot(self.tan[j]);
        if out > 12.0 {
            f32::MAX
        } else if out > 0.0 {
            road - 0.02 + out * 0.3
        } else {
            road - 0.15 + out * 0.3
        }
    }

    /// Uphill grade at sample i (rise / run, positive = climbing).
    pub fn slope(&self, i: usize) -> f32 {
        let n = self.n();
        let (a, b) = ((i + n - 1) % n, (i + 1) % n);
        (self.elev[b] - self.elev[a]) / self.pts[b].distance(self.pts[a]).max(0.1)
    }

    pub fn n(&self) -> usize {
        self.pts.len()
    }

    pub fn nearest(&self, p: Vec2, hint: usize) -> usize {
        let n = self.n() as i32;
        let mut best = hint;
        let mut bd = f32::MAX;
        for k in -30..=30 {
            let i = ((hint as i32 + k).rem_euclid(n)) as usize;
            let d = self.pts[i].distance_squared(p);
            if d < bd {
                bd = d;
                best = i;
            }
        }
        best
    }

    pub fn nearest_global(&self, p: Vec2) -> usize {
        let mut best = 0;
        let mut bd = f32::MAX;
        for (i, q) in self.pts.iter().enumerate() {
            let d = q.distance_squared(p);
            if d < bd {
                bd = d;
                best = i;
            }
        }
        best
    }

    /// (distance along tangent from sample, signed lateral offset)
    pub fn project(&self, p: Vec2, i: usize) -> (f32, f32) {
        let d = p - self.pts[i];
        (d.dot(self.tan[i]), d.dot(normal(self.tan[i])))
    }

    pub fn point_at(&self, s: f32) -> (Vec2, Vec2) {
        let s = s.rem_euclid(self.len);
        let n = self.n();
        let i = self.cum.partition_point(|&c| c <= s).saturating_sub(1);
        let j = (i + 1) % n;
        let seg_end = if j == 0 { self.len } else { self.cum[j] };
        let f = ((s - self.cum[i]) / (seg_end - self.cum[i]).max(1e-4)).clamp(0.0, 1.0);
        (self.pts[i].lerp(self.pts[j], f), self.tan[i].lerp(self.tan[j], f).normalize())
    }

    /// Vertical strip hanging under the track edge at lateral offset lat (hides the terrain seam).
    pub fn skirt(&self, side: f32, extra: f32, depth: f32) -> Mesh {
        let n = self.n();
        let mut pos = Vec::with_capacity((n + 1) * 2);
        let mut nor = Vec::with_capacity((n + 1) * 2);
        let mut uv = Vec::with_capacity((n + 1) * 2);
        for k in 0..=n {
            let i = k % n;
            let nn = normal(self.tan[i]);
            let lat = side * (self.hw[i] + extra);
            let q = self.pts[i] + nn * lat;
            pos.push(v3(q, self.elev[i] + 0.01).to_array());
            pos.push(v3(q, self.elev[i] - depth).to_array());
            let o = (nn * lat.signum()).extend(0.0);
            nor.push([o.x, 0.0, o.y]);
            nor.push([o.x, 0.0, o.y]);
            uv.push([0.0, k as f32]);
            uv.push([1.0, k as f32]);
        }
        let mut idx = Vec::with_capacity(n * 6);
        for k in 0..n as u32 {
            let (a0, b0, a1, b1) = (2 * k, 2 * k + 1, 2 * k + 2, 2 * k + 3);
            idx.extend_from_slice(&[a0, b0, a1, b0, b1, a1]);
        }
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_indices(Indices::U32(idx))
    }

    pub fn ribbon(&self, a: f32, b: f32, y: f32) -> Mesh {
        let n = self.n();
        let mut pos = Vec::with_capacity((n + 1) * 2);
        let mut nor = Vec::with_capacity((n + 1) * 2);
        let mut uv = Vec::with_capacity((n + 1) * 2);
        for k in 0..=n {
            let i = k % n;
            let nn = normal(self.tan[i]);
            let s = if k == n { self.len } else { self.cum[i] };
            pos.push(v3(self.pts[i] + nn * a, y + self.elev[i]).to_array());
            pos.push(v3(self.pts[i] + nn * b, y + self.elev[i]).to_array());
            nor.push([0.0, 1.0, 0.0]);
            nor.push([0.0, 1.0, 0.0]);
            uv.push([0.0, s / 8.0]);
            uv.push([1.0, s / 8.0]);
        }
        let mut idx = Vec::with_capacity(n * 6);
        for k in 0..n as u32 {
            let (l0, r0, l1, r1) = (2 * k, 2 * k + 1, 2 * k + 2, 2 * k + 3);
            idx.extend_from_slice(&[l0, r0, l1, r0, r1, l1]);
        }
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_indices(Indices::U32(idx))
    }
}

fn flat(mats: &mut Assets<StandardMaterial>, c: Color) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: c,
        perceptual_roughness: 0.95,
        cull_mode: None,
        ..default()
    })
}

/// Marker for crowd members that bounce.
#[derive(Component)]
pub struct Spectator {
    pub phase: f32,
    pub base_y: f32,
}

pub fn spawn_track(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    ma: &ModelAssets,
    track: &Track,
    map: &MapDef,
) {
    let mut rng = rand::thread_rng();
    // width at the start line (checkerboard, arch, grandstand)
    let hw = track.hw[0];

    // Ground: heightfield terrain (flat by the track, hills beyond, mountains on the horizon)
    spawn_terrain(commands, meshes, mats, images, track, map);
    // (no grass up in the clouds)
    if !map.cloud {
        spawn_grass_fields(commands, meshes, mats, track, map);
    }
    // Dirt: churned, pebbly, with darker hoof-worn racing lines
    // Cloud Nine: a rainbow down each edge of the road
    let rainbow_tex = map.cloud.then(|| {
        make_texture(images, 128, 5, |u, v| {
            let bands = [[0.95, 0.2, 0.2], [1.0, 0.55, 0.1], [1.0, 0.9, 0.15], [0.25, 0.85, 0.3], [0.2, 0.55, 1.0], [0.35, 0.3, 0.9], [0.7, 0.35, 0.95]];
            let b = bands[((u * 7.0) as usize).min(6)];
            let k = 0.9 + 0.1 * (v * 6.28 * 4.0).sin();
            [b[0] * k, b[1] * k, b[2] * k]
        })
    });
    let (dirt_tex, dirt_nrm) = dirt_maps(images);
    let edges: &[f32] = if map.arena { &[] } else { &[-1.0, 1.0] };
    let mut dirt_mesh = if map.arena { arena_disc() } else { track.surface() };
    let _ = dirt_mesh.generate_tangents();
    // Large-scale light/dark patches (world-space, non-repeating) so the 8 m texture tile doesn't
    // read as a pattern at speed: damp and dry dirt, worn patches.
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = dirt_mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        let cols: Vec<[f32; 4]> = p
            .iter()
            .map(|v| {
                let k = 0.8 + 0.4 * wfbm(v[0] / 23.0, v[2] / 23.0, 71, 3);
                let warm = wnoise(v[0] / 61.0, v[2] / 61.0, 72) - 0.5;
                [k * (1.0 + 0.06 * warm), k, k * (1.0 - 0.08 * warm), 1.0]
            })
            .collect();
        dirt_mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
    }
    commands.spawn((
        Mesh3d(meshes.add(dirt_mesh)),
        MeshMaterial3d(mats.add(StandardMaterial {
                base_color: map.dirt,
                base_color_texture: Some(dirt_tex.clone()),
                normal_map_texture: Some(dirt_nrm),
                uv_transform: DIRT_UV,
                perceptual_roughness: 0.9,
                reflectance: 0.35,
                cull_mode: None,
                ..default()
            })),
        DespawnOnExit(GameState::Race),
    ));
    let skirt_m = flat(mats, map.dirt.mix(&Color::BLACK, 0.45));
    for &side in edges {
        commands.spawn((Mesh3d(meshes.add(track.skirt(side, 0.6, 2.5))), MeshMaterial3d(skirt_m.clone()), DespawnOnExit(GameState::Race)));
    }
    let white = flat(mats, Color::srgb(0.95, 0.95, 0.92));
    let (edge_m, edge_w) = match &rainbow_tex {
        Some(t) => (mats.add(StandardMaterial { base_color_texture: Some(t.clone()), emissive: LinearRgba::rgb(0.5, 0.5, 0.5), emissive_texture: Some(t.clone()), perceptual_roughness: 1.0, reflectance: 0.0, cull_mode: None, ..default() }), 2.2),
        None => (white.clone(), 0.5),
    };
    for &side in edges {
        commands.spawn((
            Mesh3d(meshes.add(track.ribbon_w(move |w| if side > 0.0 { (w - edge_w, w) } else { (-w, -w + edge_w) }, 0.02))),
            MeshMaterial3d(edge_m.clone()),
            DespawnOnExit(GameState::Race),
        ));
    }

    // Start / finish: checkerboard + arch
    let black = flat(mats, Color::srgb(0.05, 0.05, 0.05));
    let sq = meshes.add(Cuboid::new(1.0, 0.03, 1.0));
    let t0 = track.tan[0];
    let n0 = normal(t0);
    let rot = Quat::from_rotation_y(heading_of(t0));
    let e0 = track.elev[0];
    let cells = if map.arena { 0 } else { (hw * 2.0) as i32 };
    for c in 0..cells {
        for r in 0..2 {
            let lat = -hw + 0.5 + c as f32;
            let p = track.pts[0] + n0 * lat + t0 * (r as f32 - 0.5);
            commands.spawn((
                Mesh3d(sq.clone()),
                MeshMaterial3d(if (c + r) % 2 == 0 { white.clone() } else { black.clone() }),
                Transform::from_translation(v3(p, e0 + 0.03)).with_rotation(rot),
                DespawnOnExit(GameState::Race),
            ));
        }
    }
    let red = flat(mats, Color::srgb(0.85, 0.15, 0.12));
    let pole = meshes.add(Cuboid::new(0.6, 9.0, 0.6));
    for &side in edges {
        let p = track.pts[0] + n0 * (hw + 1.5) * side;
        commands.spawn((
            Mesh3d(pole.clone()),
            MeshMaterial3d(red.clone()),
            Transform::from_translation(v3(p, e0 + 4.5)).with_rotation(rot),
            DespawnOnExit(GameState::Race),
        ));
    }
    if !map.arena {
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(hw * 2.0 + 4.0, 1.8, 0.4))),
        MeshMaterial3d(red.clone()),
        Transform::from_translation(v3(track.pts[0], e0 + 9.0)).with_rotation(rot),
        DespawnOnExit(GameState::Race),
    ));
    }

    // No fences: the course is open, the grass just slows you. Chevron boards on the outside of the
    // sharper bends show which way it goes (and where the runoff ends).
    let post = meshes.add(Cuboid::new(0.25, 1.4, 0.25));
    let fence = flat(mats, Color::srgb(0.98, 0.98, 0.98));
    if map.arena {
        arena_fence(commands, meshes, mats);
    } else {
        let board = meshes.add(Cuboid::new(2.6, 1.3, 0.12));
        let bar = meshes.add(Cuboid::new(0.32, 1.0, 0.14));
        let black_m = flat(mats, Color::srgb(0.06, 0.06, 0.06));
        let yellow_m = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.82, 0.1), emissive: LinearRgba::rgb(0.25, 0.18, 0.0), perceptual_roughness: 0.6, ..default() });
        let leg = meshes.add(Cuboid::new(0.14, 1.6, 0.14));
        let wood = flat(mats, Color::srgb(0.4, 0.28, 0.16));
        let n = track.n();
        let mut s = 0.0;
        let mut since = f32::MAX;
        while s < track.len {
            let i = track.cum.partition_point(|&c| c <= s).saturating_sub(1);
            let bend = wrap_angle(heading_of(track.tan[(i + 8) % n]) - heading_of(track.tan[(i + n - 8) % n]));
            since += 6.0;
            if bend.abs() > 0.22 && since > 22.0 {
                since = 0.0;
                // outside of the bend: the side the track curves away from
                let (p, t) = track.point_at(s);
                let (p2, _) = track.point_at(s + 20.0);
                let inside = (p2 - p).dot(normal(t)).signum();
                let side = -inside;
                let q = p + normal(t) * side * (track.hw_s(s) + if track.twisty(s) { track.verge + 2.5 } else { 8.0 });
                if track.branch_mouth(s, side).is_none() {
                    let gy = ground(q);
                    // face the riders coming in; one root so the whole sign can be knocked flat
                    let yaw = Quat::from_rotation_y(heading_of(-t));
                    let toward = -side; // arrow points toward the inside of the bend, as seen from the rider
                    commands
                        .spawn((Transform::from_translation(v3(q, gy)).with_rotation(yaw), Visibility::default(), crate::props::Solid::sign(1.5), DespawnOnExit(GameState::Race)))
                        .with_children(|c| {
                            c.spawn((Mesh3d(board.clone()), MeshMaterial3d(black_m.clone()), Transform::from_xyz(0.0, 1.9, 0.0)));
                            // a ">" pointing the way the track turns (two slanted bars, in front of the board)
                            for (dy, ang) in [(0.25f32, 0.7f32), (-0.25, -0.7)] {
                                c.spawn((Mesh3d(bar.clone()), MeshMaterial3d(yellow_m.clone()), Transform::from_xyz(0.0, 1.9 + dy, 0.08).with_rotation(Quat::from_rotation_z(ang * toward)).with_scale(Vec3::new(1.0, 0.62, 1.0))));
                            }
                            for o in [-1.0f32, 1.0] {
                                c.spawn((Mesh3d(leg.clone()), MeshMaterial3d(wood.clone()), Transform::from_xyz(o, 0.8, 0.0)));
                            }
                        });
                }
            }
            s += 6.0;
        }
    }

    // ---------------- shortcuts
    let plank = flat(mats, Color::srgb(0.45, 0.3, 0.16));
    let rope = flat(mats, Color::srgb(0.75, 0.62, 0.38));
    let asphalt = mats.add(StandardMaterial { base_color: Color::srgb(0.27, 0.27, 0.29), perceptual_roughness: 0.85, cull_mode: None, ..default() });
    let yellow = flat(mats, Color::srgb(0.95, 0.8, 0.1));
    let trail = mats.add(StandardMaterial { base_color: map.dirt.mix(&Color::srgb(0.35, 0.25, 0.15), 0.4), base_color_texture: Some(dirt_tex.clone()), uv_transform: DIRT_UV, perceptual_roughness: 0.95, cull_mode: None, ..default() });
    let sign_board = meshes.add(Cuboid::new(4.0, 1.6, 0.15));
    // (the sky road and its trampoline are built in props.rs)
    for b in track.branches.iter().filter(|b| b.kind != Shortcut::SkyRoad) {
        let bw = b.half_w;
        match b.kind {
            Shortcut::SkyRoad => {}
            Shortcut::GoatTrail => {
                commands.spawn((Mesh3d(meshes.add(b.ribbon(Some(track), -bw, bw, 0.0))), MeshMaterial3d(trail.clone()), DespawnOnExit(GameState::Race)));
            }
            Shortcut::Highway => {
                commands.spawn((Mesh3d(meshes.add(b.ribbon(Some(track), -bw, bw, 0.0))), MeshMaterial3d(asphalt.clone()), DespawnOnExit(GameState::Race)));
                commands.spawn((Mesh3d(meshes.add(b.ribbon(Some(track), -0.18, 0.18, 0.02))), MeshMaterial3d(yellow.clone()), DespawnOnExit(GameState::Race)));
            }
        }
        // edge posts (and rope) so you can see where the trail goes
        let mut s = 14.0;
        while s < b.len - 14.0 {
            let (p, t) = b.point_at(s);
            let y = b.elev[b.cum.partition_point(|&c| c <= s).saturating_sub(1)];
            for side in [-1.0f32, 1.0] {
                let q = p + normal(t) * (bw + 0.5) * side;
                commands.spawn((Mesh3d(post.clone()), MeshMaterial3d(if b.kind == Shortcut::Highway { fence.clone() } else { plank.clone() }), Transform::from_translation(v3(q, y + 0.7)), DespawnOnExit(GameState::Race)));
            }
            s += if b.kind == Shortcut::Highway { 12.0 } else { 6.0 };
        }
        // rickety bridge across the middle of the goat trail
        if b.kind == Shortcut::GoatTrail {
            let (s0, s1) = (b.len * 0.42, b.len * 0.58);
            let mut s = s0;
            while s < s1 {
                let (p, t) = b.point_at(s);
                let y = b.elev[b.cum.partition_point(|&c| c <= s).saturating_sub(1)];
                commands.spawn((
                    Mesh3d(ma.cube.clone()),
                    MeshMaterial3d(plank.clone()),
                    Transform::from_translation(v3(p, y + 0.12)).with_rotation(Quat::from_rotation_y(heading_of(t))).with_scale(Vec3::new(bw * 2.2, 0.16, 0.55)),
                    DespawnOnExit(GameState::Race),
                ));
                for side in [-1.0f32, 1.0] {
                    let q = p + normal(t) * (bw + 0.3) * side;
                    commands.spawn((Mesh3d(ma.cube.clone()), MeshMaterial3d(rope.clone()), Transform::from_translation(v3(q, y + 1.1)).with_rotation(Quat::from_rotation_y(heading_of(t))).with_scale(Vec3::new(0.08, 0.08, 0.7)), DespawnOnExit(GameState::Race)));
                }
                s += 0.75;
            }
        }
        // signboard at the mouth, set back from the main track's edge
        let i = track.cum.partition_point(|&c| c <= b.s_a).saturating_sub(1);
        let sp = track.pts[i] - track.tan[i] * 12.0 + normal(track.tan[i]) * b.side * (track.hw[i] + 4.0);
        let board_m = flat(mats, if b.kind == Shortcut::Highway { Color::srgb(0.15, 0.4, 0.85) } else { Color::srgb(0.2, 0.55, 0.2) });
        let yaw = Quat::from_rotation_y(heading_of(track.tan[i]));
        let gy = ground(sp);
        commands
            .spawn((Transform::from_translation(v3(sp, gy)).with_rotation(yaw), Visibility::default(), crate::props::Solid::sign(2.0), DespawnOnExit(GameState::Race)))
            .with_children(|c| {
                c.spawn((Mesh3d(sign_board.clone()), MeshMaterial3d(board_m), Transform::from_xyz(0.0, 3.2, 0.0)));
                c.spawn((Mesh3d(ma.cube.clone()), MeshMaterial3d(white.clone()), Transform::from_xyz(0.0, 3.2, -0.1).with_scale(Vec3::new(3.0, 0.2, 0.05))));
                for o in [-1.6f32, 1.6] {
                    c.spawn((Mesh3d(post.clone()), MeshMaterial3d(plank.clone()), Transform::from_xyz(o, 1.2, 0.0).with_scale(Vec3::new(1.0, 1.8, 1.0))));
                }
            });
    }

    // Scenery: trees, rocks, bushes, grass, flowers, hay, cows (spectating, judging), clouds
    let trunk = meshes.add(Cylinder::new(0.4, 3.0));
    let trunk_m = flat(mats, Color::srgb(0.42, 0.27, 0.14));
    let greens: Vec<Handle<StandardMaterial>> = [
        Color::srgb(0.13, 0.38, 0.15),
        Color::srgb(0.2, 0.5, 0.18),
        Color::srgb(0.32, 0.58, 0.2),
        Color::srgb(0.1, 0.3, 0.16),
    ]
    .into_iter()
    .map(|c| flat(mats, c))
    .collect();
    let rock_ms: Vec<Handle<StandardMaterial>> =
        [0.45, 0.55, 0.62].into_iter().map(|g| flat(mats, Color::srgb(g, g * 0.98, g * 0.95))).collect();
    let hay = meshes.add(Cylinder::new(1.0, 1.6));
    let hay_m = flat(mats, Color::srgb(0.9, 0.78, 0.35));
    let cow_m = flat(mats, Color::srgb(0.97, 0.97, 0.97));
    let spot_m = flat(mats, Color::srgb(0.08, 0.08, 0.08));
    let pink = flat(mats, Color::srgb(0.95, 0.6, 0.65));
    let canopies: Vec<Handle<Mesh>> = (0..6).map(|s| meshes.add(canopy_mesh(s))).collect();
    let pines: Vec<Handle<Mesh>> = (0..4).map(|s| meshes.add(pine_mesh(s))).collect();
    let rocks: Vec<Handle<Mesh>> = (0..5).map(|s| meshes.add(rock_mesh(300 + s))).collect();
    // The twisty bits run through thick woods, right up to the road: it all goes past very close.
    for (a, b) in track.twists.iter().filter(|_| !map.cloud) {
        let mut s = *a;
        while s < *b {
            let (p, t) = track.point_at(s);
            for side in [-1.0f32, 1.0] {
                let q = p + normal(t) * side * (track.hw_s(s) + track.verge + rng.gen_range(3.0..11.0));
                let room = track.hw_s(s) + track.verge + 2.5;
                if track.pts.iter().any(|o| o.distance_squared(q) < room * room) || track.on_rails(q, 4.0) || track.branches.iter().any(|b| b.pts.iter().step_by(2).any(|o| o.distance(q) < b.half_w + 7.0)) {
                    continue;
                }
                let k = rng.gen_range(0.9..1.7);
                commands
                    .spawn((Transform::from_translation(v3(q, ground(q) - 0.2)).with_scale(Vec3::new(k, k * rng.gen_range(1.0..1.4), k)), Visibility::default(), DespawnOnExit(GameState::Race)))
                    .with_children(|c| {
                        c.spawn((Mesh3d(trunk.clone()), MeshMaterial3d(trunk_m.clone()), Transform::from_xyz(0.0, 1.5, 0.0)));
                        c.spawn((Mesh3d(pines[rand::thread_rng().gen_range(0..pines.len())].clone()), MeshMaterial3d(greens[rand::thread_rng().gen_range(0..greens.len())].clone()), Transform::default()));
                    });
            }
            s += 5.5;
        }
    }
    let boulder = flat(mats, map.dirt.mix(&Color::srgb(0.5, 0.47, 0.45), 0.55));
    if map.cloud {
        // spires of rock all along the pass, closest where it twists
        let spires: Vec<Handle<Mesh>> = (0..6).map(|s| meshes.add(spire_mesh(s))).collect();
        let spire_ms: Vec<Handle<StandardMaterial>> = [0.62, 0.74, 0.86].into_iter().map(|k| flat(mats, map.ground.mix(&Color::srgb(0.45, 0.34, 0.3), 0.4).darker(0.5 * (1.0 - k)))).collect();
        let mut s = 0.0;
        while s < track.len {
            let (p, t) = track.point_at(s);
            for side in [-1.0f32, 1.0] {
                let wide = rng.gen_range(5.0..11.0f32);
                let out = track.runoff(s) + wide * 0.6 + 1.5;
                let q = p + normal(t) * side * (track.hw_s(s) + out + rng.gen_range(0.0f32..1.0).powi(2) * 30.0);
                let i = track.nearest_global(q);
                if track.pts[i].distance(q) < track.hw[i] + out - 0.5 || track.branches.iter().any(|b| b.pts.iter().step_by(2).any(|o| o.distance(q) < b.half_w + wide + 4.0)) {
                    continue;
                }
                let tall = wide * rng.gen_range(1.6..4.2);
                commands.spawn((
                    Mesh3d(spires[rng.gen_range(0..spires.len())].clone()),
                    MeshMaterial3d(spire_ms[rng.gen_range(0..spire_ms.len())].clone()),
                    Transform::from_translation(v3(q, ground(q) - 2.5)).with_rotation(Quat::from_rotation_y(rng.gen_range(0.0..6.28)) * Quat::from_rotation_z(rng.gen_range(-0.08..0.08))).with_scale(Vec3::new(wide, tall, wide * rng.gen_range(0.7..1.2))),
                    DespawnOnExit(GameState::Race),
                ));
            }
            s += 11.0;
        }
        // and the rainbow, right over the top of it all
        let mid = track.pts.iter().sum::<Vec2>() / track.n() as f32;
        for (k, c) in [[0.95, 0.2, 0.2], [1.0, 0.55, 0.1], [1.0, 0.9, 0.15], [0.25, 0.85, 0.3], [0.2, 0.55, 1.0], [0.35, 0.3, 0.9], [0.7, 0.35, 0.95]].into_iter().enumerate() {
            let m = mats.add(StandardMaterial { base_color: Color::srgba(c[0], c[1], c[2], 0.45), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
            let r = 560.0 - 13.0 * k as f32;
            commands.spawn((
                Mesh3d(meshes.add(Torus::new(r - 6.5, r + 6.5).mesh().major_resolution(128).minor_resolution(8))),
                MeshMaterial3d(m),
                Transform::from_translation(v3(mid, -40.0)).with_rotation(Quat::from_rotation_x(1.45)),
                bevy::light::NotShadowCaster,
                DespawnOnExit(GameState::Race),
            ));
        }
    }
    for (k, r) in track.rocks.iter().enumerate() {
        // (a couple of metres of it under the ground)
        commands.spawn((
            Mesh3d(rocks[k % rocks.len()].clone()),
            MeshMaterial3d(boulder.clone()),
            Transform::from_translation(v3(r.pos, ground(r.pos) + r.r * 0.35)).with_rotation(Quat::from_rotation_y(k as f32 * 1.9)).with_scale(Vec3::new(2.1, 1.7 + 0.5 * (k % 3) as f32, 2.1) * r.r),
            DespawnOnExit(GameState::Race),
        ));
    }
    // Something enormous died out there. You can ride through its ribs.
    if let Some((a, b)) = track.open.iter().filter(|_| !map.cloud).max_by(|x, y| (track.jumping(x.0) as u8, x.1 - x.0).partial_cmp(&(track.jumping(y.0) as u8, y.1 - y.0)).unwrap().reverse()) {
        let bone = flat(mats, Color::srgb(0.93, 0.9, 0.8));
        let s0 = if track.jumping(*a) { b - 150.0 } else { (a + b) * 0.5 - 35.0 };
        for k in 0..8 {
            let (p, t) = track.point_at(s0 + 9.0 * k as f32);
            let r = 15.0 - 0.28 * (k as f32 - 3.0).powi(2);
            let y = ground(p) + 1.0;
            let turn = Quat::from_rotation_y(heading_of(t));
            commands.spawn((Mesh3d(meshes.add(Torus::new(r - 0.8, r + 0.8))), MeshMaterial3d(bone.clone()), Transform::from_translation(v3(p, y)).with_rotation(turn * Quat::from_rotation_x(1.32)), DespawnOnExit(GameState::Race)));
            commands.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(bone.clone()), Transform::from_translation(v3(p, y + r)).with_rotation(turn).with_scale(Vec3::new(3.2, 3.4, 7.5)), DespawnOnExit(GameState::Race)));
        }
    }
    let mut placed = 0;
    let mut tries = 0;
    // (no trees, rocks or cows up in the clouds)
    let tree_target = if map.cloud { 0 } else { 1400 };
    while placed < tree_target && tries < 12000 {
        tries += 1;
        // Clustered: woods are where the forest noise says so; open pasture near the track.
        let p = Vec2::new(rng.gen_range(-700.0..700.0), rng.gen_range(-700.0..700.0));
        let i = track.nearest_global(p);
        let d = track.pts[i].distance(p);
        // nothing solid in the run-off grass (no fences now: you can ride out there)
        if track.dist(p) < HALF_WIDTH + RUNOFF + 3.0 || track.on_rails(p, 4.0) {
            continue;
        }
        let forest = wfbm(p.x / 90.0, p.y / 90.0, 55, 3);
        let near = d < 70.0;
        if !near && forest < 0.5 && rng.gen::<f32>() > 0.15 {
            continue;
        }
        let gy = track.height_at(p, d);
        if gy > 60.0 {
            continue; // tree line
        }
        placed += 1;
        // Out in the woods it's (almost) all trees; props and cows stay by the rail.
        let roll: f32 = if near { rng.gen() } else { rng.gen::<f32>() * 0.6 };
        let yaw = Quat::from_rotation_y(rng.gen_range(0.0..6.28));
        let g = || greens[rand::thread_rng().gen_range(0..greens.len())].clone();
        if roll < 0.3 {
            // pine: stacked cones
            let s = rng.gen_range(0.8..1.6);
            let gm = g();
            commands
                .spawn((
                    Transform::from_translation(v3(p, gy - 0.2))
                        .with_scale(Vec3::new(s, s * rng.gen_range(0.9..1.4), s))
                        .with_rotation(Quat::from_rotation_z(rng.gen_range(-0.04..0.04))),
                    Visibility::default(),
                    DespawnOnExit(GameState::Race),
                ))
                .with_children(|c| {
                    c.spawn((Mesh3d(trunk.clone()), MeshMaterial3d(trunk_m.clone()), Transform::from_xyz(0.0, 1.5, 0.0)));
                    c.spawn((Mesh3d(pines[rand::thread_rng().gen_range(0..pines.len())].clone()), MeshMaterial3d(gm.clone()), Transform::default()));
                });
        } else if roll < 0.58 {
            // round lollipop tree: trunk + blobby canopy
            let s = rng.gen_range(0.8..1.5);
            let gm = g();
            let canopy = canopies[rng.gen_range(0..canopies.len())].clone();
            commands
                .spawn((Transform::from_translation(v3(p, gy - 0.2)).with_scale(Vec3::splat(s)).with_rotation(yaw), Visibility::default(), DespawnOnExit(GameState::Race)))
                .with_children(|c| {
                    c.spawn((Mesh3d(trunk.clone()), MeshMaterial3d(trunk_m.clone()), Transform::from_xyz(0.0, 1.8, 0.0).with_scale(Vec3::new(0.9, 1.3, 0.9))));
                    c.spawn((Mesh3d(canopy), MeshMaterial3d(gm.clone()), Transform::default()));
                });
        } else if roll < 0.72 {
            // rock cluster
            for _ in 0..rng.gen_range(1..4) {
                let s = Vec3::new(rng.gen_range(1.5..4.0), rng.gen_range(1.0..2.5), rng.gen_range(1.5..4.0));
                let o = Vec2::new(rng.gen_range(-2.0..2.0), rng.gen_range(-2.0..2.0));
                commands.spawn((
                    Mesh3d(rocks[rng.gen_range(0..rocks.len())].clone()),
                    MeshMaterial3d(rock_ms[rng.gen_range(0..rock_ms.len())].clone()),
                    Transform::from_translation(v3(p + o, gy + s.y * 0.15)).with_rotation(yaw).with_scale(s),
                    DespawnOnExit(GameState::Race),
                ));
            }
        } else if roll < 0.84 {
            commands.spawn((
                Mesh3d(hay.clone()),
                MeshMaterial3d(hay_m.clone()),
                Transform::from_translation(v3(p, gy + 1.0)).with_rotation(yaw * Quat::from_rotation_z(1.5708)),
                DespawnOnExit(GameState::Race),
            ));
        } else {
            // Cow facing the track, judging you
            let face = Quat::from_rotation_y(heading_of((track.pts[i] - p).normalize()));
            commands
                .spawn((Transform::from_translation(v3(p, gy)).with_rotation(face), Visibility::default(), DespawnOnExit(GameState::Race)))
                .with_children(|c| {
                    c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(cow_m.clone()), Transform::from_xyz(0.0, 1.4, 0.0).with_scale(Vec3::new(1.4, 1.25, 2.4))));
                    c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(spot_m.clone()), Transform::from_xyz(0.45, 1.6, 0.2).with_scale(Vec3::new(0.6, 0.6, 0.8))));
                    c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(spot_m.clone()), Transform::from_xyz(-0.4, 1.4, -0.5).with_scale(Vec3::new(0.7, 0.6, 0.7))));
                    c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(cow_m.clone()), Transform::from_xyz(0.0, 1.9, 1.35).with_scale(Vec3::new(0.8, 0.8, 0.95))));
                    c.spawn((Mesh3d(ma.sphere.clone()), MeshMaterial3d(pink.clone()), Transform::from_xyz(0.0, 1.75, 1.8).with_scale(Vec3::new(0.6, 0.45, 0.35))));
                    for (x, z) in [(-0.4, 0.8), (0.4, 0.8), (-0.4, -0.8), (0.4, -0.8)] {
                        c.spawn((Mesh3d(ma.capsule.clone()), MeshMaterial3d(cow_m.clone()), Transform::from_xyz(x, 0.45, z).with_scale(Vec3::new(0.3, 0.45, 0.3))));
                    }
                });
        }
    }

    // Bushes along the fence line and out in the fields (grass + flowers come from the merged grass fields).
    for _ in 0..if map.cloud { 0 } else { 500 } {
        let s = rng.gen_range(0.0..track.len);
        let (p, t) = track.point_at(s);
        let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        let w = track.hw_s(s);
        let lat = rng.gen_range(w + 3.0..w + 60.0);
        let q = p + normal(t) * lat * side;
        if track.dist(q) < HALF_WIDTH + 2.5 || track.on_rails(q, 2.0) {
            continue;
        }
        let y = track.height_at(q, lat);
        let gm = greens[rng.gen_range(0..greens.len())].clone();
        for _ in 0..rng.gen_range(3..6) {
            let o = Vec2::new(rng.gen_range(-1.2..1.2), rng.gen_range(-1.2..1.2));
            commands.spawn((
                Mesh3d(ma.sphere.clone()),
                MeshMaterial3d(gm.clone()),
                Transform::from_translation(v3(q + o, y + 0.5)).with_scale(Vec3::new(1.0, 0.8, 1.0) * rng.gen_range(1.2..2.2)),
                DespawnOnExit(GameState::Race),
            ));
        }
    }
    // (Clouds are drawn by the sky shader now, see gfx.rs / shaders/sky.wgsl.)

    // Grandstand + crowd near the finish line
    let stand_m = flat(mats, Color::srgb(0.55, 0.55, 0.6));
    let person = meshes.add(Cuboid::new(0.6, 1.0, 0.5));
    let side = if map.arena && (track.pts[0] + n0).length() < track.pts[0].length() { -1.0 } else { 1.0 };
    let base = track.pts[0] + n0 * (hw + RUNOFF + 3.0) * side;
    for row in 0..4 {
        let h = row as f32 * 1.0;
        let off = n0 * row as f32 * 1.4 * side;
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(30.0, 0.6, 1.4))),
            MeshMaterial3d(stand_m.clone()),
            Transform::from_translation(gv3(base + off, h + 0.3)).with_rotation(rot),
            DespawnOnExit(GameState::Race),
        ));
        for k in 0..20 {
            let along = -14.0 + k as f32 * 1.45 + rng.gen_range(-0.2..0.2);
            let p = base + off + t0 * along;
            let col = Color::hsl(rng.gen_range(0.0..360.0), 0.7, 0.55);
            let y = h + 1.1 + ground(p);
            commands.spawn((
                Mesh3d(person.clone()),
                MeshMaterial3d(flat(mats, col)),
                Transform::from_translation(v3(p, y)).with_rotation(rot),
                Spectator { phase: rng.gen_range(0.0..6.28), base_y: y },
                DespawnOnExit(GameState::Race),
            ));
        }
    }
}

pub fn bounce_spectators(time: Res<Time>, mut q: Query<(&Spectator, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (s, mut tr) in &mut q {
        tr.translation.y = s.base_y + ((t * 9.0 + s.phase).sin().max(0.0)) * 0.5;
    }
}

// ------------------------------------------------------------ procedural textures + meshes

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

/// Tileable value noise on [0,1)^2 with `period` cells.
pub(crate) fn vnoise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let x = u * period as f32;
    let y = v * period as f32;
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let w = |a: i32| a.rem_euclid(period);
    let h00 = hash(w(xi), w(yi), seed);
    let h10 = hash(w(xi + 1), w(yi), seed);
    let h01 = hash(w(xi), w(yi + 1), seed);
    let h11 = hash(w(xi + 1), w(yi + 1), seed);
    let a = h00 + (h10 - h00) * s(fx);
    let b = h01 + (h11 - h01) * s(fx);
    a + (b - a) * s(fy)
}

pub(crate) fn fbm(u: f32, v: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    for (i, p) in [4, 8, 16, 32, 64].into_iter().enumerate() {
        sum += vnoise(u, v, p, seed + i as u32) * amp;
        amp *= 0.55;
    }
    sum - 0.5
}

/// The dirt texture is 26 m across and 16 m along (the track's own v runs 8 m a tile).
const DIRT_UV: bevy::math::Affine2 = bevy::math::Affine2::from_cols(Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.5), Vec2::ZERO);

/// Value noise with its own number of cells each way, so it isn't stretched on a tile that isn't square.
fn vnoise2(u: f32, v: f32, pu: i32, pv: i32, seed: u32) -> f32 {
    let (x, y) = (u * pu as f32, v * pv as f32);
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (s(x - xi as f32), s(y - yi as f32));
    let h = |a: i32, b: i32| hash(a.rem_euclid(pu), b.rem_euclid(pv), seed);
    let a = h(xi, yi) + (h(xi + 1, yi) - h(xi, yi)) * fx;
    let b = h(xi, yi + 1) + (h(xi + 1, yi + 1) - h(xi, yi + 1)) * fx;
    a + (b - a) * fy
}

/// Scattered round things, one to a cell at most: (how far in from the edge 0..1, offset from its middle in cells, its random number).
fn scatter(u: f32, v: f32, pu: i32, pv: i32, odds: f32, seed: u32) -> (f32, Vec2, f32) {
    let p = Vec2::new(u * pu as f32, v * pv as f32);
    let c = p.floor();
    let mut best = (0.0, Vec2::ZERO, 0.0);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (i, j) = (c.x as i32 + dx, c.y as i32 + dy);
            let h = |k: u32| hash(i.rem_euclid(pu), j.rem_euclid(pv), seed + k);
            let r = h(0);
            if r > odds {
                continue;
            }
            let size = 0.2 + 0.28 * h(3);
            let o = p - Vec2::new(i as f32 + 0.25 + 0.5 * h(1), j as f32 + 0.25 + 0.5 * h(2));
            let k = 1.0 - o.length() / size;
            if k > best.0 {
                best = (k, o, h(4));
            }
        }
    }
    best
}

/// Churned dirt: lumps, small stones and hoofprints, worn smoother along the racing lines. Made once.
fn dirt_maps(images: &mut Assets<Image>) -> (Handle<Image>, Handle<Image>) {
    static MADE: std::sync::OnceLock<(Handle<Image>, Handle<Image>)> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        const N: usize = 1024;
        let mut high = vec![0.0f32; N * N];
        let mut shade = vec![0.0f32; N * N];
        for y in 0..N {
            for x in 0..N {
                let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
                let lane = (-((u - 0.3) * 8.0).powi(2)).exp() + (-((u - 0.7) * 8.0).powi(2)).exp();
                let mut n = 0.0;
                for (k, (p, a)) in [(5, 0.34), (11, 0.26), (27, 0.2), (61, 0.14), (127, 0.1)].into_iter().enumerate() {
                    n += a * vnoise2(u, v, p * 8 / 5, p, 300 + k as u32);
                }
                let n = n - 0.5;
                let (stone, _, sr) = scatter(u, v, 208, 128, 0.3 - 0.14 * lane, 410);
                let stone = (stone * 2.5).min(1.0);
                // a horseshoe: a ring with the back missing, most of them where everybody rides
                let (hoof, o, hr) = scatter(u, v, 34, 21, 0.28 + 0.3 * lane, 520);
                let ring = if hoof > 0.0 && !(o.y > 0.0 && o.x.abs() < 0.08) { (1.0 - ((o.length() - 0.15) / 0.06).abs()).max(0.0) } else { 0.0 };
                let i = y * N + x;
                high[i] = n * (1.0 - 0.35 * lane.min(1.0)) + 0.14 * stone * (0.5 + 0.5 * sr) - 0.16 * ring * (0.6 + 0.4 * hr) - 0.05 * lane;
                shade[i] = 0.82 + 0.42 * n + stone * 0.22 * (sr - 0.35) - 0.13 * ring - 0.07 * lane.min(1.0);
            }
        }
        let tex = make_texture(images, N as u32, 23, |u, v| {
            let k = shade[((v * N as f32 + 0.5) as usize % N) * N + (u * N as f32 + 0.5) as usize % N];
            [k, k * 0.97, k * 0.93]
        });
        let nrm = make_normal_map(images, N as u32, 0.4, |u, v| high[((v * N as f32 + 0.5) as usize % N) * N + (u * N as f32 + 0.5) as usize % N]);
        (tex, nrm)
    })
    .clone()
}

/// A repeating texture with mipmaps and anisotropic filtering, so the ground doesn't shimmer in the distance.
fn tiling(images: &mut Assets<Image>, size: u32, mut data: Vec<u8>, format: TextureFormat) -> Handle<Image> {
    let (mut s, mut from, mut levels) = (size as usize, 0usize, 1);
    while s > 1 {
        let h = s / 2;
        let end = data.len();
        for y in 0..h {
            for x in 0..h {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| data[from + ((y * 2 + dy) * s + x * 2 + dx) * 4 + c] as u32;
                    let sum = at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1);
                    data.push(((sum + 2) / 4) as u8);
                }
            }
        }
        from = end;
        s = h;
        levels += 1;
    }
    let mut img = Image::new_uninit(Extent3d { width: size, height: size, depth_or_array_layers: 1 }, TextureDimension::D2, format, RenderAssetUsages::default());
    img.texture_descriptor.mip_level_count = levels;
    img.data = Some(data.into());
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::linear()
    });
    images.add(img)
}

/// Greyscale-ish multiplier texture (tinted by the material's base colour), repeating.
pub(crate) fn make_texture(images: &mut Assets<Image>, size: u32, _seed: u32, f: impl Fn(f32, f32) -> [f32; 3]) -> Handle<Image> {
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let c = f(x as f32 / size as f32, y as f32 / size as f32);
            for ch in c {
                data.push((ch.clamp(0.0, 1.0) * 255.0) as u8);
            }
            data.push(255);
        }
    }
    tiling(images, size, data, TextureFormat::Rgba8UnormSrgb)
}

/// A clump of ~7 leaning grass blades (thin triangles), one mesh.
/// A jagged crag: a few splintered pillars of rock leaning on each other, one unit tall.
fn spire_mesh(seed: u64) -> Mesh {
    let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(900 + seed);
    let (mut pos, mut idx): (Vec<Vec3>, Vec<u32>) = (vec![], vec![]);
    for k in 0..rng.gen_range(3..6) {
        let a = rng.gen_range(0.0..6.28f32);
        let off = Vec3::new(a.cos(), 0.0, a.sin()) * if k == 0 { 0.0 } else { rng.gen_range(0.25..0.5) };
        let (h, r) = if k == 0 { (1.0, 0.5) } else { (rng.gen_range(0.3..0.75), rng.gen_range(0.22..0.4)) };
        let lean = Vec3::new(rng.gen_range(-0.25..0.25), 0.0, rng.gen_range(-0.25..0.25)) * h;
        const SIDES: usize = 7;
        let base = pos.len() as u32;
        // rings narrowing in uneven steps, up to a broken-off top
        for (y, w) in [(0.0, 1.0), (0.22, 0.88), (0.45, 0.62), (0.7, 0.45), (0.9, 0.2), (1.0, 0.0)] {
            for j in 0..SIDES {
                let a = (j as f32 + rng.gen_range(-0.3..0.3)) / SIDES as f32 * std::f32::consts::TAU;
                let r = r * w * rng.gen_range(0.75..1.2);
                let y = if w > 0.0 { y + rng.gen_range(-0.05..0.05) } else { y };
                pos.push(off + lean * y + Vec3::new(a.cos() * r, y * h, a.sin() * r));
            }
        }
        for i in 0..5u32 {
            for j in 0..SIDES as u32 {
                let (a, b) = (base + i * SIDES as u32 + j, base + i * SIDES as u32 + (j + 1) % SIDES as u32);
                let (c, d) = (a + SIDES as u32, b + SIDES as u32);
                idx.extend([a, c, b, b, c, d]);
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_indices(Indices::U32(idx))
        .with_duplicated_vertices()
        .with_computed_flat_normals()
}

fn grass_tuft_mesh() -> Mesh {
    let mut pos = vec![];
    let mut nor = vec![];
    let mut idx = vec![];
    for k in 0..7 {
        let a = k as f32 / 7.0 * std::f32::consts::TAU + 0.3 * (k as f32).sin();
        let (s, c) = a.sin_cos();
        let r = 0.15 + 0.1 * ((k * 3) % 4) as f32;
        let base = Vec3::new(c * r, 0.0, s * r);
        let side = Vec3::new(-s, 0.0, c) * 0.07;
        let tip = base * 2.2 + Vec3::Y * (0.7 + 0.12 * (k % 3) as f32);
        let i0 = pos.len() as u32;
        for p in [base - side, base + side, tip] {
            pos.push(p.to_array());
            nor.push([c * 0.4, 0.9, s * 0.4]);
        }
        idx.extend_from_slice(&[i0, i0 + 1, i0 + 2]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_indices(Indices::U32(idx))
}
// ------------------------------------------------------------ terrain, grass, normal maps

// ------------------------------------------------------------ soft scenery meshes
// Trees and rocks are merged into one mesh each, with normals bent toward "outward from the
// centre of the shape". That gives the soft, rounded shading of the smoothed horses instead of
// faceted low-poly blobs, and one entity per tree instead of 6-8.

/// Appends `m` (transformed by `t`) to the vertex/index lists.
fn append_mesh(m: &Mesh, t: Transform, pos: &mut Vec<Vec3>, nor: &mut Vec<Vec3>, idx: &mut Vec<u32>) {
    use bevy::mesh::VertexAttributeValues as V;
    let (Some(V::Float32x3(p)), Some(V::Float32x3(n))) = (m.attribute(Mesh::ATTRIBUTE_POSITION), m.attribute(Mesh::ATTRIBUTE_NORMAL)) else { return };
    let base = pos.len() as u32;
    let mat = t.compute_affine();
    for (a, b) in p.iter().zip(n) {
        pos.push(mat.transform_point3(Vec3::from_array(*a)));
        nor.push((t.rotation * (Vec3::from_array(*b) / t.scale)).normalize_or_zero());
    }
    match m.indices() {
        Some(i) => idx.extend(i.iter().map(|k| base + k as u32)),
        None => idx.extend(base..pos.len() as u32),
    }
}

/// Bends every normal toward the direction away from `centre` (weight `w`, 0 = untouched).
fn soft_mesh(pos: Vec<Vec3>, nor: Vec<Vec3>, idx: Vec<u32>, centre: impl Fn(Vec3) -> Vec3, w: f32) -> Mesh {
    let nor: Vec<[f32; 3]> = pos.iter().zip(&nor).map(|(p, n)| n.lerp((*p - centre(*p)).normalize_or_zero(), w).normalize_or_zero().to_array()).collect();
    let pos: Vec<[f32; 3]> = pos.iter().map(|p| p.to_array()).collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_indices(Indices::U32(idx))
}

/// Round broadleaf canopy: 7-9 overlapping blobs read as one soft cloud of leaves.
pub fn canopy_mesh(seed: u64) -> Mesh {
    use rand::SeedableRng;
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let blob = Sphere::new(0.5).mesh().uv(18, 12);
    let (mut p, mut n, mut i) = (vec![], vec![], vec![]);
    for _ in 0..rng.gen_range(7..10) {
        let o = Vec3::new(rng.gen_range(-1.3..1.3), rng.gen_range(4.5..6.3), rng.gen_range(-1.3..1.3));
        append_mesh(&blob, Transform::from_translation(o).with_scale(Vec3::splat(rng.gen_range(3.0..4.6))), &mut p, &mut n, &mut i);
    }
    // centre slightly low so the top of the crown catches the sun and the underside darkens
    soft_mesh(p, n, i, |_| Vec3::new(0.0, 4.6, 0.0), 0.75)
}

/// Pine: stacked cones whose shading reads as one soft spire.
fn pine_mesh(seed: u64) -> Mesh {
    use rand::SeedableRng;
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let cone = Cone { radius: 0.5, height: 1.0 }.mesh().resolution(20).build();
    let (mut p, mut n, mut i) = (vec![], vec![], vec![]);
    for (k, (y, r)) in [(3.2, 3.2), (4.6, 2.8), (6.0, 2.2), (7.3, 1.6), (8.4, 1.0)].into_iter().enumerate() {
        let r = r * rng.gen_range(0.9..1.1);
        let t = Transform::from_xyz(0.0, y, 0.0).with_scale(Vec3::new(r * 2.0, 2.6 - k as f32 * 0.25, r * 2.0)).with_rotation(Quat::from_rotation_y(k as f32 + seed as f32));
        append_mesh(&cone, t, &mut p, &mut n, &mut i);
    }
    // outward from the trunk axis (and a bit up), so tiers blend instead of showing hard rims
    soft_mesh(p, n, i, |q| Vec3::new(0.0, q.y - 1.5, 0.0), 0.55)
}

/// Boulder: subdivided icosphere pushed around by noise, smooth-shaded.
pub(crate) fn rock_mesh(seed: u32) -> Mesh {
    let mut m = Sphere::new(0.5).mesh().ico(3).unwrap();
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for v in p.iter_mut() {
            let d = Vec3::from_array(*v).normalize();
            let k = 0.78 + 0.4 * wfbm(d.x * 2.2 + 5.0, d.z * 2.2 + d.y * 1.7, seed, 3);
            // flatter underside so rocks sit on the ground
            let flat = if d.y < -0.2 { 0.7 } else { 1.0 };
            *v = (d * 0.5 * k * Vec3::new(1.0, flat, 1.0)).to_array();
        }
    }
    m.compute_smooth_normals();
    m
}

/// Non-tiling value noise in world space, [0,1].
fn wnoise(x: f32, z: f32, seed: u32) -> f32 {
    let (xi, zi) = (x.floor() as i32, z.floor() as i32);
    let (fx, fz) = (x - xi as f32, z - zi as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let h00 = hash(xi, zi, seed);
    let h10 = hash(xi + 1, zi, seed);
    let h01 = hash(xi, zi + 1, seed);
    let h11 = hash(xi + 1, zi + 1, seed);
    let a = h00 + (h10 - h00) * s(fx);
    let b = h01 + (h11 - h01) * s(fx);
    a + (b - a) * s(fz)
}

pub(crate) fn wfbm(x: f32, z: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut f, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        sum += wnoise(x * f, z * f, seed + o) * amp;
        norm += amp;
        amp *= 0.5;
        f *= 2.03;
    }
    sum / norm
}

impl Track {
    /// Distance from `p` to the track centreline (approx: nearest sample, lateral offset).
    pub fn dist(&self, p: Vec2) -> f32 {
        let g = GROUND.read().ok().and_then(|g| g.clone());
        match g {
            Some(g) => g.sample(p).1,
            None => {
                let i = self.nearest_global(p);
                self.pts[i].distance(p)
            }
        }
    }

    /// Ground height given the distance to the track. Flat around the racing surface, rolling hills beyond,
    /// and a ring of big mountains on the horizon.
    pub fn height_at(&self, p: Vec2, _dist: f32) -> f32 {
        ground(p)
    }
}

pub(crate) fn spawn_terrain(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    track: &Track,
    map: &MapDef,
) {
    const SIZE: f32 = 2600.0;
    const N: usize = 260; // cells per side (10 m)
    let step = SIZE / N as f32;
    let w = N + 1;
    let mut h = vec![0.0f32; w * w];
    for j in 0..w {
        for i in 0..w {
            let p = Vec2::new(-SIZE * 0.5 + i as f32 * step, -SIZE * 0.5 + j as f32 * step);
            // Cheap distance: the coarse grid only needs it near the track.
            // Sunk a little below the track so the coarse grid never pokes through the dirt.
            let d = track.dist(p);
            h[j * w + i] = track.height_at(p, d) - if d < track.half_w + 14.0 { 0.6 } else { 0.04 };
            if !map.arena && d < track.half_w + 14.0 {
                h[j * w + i] = h[j * w + i].min(track.grass_cap(p) - 0.6);
            }
        }
    }
    let hgt = |i: usize, j: usize| h[j.min(N) * w + i.min(N)];
    let mut pos = Vec::with_capacity(w * w);
    let mut nor = Vec::with_capacity(w * w);
    let mut uv = Vec::with_capacity(w * w);
    let mut col = Vec::with_capacity(w * w);
    for j in 0..w {
        for i in 0..w {
            let x = -SIZE * 0.5 + i as f32 * step;
            let z = -SIZE * 0.5 + j as f32 * step;
            let y = hgt(i, j);
            pos.push([x, y, z]);
            let dx = hgt(i + 1, j) - hgt(i.saturating_sub(1), j);
            let dz = hgt(i, j + 1) - hgt(i, j.saturating_sub(1));
            let n = Vec3::new(-dx, 2.0 * step, -dz).normalize();
            nor.push(n.to_array());
            uv.push([x / 12.0, z / 12.0]);
            // Colour: lush in the valleys, drier on crests, rock on steep slopes, snow up high.
            let lush = wfbm(x / 60.0, z / 60.0, 5, 3);
            let mut c = Vec3::new(0.9 + 0.2 * lush, 1.0 + 0.1 * lush, 0.85);
            let steep = (1.0 - n.y).clamp(0.0, 1.0);
            let rock = ((steep - 0.18) * 5.0).clamp(0.0, 1.0).max(((y - 60.0) / 40.0).clamp(0.0, 1.0));
            c = c.lerp(Vec3::new(1.15, 1.05, 1.05), rock);
            let snow = ((y - 170.0) / 30.0 + (n.y - 0.8) * 2.0).clamp(0.0, 1.0);
            c = c.lerp(Vec3::splat(2.4), snow);
            col.push([c.x, c.y, c.z, 1.0]);
        }
    }
    let mut idx = Vec::with_capacity(N * N * 6);
    for j in 0..N as u32 {
        for i in 0..N as u32 {
            let a = j * w as u32 + i;
            let b = a + 1;
            let c = a + w as u32;
            let d = c + 1;
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx));
    let _ = mesh.generate_tangents();
    let grass_tex = make_texture(images, 512, 11, |u, v| {
        let n = fbm(u, v, 11);
        let speck = if hash((u * 512.0) as i32, (v * 512.0) as i32, 5) > 0.92 { 0.14 } else { 0.0 };
        let k = 0.74 + 0.45 * n + speck;
        [k * 0.97, k, k * 0.9]
    });
    let grass_nrm = make_normal_map(images, 512, 0.4, |u, v| {
        fbm(u * 2.0 % 1.0, v * 2.0 % 1.0, 31) + 0.3 * vnoise(u, v, 64, 33) + 0.25 * vnoise(u, v, 170, 34)
    });
    let grass = mats.add(StandardMaterial {
            base_color: map.ground,
            base_color_texture: Some(grass_tex),
            normal_map_texture: Some(grass_nrm),
            perceptual_roughness: 0.92,
            reflectance: 0.3,
            ..default()
    });
    commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(grass.clone()), DespawnOnExit(GameState::Race)));
    if map.arena {
        return;
    }
    // Banks either side of the dirt and the shortcuts, at the height the horses really run on
    // (the coarse terrain above is sunk below it).
    let mut roads: Vec<Mesh> = Vec::new();
    for side in [-1.0f32, 1.0] {
        roads.push(bank_mesh(track, &track.pts, &track.tan, |i| track.hw[i], Some(&track.elev), side, true));
        for b in track.branches.iter().filter(|b| b.kind != Shortcut::SkyRoad) {
            roads.push(bank_mesh(track, &b.pts, &b.tan, |_| b.half_w - 0.3, None, side, false));
        }
    }
    for m in roads {
        commands.spawn((Mesh3d(meshes.add(m)), MeshMaterial3d(grass.clone()), bevy::light::NotShadowCaster, DespawnOnExit(GameState::Race)));
    }
}

/// A strip of grass from the edge of a road out to where the coarse terrain takes over.
/// `elev` = the road's own height at its edge (otherwise it follows the ground all the way).
fn bank_mesh(main: &Track, pts: &[Vec2], tan: &[Vec2], hw: impl Fn(usize) -> f32, elev: Option<&[f32]>, side: f32, closed: bool) -> Mesh {
    // (distance out from the edge, drop below the ground, shade)
    const RINGS: [(f32, f32, f32); 6] = [(0.0, 0.0, 0.72), (1.3, 0.0, 0.8), (2.2, 0.0, 1.0), (6.0, 0.0, 1.0), (10.0, 0.1, 1.0), (15.0, 1.3, 1.0)];
    let n = pts.len();
    let rows = if closed { n + 1 } else { n };
    let w = RINGS.len() as u32;
    let (mut pos, mut nor, mut uv, mut col) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for k in 0..rows {
        let i = k % n;
        let nn = normal(tan[i]);
        for (r, &(out, drop, shade)) in RINGS.iter().enumerate() {
            let q = pts[i] + nn * side * (hw(i) + out);
            let mut y = match elev {
                Some(e) if r == 0 => e[i] - 0.02,
                _ => ground(q) - drop,
            };
            // never over the main track's dirt, and rising gently away from its edge
            y = y.min(main.grass_cap(q));
            // the main road's bank ducks under any shortcut that crosses it
            if elev.is_some() && r > 0 {
                for b in main.branches.iter().filter(|b| b.kind != Shortcut::SkyRoad) {
                    let d = b.pts.iter().map(|p| p.distance_squared(q)).fold(f32::MAX, f32::min).sqrt();
                    y -= ((b.half_w + 2.5 - d) * 0.35).clamp(0.0, 1.0);
                }
            }
            pos.push([q.x, y, q.y]);
            let d = 2.0;
            let g = Vec3::new(ground(q - Vec2::X * d) - ground(q + Vec2::X * d), 2.0 * d, ground(q - Vec2::Y * d) - ground(q + Vec2::Y * d)).normalize();
            nor.push(g.to_array());
            uv.push([q.x / 12.0, q.y / 12.0]);
            let lush = wfbm(q.x / 60.0, q.y / 60.0, 5, 3);
            col.push([(0.9 + 0.2 * lush) * shade, (1.0 + 0.1 * lush) * shade, 0.85 * shade, 1.0]);
        }
    }
    let mut idx = Vec::new();
    for k in 0..rows as u32 - 1 {
        for r in 0..w - 1 {
            let (a, b, c, d) = (k * w + r, k * w + r + 1, (k + 1) * w + r, (k + 1) * w + r + 1);
            // same winding as the dirt ribbon (which runs from -normal to +normal)
            if side > 0.0 {
                idx.extend_from_slice(&[a, b, c, b, d, c]);
            } else {
                idx.extend_from_slice(&[b, a, d, a, c, d]);
            }
        }
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx));
    let _ = m.generate_tangents();
    m
}

/// Dense grass: tens of thousands of blades merged into a handful of chunk meshes along the track.
pub(crate) fn spawn_grass_fields(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, track: &Track, map: &MapDef) {
    let mut rng = rand::thread_rng();
    let hw = track.half_w;
    let chunks = 24;
    let base = map.ground.to_linear();
    let mat = mats.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.75,
        reflectance: 0.25,
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    for c in 0..chunks {
        let s0 = track.len * c as f32 / chunks as f32;
        let s1 = track.len * (c + 1) as f32 / chunks as f32;
        let mut pos: Vec<[f32; 3]> = vec![];
        let mut nor: Vec<[f32; 3]> = vec![];
        let mut col: Vec<[f32; 4]> = vec![];
        // uv.x = wind sway weight (0 at the root, 1 at the tip), uv.y = per-blade phase
        let mut uvs: Vec<[f32; 2]> = vec![];
        let blades = 3200;
        for _ in 0..blades {
            let s = rng.gen_range(s0..s1);
            let (p, t) = track.point_at(s);
            let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
            // denser right at the rail, thinning out into the field
            let lat = track.hw_s(s) + 1.05 + rng.gen::<f32>().powf(2.2) * 38.0;
            let q = p + normal(t) * lat * side + Vec2::new(rng.gen_range(-1.0..1.0), rng.gen_range(-1.0..1.0));
            if track.dist(q) < hw + 1.0 {
                continue;
            }
            let y = track.height_at(q, lat) - 0.02;
            let clump = wfbm(q.x / 7.0, q.y / 7.0, 17, 2);
            let tall = 0.45 + 0.9 * clump + rng.gen_range(0.0..0.35);
            for _ in 0..3 {
                let a: f32 = rng.gen_range(0.0..std::f32::consts::TAU);
                let (sa, ca) = a.sin_cos();
                let o = Vec2::new(rng.gen_range(-0.35..0.35), rng.gen_range(-0.35..0.35));
                let b = Vec3::new(q.x + o.x, y, q.y + o.y);
                let wdt = rng.gen_range(0.05..0.09);
                let side_v = Vec3::new(ca, 0.0, sa) * wdt;
                let lean = Vec3::new(rng.gen_range(-0.35..0.35), 0.0, rng.gen_range(-0.35..0.35));
                let tip = b + Vec3::Y * tall * rng.gen_range(0.7..1.15) + lean * tall;
                let n = Vec3::new(-sa * 0.3, 1.0, ca * 0.3).normalize().to_array();
                let dry = wfbm(q.x / 25.0, q.y / 25.0, 19, 2);
                let root = Vec3::new(base.red, base.green, base.blue) * 0.35;
                let top = Vec3::new(base.red * (1.1 + 0.5 * dry), base.green * (1.15 + 0.2 * dry), base.blue * 0.7);
                let ph: f32 = rng.gen();
                for (v, cc, w) in [(b - side_v, root, 0.0), (b + side_v, root, 0.0), (tip, top, tall.min(1.4) / 1.4)] {
                    pos.push(v.to_array());
                    nor.push(n);
                    col.push([cc.x, cc.y, cc.z, 1.0]);
                    uvs.push([w, ph]);
                }
            }
            // occasional wildflower
            if rng.gen::<f32>() < 0.05 {
                let fc = [[1.0, 0.92, 0.25], [1.0, 1.0, 1.0], [0.95, 0.4, 0.65], [0.6, 0.5, 1.0]][rng.gen_range(0..4)];
                let top = Vec3::new(q.x, y + tall * 0.9 + 0.1, q.y);
                for k in 0..3 {
                    let a = k as f32 * 2.1;
                    let d = Vec3::new(a.cos(), 0.0, a.sin()) * 0.16;
                    let ph: f32 = rng.gen();
                    for v in [top, top + d, top + Vec3::new(-d.z, 0.05, d.x)] {
                        uvs.push([0.8, ph]);
                        pos.push(v.to_array());
                        nor.push([0.0, 1.0, 0.0]);
                        col.push([fc[0] * 1.6, fc[1] * 1.6, fc[2] * 1.6, 1.0]);
                    }
                }
            }
        }
        let n = pos.len() as u32;
        let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_indices(Indices::U32((0..n).collect()));
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(mat.clone()),
            crate::gfx::WindGrass,
            bevy::light::NotShadowCaster,
            DespawnOnExit(GameState::Race),
        ));
    }
}

/// Tangent-space normal map from a (tileable) height function.
fn make_normal_map(images: &mut Assets<Image>, size: u32, strength: f32, f: impl Fn(f32, f32) -> f32) -> Handle<Image> {
    let s = size as usize;
    let mut hm = vec![0.0f32; s * s];
    for y in 0..s {
        for x in 0..s {
            hm[y * s + x] = f(x as f32 / s as f32, y as f32 / s as f32);
        }
    }
    let at = |x: i32, y: i32| hm[(y.rem_euclid(s as i32) as usize) * s + x.rem_euclid(s as i32) as usize];
    let mut data = Vec::with_capacity(s * s * 4);
    for y in 0..s as i32 {
        for x in 0..s as i32 {
            let dx = (at(x + 1, y) - at(x - 1, y)) * strength * s as f32 / 64.0;
            let dy = (at(x, y + 1) - at(x, y - 1)) * strength * s as f32 / 64.0;
            let n = Vec3::new(-dx, -dy, 1.0).normalize();
            data.extend_from_slice(&[((n.x * 0.5 + 0.5) * 255.0) as u8, ((n.y * 0.5 + 0.5) * 255.0) as u8, ((n.z * 0.5 + 0.5) * 255.0) as u8, 255]);
        }
    }
    tiling(images, size, data, TextureFormat::Rgba8Unorm)
}
/// The deathmatch field: a flat disc of dirt.
fn arena_disc() -> Mesh {
    let (rings, segs) = (12usize, 96usize);
    let mut pos: Vec<[f32; 3]> = vec![];
    let mut uv: Vec<[f32; 2]> = vec![];
    let mut idx: Vec<u32> = vec![];
    for r in 0..=rings {
        for s in 0..=segs {
            let a = s as f32 / segs as f32 * std::f32::consts::TAU;
            let d = (ARENA_R + 3.0) * r as f32 / rings as f32;
            pos.push([a.cos() * d, 0.0, a.sin() * d]);
            uv.push([a.cos() * d / 26.0, a.sin() * d / 8.0]);
        }
    }
    let w = segs as u32 + 1;
    for r in 0..rings as u32 {
        for s in 0..segs as u32 {
            let a = r * w + s;
            idx.extend([a, a + 1, a + w, a + 1, a + w + 1, a + w]);
        }
    }
    let nor = vec![[0.0f32, 1.0, 0.0]; pos.len()];
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(bevy::mesh::Indices::U32(idx))
}

/// Rodeo fence around the deathmatch field.
fn arena_fence(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>) {
    let wood = flat(mats, Color::srgb(0.5, 0.33, 0.18));
    let red = flat(mats, Color::srgb(0.75, 0.15, 0.1));
    let n = 120;
    let r = ARENA_R + 1.0;
    let len = std::f32::consts::TAU * r / n as f32;
    let post = meshes.add(Cuboid::new(0.4, 3.2, 0.4));
    let rail = meshes.add(Cuboid::new(len + 0.1, 0.28, 0.14));
    for k in 0..n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        let p = Vec2::new(a.cos(), a.sin()) * r;
        let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2 - a);
        commands
            .spawn((Transform::from_translation(v3(p, 0.0)).with_rotation(turn), Visibility::default(), DespawnOnExit(GameState::Race)))
            .with_children(|c| {
                c.spawn((Mesh3d(post.clone()), MeshMaterial3d(wood.clone()), Transform::from_xyz(-len * 0.5, 1.5, 0.0)));
                for (y, m) in [(0.8f32, &wood), (1.7, &wood), (2.6, &red)] {
                    c.spawn((Mesh3d(rail.clone()), MeshMaterial3d(m.clone()), Transform::from_xyz(0.0, y, 0.0)));
                }
            });
    }
}
