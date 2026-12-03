//! In-race HUD: place, lap, bars, speed, callouts, feed, fart-blindness overlay.

use bevy::prelude::*;

use crate::data::*;
use crate::icons::{icon, IconSpot};
use crate::race::*;
use crate::{GameState, MainCamera};
use bevy::post_process::dof::{DepthOfField, DepthOfFieldMode};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_fonts)
            .add_systems(OnEnter(GameState::Race), (spawn_hud, spawn_points))
            .add_systems(Update, (update_hud, (update_spurs, shouts), update_points, (hud_widgets, elim_banner, bag_slot), crosshair, flies_blur, minimap).run_if(in_state(GameState::Race)))
            .add_systems(OnExit(GameState::Race), clear_blur);
    }
}

#[derive(Component, Clone, Copy, PartialEq)]
enum HudText {
    PlaceNum,
    PlaceSuffix,
    StandHead,
    Lap,
    Time,
    Speed,
    BoostTag,
    ItemName,
    Callout,
    Feed,
    StandNum(usize),
    StandName(usize),
    ChipTime(Chip),
}

/// Drop-shadow copy of a HudText (same text, fixed dark colour).
#[derive(Component)]
struct Shadow;

#[derive(Component, Clone, Copy, PartialEq)]
enum BarFill {
    Health,
    Energy,
    /// Nerves: fills up near tumbleweeds and snakes; full = the horse goes haywire.
    Fear,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Chip {
    Buffalo,
    Kick,
    Pistol,
}

#[derive(Component)]
struct ChipFill(Chip);

#[derive(Component)]
struct ChipFrame(Chip);

#[derive(Component)]
struct StandRow(usize);

#[derive(Component)]
struct StandBadge(usize);

#[derive(Component)]
struct StandGap;

#[derive(Component)]
struct TachSeg(usize);

#[derive(Component)]
struct ItemFrame;

#[derive(Component)]
struct HintText;

#[derive(Component)]
struct BlindOverlay;

#[derive(Component)]
struct BlindText;

#[derive(Component)]
struct Crosshair;

#[derive(Component)]
struct CrosshairText;

#[derive(Component)]
struct CrosshairDot;

/// Minimap panel: filled in once the track exists (it's inserted by the race setup, after the HUD spawns).
#[derive(Component)]
struct MiniMap {
    built: bool,
    /// pixels per metre, and the world point at the panel's top-left
    scale: f32,
    origin: Vec2,
}

/// A horse's dot on the minimap.
#[derive(Component)]
struct MiniDot(Entity);

/// Minimap size in pixels (square), and its inner padding.
const MM: f32 = 230.0;
const MM_PAD: f32 = 10.0;

#[derive(Resource)]
struct HudFonts {
    display: Handle<Font>,
    western: Handle<Font>,
}

const XH: f32 = 54.0;
const TACH: usize = 26;
/// Share of the tachometer that is your horse's own top speed (the rest is boost headroom).
const TACH_TOP_FRAC: f32 = 0.45;
const GOLD: Color = Color::srgb(1.0, 0.8, 0.22);
const PANEL: Color = Color::srgba(0.03, 0.03, 0.05, 0.62);
const PANEL_ME: Color = Color::srgba(0.45, 0.32, 0.05, 0.8);

fn load_fonts(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(HudFonts {
        display: server.load("fonts/BebasNeue-Regular.ttf"),
        western: server.load("fonts/Rye-Regular.ttf"),
    });
}

fn tx(font: &Handle<Font>, s: &str, size: f32, c: Color) -> (Text, TextFont, TextColor) {
    (Text::new(s), TextFont { font: font.into(), font_size: FontSize::Px(size), ..default() }, TextColor(c))
}

/// Text with a soft drop shadow: a dark copy offset behind the real one. Both carry `kind`.
fn shadowed(p: &mut ChildSpawnerCommands, font: &Handle<Font>, kind: HudText, s: &str, size: f32, c: Color, justify: Justify) {
    let off = (size * 0.045).clamp(1.5, 5.0);
    // max_width lets long text wrap inside its column; the shadow copies the text's width so it wraps the same way.
    p.spawn(Node { max_width: Val::Percent(100.0), ..default() }).with_children(|w| {
        w.spawn((
            tx(font, s, size, Color::srgba(0.0, 0.0, 0.0, 0.65)),
            TextLayout::justify(justify),
            Node { position_type: PositionType::Absolute, left: Val::Px(off), top: Val::Px(off), width: Val::Percent(100.0), ..default() },
            kind,
            Shadow,
        ));
        w.spawn((tx(font, s, size, c), TextLayout::justify(justify), kind));
    });
}

fn spawn_hud(mut commands: Commands, fonts: Res<HudFonts>, icons: Res<crate::icons::Icons>, run: Res<Run>, net: Res<crate::net::Net>) {
    let chariot = run.mode(net.active()).chariots();
    let d = &fonts.display;
    let w = &fonts.western;
    // Fart blindness overlay (behind everything else)
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            // Edge vignette (set in update_hud): the fart cloud closes in from the sides, the track ahead stays readable.
            bevy::ui::BackgroundGradient(vec![]),
            BlindOverlay,
            GlobalZIndex(-1),
            DespawnOnExit(GameState::Race),
        ))
        .with_children(|p| {
            p.spawn((tx(d, "", 72.0, Color::srgba(0.1, 0.25, 0.0, 0.0)), BlindText));
        });

    // Pistol crosshair: a ring that snaps onto whoever the flintlock would hit.
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, width: Val::Px(XH), height: Val::Px(XH), border: UiRect::all(Val::Px(3.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Percent(50.0)), ..default() },
            BorderColor::all(Color::WHITE),
            Visibility::Hidden,
            Crosshair,
            DespawnOnExit(GameState::Race),
        ))
        .with_children(|c| {
            c.spawn((Node { width: Val::Px(6.0), height: Val::Px(6.0), border_radius: BorderRadius::all(Val::Percent(50.0)), ..default() }, BackgroundColor(Color::WHITE), CrosshairDot));
            c.spawn(Node { position_type: PositionType::Absolute, bottom: Val::Percent(110.0), width: Val::Px(240.0), justify_content: JustifyContent::Center, ..default() })
                .with_children(|t| {
                    t.spawn((tx(d, "", 20.0, Color::WHITE), TextLayout::justify(Justify::Center), CrosshairText));
                });
        });

    commands
        .spawn((Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, DespawnOnExit(GameState::Race)))
        .with_children(|root| {
            // ---------------- top-left: POSITION / lap / time
            root.spawn(Node { position_type: PositionType::Absolute, left: Val::Px(34.0), top: Val::Px(18.0), flex_direction: FlexDirection::Column, ..default() })
                .with_children(|c| {
                    c.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexStart, ..default() }).with_children(|r| {
                        shadowed(r, d, HudText::PlaceNum, "6", 150.0, Color::WHITE, Justify::Left);
                        r.spawn(Node { flex_direction: FlexDirection::Column, margin: UiRect { left: Val::Px(4.0), top: Val::Px(22.0), ..default() }, ..default() }).with_children(|r| {
                            shadowed(r, d, HudText::PlaceSuffix, "TH", 54.0, Color::WHITE, Justify::Left);
                            shadowed(r, d, HudText::Time, &format!("/ {NUM_RACERS}"), 30.0, Color::srgba(1.0, 1.0, 1.0, 0.6), Justify::Left);
                        });
                    });
                    c.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(12.0), margin: UiRect::top(Val::Px(-14.0)), ..default() }).with_children(|r| {
                        r.spawn((Node { width: Val::Px(5.0), height: Val::Px(54.0), ..default() }, BackgroundColor(GOLD)));
                        r.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|r| {
                            shadowed(r, d, HudText::Lap, "LAP 1/3", 36.0, Color::WHITE, Justify::Left);
                            r.spawn((tx(d, "0:00.0", 24.0, Color::srgba(1.0, 1.0, 1.0, 0.75)), HudText::Time));
                        });
                    });
                });

            // ---------------- top-right: minimap (track outline + every horse), standings below it
            root.spawn((
                Node { position_type: PositionType::Absolute, right: Val::Px(30.0), top: Val::Px(24.0), width: Val::Px(MM + 2.0 * MM_PAD), height: Val::Px(MM + 2.0 * MM_PAD), border_radius: BorderRadius::all(Val::Px(10.0)), ..default() },
                BackgroundColor(PANEL),
                MiniMap { built: false, scale: 1.0, origin: Vec2::ZERO },
            ));
            root.spawn(Node { position_type: PositionType::Absolute, right: Val::Px(222.0), top: Val::Px(24.0 + MM + 2.0 * MM_PAD + 14.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0), width: Val::Px(280.0), ..default() })
                .with_children(|c| {
                    c.spawn(Node { margin: UiRect::bottom(Val::Px(2.0)), ..default() }).with_children(|t| {
                        t.spawn((tx(w, "STANDINGS", 20.0, Color::srgba(1.0, 0.9, 0.6, 0.9)), HudText::StandHead));
                    });
                    for i in 0..4 {
                        if i == 3 {
                            c.spawn((Node { justify_content: JustifyContent::Center, height: Val::Px(16.0), ..default() }, StandGap)).with_children(|g| {
                                g.spawn(tx(d, "...", 22.0, Color::srgba(1.0, 1.0, 1.0, 0.6)));
                            });
                        }
                        c.spawn((
                            Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(12.0), height: Val::Px(42.0), padding: UiRect::right(Val::Px(14.0)), border: UiRect::left(Val::Px(4.0)), border_radius: BorderRadius::all(Val::Px(4.0)), ..default() },
                            BackgroundColor(PANEL),
                            BorderColor::all(Color::NONE),
                            StandRow(i),
                        ))
                        .with_children(|r| {
                            r.spawn((
                                Node { width: Val::Px(42.0), height: Val::Px(42.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Px(4.0)), ..default() },
                                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.15)),
                                StandBadge(i),
                            ))
                            .with_children(|b| {
                                b.spawn((tx(d, "1", 32.0, Color::srgb(0.08, 0.06, 0.02)), HudText::StandNum(i)));
                            });
                            r.spawn((tx(d, "", 28.0, Color::WHITE), HudText::StandName(i)));
                        });
                    }
                });

            // ---------------- left-middle: event feed
            root.spawn(Node { position_type: PositionType::Absolute, left: Val::Px(36.0), top: Val::Percent(38.5), max_width: Val::Px(440.0), ..default() })
                .with_children(|c| {
                    c.spawn((tx(d, "", 22.0, Color::srgba(1.0, 0.95, 0.85, 0.85)), HudText::Feed));
                });

            // ---------------- top-centre: elimination round banner (clock, are you in the cutoff)
            root.spawn((Node { position_type: PositionType::Absolute, left: Val::Percent(21.0), width: Val::Percent(56.0), top: Val::Px(14.0), justify_content: JustifyContent::Center, ..default() }, Visibility::Hidden, Elim::Root)).with_children(|c| {
                c.spawn((
                    Node { width: Val::Px(620.0), flex_direction: FlexDirection::Column, border: UiRect::all(Val::Px(3.0)), border_radius: BorderRadius::all(Val::Px(8.0)), overflow: Overflow::clip(), ..default() },
                    BackgroundColor(Color::srgba(0.03, 0.03, 0.05, 0.8)),
                    BorderColor::all(Color::WHITE),
                    Elim::Frame,
                ))
                .with_children(|b| {
                    b.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(18.0), padding: UiRect::axes(Val::Px(18.0), Val::Px(2.0)), ..default() }).with_children(|r| {
                        r.spawn((Node { width: Val::Px(84.0), justify_content: JustifyContent::Center, ..default() },)).with_children(|n| {
                            n.spawn((tx(d, "12", 84.0, Color::WHITE), Elim::Clock));
                        });
                        r.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|t| {
                            t.spawn((tx(d, "", 21.0, Color::srgba(1.0, 1.0, 1.0, 0.75)), Elim::Head));
                            t.spawn((tx(d, "", 38.0, Color::WHITE), Elim::Status));
                        });
                    });
                    b.spawn((Node { width: Val::Percent(100.0), height: Val::Px(7.0), ..default() }, BackgroundColor(Color::WHITE), Elim::Bar));
                });
            });

            // ---------------- centre: callout
            // centre column only: clear of the place/lap block (left) and the standings (right); long lines wrap
            root.spawn((Node { position_type: PositionType::Absolute, left: Val::Percent(21.0), width: Val::Percent(56.0), top: Val::Percent(20.0), justify_content: JustifyContent::Center, ..default() }, BelowBanner(20.0)))
                .with_children(|c| {
                    shadowed(c, d, HudText::Callout, "", 60.0, Color::WHITE, Justify::Center);
                });

            // what you just picked up, above the callout
            root.spawn((Node { position_type: PositionType::Absolute, left: Val::Percent(21.0), width: Val::Percent(56.0), top: Val::Percent(5.5), justify_content: JustifyContent::Center, ..default() }, BelowBanner(5.5)))
                .with_children(|c| {
                    c.spawn(icon(&icons, IconSpot::Got, 130.0));
                    if std::env::var("HORSE_ICONS").is_ok() {
                        c.spawn(icon(&icons, IconSpot::Sheet, 600.0));
                    }
                });

            // ---------------- bottom-left: status bars, ability chips, item
            root.spawn(Node { position_type: PositionType::Absolute, left: Val::Px(34.0), bottom: Val::Px(30.0), flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, column_gap: Val::Px(18.0), ..default() })
                .with_children(|c| {
                    // item slot
                    c.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(4.0), ..default() }).with_children(|it| {
                        it.spawn((
                            Node { width: Val::Px(118.0), height: Val::Px(118.0), border: UiRect::all(Val::Px(3.0)), flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, align_items: AlignItems::Center, padding: UiRect::all(Val::Px(6.0)), border_radius: BorderRadius::all(Val::Px(10.0)), ..default() },
                            BackgroundColor(PANEL),
                            BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.25)),
                            ItemFrame,
                        ))
                        .with_children(|b| {
                            b.spawn(icon(&icons, IconSpot::Slot, 86.0));
                            b.spawn((tx(d, "", 17.0, Color::WHITE), TextLayout::new(Justify::Center, LineBreak::NoWrap), HudText::ItemName));
                            // saddle bag: the second item, in its own slot (shown once you own bags)
                            b.spawn((
                                Node { position_type: PositionType::Absolute, left: Val::Px(-3.0), top: Val::Px(-92.0), width: Val::Px(74.0), height: Val::Px(82.0), border: UiRect::all(Val::Px(3.0)), flex_direction: FlexDirection::Column, justify_content: JustifyContent::FlexEnd, align_items: AlignItems::Center, border_radius: BorderRadius::all(Val::Px(10.0)), ..default() },
                                BackgroundColor(PANEL),
                                BorderColor::all(Color::srgb(0.62, 0.38, 0.18)),
                                Visibility::Hidden,
                                BagSlot,
                            ))
                            .with_children(|s| {
                                s.spawn(icon(&icons, IconSpot::Spare, 54.0));
                                s.spawn(tx(d, "BAG", 16.0, Color::srgba(1.0, 1.0, 1.0, 0.7)));
                            });
                        });
                        it.spawn(tx(d, "ITEM  [E]", 18.0, Color::srgba(1.0, 1.0, 1.0, 0.6)));
                    });
                    // bars + chips
                    c.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(7.0), ..default() }).with_children(|col| {
                        col.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(8.0), margin: UiRect::bottom(Val::Px(4.0)), ..default() }).with_children(|chips| {
                            for (chip, key, name) in [(Chip::Buffalo, "Q", "BUFFALO"), (Chip::Kick, "C", "MULE KICK"), (Chip::Pistol, "F", "PISTOL")] {
                                chips
                                    .spawn((
                                        Node { width: Val::Px(92.0), height: Val::Px(62.0), border: UiRect::all(Val::Px(2.0)), flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, align_items: AlignItems::Center, overflow: Overflow::clip(), border_radius: BorderRadius::all(Val::Px(8.0)), ..default() },
                                        BackgroundColor(PANEL),
                                        BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.2)),
                                        ChipFrame(chip),
                                    ))
                                    .with_children(|ch| {
                                        ch.spawn((
                                            Node { position_type: PositionType::Absolute, bottom: Val::Px(0.0), left: Val::Px(0.0), width: Val::Percent(100.0), height: Val::Percent(0.0), ..default() },
                                            BackgroundColor(Color::srgba(1.0, 0.8, 0.25, 0.28)),
                                            ChipFill(chip),
                                        ));
                                        ch.spawn(tx(d, key, 26.0, Color::WHITE));
                                        ch.spawn((tx(d, name, 15.0, Color::srgba(1.0, 1.0, 1.0, 0.75)), HudText::ChipTime(chip)));
                                    });
                            }
                        });
                    });
                });

            // ---------------- far right: health and carrot, big enough to read without looking
            root.spawn(Node { position_type: PositionType::Absolute, right: Val::Px(22.0), top: Val::Px(24.0 + MM + 2.0 * MM_PAD + 74.0), ..default() }).with_children(|c| {
                for (label, kind, col_b) in [("HEALTH", BarFill::Health, Color::srgb(1.0, 0.5, 0.4)), ("CARROT [SHIFT]", BarFill::Energy, Color::srgb(1.0, 0.8, 0.4))] {
                    c.spawn(Node { width: Val::Px(86.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(6.0), ..default() }).with_children(|m| {
                        m.spawn((
                            Node { width: Val::Px(46.0), height: Val::Px(232.0), border: UiRect::all(Val::Px(3.0)), padding: UiRect::all(Val::Px(3.0)), flex_direction: FlexDirection::ColumnReverse, border_radius: BorderRadius::all(Val::Px(12.0)), ..default() },
                            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.42)),
                            BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.45)),
                            MeterFrame(kind),
                        ))
                        .with_children(|b| {
                            b.spawn((Node { width: Val::Percent(100.0), height: Val::Percent(50.0), border: UiRect::top(Val::Px(4.0)), border_radius: BorderRadius::all(Val::Px(7.0)), ..default() }, BackgroundColor(Color::NONE), BorderColor::all(col_b), kind));
                        });
                        m.spawn((tx(d, label, 17.0, Color::WHITE), TextLayout::new(Justify::Center, bevy::text::LineBreak::NoWrap), TextShadow { offset: Vec2::splat(2.0), color: Color::srgba(0.0, 0.0, 0.0, 0.7) }));
                    });
                }
            });

            // and over the carrot, when it's ready: which button
            root.spawn(Node { position_type: PositionType::Absolute, right: Val::Px(18.0), top: Val::Px(24.0 + MM + 2.0 * MM_PAD + 10.0), ..default() }).with_children(|c| {
                shout(c, d, Shout::Carrot);
            });

            // ---------------- under your horse: spur charges
            root.spawn(Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), bottom: Val::Percent(11.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(2.0), ..default() }).with_children(|c| {
                c.spawn(Node { height: Val::Px(60.0), ..default() }).with_children(|c| shout(c, d, Shout::Spurs));
                c.spawn(Node { column_gap: Val::Px(14.0), ..default() }).with_children(|r| {
                    for i in 0..(run.player_stats().spur_max as usize).min(5) {
                        spur_icon(r, i);
                    }
                });
                c.spawn((tx(d, if chariot { "WHIP  [V]" } else { "SPURS  [V]" }, 24.0, Color::WHITE), TextShadow { offset: Vec2::splat(2.0), color: Color::srgba(0.0, 0.0, 0.0, 0.7) }));
            });

            // ---------------- bottom-right: tachometer + speed
            root.spawn(Node { position_type: PositionType::Absolute, right: Val::Px(36.0), bottom: Val::Px(26.0), flex_direction: FlexDirection::Column, align_items: AlignItems::FlexEnd, ..default() })
                .with_children(|c| {
                    shadowed(c, d, HudText::BoostTag, "", 30.0, GOLD, Justify::Right);
                    for (label, kind, col_a, col_b) in [
                        ("NERVES", BarFill::Fear, Color::srgb(0.55, 0.35, 0.9), Color::srgb(0.85, 0.55, 1.0)),
                    ] {
                        c.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(10.0), margin: UiRect::bottom(Val::Px(5.0)), ..default() }).with_children(|r| {
                            r.spawn(tx(d, label, 20.0, Color::srgba(1.0, 1.0, 1.0, 0.9)));
                            r.spawn((
                                Node { width: Val::Px(250.0), height: Val::Px(14.0), border: UiRect::all(Val::Px(1.0)), padding: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(7.0)), ..default() },
                                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
                                BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.18)),
                            ))
                            .with_children(|b| {
                                b.spawn((Node { width: Val::Percent(50.0), height: Val::Percent(100.0), border: UiRect::top(Val::Px(3.0)), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() }, BackgroundColor(col_a), BorderColor::all(col_b), kind));
                            });
                        });
                    }
                    c.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, column_gap: Val::Px(3.0), height: Val::Px(46.0), margin: UiRect::bottom(Val::Px(2.0)), ..default() }).with_children(|t| {
                        for i in 0..TACH {
                            let h = 10.0 + 36.0 * (i as f32 / (TACH - 1) as f32).powf(1.4);
                            t.spawn((Node { width: Val::Px(9.0), height: Val::Px(h), border_radius: BorderRadius::all(Val::Px(2.0)), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)), TachSeg(i)));
                        }
                    });
                    c.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, column_gap: Val::Px(8.0), ..default() }).with_children(|r| {
                        shadowed(r, d, HudText::Speed, "0", 120.0, Color::WHITE, Justify::Right);
                        r.spawn(Node { margin: UiRect::bottom(Val::Px(22.0)), ..default() }).with_children(|m| {
                            m.spawn(tx(d, "MPH", 34.0, Color::srgba(1.0, 1.0, 1.0, 0.7)));
                        });
                    });
                });

            // ---------------- bottom-centre: controls (fades once you're racing)
            root.spawn(Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), bottom: Val::Px(6.0), justify_content: JustifyContent::Center, ..default() })
                .with_children(|c| {
                    c.spawn((
                        tx(
                            d,
                            if chariot {
                                "W/S GALLOP/BRAKE   A/D STEER   CTRL/RMB DRIFT   SPACE JUMP   V WHIP   SHIFT CARROT + ROCKETS   F/LMB SHOOT   E ITEM   C KICK   G DANCE   R RESET"
                            } else {
                                "W/S GALLOP/BRAKE   A/D STEER   CTRL/RMB DRIFT   SPACE JUMP   V SPUR   SHIFT CARROT   F/LMB SHOOT   E ITEM   Q TRANSFORM   C KICK   G DANCE   R RESET"
                            },
                            17.0,
                            Color::srgba(1.0, 1.0, 1.0, 0.7),
                        ),
                        HintText,
                    ));
                });
        });
}

