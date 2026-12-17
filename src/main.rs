//! HORSE â€” a silly roguelike kart racer, but with horses (and a large rider).

mod audio;
mod catchphrase;
mod costume;
mod crackers;
mod data;
mod bigfoot;
mod carry;
mod foley;
mod gags;
mod gfx;
mod hair;
mod hud;
mod icons;
mod items;
mod loom;
mod pad;
mod props;
mod rail;
mod menus;
mod model;
mod net;
mod race;
mod real;
mod smooth;
mod speedfx;
#[cfg(feature = "steam")]
mod steam;
mod track;
mod watch;

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::pbr::{ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel};
use bevy::post_process::bloom::Bloom;
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
use bevy::window::{MonitorSelection, WindowMode, WindowResolution};

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GameState {
    #[default]
    BreedSelect,
    /// Rider customisation.
    Rider,
    Lobby,
    Race,
    Results,
    /// The fork in the road: pick (or vote on) the next race.
    Route,
    Shop,
}

#[derive(Component)]
pub struct MainCamera;

/// Direction toward the sun (shared by the light, sky dome and fog glow).
pub const SUN_DIR: Vec3 = Vec3::new(0.72, 0.42, 0.55);

/// Atmospheric haze: far hills fade blue, mountains stay visible on the horizon.
pub fn haze() -> FogFalloff {
    FogFalloff::from_visibility_colors(1600.0, Color::srgb(0.35, 0.36, 0.42), Color::srgb(0.75, 0.8, 0.9))
}

/// Debug/test mode (env HORSE_AUTOPLAY=1): AI drives the player and menus advance themselves.
#[derive(Resource)]
pub struct AutoPlay(pub bool);

/// Gradient sky dome that follows the camera. Its material tint is set per map.
#[derive(Component)]
pub struct SkyDome;

#[derive(Resource)]
pub struct SkyMat(pub Handle<StandardMaterial>);

impl FromWorld for SkyMat {
    fn from_world(world: &mut World) -> Self {
        SkyMat(world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.78, 0.98),
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            ..default()
        }))
    }
}

