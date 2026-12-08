//! Sense of speed: near-camera wind lines, a speed vignette, the sonic-boom vapour ring and flash at
//! ~150 mph, slipstream wind, speed-scaled motion blur, a rushing wind loop and trackside flags for parallax.

use std::f32::consts::TAU;
use std::sync::Arc;

use bevy::audio::{PlaybackMode, Volume};
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
use bevy::ui::{BackgroundGradient, ColorStop, Gradient, RadialGradient, RadialGradientShape, UiPosition};
use rand::Rng;

use crate::audio::{Sfx, SfxQueue};
use crate::model::ModelAssets;
use crate::race::{CamShake, Horse, RaceSet, PACE};
use crate::track::{gv3, normal, Track};
use crate::{GameState, MainCamera};

/// m/s for the sonic boom (about 160 mph on the speedo).
const BOOM_SPEED: f32 = 66.0;

pub struct SpeedFxPlugin;

impl Plugin for SpeedFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, init_speedfx)
            .add_systems(OnEnter(GameState::Race), spawn_race_fx)
            .add_systems(Update, (boom, kicks, wind_lines, overlays, wind_audio, flags).after(RaceSet::Visual).run_if(in_state(GameState::Race)))
            .add_systems(Update, blur_scale);
    }
}

#[derive(Resource)]
struct SpeedAssets {
    ring: Handle<Mesh>,
    wave: Handle<Mesh>,
    wave_mat: Handle<StandardMaterial>,
    ring_mat: Handle<StandardMaterial>,
    line: Handle<StandardMaterial>,
    line_blue: Handle<StandardMaterial>,
    flag_mats: Vec<Handle<StandardMaterial>>,
    pole: Handle<StandardMaterial>,
    wind: Handle<AudioSource>,
}

#[derive(Component)]
struct BoomRing {
    age: f32,
    /// How fast it travels, and how wide it gets.
    vel: Vec3,
    size: f32,
}

/// The hooves land: rings off the ground and out behind, and whatever was lying there.
#[allow(clippy::too_many_arguments)]
fn kicks(
    mut commands: Commands,
    sa: Res<SpeedAssets>,
    fx: Res<crate::race::FxAssets>,
    ma: Res<ModelAssets>,
    q: Query<(Entity, &crate::model::HorseAnim, &Transform, Option<&Horse>)>,
    mut shake: ResMut<CamShake>,
    mut was: Local<std::collections::HashMap<Entity, f32>>,
) {
    for (e, a, tr, h) in &q {
        let before = was.insert(e, a.kick).unwrap_or(0.0);
        if !(before > 0.78 && a.kick <= 0.78 && a.kick > 0.3) {
            continue;
        }
        let back = tr.rotation * Vec3::NEG_Z;
        let at = tr.translation + Vec3::Y * (a.air + 0.3) + back * (2.2 + a.long);
        let mut ring = |p: Vec3, up: Vec3, vel: Vec3, size: f32| {
            commands.spawn((
                Mesh3d(sa.wave.clone()),
                MeshMaterial3d(sa.wave_mat.clone()),
                Transform::from_translation(p).with_rotation(Quat::from_rotation_arc(Vec3::Y, up)).with_scale(Vec3::splat(0.5)),
                BoomRing { age: 0.0, vel, size },
                bevy::light::NotShadowCaster,
                DespawnOnExit(GameState::Race),
            ));
        };
        ring(at, Vec3::Y, Vec3::ZERO, 7.0);
        let hooves = at + Vec3::Y * 2.6;
        ring(hooves, back, back * 22.0, 4.5);
        ring(hooves, back, back * 12.0, 3.0);
        crate::race::debris_burst(&mut commands, &fx, &ma, at, 14, 9.0);
        if let Some(h) = h {
            if h.is_player {
                shake.add(h.slot, 0.6);
            }
        }
    }
    was.retain(|e, _| q.contains(*e));
}

#[derive(Component)]
struct WindLine {
    life: f32,
    max: f32,
    len: f32,
}

#[derive(Component)]
struct Vignette;

#[derive(Component)]
struct Flash;

#[derive(Component)]
struct WindLoop;

#[derive(Component)]
struct Flag {
    phase: f32,
}

#[derive(Default)]
struct BoomState {
    armed: bool,
    flash: f32,
}

