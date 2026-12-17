//! Breed select, race results, and the between-race upgrade shop. Plus a spinning showroom horse.

// Bevy 0.20 deprecates `Interaction` (in favour of ui_widgets + picking `Hovered`/`Pressed`) but it
// still works; the menus keep using it until a widget rewrite.
#![allow(deprecated)]

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::ui::FocusPolicy;

/// A clickable menu node (what `Button` used to require).
fn button() -> (Interaction, FocusPolicy) {
    (Interaction::default(), FocusPolicy::Block)
}
use bevy::prelude::*;
use bevy::ui::{BackgroundGradient, ColorStop, Gradient, LinearGradient};

use crate::catchphrase::{self, Catchphrase};
use crate::data::*;
use crate::model::*;
use crate::net::{proceed_to_race, Intent, Net};
use crate::{AutoPlay, GameState, MainCamera, SkyMat};

pub struct MenusPlugin;

impl Plugin for MenusPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuSel>()
            .init_resource::<MenuFonts>()
            .add_systems(Update, menu_hover)
            .add_systems(OnEnter(GameState::BreedSelect), (menu_scene, setup_breed_select).chain())
            .add_systems(OnEnter(GameState::Results), (menu_scene, setup_results).chain())
            .add_systems(OnEnter(GameState::Shop), (menu_scene, setup_shop).chain())
            .init_resource::<RouteUi>()
            .add_systems(OnEnter(GameState::Route), (menu_scene, setup_route).chain())
            .add_systems(Update, (build_route, route_tick, route_refresh).chain().run_if(in_state(GameState::Route)))
            .add_systems(OnEnter(GameState::Rider), (menu_scene, setup_rider).chain())
            .add_systems(Update, (rider_input, rider_refresh).chain().run_if(in_state(GameState::Rider)))
            .add_systems(Update, (breed_input, breed_refresh).chain().run_if(in_state(GameState::BreedSelect)))
            .add_systems(Update, results_input.run_if(in_state(GameState::Results)))
            .add_systems(Update, (shop_input, shop_refresh).chain().run_if(in_state(GameState::Shop)))
            .init_resource::<FormPreview>()
            .add_systems(Update, pick_form.run_if(|s: Res<State<GameState>>| matches!(s.get(), GameState::BreedSelect | GameState::Shop)))
            .add_systems(Update, (spin_showroom, auto_advance))
            .add_systems(PreStartup, |mut sel: ResMut<MenuSel>| {
                // HORSE_BREED=<index>: start the breed screen on that breed (debug / screenshots).
                if let Some(i) = std::env::var("HORSE_BREED").ok().and_then(|v| v.parse::<usize>().ok()) {
                    sel.idx = i;
                    sel.dirty = true;
                }
            });
    }
}

/// HORSE_AUTOPLAY: click through menus by itself, buying whatever it can afford.
fn auto_advance(
    auto: Res<AutoPlay>,
    time: Res<Time>,
    mut timer: Local<f32>,
    state: Res<State<GameState>>,
    mut run: ResMut<Run>,
    mut next: ResMut<NextState<GameState>>,
    mut sel: ResMut<MenuSel>,
    mut net: ResMut<Net>,
    mut vote: ResMut<crate::net::RouteVote>,
) {
    if !auto.0 {
        return;
    }
    if matches!(state.get(), GameState::Race | GameState::Lobby | GameState::Rider) {
        *timer = 0.0;
        return;
    }
    *timer += time.delta_secs();
    if *timer < 2.5 {
        return;
    }
    *timer = 0.0;
    match state.get() {
        GameState::BreedSelect => {
            // HORSE_BREED=<index> picks the breed for test runs (7 = Seahorse).
            if let Some(i) = std::env::var("HORSE_BREED").ok().and_then(|v| v.parse::<usize>().ok()) {
                sel.idx = i;
            }
            *run = Run::fresh(BREEDS[sel.idx % BREEDS.len()]);
            // HORSE_MAP=<n>: start the run on that track (debug)
            if let Some(m) = std::env::var("HORSE_MAP").ok().and_then(|v| v.parse::<usize>().ok()) {
                run.race_index = m;
                run.track = m % 6;
            }
            if std::env::var("HORSE_HOST").is_ok() {
                net.intent = Intent::Host;
                next.set(GameState::Lobby);
            } else if std::env::var("HORSE_JOIN").is_ok() {
                net.intent = Intent::Join;
                next.set(GameState::Lobby);
            } else {
                next.set(GameState::Race);
            }
        }
        GameState::Results => {
            if run.is_over() {
                println!("[horse] run over: placings={:?} strikes={}", run.placings, run.strikes);
                let b = run.breed;
                *run = Run::fresh(b);
                if net.active() {
                    net.leave = true;
                }
                next.set(GameState::BreedSelect);
            } else {
                next.set(GameState::Route);
            }
        }
        GameState::Route => {
            // vote for a random road
            let n = vote.options.len();
            if n > 0 && vote.picked.is_none() && !vote.votes.iter().any(|v| v.0 == net.local_slot()) {
                let k = rand::random::<u8>() % n as u8;
                vote.cast(net.local_slot(), k);
                if net.is_client() {
                    vote.send_votes = false;
                    vote.out_vote = Some(k);
                }
            }
        }
        GameState::Shop => {
            // Shop like a sensible player: spread SP over the racing stats (top speed most), then
            // spend the cash on parts.
            let plan = [UP_TOP_SPEED, UP_ACCEL, UP_TOP_SPEED, UP_HANDLING, UP_HEALTH, UP_TOP_SPEED, UP_CARROT, UP_ACCEL];
            let mut k = 0;
            while run.skill_points > 0 && k < 64 {
                let i = plan[k % plan.len()];
                k += 1;
                let lvl = run.levels[i];
                let c = upgrade_cost(i, lvl);
                if lvl < UPGRADES[i].max && run.skill_points >= c {
                    run.skill_points -= c;
                    run.levels[i] += 1;
                    println!("[horse] shop bought {} -> lv {}", UPGRADES[i].name, run.levels[i]);
                }
            }
            for i in 0..NUM_UPGRADES {
                let lvl = run.levels[i];
                if lvl >= UPGRADES[i].max || UPGRADES[i].currency == Currency::Money && !run.hub_due() {
                    continue;
                }
                let c = upgrade_cost(i, lvl);
                let ok = match UPGRADES[i].currency {
                    Currency::Money => run.money >= c,
                    Currency::Skill => run.skill_points >= c,
                };
                if ok {
                    match UPGRADES[i].currency {
                        Currency::Money => run.money -= c,
                        Currency::Skill => run.skill_points -= c,
                    }
                    run.levels[i] += 1;
                    println!("[horse] shop bought {} -> lv {}", UPGRADES[i].name, run.levels[i]);
                }
            }
            sel.dirty = true;
            if !net.waiting && !net.host_ready {
                proceed_to_race(&mut net, &run, &mut next);
            }
        }
        GameState::Race | GameState::Lobby | GameState::Rider => {}
    }
}

#[derive(Resource, Default)]
struct MenuSel {
    idx: usize,
    dirty: bool,
    msg: String,
}

#[derive(Component)]
struct ShowHorse;

#[derive(Component)]
struct BreedButton(usize);

#[derive(Component)]
struct BreedDetail;

#[derive(Component)]
struct StartButton;

#[derive(Component)]
struct OnlineButton(Intent);

#[derive(Component)]
struct ContinueButton;

#[derive(Component)]
struct RiderButton;

/// Row in the rider screen: a look row, then Randomise, then Done.
#[derive(Component)]
struct LookRow(usize);

#[derive(Component)]
struct ShopButton(usize);

#[derive(Component)]
struct ShopRowText(usize);

#[derive(Component)]
struct ShopHeader;

#[derive(Component)]
struct ShopDesc;

const SEL_BG: Color = Color::srgb(1.0, 0.8, 0.2);
const BG: Color = Color::srgba(0.0, 0.0, 0.0, 0.55);
const SEL_FG: Color = Color::srgb(0.1, 0.05, 0.0);
const FG: Color = Color::WHITE;
const GOLD: Color = Color::srgb(1.0, 0.85, 0.2);

fn txt(s: impl Into<String>, size: f32, c: Color) -> (Text, TextFont, TextColor) {
    (Text::new(s), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(c))
}

fn current_state_scope(state: &State<GameState>) -> DespawnOnExit<GameState> {
    DespawnOnExit(*state.get())
}

/// Camera, lighting and a pedestal for the showroom horse.
fn menu_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    ma: Res<ModelAssets>,
    run: Res<Run>,
    state: Res<State<GameState>>,
    mut cam: Query<(&mut Transform, &mut Projection), With<MainCamera>>,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut fog: Query<&mut DistanceFog>,
    mut sun: Query<&mut DirectionalLight>,
    mut sel: ResMut<MenuSel>,
    sky: Res<SkyMat>,
) {
    // Dusk: deep blue-violet overhead, warm glow on the horizon. The sun itself is moved low and
    // behind the horse (gfx::sun_for_state), so the sky glows there and the horse gets a rim light.
    if let Some(mut m) = mats.get_mut(&sky.0) {
        m.base_color = Color::srgb(0.6, 0.55, 0.68);
    }
    for (mut tr, mut proj) in &mut cam {
        *tr = Transform::from_xyz(0.0, 3.0, 10.0).looking_at(Vec3::new(0.0, 1.9, 0.0), Vec3::Y);
        if std::env::var("HORSE_CLOSEUP").is_ok() {
            *tr = Transform::from_xyz(3.6, 3.4, 5.5).looking_at(Vec3::new(3.6, 2.6, 0.0), Vec3::Y);
        }
        if let Projection::Perspective(p) = &mut *proj {
            p.fov = 50f32.to_radians();
        }
    }
    clear.0 = Color::srgb(0.98, 0.72, 0.42);
    ambient.brightness = 500.0;
    for mut f in &mut fog {
        f.falloff = FogFalloff::Linear { start: 500.0, end: 1000.0 };
    }
    for mut s in &mut sun {
        s.illuminance = 9000.0;
    }
    let scope = current_state_scope(&state);
    // Pedestal: dark wood drum, a raked-sand top and a brass rim.
    commands.spawn((
        Mesh3d(meshes.add(Cylinder::new(3.2, 0.3).mesh().resolution(96))),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::srgb(0.3, 0.18, 0.1), perceptual_roughness: 0.55, ..default() })),
        Transform::from_xyz(3.6, -0.17, 0.0),
        scope.clone(),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cylinder::new(2.95, 0.04).mesh().resolution(96))),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::srgb(0.8, 0.64, 0.45), perceptual_roughness: 0.95, ..default() })),
        Transform::from_xyz(3.6, -0.02, 0.0),
        scope.clone(),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Torus::new(2.97, 3.13).mesh().major_resolution(96).minor_resolution(12))),
        MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::srgb(0.95, 0.72, 0.32), metallic: 1.0, perceptual_roughness: 0.3, ..default() })),
        Transform::from_xyz(3.6, -0.02, 0.0),
        scope.clone(),
    ));
    // Debug: HORSE_BREED=<n> shows that breed in the showroom.
    if let Some(n) = std::env::var("HORSE_BREED").ok().and_then(|v| v.parse::<usize>().ok()) {
        sel.idx = n;
    }
    let breed = if *state.get() == GameState::BreedSelect { BREEDS[sel.idx % BREEDS.len()] } else { run.breed };
    spawn_show_horse(&mut commands, &ma, &mut mats, breed, &run.look, scope, spur_size(&run.player_stats()));
    sel.dirty = true;
    sel.msg.clear();
}

