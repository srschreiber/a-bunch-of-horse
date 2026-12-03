//! Graphics showcase: custom shaders (procedural scattering sky with drifting clouds,
//! wind-swept grass), volumetric light shafts, bokeh depth of field in the menus and
//! speed-driven chromatic aberration.

use bevy::asset::{embedded_asset, AssetPath};
use bevy::light::{FogVolume, VolumetricFog, VolumetricLight};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::post_process::dof::{DepthOfField, DepthOfFieldMode};
use bevy::post_process::effect_stack::ChromaticAberration;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use crate::{GameState, MainCamera, SkyDome, SkyMat};

/// Shaders are compiled into the binary (see `embedded_asset!` in the plugin).
fn shader(name: &'static str) -> ShaderRef {
    ShaderRef::Path(AssetPath::from(format!("embedded://horse/shaders/{name}")))
}

pub type GrassMaterial = ExtendedMaterial<StandardMaterial, GrassWind>;

pub struct GfxPlugin;

impl Plugin for GfxPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/grass.wesl");
        embedded_asset!(app, "shaders/sky.wesl");
        embedded_asset!(app, "shaders/smoke.wesl");
        app.add_plugins(MaterialPlugin::<SmokeMaterial>::default())
            .init_resource::<Soft>()
            .add_systems(PostUpdate, soften)
            .add_plugins(MaterialPlugin::<GrassMaterial>::default())
            .add_plugins(MaterialPlugin::<SkyMaterial>::default())
            .add_systems(Startup, setup_volumetrics)
            .add_systems(Update, (sun_for_state, swap_sky, sync_sky, light_smoke, swap_grass, follow_fog, lens_fx).chain())
            .add_systems(PostUpdate, sync_fill);
    }
}

// ------------------------------------------------------------ grass

/// Marks a grass chunk mesh that should get the wind shader (uv.x = sway weight, uv.y = phase).
#[derive(Component)]
pub struct WindGrass;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct GrassWind {
    #[uniform(100)]
    pub strength: Vec4,
}