fn init_speedfx(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut audio: ResMut<Assets<AudioSource>>) {
    let unlit = |c: Color| StandardMaterial { base_color: c, unlit: true, alpha_mode: AlphaMode::Blend, ..default() };
    let flag_cols = [[0.9, 0.1, 0.1], [1.0, 0.85, 0.1], [0.1, 0.35, 0.9], [1.0, 1.0, 1.0], [0.1, 0.65, 0.25], [1.0, 0.45, 0.05]];
    commands.insert_resource(SpeedAssets {
        ring: meshes.add(Torus::new(0.82, 1.0)),
        wave: meshes.add(Torus::new(0.84, 1.0)),
        wave_mat: mats.add(unlit(Color::LinearRgba(LinearRgba::new(3.2, 3.8, 5.0, 0.8)))),
        ring_mat: mats.add(StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 1.0, 0.55),
            emissive: LinearRgba::rgb(2.5, 2.7, 3.0),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        }),
        line: mats.add(unlit(Color::srgba(1.0, 1.0, 1.0, 0.42))),
        line_blue: mats.add(StandardMaterial { base_color: Color::srgba(0.6, 0.85, 1.0, 0.6), emissive: LinearRgba::rgb(0.6, 1.4, 3.0), unlit: true, alpha_mode: AlphaMode::Blend, ..default() }),
        flag_mats: flag_cols
            .iter()
            .map(|c| mats.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), perceptual_roughness: 0.8, cull_mode: None, double_sided: true, ..default() }))
            .collect(),
        pole: mats.add(StandardMaterial { base_color: Color::srgb(0.92, 0.92, 0.9), perceptual_roughness: 0.4, ..default() }),
        wind: audio.add(AudioSource { bytes: Arc::from(wind_wav().into_boxed_slice()) }),
    });
}

/// 3 s of seamless rushing wind: low-passed noise with slow gusting, crossfaded so it loops.
fn wind_wav() -> Vec<u8> {
    let sr = 22050u32;
    let n = (sr * 3) as usize;
    let mut rng = rand::thread_rng();
    let mut lp1 = 0.0f32;
    let mut lp2 = 0.0f32;
    let raw: Vec<f32> = (0..n + 4410)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let w: f32 = rng.gen_range(-1.0..1.0);
            lp1 += (w - lp1) * 0.08;
            lp2 += (lp1 - lp2) * 0.12;
            let gust = 0.65 + 0.25 * (t * 1.3).sin() + 0.1 * (t * 3.7).sin();
            (lp2 * 3.5 + (w - lp1) * 0.05) * gust
        })
        .collect();
    let fade = 4410;
    let s: Vec<f32> = (0..n)
        .map(|i| {
            if i < fade {
                let k = i as f32 / fade as f32;
                raw[i] * k + raw[n + i] * (1.0 - k)
            } else {
                raw[i]
            }
        })
        .collect();
    let mut out = Vec::with_capacity(44 + n * 2);
    let data_len = (n * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for v in s {
        out.extend_from_slice(&((v.clamp(-1.0, 1.0) * 30000.0) as i16).to_le_bytes());
    }
    out
}

fn spawn_race_fx(mut commands: Commands, sa: Res<SpeedAssets>) {
    let full = || Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    commands.spawn((full(), BackgroundGradient(vec![]), GlobalZIndex(-5), Vignette, DespawnOnExit(GameState::Race)));
    commands.spawn((full(), BackgroundColor(Color::NONE), GlobalZIndex(60), Flash, DespawnOnExit(GameState::Race)));
    commands.spawn((
        AudioPlayer(sa.wind.clone()),
        PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(0.0), ..default() },
        WindLoop,
        DespawnOnExit(GameState::Race),
    ));
}

fn player(horses: &Query<&Horse>) -> Option<Horse2> {
    horses.iter().find(|h| h.is_player).map(|h| Horse2 {
        pos: h.pos,
        heading: h.heading,
        // (effects go by how fast it felt before the speeds came down)
        speed: h.speed * (1.35 / PACE),
        boosting: h.pad_t > 0.0 || h.gold_t > 0.0 || h.flying() || h.spur_t > 0.0 || h.lep_t > 0.0 || h.drunk_t > 0.0 || h.fart_t > 0.0 || h.nitrous_on,
        drafting: h.draft_t > 0.15,
        drunk: h.drunk_t,
        down: h.fall_t > 0.0,
        slot: h.slot,
    })
}

struct Horse2 {
    pos: Vec2,
    heading: f32,
    speed: f32,
    boosting: bool,
    drafting: bool,
    drunk: f32,
    down: bool,
    slot: u8,
}