fn spawn_show_horse(
    commands: &mut Commands,
    ma: &ModelAssets,
    mats: &mut Assets<StandardMaterial>,
    breed: Breed,
    look: &RiderLook,
    scope: DespawnOnExit<GameState>,
    spur: f32,
) {
    // every breed is the same size now
    let s = HorseStats::base(breed).scale;
    let root = commands
        .spawn((
            Transform::from_xyz(3.6, 0.0, 0.0).with_scale(Vec3::splat(s)),
            Visibility::default(),
            HorseAnim { speed: 8.0, pop: -1.0, thin: breed == Breed::Costume, long: if breed == Breed::Long { crate::hair::LONG } else { 0.0 }, ..default() },
            ShowHorse,
            scope,
        ))
        .id();
    spawn_horse_model(commands, root, ma, mats, breed, look, spur);
}

/// Seconds left of showing the picked transformation on the turntable.
#[derive(Resource, Default)]
struct FormPreview(f32);

#[derive(Component)]
struct FormButton;

#[derive(Component)]
struct FormLabel;

/// "Q turns you into": free to pick, on the title screen and in the shop (V or click).
fn form_button(p: &mut ChildSpawnerCommands, f: &MenuFonts) {
    p.spawn((
        button(),
        Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(12.0), padding: UiRect::axes(Val::Px(14.0), Val::Px(7.0)), border: UiRect::all(Val::Px(1.5)), border_radius: BorderRadius::all(Val::Px(6.0)), margin: UiRect::top(Val::Px(8.0)), ..default() },
        BackgroundColor(CARD),
        BorderColor::all(ACCENT.with_alpha(0.5)),
        FormButton,
    ))
    .with_children(|b| {
        b.spawn(ft(&f.display, "V", 18.0, MUTED));
        b.spawn(ft(&f.display, "TRANSFORMS INTO", 19.0, MUTED));
        b.spawn((ft(&f.display, "", 24.0, ACCENT), FormLabel));
    });
}

fn pick_form(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, btn: Query<&Interaction, (Changed<Interaction>, With<FormButton>)>, mut run: ResMut<Run>, mut show: ResMut<FormPreview>, mut label: Query<&mut Text, With<FormLabel>>) {
    show.0 = (show.0 - time.delta_secs()).max(0.0);
    if keys.just_pressed(KeyCode::KeyV) || btn.iter().any(|i| *i == Interaction::Pressed) {
        let next = run.form % FORM_TRAIN + 1;
        run.form = next;
        CHOSEN_FORM.store(next, std::sync::atomic::Ordering::Relaxed);
        show.0 = 3.5;
    }
    for mut t in &mut label {
        let name = FORM_NAMES[run.form as usize % FORM_NAMES.len()].to_uppercase();
        if t.0 != name {
            t.0 = name;
        }
    }
}

fn spin_showroom(preview: Res<FormPreview>, run: Res<Run>, time: Res<Time>, mut q: Query<(&mut Transform, &mut HorseAnim), With<ShowHorse>>, mut cam: Query<&mut Transform, (With<MainCamera>, Without<ShowHorse>)>) {
    let close = std::env::var("HORSE_CLOSEUP").ok().and_then(|v| v.parse::<f32>().ok());
    // Debug close-up camera: only while a showroom horse is on screen (never in a race).
    if let Some(ang) = close.filter(|_| !q.is_empty()) {
        for mut c in &mut cam {
            let _ = ang;
            *c = Transform::from_xyz(1.3, 3.2, 6.5).looking_at(Vec3::new(1.3, 2.6, 0.0), Vec3::Y);
            if let Some(v) = std::env::var("HORSE_CAM").ok().map(|s| s.split(',').filter_map(|x| x.parse::<f32>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 6) {
                *c = Transform::from_xyz(v[0], v[1], v[2]).looking_at(Vec3::new(v[3], v[4], v[5]), Vec3::Y);
            }
        }
    }
    for (mut tr, mut a) in &mut q {
        tr.rotation = Quat::from_rotation_y(close.unwrap_or(time.elapsed_secs() * 0.6));
        a.phase += time.delta_secs() * 5.0;
        // the long ones turn about their middle
        tr.translation = Vec3::X * 3.6 + tr.rotation * Vec3::Z * a.long * 0.5;
        a.rig = run.rig();
        a.saddle = run.levels[UP_SADDLE] > 0;
        a.blinders = run.levels[UP_BLINDERS] > 0;
        a.bags = run.owned[GEAR_BAGS] as u8;
        a.boosting = a.rig[RIG_PIPES] > 0 && (time.elapsed_secs() % 3.0) < 0.6;
        a.lance = run.levels[UP_JOUST];
        a.weapon = run.weapon;
        a.sneakers = run.levels[UP_SNEAKERS] > 0;
        a.form = run.form;
        a.buffalo = if preview.0 > 0.0 { 1.0 } else { 0.0 };
        // HORSE_FORM=<n>: show that transformation (screenshots)
        if let Some(f) = std::env::var("HORSE_FORM").ok().and_then(|v| v.parse::<u8>().ok()) {
            a.form = f;
            a.buffalo = 1.0;
        }
        // HORSE_TRICK=<n>: hold that air trick (screenshots)
        if let Some(n) = std::env::var("HORSE_TRICK").ok().and_then(|v| v.parse::<u8>().ok()) {
            (a.trick, a.dance) = (n, 1.0);
        }
        if std::env::var("HORSE_CARROT").is_ok() {
            a.carrot = 1.0;
            a.carrot_len = 1.0;
            a.speed = 30.0;
        }
    }
}

fn panel() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(40.0),
        top: Val::Px(30.0),
        bottom: Val::Px(30.0),
        width: Val::Percent(52.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.0),
        padding: UiRect::all(Val::Px(22.0)),
        ..default()
    }
}

fn button_node() -> Node {
    Node { padding: UiRect::axes(Val::Px(14.0), Val::Px(4.0)), ..default() }
}

// ============================================================ menu look (shared)

#[derive(Resource)]
struct MenuFonts {
    display: Handle<Font>,
    western: Handle<Font>,
}

// Loaded when the resource is created (the title screen is built before Startup systems run).
impl FromWorld for MenuFonts {
    fn from_world(world: &mut World) -> Self {
        let server = world.resource::<AssetServer>();
        MenuFonts { display: server.load("fonts/BebasNeue-Regular.ttf"), western: server.load("fonts/Rye-Regular.ttf") }
    }
}

const INK: Color = Color::srgba(0.03, 0.025, 0.02, 0.86);
const CARD: Color = Color::srgba(1.0, 1.0, 1.0, 0.06);
const CARD_HOVER: Color = Color::srgba(1.0, 1.0, 1.0, 0.12);
const CARD_SEL: Color = Color::srgba(1.0, 0.78, 0.22, 0.2);
const LINE: Color = Color::srgba(1.0, 1.0, 1.0, 0.12);
const MUTED: Color = Color::srgba(1.0, 1.0, 1.0, 0.62);
const ACCENT: Color = Color::srgb(1.0, 0.79, 0.24);
const SP_BLUE: Color = Color::srgb(0.42, 0.72, 1.0);

fn ft(font: &Handle<Font>, s: impl Into<String>, size: f32, c: Color) -> (Text, TextFont, TextColor) {
    (Text::new(s), TextFont { font: font.into(), font_size: FontSize::Px(size), ..default() }, TextColor(c))
}

/// Big title with a hard drop shadow (two stacked copies).
fn shadow_title(p: &mut ChildSpawnerCommands, font: &Handle<Font>, s: &str, size: f32, c: Color) {
    p.spawn(Node { ..default() }).with_children(|w| {
        let off = (size * 0.045).max(2.0);
        w.spawn((ft(font, s, size, Color::srgba(0.0, 0.0, 0.0, 0.7)), Node { position_type: PositionType::Absolute, left: Val::Px(off), top: Val::Px(off), ..default() }));
        w.spawn(ft(font, s, size, c));
    });
}

/// Gold section label with a short rule under it.
fn section(p: &mut ChildSpawnerCommands, fonts: &MenuFonts, s: &str) {
    p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(4.0), margin: UiRect { top: Val::Px(14.0), bottom: Val::Px(6.0), ..default() }, ..default() }).with_children(|c| {
        c.spawn(ft(&fonts.display, s, 22.0, ACCENT));
        c.spawn((Node { width: Val::Px(46.0), height: Val::Px(3.0), border_radius: BorderRadius::all(Val::Px(2.0)), ..default() }, BackgroundColor(ACCENT)));
    });
}

/// The dark panel on the left of the menu screens: solid ink fading out toward the showroom horse.
fn menu_panel(width: f32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            bottom: Val::Px(0.0),
            width: Val::Px(width),
            flex_direction: FlexDirection::Column,
            padding: UiRect { left: Val::Px(64.0), right: Val::Px(120.0), top: Val::Px(36.0), bottom: Val::Px(28.0) },
            ..default()
        },
        BackgroundGradient(vec![Gradient::Linear(LinearGradient::new(
            std::f32::consts::FRAC_PI_2,
            vec![
                ColorStop::new(Color::srgba(0.02, 0.015, 0.01, 0.92), Val::Percent(0.0)),
                ColorStop::new(Color::srgba(0.02, 0.015, 0.01, 0.82), Val::Percent(72.0)),
                ColorStop::new(Color::srgba(0.02, 0.015, 0.01, 0.0), Val::Percent(100.0)),
            ],
        ))]),
    )
}

/// A button with a key-hint chip. `primary` = solid gold, otherwise outlined.
fn action_button(p: &mut ChildSpawnerCommands, fonts: &MenuFonts, label: &str, key: &str, primary: bool, marker: impl Bundle) {
    let (bg, fg, border) = if primary { (ACCENT, Color::srgb(0.1, 0.06, 0.0), ACCENT) } else { (Color::srgba(0.0, 0.0, 0.0, 0.35), Color::WHITE, Color::srgba(1.0, 1.0, 1.0, 0.28)) };
    p.spawn((
        button(),
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            padding: UiRect::axes(Val::Px(22.0), Val::Px(if primary { 12.0 } else { 8.0 })),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            column_gap: Val::Px(18.0),
            ..default()
        },
        BackgroundColor(bg),
        BorderColor::all(border),
        MenuBtn { base: bg, primary },
        marker,
    ))
    .with_children(|b| {
        b.spawn(ft(&fonts.display, label, if primary { 40.0 } else { 26.0 }, fg));
        b.spawn((
            Node { padding: UiRect::axes(Val::Px(8.0), Val::Px(2.0)), border: UiRect::all(Val::Px(1.5)), border_radius: BorderRadius::all(Val::Px(4.0)), ..default() },
            BorderColor::all(if primary { Color::srgba(0.1, 0.06, 0.0, 0.5) } else { Color::srgba(1.0, 1.0, 1.0, 0.35) }),
        ))
        .with_children(|k| {
            k.spawn(ft(&fonts.display, key, 18.0, if primary { Color::srgba(0.1, 0.06, 0.0, 0.8) } else { MUTED }));
        });
    });
}

