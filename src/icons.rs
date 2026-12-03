//! Item icons: the same models that hang off the back of your horse (carry.rs), photographed once into one
//! texture and shown in the item slot and over the "got" message.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};

use crate::carry::{model, Kit};
use crate::model::ModelAssets;
use crate::race::{Callout, Horse, Item};
use crate::GameState;

pub struct IconPlugin;

impl Plugin for IconPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Icons>()
            .add_systems(Startup, build)
            .add_systems(Update, (develop, show.run_if(in_state(GameState::Race))));
    }
}

const ALL: [Item; 21] = [
    Item::BearTrap,
    Item::BeanCan,
    Item::GoldenCarrot,
    Item::FlySwarm,
    Item::PoopBomb,
    Item::Leprechaun,
    Item::Lasso,
    Item::Tornado,
    Item::Stampede,
    Item::GhostPepper(3),
    Item::GhostPepper(2),
    Item::GhostPepper(1),
    Item::Haybale,
    Item::Pigeon,
    Item::Moonshine,
    Item::MuleCurse,
    Item::Ram,
    Item::Pegasus,
    Item::Firecracker,
    Item::Ufo,
    Item::WhoopieCushion,
];
const GRID: u32 = 5;
const PX: u32 = 192;
const CELL: f32 = 1.42;
/// Nothing else is drawn or lit on this layer.
const LAYER: usize = 9;

#[derive(Resource)]
pub struct Icons(Handle<Image>);

