//! Hardware ray-traced lighting via Bevy Solari: ray-traced direct light + shadows and
//! multi-bounce global illumination, with the sky as the light source for rays that escape.
//!
//! - Solari is loaded whenever the GPU supports ray queries (RX 9070 XT does, on Vulkan/DX12), and RT
//!   starts ON on such GPUs. Unsupported GPUs fall back to the raster path automatically.
//! - The player turns it off with `F7` or the "RAY TRACING" button on the menu screens; the choice is
//!   saved to %APPDATA%/Horse/raytracing.txt.
//! - `HORSE_RT=1` / `HORSE_RT=off` force it on/off for this run (ignoring the saved choice).
//! - `HORSE_RT=0` skips Solari entirely: the original forward raster path.
//!
//! Solari can only trace `StandardMaterial` meshes with POSITION/NORMAL/UV_0/TANGENT and u32
//! indices, so every eligible mesh gets a trimmed "RT proxy" copy. The raster G-buffer still uses
//! the original mesh (vertex colours, wind shader...), so only bounce colour comes from the proxy.
//! Skinned horses, wind grass, the sky dome and transparent effects are not traced (they are still
//! lit by Solari when deferred, or by the raster path when forward).

use bevy::asset::{AssetPath, RenderAssetUsages};
use bevy::camera::CameraMainTextureUsages;
use bevy::core_pipeline::prepass::{DeferredPrepass, DepthPrepass, MotionVectorPrepass};
use bevy::light::GeneratedEnvironmentMapLight;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::{DefaultOpaqueRendererMethod, DistanceFog, FogFalloff, MaterialPipeline, MaterialPipelineKey};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use bevy::shader::ShaderRef;
use bevy::render::renderer::RenderDevice;
use bevy::render::RenderApp;
use bevy::solari::prelude::*;

use crate::{MainCamera, SkyDome, SkyMat};

pub struct RtPlugin;

/// Ray tracing state. `on` is what the player asked for; it only takes effect when `supported`.
#[derive(Resource, Debug)]
pub struct Rt {
    /// Solari plugins were added (HORSE_RT != 0).
    pub enabled: bool,
    /// The GPU exposes ray queries + binding arrays.
    pub supported: bool,
    pub on: bool,
}

impl Rt {
    pub fn active(&self) -> bool {
        self.enabled && self.supported && self.on
    }
}

impl Plugin for RtPlugin {
    fn build(&self, app: &mut App) {
        let env = std::env::var("HORSE_RT").unwrap_or_default();
        let enabled = env != "0";
        if enabled {
            app.add_plugins(SolariPlugins);
        }
        bevy::asset::embedded_asset!(app, "shaders/haze.wesl");
        let on = match env.as_str() {
            "1" | "on" => true,
            "off" => false,
            _ => saved_on().unwrap_or(true),
        };
        app.insert_resource(Rt { enabled, supported: false, on })
            .init_resource::<SkyCube>()
            .add_plugins(MaterialPlugin::<HazeMaterial>::default())
            .add_systems(Startup, (spawn_haze.after(crate::setup_global), spawn_rt_button))
            .add_systems(Update, (toggle_rt, apply_camera, update_sky_cube, make_proxies, sync_proxies).chain())
            .add_systems(Update, update_rt_button.after(toggle_rt))
            .add_systems(PostUpdate, sync_haze.before(bevy::transform::TransformSystems::Propagate));
    }

    fn finish(&self, app: &mut App) {
        let supported = app
            .get_sub_app(RenderApp)
            .and_then(|r| r.world().get_resource::<RenderDevice>())
            .is_some_and(|d| d.features().contains(SolariPlugins::required_wgpu_features()));
        let mut rt = app.world_mut().resource_mut::<Rt>();
        rt.supported = supported;
        let enabled = rt.enabled;
        if enabled && !supported {
            // Solari switched the whole app to deferred; go back to the original forward path.
            app.insert_resource(DefaultOpaqueRendererMethod::forward());
        }
        info!("[horse] ray tracing: solari={enabled} gpu_support={supported}");
    }
}

// ------------------------------------------------------------ player setting

fn settings_path() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into());
    base.join("Horse").join("raytracing.txt")
}

fn saved_on() -> Option<bool> {
    std::fs::read_to_string(settings_path()).ok().map(|s| s.trim() != "off")
}