/// Hover feedback for action buttons.
#[derive(Component)]
struct MenuBtn {
    base: Color,
    primary: bool,
}

fn menu_hover(mut q: Query<(&Interaction, &MenuBtn, &mut BackgroundColor), Changed<Interaction>>) {
    for (i, b, mut bg) in &mut q {
        bg.0 = match i {
            Interaction::Hovered | Interaction::Pressed => {
                if b.primary {
                    Color::srgb(1.0, 0.86, 0.42)
                } else {
                    Color::srgba(1.0, 1.0, 1.0, 0.14)
                }
            }
            Interaction::None => b.base,
        };
    }
}

// ============================================================ breed select (title screen)

#[derive(Component)]
struct BreedCard(usize);

#[derive(Component)]
struct BreedName;

#[derive(Component)]
struct BreedBlurb;

#[derive(Component)]
struct StatFill(usize);

#[derive(Component)]
struct StatValue(usize);

const STATS: [&str; 4] = ["TOP SPEED", "ACCELERATION", "HANDLING", "TOUGHNESS"];

/// A one-word role for a breed card, from its strongest stat.
fn breed_role(b: Breed) -> &'static str {
    let i = b.info();
    let n = breed_stats(b);
    let best = (0..4).max_by(|a, c| n[*a].total_cmp(&n[*c])).unwrap_or(0);
    if i.name == "Seahorse" {
        return "WILDCARD";
    }
    ["SPEEDSTER", "SPRINTER", "TECHNICIAN", "TANK"][best]
}

/// Breed stats normalised to 0..1 for the bars.
fn breed_stats(b: Breed) -> [f32; 4] {
    // every breed rides the same now: all stats start at level 3 of 15, and you upgrade from there
    let _ = b;
    [BASE_LEVEL as f32 / 15.0; 4]
}

fn setup_breed_select(mut commands: Commands, fonts: Res<MenuFonts>) {
    let f = &*fonts;
    commands.spawn((
        ft(&fonts.display, "MUSIC: KEVIN MACLEOD (INCOMPETECH.COM), CC BY 4.0  \u{2022}  VOICES ARE AI-GENERATED", 15.0, Color::srgba(1.0, 1.0, 1.0, 0.5)),
        Node { position_type: PositionType::Absolute, right: Val::Px(18.0), bottom: Val::Px(10.0), ..default() },
        DespawnOnExit(GameState::BreedSelect),
    ));
    commands.spawn((menu_panel(860.0), DespawnOnExit(GameState::BreedSelect))).with_children(|p| {
        // logo
        shadow_title(p, &f.western, "HORSE", 92.0, ACCENT);
        p.spawn((ft(&f.display, "A RACING GAME ABOUT HORSE", 22.0, MUTED), Node { margin: UiRect::top(Val::Px(-6.0)), ..default() }));

        section(p, f, "CHOOSE YOUR STEED");
        p.spawn(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(10.0), row_gap: Val::Px(8.0), width: Val::Px(790.0), ..default() }).with_children(|grid| {
            for (i, b) in BREEDS.iter().enumerate() {
                grid.spawn((
                    button(),
                    Node {
                        width: Val::Px(122.0),
                        height: Val::Px(46.0),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                        border: UiRect { left: Val::Px(4.0), ..UiRect::all(Val::Px(1.0)) },
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(CARD),
                    BorderColor::all(LINE),
                    BreedCard(i),
                    BreedButton(i),
                ))
                .with_children(|c| {
                    c.spawn(ft(&f.display, b.info().name.to_uppercase(), 23.0 * (10.0 / b.info().name.len() as f32).min(1.0), Color::WHITE));
                });
            }
        });

        // selected breed: name, blurb, stat bars
        p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), margin: UiRect::top(Val::Px(14.0)), width: Val::Px(700.0), ..default() }).with_children(|d| {
            d.spawn((ft(&f.western, "", 34.0, Color::WHITE), BreedName));
            d.spawn((ft(&f.display, "", 21.0, MUTED), BreedBlurb, Node { margin: UiRect::bottom(Val::Px(6.0)), ..default() }));
            for (k, label) in STATS.iter().enumerate() {
                d.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(14.0), ..default() }).with_children(|r| {
                    r.spawn((ft(&f.display, *label, 19.0, MUTED), Node { width: Val::Px(130.0), ..default() }));
                    r.spawn((
                        Node { width: Val::Px(380.0), height: Val::Px(10.0), border_radius: BorderRadius::all(Val::Px(5.0)), overflow: Overflow::clip(), ..default() },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.1)),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Node { width: Val::Percent(50.0), height: Val::Percent(100.0), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() },
                            BackgroundGradient(vec![Gradient::Linear(LinearGradient::new(
                                std::f32::consts::FRAC_PI_2,
                                vec![ColorStop::new(Color::srgb(1.0, 0.55, 0.12), Val::Percent(0.0)), ColorStop::new(ACCENT, Val::Percent(100.0))],
                            ))]),
                            StatFill(k),
                        ));
                    });
                    r.spawn((ft(&f.display, "", 19.0, Color::WHITE), StatValue(k)));
                });
            }
        });

        p.spawn(Node { width: Val::Px(700.0), ..default() }).with_children(|r| form_button(r, f));
        // actions, pinned to the bottom
        p.spawn(Node { flex_grow: 1.0, ..default() });
        p.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), width: Val::Px(700.0), margin: UiRect::top(Val::Px(16.0)), ..default() }).with_children(|a| {
            action_button(a, f, "RIDE", "ENTER", true, StartButton);
            a.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(10.0), ..default() }).with_children(|row| {
                row.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, ..default() }).with_children(|c| action_button(c, f, "HOST", "H", false, OnlineButton(Intent::Host)));
                row.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, ..default() }).with_children(|c| action_button(c, f, "JOIN", "J", false, OnlineButton(Intent::Join)));
                row.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, ..default() }).with_children(|c| action_button(c, f, "COWBOY", "C", false, RiderButton));
            });
            // straight into one race of this kind
            a.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(10.0), ..default() }).with_children(|row| {
                for (name, key, mode) in [("CHARIOT RACE", "R", GameMode::Chariot), ("DEATHMATCH", "X", GameMode::Deathmatch)] {
                    row.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, ..default() }).with_children(|c| action_button(c, f, name, key, false, SoloButton(mode)));
                }
            });
        });
    });
}

/// Quick play: one race in this mode.
#[derive(Component)]
struct SoloButton(GameMode);

