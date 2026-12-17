//! Static game data: breeds, upgrades, maps, and the roguelike run state.

use bevy::prelude::*;

pub const LAPS: i32 = 2;
pub const RACES_PER_RUN: usize = 6;
/// A run is three worlds of two races. Cash is only spent at the trading post when you reach a new world.
pub const RACES_PER_WORLD: usize = 2;
pub const WORLD_NAMES: [&str; 3] = ["The Flatlands", "The Badlands", "The Big Time"];
/// Cloud Nine is always the last race.
pub const FINALE_MAP: usize = 5;

/// One fork in the road: which track, and what kind of event is held there.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct RouteOpt {
    pub map: u8,
    pub mode: GameMode,
}

impl RouteOpt {
    pub fn place(&self) -> String {
        if self.mode == GameMode::Deathmatch { "The Dust Bowl".to_string() } else { map_for(self.map as usize).name.to_string() }
    }
}
pub const MAX_STRIKES: u32 = 3;
pub const MAX_GAS: f32 = 100.0;

// ---------------------------------------------------------------- breeds

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Breed {
    Thoroughbred,
    Mustang,
    Clydesdale,
    MiniHorse,
    Donkey,
    Zebra,
    Deer,
    Seahorse,
    /// "Horse": a velociraptor. It's in the name.
    Raptor,
    Triceratops,
    Alpaca,
    /// "Good Boy": a Shiba Inu.
    Shiba,
    Giraffe,
    /// Seats two.
    Long,
    /// Black, with an enormous pompadour.
    Greaser,
    Bull,
    /// "Real Horse": a man in a horse costume, on all fours.
    Costume,
    /// No legs. Rides two skateboards.
    Skater,
}

pub const BREEDS: [Breed; 18] = [
    Breed::Thoroughbred,
    Breed::Mustang,
    Breed::Clydesdale,
    Breed::MiniHorse,
    Breed::Donkey,
    Breed::Zebra,
    Breed::Deer,
    Breed::Seahorse,
    Breed::Raptor,
    Breed::Triceratops,
    Breed::Alpaca,
    Breed::Shiba,
    Breed::Giraffe,
    Breed::Long,
    Breed::Greaser,
    Breed::Bull,
    Breed::Costume,
    Breed::Skater,
];

pub struct BreedInfo {
    pub name: &'static str,
    pub blurb: &'static str,
    pub top_speed: f32,
    pub accel: f32,
    pub handling: f32,
    pub health: f32,
    pub gut: f32,
    pub scale: f32,
    pub coat: Color,
    pub mane: Color,
    pub big_ears: bool,
    pub stripes: bool,
    pub antlers: bool,
}

impl Breed {
    pub fn info(self) -> BreedInfo {
        let mut i = self.info_raw();
        i.stripes = self == Breed::Zebra;
        i.antlers = self == Breed::Deer;
        i
    }