#[derive(Component)]
struct PointsText;

#[derive(Component)]
struct PointsPop;

fn spawn_points(mut commands: Commands, fonts: Res<HudFonts>) {
    let d = &fonts.display;
    // running total, under the lap/time block
    commands
        .spawn((Node { position_type: PositionType::Absolute, left: Val::Px(36.0), top: Val::Px(262.0), flex_direction: FlexDirection::Column, ..default() }, DespawnOnExit(GameState::Race)))
        .with_children(|c| {
            c.spawn(tx(d, "POINTS", 18.0, Color::srgba(1.0, 1.0, 1.0, 0.6)));
            c.spawn((tx(d, "0", 40.0, Color::WHITE), PointsText));
        });
    // "+200" pop, just under the centre callout
    commands
        .spawn((Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), top: Val::Percent(31.0), justify_content: JustifyContent::Center, ..default() }, DespawnOnExit(GameState::Race)))
        .with_children(|c| {
            c.spawn((tx(d, "", 54.0, Color::NONE), TextLayout::justify(Justify::Center), Node { position_type: PositionType::Relative, ..default() }, PointsPop));
        });
}

/// Count the points up and flash a white "+N" whenever you score (merging hits that land close together).
fn update_points(
    time: Res<Time>,
    horses: Query<&Horse>,
    mut total: Query<&mut Text, (With<PointsText>, Without<PointsPop>)>,
    mut pop: Query<(&mut Text, &mut TextColor, &mut Node, &mut TextFont), (With<PointsPop>, Without<PointsText>)>,
    mut st: Local<(u32, f32, u32, f32)>,
) {
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let dt = time.delta_secs();
    // st: (last score seen, pop timer, merged gain, shown total for the count-up)
    if h.score < st.0 {
        *st = (h.score, 0.0, 0, h.score as f32);
    }
    if h.score > st.0 {
        let gain = h.score - st.0;
        st.2 = if st.1 > 0.6 { st.2 + gain } else { gain };
        st.1 = 1.2;
        st.0 = h.score;
    }
    st.1 = (st.1 - dt).max(0.0);
    st.3 += (h.score as f32 - st.3) * (8.0 * dt).min(1.0);
    for mut t in &mut total {
        t.0 = format!("{}", st.3.round() as u32);
    }
    for (mut t, mut c, mut n, mut f) in &mut pop {
        if st.1 <= 0.0 || st.2 == 0 {
            c.0 = Color::NONE;
            continue;
        }
        let age = 1.2 - st.1;
        t.0 = format!("+{}", st.2);
        c.0 = Color::srgba(1.0, 1.0, 1.0, (st.1 / 0.4).min(1.0));
        n.top = Val::Px(-age * 26.0);
        // a little punch when it lands
        let punch = 1.0 + 0.35 * (1.0 - (age / 0.15).min(1.0));
        f.font_size = FontSize::Px(54.0 * punch);
    }
}