fn breed_input(
    solo_btn: Query<(&Interaction, &SoloButton), Changed<Interaction>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut sel: ResMut<MenuSel>,
    breeds: Query<(&Interaction, &BreedButton), Changed<Interaction>>,
    start: Query<&Interaction, (Changed<Interaction>, With<StartButton>)>,
    mut run: ResMut<Run>,
    mut next: ResMut<NextState<GameState>>,
    mut net: ResMut<Net>,
    online: Query<(&Interaction, &OnlineButton), Changed<Interaction>>,
    rider_btn: Query<&Interaction, (Changed<Interaction>, With<RiderButton>)>,
) {
    let n = BREEDS.len();
    // HORSE_SHOP=1: open the shop with money in the bank (screenshots).
    if std::env::var("HORSE_SHOP").is_ok() {
        *run = Run::fresh(BREEDS[sel.idx % n]);
        run.money = 2000;
        run.skill_points = 5;
        run.levels[UP_SNEAKERS] = 2;
        run.levels[UP_JOUST] = 2;
        run.levels[UP_SADDLE] = 1;
        run.levels[UP_BLINDERS] = 1;
        run.owned[GEAR_BAGS] = true;
        run.race_index = 2;
        if std::env::var("HORSE_SHOP").as_deref() == Ok("2") {
            run.levels[UP_RIG..UP_RIG + RIG].fill(3);
        }
        sel.idx = ROW_BET0;
        sel.dirty = true;
        next.set(GameState::Shop);
        return;
    }
    if keys.just_pressed(KeyCode::KeyC) || std::env::var("HORSE_RIDER_DEMO").is_ok() || rider_btn.iter().any(|i| *i == Interaction::Pressed) {
        next.set(GameState::Rider);
        return;
    }
    let mut online_pick = if keys.just_pressed(KeyCode::KeyH) {
        Some(Intent::Host)
    } else if keys.just_pressed(KeyCode::KeyJ) {
        Some(Intent::Join)
    } else {
        None
    };
    for (i, b) in &online {
        if *i == Interaction::Pressed {
            online_pick = Some(b.0);
        }
    }
    if let Some(intent) = online_pick {
        *run = Run::fresh(BREEDS[sel.idx % n]);
        net.intent = intent;
        next.set(GameState::Lobby);
        return;
    }
    // the grid is 6 wide: W/S move a row, A/D move along it
    if keys.any_just_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
        sel.idx = (sel.idx + 6) % n;
        sel.dirty = true;
    }
    if keys.any_just_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
        sel.idx = (sel.idx + n - 6) % n;
        sel.dirty = true;
    }
    if keys.any_just_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        sel.idx = (sel.idx + 1) % n;
        sel.dirty = true;
    }
    if keys.any_just_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        sel.idx = (sel.idx + n - 1) % n;
        sel.dirty = true;
    }
    for (i, b) in &breeds {
        if *i == Interaction::Pressed {
            sel.idx = b.0;
            sel.dirty = true;
        }
    }
    let solo = if keys.just_pressed(KeyCode::KeyR) {
        Some(GameMode::Chariot)
    } else if keys.just_pressed(KeyCode::KeyX) {
        Some(GameMode::Deathmatch)
    } else {
        solo_btn.iter().find(|(i, _)| **i == Interaction::Pressed).map(|(_, b)| b.0)
    };
    if solo.is_some() {
        *run = Run::fresh(BREEDS[sel.idx % n]);
        run.solo = solo;
        next.set(GameState::Race);
        return;
    }
    let go = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) || start.iter().any(|i| *i == Interaction::Pressed);
    if go {
        *run = Run::fresh(BREEDS[sel.idx % n]);
        next.set(GameState::Race);
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn breed_refresh(
    mut commands: Commands,
    mut sel: ResMut<MenuSel>,
    ma: Res<ModelAssets>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    show: Query<Entity, With<ShowHorse>>,
    mut cards: Query<(&BreedCard, &Interaction, &mut BackgroundColor, &mut BorderColor)>,
    mut name: Query<&mut Text, (With<BreedName>, Without<BreedBlurb>, Without<StatValue>)>,
    mut blurb: Query<&mut Text, (With<BreedBlurb>, Without<BreedName>, Without<StatValue>)>,
    mut fills: Query<(&StatFill, &mut Node)>,
    mut values: Query<(&StatValue, &mut Text), (Without<BreedName>, Without<BreedBlurb>)>,
    run: Res<Run>,
) {
    let idx = sel.idx % BREEDS.len();
    // hover tint every frame (cheap: 8 cards)
    for (c, i, mut bg, mut bc) in &mut cards {
        let on = c.0 == idx;
        bg.0 = if on { CARD_SEL } else if *i != Interaction::None { CARD_HOVER } else { CARD };
        *bc = if on { BorderColor { left: ACCENT, ..BorderColor::all(Color::srgba(1.0, 0.79, 0.24, 0.5)) } } else { BorderColor::all(LINE) };
    }
    if !sel.dirty {
        return;
    }
    sel.dirty = false;
    let breed = BREEDS[idx];
    let i = breed.info();
    for mut t in &mut name {
        t.0 = i.name.to_string();
    }
    for mut t in &mut blurb {
        t.0 = format!("\u{201C}{}\u{201D}", i.blurb);
    }
    let s = breed_stats(breed);
    for (f, mut n) in &mut fills {
        n.width = Val::Percent(s[f.0] * 100.0);
    }
    for (v, mut t) in &mut values {
        t.0 = format!("{} / 15", (s[v.0] * 15.0).round() as i32);
    }
    for e in &show {
        commands.entity(e).despawn();
    }
    spawn_show_horse(&mut commands, &ma, &mut mats, breed, &run.look, DespawnOnExit(GameState::BreedSelect), 1.0);
}

// ============================================================ results

fn setup_results(mut commands: Commands, run: Res<Run>) {
    let Some(r) = run.last.clone() else { return };
    let mut table = format!("   {:<5}{:<19}{:<13}{:<16}{:>6}\n", "", "RIDER", "BREED", "TIME", "POINTS");
    for (i, s) in r.standings.iter().enumerate() {
        let t = s.time.map(|t| format!("{:.1}s", t)).unwrap_or(if crate::items::is_deathmatch() { "" } else if s.out { "flattened" } else { "still galloping" }.into());
        let mark = if s.is_player { ">>" } else { "  " };
        table += &format!("{mark} {:<5}{:<19}{:<13}{:<16}{:>6}\n", ordinal(i + 1), s.name, s.breed.info().name, t, s.score);
    }
    let caption = match r.player_place {
        1 if run.solo == Some(GameMode::Deathmatch) => "LAST ONE STANDING. The horse is now feared.",
        1 => "WINNER! The horse demands a statue.",
        2 => "2nd. Close enough to smell the winner (bad).",
        3 => "3rd. Podium! The horse cried a little.",
        4 => "4th. The horse is 'fine with it'.",
        5..=7 => "Mid-pack. The horse has seen worse.",
        p if p > crate::race::NUM_RACERS - 4 => "BACK OF THE PACK. The glue factory has left a voicemail.",
        _ => "Lower mid-pack. At least you beat somebody.",
    };
    // Who scored the most points (that's what pays).
    let mut by_pts: Vec<&Standing> = r.standings.iter().collect();
    by_pts.sort_by(|a, b| b.score.cmp(&a.score));
    let pts_rank = by_pts.iter().position(|s| s.is_player).map(|i| i + 1).unwrap_or(0);
    let mut lines = vec![
        format!("Finishing bonus ({}):  {} pts", ordinal(r.player_place), r.points - r.combat_points),
        format!("Hurting rivals:  {} pts   (shots: {}, traps: {})", r.combat_points, r.shots_hit, r.traps_sprung),
        format!("POINTS:  {}   ({} in points)", r.points, ordinal(pts_rank)),
        format!("CASH EARNED:  ${}{}   +{} skill points", r.total_money, if r.style > 0.0 { format!("  (style +{:.0}%)", r.style * 100.0) } else { String::new() }, r.place_sp),
        format!("Bank: ${}    Skill points: {}", run.money, run.skill_points),
    ];
    if pts_rank == 1 && r.player_place != 1 {
        lines.insert(0, format!("MOST POINTS! Finished {} but out-scored everybody.", ordinal(r.player_place)));
    }
    if r.bet_staked > 0 {
        lines.push(if r.bet_paid > 0 { format!("BOOKIE:  paid ${} on ${}. He looks unwell.", r.bet_paid, r.bet_staked) } else { format!("BOOKIE:  kept your ${}.", r.bet_staked) });
    }
    if r.strike {
        lines.push(format!("STRIKE {} / {} — three strikes and the run is glue.", run.strikes, MAX_STRIKES));
    }
    let over = run.is_over();
    let footer = if over {
        if run.strikes >= MAX_STRIKES {
            "RUN OVER: you have been sent to the glue factory. (ENTER: new run)".to_string()
        } else {
            let wins = run.placings.iter().filter(|p| **p == 1).count();
            format!(
                "RUN COMPLETE! Placings: {:?}  ({} wins). You are a horse legend. (ENTER: new run)",
                run.placings, wins
            )
        }
    } else {
        "ON TO THE FORK IN THE ROAD  (ENTER)".to_string()
    };
    commands
        .spawn((panel(), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)), DespawnOnExit(GameState::Results)))
        .with_children(|p| {
            p.spawn(txt(format!("RESULTS: {}", r.map_name), 40.0, GOLD));
            p.spawn(txt(caption, 22.0, FG));
            p.spawn((txt(table, 19.0, FG), Node { margin: UiRect::vertical(Val::Px(10.0)), ..default() }));
            for l in lines {
                p.spawn(txt(l, 20.0, FG));
            }
            p.spawn((button(), BackgroundColor(Color::srgb(0.2, 0.6, 0.2)), ContinueButton, Node {
                margin: UiRect::top(Val::Px(14.0)),
                padding: UiRect::axes(Val::Px(18.0), Val::Px(10.0)),
                ..default()
            }))
            .with_children(|b| {
                b.spawn(txt(footer, 22.0, FG));
            });
        });
}

fn results_input(
    keys: Res<ButtonInput<KeyCode>>,
    btn: Query<&Interaction, (Changed<Interaction>, With<ContinueButton>)>,
    mut run: ResMut<Run>,
    mut next: ResMut<NextState<GameState>>,
    mut sel: ResMut<MenuSel>,
    mut net: ResMut<Net>,
) {
    let go = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]) || btn.iter().any(|i| *i == Interaction::Pressed);
    if !go {
        return;
    }
    if run.is_over() {
        if net.active() {
            net.leave = true;
        }
        let breed = run.breed;
        *run = Run::fresh(breed);
        sel.idx = BREEDS.iter().position(|b| *b == breed).unwrap_or(0);
        next.set(GameState::BreedSelect);
    } else {
        sel.idx = 0;
        next.set(GameState::Route);
    }
}

// ============================================================ shop

const ROW_GEAR0: usize = NUM_UPGRADES;
const ROW_BET0: usize = ROW_GEAR0 + NUM_GEAR;
const ROW_NEXT: usize = ROW_BET0 + 2;
const BET_STEP: u32 = 50;
const BET_NAMES: [&str; 2] = ["You to win", "You in the top 5"];

#[derive(Component)]
struct ShopName(usize);

#[derive(Component)]
struct ShopPip(usize, u8);

#[derive(Component)]
struct ShopBadge(usize);

#[derive(Component)]
struct ShopBadgeText(usize);

#[derive(Component)]
struct ShopMoney;

#[derive(Component)]
struct ShopSp;

#[derive(Component)]
struct ShopInfoTitle;

#[derive(Component)]
struct ShopToast;

#[derive(Component)]
struct ShopNextLabel;

/// The BUY / EQUIP button on the info card (acts on the selected row).
#[derive(Component)]
struct ShopBuy;

/// The + on a stat row: buys one level straight away.
#[derive(Component)]
struct ShopPlus(usize);

#[derive(Component)]
struct ShopBuyLabel;

/// One shop row: name, level pips, price badge.
fn shop_row(p: &mut ChildSpawnerCommands, f: &MenuFonts, i: usize) {
    let (name, max) = if i < NUM_UPGRADES {
        (UPGRADES[i].name.to_string(), UPGRADES[i].max)
    } else if i >= ROW_BET0 {
        (BET_NAMES[i - ROW_BET0].to_string(), 0)
    } else {
        (GEAR[i - ROW_GEAR0].name.to_string(), 0)
    };
    p.spawn((
        button(),
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            height: Val::Px(34.0),
            padding: UiRect::axes(Val::Px(14.0), Val::Px(0.0)),
            column_gap: Val::Px(10.0),
            border: UiRect { left: Val::Px(4.0), ..UiRect::all(Val::Px(1.0)) },
            border_radius: BorderRadius::all(Val::Px(5.0)),
            ..default()
        },
        BackgroundColor(CARD),
        BorderColor::all(LINE),
        ShopButton(i),
    ))
    .with_children(|r| {
        r.spawn((ft(&f.display, name.to_uppercase(), 21.0, Color::WHITE), ShopName(i), Node { flex_grow: 1.0, ..default() }));
        if max > 0 {
            let narrow = max > 5;
            r.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(if narrow { 3.0 } else { 4.0 }), ..default() }).with_children(|pp| {
                for k in 0..max {
                    // a little gap before the 2-SP levels
                    let ml = if narrow && k == 10 { 5.0 } else { 0.0 };
                    pp.spawn((
                        Node { width: Val::Px(if narrow { 7.0 } else { 9.0 }), height: Val::Px(14.0), margin: UiRect::left(Val::Px(ml)), border_radius: BorderRadius::all(Val::Px(2.0)), ..default() },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.15)),
                        ShopPip(i, k),
                    ));
                }
            });
        }
        if i < NUM_UPGRADES && UPGRADES[i].currency == Currency::Skill {
            r.spawn((
                button(),
                Node { width: Val::Px(28.0), height: Val::Px(26.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Px(6.0)), ..default() },
                BackgroundColor(SP_BLUE),
                ShopPlus(i),
            ))
            .with_children(|b| {
                b.spawn(ft(&f.display, "+", 26.0, Color::srgb(0.03, 0.08, 0.15)));
            });
            return;
        }
        r.spawn((
            Node { min_width: Val::Px(78.0), justify_content: JustifyContent::Center, padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)), border_radius: BorderRadius::all(Val::Px(12.0)), ..default() },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.1)),
            ShopBadge(i),
        ))
        .with_children(|b| {
            b.spawn((ft(&f.display, "", 19.0, Color::WHITE), ShopBadgeText(i)));
        });
    });
}

fn currency_chip(p: &mut ChildSpawnerCommands, f: &MenuFonts, label: &str, color: Color, marker: impl Bundle) {
    p.spawn((
        Node { flex_direction: FlexDirection::Column, padding: UiRect::axes(Val::Px(16.0), Val::Px(6.0)), border: UiRect::all(Val::Px(1.5)), border_radius: BorderRadius::all(Val::Px(8.0)), min_width: Val::Px(120.0), ..default() },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.4)),
        BorderColor::all(color.with_alpha(0.5)),
    ))
    .with_children(|c| {
        c.spawn(ft(&f.display, label, 15.0, MUTED));
        c.spawn((ft(&f.display, "", 32.0, color), marker));
    });
}