impl FromWorld for Icons {
    fn from_world(w: &mut World) -> Self {
        let size = Extent3d { width: GRID * PX, height: GRID * PX, depth_or_array_layers: 1 };
        let mut im = Image::new_fill(size, TextureDimension::D2, &[0; 4], TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
        im.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
        Icons(w.resource_mut::<Assets<Image>>().add(im))
    }
}

impl Icons {
    fn rect(i: usize) -> Rect {
        let at = Vec2::new((i as u32 % GRID) as f32, (i as u32 / GRID) as f32) * PX as f32;
        Rect::from_corners(at, at + PX as f32)
    }
}

/// What the item roulette is showing at this moment.
pub fn reel(t: f32) -> Item {
    ALL[(t * 16.0) as usize * 5 % ALL.len()]
}

fn index(item: Item) -> usize {
    ALL.iter().position(|i| *i == item).unwrap_or(0)
}

#[derive(Component)]
struct Studio;

fn build(mut commands: Commands, kit: Res<Kit>, ma: Res<ModelAssets>, icons: Res<Icons>) {
    commands.spawn((
        Camera3d::default(),
        Camera { order: -5, clear_color: ClearColorConfig::Custom(Color::NONE), ..default() },
        RenderTarget::Image(icons.0.clone().into()),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed { width: GRID as f32 * CELL, height: GRID as f32 * CELL },
            far: 60.0,
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(0.0, 0.0, 20.0),
        Tonemapping::Linear,
        Msaa::Sample4,
        RenderLayers::layer(LAYER),
        Studio,
    ));
    for (at, k, c) in [(Vec3::new(-14.0, 22.0, 24.0), 1.0, Color::srgb(1.0, 0.97, 0.9)), (Vec3::new(20.0, 2.0, 18.0), 0.45, Color::srgb(0.75, 0.85, 1.0))] {
        commands.spawn((PointLight { intensity: 70_000_000.0 * k, range: 120.0, color: c, ..default() }, Transform::from_translation(at), RenderLayers::layer(LAYER), Studio));
    }
    for (i, item) in ALL.into_iter().enumerate() {
        let (x, y) = ((i as u32 % GRID) as f32, (i as u32 / GRID) as f32);
        let mid = (GRID as f32 - 1.0) * 0.5;
        // show each one's best side
        let (yaw, pitch) = match item {
            Item::Pigeon => (0.7, 0.25),
            Item::BearTrap | Item::Lasso | Item::WhoopieCushion => (0.5, 0.75),
            Item::Pegasus | Item::GhostPepper(_) => (0.0, 0.1),
            _ => (std::f32::consts::PI + 0.45, 0.3),
        };
        commands
            .spawn((
                Transform::from_xyz((x - mid) * CELL, (mid - y) * CELL - 0.06, 0.0).with_rotation(Quat::from_rotation_x(pitch) * Quat::from_rotation_y(yaw)).with_scale(Vec3::splat(match item {
                    Item::Pegasus => 0.74,
                    Item::Ram | Item::Haybale | Item::Stampede | Item::GoldenCarrot | Item::MuleCurse => 0.9,
                    _ => 1.0,
                })),
                Visibility::default(),
                Studio,
            ))
            .with_children(|c| model(c, &kit, &ma, item));
    }
}

/// Moves the models onto the icon layer, then packs the studio away once the picture has had time to come out
/// (shaders compile in the background).
fn develop(
    mut commands: Commands,
    studio: Query<(Entity, Has<Camera>), With<Studio>>,
    kids: Query<&Children>,
    meshes: Query<(), (With<Mesh3d>, Without<RenderLayers>)>,
    time: Res<Time<Real>>,
    mut t: Local<(f32, bool)>,
) {
    if t.1 {
        return;
    }
    t.0 += time.delta_secs().min(0.1);
    for (e, _) in &studio {
        for k in kids.iter_descendants(e).filter(|k| meshes.contains(*k)) {
            commands.entity(k).insert((RenderLayers::layer(LAYER), bevy::light::NotShadowCaster));
        }
    }
    if t.0 > 8.0 {
        t.1 = true;
        for (e, _) in &studio {
            commands.entity(e).despawn();
        }
    }
}

// ------------------------------------------------------------ on the HUD

#[derive(Component, Clone, Copy, PartialEq)]
pub enum IconSpot {
    /// The item slot.
    Slot,
    /// Saddle bag: what's next.
    Spare,
    /// Big one over the "got" message.
    Got,
    /// HORSE_ICONS=1: the whole sheet, to check them.
    Sheet,
}

/// An icon, hidden until there's something to show.
pub fn icon(icons: &Icons, spot: IconSpot, size: f32) -> impl Bundle {
    (ImageNode { image: icons.0.clone(), rect: Some(Icons::rect(0)), ..default() }, Node { width: Val::Px(size), height: Val::Px(size), ..default() }, Visibility::Hidden, UiTransform::default(), spot)
}

fn show(time: Res<Time>, horses: Query<&Horse>, callout: Res<Callout>, mut q: Query<(&IconSpot, &mut ImageNode, &mut Visibility, &mut UiTransform)>, mut spin: Local<(bool, f32)>) {
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let t = time.elapsed_secs();
    // same roulette as the item's name (hud.rs)
    if h.item.is_some() && !spin.0 {
        spin.1 = 0.9;
    }
    spin.0 = h.item.is_some();
    spin.1 = (spin.1 - time.delta_secs()).max(0.0);
    let test = std::env::var("HORSE_ICONS").is_ok().then(|| ALL[(t * 0.5) as usize % ALL.len()]);
    for (spot, mut im, mut vis, mut ut) in &mut q {
        if *spot == IconSpot::Sheet {
            im.rect = None;
            *vis = Visibility::Inherited;
            continue;
        }
        let item = match spot {
            IconSpot::Slot => h.item,
            IconSpot::Spare => h.item2,
            IconSpot::Got => h.item2.or(h.item).filter(|_| callout.t > 0.0 && callout.text.starts_with("got:")),
            IconSpot::Sheet => None,
        }
        .or(test);
        let Some(item) = item else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        let i = index(if *spot == IconSpot::Slot && spin.1 > 0.0 { reel(t) } else { item });
        let r = Some(Icons::rect(i));
        if im.rect != r {
            im.rect = r;
        }
        ut.rotation = Rot2::radians((t * 2.6).sin() * 0.07);
        if *spot == IconSpot::Got {
            // pops in, shrinks away
            let k = if test.is_some() { 0.5 } else { callout.t }.clamp(0.0, 1.0);
            ut.scale = Vec2::splat((k * 5.0).min(1.0) * (1.0 + 0.45 * ((k - 0.75) * 4.0).max(0.0)));
        }
    }
}