fn main() {
    // HORSE_TRACKCHECK: generate every track, print overlap / climb stats, and quit.
    if std::env::var("HORSE_TRACKCHECK").is_ok() {
        for i in 0..6 {
            let t = track::Track::generate(&data::map_for(i));
            // (HORSE_TRACKCHECK=<folder>: the layouts, to draw)
            let dir = std::env::var("HORSE_TRACKCHECK").unwrap_or_default();
            if dir.len() > 2 {
                let rows = (0..t.n()).map(|k| format!("{},{},{},{}", t.pts[k].x, t.pts[k].y, t.hw[k], t.cum[k])).collect::<Vec<_>>().join("\n");
                let more = t.branches.iter().map(|b| b.pts.iter().map(|p| format!("B,{},{},{}", p.x, p.y, b.half_w)).collect::<Vec<_>>().join("\n")).collect::<Vec<_>>().join("\n");
                let c = t.crossings.iter().map(|c| format!("C,{},{},8", c.pos.x, c.pos.y)).collect::<Vec<_>>().join("\n");
                let u = t.tunnel.iter().flat_map(|&(a, b)| { let t = &t; (0..20).map(move |k| t.point_at(a + (b - a) * k as f32 / 20.0).0) }).map(|p| format!("T,{},{},7", p.x, p.y)).collect::<Vec<_>>().join("\n");
                let r = t.rocks.iter().map(|r| format!("R,{},{},{}", r.pos.x, r.pos.y, r.r)).collect::<Vec<_>>().join("\n");
                let _ = std::fs::write(format!("{dir}/{i}.csv"), [rows, more, c, u, r].join("\n"));
            }
            println!("[horse]   branches: {}", t.branches.len());
        }
        return;
    }
    let testing = std::env::var("HORSE_AUTOPLAY").is_ok();
    let test_window = testing || std::env::var("HORSE_SHOTS").is_ok();
    // Steam first: the overlay has to hook in before the renderer creates its device.
    #[cfg(feature = "steam")]
    let steam = steam::init();
    let mut app = App::new();
    #[cfg(feature = "steam")]
    if let Some(s) = steam {
        app.insert_resource(s).add_plugins(net::SteamNetPlugin);
    }
    if test_window {
        // hidden and unfocused: keep running at full speed anyway
        // (balance runs, which take no screenshots, are capped at 50 fps to stay out of the way)
        let mode = if std::env::var("HORSE_SHOTS").is_ok() { bevy::winit::UpdateMode::Continuous } else { bevy::winit::UpdateMode::reactive_low_power(std::time::Duration::from_millis(20)) };
        app.insert_resource(bevy::winit::WinitSettings { focused_mode: mode, unfocused_mode: mode });
    }
    if testing {
        app.add_plugins((
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
            bevy::diagnostic::LogDiagnosticsPlugin { wait_duration: std::time::Duration::from_secs(10), ..default() },
        ));
    }
    let plugins = DefaultPlugins.build();
    // (a controller belongs to whoever is playing, not to a hidden test run)
    let plugins = if test_window { plugins.disable::<bevy::gilrs::GilrsPlugin>() } else { plugins };
    app
        .add_plugins(plugins.set(AssetPlugin { file_path: asset_dir(), ..default() }).set(WindowPlugin {
            primary_window: Some(Window {
                title: if test_window { "HORSE (automated test)".into() } else { "HORSE".into() },
                resolution: if testing && std::env::var("HORSE_SHOTS").is_err() { WindowResolution::new(480, 270) } else { WindowResolution::new(1600, 900) },
                // automated runs have no window on screen (HORSE_SHOW=1 to watch one)
                focused: !test_window,
                visible: !test_window || std::env::var("HORSE_SHOW").is_ok(),
                skip_taskbar: test_window,
                // Native-res borderless fullscreen by default (F11 toggles); windowed for autoplay tests.
                mode: if test_window { WindowMode::Windowed } else { WindowMode::BorderlessFullscreen(MonitorSelection::Current) },
                ..default()
            }),
            ..default()
        }))
        .add_plugins(gfx::GfxPlugin)
        .insert_resource(DirectionalLightShadowMap { size: 4096 })
        .insert_resource(ClearColor(Color::srgb(0.55, 0.78, 0.98)))
        .insert_resource(GlobalAmbientLight { color: Color::srgb(0.8, 0.88, 1.0), brightness: 400.0, ..default() })
        .init_state::<GameState>()
        .init_resource::<data::Run>()
        .insert_resource(AutoPlay(std::env::var("HORSE_AUTOPLAY").is_ok()))
        .init_resource::<model::ModelAssets>()
        .init_resource::<SkyMat>()
        .add_systems(Startup, (setup_global, time_scale))
        .add_plugins((menus::MenusPlugin, race::RacePlugin, hud::HudPlugin, audio::AudioFxPlugin, net::NetPlugin, real::RealModelsPlugin, items::ItemsPlugin, speedfx::SpeedFxPlugin, pad::PadPlugin, props::PropsPlugin, foley::FoleyPlugin, bigfoot::BigfootPlugin, carry::CarryPlugin, icons::IconPlugin))
        .add_plugins((hair::HairPlugin, gags::GagsPlugin, crackers::CrackersPlugin, loom::LoomPlugin, rail::RailPlugin, watch::WatchPlugin))
        .init_resource::<catchphrase::Catchphrase>()
        .init_resource::<catchphrase::PhraseBank>()
        .add_systems(Update, (model::animate_parts, debug_shots, toggle_fullscreen, follow_sky, catchphrase::poll_catchphrase, catchphrase::sync_phrase_bank))
        .run();
}

/// Models live in ./assets next to the exe when shipped; during development, in the crate folder.
fn asset_dir() -> String {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("assets"))) {
        if dir.join("models").exists() {
            return dir.to_string_lossy().into_owned();
        }
    }
    concat!(env!("CARGO_MANIFEST_DIR"), "/assets").to_string()
}