/// One spur icon: a shank bar into a spiked wheel. `SpurPip(i)` tints it; `SpurFill(i)` shows recharge.
fn spur_icon(p: &mut ChildSpawnerCommands, i: usize) {
    p.spawn(Node { width: Val::Px(87.4), height: Val::Px(64.6), align_items: AlignItems::Center, ..default() }).with_children(|s| {
        // shank (the strap end)
        s.spawn((Node { width: Val::Px(34.2), height: Val::Px(11.4), border_radius: BorderRadius::all(Val::Px(5.7)), ..default() }, BackgroundColor(Color::WHITE), SpurPip(i)));
        // rowel
        s.spawn(Node { width: Val::Px(53.2), height: Val::Px(53.2), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }).with_children(|w| {
            // spikes: four bars through the centre at 0/45/90/135 degrees
            for k in 0..4 {
                let ang = k as f32 * std::f32::consts::FRAC_PI_4;
                w.spawn((
                    Node { position_type: PositionType::Absolute, width: Val::Px(53.2), height: Val::Px(7.6), border_radius: BorderRadius::all(Val::Px(3.8)), ..default() },
                    UiTransform::from_rotation(Rot2::radians(ang)),
                    BackgroundColor(Color::WHITE),
                    SpurPip(i),
                ));
            }
            w.spawn((
                Node { width: Val::Px(30.4), height: Val::Px(30.4), border: UiRect::all(Val::Px(5.7)), border_radius: BorderRadius::all(Val::Percent(50.0)), overflow: Overflow::clip(), ..default() },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.7)),
                BorderColor::all(Color::WHITE),
                SpurRing(i),
            ))
            .with_children(|c| {
                c.spawn((Node { position_type: PositionType::Absolute, bottom: Val::Px(0.0), width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(GOLD), SpurFill(i)));
            });
        });
    });
}