fn setup_shop(mut commands: Commands, fonts: Res<MenuFonts>, mut images: ResMut<Assets<Image>>, run: Res<Run>) {
    use bevy::render::render_resource::TextureFormat;
    let f = &*fonts;
    // the shop covers the turntable, so a second camera films your horse into a frame of its own
    let film = images.add(Image::new_target_texture(836, 600, TextureFormat::Rgba8UnormSrgb, None));
    commands.spawn((
        Camera3d::default(),
        Camera { order: -4, clear_color: ClearColorConfig::Custom(Color::srgb(0.62, 0.45, 0.36)), ..default() },
        bevy::camera::RenderTarget::Image(film.clone().into()),
        Projection::Perspective(PerspectiveProjection { fov: 34f32.to_radians(), ..default() }),
        Transform::from_xyz(3.6, 3.6, 9.2).looking_at(Vec3::new(3.6, 1.85, 0.0), Vec3::Y),
        Msaa::Sample4,
        DespawnOnExit(GameState::Shop),
    ));
    commands.spawn((menu_panel(1560.0), DespawnOnExit(GameState::Shop))).with_children(|p| {
        p.spawn((
            Node { position_type: PositionType::Absolute, left: Val::Px(552.0), top: Val::Px(572.0), width: Val::Px(418.0), height: Val::Px(300.0), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(8.0)), ..default() },
            BorderColor::all(ACCENT.with_alpha(0.7)),
            ImageNode::new(film),
        ));
        // header: title left, wallet right
        p.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, width: Val::Px(1440.0), column_gap: Val::Px(14.0), ..default() }).with_children(|h| {
            h.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, ..default() }).with_children(|t| {
                let w = run.world();
                if run.hub_due() {
                    shadow_title(t, &f.western, "TRADING POST", 56.0, ACCENT);
                    t.spawn(ft(&f.display, format!("WELCOME TO WORLD {}: {}  \u{2022}  SPEND YOUR CASH HERE, BEFORE THE HORSE DOES", w + 1, WORLD_NAMES[w].to_uppercase()), 20.0, MUTED));
                } else {
                    shadow_title(t, &f.western, "PIT STOP", 56.0, SP_BLUE);
                    let when = match run.next_hub_after() {
                        Some(n) => format!("CASH WAITS FOR THE TRADING POST AFTER RACE {n}"),
                        None => "NO TRADING POSTS LEFT THIS RUN".to_string(),
                    };
                    t.spawn(ft(&f.display, format!("SKILL POINTS ONLY  \u{2022}  {when}"), 20.0, MUTED));
                }
            });
            currency_chip(h, f, "BANK", ACCENT, ShopMoney);
            currency_chip(h, f, "SKILL POINTS", SP_BLUE, ShopSp);
        });

        p.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(26.0), width: Val::Px(1440.0), margin: UiRect::top(Val::Px(6.0)), ..default() }).with_children(|cols| {
            cols.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0), width: Val::Percent(33.3), ..default() }).with_children(|c| {
                section(c, f, "STATS  \u{2022}  1 SP PER LEVEL, LAST 5 LEVELS 2 SP");
                for i in 0..NUM_UPGRADES {
                    if UPGRADES[i].currency == Currency::Skill {
                        shop_row(c, f, i);
                    }
                }
                section(c, f, "HORSE PARTS  \u{2022}  CASH");
                for k in 0..RIG {
                    shop_row(c, f, UP_RIG + k);
                }
            });
            cols.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0), width: Val::Percent(33.3), ..default() }).with_children(|c| {
                section(c, f, "TACK  \u{2022}  CASH");
                for i in 0..NUM_UPGRADES {
                    if UPGRADES[i].currency == Currency::Money && !(UP_RIG..UP_RIG + RIG).contains(&i) {
                        shop_row(c, f, i);
                    }
                }
                shop_row(c, f, ROW_GEAR0 + GEAR_BAGS);
                section(c, f, "BOOKIE  \u{2022}  NEXT RACE");
                for b in 0..2 {
                    shop_row(c, f, ROW_BET0 + b);
                }
            });
            cols.spawn((Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0), width: Val::Percent(33.3), padding: UiRect::horizontal(Val::Px(8.0)), border_radius: BorderRadius::all(Val::Px(8.0)), ..default() }, BackgroundColor(Color::srgba(0.04, 0.035, 0.05, 0.72)))).with_children(|c| {
                section(c, f, "OUTFITTER  \u{2022}  WEAPONS REPLACE THE PISTOL");
                for g in (0..NUM_GEAR).filter(|g| *g != GEAR_BAGS) {
                    shop_row(c, f, ROW_GEAR0 + g);
                }
                form_button(c, f);
                // item info card
                c.spawn((
                    Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(2.0), margin: UiRect::top(Val::Px(12.0)), padding: UiRect::all(Val::Px(12.0)), border: UiRect::left(Val::Px(3.0)), border_radius: BorderRadius::all(Val::Px(6.0)), min_height: Val::Px(96.0), ..default() },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.4)),
                    BorderColor::all(ACCENT),
                ))
                .with_children(|i| {
                    i.spawn((ft(&f.western, "", 24.0, Color::WHITE), ShopInfoTitle));
                    i.spawn((ft(&f.display, "", 20.0, MUTED), ShopDesc));
                    i.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(14.0), margin: UiRect::top(Val::Px(6.0)), ..default() }).with_children(|r| {
                        r.spawn((
                            button(),
                            Node { padding: UiRect::axes(Val::Px(20.0), Val::Px(6.0)), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(6.0)), ..default() },
                            BackgroundColor(ACCENT),
                            BorderColor::all(ACCENT),
                            MenuBtn { base: ACCENT, primary: true },
                            ShopBuy,
                        ))
                        .with_children(|b| {
                            b.spawn((ft(&f.display, "BUY", 26.0, Color::srgb(0.1, 0.06, 0.0)), ShopBuyLabel));
                        });
                        r.spawn((ft(&f.display, "", 18.0, ACCENT), ShopToast));
                    });
                });
            });
        });

        p.spawn(Node { flex_grow: 1.0, ..default() });
        // footer: status left, next race right
        p.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, width: Val::Px(1440.0), column_gap: Val::Px(20.0), ..default() }).with_children(|r| {
            r.spawn((ft(&f.display, "", 19.0, MUTED), ShopHeader, Node { flex_grow: 1.0, ..default() }));
            r.spawn(Node { width: Val::Px(520.0), flex_direction: FlexDirection::Column, ..default() }).with_children(|b| {
                b.spawn((
                    button(),
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        padding: UiRect::axes(Val::Px(22.0), Val::Px(6.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(ACCENT),
                    BorderColor::all(ACCENT),
                    MenuBtn { base: ACCENT, primary: true },
                    ShopButton(ROW_NEXT),
                ))
                .with_children(|b| {
                    b.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|t| {
                        t.spawn(ft(&f.display, "NEXT RACE", 36.0, Color::srgb(0.1, 0.06, 0.0)));
                        t.spawn((ft(&f.display, "", 17.0, Color::srgba(0.1, 0.06, 0.0, 0.75)), ShopNextLabel));
                    });
                    b.spawn(ft(&f.display, "GO  >", 30.0, Color::srgb(0.1, 0.06, 0.0)));
                });
            });
        });
    });
}

/// The shop's rows as they're laid out: three columns, top to bottom.
fn shop_columns() -> [Vec<usize>; 3] {
    let rig = UP_RIG..UP_RIG + RIG;
    let skill = |i: &usize| UPGRADES[*i].currency == Currency::Skill;
    [
        (0..NUM_UPGRADES).filter(skill).chain(rig.clone()).collect(),
        (0..NUM_UPGRADES).filter(|i| !skill(i) && !rig.contains(i)).chain([ROW_GEAR0 + GEAR_BAGS, ROW_BET0, ROW_BET0 + 1]).collect(),
        (0..NUM_GEAR).filter(|g| *g != GEAR_BAGS).map(|g| ROW_GEAR0 + g).collect(),
    ]
}

fn shop_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut sel: ResMut<MenuSel>,
    btns: Query<(&Interaction, &ShopButton), Changed<Interaction>>,
    buy: Query<&Interaction, (Changed<Interaction>, With<ShopBuy>)>,
    plus: Query<(&Interaction, &ShopPlus), Changed<Interaction>>,
    mut run: ResMut<Run>,
    mut next: ResMut<NextState<GameState>>,
    mut net: ResMut<Net>,
    mut col: Local<usize>,
) {
    // up and down a column (NEXT RACE is under all of them), left and right between columns
    let hit = |a, b| keys.any_just_pressed([a, b]) as i32;
    let dy = hit(KeyCode::KeyS, KeyCode::ArrowDown) - hit(KeyCode::KeyW, KeyCode::ArrowUp);
    let dx = hit(KeyCode::KeyD, KeyCode::ArrowRight) - hit(KeyCode::KeyA, KeyCode::ArrowLeft);
    if dx != 0 || dy != 0 {
        let cols = shop_columns();
        // (from NEXT RACE, you go back up the column you came down)
        let (c, r) = cols.iter().enumerate().find_map(|(c, v)| v.iter().position(|i| *i == sel.idx).map(|r| (c, r))).unwrap_or((*col, cols[*col].len()));
        let c = (c as i32 + dx).rem_euclid(3) as usize;
        let n = cols[c].len();
        let r = if dy != 0 { (r as i32 + dy).rem_euclid(n as i32 + 1) as usize } else { r.min(n - 1) };
        *col = c;
        sel.idx = cols[c].get(r).copied().unwrap_or(ROW_NEXT);
        sel.msg.clear();
        sel.dirty = true;
    }
    // ENTER or the BUY button acts on the selected row; clicking a row only selects it
    // (except NEXT RACE, which is its own button).
    let mut activate = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) || buy.iter().any(|i| *i == Interaction::Pressed);
    for (i, b) in &btns {
        if *i == Interaction::Pressed {
            sel.idx = b.0;
            sel.dirty = true;
            sel.msg.clear();
            if b.0 == ROW_NEXT {
                activate = true;
            }
        }
    }
    for (i, p) in &plus {
        if *i == Interaction::Pressed {
            sel.idx = p.0;
            sel.dirty = true;
            activate = true;
        }
    }
    if !activate {
        return;
    }
    let i = sel.idx;
    sel.dirty = true;
    if i == ROW_NEXT {
        proceed_to_race(&mut net, &run, &mut next);
        if net.active() {
            sel.msg = "Ready! Waiting for the other riders...".into();
        }
        return;
    }
    if cash_row(&run, i) && !run.hub_due() {
        sel.msg = hub_msg(&run);
        return;
    }
    if i >= ROW_BET0 {
        let b = i - ROW_BET0;
        if run.money < BET_STEP {
            sel.msg = "The bookie does not take IOUs.".into();
            return;
        }
        if run.bets[b] >= 300 {
            sel.msg = "The bookie has met your sort. $300 is the limit.".into();
            return;
        }
        run.money -= BET_STEP;
        run.bets[b] += BET_STEP;
        sel.msg = format!("${} on it. Pays ${}.", run.bets[b], (run.bets[b] as f32 * (1.0 + run.bet_odds()[b])) as u32);
        return;
    }
    if i >= ROW_GEAR0 {
        let g = i - ROW_GEAR0;
        let def = &GEAR[g];
        if run.owned[g] {
            if let Some(w) = def.weapon {
                run.weapon = if run.weapon == w { 0 } else { w };
                sel.msg = format!("Now carrying: {}", WEAPON_NAMES[run.weapon as usize]);
            } else {
                sel.msg = "Already yours. It looks great on you.".into();
            }
            return;
        }
        if run.money < def.price {
            sel.msg = "Can't afford it, cowboy.".into();
            return;
        }
        run.money -= def.price;
        run.owned[g] = true;
        if let Some(w) = def.weapon {
            run.weapon = w;
        }
        sel.msg = format!("Bought the {}!", def.name);
        return;
    }
    let def = &UPGRADES[i];
    let lvl = run.levels[i];
    if lvl >= def.max {
        sel.msg = "Maxed out. The horse cannot hold any more upgrades.".into();
        return;
    }
    let cost = upgrade_cost(i, lvl);
    let ok = match def.currency {
        Currency::Money => run.money >= cost,
        Currency::Skill => run.skill_points >= cost,
    };
    if !ok {
        sel.msg = match def.currency {
            Currency::Money => "Can't afford it, cowboy.".into(),
            Currency::Skill => "No skill points left. You get 2 a race.".into(),
        };
        return;
    }
    match def.currency {
        Currency::Money => run.money -= cost,
        Currency::Skill => run.skill_points -= cost,
    }
    run.levels[i] += 1;
    sel.msg = format!("{} upgraded to level {}!", def.name, run.levels[i]);
}