    fn info_raw(self) -> BreedInfo {
        let (stripes, antlers) = (false, false);
        match self {
            Breed::Zebra => BreedInfo {
                name: "Zebra",
                blurb: "Black with white stripes. Possibly white with black stripes. It has not said.",
                top_speed: 29.5,
                accel: 10.5,
                handling: 2.4,
                health: 95.0,
                gut: 1.1,
                scale: 0.95,
                coat: Color::srgb(0.95, 0.95, 0.95),
                mane: Color::srgb(0.05, 0.05, 0.05),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Deer => BreedInfo {
                name: "Deer",
                blurb: "Entered as a horse. Nobody checked.",
                top_speed: 30.0,
                accel: 13.0,
                handling: 2.8,
                health: 65.0,
                gut: 0.8,
                scale: 0.85,
                coat: Color::srgb(0.66, 0.42, 0.22),
                mane: Color::srgb(0.95, 0.9, 0.85),
                big_ears: true,
                stripes,
                antlers,
            },
            Breed::Thoroughbred => BreedInfo {
                name: "Thoroughbred",
                blurb: "Has raced before. Mentions it.",
                top_speed: 31.0,
                accel: 10.0,
                handling: 2.2,
                health: 80.0,
                gut: 1.0,
                scale: 1.0,
                coat: Color::srgb(0.47, 0.26, 0.12),
                mane: Color::srgb(0.12, 0.07, 0.04),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Mustang => BreedInfo {
                name: "Mustang",
                blurb: "Wild. The paperwork is ongoing.",
                top_speed: 29.0,
                accel: 11.0,
                handling: 2.5,
                health: 100.0,
                gut: 1.0,
                scale: 1.0,
                coat: Color::srgb(0.75, 0.5, 0.28),
                mane: Color::srgb(0.95, 0.92, 0.85),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Clydesdale => BreedInfo {
                name: "Clydesdale",
                blurb: "Large.",
                top_speed: 27.5,
                accel: 7.5,
                handling: 1.9,
                health: 150.0,
                gut: 1.45,
                scale: 1.25,
                coat: Color::srgb(0.32, 0.17, 0.09),
                mane: Color::srgb(0.95, 0.95, 0.95),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::MiniHorse => BreedInfo {
                name: "Mini Horse",
                blurb: "Smaller than the others. Aware of it.",
                top_speed: 26.0,
                accel: 15.0,
                handling: 3.1,
                health: 70.0,
                gut: 0.9,
                scale: 0.72,
                coat: Color::srgb(0.95, 0.94, 0.93),
                mane: Color::srgb(1.0, 0.38, 0.68),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Donkey => BreedInfo {
                name: "Donkey",
                blurb: "Technically eligible.",
                top_speed: 25.5,
                accel: 9.0,
                handling: 2.3,
                health: 115.0,
                gut: 2.0,
                scale: 0.88,
                coat: Color::srgb(0.52, 0.5, 0.5),
                mane: Color::srgb(0.2, 0.2, 0.2),
                big_ears: true,
                stripes,
                antlers,
            },
            Breed::Seahorse => BreedInfo {
                name: "Seahorse",
                blurb: "Should be back in the water after about three laps.",
                top_speed: 27.0,
                accel: 12.5,
                handling: 3.3,
                health: 75.0,
                gut: 1.2,
                scale: 0.95,
                coat: Color::srgb(0.95, 0.45, 0.12),
                mane: Color::srgb(0.95, 0.75, 0.3),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Raptor => BreedInfo {
                name: "Horse",
                blurb: "Horse.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 1.0,
                coat: Color::srgb(0.55, 0.4, 0.25),
                mane: Color::srgb(0.3, 0.2, 0.12),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Triceratops => BreedInfo {
                name: "Tricera-Hoss",
                blurb: "Has been doing this for some time.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 1.1,
                coat: Color::srgb(0.55, 0.42, 0.3),
                mane: Color::srgb(0.5, 0.3, 0.6),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Alpaca => BreedInfo {
                name: "Alpaca",
                blurb: "Prefers not to be compared to the llama.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 0.95,
                coat: Color::srgb(0.92, 0.85, 0.72),
                mane: Color::srgb(0.85, 0.75, 0.6),
                big_ears: true,
                stripes,
                antlers,
            },
            Breed::Giraffe => BreedInfo {
                name: "Giraffe",
                blurb: "A horse, continued.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 1.0,
                coat: Color::srgb(0.5, 0.3, 0.14),
                mane: Color::srgb(0.36, 0.18, 0.08),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Long => BreedInfo {
                name: "Long Horse",
                blurb: "Seats two. Neither is in charge.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 1.0,
                coat: Color::srgb(0.6, 0.32, 0.15),
                mane: Color::srgb(0.95, 0.88, 0.7),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Greaser => BreedInfo {
                name: "Greaser",
                blurb: "The hair arrives first. The horse follows.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 1.0,
                coat: Color::srgb(0.045, 0.04, 0.045),
                mane: Color::srgb(0.02, 0.02, 0.025),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Bull => BreedInfo {
                name: "Bull",
                blurb: "Applied under a different name.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 1.0,
                coat: Color::srgb(0.3, 0.16, 0.09),
                mane: Color::srgb(0.1, 0.06, 0.04),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Skater => BreedInfo {
                name: "Skateboard Horse",
                blurb: "No legs. Two skateboards. Has never once fallen off.",
                top_speed: 29.5, accel: 9.5, handling: 2.9, health: 85.0, gut: 1.0, scale: 1.0,
                coat: Color::srgb(0.62, 0.42, 0.24),
                mane: Color::srgb(0.2, 0.12, 0.06),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Costume => BreedInfo {
                name: "Real Horse",
                blurb: "Please do not check.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 1.0,
                coat: Color::srgb(0.5, 0.3, 0.15),
                mane: Color::srgb(0.12, 0.07, 0.04),
                big_ears: false,
                stripes,
                antlers,
            },
            Breed::Shiba => BreedInfo {
                name: "Good Boy",
                blurb: "Thinks this is a walk.",
                top_speed: 28.2, accel: 11.1, handling: 2.55, health: 94.0, gut: 1.0, scale: 0.9,
                coat: Color::srgb(0.85, 0.5, 0.2),
                mane: Color::srgb(0.95, 0.9, 0.8),
                big_ears: false,
                stripes,
                antlers,
            },
        }
    }
}

/// Everything the race simulation needs to know about a horse's abilities.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct HorseStats {
    pub top_speed: f32,
    pub accel: f32,
    pub handling: f32,
    pub max_health: f32,
    pub max_energy: f32,
    pub energy_regen: f32,
    pub spur_damage: f32,
    pub spur_power: f32,
    /// How much faster than a gallop the carrot makes you (0.4 = 1.4 times).
    pub carrot_power: f32,
    pub gut: f32,
    pub rocket_time: f32,
    pub fart_scale: f32,
    pub scale: f32,
    pub buffalo_time: f32,
    pub buffalo_recharge: f32,
    /// 0 = locked.
    pub kick_recharge: f32,
    /// Seconds between spurs.
    pub spur_cooldown: f32,
    /// Multiplier on wall-crash damage.
    pub wall_damage: f32,
    /// Health regained per second.
    pub health_regen: f32,
    /// Equipped weapon (WEAPON_NAMES index).
    #[serde(default)]
    pub weapon: u8,
    /// Damage multiplier from armour (vest): bullets, everything else.
    #[serde(default = "one2")]
    pub armor: [f32; 2],
    #[serde(default = "three")]
    pub spur_max: u8,
    /// Multiplier on points scored by hurting rivals.
    #[serde(default = "one")]
    pub bounty: f32,
    /// Parts bolted to the horse, by level: see RIG_*.
    #[serde(default)]
    pub rig: [u8; RIG],
    /// AI riders only: driving skill 0..1 (racing line, corner speed, jump timing, item and boost smarts).
    #[serde(default)]
    pub ai_skill: f32,
    /// What [Q] turns you into: a FORM_* picked for free in the menus.
    #[serde(default)]
    pub form: u8,
    /// Drift grip from the Saddle: tighter slides (added to handling's drift quality).
    #[serde(default)]
    pub drift_grip: f32,
    /// Drift boost charge rate from Sneakers (1 = stock): the boost tiers come sooner.
    #[serde(default = "one")]
    pub drift_charge: f32,
    /// Saddle Bags: carry a second item.
    #[serde(default)]
    pub bags: bool,
    /// Jousting Pole level: your bumps shove harder.
    #[serde(default)]
    pub joust: u8,
    /// Nerves (Blinders): 0 = jumpy, up to 0.75 = barely notices a tumbleweed.
    #[serde(default)]
    pub calm: f32,
}

pub const FORM_NONE: u8 = 0;
pub const FORM_BUFFALO: u8 = 1;
pub const FORM_RHINO: u8 = 2;
pub const FORM_TREX: u8 = 3;
pub const FORM_MOOSE: u8 = 4;
pub const FORM_TRAIN: u8 = 5;
pub const FORM_NAMES: [&str; 6] = ["Nothing", "Cape Buffalo", "Rhino", "T-Rex", "Moose", "Steam Train"];
/// The transformation picked in the menus (free, all the same); new runs start with it.
pub static CHOSEN_FORM: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(FORM_BUFFALO);

fn one() -> f32 {
    1.0
}
fn one2() -> [f32; 2] {
    [1.0, 1.0]
}
fn three() -> u8 {
    3
}

/// Share of the breed's top speed you gallop at, after `l` points of Top Speed.
pub fn gallop(l: f32) -> f32 {
    0.92 + 0.025 * l
}

impl HorseStats {
    /// How much running into things hurts (a Cow Catcher helps).
    pub fn ram(&self) -> f32 {
        1.0 - 0.2 * self.rig[RIG_CATCHER].min(4) as f32
    }

    pub fn base(b: Breed) -> Self {
        let i = b.info();
        // Every breed rides the same: the breed is the look. All the difference comes from upgrades.
        let lean = |_v: f32, mean: f32| mean;
        HorseStats {
            top_speed: lean(i.top_speed, 28.2),
            accel: lean(i.accel, 6.9),
            handling: lean(i.handling, 1.9),
            max_health: lean(i.health, 94.0),
            max_energy: 100.0,
            energy_regen: 5.6,
            spur_damage: 20.0,
            spur_power: 1.0,
            carrot_power: 0.4,
            gut: i.gut,
            rocket_time: 3.0,
            fart_scale: 1.0,
            // every breed the same size, same hitbox
            scale: 1.0,
            buffalo_time: 4.0,
            buffalo_recharge: 30.0,
            kick_recharge: 20.0,
            spur_cooldown: 5.5,
            wall_damage: 1.0,
            health_regen: 1.0,
            weapon: 0,
            armor: [1.0, 1.0],
            spur_max: 3,
            bounty: 1.0,
            rig: [0; RIG],
            ai_skill: 0.6,
            form: FORM_NONE,
            drift_grip: 0.0,
            drift_charge: 1.0,
            bags: false,
            joust: 0,
            calm: 0.0,
        }
    }
}

// ---------------------------------------------------------------- rider look (customisable, saved to disk)

pub const SKIN_TONES: [[f32; 3]; 7] = [
    [0.98, 0.84, 0.72], [0.94, 0.74, 0.58], [0.85, 0.62, 0.44], [0.7, 0.48, 0.32], [0.52, 0.34, 0.22], [0.36, 0.23, 0.15], [0.55, 0.85, 0.45],
];
pub const SKIN_NAMES: [&str; 7] = ["Pale", "Fair", "Tan", "Olive", "Brown", "Deep", "Sick (green)"];
pub const CLOTH: [[f32; 3]; 16] = [
    [0.85, 0.12, 0.1], [0.15, 0.4, 0.85], [0.95, 0.78, 0.15], [0.55, 0.22, 0.72], [0.1, 0.62, 0.45], [0.95, 0.45, 0.1],
    [0.93, 0.92, 0.88], [0.12, 0.12, 0.13], [0.45, 0.3, 0.18], [0.2, 0.28, 0.5], [0.9, 0.45, 0.65], [0.4, 0.5, 0.25],
    [0.5, 0.95, 0.15], [0.45, 0.8, 0.95], [0.4, 0.04, 0.1], [0.85, 0.62, 0.15],
];
pub const CLOTH_NAMES: [&str; 16] = ["Red", "Blue", "Yellow", "Purple", "Teal", "Orange", "White", "Black", "Brown", "Denim", "Pink", "Olive", "Hazard lime", "Sky", "Wine", "Gold-ish"];
pub const HAIR_COLORS: [[f32; 3]; 10] = [
    [0.06, 0.04, 0.03], [0.28, 0.16, 0.08], [0.55, 0.36, 0.18], [0.85, 0.68, 0.38], [0.62, 0.2, 0.08], [0.7, 0.7, 0.72], [0.2, 0.5, 0.95], [0.95, 0.95, 0.92], [0.95, 0.3, 0.6], [0.3, 0.8, 0.2],
];
pub const HAIR_NAMES: [&str; 10] = ["Black", "Dark brown", "Brown", "Blond", "Ginger", "Grey", "Blue (bold)", "White", "Pink (bolder)", "Green (why)"];
pub const HAT_COLORS: [[f32; 3]; 7] = [
    [0.42, 0.26, 0.12], [0.22, 0.14, 0.08], [0.08, 0.08, 0.09], [0.9, 0.88, 0.82], [0.75, 0.6, 0.38], [0.5, 0.1, 0.1], [0.9, 0.3, 0.65],
];
pub const HAT_COLOR_NAMES: [&str; 7] = ["Saddle", "Chocolate", "Black", "Cream", "Straw", "Oxblood", "Rodeo pink"];
pub const HATS: [&str; 16] = ["Cowboy hat", "Ten-gallon", "Bowler", "Top hat", "Sombrero", "No hat", "Traffic cone", "Propeller beanie", "Viking helmet", "Crown", "Chef's hat", "Fez", "Bucket", "Party hat", "Halo", "Saucepan"];
pub const STACHES: [&str; 8] = ["Clean shaven", "Handlebar", "Walrus", "Big beard", "Chevron", "Mutton chops", "Goatee", "Wizard beard"];
pub const FACES: [&str; 8] = ["Just a face", "Sunglasses", "Eyepatch", "Monocle", "3D glasses", "Clown nose", "Very large nose", "Ski goggles"];
pub const BACKS: [&str; 7] = ["Nothing", "Cape", "Guitar", "Angel wings", "Jetpack (empty)", "Turtle shell", "Two swords"];
pub const HEADS: [&str; 4] = ["Regular", "Large", "Enormous", "Tiny"];

/// What your cowboy looks like. Indices into the palettes above.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct RiderLook {
    pub skin: u8,
    pub shirt: u8,
    pub pants: u8,
    pub hair: u8,
    pub hat: u8,
    pub hat_color: u8,
    pub stache: u8,
    /// 0 = no bandana, otherwise CLOTH index + 1.
    pub bandana: u8,
    /// 0 = cowboy, 1 = cowgirl (which rider model).
    #[serde(default)]
    pub body: u8,
    /// What's on the face, on the back, and how big the head is.
    #[serde(default)]
    pub face: u8,
    #[serde(default)]
    pub back: u8,
    #[serde(default)]
    pub head: u8,
    /// Which shade your horse comes in. It travels with the rider, so it's the same horse on every screen all run.
    #[serde(default)]
    pub coat: u8,
}

pub const BODIES: [&str; 4] = ["Cowboy", "Cowgirl", "Hot dog suit", "Hobbit"];
/// The bodies that are a whole outfit of their own.
pub const BODY_HOTDOG: u8 = 2;
pub const BODY_HOBBIT: u8 = 3;

impl Default for RiderLook {
    fn default() -> Self {
        RiderLook { skin: 1, shirt: 0, pants: 9, hair: 1, hat: 0, hat_color: 0, stache: 1, bandana: 1, body: 0, face: 0, back: 0, head: 0, coat: 0 }
    }
}

/// The customisation menu's rows: (label, number of choices).
pub const LOOK_ROWS: [(&str, usize); 12] = [
    ("Body", BODIES.len()),
    ("Skin", SKIN_TONES.len()),
    ("Shirt", CLOTH.len()),
    ("Trousers", CLOTH.len()),
    ("Hair / facial hair colour", HAIR_COLORS.len()),
    ("Hat", HATS.len()),
    ("Hat colour", HAT_COLORS.len()),
    ("Moustache", STACHES.len()),
    ("Bandana", CLOTH.len() + 1),
    ("Face", FACES.len()),
    ("On your back", BACKS.len()),
    ("Head", HEADS.len()),
];

fn rgb(c: [f32; 3]) -> Color {
    Color::srgb(c[0], c[1], c[2])
}

impl RiderLook {
    pub fn get(&self, row: usize) -> u8 {
        [self.body, self.skin, self.shirt, self.pants, self.hair, self.hat, self.hat_color, self.stache, self.bandana, self.face, self.back, self.head][row]
    }
    pub fn set(&mut self, row: usize, v: u8) {
        let f = [&mut self.body, &mut self.skin, &mut self.shirt, &mut self.pants, &mut self.hair, &mut self.hat, &mut self.hat_color, &mut self.stache, &mut self.bandana, &mut self.face, &mut self.back, &mut self.head];
        *f.into_iter().nth(row).unwrap() = v;
    }
    pub fn value_name(&self, row: usize) -> String {
        let v = self.get(row) as usize;
        match row {
            0 => BODIES[v].into(),
            1 => SKIN_NAMES[v].into(),
            2 | 3 => CLOTH_NAMES[v].into(),
            4 => HAIR_NAMES[v].into(),
            5 => HATS[v].into(),
            6 => HAT_COLOR_NAMES[v].into(),
            7 => STACHES[v].into(),
            9 => FACES[v].into(),
            10 => BACKS[v].into(),
            11 => HEADS[v].into(),
            _ => if v == 0 { "None".into() } else { CLOTH_NAMES[v - 1].into() },
        }
    }
    /// Keeps a look received over the network (or from an old save) inside the palettes.
    pub fn sanitized(mut self) -> Self {
        for (row, (_, n)) in LOOK_ROWS.iter().enumerate() {
            let v = self.get(row);
            self.set(row, v % *n as u8);
        }
        self
    }
    pub fn random(rng: &mut impl rand::Rng) -> Self {
        let mut l = RiderLook { coat: rng.gen(), ..default() };
        for (row, (_, n)) in LOOK_ROWS.iter().enumerate() {
            l.set(row, rng.gen_range(0..*n) as u8);
        }
        // Mostly sensible people; the occasional green one.
        if l.skin == 6 && rng.gen_bool(0.7) {
            l.skin = rng.gen_range(0..6);
        }
        if l.hair == 6 && rng.gen_bool(0.6) {
            l.hair = rng.gen_range(0..6);
        }
        // most people's heads are the usual size, with nothing strapped to them
        if rng.gen_bool(0.8) {
            l.head = 0;
        }
        if rng.gen_bool(0.65) {
            l.face = 0;
        }
        if rng.gen_bool(0.65) {
            l.back = 0;
        }
        // the outfits are rare (and the hobbit is somebody in particular)
        if l.body >= BODY_HOTDOG {
            l.body = if rng.gen_bool(0.06) { BODY_HOTDOG } else { rng.gen_range(0..2) };
        }
        // cowgirls mostly skip the handlebar moustache
        if l.body == 1 && rng.gen_bool(0.85) {
            l.stache = 0;
        }
        l
    }
    pub fn skin_c(&self) -> Color {
        rgb(SKIN_TONES[self.skin as usize % SKIN_TONES.len()])
    }
    pub fn shirt_c(&self) -> Color {
        rgb(CLOTH[self.shirt as usize % CLOTH.len()])
    }
    pub fn pants_c(&self) -> Color {
        rgb(CLOTH[self.pants as usize % CLOTH.len()])
    }
    pub fn hair_c(&self) -> Color {
        rgb(HAIR_COLORS[self.hair as usize % HAIR_COLORS.len()])
    }
    pub fn hat_c(&self) -> Color {
        rgb(HAT_COLORS[self.hat_color as usize % HAT_COLORS.len()])
    }
    /// What the outfits need underneath: no hat on a hot dog, curls and bare feet on a hobbit.
    pub fn dressed(&self) -> Self {
        match self.body {
            BODY_HOTDOG => RiderLook { hat: 5, back: 0, head: 0, ..*self },
            BODY_HOBBIT => RiderLook { hat: 5, back: 0, head: 0, face: 0, stache: 0, bandana: 0, shirt: 6, pants: 8, ..*self },
            _ => *self,
        }
    }
    pub fn head_size(&self) -> f32 {
        [1.0, 1.35, 1.9, 0.65][self.head as usize % HEADS.len()]
    }
    pub fn bandana_c(&self) -> Option<Color> {
        (self.bandana > 0).then(|| rgb(CLOTH[(self.bandana as usize - 1) % CLOTH.len()]))
    }

    fn path() -> std::path::PathBuf {
        let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("."));
        base.join("Horse").join("rider.bin")
    }
    pub fn load() -> Self {
        // (rolled once each time the game starts)
        static COAT: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
        std::fs::read(Self::path()).ok().map(|mut b| {
            // older saves are shorter: whatever's missing is 0
            b.extend([0; 16]);
            b
        }).and_then(|b| bincode::deserialize::<RiderLook>(&b).ok()).map(|l| RiderLook { coat: *COAT.get_or_init(rand::random), ..l.sanitized() }).unwrap_or_default()
    }
    pub fn save(&self) {
        let p = Self::path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(b) = bincode::serialize(self) {
            let _ = std::fs::write(p, b);
        }
    }
}

/// How big and nasty the rider's spurs look: 1.0 stock, shrinking with Gentle Spurs upgrades.
pub fn spur_size(st: &HorseStats) -> f32 {
    (st.spur_damage / 20.0).clamp(0.25, 1.2)
}

// ---------------------------------------------------------------- upgrades

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Money,
    Skill,
}

pub struct UpgradeDef {
    pub name: &'static str,
    pub desc: &'static str,
    pub currency: Currency,
    pub base_cost: u32,
    pub max: u8,
}

pub const NUM_UPGRADES: usize = 16;
/// Where every skill stat starts (out of 15).
pub const BASE_LEVEL: u8 = 3;
pub const UP_CARROT: usize = 0;
pub const UP_TOP_SPEED: usize = 1;
pub const UP_HEALTH: usize = 2;
pub const UP_SPURS: usize = 3;
pub const UP_HANDLING: usize = 4;
pub const UP_BUFFALO: usize = 5;
pub const UP_ACCEL: usize = 6;
/// Car parts for horses: the first of them, and how many there are.
pub const UP_RIG: usize = 7;
pub const RIG: usize = 4;
pub const RIG_SPOILER: usize = 0;
pub const RIG_PIPES: usize = 1;
pub const RIG_WHEELS: usize = 2;
pub const RIG_CATCHER: usize = 3;
pub const UP_BOUNTY: usize = 11;
pub const UP_SADDLE: usize = 12;
pub const UP_SNEAKERS: usize = 13;
pub const UP_BLINDERS: usize = 14;
pub const UP_JOUST: usize = 15;

pub const UPGRADES: [UpgradeDef; NUM_UPGRADES] = [
    UpgradeDef { name: "Carrot", desc: "Faster, longer carrot boosts, and the bar refills quicker.", currency: Currency::Skill, base_cost: 1, max: 15 },
    UpgradeDef { name: "Top Speed", desc: "Faster flat-out. A faster gallop, and everything that boosts it.", currency: Currency::Skill, base_cost: 1, max: 15 },
    UpgradeDef { name: "Health", desc: "More max health. Takes more hits to knock you off.", currency: Currency::Skill, base_cost: 1, max: 15 },
    UpgradeDef { name: "Spur Power", desc: "Spurs take you further past your gallop.", currency: Currency::Skill, base_cost: 1, max: 15 },
    UpgradeDef { name: "Handling", desc: "Sharper steering. Drifts are tighter and keep your speed.", currency: Currency::Skill, base_cost: 1, max: 15 },
    UpgradeDef { name: "Transformation", desc: "Your [Q] transformation lasts longer and recharges faster.", currency: Currency::Skill, base_cost: 1, max: 15 },
    UpgradeDef { name: "Acceleration", desc: "Gets up to speed faster.", currency: Currency::Skill, base_cost: 1, max: 15 },
    UpgradeDef {
        name: "Spoiler",
        desc: "Adds downforce. The horse had plenty. Slipstreams catch you from further back and kick in sooner.",
        currency: Currency::Money,
        base_cost: 180,
        max: 4,
    },
    UpgradeDef {
        name: "Exhaust Pipes",
        desc: "Chrome. Connected to the horse. Boosts from pads, drifts and slipstreams last longer.",
        currency: Currency::Money,
        base_cost: 220,
        max: 4,
    },
    UpgradeDef {
        name: "Training Wheels",
        desc: "The horse is insulted but steadier. You get going again sooner after a hit.",
        currency: Currency::Money,
        base_cost: 200,
        max: 4,
    },
    UpgradeDef {
        name: "Cow Catcher",
        desc: "Catches cows. Cows, fences and road signs hurt less and barely slow you down.",
        currency: Currency::Money,
        base_cost: 140,
        max: 4,
    },
    UpgradeDef {
        name: "Bounty Hunter",
        desc: "Wanted posters pay out. +60% points for hurting rivals per level.",
        currency: Currency::Money,
        base_cost: 300,
        max: 4,
    },
    UpgradeDef {
        name: "Saddle",
        desc: "A proper saddle: you sit the drift instead of sliding off it. Tighter drifts per level.",
        currency: Currency::Money,
        base_cost: 220,
        max: 5,
    },
    UpgradeDef {
        name: "Sneakers",
        desc: "Horseshoes, but they're sneakers. The drift boost charges up faster (+18% per level).",
        currency: Currency::Money,
        base_cost: 200,
        max: 5,
    },
    UpgradeDef {
        name: "Blinders",
        desc: "The horse can't see what's coming, so it doesn't flinch: calmer around tumbleweeds and snakes, +12 max health per level.",
        currency: Currency::Money,
        base_cost: 180,
        max: 5,
    },
    UpgradeDef {
        name: "Jousting Pole",
        desc: "A lance. Bumps shove much harder (+30% per level). Longer every level.",
        currency: Currency::Money,
        base_cost: 220,
        max: 5,
    },
];

/// Skill points for every race, wherever you finish.
pub const SP_PER_RACE: u32 = 2;

// ---------------------------------------------------------------- outfitter (clothes, guns, spurs)

/// What's in your hand when you press F.
pub const WEAPON_NAMES: [&str; 5] = ["Flintlock Pistol", "Scattergun", "Cavalry Sabre", "Dynamite Sticks", "Stun Grenades"];

pub struct GearDef {
    pub name: &'static str,
    pub desc: &'static str,
    pub price: u32,
    /// Some(weapon index) if this replaces the pistol.
    pub weapon: Option<u8>,
}

pub const NUM_GEAR: usize = 8;
pub const GEAR_BAGS: usize = 7;
pub const GEAR_VEST: usize = 0;
pub const GEAR_SILVER_SPURS: usize = 5;
pub const GEAR_GOLD_SPURS: usize = 6;

pub const GEAR: [GearDef; NUM_GEAR] = [
    GearDef { name: "Bulletproof Vest", desc: "Cast iron, under the shirt. Bullets do 60% less, everything else 20% less.", price: 450, weapon: None },
    GearDef { name: "Scattergun", desc: "Replaces the pistol. Wide spray of buckshot: brutal up close, useless far away.", price: 400, weapon: Some(1) },
    GearDef { name: "Cavalry Sabre", desc: "Replaces the pistol. Swing at whoever's right beside you. MASSIVE damage, arm's reach only.", price: 350, weapon: Some(2) },
    GearDef { name: "Dynamite Sticks", desc: "Replaces the pistol. Lob a lit stick ahead: big blast, hurts everyone near it.", price: 450, weapon: Some(3) },
    GearDef { name: "Stun Grenades", desc: "Replaces the pistol. Lob a flashbang: little damage, but everyone nearby is dazed and slowed.", price: 350, weapon: Some(4) },
    GearDef { name: "Silver Spurs", desc: "Polished. Jingly. One extra spur charge (4 total), and they come back 12% faster.", price: 300, weapon: None },
    GearDef { name: "Golden Rowels", desc: "Solid gold spurs. Two extra charges (5 total) and they come back 25% faster.", price: 700, weapon: None },
    GearDef { name: "Saddle Bags", desc: "Carry a second item. Pick one up with your hands full and it goes in the bag; use the first and it comes out.", price: 350, weapon: None },
];

pub fn upgrade_cost(i: usize, lvl: u8) -> u32 {
    let d = &UPGRADES[i];
    match d.currency {
        Currency::Money => d.base_cost * (lvl as u32 + 1),
        // first 10 levels of a stat cost 1 SP, the last 5 cost 2
        Currency::Skill => if lvl >= 10 { 2 } else { 1 },
    }
}

// ---------------------------------------------------------------- maps

pub struct MapDef {
    pub name: &'static str,
    /// Corner points (x, z, corner radius) of the track polygon; corners get rounded with that radius.
    /// The first edge (V0 -> V1) is the start/finish straight.
    pub poly: &'static [[f32; 3]],
    /// Peak height of the hills along the lap (metres; capped at a 9% grade).
    pub hills: f32,
    pub hill_phase: f32,
    /// Steepest allowed grade on the racing surface (rise / run).
    pub max_grade: f32,
    pub ground: Color,
    pub dirt: Color,
    pub sky: Color,
    pub light: f32,
    /// Deathmatch arena: one big round field, flat, no shortcuts, no ramp.
    pub arena: bool,
    /// Cloud Nine: a rocky pass up in the clouds. Everyone has wings the whole race, and it's fast.
    pub cloud: bool,
    /// Chariot race: a wider road with no shortcuts and no ramp.
    pub chariot: bool,
}

/// What kind of event a race is. The run picks one per race; plain races are the most common.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum GameMode {
    Race,
    /// A normal race, but every 12 s whoever is in last place is knocked out.
    Eliminator,
    /// The arena: chariots, guns and nasty items, last one standing wins.
    Deathmatch,
    /// Everyone pulls a chariot, very fast: whips for spurs, rockets for carrots, no transformations.
    Chariot,
}

impl GameMode {
    /// Deathmatches are fought in chariots too.
    pub fn chariots(self) -> bool {
        matches!(self, GameMode::Chariot | GameMode::Deathmatch)
    }
}

/// The deathmatch arena: the Dust Bowl, a big round field of dirt (see track::ARENA_R). The loop here is only used to lay things out.
pub fn arena_map() -> MapDef {
    MapDef {
        name: "The Dust Bowl (DEATHMATCH)",
        poly: &[[0.0, -90.0, 55.0], [90.0, 0.0, 55.0], [0.0, 90.0, 55.0], [-90.0, 0.0, 55.0]],
        hills: 0.0, hill_phase: 0.0, max_grade: 0.03,
        ground: Color::srgb(0.7, 0.58, 0.38),
        dirt: Color::srgb(0.72, 0.5, 0.32),
        sky: Color::srgb(0.95, 0.72, 0.5),
        light: 1.05,
        arena: true,
        cloud: false,
        chariot: false,
    }
}

pub fn map_for(race_index: usize) -> MapDef {
    // Each track mixes long straights (top speed) with twisty sections (handling + drifting) and
    // real climbs and descents. Polygons run counter-clockwise; the first edge is the start straight.
    match race_index % 6 {
        5 => MapDef {
            // the finale: a mountain pass up in the clouds, wings for everyone
            name: "Cloud Nine",
            poly: &[
                [-700.0, -180.0, 110.0], [500.0, -180.0, 110.0], [700.0, 40.0, 90.0], [420.0, 240.0, 80.0], [120.0, 120.0, 70.0],
                [-160.0, 280.0, 80.0], [-480.0, 160.0, 70.0], [-760.0, 260.0, 90.0], [-820.0, 20.0, 90.0],
            ],
            hills: 95.0, hill_phase: 1.1, max_grade: 0.22,
            ground: Color::srgb(0.5, 0.45, 0.46),
            dirt: Color::srgb(0.6, 0.53, 0.49),
            sky: Color::srgb(0.45, 0.7, 1.0),
            light: 1.2,
            arena: false,
            cloud: true,
            chariot: false,
        },
        0 => MapDef {
            name: "Meadow Downs",
            poly: &[
                [-650.0, -200.0, 90.0], [450.0, -200.0, 90.0], [640.0, -110.0, 60.0], [520.0, 20.0, 45.0], [680.0, 160.0, 60.0],
                [480.0, 270.0, 70.0], [180.0, 180.0, 50.0], [-60.0, 300.0, 55.0], [-330.0, 190.0, 50.0], [-560.0, 290.0, 70.0],
                [-720.0, 120.0, 70.0], [-590.0, -20.0, 45.0],
            ],
            hills: 45.0, hill_phase: 0.4, max_grade: 0.14,
            ground: Color::srgb(0.33, 0.6, 0.25),
            dirt: Color::srgb(0.62, 0.46, 0.3),
            sky: Color::srgb(0.55, 0.78, 0.98),
            light: 1.0,
            arena: false,
            cloud: false,
            chariot: false,
        },
        1 => MapDef {
            name: "Bean Valley Speedway",
            poly: &[
                [-720.0, -130.0, 95.0], [-40.0, -130.0, 40.0], [30.0, -70.0, 30.0], [100.0, -130.0, 40.0], [720.0, -130.0, 95.0],
                [720.0, 140.0, 95.0], [120.0, 140.0, 40.0], [50.0, 80.0, 30.0], [-20.0, 140.0, 40.0], [-720.0, 140.0, 95.0],
            ],
            hills: 32.0, hill_phase: 2.0, max_grade: 0.11,
            ground: Color::srgb(0.85, 0.7, 0.45),
            dirt: Color::srgb(0.7, 0.4, 0.25),
            sky: Color::srgb(0.98, 0.8, 0.6),
            light: 1.1,
            arena: false,
            cloud: false,
            chariot: false,
        },
        2 => MapDef {
            // the mountain course: one long switchback climb to the pass, then a screaming descent
            name: "Dead Man's Pass",
            poly: &[
                [-600.0, -250.0, 70.0], [350.0, -250.0, 60.0], [520.0, -140.0, 50.0], [380.0, -40.0, 40.0], [560.0, 60.0, 45.0],
                [420.0, 170.0, 40.0], [600.0, 260.0, 60.0], [300.0, 330.0, 50.0], [60.0, 240.0, 45.0], [-120.0, 330.0, 50.0],
                [-380.0, 240.0, 55.0], [-520.0, 320.0, 60.0], [-700.0, 150.0, 70.0], [-560.0, 0.0, 45.0], [-700.0, -130.0, 55.0],
            ],
            hills: 100.0, hill_phase: 4.4, max_grade: 0.18,
            ground: Color::srgb(0.42, 0.46, 0.36),
            dirt: Color::srgb(0.52, 0.44, 0.36),
            sky: Color::srgb(0.6, 0.74, 0.94),
            light: 0.95,
            arena: false,
            cloud: false,
            chariot: false,
        },
        3 => MapDef {
            name: "Haunted Hayfield",
            poly: &[
                [-600.0, -240.0, 80.0], [300.0, -240.0, 60.0], [450.0, -150.0, 40.0], [330.0, -60.0, 35.0], [480.0, 30.0, 40.0],
                [620.0, -60.0, 50.0], [700.0, 120.0, 60.0], [450.0, 250.0, 55.0], [150.0, 150.0, 40.0], [-50.0, 260.0, 45.0],
                [-300.0, 160.0, 40.0], [-480.0, 260.0, 55.0], [-680.0, 120.0, 60.0], [-520.0, -40.0, 40.0], [-680.0, -150.0, 50.0],
            ],
            hills: 50.0, hill_phase: 3.3, max_grade: 0.15,
            ground: Color::srgb(0.2, 0.25, 0.18),
            dirt: Color::srgb(0.4, 0.3, 0.2),
            sky: Color::srgb(0.18, 0.12, 0.28),
            light: 0.7,
            arena: false,
            cloud: false,
            chariot: false,
        },
        _ => MapDef {
            name: "The Neigh-tional Championship",
            poly: &[
                [-760.0, -220.0, 90.0], [300.0, -220.0, 80.0], [520.0, -140.0, 50.0], [420.0, -20.0, 40.0], [600.0, 60.0, 50.0],
                [780.0, 10.0, 60.0], [800.0, 200.0, 70.0], [500.0, 300.0, 60.0], [300.0, 200.0, 40.0], [120.0, 300.0, 45.0],
                [-150.0, 220.0, 40.0], [-300.0, 320.0, 50.0], [-560.0, 240.0, 55.0], [-460.0, 100.0, 40.0], [-640.0, 20.0, 45.0],
                [-800.0, -80.0, 60.0],
            ],
            hills: 60.0, hill_phase: 5.0, max_grade: 0.16,
            ground: Color::srgb(0.3, 0.62, 0.3),
            dirt: Color::srgb(0.75, 0.6, 0.4),
            sky: Color::srgb(0.4, 0.7, 1.0),
            light: 1.0,
            arena: false,
            cloud: false,
            chariot: false,
        },
    }
}
// ---------------------------------------------------------------- run state

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Standing {
    /// Human player slot (255 = AI). Used to find 'you' in networked standings.
    pub slot: u8,
    pub name: String,
    pub breed: Breed,
    pub time: Option<f32>,
    pub is_player: bool,
    /// Race points (damage + knockdowns + finishing bonus). Points decide the payout.
    #[serde(default)]
    pub score: u32,
    /// Knocked out before the end.
    #[serde(default)]
    pub out: bool,
}

#[derive(Clone, Default)]
pub struct RaceResult {
    pub map_name: String,
    pub standings: Vec<Standing>,
    pub player_place: usize,
    pub place_money: u32,
    pub place_sp: u32,
    pub farts_on_rivals: u32,
    pub traps_sprung: u32,
    pub shots_hit: u32,
    pub falls: u32,
    pub total_money: i64,
    /// Extra share of cash from dancing.
    pub style: f32,
    pub points: u32,
    pub combat_points: u32,
    pub strike: bool,
    pub bet_staked: u32,
    pub bet_paid: u32,
}

#[derive(Resource)]
pub struct Run {
    pub breed: Breed,
    pub money: u32,
    pub skill_points: u32,
    pub levels: [u8; NUM_UPGRADES],
    pub race_index: usize,
    pub strikes: u32,
    pub last: Option<RaceResult>,
    pub placings: Vec<usize>,
    /// Your cowboy's appearance (persists across runs; saved to disk).
    pub look: RiderLook,
    /// Outfitter purchases, and which weapon is in hand.
    pub owned: [bool; NUM_GEAR],
    pub weapon: u8,
    /// Equipped [Q] transformation (FORM_*).
    pub form: u8,
    /// Quick play from the menu: one race in this mode, then the run is over.
    pub solo: Option<GameMode>,
    /// Staked with the bookie on the next race: [you win, you finish in the top 5].
    pub bets: [u32; 2],
    /// Per-run seed for picking each race's mode.
    pub seed: u32,
    /// The track and event of the next race (picked at the fork after each race).
    pub track: usize,
    pub next_mode: GameMode,
    /// Tracks already raced this run (the forks prefer new ones).
    pub played: Vec<usize>,
}

impl Default for Run {
    fn default() -> Self {
        Run {
            breed: Breed::Mustang,
            money: 0,
            skill_points: 0,
            // every skill stat starts at level 3 of 15
            levels: std::array::from_fn(|i| if UPGRADES[i].currency == Currency::Skill { BASE_LEVEL } else { 0 }),
            race_index: 0,
            strikes: 0,
            last: None,
            placings: vec![],
            look: RiderLook::load(),
            owned: [false; NUM_GEAR],
            weapon: 0,
            form: CHOSEN_FORM.load(std::sync::atomic::Ordering::Relaxed),
            solo: None,
            bets: [0; 2],
            seed: rand::random(),
            track: 0,
            next_mode: GameMode::Race,
            played: vec![],
        }
    }
}

impl Run {
    pub fn fresh(breed: Breed) -> Self {
        Run { breed, ..default() }
    }

    /// This race's mode: whatever the fork picked (the first race and the finale are plain races).
    pub fn mode(&self, _online: bool) -> GameMode {
        if let Some(m) = self.solo {
            return m;
        }
        // test runs: HORSE_MODE=race|elim|dm|chariot
        match std::env::var("HORSE_MODE").as_deref() {
            Ok("dm") => return GameMode::Deathmatch,
            Ok("chariot") => return GameMode::Chariot,
            Ok("elim") => return GameMode::Eliminator,
            Ok("race") => return GameMode::Race,
            _ => {}
        }
        self.next_mode
    }

    /// Which world the next race is in (0-based).
    pub fn world(&self) -> usize {
        (self.race_index / RACES_PER_WORLD).min(WORLD_NAMES.len() - 1)
    }

    /// The shop before this race is a trading post (cash can be spent): the first race of every world after the first.
    pub fn hub_due(&self) -> bool {
        self.race_index > 0 && self.race_index < RACES_PER_RUN && self.race_index % RACES_PER_WORLD == 0
    }

    /// The race number (1-based) after which the next trading post opens, if there is one this run.
    pub fn next_hub_after(&self) -> Option<usize> {
        let n = (self.race_index / RACES_PER_WORLD + 1) * RACES_PER_WORLD;
        (n < RACES_PER_RUN).then_some(n)
    }

    /// The fork before the next race: two roads, each a track and an event. Unraced tracks come
    /// first; the finale is always Cloud Nine.
    pub fn route_options(&self, rng: &mut impl rand::Rng) -> Vec<RouteOpt> {
        use rand::seq::SliceRandom;
        if self.race_index + 1 >= RACES_PER_RUN {
            return vec![RouteOpt { map: FINALE_MAP as u8, mode: GameMode::Race }];
        }
        let mut fresh: Vec<usize> = (0..FINALE_MAP).filter(|m| !self.played.contains(m)).collect();
        let mut old: Vec<usize> = (0..FINALE_MAP).filter(|m| self.played.contains(m)).collect();
        fresh.shuffle(rng);
        old.shuffle(rng);
        fresh.extend(old);
        let mut out: Vec<RouteOpt> = vec![];
        for m in fresh.into_iter().take(2) {
            // roughly: 45% races, 20% eliminators, 20% chariot races, 15% deathmatches, but the two roads differ
            let mut mode = GameMode::Race;
            for _ in 0..8 {
                mode = match rng.gen_range(0..100) {
                    0..=44 => GameMode::Race,
                    45..=64 => GameMode::Eliminator,
                    65..=84 => GameMode::Chariot,
                    _ => GameMode::Deathmatch,
                };
                if !out.iter().any(|o| o.mode == mode) {
                    break;
                }
            }
            out.push(RouteOpt { map: m as u8, mode });
        }
        out
    }

    /// Take a road: it becomes the next race.
    pub fn take_route(&mut self, o: RouteOpt) {
        self.track = o.map as usize;
        self.next_mode = o.mode;
        if o.mode != GameMode::Deathmatch && !self.played.contains(&self.track) {
            self.played.push(self.track);
        }
    }

    /// The bookie's price on you (to 1): [win, top 5]. Finish well and it shortens.
    pub fn bet_odds(&self) -> [f32; 2] {
        let avg = if self.placings.is_empty() { 9.0 } else { self.placings.iter().sum::<usize>() as f32 / self.placings.len() as f32 };
        let half = |x: f32| (x * 2.0).round() / 2.0;
        [half((0.5 + avg * 0.95).clamp(1.5, 12.0)), half((avg * 0.25).clamp(0.5, 3.0))]
    }

    pub fn is_over(&self) -> bool {
        self.race_index >= RACES_PER_RUN || self.strikes >= MAX_STRIKES
    }

    /// Levels of the parts bolted to the horse.
    pub fn rig(&self) -> [u8; RIG] {
        std::array::from_fn(|k| self.levels[UP_RIG + k])
    }

    pub fn player_stats(&self) -> HorseStats {
        let mut s = HorseStats::base(self.breed);
        // skill stats start at BASE_LEVEL; only the levels bought on top of that change anything
        let l = |i: usize| {
            let lv = self.levels[i] as f32;
            if UPGRADES[i].currency == Currency::Skill { (lv - BASE_LEVEL as f32).max(0.0) } else { lv }
        };
        s.max_energy += 10.0 * l(UP_CARROT);
        s.energy_regen += 1.1 * l(UP_CARROT);
        s.carrot_power += 0.02 * l(UP_CARROT);
        s.top_speed *= gallop(l(UP_TOP_SPEED));
        s.max_health += 9.0 * l(UP_HEALTH);
        s.spur_power += 0.08 * l(UP_SPURS);
        s.handling *= 1.0 + 0.055 * l(UP_HANDLING);
        s.buffalo_time += 0.3 * l(UP_BUFFALO);
        s.buffalo_recharge -= 1.2 * l(UP_BUFFALO);
        s.accel *= 1.0 + 0.08 * l(UP_ACCEL);
        s.bounty = 1.0 + 0.6 * l(UP_BOUNTY);
        s.rig = self.rig();
        s.weapon = self.weapon;
        s.form = self.form;
        s.drift_grip = 0.12 * l(UP_SADDLE);
        s.drift_charge = 1.0 + 0.18 * l(UP_SNEAKERS);
        s.max_health += 12.0 * l(UP_BLINDERS);
        s.calm = 0.15 * l(UP_BLINDERS);
        s.bags = self.owned[GEAR_BAGS];
        s.joust = self.levels[UP_JOUST];
        // Debug / test runs: HORSE_FORM=1 (buffalo) or 2 (pegasus) without buying it.
        if let Some(f) = std::env::var("HORSE_FORM").ok().and_then(|v| v.parse::<u8>().ok()) {
            s.form = f.min(FORM_TRAIN);
        }
        if self.owned[GEAR_VEST] {
            s.armor = [0.4, 0.8];
        }
        if self.owned[GEAR_GOLD_SPURS] {
            s.spur_max = 5;
            s.spur_cooldown *= 0.75;
        } else if self.owned[GEAR_SILVER_SPURS] {
            s.spur_max = 4;
            s.spur_cooldown *= 0.88;
        }
        s
    }
}


pub fn ordinal(n: usize) -> String {
    let suf = match n {
        1 => "st",
        2 => "nd",
        3 => "rd",
        _ => "th",
    };
    format!("{n}{suf}")
}

pub const RIVAL_NAMES: [&str; 20] = [
    "Dale Earnhoof",
    "Bucky McBuckface",
    "Trailer Park Tina",
    "Cousin Earl",
    "Whinnie the Pooh",
    "Tractor Tom",
    "Saddle Sore Sue",
    "Biscuit",
    "Sir Gallops-a-Lot",
    "Hay Girl",
    "Neigh Sayer",
    "Glue Stick",
    "Mane Event",
    "Horse Lorde",
    "Little Debbie",
    "Unstable Gary",
    "Colt 45 (Juice)",
    "Hoof Hearted",
    "Spaghetti Legs",
    "Mr. Clip-Clop",
];

/// What each rival says back when you shout: (name, phrase, pitch %, rate %, woman's voice).
/// Recorded by tools/make_rivals.ps1 into assets/voice/rivals/<index>.wav.
pub const RIVAL_PHRASES: [(&str, &str, i32, i32, bool); 23] = [
    ("Political Pete", "I will be looking into that.", -10, -10, false),
    ("Abraham Lincoln", "Four score and seven horses ago.", -35, -25, false),
    ("Dale Earnhoof", "Left.", -20, 10, false),
    ("Bucky McBuckface", "That is my legal name.", 25, 10, false),
    ("Trailer Park Tina", "I know your mother.", -20, 20, true),
    ("Cousin Earl", "We are related.", -45, -20, false),
    ("Whinnie the Pooh", "There was honey. There is not now.", 15, -30, false),
    ("Tractor Tom", "This is not a tractor.", -30, 0, false),
    ("Saddle Sore Sue", "I would like to stand.", 10, -10, true),
    ("Biscuit", "Biscuit.", 60, 0, true),
    ("Sir Gallops-a-Lot", "A lot.", -15, -25, false),
    ("Hay Girl", "Hay.", 25, -15, true),
    ("Neigh Sayer", "No.", -5, -10, false),
    ("Glue Stick", "I try not to think about the name.", 35, 25, false),
    ("Mane Event", "Please hold your applause.", 20, -5, true),
    ("Horse Lorde", "I am twelve percent royal.", -10, 5, true),
    ("Little Debbie", "I brought snacks.", 45, 15, true),
    ("Unstable Gary", "I am doing much better.", 10, 55, false),
    ("Colt 45 (Juice)", "It is juice.", -40, -35, false),
    ("Hoof Hearted", "Say it slowly.", 0, -20, false),
    ("Spaghetti Legs", "The legs are fine.", 50, 35, false),
    ("Mr. Clip-Clop", "Clip. Clop.", -25, 0, false),
    ("Hobbit on a Pony", "Have you had second breakfast?", 45, 15, false),
];

/// The commentator's title screen speech, looped. Recorded into assets/voice/intro/<index>.wav
/// by tools/make_voice_openai.ps1.
pub const INTRO_LINES: [&str; 52] = [
    "This here's a game about horse.",
    "Not a duck.",
    "Not spiders.",
    "Not dolphins.",
    "Not iguanas.",
    "Not a goose.",
    "Not bees.",
    "Not a raccoon.",
    "Not lobsters.",
    "Not a possum.",
    "Not penguins.",
    "Not a catfish.",
    "Not owls.",
    "Not an armadillo.",
    "Not hamsters.",
    "Not a walrus.",
    "Not turkeys.",
    "Not a skunk.",
    "Not crabs.",
    "Not a giraffe.",
    "Not worms.",
    "Not a beaver.",
    "Not bats.",
    "Not a hippopotamus.",
    "Not squirrels.",
    "Not an octopus.",
    "Not pigeons.",
    "Not a badger.",
    "Not frogs.",
    "Not a kangaroo.",
    "Not ants.",
    "Not an ostrich.",
    "Not sheep.",
    "Not a porcupine.",
    "Not eels.",
    "Not a gorilla.",
    "Not chickens.",
    "Not a tortoise.",
    "Not moths.",
    "Not a flamingo.",
    "Not sharks.",
    "Not a hedgehog.",
    "Not otters.",
    "Not a camel.",
    "Not snails.",
    "Not a parrot.",
    "Not pigs.",
    "Not an elephant.",
    "Not a jellyfish.",
    "Not crickets.",
    "Not a cat.",
    // (thrown in between animals now and then)
    "It's about horse.",
];