/// "PRESS THIS": shown by whatever is fully charged.
#[derive(Component, Clone, Copy, PartialEq)]
enum Shout {
    Carrot,
    Spurs,
}

fn shout(c: &mut ChildSpawnerCommands, font: &Handle<Font>, what: Shout) {
    c.spawn((
        tx(font, "", 50.0, GOLD),
        TextLayout::new(Justify::Center, bevy::text::LineBreak::NoWrap),
        TextShadow { offset: Vec2::splat(3.0), color: Color::srgba(0.0, 0.0, 0.0, 0.85) },
        UiTransform::default(),
        what,
    ));
}

/// PRESS LB (or SHIFT), PRESS B (or V), rattling about until you do.
fn shouts(time: Res<Time>, race: Res<RaceState>, horses: Query<&Horse>, pads: Query<(), With<Gamepad>>, mut q: Query<(&Shout, &mut Text, &mut TextColor, &mut UiTransform)>) {
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let riding = race.started && h.fall_t <= 0.0 && h.finished.is_none() && h.eliminated.is_none();
    let pad = !pads.is_empty();
    for (what, mut text, mut color, mut tf) in &mut q {
        let (full, words) = match what {
            Shout::Carrot => (h.energy >= h.stats.max_energy && !h.nitrous_on, if pad { "PRESS LB" } else { "PRESS SHIFT" }),
            Shout::Spurs => (h.spur_n >= h.stats.spur_max, if pad { "PRESS B" } else { "PRESS V" }),
        };
        let want = if riding && full { words } else { "" };
        if text.0 != want {
            text.0 = want.into();
        }
        if !want.is_empty() {
            let t = time.elapsed_secs() + if *what == Shout::Spurs { 1.7 } else { 0.0 };
            tf.translation = Val2::px(4.0 * (t * 53.0).sin(), 3.5 * (t * 67.0).cos());
            tf.rotation = Rot2::radians(0.05 * (t * 41.0).sin());
            color.0 = if (t * 7.0).sin() > 0.0 { GOLD } else { Color::srgb(1.0, 0.45, 0.1) };
        }
    }
}

/// The outline of one of the two big meters: flashes when there's something you should know.
#[derive(Component)]
struct MeterFrame(BarFill);

#[derive(Component)]
struct SpurPip(usize);

#[derive(Component)]
struct SpurRing(usize);

#[derive(Component)]
struct SpurFill(usize);

/// Lit spurs are gold; the one recharging fills up from the bottom; spent ones are grey.
fn update_spurs(
    time: Res<Time>,
    horses: Query<&Horse>,
    mut pips: Query<(&SpurPip, &mut BackgroundColor), (Without<SpurFill>, Without<SpurRing>)>,
    mut rings: Query<(&SpurRing, &mut BorderColor, &mut BackgroundColor), (Without<SpurPip>, Without<SpurFill>)>,
    mut fills: Query<(&SpurFill, &mut Node, &mut BackgroundColor), (Without<SpurPip>, Without<SpurRing>)>,
    mut last: Local<(u8, f32)>,
) {
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let n = h.spur_n as usize;
    let max = h.stats.spur_max as usize;
    // Flash the newest-gained pip briefly.
    if h.spur_n > last.0 {
        last.1 = 0.35;
    }
    last.0 = h.spur_n;
    last.1 = (last.1 - time.delta_secs()).max(0.0);
    let flash = last.1 > 0.0 && ((time.elapsed_secs() * 20.0) as i32 % 2 == 0);
    let dim = Color::srgba(1.0, 1.0, 1.0, 0.25);
    let lit = |i: usize| if flash && i + 1 == n { Color::WHITE } else { GOLD };
    for (p, mut bg) in &mut pips {
        bg.0 = if p.0 >= max { Color::NONE } else if p.0 < n { lit(p.0) } else { dim };
    }
    for (r, mut bc, mut bg) in &mut rings {
        bc.set_all(if r.0 >= max { Color::NONE } else if r.0 < n { lit(r.0) } else { dim });
        bg.0 = if r.0 >= max { Color::NONE } else { Color::srgba(0.0, 0.0, 0.0, 0.7) };
    }
    let frac = if h.stats.spur_cooldown > 0.0 { 1.0 - h.spur_cd / h.stats.spur_cooldown } else { 1.0 };
    for (f, mut node, mut bg) in &mut fills {
        let (hgt, c) = if f.0 >= max {
            (0.0, Color::NONE)
        } else if f.0 < n {
            (100.0, lit(f.0))
        } else if f.0 == n {
            (frac.clamp(0.0, 1.0) * 100.0, Color::srgba(1.0, 0.8, 0.22, 0.55))
        } else {
            (0.0, GOLD)
        };
        node.height = Val::Percent(hgt);
        bg.0 = c;
    }
}