#[allow(clippy::too_many_arguments)]
fn boom(
    mut commands: Commands,
    time: Res<Time>,
    sa: Res<SpeedAssets>,
    horses: Query<&Horse>,
    mut sfx: ResMut<SfxQueue>,
    mut shake: ResMut<CamShake>,
    mut rings: Query<(Entity, &mut BoomRing, &mut Transform)>,
    mut flash: Query<&mut BackgroundColor, With<Flash>>,
    mut st: Local<BoomState>,
) {
    let dt = time.delta_secs().min(0.05);
    if let Some(p) = player(&horses) {
        if p.speed < BOOM_SPEED - 10.0 {
            st.armed = true;
        }
        if st.armed && p.speed > BOOM_SPEED && !p.down {
            st.armed = false;
            st.flash = 0.55;
            let f = Vec3::new(p.heading.sin(), 0.0, p.heading.cos());
            commands.spawn((
                Mesh3d(sa.ring.clone()),
                MeshMaterial3d(sa.ring_mat.clone()),
                Transform::from_translation(gv3(p.pos, 1.6) + f * 2.0).with_rotation(Quat::from_rotation_arc(Vec3::Y, f)).with_scale(Vec3::splat(1.5)),
                BoomRing { age: 0.0, vel: Vec3::ZERO, size: 14.0 },
                bevy::light::NotShadowCaster,
                DespawnOnExit(GameState::Race),
            ));
            sfx.1.push((Sfx::Boom, p.pos));
            shake.add(p.slot, 1.1);
        }
    }
    for (e, mut r, mut tr) in &mut rings {
        r.age += dt;
        if r.age > 0.7 {
            commands.entity(e).despawn();
            continue;
        }
        let k = r.age / 0.7;
        tr.translation += r.vel * dt * (1.0 - k);
        let s = 0.1 * r.size + r.size * k.powf(0.6);
        tr.scale = Vec3::new(s, 1.0 + 1.2 * k * (1.0 - k) * 4.0, s);
    }
    st.flash = (st.flash - dt * 1.6).max(0.0);
    for mut bg in &mut flash {
        bg.0 = Color::srgba(1.0, 1.0, 1.0, st.flash * st.flash);
    }
}