/// Rows that spend cash (only allowed at a trading post). Equipping gear you own is free.
fn cash_row(run: &Run, i: usize) -> bool {
    if i >= ROW_NEXT {
        return false;
    }
    if i >= ROW_BET0 {
        return true;
    }
    if i >= ROW_GEAR0 {
        return !run.owned[i - ROW_GEAR0];
    }
    UPGRADES[i].currency == Currency::Money
}

fn hub_msg(run: &Run) -> String {
    match run.next_hub_after() {
        Some(n) => format!("Cash is spent at the trading post, after race {n}."),
        None => "No more trading posts this run. Cash is just for bragging now.".into(),
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn shop_refresh(
    mut commands: Commands,
    mut sel: ResMut<MenuSel>,
    run: Res<Run>,
    net: Res<Net>,
    ma: Res<ModelAssets>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    show: Query<Entity, With<ShowHorse>>,
    mut rows: Query<(&ShopButton, &mut BackgroundColor, &mut BorderColor), (Without<MenuBtn>, Without<ShopBadge>, Without<ShopPip>)>,
    mut pips: Query<(&ShopPip, &mut BackgroundColor), (Without<ShopButton>, Without<ShopBadge>)>,
    mut badges: Query<(&ShopBadge, &mut BackgroundColor), (Without<ShopButton>, Without<ShopPip>)>,
    mut badge_texts: Query<(&ShopBadgeText, &mut Text, &mut TextColor)>,
    mut labels: Query<(&mut Text, Has<ShopMoney>, Has<ShopSp>, Has<ShopInfoTitle>, Has<ShopDesc>, Has<ShopToast>, Has<ShopHeader>, Has<ShopNextLabel>, Has<ShopBuyLabel>), Without<ShopBadgeText>>,
    mut buy_btn: Query<&mut Node, (With<ShopBuy>, Without<ShopPlus>)>,
    mut plus_btns: Query<(&ShopPlus, &mut BackgroundColor, &mut Node), (Without<ShopButton>, Without<ShopBadge>, Without<ShopPip>, Without<ShopBuy>)>,
) {
    if !sel.dirty {
        return;
    }
    sel.dirty = false;
    let cur = sel.idx;
    for (b, mut bg, mut bc) in &mut rows {
        let on = b.0 == cur;
        bg.0 = if on { CARD_SEL } else { CARD };
        *bc = if on { BorderColor { left: ACCENT, ..BorderColor::all(Color::srgba(1.0, 0.79, 0.24, 0.5)) } } else { BorderColor::all(LINE) };
    }
    for (p, mut bg) in &mut pips {
        let lvl = run.levels[p.0];
        let skill = UPGRADES[p.0].currency == Currency::Skill;
        bg.0 = if p.1 < lvl {
            if !skill { ACCENT } else if p.1 >= 10 { Color::srgb(0.75, 0.55, 1.0) } else { SP_BLUE }
        } else if skill && p.1 >= 10 {
            Color::srgba(0.75, 0.55, 1.0, 0.18)
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.15)
        };
    }
    for (p, mut bg, mut n) in &mut plus_btns {
        let lvl = run.levels[p.0];
        let maxed = lvl >= UPGRADES[p.0].max;
        n.display = if maxed { Display::None } else { Display::Flex };
        let cost = upgrade_cost(p.0, lvl);
        bg.0 = if run.skill_points >= cost { if cost > 1 { Color::srgb(0.75, 0.55, 1.0) } else { SP_BLUE } } else { Color::srgba(1.0, 1.0, 1.0, 0.12) };
    }
    // badge label + colour per row
    let hub = run.hub_due();
    let badge = |i: usize| -> (String, Color, Color) {
        let green = Color::srgb(0.35, 0.85, 0.45);
        if !hub && cash_row(&run, i) && !(i < NUM_UPGRADES && run.levels[i] >= UPGRADES[i].max) {
            return ("AT HUB".into(), Color::srgba(1.0, 1.0, 1.0, 0.35), Color::srgba(1.0, 1.0, 1.0, 0.05));
        }
        if (ROW_BET0..ROW_NEXT).contains(&i) {
            let b = i - ROW_BET0;
            let odds = run.bet_odds()[b];
            let s = if run.bets[b] > 0 { format!("${} AT {odds}/1", run.bets[b]) } else { format!("{odds}/1") };
            return (s, ACCENT, Color::srgba(1.0, 0.79, 0.24, 0.15));
        }
        if i >= ROW_GEAR0 && i < ROW_BET0 {
            let g = i - ROW_GEAR0;
            let d = &GEAR[g];
            return if !run.owned[g] {
                (format!("${}", d.price), if run.money >= d.price { ACCENT } else { Color::srgba(1.0, 0.4, 0.35, 1.0) }, Color::srgba(1.0, 0.79, 0.24, 0.15))
            } else if d.weapon.is_some_and(|w| w == run.weapon) {
                ("EQUIPPED".into(), green, Color::srgba(0.35, 0.85, 0.45, 0.18))
            } else if d.weapon.is_some() {
                ("EQUIP".into(), Color::WHITE, Color::srgba(1.0, 1.0, 1.0, 0.12))
            } else {
                ("OWNED".into(), green, Color::srgba(0.35, 0.85, 0.45, 0.18))
            };
        }
        if i < NUM_UPGRADES {
            let d = &UPGRADES[i];
            let lvl = run.levels[i];
            if lvl >= d.max {
                return ("MAX".into(), MUTED, Color::srgba(1.0, 1.0, 1.0, 0.08));
            }
            return match d.currency {
                Currency::Skill => {
                    let c = upgrade_cost(i, lvl);
                    (format!("{c} SP"), if run.skill_points >= c { SP_BLUE } else { Color::srgba(0.42, 0.72, 1.0, 0.45) }, Color::srgba(0.42, 0.72, 1.0, 0.15))
                }
                Currency::Money => {
                    let c = upgrade_cost(i, lvl);
                    (format!("${c}"), if run.money >= c { ACCENT } else { Color::srgba(1.0, 0.4, 0.35, 1.0) }, Color::srgba(1.0, 0.79, 0.24, 0.15))
                }
            };
        }
        (String::new(), Color::WHITE, Color::NONE)
    };
    for (b, mut bg) in &mut badges {
        bg.0 = badge(b.0).2;
    }
    for (b, mut t, mut c) in &mut badge_texts {
        let (s, col, _) = badge(b.0);
        t.0 = s;
        c.0 = col;
    }
    let (title, desc) = match cur {
        i if i < NUM_UPGRADES => (UPGRADES[i].name.to_string(), UPGRADES[i].desc.to_string()),
        i if (ROW_BET0..ROW_NEXT).contains(&i) => (
            BET_NAMES[i - ROW_BET0].to_string(),
            "$50 a click, on the next race. Other prices: Political Pete 2/1, Abraham Lincoln 3/1, the rest 12/1.".to_string(),
        ),
        i if (ROW_GEAR0..ROW_BET0).contains(&i) => (GEAR[i - ROW_GEAR0].name.to_string(), GEAR[i - ROW_GEAR0].desc.to_string()),
        _ => ("Next Race".to_string(), "Onward. The horse is ready. Mostly.".to_string()),
    };
    let desc = if !hub && cash_row(&run, cur) { format!("{desc}  {}", hub_msg(&run)) } else { desc };
    let st = run.player_stats();
    let footer = format!(
        "IN HAND: {}   \u{2022}   STRIKES {}/{}",
        WEAPON_NAMES[run.weapon as usize % WEAPON_NAMES.len()].to_uppercase(),
        run.strikes,
        MAX_STRIKES
    );
    let mode = run.mode(net.active());
    let place = if mode == GameMode::Deathmatch { "THE DUST BOWL".to_string() } else { map_for(run.track).name.to_uppercase() };
    let what = match mode {
        GameMode::Race => "RACE",
        GameMode::Eliminator => "ELIMINATOR",
        GameMode::Deathmatch => "DEATHMATCH",
        GameMode::Chariot => "CHARIOT RACE",
    };
    let next_label = format!("{place}  \u{2022}  {what}  \u{2022}  {} OF {}", run.race_index + 1, RACES_PER_RUN);
    // BUY button: say what it'll do for the selected row; hidden when there's nothing to do.
    let (label, show_btn) = if cur == ROW_NEXT {
        (String::new(), false)
    } else if cur < NUM_UPGRADES && run.levels[cur] >= UPGRADES[cur].max {
        (String::new(), false)
    } else if !hub && cash_row(&run, cur) {
        (String::new(), false)
    } else if (ROW_BET0..ROW_NEXT).contains(&cur) {
        ("BET  $50".to_string(), true)
    } else if (ROW_GEAR0..ROW_BET0).contains(&cur) && run.owned[cur - ROW_GEAR0] {
        let d = &GEAR[cur - ROW_GEAR0];
        match d.weapon {
            Some(w) if w == run.weapon => ("UNEQUIP".to_string(), true),
            Some(_) => ("EQUIP".to_string(), true),
            None => (String::new(), false),
        }
    } else {
        (format!("BUY  {}", badge(cur).0), true)
    };
    for (mut t, money, sp, ti, de, to, he, nx, bl) in &mut labels {
        let s = if money {
            format!("${}", run.money)
        } else if sp {
            format!("{}", run.skill_points)
        } else if ti {
            title.clone()
        } else if de {
            desc.clone()
        } else if to {
            sel.msg.clone()
        } else if he {
            footer.clone()
        } else if nx {
            next_label.clone()
        } else if bl {
            label.clone()
        } else {
            continue;
        };
        t.0 = s;
    }    for mut n in &mut buy_btn {
        n.display = if show_btn { Display::Flex } else { Display::None };
    }
    // Rider visibly slims down after a diet purchase.
    for e in &show {
        commands.entity(e).despawn();
    }
    spawn_show_horse(&mut commands, &ma, &mut mats, run.breed, &run.look, DespawnOnExit(GameState::Shop), spur_size(&st));
}

// ============================================================ rider customisation

const LOOK_PHRASE: usize = LOOK_ROWS.len();
const LOOK_RANDOM: usize = LOOK_ROWS.len() + 1;
const LOOK_DONE: usize = LOOK_ROWS.len() + 2;

fn setup_rider(mut commands: Commands, mut sel: ResMut<MenuSel>, mut cam: Query<&mut Transform, With<MainCamera>>) {
    for mut c in &mut cam {
        *c = Transform::from_xyz(1.2, 3.3, 6.2).looking_at(Vec3::new(1.2, 2.6, 0.0), Vec3::Y);
    }
    sel.idx = 0;
    sel.dirty = true;
    commands
        .spawn((panel(), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)), DespawnOnExit(GameState::Rider)))
        .with_children(|p| {
            p.spawn(txt("YOUR COWBOY", 64.0, GOLD));
            p.spawn(txt("Dress for the job you want (racing a horse while armed).", 18.0, FG));
            p.spawn(Node { height: Val::Px(10.0), ..default() });
            for i in 0..=LOOK_DONE {
                p.spawn((button(), button_node(), BackgroundColor(BG), LookRow(i))).with_children(|b| {
                    b.spawn((txt("", 22.0, FG), ShopRowText(i)));
                });
            }
            p.spawn((
                txt("W/S select   A/D or arrows change   click to cycle   ENTER on DONE (or ESC)", 15.0, Color::srgba(1.0, 1.0, 1.0, 0.7)),
                Node { margin: UiRect::top(Val::Px(10.0)), ..default() },
            ));
            p.spawn(txt("Your look is saved, and other riders see it online. Shout your catchphrase in a race with T.", 15.0, Color::srgba(1.0, 1.0, 1.0, 0.7)));
        });
}