impl MaterialExtension for GrassWind {
    fn vertex_shader() -> ShaderRef {
        shader("grass.wesl")
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

#[allow(clippy::type_complexity)]
fn swap_grass(
    mut commands: Commands,
    q: Query<(Entity, &MeshMaterial3d<StandardMaterial>), Added<WindGrass>>,
    std_mats: Res<Assets<StandardMaterial>>,
    mut grass_mats: ResMut<Assets<GrassMaterial>>,
    mut cache: Local<Option<(AssetId<StandardMaterial>, Handle<GrassMaterial>)>>,
) {
    for (e, m) in &q {
        let h = match &*cache {
            Some((id, h)) if *id == m.0.id() => h.clone(),
            _ => {
                let Some(base) = std_mats.get(&m.0) else { continue };
                // Forward-shaded: the wind shader has no prepass/deferred variant (Solari switches the default to deferred).
                let base = StandardMaterial { opaque_render_method: bevy::material::OpaqueRendererMethod::Forward, ..base.clone() };
                let h = grass_mats.add(GrassMaterial { base, extension: GrassWind { strength: Vec4::new(1.0, 0.0, 0.0, 0.0) } });
                *cache = Some((m.0.id(), h.clone()));
                h
            }
        };
        commands.entity(e).remove::<MeshMaterial3d<StandardMaterial>>().insert(MeshMaterial3d(h));
    }
}

// ------------------------------------------------------------ smoke

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct SmokeMaterial {
    #[uniform(0)]
    pub params: SmokeParams,
}

#[derive(Clone, Copy, Debug, Default, bevy::render::render_resource::ShaderType)]
pub struct SmokeParams {
    pub color: Vec4,
    pub sun: Vec4,
}

impl Material for SmokeMaterial {
    fn fragment_shader() -> ShaderRef {
        shader("smoke.wesl")
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

/// Which plain materials are really smoke (or flame), and what they're drawn with instead.
#[derive(Resource, Default)]
pub struct Soft(bevy::platform::collections::HashMap<AssetId<StandardMaterial>, Handle<SmokeMaterial>>);

impl Soft {
    /// `glow` 0 = sunlit smoke; above that it's fire.
    pub fn add(&mut self, mats: &mut Assets<SmokeMaterial>, std: &Handle<StandardMaterial>, color: Color, glow: f32) {
        let c = color.to_linear();
        let m = mats.add(SmokeMaterial { params: SmokeParams { color: Vec4::new(c.red, c.green, c.blue, c.alpha), sun: crate::SUN_DIR.normalize().extend(glow) } });
        self.0.insert(std.id(), m);
    }
}

#[allow(clippy::type_complexity)]
fn soften(mut commands: Commands, soft: Res<Soft>, ma: Res<crate::model::ModelAssets>, q: Query<(Entity, &MeshMaterial3d<StandardMaterial>), Added<MeshMaterial3d<StandardMaterial>>>) {
    for (e, m) in &q {
        if let Some(s) = soft.0.get(&m.0.id()) {
            commands.entity(e).try_remove::<MeshMaterial3d<StandardMaterial>>().try_insert((MeshMaterial3d(s.clone()), Mesh3d(ma.sphere.clone()), bevy::light::NotShadowCaster));
        }
    }
}

/// Smoke takes the sun's direction and brightness (packed as the vector's length), so dust doesn't glow at night.
fn light_smoke(sun: Query<(&GlobalTransform, &DirectionalLight)>, mut mats: ResMut<Assets<SmokeMaterial>>, mut was: Local<(Vec3, usize)>) {
    let Some((t, l)) = sun.iter().find(|(_, l)| l.shadow_maps_enabled) else { return };
    let v = t.back().as_vec3() * (l.illuminance / 11000.0).clamp(0.12, 1.15);
    if v.distance(was.0) < 0.004 && mats.len() == was.1 {
        return;
    }
    *was = (v, mats.len());
    let ids: Vec<_> = mats.ids().collect();
    for id in ids {
        if let Some(mut m) = mats.get_mut(id) {
            m.params.sun = v.extend(m.params.sun.w);
        }
    }
}

// ------------------------------------------------------------ sky

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct SkyMaterial {
    #[uniform(0)]
    pub params: SkyParams,
}

#[derive(Clone, Copy, Debug, Default, bevy::render::render_resource::ShaderType)]
pub struct SkyParams {
    pub sun_dir: Vec4,
    pub tint: Vec4,
}

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        shader("sky.wesl")
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // we're inside the dome
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Resource)]
struct SkyHandle(Handle<SkyMaterial>);

fn swap_sky(mut commands: Commands, q: Query<Entity, (With<SkyDome>, With<MeshMaterial3d<StandardMaterial>>)>, mut mats: ResMut<Assets<SkyMaterial>>) {
    for e in &q {
        let h = mats.add(SkyMaterial { params: SkyParams { sun_dir: crate::SUN_DIR.normalize().extend(0.0), tint: Vec4::new(0.3, 0.6, 0.95, 0.5) } });
        commands.insert_resource(SkyHandle(h.clone()));
        commands.entity(e).remove::<MeshMaterial3d<StandardMaterial>>().insert(MeshMaterial3d(h));
    }
}

/// The game still tints the old StandardMaterial per map; mirror that (and the sun) into the shader.
fn sync_sky(
    sky: Option<Res<SkyHandle>>,
    tint_src: Res<SkyMat>,
    std_mats: Res<Assets<StandardMaterial>>,
    mut mats: ResMut<Assets<SkyMaterial>>,
    sun: Query<(&GlobalTransform, &DirectionalLight)>,
    state: Res<State<GameState>>,
) {
    let Some(sky) = sky else { return };
    let tint = std_mats.get(&tint_src.0).map(|m| m.base_color.to_linear()).unwrap_or(LinearRgba::rgb(0.3, 0.6, 0.95));
    let sun_dir = sun.iter().find(|(_, l)| l.shadow_maps_enabled).map(|(t, _)| t.back().as_vec3()).unwrap_or(crate::SUN_DIR.normalize());
    let cover = if *state.get() == GameState::Race { 0.45 } else { 0.3 };
    let p = SkyParams { sun_dir: sun_dir.extend(0.0), tint: Vec4::new(tint.red, tint.green, tint.blue, cover) };
    // only touch the asset when something changed (re-uploads are cheap, but not free)
    if let Some(m) = mats.get(&sky.0) {
        if m.params.sun_dir == p.sun_dir && m.params.tint == p.tint {
            return;
        }
    }
    if let Some(mut m) = mats.get_mut(&sky.0) {
        m.params = p;
    }
}

// ------------------------------------------------------------ volumetric light shafts

#[derive(Component)]
struct CamFog;

fn setup_volumetrics(mut commands: Commands, cams: Query<Entity, With<MainCamera>>, suns: Query<(Entity, &DirectionalLight)>) {
    for c in &cams {
        commands.entity(c).insert(VolumetricFog { ambient_intensity: 0.0, step_count: 48, jitter: 0.5, ..default() });
    }
    // Only the shadow-casting sun gets light shafts (not the soft sky fill light).
    for (s, l) in &suns {
        if l.shadow_maps_enabled {
            commands.entity(s).insert(VolumetricLight);
        }
    }
    commands.spawn((
        FogVolume {
            fog_color: Color::srgb(1.0, 0.95, 0.88),
            density_factor: 0.0035,
            absorption: 0.08,
            scattering: 0.6,
            scattering_asymmetry: 0.78,
            light_tint: Color::srgb(1.0, 0.9, 0.75),
            light_intensity: 1.4,
            ..default()
        },
        Transform::from_scale(Vec3::new(520.0, 140.0, 520.0)),
        CamFog,
    ));
}

/// Menus: a low, golden sunset sun behind and right of the showroom horse (rim light, glowing sky).
/// Race: the normal afternoon sun. The fill light always sits opposite the sun.
fn sun_for_state(state: Res<State<GameState>>, mut lights: Query<(&mut Transform, &mut DirectionalLight)>) {
    if !state.is_changed() {
        return;
    }
    let race = *state.get() == GameState::Race;
    let sun_dir = if race { crate::SUN_DIR } else { Vec3::new(0.55, 0.16, -0.82) };
    for (mut tr, mut l) in &mut lights {
        if l.shadow_maps_enabled {
            *tr = Transform::from_translation(sun_dir * 100.0).looking_at(Vec3::ZERO, Vec3::Y);
            l.color = if race { Color::srgb(1.0, 0.94, 0.84) } else { Color::srgb(1.0, 0.78, 0.52) };
        } else {
            *tr = Transform::from_translation(Vec3::new(-sun_dir.x, 0.6, -sun_dir.z) * 100.0).looking_at(Vec3::ZERO, Vec3::Y);
        }
    }
}

/// The sky fill light (the unshadowed DirectionalLight) follows the sun's brightness at 20%.
/// Menus/race set `illuminance` on every DirectionalLight, so this re-derives the fill afterwards.
fn sync_fill(mut lights: Query<&mut DirectionalLight>) {
    let Some(sun) = lights.iter().find(|l| l.shadow_maps_enabled).map(|l| l.illuminance) else { return };
    for mut l in &mut lights {
        if !l.shadow_maps_enabled && l.illuminance != sun * 0.2 {
            l.illuminance = sun * 0.2;
        }
    }
}

fn follow_fog(cam: Query<&GlobalTransform, With<MainCamera>>, mut fog: Query<&mut Transform, With<CamFog>>) {
    let Ok(c) = cam.single() else { return };
    for mut t in &mut fog {
        t.translation = c.translation() + Vec3::Y * 40.0;
    }
}

// ------------------------------------------------------------ lens: DoF in menus, chromatic aberration at speed

fn lens_fx(
    mut commands: Commands,
    state: Res<State<GameState>>,
    mut cam: Query<(Entity, &GlobalTransform, &Projection, Option<&mut DepthOfField>, Option<&mut ChromaticAberration>), With<MainCamera>>,
) {
    let Ok((e, tr, proj, dof, ca)) = cam.single_mut() else { return };
    let race = *state.get() == GameState::Race;
    // Showroom: shallow bokeh focused on the horse and rider.
    match (race, dof) {
        (false, Some(mut d)) => {
            d.focal_distance = tr.translation().distance(Vec3::new(0.6, 1.8, 0.0)).max(2.0);
        }
        (false, None) => {
            commands.entity(e).insert(DepthOfField {
                mode: DepthOfFieldMode::Bokeh,
                focal_distance: tr.translation().distance(Vec3::new(0.6, 1.8, 0.0)).max(2.0),
                aperture_f_stops: 1.4,
                max_circle_of_confusion_diameter: 48.0,
                ..default()
            });
        }
        (true, Some(_)) => {
            commands.entity(e).remove::<DepthOfField>();
        }
        (true, None) => {}
    }
    // Racing: the faster you go (the wider the FOV), the more the lens fringes at the edges.
    let fov = match proj {
        Projection::Perspective(p) => p.fov.to_degrees(),
        _ => 70.0,
    };
    let k = if race { ((fov - 78.0) / 28.0).clamp(0.0, 1.0) } else { 0.0 };
    match ca {
        Some(mut c) => c.intensity = 0.0015 + 0.009 * k,
        None => {
            commands.entity(e).insert(ChromaticAberration { intensity: 0.0015, max_samples: 12, ..default() });
        }
    }
}