fn setup_global(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, sky_mat: Res<SkyMat>) {
    commands.spawn((
        Camera3d::default(),
        bevy::camera::Hdr,
        Tonemapping::TonyMcMapface,
        Bloom { intensity: 0.12, ..Bloom::NATURAL },
        // TAA instead of MSAA so SSAO (contact shadows under hooves, in grass) and motion blur can run.
        Msaa::Off,
        TemporalAntiAliasing::default(),
        ScreenSpaceAmbientOcclusion { quality_level: ScreenSpaceAmbientOcclusionQualityLevel::High, ..default() },
        MotionBlur { shutter_angle: 0.38, samples: 3, ..default() },
        // Soft shadow edges, resolved by TAA.
        bevy::light::ShadowFilteringMethod::Temporal,
        bevy::render::view::ColorGrading {
            global: bevy::render::view::ColorGradingGlobal { post_saturation: 1.12, exposure: 0.1, ..default() },
            shadows: bevy::render::view::ColorGradingSection { contrast: 1.06, ..default() },
            highlights: bevy::render::view::ColorGradingSection { contrast: 1.04, ..default() },
            ..default()
        },
        Projection::Perspective(PerspectiveProjection { fov: 70f32.to_radians(), far: 2000.0, ..default() }),
        Transform::from_xyz(0.0, 3.0, 10.0).looking_at(Vec3::new(0.0, 1.5, 0.0), Vec3::Y),
        DistanceFog {
            color: Color::srgb(0.62, 0.76, 0.92),
            // warm glow when looking toward the sun
            directional_light_color: Color::srgba(1.0, 0.85, 0.6, 0.55),
            directional_light_exponent: 24.0,
            falloff: haze(),
        },
        MainCamera,
    ));
    commands.spawn((
        // Low, warm late-afternoon sun: long shadows, golden rim light.
        DirectionalLight { illuminance: 11000.0, color: Color::srgb(1.0, 0.94, 0.84), shadow_maps_enabled: true, ..default() },
        Transform::from_translation(SUN_DIR * 100.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder { num_cascades: 4, first_cascade_far_bound: 18.0, maximum_distance: 320.0, ..default() }.build(),
    ));
    // Cool sky fill from the opposite side, no shadows: keeps dark coats (Clydesdale) and the shaded
    // side of everything readable instead of going near-black.
    commands.spawn((
        DirectionalLight { illuminance: 2200.0, color: Color::srgb(0.7, 0.8, 1.0), shadow_maps_enabled: false, ..default() },
        Transform::from_translation(Vec3::new(-SUN_DIR.x, 0.6, -SUN_DIR.z) * 100.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Sky dome: vertex colours go from bright at the horizon to deeper at the zenith.
    let mut sky = Sphere::new(1.0).mesh().uv(128, 64);
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) = sky.attribute(Mesh::ATTRIBUTE_POSITION) {
        let cols: Vec<[f32; 4]> = pos
            .iter()
            .map(|p| {
                // Horizon haze -> deep zenith blue, plus a warm halo and a bright disc around the sun.
                let d = Vec3::from_array(*p).normalize();
                let k = d.y.max(0.0).powf(0.5);
                let zen = Vec3::new(0.55, 0.75, 1.05);
                let hor = Vec3::new(1.25, 1.22, 1.18);
                let mut c = hor.lerp(zen, k);
                let sd = d.dot(SUN_DIR).max(0.0);
                c += Vec3::new(0.9, 0.6, 0.3) * sd.powf(8.0) * 0.6 + Vec3::new(1.0, 0.9, 0.7) * sd.powf(64.0) * 1.5 + Vec3::splat(sd.powf(900.0) * 30.0);
                if d.y < 0.0 {
                    c = hor * 0.9;
                }
                [c.x, c.y, c.z, 1.0]
            })
            .collect();
        sky.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
    }
    commands.spawn((
        Mesh3d(meshes.add(sky)),
        MeshMaterial3d(sky_mat.0.clone()),
        Transform::from_scale(Vec3::splat(1500.0)),
        SkyDome,
        bevy::light::NotShadowCaster,
    ));
}

/// Debug: HORSE_TIMESCALE=<x> runs the game clock x times faster (critic / balance runs).
fn time_scale(mut t: ResMut<Time<Virtual>>) {
    if let Some(x) = std::env::var("HORSE_TIMESCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
        t.set_relative_speed(x);
        t.set_max_delta(std::time::Duration::from_millis(400));
    }
}

fn follow_sky(cam: Query<&Transform, (With<MainCamera>, Without<SkyDome>)>, mut sky: Query<&mut Transform, With<SkyDome>>) {
    let Ok(c) = cam.single() else { return };
    for mut s in &mut sky {
        s.translation = c.translation;
    }
}

fn toggle_fullscreen(keys: Res<ButtonInput<KeyCode>>, mut windows: Query<&mut Window>) {
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    for mut w in &mut windows {
        w.mode = match w.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }
}

/// Debug: env HORSE_SHOTS=<folder> saves a screenshot every few seconds.
fn debug_shots(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<State<GameState>>,
    mut next_at: Local<f32>,
    mut n: Local<u32>,
    mut clock: ResMut<Time<Virtual>>,
) {
    let Ok(dir) = std::env::var("HORSE_SHOTS") else { return };
    let t = time.elapsed_secs();
    let env = |k: &str, d: f32| std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d);
    let every = env("HORSE_SHOT_EVERY", 3.0);
    if t < env("HORSE_SHOT_AFTER", 2.0) || t < *next_at {
        return;
    }
    if every < 1.0 {
        // close together, to study an animation: slow right down so saving them can keep up
        clock.set_relative_speed(0.2);
    }
    *next_at = t + every;
    *n += 1;
    let path = format!("{dir}/shot_{:03}_{:?}.png", *n, state.get());
    commands
        .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
        .observe(bevy::render::view::screenshot::save_to_disk(path));
}