#[allow(clippy::too_many_arguments)]
fn rider_input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    mut cp: ResMut<Catchphrase>,
    mut sel: ResMut<MenuSel>,
    rows: Query<(&Interaction, &LookRow), Changed<Interaction>>,
    mut run: ResMut<Run>,
    mut next: ResMut<NextState<GameState>>,
    time: Res<Time>,
    mut demo_t: Local<f32>,
) {
    // Typing the catchphrase: every key goes into the text until ENTER (save + speak) or ESC (cancel).
    if cp.editing {
        for ev in typed.read() {
            if !ev.state.is_pressed() {
                continue;
            }
            match &ev.logical_key {
                Key::Enter => {
                    cp.commit();
                    break;
                }
                Key::Backspace => {
                    cp.draft.pop();
                }
                Key::Space => {
                    if cp.draft.chars().count() < catchphrase::MAX_LEN {
                        cp.draft.push(' ');
                    }
                }
                Key::Character(t) => {
                    for ch in t.chars().filter(|c| !c.is_control()) {
                        if cp.draft.chars().count() < catchphrase::MAX_LEN {
                            cp.draft.push(ch);
                        }
                    }
                }
                _ => {}
            }
        }
        // clicking another row also finishes the edit
        if rows.iter().any(|(i, r)| *i == Interaction::Pressed && r.0 != LOOK_PHRASE) {
            cp.commit();
        }
        return;
    }
    typed.clear();
    // Debug: HORSE_RIDER_DEMO cycles random looks (without saving) for screenshots.
    if std::env::var("HORSE_RIDER_DEMO").is_ok() {
        *demo_t += time.delta_secs();
        if *demo_t > 2.0 {
            *demo_t = 0.0;
            run.look = RiderLook::random(&mut rand::thread_rng());
            // ("all": one of everything, in turn)
            if std::env::var("HORSE_RIDER_DEMO").as_deref() == Ok("all") {
                let n = (time.elapsed_secs() / 2.0) as u8;
                run.look = RiderLook { hat: 5 + n % 11, face: n % 8, back: n % 7, head: [0, 0, 1, 2, 3][n as usize % 5], stache: n % 8, ..run.look }.sanitized();
            }
            // ("outfits": the whole-body ones, in turn)
            if std::env::var("HORSE_RIDER_DEMO").as_deref() == Ok("outfits") {
                run.look.body = 2 + ((time.elapsed_secs() / 2.0) as u8) % 2;
            }
            sel.dirty = true;
        }
        return;
    }
    let n = LOOK_DONE + 1;
    if keys.any_just_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
        sel.idx = (sel.idx + 1) % n;
        sel.dirty = true;
    }
    if keys.any_just_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
        sel.idx = (sel.idx + n - 1) % n;
        sel.dirty = true;
    }
    let mut step: i32 = 0;
    if keys.any_just_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        step = 1;
    }
    if keys.any_just_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        step = -1;
    }
    let mut activate = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]);
    for (i, r) in &rows {
        if *i == Interaction::Pressed {
            sel.idx = r.0;
            sel.dirty = true;
            activate = true;
        }
    }
    let i = sel.idx;
    if i < LOOK_ROWS.len() {
        if activate && step == 0 {
            step = 1;
        }
        if step != 0 {
            let count = LOOK_ROWS[i].1 as i32;
            let v = (run.look.get(i) as i32 + step).rem_euclid(count);
            run.look.set(i, v as u8);
            run.look.save();
            sel.dirty = true;
        }
    } else if i == LOOK_PHRASE {
        if activate {
            cp.start_edit();
        } else if step != 0 {
            // A/D on the row: hear it again
            cp.play(&mut commands);
        }
    } else if activate && i == LOOK_RANDOM {
        run.look = RiderLook { coat: run.look.coat, ..RiderLook::random(&mut rand::thread_rng()) };
        run.look.save();
        sel.dirty = true;
    } else if activate && i == LOOK_DONE {
        next.set(GameState::BreedSelect);
    }
}

fn phrase_row(cp: &Catchphrase, cursor: bool) -> String {
    if cp.editing {
        let c = if cursor { "|" } else { " " };
        return format!("TYPE IT:  {}{c}     (ENTER save, ESC cancel)", cp.draft);
    }
    let shown: String = if cp.text.chars().count() > 34 { format!("{}...", cp.text.chars().take(34).collect::<String>()) } else { cp.text.clone() };
    let status = if cp.busy {
        "  (recording...)".to_string()
    } else if let Some(e) = &cp.error {
        format!("  ({e})")
    } else if cp.clip.is_some() {
        "  [A/D: hear it]".to_string()
    } else {
        String::new()
    };
    if shown.is_empty() {
        "CATCHPHRASE                  <  click or ENTER to type one  >".to_string()
    } else {
        format!("CATCHPHRASE   \"{shown}\"{status}")
    }
}

#[allow(clippy::too_many_arguments)]
fn rider_refresh(
    mut commands: Commands,
    mut sel: ResMut<MenuSel>,
    run: Res<Run>,
    ma: Res<ModelAssets>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    show: Query<Entity, With<ShowHorse>>,
    mut buttons: Query<(&LookRow, &mut BackgroundColor)>,
    mut rows: Query<(&ShopRowText, &mut Text, &mut TextColor)>,
    cp: Res<Catchphrase>,
    time: Res<Time>,
    mut blink: Local<bool>,
) {
    // the edit cursor blinks
    let b = cp.editing && (time.elapsed_secs() * 2.0) as u32 % 2 == 0;
    if b != *blink {
        *blink = b;
        sel.dirty = true;
    }
    let mut phrase_only = false;
    if cp.is_changed() && !sel.dirty {
        sel.dirty = true;
        phrase_only = true;
    }
    if !sel.dirty {
        return;
    }
    if cp.editing || phrase_only {
        // just the catchphrase row changed: don't rebuild the show horse
        sel.dirty = false;
        for (r, mut t, mut c) in &mut rows {
            if r.0 == LOOK_PHRASE {
                c.0 = if r.0 == sel.idx { SEL_FG } else { FG };
                t.0 = phrase_row(&cp, *blink);
            }
        }
        for (bt, mut bg) in &mut buttons {
            bg.0 = if bt.0 == sel.idx { SEL_BG } else { BG };
        }
        return;
    }
    sel.dirty = false;
    for (b, mut bg) in &mut buttons {
        bg.0 = if b.0 == sel.idx { SEL_BG } else { BG };
    }
    for (r, mut t, mut c) in &mut rows {
        c.0 = if r.0 == sel.idx { SEL_FG } else { FG };
        t.0 = match r.0 {
            LOOK_PHRASE => phrase_row(&cp, false),
            LOOK_RANDOM => "~ RANDOMISE ~".to_string(),
            LOOK_DONE => ">> DONE".to_string(),
            i => format!("{:<28} <  {}  >", LOOK_ROWS[i].0, run.look.value_name(i)),
        };
    }
    for e in &show {
        commands.entity(e).despawn();
    }
    spawn_show_horse(&mut commands, &ma, &mut mats, run.breed, &run.look, DespawnOnExit(GameState::Rider), spur_size(&run.player_stats()));
}
// ============================================================ the fork in the road

/// Seconds the riders get to vote online.
const VOTE_SECS: f32 = 20.0;
/// How long the wheel spins before it lands on the picked road.
const SPIN_SECS: f32 = 2.4;

#[derive(Component)]
struct RouteCard(usize);

#[derive(Component)]
struct RouteVoters(usize);

#[derive(Component)]
struct RouteFooter;

#[derive(Component)]
struct RouteTitle;

/// Screen state: the highlighted card and the reveal animation.
#[derive(Resource, Default)]
struct RouteUi {
    cursor: usize,
    /// Seconds since the pick came in.
    reveal: f32,
    built_for: usize,
    built_n: usize,
}

fn event_blurb(m: GameMode) -> (&'static str, &'static str) {
    match m {
        GameMode::Race => ("RACE", "A plain race. First past the post takes it."),
        GameMode::Eliminator => ("ELIMINATOR", "Every 12 seconds, whoever is last is knocked out."),
        GameMode::Chariot => ("CHARIOT RACE", "Everyone pulls a chariot. Whips for spurs, rockets for carrots."),
        GameMode::Deathmatch => ("DEATHMATCH", "Chariots and guns in the arena. Last one standing wins."),
    }
}

fn setup_route(mut commands: Commands, run: Res<Run>, net: Res<Net>, mut vote: ResMut<crate::net::RouteVote>, mut ui: ResMut<RouteUi>) {
    *ui = RouteUi { built_for: usize::MAX, ..default() };
    if !net.is_client() {
        let mut rng = rand::thread_rng();
        *vote = crate::net::RouteVote { race_index: run.race_index, options: run.route_options(&mut rng), send_opts: net.is_host(), ..default() };
        // one road (the finale): nothing to vote on
        if vote.options.len() == 1 {
            vote.roll(&mut rng);
        }
    } else if vote.race_index != run.race_index {
        // the host hasn't posted this fork yet
        *vote = crate::net::RouteVote { race_index: run.race_index, ..default() };
    }
    commands.spawn((menu_panel(1560.0), DespawnOnExit(GameState::Route), RouteRoot));
}