fn fmt_time(t: f32) -> String {
    let m = (t / 60.0) as u32;
    format!("{}:{:04.1}", m, t - m as f32 * 60.0)
}

fn suffix(n: usize) -> &'static str {
    match n {
        1 => "ST",
        2 => "ND",
        3 => "RD",
        _ => "TH",
    }
}

fn place_color(n: usize) -> Color {
    match n {
        1 => Color::srgb(1.0, 0.82, 0.2),
        2 => Color::srgb(0.85, 0.88, 0.92),
        3 => Color::srgb(0.85, 0.55, 0.3),
        _ => Color::WHITE,
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_hud(
    time: Res<Time>,
    race: Res<RaceState>,
    mut callout: ResMut<Callout>,
    feed: Res<Feed>,
    horses: Query<&Horse>,
    mut texts: Query<(&HudText, &mut Text, &mut TextColor, Option<&Shadow>)>,
    mut bars: Query<(&BarFill, &mut Node, &mut BackgroundColor)>,
    mut frames: Query<(&MeterFrame, &mut BorderColor), Without<BarFill>>,
    mut hint: Query<&mut TextColor, (With<HintText>, Without<HudText>, Without<BlindText>)>,
    mut blind: Query<&mut bevy::ui::BackgroundGradient, With<BlindOverlay>>,
    mut blind_text: Query<&mut TextColor, (With<BlindText>, Without<HudText>, Without<HintText>)>,
    mut roulette: Local<(bool, f32)>,
    pads: Query<(), With<Gamepad>>,
) {
    callout.t -= time.delta_secs();
    if callout.t <= 0.3 {
        if let Some((s, c, t)) = callout.later.take() {
            callout.say(s, c, t);
        }
    }
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    // Item roulette: when a new item lands in the slot, spin through the menu first.
    let has = h.item.is_some();
    if has && !roulette.0 {
        roulette.1 = 0.9;
    }
    roulette.0 = has;
    roulette.1 = (roulette.1 - time.delta_secs()).max(0.0);
    let spin_label = (roulette.1 > 0.0).then(|| crate::icons::reel(time.elapsed_secs()).label());
    let st = h.stats;
    let t = time.elapsed_secs();

    let blind_a = (h.blind_t / 1.0).clamp(0.0, 1.0);
    for mut bg in &mut blind {
        use bevy::ui::{ColorStop, Gradient, RadialGradient, RadialGradientShape, UiPosition};
        if blind_a <= 0.0 {
            if !bg.0.is_empty() {
                bg.0.clear();
            }
            continue;
        }
        // Thick green fog at the edges, clear in the middle; it creeps inward and wobbles while you're gassed.
        let green = |a: f32| Color::srgba(0.38, 0.58, 0.1, a);
        let wob = 3.0 * (t * 2.3).sin();
        let inner = 64.0 - 22.0 * blind_a + wob;
        bg.0 = vec![Gradient::Radial(RadialGradient::new(
            UiPosition::CENTER,
            RadialGradientShape::FarthestCorner,
            vec![
                ColorStop::new(green(0.0), Val::Percent(inner)),
                ColorStop::new(green(0.55 * blind_a), Val::Percent(inner + 18.0)),
                ColorStop::new(green(0.88 * blind_a), Val::Percent(100.0)),
            ],
        ))];
    }
    for mut c in &mut blind_text {
        c.0 = Color::srgba(0.12, 0.25, 0.0, blind_a);
    }
    for mut c in &mut hint {
        let a = if race.started { (1.0 - (race.time - 10.0) / 3.0).clamp(0.0, 0.7) } else { 0.7 };
        c.0 = Color::srgba(1.0, 1.0, 1.0, a);
    }

    let beat = 0.5 + 0.5 * (time.elapsed_secs() * 9.0).sin();
    let hurting = h.health < 0.35 * st.max_health;
    let carrot_up = h.energy >= st.max_energy;
    for (kind, mut node, mut bg) in &mut bars {
        match kind {
            BarFill::Health => {
                node.height = Val::Percent((h.health / st.max_health * 100.0).clamp(0.0, 100.0));
                bg.0 = if hurting { Color::srgb(1.0, 0.1 + 0.5 * beat, 0.1 + 0.4 * beat) } else { Color::srgb(0.92, 0.2, 0.18) };
            }
            BarFill::Energy => {
                node.height = Val::Percent((h.energy / st.max_energy * 100.0).clamp(0.0, 100.0));
                bg.0 = if carrot_up { Color::srgb(1.0, 0.55 + 0.25 * beat, 0.05 + 0.1 * beat) } else { Color::srgb(0.95, 0.45, 0.06) };
            }
            BarFill::Fear => node.width = Val::Percent((h.fear * 100.0).clamp(0.0, 100.0)),
        }
    }
    for (f, mut bc) in &mut frames {
        let on = match f.0 {
            BarFill::Health => hurting,
            _ => carrot_up,
        };
        bc.set_all(if on { Color::srgba(1.0, 1.0, 1.0, 0.5 + 0.5 * beat) } else { Color::srgba(1.0, 1.0, 1.0, 0.4) });
    }

    let mph = h.speed.max(0.0) * 2.4;
    let (order, my_place) = standings(&race, &horses);
    let slot_place = |i: usize| if race.deathmatch { None } else { slot_place(i, order.len(), my_place) };
    let boost_tag = if h.lep_t > 0.0 {
        "LEPRECHAUN!!"
    } else if h.gold_t > 0.0 {
        "SOLID GOLD"
    } else if h.flying() && !race.cloud {
        "PEGASUS"
    } else if h.drunk_t > 0.0 {
        "MOONSHINE *HIC*"
    } else if h.mule_t > 0.0 {
        "MULE'D (hee-haw)"
    } else if h.spin_t > 0.0 {
        "SPINNING OUT"
    } else if h.draft_t > 0.15 {
        "SLIPSTREAM"
    } else if h.rocket_t > 0.0 {
        "BUTT ROCKET"
    } else if h.nitrous_on {
        if race.chariot { "CARROT + ROCKETS" } else { "CARROT ON A STICK" }
    } else if h.drifting && drift_tier(h.drift_t) == 3 {
        "LAVA DRIFT"
    } else if h.drifting && drift_tier(h.drift_t) == 2 {
        "ROCK DRIFT"
    } else if h.drifting && drift_tier(h.drift_t) >= 1 {
        "DIRT DRIFT"
    } else if h.spur_t > 0.0 {
        if race.chariot { "WHIPPED" } else { "SPURRED" }
    } else {
        ""
    };

    for (kind, mut text, mut color, shadow) in &mut texts {
        let s = match kind {
            // deathmatch: no places, just how many are left
            HudText::PlaceNum if race.deathmatch => race.alive.to_string(),
            HudText::PlaceSuffix if race.deathmatch => "LEFT".to_string(),
            HudText::StandHead => if race.deathmatch { String::new() } else { "STANDINGS".to_string() },
            HudText::PlaceNum => my_place.to_string(),
            HudText::PlaceSuffix => suffix(my_place).to_string(),
            HudText::Lap => {
                if race.deathmatch {
                    "LAST ONE RIDING WINS".to_string()
                } else {
                    format!("LAP {}/{}", (h.lap + 1).clamp(1, LAPS), LAPS)
                }
            }
            HudText::Time => {
                if shadow.is_some() || text.0.starts_with('/') {
                    continue;
                }
                fmt_time(race.time)
            }
            HudText::Speed => format!("{}", mph as i32),
            HudText::BoostTag => boost_tag.to_string(),
            HudText::ItemName => match spin_label {
                Some(l) => l.to_string(),
                None => h.item.map(|i| i.label().to_string()).unwrap_or_default(),
            },
            HudText::ChipTime(Chip::Buffalo) if race.chariot => "CHARIOT".into(),
            HudText::ChipTime(c) => chip_state(h, *c).2,
            HudText::StandNum(i) => slot_place(*i).map(|p| p.to_string()).unwrap_or_default(),
            HudText::StandName(i) => slot_place(*i)
                .and_then(|p| order.get(p - 1))
                .map(|o| {
                    let fin = if o.finished.is_some() { "  FIN" } else { "" };
                    format!("{}{}", if o.is_player { "YOU" } else { o.name.as_str() }, fin).to_uppercase()
                })
                .unwrap_or_default(),
            HudText::Feed => feed.lines.iter().skip(feed.lines.len().saturating_sub(8)).map(|l| l.0.to_uppercase()).collect::<Vec<_>>().join("\n"),
            HudText::Callout => {
                if callout.t > 0.0 {
                    let a = (callout.t / 0.3).min(1.0);
                    if shadow.is_some() {
                        color.0 = Color::srgba(0.0, 0.0, 0.0, 0.65 * a);
                    } else {
                        color.0 = callout.color.with_alpha(a);
                    }
                    let s = callout.text.to_uppercase();
                    if pads.is_empty() { s } else { s.replace("[SHIFT]", "[LB]").replace("[V]", "[B]").replace("PRESS SPACE", "PRESS A") }
                } else {
                    String::new()
                }
            }
        };
        if shadow.is_none() {
            match kind {
                HudText::Speed => {
                    color.0 = if !boost_tag.is_empty() { Color::srgb(1.0, 0.7, 0.25) } else { Color::WHITE };
                }
                HudText::PlaceNum | HudText::PlaceSuffix => color.0 = if race.deathmatch { GOLD } else { place_color(my_place) },
                HudText::BoostTag => {
                    color.0 = if h.lep_t > 0.0 { Color::hsl((t * 300.0) % 360.0, 0.9, 0.62) } else { GOLD.with_alpha(0.7 + 0.3 * (t * 8.0).sin().abs()) };
                }
                _ => {}
            }
        }
        if text.0 != s {
            text.0 = s;
        }
    }
}

/// Pieces of the elimination round banner.
#[derive(Component, Clone, Copy, PartialEq)]
enum Elim {
    Root,
    Frame,
    Clock,
    Head,
    Status,
    Bar,
}

#[derive(Component)]
struct BagSlot;

fn bag_slot(horses: Query<&Horse>, mut q: Query<&mut Visibility, With<BagSlot>>) {
    let on = horses.iter().any(|h| h.is_player && h.stats.bags);
    for mut v in &mut q {
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// Sits under the elimination banner when there is one (its usual top, in %).
#[derive(Component)]
struct BelowBanner(f32);

#[allow(clippy::type_complexity)]
fn elim_banner(
    time: Res<Time>,
    race: Res<RaceState>,
    horses: Query<&Horse>,
    mut q: Query<(&Elim, &mut Node, Option<&mut Visibility>, Option<&mut Text>, Option<&mut TextColor>, Option<&mut BorderColor>, Option<&mut BackgroundColor>), Without<BelowBanner>>,
    mut below: Query<(&BelowBanner, &mut Node)>,
) {
    let on = race.eliminator && race.finish_timer.is_none();
    for (b, mut n) in &mut below {
        let top = Val::Percent(b.0 + if on { 12.5 } else { 0.0 });
        if n.top != top {
            n.top = top;
        }
    }
    let me = horses.iter().find(|h| h.is_player);
    // whoever is still up for elimination, last place first
    let mut pack: Vec<&Horse> = horses.iter().filter(|h| h.eliminated.is_none() && h.finished.is_none() && !h.doomed).collect();
    pack.sort_by(|a, b| a.progress.total_cmp(&b.progress));
    let (green, amber, red) = (Color::srgb(0.35, 0.95, 0.45), Color::srgb(1.0, 0.75, 0.2), Color::srgb(1.0, 0.25, 0.2));
    let gap = |a: &Horse, b: &Horse| (a.progress - b.progress).abs().round().max(1.0) as i32;
    let (status, c) = match me {
        Some(h) if h.eliminated.is_some() => ("YOU'RE OUT".to_string(), red),
        Some(h) if h.doomed => ("BIGFOOT IS COMING. PASS SOMEBODY!".to_string(), red),
        Some(h) if h.finished.is_some() => ("YOU MADE IT".to_string(), green),
        Some(_) if !race.started => ("DON'T BE LAST WHEN IT HITS ZERO".to_string(), amber),
        Some(h) => match pack.iter().position(|o| o.is_player) {
            Some(0) if pack.len() > 1 => (format!("YOU'RE LAST! PASS {} ({} M)", pack[1].name.to_uppercase(), gap(pack[1], h)), red),
            Some(1) if pack.len() > 2 => (format!("DANGER: ONLY {} M FROM LAST", gap(h, pack[0])), amber),
            Some(k) => (format!("SAFE  \u{2022}  {k} BEHIND YOU"), green),
            None => (String::new(), green),
        },
        None => (String::new(), green),
    };
    let t = race.elim_t.max(0.0);
    let pulse = if c == red { 0.55 + 0.45 * (time.elapsed_secs() * 9.0).sin().abs() } else { 1.0 };
    for (kind, mut node, vis, text, color, border, bg) in &mut q {
        let mut say = |s: String, c: Color, text: Option<Mut<Text>>, color: Option<Mut<TextColor>>| {
            if let Some(mut x) = text.filter(|x| x.0 != s) {
                x.0 = s;
            }
            if let Some(mut x) = color {
                x.0 = c;
            }
        };
        match kind {
            Elim::Root => {
                if let Some(mut v) = vis {
                    *v = if on { Visibility::Inherited } else { Visibility::Hidden };
                }
            }
            Elim::Frame => {
                if let Some(mut b) = border {
                    *b = BorderColor::all(c.with_alpha(pulse));
                }
                if let Some(mut b) = bg {
                    b.0 = if c == red { Color::srgba(0.35 * pulse, 0.02, 0.02, 0.85) } else { Color::srgba(0.03, 0.03, 0.05, 0.8) };
                }
            }
            Elim::Clock => say(format!("{:.0}", t.ceil()), if t < 5.0 { red } else { Color::WHITE }, text, color),
            Elim::Head => say(format!("ELIMINATION ROUND  \u{2022}  {} LEFT", race.alive), Color::srgba(1.0, 1.0, 1.0, 0.75), text, color),
            Elim::Status => say(status.clone(), c, text, color),
            Elim::Bar => {
                node.width = Val::Percent(100.0 * t / crate::race::ELIM_EVERY);
                if let Some(mut b) = bg {
                    b.0 = c;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn hud_widgets(

    time: Res<Time>,
    race: Res<RaceState>,
    horses: Query<&Horse>,
    mut chip_fills: Query<(&ChipFill, &mut Node), Without<BarFill>>,
    mut chip_frames: Query<(&ChipFrame, &mut BorderColor), (Without<StandRow>, Without<ItemFrame>)>,
    mut segs: Query<(&TachSeg, &mut BackgroundColor), (Without<StandBadge>, Without<StandRow>, Without<BlindOverlay>)>,
    mut rows: Query<(&StandRow, &mut BackgroundColor, &mut BorderColor, &mut Visibility), (Without<TachSeg>, Without<StandBadge>, Without<BlindOverlay>, Without<StandGap>)>,
    mut badges: Query<(&StandBadge, &mut BackgroundColor), (Without<TachSeg>, Without<StandRow>, Without<BlindOverlay>)>,
    mut gap: Query<&mut Visibility, (With<StandGap>, Without<StandRow>)>,
    mut item_frame: Query<(&mut BorderColor, &mut UiTransform), (With<ItemFrame>, Without<ChipFrame>, Without<StandRow>)>,
    mut slot: Local<(Option<Item>, f32)>,
) {
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let t = time.elapsed_secs();
    // ability chips: fill rises as they recharge, border lights up when ready
    for (cf, mut node) in &mut chip_fills {
        let (f, _, _) = chip_state(h, cf.0);
        node.height = Val::Percent((f * 100.0).clamp(0.0, 100.0));
    }
    for (cf, mut b) in &mut chip_frames {
        let (_, ready, _) = chip_state(h, cf.0);
        b.set_all(if ready { GOLD.with_alpha(0.65 + 0.35 * (t * 4.0).sin().abs()) } else { Color::srgba(1.0, 1.0, 1.0, 0.18) });
    }
    // the item slot swells when you get something and recoils when you use it
    if h.item != slot.0 {
        slot.1 = if h.item.is_some() { 0.28 } else { -0.22 };
        slot.0 = h.item;
    }
    slot.1 *= (-9.0 * time.delta_secs()).exp();
    for (mut b, mut ut) in &mut item_frame {
        ut.scale = Vec2::splat(1.0 + slot.1);
        b.set_all(match h.item {
            Some(Item::Leprechaun) => Color::hsl((t * 240.0) % 360.0, 0.9, 0.6),
            Some(_) => GOLD,
            None => Color::srgba(1.0, 1.0, 1.0, 0.2),
        });
    }

    // tachometer: scaled to YOUR horse. The white part fills to its own top speed; gold and red
    // segments only light when a boost pushes past it, so the bar says how much extra you've got.
    let top = (h.stats.top_speed * PACE).max(1.0);
    let lit = ((h.speed.max(0.0) / (top * TACH_TOP_FRAC.recip())).clamp(0.0, 1.0) * TACH as f32).round() as usize;
    for (sg, mut bg) in &mut segs {
        bg.0 = if sg.0 < lit {
            let k = sg.0 as f32 / TACH as f32;
            if k < TACH_TOP_FRAC {
                Color::srgb(1.0, 1.0, 1.0)
            } else if k < 0.78 {
                Color::srgb(1.0, 0.8, 0.2)
            } else {
                Color::srgb(1.0, 0.3, 0.15)
            }
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.12)
        };
    }

    // standings: top 3, then you if you're not in them
    let (order, my_place) = standings(&race, &horses);
    let slot_place = |i: usize| if race.deathmatch { None } else { slot_place(i, order.len(), my_place) };
    for mut v in &mut gap {
        *v = if my_place > 4 && !race.deathmatch { Visibility::Inherited } else { Visibility::Hidden };
    }
    for (r, mut bg, mut border, mut vis) in &mut rows {
        match slot_place(r.0) {
            Some(p) => {
                *vis = Visibility::Inherited;
                let me = order.get(p - 1).is_some_and(|o| o.is_player);
                bg.0 = if me { PANEL_ME } else { PANEL };
                border.set_all(if me { GOLD } else { Color::NONE });
            }
            None => *vis = Visibility::Hidden,
        }
    }
    for (b, mut bg) in &mut badges {
        if let Some(p) = slot_place(b.0) {
            bg.0 = if p <= 3 { place_color(p) } else { Color::srgba(1.0, 1.0, 1.0, 0.85) };
        }
    }

}

/// Top-down map of the course in the top-right corner: the dirt loop, shortcuts, the start line,
/// and a dot per horse (you in gold and on top, the leader in red).
fn minimap(
    mut commands: Commands,
    track: Option<Res<crate::track::Track>>,
    mut maps: Query<(Entity, &mut MiniMap)>,
    horses: Query<(Entity, &Horse)>,
    mut dots: Query<(&MiniDot, &mut Node, &mut BackgroundColor, &mut BorderColor, &mut ZIndex)>,
) {
    let Some(track) = track else { return };
    let Ok((panel, mut mm)) = maps.single_mut() else { return };
    let to_px = |p: Vec2, mm: &MiniMap| (p - mm.origin) * mm.scale + Vec2::splat(MM_PAD);
    if !mm.built {
        mm.built = true;
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        for p in track.pts.iter().chain(track.branches.iter().flat_map(|b| b.pts.iter())) {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let arena = crate::items::is_deathmatch();
        if arena {
            (lo, hi) = (Vec2::splat(-crate::track::ARENA_R), Vec2::splat(crate::track::ARENA_R));
        }
        let size = (hi - lo).max(Vec2::splat(1.0));
        mm.scale = MM / size.x.max(size.y);
        // centre the shorter axis
        mm.origin = lo - (Vec2::splat(MM / mm.scale) - size) * 0.5;
        let n = track.pts.len();
        let step = (n / 260).max(1);
        commands.entity(panel).with_children(|c| {
            // shortcuts first (under the main loop), dimmer
            for b in &track.branches {
                let col = match b.kind {
                    crate::track::Shortcut::Highway => Color::srgba(0.55, 0.7, 1.0, 0.55),
                    crate::track::Shortcut::GoatTrail => Color::srgba(0.6, 0.95, 0.5, 0.55),
                    crate::track::Shortcut::SkyRoad => Color::srgba(0.85, 0.5, 1.0, 0.7),
                };
                for i in (0..b.pts.len()).step_by(step.max(2)) {
                    let q = to_px(b.pts[i], &mm);
                    c.spawn((Node { position_type: PositionType::Absolute, left: Val::Px(q.x - 1.5), top: Val::Px(q.y - 1.5), width: Val::Px(3.0), height: Val::Px(3.0), border_radius: BorderRadius::all(Val::Percent(50.0)), ..default() }, BackgroundColor(col)));
                }
            }
            for i in (0..n).step_by(step) {
                let p = if arena { Vec2::from_angle(i as f32 / n as f32 * std::f32::consts::TAU) * crate::track::ARENA_R } else { track.pts[i] };
                let q = to_px(p, &mm);
                c.spawn((Node { position_type: PositionType::Absolute, left: Val::Px(q.x - 2.5), top: Val::Px(q.y - 2.5), width: Val::Px(5.0), height: Val::Px(5.0), border_radius: BorderRadius::all(Val::Percent(50.0)), ..default() }, BackgroundColor(Color::srgba(1.0, 0.93, 0.8, 0.8))));
            }
            let q = to_px(track.pts[0], &mm);
            if !arena {
                // start / finish: a chequered tick across the line
            c.spawn((Node { position_type: PositionType::Absolute, left: Val::Px(q.x - 5.0), top: Val::Px(q.y - 5.0), width: Val::Px(10.0), height: Val::Px(10.0), border: UiRect::all(Val::Px(2.0)), ..default() }, BackgroundColor(Color::BLACK), BorderColor::all(Color::WHITE)));
            }
            for (e, _) in &horses {
                c.spawn((
                    Node { position_type: PositionType::Absolute, width: Val::Px(10.0), height: Val::Px(10.0), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Percent(50.0)), ..default() },
                    BackgroundColor(Color::WHITE),
                    BorderColor::all(Color::BLACK),
                    ZIndex(1),
                    MiniDot(e),
                ));
            }
        });
        return;
    }
    for (dot, mut node, mut bg, mut bc, mut z) in &mut dots {
        let Ok((_, h)) = horses.get(dot.0).map(|x| x).ok().filter(|(_, h)| h.eliminated.is_none()).ok_or(()) else {
            node.display = Display::None;
            continue;
        };
        let q = to_px(h.pos, &mm);
        let r = if h.is_player { 8.0 } else { 6.0 };
        node.left = Val::Px(q.x - r);
        node.top = Val::Px(q.y - r);
        node.width = Val::Px(r * 2.0);
        node.height = Val::Px(r * 2.0);
        bg.0 = if h.is_player {
            GOLD
        } else if h.place == 1 && !crate::items::is_deathmatch() {
            Color::srgb(0.95, 0.25, 0.2)
        } else if h.human {
            Color::srgb(0.35, 0.7, 1.0)
        } else {
            Color::srgb(0.95, 0.95, 0.95)
        };
        *bc = BorderColor::all(if h.is_player { Color::WHITE } else { Color::srgba(0.0, 0.0, 0.0, 0.85) });
        *z = ZIndex(if h.is_player { 3 } else { 2 });
    }
}

/// Ability chip: (charge 0..1, ready, label).
fn chip_state(h: &Horse, c: Chip) -> (f32, bool, String) {
    let st = h.stats;
    match c {
        Chip::Buffalo => {
            let name = ["", "BUFFALO", "RHINO", "T-REX", "MOOSE", "TRAIN"][st.form as usize % 6];
            if st.form == FORM_NONE {
                (0.0, false, "LOCKED".into())
            } else if h.buffalo_t > 0.0 {
                (h.buffalo_t / st.buffalo_time, true, "PLOWING".into())
            } else if h.buffalo_cd <= 0.0 {
                (1.0, true, name.into())
            } else {
                (1.0 - h.buffalo_cd / st.buffalo_recharge, false, format!("{:.0}s", h.buffalo_cd.ceil()))
            }
        }
        Chip::Kick => {
            if st.kick_recharge <= 0.0 {
                (0.0, false, "LOCKED".into())
            } else if h.kick_cd <= 0.0 {
                (1.0, true, "MULE KICK".into())
            } else {
                (1.0 - h.kick_cd / st.kick_recharge, false, format!("{:.0}s", h.kick_cd.ceil()))
            }
        }
        Chip::Pistol => {
            if h.gun_cd <= 0.0 {
                (1.0, true, ["LOADED", "BUCKSHOT", "SABRE", "DYNAMITE", "FLASHBANG"][h.stats.weapon as usize % 5].into())
            } else {
                (1.0 - h.gun_cd / reload_time(h.stats.weapon), false, format!("{:.1}s", h.gun_cd))
            }
        }
    }
}

/// Race order (as horses) and the player's place.
fn standings<'a>(race: &RaceState, horses: &'a Query<&Horse>) -> (Vec<&'a Horse>, usize) {
    let order: Vec<&Horse> = race.order.iter().filter_map(|e| horses.get(*e).ok()).collect();
    let me = order.iter().position(|o| o.is_player).map(|p| p + 1).unwrap_or(NUM_RACERS);
    (order, me)
}

/// Which place a standings row shows: rows 0-2 are the podium, row 3 is you (only if you're off it).
fn slot_place(i: usize, n: usize, my_place: usize) -> Option<usize> {
    if i < 3 {
        (i < n).then_some(i + 1)
    } else {
        (my_place > 3).then_some(my_place)
    }
}
/// Move the crosshair onto the auto-aim target (or a resting spot ahead when nobody is in the cone).
#[allow(clippy::type_complexity)]
fn crosshair(
    time: Res<Time>,
    horses: Query<(Entity, &Horse)>,
    cam: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut xh: Query<(&mut Node, &mut BorderColor, &mut Visibility, &Children), With<Crosshair>>,
    mut dots: Query<&mut BackgroundColor, With<CrosshairDot>>,
    mut label: Query<(&mut Text, &mut TextColor), With<CrosshairText>>,
    mut smooth: Local<Option<Vec2>>,
) {
    let Some((me, h)) = horses.iter().find(|(_, h)| h.is_player) else { return };
    let Ok((camera, cam_tr)) = cam.single() else { return };
    let Ok((mut node, mut border, mut vis, kids)) = xh.single_mut() else { return };
    let targets: Vec<(Entity, Vec2, bool)> = horses.iter().map(|(e, o)| (e, o.pos, o.fall_t > 0.0 || (o.deck - h.deck).abs() > 6.0)).collect();
    // the sights follow the mouse aim; the circle closes as the lock builds (see update_locks)
    let target = h.lock.and_then(|le| targets.iter().find(|t| t.0 == le && !t.2).map(|t| (le, t.1))).or_else(|| aim_target(me, h.pos, h.heading + h.aim, &targets));
    let a = h.heading + h.aim;
    let f = Vec2::new(a.sin(), a.cos());
    let world = match target {
        Some((te, tp)) => {
            let (sc, up) = horses.get(te).map(|(_, o)| (o.stats.scale, o.air())).unwrap_or((1.0, 0.0));
            crate::track::gv3(tp, 2.2 * sc + up)
        }
        None => crate::track::gv3(h.pos + f * 40.0, 2.5 + h.deck),
    };
    let Ok(screen) = camera.world_to_viewport(cam_tr, world) else {
        *vis = Visibility::Hidden;
        return;
    };
    let k = (time.delta_secs() * 25.0).min(1.0);
    let p = match *smooth {
        Some(old) => old.lerp(screen, k),
        None => screen,
    };
    *smooth = Some(p);
    *vis = if h.fall_t > 0.0 { Visibility::Hidden } else { Visibility::Inherited };
    node.left = Val::Px(p.x - XH * 0.5);
    node.top = Val::Px(p.y - XH * 0.5);
    let loaded = h.gun_cd <= 0.0;
    let locked = h.lock_k >= 1.0 && target.is_some();
    let col = match (locked, loaded) {
        (true, true) => Color::srgb(1.0, 0.15, 0.1),
        (true, false) => Color::srgb(1.0, 0.7, 0.3),
        (false, true) => Color::srgba(1.0, 1.0, 1.0, 0.55),
        (false, false) => Color::srgba(1.0, 1.0, 1.0, 0.3),
    };
    border.set_all(col);
    // wide open with nothing in it; shrinking onto a target; pulsing once it's locked
    let size = if locked {
        XH * (0.85 + 0.08 * (time.elapsed_secs() * 10.0).sin())
    } else if target.is_some() {
        XH * (2.4 - 1.4 * h.lock_k)
    } else {
        XH * 2.4
    };
    node.width = Val::Px(size);
    node.height = Val::Px(size);
    node.left = Val::Px(p.x - size * 0.5);
    node.top = Val::Px(p.y - size * 0.5);
    for k in kids.iter() {
        if let Ok(mut d) = dots.get_mut(k) {
            d.0 = col;
        }
    }
    for (mut t, mut c) in &mut label {
        t.0 = if !loaded {
            format!("reloading {:.1}", h.gun_cd)
        } else if locked {
            "LOCKED".into()
        } else {
            String::new()
        };
        c.0 = col;
    }
}

/// Jar of flies: your eyes are full of bugs. Heavy depth-of-field blur that fades out with the swarm.
fn flies_blur(mut commands: Commands, horses: Query<&Horse>, cam: Query<Entity, With<MainCamera>>, mut on: Local<bool>) {
    let Some(h) = horses.iter().find(|h| h.is_player) else { return };
    let Ok(c) = cam.single() else { return };
    let k = (h.flies_t / 1.2).clamp(0.0, 1.0);
    if k > 0.01 {
        commands.entity(c).insert(DepthOfField {
            mode: DepthOfFieldMode::Gaussian,
            focal_distance: 0.4,
            aperture_f_stops: 0.02,
            max_circle_of_confusion_diameter: 6.0 + 58.0 * k,
            ..default()
        });
        *on = true;
    } else if *on {
        commands.entity(c).remove::<DepthOfField>();
        *on = false;
    }
}

fn clear_blur(mut commands: Commands, cam: Query<Entity, With<MainCamera>>) {
    for c in &cam {
        commands.entity(c).remove::<DepthOfField>();
    }
}