fn save_on(on: bool) {
    let p = settings_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, if on { "on" } else { "off" });
}

#[derive(Component)]
struct RtButton;
#[derive(Component)]
struct RtLabel;

const RT_GOLD: Color = Color::srgb(1.0, 0.8, 0.22);

/// Small "RAY TRACING: ON (F7)" chip in the top-right corner of the menu screens.
#[allow(deprecated)]
fn spawn_rt_button(mut commands: Commands, server: Res<AssetServer>) {
    let font: Handle<Font> = server.load("fonts/BebasNeue-Regular.ttf");
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                right: Val::Px(14.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.03, 0.05, 0.62)),
            BorderColor::all(RT_GOLD.with_alpha(0.6)),
            Interaction::default(),
            bevy::ui::FocusPolicy::Block,
            GlobalZIndex(50),
            Visibility::Hidden,
            RtButton,
        ))
        .with_child((Text::new(""), TextFont { font: font.into(), font_size: FontSize::Px(22.0), ..default() }, TextColor(Color::WHITE), RtLabel));
}

#[allow(deprecated)]
fn update_rt_button(
    rt: Res<Rt>,
    state: Res<State<crate::GameState>>,
    mut btn: Query<(&mut Visibility, &Interaction, &mut BorderColor), With<RtButton>>,
    mut label: Query<(&mut Text, &mut TextColor), With<RtLabel>>,
) {
    let show = rt.enabled && rt.supported && *state.get() != crate::GameState::Race;
    for (mut vis, i, mut border) in &mut btn {
        let v = if show { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != v {
            *vis = v;
        }
        border.set_all(if *i == Interaction::None { RT_GOLD.with_alpha(0.6) } else { Color::WHITE });
    }
    for (mut t, mut c) in &mut label {
        let s = format!("RAY TRACING: {}  (F7)", if rt.on { "ON" } else { "OFF" });
        if t.0 != s {
            t.0 = s;
        }
        c.0 = if rt.on { RT_GOLD } else { Color::srgb(0.75, 0.75, 0.78) };
    }
}

#[allow(deprecated)]
fn toggle_rt(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut rt: ResMut<Rt>,
    mut flip_at: Local<f32>,
    clicks: Query<&Interaction, (Changed<Interaction>, With<RtButton>)>,
) {
    // Test aid: HORSE_RT_FLIP=1 flips RT every 3 s (about 2 s before each 3 s HORSE_SHOTS capture), so shots alternate RT / raster.
    let flip = std::env::var("HORSE_RT_FLIP").is_ok() && time.elapsed_secs() >= *flip_at;
    if flip {
        *flip_at = time.elapsed_secs() + 3.0;
    }
    let by_player = keys.just_pressed(KeyCode::F7) || clicks.iter().any(|i| *i == Interaction::Pressed);
    if by_player || flip {
        if rt.enabled && rt.supported {
            rt.on = !rt.on;
            if by_player {
                save_on(rt.on);
            }
            info!("[horse] ray tracing {}", if rt.on { "ON" } else { "OFF" });
        } else {
            info!("[horse] ray tracing unavailable (solari={}, gpu_support={})", rt.enabled, rt.supported);
        }
    }
}

/// Adds/removes `SolariLighting` and the sky light it needs on the main camera.
fn apply_camera(
    mut commands: Commands,
    rt: Res<Rt>,
    sky: Res<SkyCube>,
    cams: Query<(Entity, Has<SolariLighting>, Has<DeferredPrepass>), With<MainCamera>>,
) {
    let want = rt.active();
    for (e, has, deferred) in &cams {
        // With Solari loaded every StandardMaterial defaults to deferred, so the camera needs the
        // deferred G-buffer even while RT is toggled off (it then uses deferred raster lighting).
        if rt.enabled && rt.supported && !deferred {
            commands.entity(e).insert((DeferredPrepass, DepthPrepass, MotionVectorPrepass));
        }
        if want && !has {
            commands.entity(e).insert((
                // No DLSS ray reconstruction on AMD, so let ReSTIR reuse samples across pixels/frames.
                solari_settings(),
                CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
                GeneratedEnvironmentMapLight { environment_map: sky.image.clone(), intensity: SKY_INTENSITY, ..default() },
            ));
        } else if !want && has {
            commands.entity(e).remove::<(SolariLighting, GeneratedEnvironmentMapLight)>();
        }
    }
}

/// Solari settings. Overridable for tuning: HORSE_RT_DI=<primary>,<secondary>, HORSE_RT_BOUNCES, HORSE_RT_RESTIR=0/1.
fn solari_settings() -> SolariLighting {
    let env = |k: &str| std::env::var(k).ok();
    let mut s = SolariLighting { restir: true, primary_di_samples: 16, secondary_di_samples: 4, max_bounces: 2, ..default() };
    if let Some(v) = env("HORSE_RT_DI") {
        let mut it = v.split(',').filter_map(|x| x.trim().parse().ok());
        s.primary_di_samples = it.next().unwrap_or(s.primary_di_samples);
        s.secondary_di_samples = it.next().unwrap_or(s.secondary_di_samples);
    }
    if let Some(b) = env("HORSE_RT_BOUNCES").and_then(|v| v.parse().ok()) {
        s.max_bounces = b;
    }
    if let Some(r) = env("HORSE_RT_RESTIR") {
        s.restir = r != "0";
    }
    s
}

// ------------------------------------------------------------ sky light (what escaping rays see)

/// cd/m² for sky radiance 1.0 (matches the raster ambient level of ~400).
const SKY_INTENSITY: f32 = 650.0;
const CUBE: u32 = 32;

#[derive(Resource)]
struct SkyCube {
    image: Handle<Image>,
    tint: Vec3,
}

impl FromWorld for SkyCube {
    fn from_world(world: &mut World) -> Self {
        let tint = Vec3::new(0.3, 0.6, 0.95);
        let image = world.resource_mut::<Assets<Image>>().add(sky_cubemap(tint));
        SkyCube { image, tint }
    }
}

/// Rebuild the cubemap when the map changes the sky tint.
fn update_sky_cube(rt: Res<Rt>, mut cube: ResMut<SkyCube>, tint_src: Res<SkyMat>, mats: Res<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
    if !rt.active() {
        return;
    }
    let Some(m) = mats.get(&tint_src.0) else { return };
    let c = m.base_color.to_linear();
    let tint = Vec3::new(c.red, c.green, c.blue);
    if tint.distance_squared(cube.tint) < 1e-6 {
        return;
    }
    cube.tint = tint;
    if let Some(mut img) = images.get_mut(&cube.image) {
        *img = sky_cubemap(tint);
    }
}

/// Same atmosphere as `shaders/sky.wesl`, minus the sun disc (the directional light is the sun) and clouds.
fn sky_radiance(d: Vec3, tint: Vec3) -> Vec3 {
    let s = crate::SUN_DIR.normalize();
    let mu = d.dot(s);
    let zenith = tint * Vec3::new(0.62, 0.8, 1.15);
    let horizon = tint.lerp(Vec3::ONE, 0.6) * 1.25;
    if d.y < 0.0 {
        let ground = tint * Vec3::new(0.42, 0.33, 0.22) + Vec3::new(0.05, 0.04, 0.02);
        return (horizon * 0.85).lerp(ground, (-d.y / 0.25).clamp(0.0, 1.0));
    }
    let depth = 1.0 / (d.y + 0.045);
    let hz = (1.0 - (-depth * 0.09).exp()).clamp(0.0, 1.0);
    let mut col = zenith.lerp(horizon, hz);
    col *= 0.7 + 0.35 * 0.75 * (1.0 + mu * mu);
    let low_sun = (1.0 - s.y * 2.2).clamp(0.0, 1.0);
    col = col.lerp(col * Vec3::new(1.25, 0.95, 0.7), hz * low_sun * 0.6);
    let g = 0.8f32;
    let mie = (1.0 - g * g) / (4.0 * std::f32::consts::PI * (1.0 + g * g - 2.0 * g * mu).powf(1.5));
    col + Vec3::new(1.0, 0.86, 0.66) * mie.min(4.0) * (0.25 + 0.5 * hz)
}

fn sky_cubemap(tint: Vec3) -> Image {
    let n = CUBE as usize;
    let mut data = Vec::with_capacity(n * n * 6 * 8);
    for face in 0..6 {
        for y in 0..n {
            for x in 0..n {
                let u = 2.0 * (x as f32 + 0.5) / n as f32 - 1.0;
                let v = 2.0 * (y as f32 + 0.5) / n as f32 - 1.0;
                // wgpu cube face order: +X, -X, +Y, -Y, +Z, -Z
                let d = match face {
                    0 => Vec3::new(1.0, -v, -u),
                    1 => Vec3::new(-1.0, -v, u),
                    2 => Vec3::new(u, 1.0, v),
                    3 => Vec3::new(u, -1.0, -v),
                    4 => Vec3::new(u, -v, 1.0),
                    _ => Vec3::new(-u, -v, -1.0),
                }
                .normalize();
                let c = sky_radiance(d, tint);
                for ch in [c.x, c.y, c.z, 1.0] {
                    data.extend_from_slice(&f16_bits(ch).to_le_bytes());
                }
            }
        }
    }
    let mut img = Image::new(
        Extent3d { width: CUBE, height: CUBE, depth_or_array_layers: 6 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    img
}

/// f32 -> IEEE half (round toward zero; plenty for a sky gradient).
fn f16_bits(f: f32) -> u16 {
    let b = f.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let man = b & 0x7f_ffff;
    if exp <= 0 {
        sign
    } else if exp >= 31 {
        sign | 0x7bff
    } else {
        sign | ((exp as u16) << 10) | (man >> 13) as u16
    }
}

// ------------------------------------------------------------ distance haze (DistanceFog for the RT path)

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct HazeMaterial {
    #[uniform(0)]
    p: HazeParams,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
struct HazeParams {
    be: Vec4,
    bi: Vec4,
    color: Vec4,
    glow: Vec4,
    sun: Vec4,
    params: Vec4,
}

impl Material for HazeMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from("embedded://horse/shaders/haze.wesl"))
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // A small sphere around the camera that covers the whole screen and is never occluded.
        descriptor.primitive.cull_mode = None;
        if let Some(ds) = descriptor.depth_stencil.as_mut() {
            ds.depth_compare = Some(CompareFunction::Always);
            ds.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

#[derive(Component)]
struct Haze;

fn spawn_haze(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<HazeMaterial>>) {
    commands.spawn((
        Mesh3d(meshes.add(Sphere::new(1.0).mesh().ico(2).unwrap())),
        MeshMaterial3d(mats.add(HazeMaterial { p: HazeParams::default() })),
        Transform::default(),
        Visibility::Hidden,
        bevy::camera::visibility::NoFrustumCulling,
        bevy::light::NotShadowCaster,
        NoRt,
        Haze,
    ));
}

/// Mirror the camera's `DistanceFog` (it changes per map and in the menus) into the overlay.
#[allow(clippy::type_complexity)]
fn sync_haze(
    rt: Res<Rt>,
    cam: Query<(&Transform, &DistanceFog, Option<&bevy::camera::Exposure>), (With<MainCamera>, Without<Haze>)>,
    sun: Query<(&DirectionalLight, &GlobalTransform)>,
    mut haze: Query<(&mut Transform, &mut Visibility, &MeshMaterial3d<HazeMaterial>), With<Haze>>,
    mut mats: ResMut<Assets<HazeMaterial>>,
) {
    let Ok((mut tf, mut vis, mat)) = haze.single_mut() else { return };
    let on = rt.active();
    vis.set_if_neq(if on { Visibility::Visible } else { Visibility::Hidden });
    if !on {
        return;
    }
    let Ok((cam_tf, fog, exposure)) = cam.single() else { return };
    tf.translation = cam_tf.translation;
    tf.scale = Vec3::splat(0.5);

    let (mode, be, bi, start, end) = match fog.falloff {
        FogFalloff::Atmospheric { extinction, inscattering } => (1.0, extinction, inscattering, 0.0, 0.0),
        FogFalloff::Linear { start, end } => (2.0, Vec3::ZERO, Vec3::ZERO, start, end),
        FogFalloff::Exponential { density } | FogFalloff::ExponentialSquared { density } => (3.0, Vec3::splat(density), Vec3::splat(density), 0.0, 0.0),
    };
    let c = fog.color.to_linear();
    let g = fog.directional_light_color.to_linear();
    let exposure = exposure.copied().unwrap_or_default().exposure();
    let (sun_rgb, sun_dir) = sun
        .iter()
        .next()
        .map(|(l, t)| {
            let lc = l.color.to_linear();
            (Vec3::new(lc.red, lc.green, lc.blue) * l.illuminance * exposure, t.back().as_vec3())
        })
        .unwrap_or((Vec3::ZERO, Vec3::Y));
    let p = HazeParams {
        be: be.extend(0.0),
        bi: bi.extend(0.0),
        color: Vec4::new(c.red, c.green, c.blue, c.alpha),
        glow: (Vec3::new(g.red, g.green, g.blue) * g.alpha * sun_rgb).extend(0.0),
        sun: sun_dir.extend(fog.directional_light_exponent),
        params: Vec4::new(mode, start, end, 0.0),
    };
    if mats.get(&mat.0).is_some_and(|m| m.p != p) {
        if let Some(mut m) = mats.get_mut(&mat.0) {
            m.p = p;
        }
    }
}

// ------------------------------------------------------------ RT proxy meshes

/// The traceable copy of this entity's mesh (None = not traceable, don't retry).
#[derive(Component)]
pub struct RtProxy(Option<Handle<Mesh>>);

/// Opt-out marker for meshes that must never block rays.
#[derive(Component)]
pub struct NoRt;

#[allow(clippy::type_complexity)]
fn make_proxies(
    mut commands: Commands,
    rt: Res<Rt>,
    q: Query<
        (Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>),
        (Without<RtProxy>, Without<NoRt>, Without<SkinnedMesh>, Without<SkyDome>, Without<crate::gfx::WindGrass>),
    >,
    changed: Query<Entity, (Changed<Mesh3d>, With<RtProxy>)>,
    mats: Res<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cache: Local<HashMap<AssetId<Mesh>, Option<Handle<Mesh>>>>,
) {
    if !rt.active() {
        return;
    }
    for e in &changed {
        commands.entity(e).remove::<(RtProxy, RaytracingMesh3d)>();
    }
    for (e, mesh, mat) in &q {
        let Some(m) = mats.get(&mat.0) else { continue };
        // Glass/smoke/particles would cast solid shadows.
        if m.unlit || !matches!(m.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_)) {
            commands.entity(e).insert(RtProxy(None));
            continue;
        }
        let id = mesh.0.id();
        let proxy = match cache.get(&id) {
            Some(p) => p.clone(),
            None => {
                let Some(src) = meshes.get(id) else { continue }; // still loading
                let p = rt_mesh(src).map(|m| meshes.add(m));
                cache.insert(id, p.clone());
                p
            }
        };
        commands.entity(e).insert(RtProxy(proxy));
    }
}

/// Keep the TLAS in step with visibility (Solari ignores `Visibility`) and the RT toggle.
fn sync_proxies(
    mut commands: Commands,
    rt: Res<Rt>,
    q: Query<(Entity, &RtProxy, &InheritedVisibility, Has<RaytracingMesh3d>)>,
) {
    let on = rt.active();
    for (e, p, vis, has) in &q {
        let want = on && vis.get() && p.0.is_some();
        if want && !has {
            commands.entity(e).try_insert(RaytracingMesh3d(p.0.clone().unwrap()));
        } else if !want && has {
            commands.entity(e).try_remove::<RaytracingMesh3d>();
        }
    }
}

/// Trim a mesh down to what Solari can trace: POSITION, NORMAL, UV_0, TANGENT, u32 indices.
fn rt_mesh(src: &Mesh) -> Option<Mesh> {
    if src.primitive_topology() != PrimitiveTopology::TriangleList {
        return None;
    }
    let VertexAttributeValues::Float32x3(pos) = src.attribute(Mesh::ATTRIBUTE_POSITION)? else { return None };
    let n = pos.len();
    if n < 3 {
        return None;
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos.clone());
    let indices: Vec<u32> = match src.indices() {
        Some(i) => i.iter().map(|x| x as u32).collect(),
        None => (0..n as u32).collect(),
    };
    m.insert_indices(Indices::U32(indices));
    match src.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(nrm)) => m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm.clone()),
        _ => m.compute_normals(),
    }
    let uv = match src.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(uv)) => uv.clone(),
        _ => vec![[0.0, 0.0]; n],
    };
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    let tangents = match src.attribute(Mesh::ATTRIBUTE_TANGENT) {
        Some(VertexAttributeValues::Float32x4(t)) => Some(t.clone()),
        _ => None,
    };
    match tangents {
        Some(t) => m.insert_attribute(Mesh::ATTRIBUTE_TANGENT, t),
        None => {
            if m.generate_tangents().is_err() {
                m.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0, 0.0, 0.0, 1.0]; n]);
            }
        }
    }
    m.enable_raytracing = true;
    Some(m)
}