#[derive(Component)]
struct RouteRoot;

/// (Re)builds the cards once the roads are known.
fn build_route(
    mut commands: Commands,
    fonts: Res<MenuFonts>,
    run: Res<Run>,
    vote: Res<crate::net::RouteVote>,
    mut ui: ResMut<RouteUi>,
    root: Query<Entity, With<RouteRoot>>,
) {
    let n = vote.options.len();
    if ui.built_for == vote.race_index && ui.built_n == n {
        return;
    }
    let Ok(root) = root.single() else { return };
    ui.built_for = vote.race_index;
    ui.built_n = n;
    ui.cursor = ui.cursor.min(n.saturating_sub(1));
    let f = &*fonts;
    commands.entity(root).despawn_children();
    let w = run.world();
    let hub = run.hub_due();
    commands.entity(root).with_children(|p| {
        shadow_title(p, &f.western, if n == 1 { "THE ROAD TO THE FINALE" } else { "A FORK IN THE ROAD" }, 56.0, ACCENT);
        let mut sub = format!("WORLD {}: {}  \u{2022}  RACE {} OF {}", w + 1, WORLD_NAMES[w].to_uppercase(), run.race_index + 1, RACES_PER_RUN);
        if hub {
            sub += "  \u{2022}  TRADING POST AHEAD: SPEND YOUR CASH";
        }
        p.spawn((ft(&f.display, sub, 22.0, MUTED), RouteTitle));
        p.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(28.0), margin: UiRect::top(Val::Px(26.0)), ..default() }).with_children(|row| {
            for (k, o) in vote.options.iter().enumerate() {
                let (ev, blurb) = event_blurb(o.mode);
                let dm = o.mode == GameMode::Deathmatch;
                let map = if dm { arena_map() } else { map_for(o.map as usize) };
                row.spawn((
                    button(),
                    Node { flex_direction: FlexDirection::Column, width: Val::Px(520.0), padding: UiRect::all(Val::Px(18.0)), row_gap: Val::Px(8.0), border: UiRect::all(Val::Px(3.0)), border_radius: BorderRadius::all(Val::Px(10.0)), ..default() },
                    BackgroundColor(CARD),
                    BorderColor::all(LINE),
                    RouteCard(k),
                ))
                .with_children(|c| {
                    c.spawn(ft(&f.display, if n == 1 { "THE ONLY WAY ON".to_string() } else { format!("ROAD {}", ["A", "B", "C"][k.min(2)]) }, 20.0, ACCENT));
                    c.spawn(ft(&f.western, o.place().to_uppercase(), 32.0, Color::WHITE));
                    // the course, drawn from its outline, on its own sky and grass
                    c.spawn((
                        Node { width: Val::Px(480.0), height: Val::Px(210.0), border_radius: BorderRadius::all(Val::Px(6.0)), ..default() },
                        BackgroundGradient(vec![Gradient::Linear(LinearGradient::new(
                            std::f32::consts::PI,
                            vec![ColorStop::new(map.sky, Val::Percent(0.0)), ColorStop::new(map.ground, Val::Percent(100.0))],
                        ))]),
                    ))
                    .with_children(|m| {
                        let pts: Vec<Vec2> = if dm {
                            (0..64).map(|i| Vec2::from_angle(i as f32 / 64.0 * std::f32::consts::TAU) * 100.0).collect()
                        } else {
                            map.poly.iter().map(|q| Vec2::new(q[0], q[1])).collect()
                        };
                        let (lo, hi) = pts.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)));
                        let span = (hi - lo).max(Vec2::splat(1.0));
                        let s = (440.0 / span.x).min(170.0 / span.y);
                        let off = Vec2::new(240.0, 105.0) - (lo + span * 0.5) * s;
                        let np = pts.len();
                        for i in 0..np {
                            let (a, b) = (pts[i], pts[(i + 1) % np]);
                            let steps = ((b - a).length() * s / 6.0).ceil().max(1.0) as usize;
                            for j in 0..steps {
                                let q = a.lerp(b, j as f32 / steps as f32) * s + off;
                                let start = i == 0 && j == 0;
                                let d = if start { 12.0 } else { 6.0 };
                                m.spawn((
                                    Node { position_type: PositionType::Absolute, left: Val::Px(q.x - d * 0.5), top: Val::Px(210.0 - q.y - d * 0.5), width: Val::Px(d), height: Val::Px(d), border_radius: BorderRadius::all(Val::Px(d)), ..default() },
                                    BackgroundColor(if start { ACCENT } else { map.dirt.lighter(0.15) }),
                                ));
                            }
                        }
                    });
                    c.spawn(ft(&f.display, ev, 30.0, if dm { Color::srgb(1.0, 0.45, 0.35) } else { SP_BLUE }));
                    c.spawn(ft(&f.display, blurb, 20.0, MUTED));
                    c.spawn((ft(&f.display, "", 20.0, Color::WHITE), RouteVoters(k)));
                });
            }
        });
        p.spawn(Node { flex_grow: 1.0, ..default() });
        p.spawn((ft(&f.display, "", 24.0, Color::WHITE), RouteFooter));
    });
}

#[allow(clippy::too_many_arguments)]
fn route_tick(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    cards: Query<(&Interaction, &RouteCard), Changed<Interaction>>,
    mut run: ResMut<Run>,
    net: Res<Net>,
    mut vote: ResMut<crate::net::RouteVote>,
    mut ui: ResMut<RouteUi>,
    mut next: ResMut<NextState<GameState>>,
    mut sel: ResMut<MenuSel>,
) {
    let n = vote.options.len();
    if n == 0 {
        return;
    }
    let me = net.local_slot();
    let mut choose = None;
    if vote.picked.is_none() {
        let hit = |a, b| keys.any_just_pressed([a, b]) as i32;
        let dx = hit(KeyCode::KeyD, KeyCode::ArrowRight) - hit(KeyCode::KeyA, KeyCode::ArrowLeft);
        if dx != 0 {
            ui.cursor = (ui.cursor as i32 + dx).rem_euclid(n as i32) as usize;
        }
        if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]) {
            choose = Some(ui.cursor);
        }
        for (i, c) in &cards {
            match i {
                Interaction::Pressed => choose = Some(c.0),
                Interaction::Hovered => ui.cursor = c.0,
                _ => {}
            }
        }
    }
    if let Some(k) = choose {
        ui.cursor = k;
        vote.cast(me, k as u8);
        if net.is_client() {
            vote.send_votes = false;
            vote.out_vote = Some(k as u8);
        }
    }
    // the host (or the offline game) rolls the road once everybody has voted, or time is up
    if !net.is_client() && vote.picked.is_none() {
        vote.clock += time.delta_secs();
        let everyone = if net.active() { net.players.iter().all(|p| vote.votes.iter().any(|v| v.0 == p.slot)) } else { !vote.votes.is_empty() };
        if everyone || vote.clock >= VOTE_SECS {
            let k = vote.roll(&mut rand::thread_rng());
            println!("[horse] route: picked {} ({:?}) from {:?} votes={:?}", vote.options[k as usize].place(), vote.options[k as usize].mode, vote.options.iter().map(|o| o.place()).collect::<Vec<_>>(), vote.votes);
        }
    }
    if let Some(k) = vote.picked {
        ui.reveal += time.delta_secs();
        // solo picks don't need the wheel
        let spin = if net.active() && n > 1 { SPIN_SECS } else { 0.0 };
        if ui.reveal >= spin + 1.4 {
            let o = vote.options[k as usize];
            run.take_route(o);
            sel.idx = 0;
            next.set(GameState::Shop);
        }
    }
}

fn route_refresh(
    net: Res<Net>,
    vote: Res<crate::net::RouteVote>,
    ui: Res<RouteUi>,
    mut cards: Query<(&RouteCard, &mut BackgroundColor, &mut BorderColor)>,
    mut texts: Query<(&mut Text, Option<&RouteVoters>, Has<RouteFooter>), Without<RouteTitle>>,
) {
    let n = vote.options.len();
    let name = |slot: u8| -> String {
        if !net.active() {
            return "YOU".into();
        }
        net.players.iter().find(|p| p.slot == slot).map(|p| p.name.clone()).unwrap_or_else(|| format!("Rider {}", slot + 1))
    };
    let votes_for = |k: usize| vote.votes.iter().filter(|v| v.1 as usize == k).count();
    let total = vote.votes.len();
    let spin = if net.active() && n > 1 { SPIN_SECS } else { 0.0 };
    // the wheel: the highlight runs over the roads, slowing down, and stops on the pick
    let lit = match vote.picked {
        Some(k) if ui.reveal < spin => {
            let t = ui.reveal / spin;
            // hops still to go: fast at first, then slowing to a stop on the pick
            let left = (14.0 * (1.0 - t).powi(2)).round() as usize;
            (k as usize + left) % n
        }
        Some(k) => k as usize,
        None => ui.cursor,
    };
    let landed = vote.picked.is_some() && ui.reveal >= spin;
    for (c, mut bg, mut bc) in &mut cards {
        let on = c.0 == lit;
        let mine = vote.votes.iter().any(|v| v.0 == net.local_slot() && v.1 as usize == c.0);
        bg.0 = if on && landed { Color::srgba(1.0, 0.78, 0.22, 0.32) } else if on { CARD_SEL } else { CARD };
        *bc = BorderColor::all(if on { ACCENT } else if mine { SP_BLUE } else { LINE });
    }
    for (mut t, voters, footer) in &mut texts {
        let s = if let Some(v) = voters {
            let who: Vec<String> = vote.votes.iter().filter(|x| x.1 as usize == v.0).map(|x| name(x.0)).collect();
            if who.is_empty() {
                if n > 1 && net.active() { "No votes yet".to_string() } else { String::new() }
            } else if net.active() {
                format!("VOTES: {}  ({}%)", who.join(", "), votes_for(v.0) * 100 / total.max(1))
            } else {
                "YOUR PICK".to_string()
            }
        } else if footer {
            match vote.picked {
                Some(k) if landed => {
                    let o = vote.options[k as usize];
                    if n == 1 {
                        format!("Next stop: {}.", o.place())
                    } else if net.active() {
                        format!("THE DICE HAVE SPOKEN: {} ({} of {} votes).", o.place().to_uppercase(), votes_for(k as usize), total)
                    } else {
                        format!("Onward to {}.", o.place())
                    }
                }
                Some(_) => "Rolling the dice...".to_string(),
                None if net.active() => {
                    let left = (VOTE_SECS - vote.clock).max(0.0).ceil();
                    let clock = if net.is_host() { format!("Voting closes in {left:.0}s.  ") } else { String::new() };
                    format!("{clock}A/D or click to vote.  The road is picked at random, weighted by the votes.")
                }
                None => "A/D to choose, ENTER to take the road.".to_string(),
            }
        } else {
            continue;
        };
        if t.0 != s {
            t.0 = s;
        }
    }
}