/// Wind lines whipping past right next to the camera (the world stands still, you fly through it).
#[allow(clippy::too_many_arguments)]
fn wind_lines(
    mut commands: Commands,
    time: Res<Time>,
    sa: Res<SpeedAssets>,
    ma: Res<ModelAssets>,
    horses: Query<&Horse>,
    cam: Query<&GlobalTransform, With<MainCamera>>,
    mut lines: Query<(Entity, &mut WindLine, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    let mut rng = rand::thread_rng();
    if let (Some(p), Ok(c)) = (player(&horses), cam.single()) {
        let k = ((p.speed - 24.0) / (62.0 - 24.0)).clamp(0.0, 1.4);
        let rate = k * 70.0 + if p.boosting { 40.0 } else { 0.0 } + if p.drafting { 60.0 } else { 0.0 };
        let n = (rate * dt) as usize + (rng.gen::<f32>() < (rate * dt).fract()) as usize;
        let cf = c.forward().as_vec3();
        let cu = c.up().as_vec3();
        let cr = c.right().as_vec3();
        let travel = Vec3::new(p.heading.sin(), 0.0, p.heading.cos());
        for _ in 0..n {
            let ang = rng.gen_range(0.0..TAU);
            // a ring around the view axis: never in the middle of the screen
            let rad = rng.gen_range(2.2..6.5);
            let pos = c.translation() + cf * rng.gen_range(4.0..22.0) + (cr * ang.cos() + cu * ang.sin() * 0.7) * rad;
            let len = 1.2 + p.speed * 0.05;
            let blue = p.drafting && rng.gen_bool(0.6);
            commands.spawn((
                Mesh3d(ma.cube.clone()),
                MeshMaterial3d(if blue { sa.line_blue.clone() } else { sa.line.clone() }),
                Transform::from_translation(pos).looking_to(travel, Vec3::Y).with_scale(Vec3::new(0.025, 0.025, len)),
                WindLine { life: 0.22, max: 0.22, len },
                bevy::light::NotShadowCaster,
                DespawnOnExit(GameState::Race),
            ));
        }
    }
    for (e, mut l, mut tr) in &mut lines {
        l.life -= dt;
        if l.life <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        let k = l.life / l.max;
        tr.scale = Vec3::new(0.025 * k.max(0.3), 0.025 * k.max(0.3), l.len * (0.4 + 0.6 * k));
    }
}

/// Edge vignette: tightens with speed, burns orange on boosts, cool blue while drafting, amber when drunk.
fn overlays(time: Res<Time>, horses: Query<&Horse>, mut vig: Query<&mut BackgroundGradient, With<Vignette>>, mut cur: Local<(f32, Vec3)>) {
    let dt = time.delta_secs().min(0.05);
    let Some(p) = player(&horses) else { return };
    let k = ((p.speed - 28.0) / 40.0).clamp(0.0, 1.0);
    let (a, col) = if p.drunk > 0.0 {
        (0.4, Vec3::new(0.85, 0.55, 0.15))
    } else if p.boosting {
        (0.06 + 0.1 * k, Vec3::new(1.0, 0.45, 0.08))
    } else if p.drafting {
        (0.12, Vec3::new(0.3, 0.6, 1.0))
    } else {
        (0.3 * k, Vec3::new(0.02, 0.03, 0.06))
    };
    let r = 1.0 - (-6.0 * dt).exp();
    cur.0 += (a - cur.0) * r;
    cur.1 = cur.1.lerp(col, r);
    let wob = if p.drunk > 0.0 { 6.0 * (time.elapsed_secs() * 2.0).sin() } else { 0.0 };
    let inner = 70.0 - 16.0 * cur.0 + wob;
    for mut g in &mut vig {
        g.0 = vec![Gradient::Radial(RadialGradient::new(
            UiPosition::CENTER,
            RadialGradientShape::FarthestCorner,
            vec![ColorStop::new(Color::srgba(cur.1.x, cur.1.y, cur.1.z, 0.0), Val::Percent(inner)), ColorStop::new(Color::srgba(cur.1.x, cur.1.y, cur.1.z, cur.0), Val::Percent(100.0))],
        ))];
    }
}

fn wind_audio(horses: Query<&Horse>, gv: Res<GlobalVolume>, mut sinks: Query<&mut AudioSink, With<WindLoop>>) {
    let Some(p) = player(&horses) else { return };
    let k = (p.speed.max(0.0) / (70.0 * PACE)).clamp(0.0, 1.4);
    let master = gv.volume.to_linear();
    for mut s in &mut sinks {
        s.set_volume(Volume::Linear(master * (0.05 + 0.75 * k * k)));
        s.set_speed(0.7 + 0.6 * k);
    }
}

/// Motion blur opens up a little as you go faster. Kept light: wind lines + the FOV kick sell speed,
/// heavy blur just smears the track and your own horse.
fn blur_scale(state: Res<State<GameState>>, horses: Query<&Horse>, mut cam: Query<&mut MotionBlur, With<MainCamera>>) {
    let k = if *state.get() == GameState::Race { player(&horses).map(|p| ((p.speed - 26.0) / 40.0).clamp(0.0, 1.0)).unwrap_or(0.0) } else { 0.0 };
    for mut mb in &mut cam {
        mb.shutter_angle = 0.2 + 0.25 * k;
    }
}

/// Pennant flags on tall poles just outside both rails (fixed spacing = speed you can read), fluttering.
fn flags(
    mut commands: Commands,
    time: Res<Time>,
    track: Option<Res<Track>>,
    sa: Res<SpeedAssets>,
    ma: Res<ModelAssets>,
    mut built: Local<Option<f32>>,
    existing: Query<Entity, With<Flag>>,
    mut q: Query<(&Flag, &mut Transform)>,
) {
    let Some(track) = track else { return };
    let t = time.elapsed_secs();
    for (f, mut tr) in &mut q {
        tr.rotation = Quat::from_rotation_y(0.35 * (t * 7.0 + f.phase).sin());
    }
    let stamp = track.len + track.half_w;
    if *built == Some(stamp) && !existing.is_empty() {
        return;
    }
    *built = Some(stamp);
    let spacing = 26.0;
    let n = (track.len / spacing) as usize;
    for i in 0..n {
        let s = i as f32 * spacing;
        let (p, tan) = track.point_at(s);
        let nn = normal(tan);
        for side in [-1.0f32, 1.0] {
            // just off the dirt edge (which varies in width): they double as edge markers now there's no fence
            let at = p + nn * side * (track.hw_s(s) + 1.6);
            let base = gv3(at, 0.0);
            let m = &sa.flag_mats[(i + if side > 0.0 { 3 } else { 0 }) % sa.flag_mats.len()];
            commands
                .spawn((Transform::from_translation(base), Visibility::default(), DespawnOnExit(GameState::Race)))
                .with_children(|c| {
                    c.spawn((Mesh3d(ma.cyl.clone()), MeshMaterial3d(sa.pole.clone()), Transform::from_xyz(0.0, 2.2, 0.0).with_scale(Vec3::new(0.08, 4.4, 0.08))));
                    c.spawn((Transform::from_xyz(0.0, 4.0, 0.0), Visibility::default(), Flag { phase: i as f32 * 0.7 + side }))
                        .with_children(|f| {
                            // pennant: a thin wedge trailing back from the pole
                            f.spawn((Mesh3d(ma.cone.clone()), MeshMaterial3d(m.clone()), Transform::from_xyz(0.0, 0.0, -0.75).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)).with_scale(Vec3::new(0.55, 1.5, 0.04))));
                        });
                });
        }
    }
}
