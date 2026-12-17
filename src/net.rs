//! Networked multiplayer. Host-authoritative: the host runs the whole race simulation (AI included),
//! clients send their controls and render ~30 Hz snapshots with dead reckoning in between.
//!
//! Transport is renet. Direct-IP play uses renet_netcode over UDP; the `steam` feature adds Steam lobbies
//! and invites over Steam networking (see steam.rs), which is what the Steam release should use.

use std::collections::HashMap;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use renet::{ConnectionConfig, DefaultChannel, RenetClient, RenetServer, ServerEvent};
use renet_netcode::{ClientAuthentication, NetcodeClientTransport, NetcodeServerTransport, ServerAuthentication, ServerConfig};
use serde::{Deserialize, Serialize};

use crate::data::*;
use crate::race::*;
use crate::{AutoPlay, GameState};

pub const PORT: u16 = 5757;
const PROTOCOL_ID: u64 = 0x484f_5253_4500_0002;
pub const MAX_PLAYERS: usize = 6;

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum NetMode {
    #[default]
    Off,
    Host,
    Client,
}

/// What the breed screen asked the lobby to do.
#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum Intent {
    #[default]
    None,
    Host,
    Join,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LobbyPlayer {
    pub slot: u8,
    pub name: String,
    pub breed: Breed,
    pub stats: HorseStats,
    pub look: RiderLook,
    /// Catchphrase text (every machine voices it locally).
    pub phrase: String,
    pub ready: bool,
}

#[derive(Serialize, Deserialize)]
enum ClientMsg {
    Hello { name: String, breed: Breed, stats: HorseStats, look: RiderLook, phrase: String, version: u32 },
    Ready { breed: Breed, stats: HorseStats },
    Input(NetInput),
    /// T/Y pressed: None = my catchphrase, Some(i) = stock taunt i.
    Shout { taunt: Option<u8> },
    /// My vote at the fork in the road.
    Vote(u8),
}

#[derive(Serialize, Deserialize)]
enum ServerMsg {
    Welcome { slot: u8 },
    Lobby { players: Vec<LobbyPlayer> },
    StartRace { race_index: u32, roster: Vec<RosterEntry>, track: u8, mode: GameMode },
    /// The fork before race `race_index`: the roads to vote on.
    Route { race_index: u32, options: Vec<RouteOpt> },
    /// Who voted for which road: (slot, option).
    Votes(Vec<(u8, u8)>),
    /// The road the dice picked.
    RoutePick(u8),
    Snapshot(Snapshot),
    Callout { text: String, color: [f32; 4], secs: f32 },
    Feed(String),
    RaceOver(Vec<Standing>),
    Bye(String),
    Shout(Shout),
}

/// Someone shouted: their catchphrase (taunt None) or a stock taunt.
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Shout {
    pub slot: u8,
    pub taunt: Option<u8>,
}

const VERSION: u32 = 26;

/// The vote at the fork in the road between races. The host (or the offline game) rolls the pick,
/// weighted by votes; clients mirror it.
#[derive(Resource, Default)]
pub struct RouteVote {
    /// The race these roads lead to (Run::race_index when they were drawn).
    pub race_index: usize,
    pub options: Vec<RouteOpt>,
    /// (slot, option)
    pub votes: Vec<(u8, u8)>,
    pub picked: Option<u8>,
    /// Host: seconds since the roads were posted.
    pub clock: f32,
    /// Host: things to broadcast. Client: a vote to send.
    pub send_opts: bool,
    pub send_votes: bool,
    pub send_pick: bool,
    pub out_vote: Option<u8>,
}

impl RouteVote {
    pub fn cast(&mut self, slot: u8, k: u8) {
        if self.picked.is_some() || k as usize >= self.options.len() {
            return;
        }
        self.votes.retain(|v| v.0 != slot);
        self.votes.push((slot, k));
        self.send_votes = true;
    }

    /// Roll the road: each option's chance is its share of the votes (all equal if nobody voted).
    pub fn roll(&mut self, rng: &mut impl rand::Rng) -> u8 {
        let n = self.options.len().max(1);
        let w: Vec<usize> = (0..n).map(|k| self.votes.iter().filter(|v| v.1 as usize == k).count()).collect();
        let total: usize = w.iter().sum();
        let k = if total == 0 {
            rng.gen_range(0..n)
        } else {
            let mut r = rng.gen_range(0..total);
            let mut pick = 0;
            for (i, c) in w.iter().enumerate() {
                if r < *c {
                    pick = i;
                    break;
                }
                r -= c;
            }
            pick
        } as u8;
        self.picked = Some(k);
        self.send_pick = true;
        k
    }
}

#[derive(Resource, Default)]
pub struct Net {
    pub mode: NetMode,
    pub intent: Intent,
    slot: u8,
    pub players: Vec<LobbyPlayer>,
    pub status: String,
    pub join_addr: String,
    // host side
    pub inputs: HashMap<u8, NetInput>,
    pub seen_presses: HashMap<u8, [u8; 7]>,
    pub outgoing_snapshot: Option<Snapshot>,
    pub race_over: Option<Vec<Standing>>,
    pub host_ready: bool,
    client_slots: HashMap<u64, u8>,
    dropped: Vec<u8>,
    // client side
    pub my_presses: [u8; 7],
    pub outgoing_input: Option<NetInput>,
    pub incoming_snapshot: Option<Snapshot>,
    /// Slots of riders who just shouted (you included): nearby rivals answer back.
    pub shouted: Vec<u8>,
    /// Client: the latest UFO cow deliveries from the host, for the visuals.
    pub ufo_snap: Option<Vec<(u32, [f32; 3], Option<[f32; 3]>, f32)>>,
    client_race_over: Option<Vec<Standing>>,
    send_ready: Option<(Breed, HorseStats)>,
    pub waiting: bool,
    hello_sent: bool,
    /// Ask the pump to hang up and go back to the menu.
    pub leave: bool,
    input_timer: f32,
    /// Steam persona name when signed in to Steam.
    pub display_name: Option<String>,
    /// Online over Steam (lobby + P2P) rather than direct IP.
    pub via_steam: bool,
    /// Shouts by this machine's rider, to send.
    pub out_shouts: Vec<Shout>,
    /// Shouts by other riders, to play.
    pub in_shouts: Vec<Shout>,
    /// Client: item things from the latest snapshot, for items.rs to mirror.
    pub item_snap: Option<Vec<crate::items::ItemSnap>>,
    /// Host: last shout time per slot (spam limit).
    shout_t: HashMap<u8, f32>,
}

impl Net {
    pub fn is_client(&self) -> bool {
        self.mode == NetMode::Client
    }
    pub fn is_host(&self) -> bool {
        self.mode == NetMode::Host
    }
    pub fn active(&self) -> bool {
        self.mode != NetMode::Off
    }
    pub fn local_slot(&self) -> u8 {
        self.slot
    }
}

/// The same renet server/client run over either plain UDP (netcode) or Steam P2P networking.
enum ServerTx {
    Udp(NetcodeServerTransport),
    #[cfg(feature = "steam")]
    Steam(renet_steam::SteamServerTransport),
}

impl ServerTx {
    fn update(&mut self, dt: Duration, server: &mut RenetServer) {
        match self {
            ServerTx::Udp(t) => {
                if let Err(e) = t.update(dt, server) {
                    warn!("net transport: {e}");
                }
            }
            #[cfg(feature = "steam")]
            ServerTx::Steam(t) => t.update(server),
        }
    }
    fn send_packets(&mut self, server: &mut RenetServer) {
        match self {
            ServerTx::Udp(t) => t.send_packets(server),
            #[cfg(feature = "steam")]
            ServerTx::Steam(t) => t.send_packets(server),
        }
    }
    fn disconnect_all(&mut self, server: &mut RenetServer) {
        match self {
            ServerTx::Udp(t) => t.disconnect_all(server),
            #[cfg(feature = "steam")]
            ServerTx::Steam(t) => t.disconnect_all(server, true),
        }
    }
}

enum ClientTx {
    Udp(NetcodeClientTransport),
    #[cfg(feature = "steam")]
    Steam(renet_steam::SteamClientTransport),
}

impl ClientTx {
    fn update(&mut self, dt: Duration, client: &mut RenetClient) {
        match self {
            ClientTx::Udp(t) => {
                if let Err(e) = t.update(dt, client) {
                    warn!("net transport: {e}");
                }
            }
            #[cfg(feature = "steam")]
            ClientTx::Steam(t) => t.update(client),
        }
    }
    fn send_packets(&mut self, client: &mut RenetClient) {
        let r = match self {
            ClientTx::Udp(t) => t.send_packets(client).map_err(|e| e.to_string()),
            #[cfg(feature = "steam")]
            ClientTx::Steam(t) => t.send_packets(client).map_err(|e| e.to_string()),
        };
        if let Err(e) = r {
            warn!("net send: {e}");
        }
    }
    fn disconnect(&mut self) {
        match self {
            ClientTx::Udp(t) => t.disconnect(),
            #[cfg(feature = "steam")]
            ClientTx::Steam(t) => t.disconnect(),
        }
    }
}

#[derive(Resource)]
struct Server {
    server: RenetServer,
    transport: ServerTx,
}

#[derive(Resource)]
struct Client {
    client: RenetClient,
    transport: ClientTx,
}

pub struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Net>()
            .init_resource::<RouteVote>()
            .add_systems(PreUpdate, (pump_host, pump_client))
            .add_systems(Startup, steam_name)
            .add_systems(Update, (host_try_start, client_race_over, drop_disconnected, handle_escape, status_overlay))
            .add_systems(OnEnter(GameState::Lobby), setup_lobby)
            .add_systems(Update, (lobby_input, lobby_refresh).chain().run_if(in_state(GameState::Lobby)))
            .add_systems(Startup, spawn_status_overlay);
    }
}

fn now() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn enc<T: Serialize>(m: &T) -> Vec<u8> {
    bincode::serialize(m).unwrap_or_default()
}

/// This machine's LAN address (UDP "connect" picks the outbound interface; nothing is actually sent).
pub fn lan_ip() -> String {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("10.255.255.255:9")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

fn my_name(net: &Net, slot: u8) -> String {
    std::env::var("HORSE_NAME")
        .ok()
        .or_else(|| net.display_name.clone())
        .unwrap_or_else(|| if slot == 0 { "Host".into() } else { format!("Rider {}", slot + 1) })
}

fn start_host(commands: &mut Commands, net: &mut Net, run: &Run, phrase: &str) -> Result<(), String> {
    let socket = UdpSocket::bind(("0.0.0.0", PORT)).map_err(|e| format!("can't open UDP port {PORT}: {e}"))?;
    let public: SocketAddr = format!("{}:{PORT}", lan_ip()).parse().map_err(|e| format!("{e}"))?;
    let cfg = ServerConfig {
        current_time: now(),
        max_clients: MAX_PLAYERS - 1,
        protocol_id: PROTOCOL_ID,
        public_addresses: vec![public],
        authentication: ServerAuthentication::Unsecure,
    };
    let transport = NetcodeServerTransport::new(cfg, socket).map_err(|e| format!("{e}"))?;
    commands.insert_resource(Server { server: RenetServer::new(ConnectionConfig::default()), transport: ServerTx::Udp(transport) });
    let display_name = net.display_name.clone();
    *net = Net { mode: NetMode::Host, intent: Intent::Host, slot: 0, display_name, ..default() };
    net.players = vec![LobbyPlayer { slot: 0, name: my_name(net, 0), breed: run.breed, stats: run.player_stats(), look: run.look, phrase: phrase.to_string(), ready: true }];
    net.status = format!("Hosting. Friends join with  {}:{PORT}   (internet play: forward UDP {PORT})", lan_ip());
    println!("[horse] net: hosting on {public}");
    Ok(())
}

fn start_client(commands: &mut Commands, net: &mut Net, addr: &str) -> Result<(), String> {
    let addr = if addr.contains(':') { addr.to_string() } else { format!("{addr}:{PORT}") };
    let server_addr = addr
        .to_socket_addrs()
        .map_err(|e| format!("bad address '{addr}': {e}"))?
        .find(|a| a.is_ipv4())
        .ok_or_else(|| format!("no IPv4 address for '{addr}'"))?;
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("{e}"))?;
    let client_id = now().as_nanos() as u64 ^ (std::process::id() as u64) << 32;
    let auth = ClientAuthentication::Unsecure { protocol_id: PROTOCOL_ID, client_id, server_addr, user_data: None };
    let transport = NetcodeClientTransport::new(now(), auth, socket).map_err(|e| format!("{e}"))?;
    commands.insert_resource(Client { client: RenetClient::new(ConnectionConfig::default()), transport: ClientTx::Udp(transport) });
    let join_addr = net.join_addr.clone();
    let display_name = net.display_name.clone();
    *net = Net { mode: NetMode::Client, intent: Intent::Join, join_addr, display_name, ..default() };
    net.status = format!("Connecting to {server_addr}...");
    println!("[horse] net: joining {server_addr}");
    Ok(())
}

fn hang_up(commands: &mut Commands, net: &mut Net, why: &str) {
    commands.remove_resource::<Server>();
    commands.remove_resource::<Client>();
    let join_addr = net.join_addr.clone();
    let display_name = net.display_name.clone();
    *net = Net { join_addr, display_name, status: why.to_string(), ..default() };
    if !why.is_empty() {
        println!("[horse] net: {why}");
    }
}

/// Shop "next race" (and the lobby's start button) go through here.
pub fn proceed_to_race(net: &mut Net, run: &Run, next: &mut NextState<GameState>) {
    match net.mode {
        NetMode::Off => next.set(GameState::Race),
        NetMode::Host => {
            net.host_ready = true;
            if let Some(p) = net.players.iter_mut().find(|p| p.slot == 0) {
                p.breed = run.breed;
                p.stats = run.player_stats();
            }
        }
        NetMode::Client => {
            net.send_ready = Some((run.breed, run.player_stats()));
            net.waiting = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pump_host(
    mut commands: Commands,
    time: Res<Time>,
    mut net: ResMut<Net>,
    server: Option<ResMut<Server>>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    mut route: ResMut<RouteVote>,
) {
    let Some(mut s) = server else {
        feed.out.clear();
        callout.remote.clear();
        return;
    };
    let s = &mut *s;
    if net.leave {
        s.transport.disconnect_all(&mut s.server);
        hang_up(&mut commands, &mut net, "");
        return;
    }
    let dt = time.delta();
    s.server.update(dt);
    s.transport.update(dt, &mut s.server);
    let mut lobby_changed = false;
    while let Some(ev) = s.server.get_event() {
        match ev {
            ServerEvent::ClientConnected { client_id } => println!("[horse] net: client {client_id} connected"),
            ServerEvent::ClientDisconnected { client_id, reason } => {
                if let Some(slot) = net.client_slots.remove(&client_id) {
                    let name = net.players.iter().find(|p| p.slot == slot).map(|p| p.name.clone()).unwrap_or_default();
                    net.players.retain(|p| p.slot != slot);
                    net.inputs.remove(&slot);
                    net.dropped.push(slot);
                    feed.push(format!("{name} left ({reason}). The AI takes the reins."));
                    lobby_changed = true;
                }
            }
        }
    }
    let in_lobby = *state.get() == GameState::Lobby;
    for cid in s.server.clients_id() {
        while let Some(bytes) = s.server.receive_message(cid, DefaultChannel::ReliableOrdered) {
            let Ok(msg) = bincode::deserialize::<ClientMsg>(&bytes) else { continue };
            match msg {
                ClientMsg::Hello { name, breed, stats, look, phrase, version } => {
                    if version != VERSION {
                        s.server.send_message(cid, DefaultChannel::ReliableOrdered, enc(&ServerMsg::Bye("version mismatch: update the game".into())));
                        continue;
                    }
                    if !in_lobby {
                        s.server.send_message(cid, DefaultChannel::ReliableOrdered, enc(&ServerMsg::Bye("race already in progress, try again between runs".into())));
                        continue;
                    }
                    let Some(slot) = (1..MAX_PLAYERS as u8).find(|k| !net.players.iter().any(|p| p.slot == *k)) else {
                        s.server.send_message(cid, DefaultChannel::ReliableOrdered, enc(&ServerMsg::Bye("lobby full".into())));
                        continue;
                    };
                    let name = if name.trim().is_empty() { format!("Rider {}", slot + 1) } else { name.chars().take(18).collect() };
                    net.client_slots.insert(cid, slot);
                    net.players.push(LobbyPlayer { slot, name: name.clone(), breed, stats, look: look.sanitized(), phrase: crate::catchphrase::clean(&phrase), ready: true });
                    s.server.send_message(cid, DefaultChannel::ReliableOrdered, enc(&ServerMsg::Welcome { slot }));
                    feed.push(format!("{name} joined"));
                    println!("[horse] net: {name} joined as slot {slot}");
                    lobby_changed = true;
                }
                ClientMsg::Ready { breed, stats } => {
                    if let Some(slot) = net.client_slots.get(&cid).copied() {
                        if let Some(p) = net.players.iter_mut().find(|p| p.slot == slot) {
                            p.breed = breed;
                            p.stats = stats;
                            p.ready = true;
                        }
                        lobby_changed = true;
                    }
                }
                ClientMsg::Input(i) => {
                    if let Some(slot) = net.client_slots.get(&cid).copied() {
                        net.inputs.insert(slot, i);
                    }
                }
                ClientMsg::Vote(k) => {
                    if let Some(slot) = net.client_slots.get(&cid).copied() {
                        route.cast(slot, k);
                    }
                }
                ClientMsg::Shout { taunt } => {
                    if let Some(slot) = net.client_slots.get(&cid).copied() {
                        let t = time.elapsed_secs();
                        if t - net.shout_t.get(&slot).copied().unwrap_or(-99.0) >= 2.0 {
                            net.shout_t.insert(slot, t);
                            let sh = Shout { slot, taunt };
                            net.in_shouts.push(sh);
                            s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::Shout(sh)));
                        }
                    }
                }
            }
        }
        while let Some(bytes) = s.server.receive_message(cid, DefaultChannel::Unreliable) {
            if let Ok(ClientMsg::Input(i)) = bincode::deserialize::<ClientMsg>(&bytes) {
                if let Some(slot) = net.client_slots.get(&cid).copied() {
                    net.inputs.insert(slot, i);
                }
            }
        }
    }
    if lobby_changed {
        s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::Lobby { players: net.players.clone() }));
    }
    // outgoing
    if let Some(snap) = net.outgoing_snapshot.take() {
        s.server.broadcast_message(DefaultChannel::Unreliable, enc(&ServerMsg::Snapshot(snap)));
    }
    let slot_to_client: HashMap<u8, u64> = net.client_slots.iter().map(|(c, s)| (*s, *c)).collect();
    for (slot, text, color, secs) in callout.remote.drain(..) {
        if let Some(cid) = slot_to_client.get(&slot) {
            let c = color.to_srgba();
            s.server.send_message(*cid, DefaultChannel::ReliableOrdered, enc(&ServerMsg::Callout { text, color: [c.red, c.green, c.blue, c.alpha], secs }));
        }
    }
    for sh in std::mem::take(&mut net.out_shouts) {
        s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::Shout(Shout { slot: 0, taunt: sh.taunt })));
    }
    for line in feed.out.drain(..) {
        s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::Feed(line)));
    }
    if std::mem::take(&mut route.send_opts) {
        s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::Route { race_index: route.race_index as u32, options: route.options.clone() }));
    }
    if std::mem::take(&mut route.send_votes) {
        s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::Votes(route.votes.clone())));
    }
    if std::mem::take(&mut route.send_pick) {
        if let Some(k) = route.picked {
            s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::RoutePick(k)));
        }
    }
    if let Some(st) = net.race_over.take() {
        s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::RaceOver(st)));
        for p in net.players.iter_mut() {
            p.ready = p.slot == 0;
        }
        net.host_ready = false;
    }
    s.transport.send_packets(&mut s.server);
    let _ = &mut next;
}

#[allow(clippy::too_many_arguments)]
fn pump_client(
    mut commands: Commands,
    time: Res<Time>,
    mut net: ResMut<Net>,
    client: Option<ResMut<Client>>,
    mut callout: ResMut<Callout>,
    mut feed: ResMut<Feed>,
    mut run: ResMut<Run>,
    mut next_roster: ResMut<NextRoster>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
    phrase: Res<crate::catchphrase::Catchphrase>,
    mut route: ResMut<RouteVote>,
) {
    let Some(mut c) = client else { return };
    let c = &mut *c;
    if net.leave {
        c.transport.disconnect();
        hang_up(&mut commands, &mut net, "");
        return;
    }
    let dt = time.delta();
    c.client.update(dt);
    c.transport.update(dt, &mut c.client);
    if c.client.is_disconnected() {
        let why = format!("Lost connection to host ({:?})", c.client.disconnect_reason());
        hang_up(&mut commands, &mut net, &why);
        if *state.get() != GameState::Lobby {
            next.set(GameState::BreedSelect);
        }
        return;
    }
    if c.client.is_connected() && !net.hello_sent {
        net.hello_sent = true;
        let hello = ClientMsg::Hello { name: my_name(&net, net.slot.max(1)), breed: run.breed, stats: run.player_stats(), look: run.look, phrase: phrase.text.clone(), version: VERSION };
        c.client.send_message(DefaultChannel::ReliableOrdered, enc(&hello));
        net.status = "Connected! Waiting for the host to start...".into();
    }
    while let Some(bytes) = c.client.receive_message(DefaultChannel::ReliableOrdered) {
        let Ok(msg) = bincode::deserialize::<ServerMsg>(&bytes) else { continue };
        match msg {
            ServerMsg::Welcome { slot } => {
                net.slot = slot;
                println!("[horse] net: joined as slot {slot}");
            }
            ServerMsg::Lobby { players } => net.players = players,
            ServerMsg::Route { race_index, options } => {
                *route = RouteVote { race_index: race_index as usize, options, ..default() };
            }
            ServerMsg::Votes(v) => {
                if route.picked.is_none() {
                    route.votes = v;
                }
            }
            ServerMsg::RoutePick(k) => route.picked = Some(k),
            ServerMsg::StartRace { race_index, roster, track, mode } => {
                run.race_index = race_index as usize;
                run.track = track as usize;
                run.next_mode = mode;
                next_roster.0 = Some(roster);
                net.waiting = false;
                net.my_presses = [0; 7];
                net.incoming_snapshot = None;
                net.client_race_over = None;
                println!("[horse] net: host started race {}", race_index + 1);
                next.set(GameState::Race);
            }
            ServerMsg::Callout { text, color, secs } => callout.say(text, Color::srgba(color[0], color[1], color[2], color[3]), secs),
            ServerMsg::Feed(line) => feed.lines.push((line, 6.0)),
            ServerMsg::RaceOver(st) => net.client_race_over = Some(st),
            ServerMsg::Bye(why) => {
                c.transport.disconnect();
                hang_up(&mut commands, &mut net, &format!("Host says: {why}"));
                if *state.get() != GameState::Lobby {
                    next.set(GameState::BreedSelect);
                }
                return;
            }
            ServerMsg::Snapshot(s) => net.incoming_snapshot = Some(s),
            ServerMsg::Shout(sh) => {
                if sh.slot != net.slot {
                    net.in_shouts.push(sh);
                }
            }
        }
    }
    while let Some(bytes) = c.client.receive_message(DefaultChannel::Unreliable) {
        if let Ok(ServerMsg::Snapshot(s)) = bincode::deserialize::<ServerMsg>(&bytes) {
            net.incoming_snapshot = Some(s);
        }
    }
    feed.out.clear();
    callout.remote.clear();
    for sh in std::mem::take(&mut net.out_shouts) {
        c.client.send_message(DefaultChannel::ReliableOrdered, enc(&ClientMsg::Shout { taunt: sh.taunt }));
    }
    if let Some(k) = route.out_vote.take() {
        c.client.send_message(DefaultChannel::ReliableOrdered, enc(&ClientMsg::Vote(k)));
    }
    if let Some((breed, stats)) = net.send_ready.take() {
        c.client.send_message(DefaultChannel::ReliableOrdered, enc(&ClientMsg::Ready { breed, stats }));
    }
    net.input_timer += time.delta_secs();
    if net.input_timer >= 1.0 / 60.0 {
        net.input_timer = 0.0;
        if let Some(i) = net.outgoing_input.take() {
            c.client.send_message(DefaultChannel::Unreliable, enc(&ClientMsg::Input(i)));
        }
    }
    c.transport.send_packets(&mut c.client);
}

/// Host: start when the host and every connected rider are ready (lobby or between races).
fn host_try_start(
    mut net: ResMut<Net>,
    server: Option<ResMut<Server>>,
    run: Res<Run>,
    mut next_roster: ResMut<NextRoster>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
) {
    let Some(mut s) = server else { return };
    if !net.is_host() || !net.host_ready || !matches!(state.get(), GameState::Lobby | GameState::Shop) {
        return;
    }
    if !net.players.iter().all(|p| p.ready) {
        let waiting: Vec<String> = net.players.iter().filter(|p| !p.ready).map(|p| p.name.clone()).collect();
        net.status = format!("Waiting for: {}", waiting.join(", "));
        return;
    }
    let mut players = net.players.clone();
    players.sort_by_key(|p| p.slot);
    if let Some(me) = players.iter_mut().find(|p| p.slot == 0) {
        me.breed = run.breed;
        me.stats = run.player_stats();
        me.look = run.look;
    }
    let humans: Vec<(String, Breed, HorseStats, u8, RiderLook)> = players.iter().map(|p| (p.name.clone(), p.breed, p.stats, p.slot, p.look)).collect();
    let roster = build_roster(&humans, run.race_index);
    s.server.broadcast_message(DefaultChannel::ReliableOrdered, enc(&ServerMsg::StartRace { race_index: run.race_index as u32, roster: roster.clone(), track: run.track as u8, mode: run.next_mode }));
    next_roster.0 = Some(roster);
    net.host_ready = false;
    net.inputs.clear();
    net.seen_presses.clear();
    net.status = format!("Racing with {} rider(s)", players.len());
    println!("[horse] net: starting race {} with {} humans", run.race_index + 1, players.len());
    next.set(GameState::Race);
}

/// Client: the host said the race is over. Pay out our own horse and show results.
fn client_race_over(
    mut net: ResMut<Net>,
    mut run: ResMut<Run>,
    race: Res<RaceState>,
    horses: Query<&Horse>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
) {
    if !net.is_client() || *state.get() != GameState::Race {
        return;
    }
    let Some(st) = net.client_race_over.take() else { return };
    if let Some(me) = horses.iter().find(|h| h.is_player) {
        finish_run(&mut run, &race, st, me, true);
    }
    next.set(GameState::Results);
}

/// Host: a rider dropped mid-race, so the AI takes over their horse.
fn drop_disconnected(mut net: ResMut<Net>, mut horses: Query<&mut Horse>) {
    if net.dropped.is_empty() {
        return;
    }
    for slot in net.dropped.drain(..) {
        for mut h in &mut horses {
            if h.human && h.slot == slot {
                h.human = false;
            }
        }
    }
}

/// ESC: quit from the title screen; anywhere else, leave (hang up if online) and go back to it.
fn handle_escape(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<GameState>>,
    mut net: ResMut<Net>,
    mut next: ResMut<NextState<GameState>>,
    mut exit: MessageWriter<AppExit>,
    mut cp: ResMut<crate::catchphrase::Catchphrase>,
) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    // ESC while typing a catchphrase just cancels the edit.
    if cp.editing {
        cp.cancel_edit();
        return;
    }
    if *state.get() == GameState::BreedSelect {
        exit.write(AppExit::Success);
        return;
    }
    if net.active() {
        net.leave = true;
    }
    net.intent = Intent::None;
    next.set(GameState::BreedSelect);
}

// ============================================================ lobby screen

#[derive(Component)]
struct LobbyText;

#[derive(Component)]
struct StatusOverlay;

fn spawn_status_overlay(mut commands: Commands) {
    commands.spawn((
        Text::new(""),
        TextFont { font_size: FontSize::Px(18.0), ..default() },
        TextColor(Color::srgb(1.0, 0.9, 0.5)),
        Node { position_type: PositionType::Absolute, right: Val::Px(20.0), bottom: Val::Px(14.0), ..default() },
        StatusOverlay,
    ));
}

/// Small online-status line on menus (lobby has its own screen; races have the HUD).
fn status_overlay(net: Res<Net>, state: Res<State<GameState>>, mut q: Query<&mut Text, With<StatusOverlay>>) {
    let show = net.active() && matches!(state.get(), GameState::Results | GameState::Route | GameState::Shop);
    let s = if show {
        let mut s = format!("ONLINE ({} riders)  {}", net.players.len(), net.status);
        if net.waiting {
            s += "\nReady! Waiting for the host to start the next race...";
        }
        s
    } else {
        String::new()
    };
    for mut t in &mut q {
        if t.0 != s {
            t.0 = s.clone();
        }
    }
}

fn setup_lobby(
    mut commands: Commands,
    mut net: ResMut<Net>,
    run: Res<Run>,
    auto: Res<AutoPlay>,
    phrase: Res<crate::catchphrase::Catchphrase>,
    #[cfg(feature = "steam")] mut steam: Option<ResMut<crate::steam::Steam>>,
) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(40.0),
                top: Val::Px(30.0),
                width: Val::Percent(60.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                padding: UiRect::all(Val::Px(22.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            DespawnOnExit(GameState::Lobby),
        ))
        .with_children(|p| {
            p.spawn((Text::new("MULTIPLAYER"), TextFont { font_size: FontSize::Px(64.0), ..default() }, TextColor(Color::srgb(1.0, 0.85, 0.2))));
            p.spawn((Text::new(""), TextFont { font_size: FontSize::Px(22.0), ..default() }, TextColor(Color::WHITE), LobbyText));
        });
    if net.active() {
        return;
    }
    let intent = net.intent;
    match intent {
        Intent::Host => {
            #[cfg(feature = "steam")]
            if let Some(steam) = steam.as_deref_mut() {
                if let Err(e) = start_steam_host(&mut commands, &mut net, &run, &phrase.text, steam) {
                    net.status = e;
                }
                return;
            }
            if let Err(e) = start_host(&mut commands, &mut net, &run, &phrase.text) {
                net.status = e;
            }
        }
        Intent::Join => {
            if net.via_steam {
                return; // joining through a Steam invite: nothing to type
            }
            if net.join_addr.is_empty() {
                net.join_addr = std::env::var("HORSE_JOIN").unwrap_or_else(|_| "127.0.0.1".into());
            }
            net.status = "Type the host's address, then ENTER.".into();
            if auto.0 && std::env::var("HORSE_JOIN").is_ok() {
                let addr = net.join_addr.clone();
                if let Err(e) = start_client(&mut commands, &mut net, &addr) {
                    net.status = e;
                }
            }
        }
        Intent::None => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn lobby_input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    mut net: ResMut<Net>,
    run: Res<Run>,
    auto: Res<AutoPlay>,
    mut next: ResMut<NextState<GameState>>,
) {
    let enter = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
    match (net.intent, net.mode) {
        (Intent::Join, NetMode::Off) if !net.via_steam => {
            for ev in typed.read() {
                if !ev.state.is_pressed() {
                    continue;
                }
                match &ev.logical_key {
                    Key::Character(c) => {
                        for ch in c.chars() {
                            if (ch.is_ascii_alphanumeric() || ".:-[]".contains(ch)) && net.join_addr.len() < 60 {
                                net.join_addr.push(ch);
                            }
                        }
                    }
                    Key::Backspace => {
                        net.join_addr.pop();
                    }
                    _ => {}
                }
            }
            if enter {
                let addr = net.join_addr.clone();
                if let Err(e) = start_client(&mut commands, &mut net, &addr) {
                    net.status = e;
                }
            }
        }
        (_, NetMode::Host) => {
            typed.clear();
            let want = std::env::var("HORSE_HOST").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(2);
            if enter || (auto.0 && net.players.len() >= want) {
                proceed_to_race(&mut net, &run, &mut next);
            }
        }
        _ => typed.clear(),
    }
}

fn lobby_refresh(net: Res<Net>, mut q: Query<&mut Text, With<LobbyText>>) {
    let mut s = String::new();
    match (net.intent, net.mode) {
        (Intent::Join, NetMode::Off) if net.via_steam => s += "JOINING A FRIEND (Steam)\n\nESC: back\n",
        (Intent::Join, NetMode::Off) => {
            s += &format!("JOIN A GAME\n\nHost address:  {}_\n(port {PORT} is assumed if you leave it off)\n\nENTER connect     ESC back\n", net.join_addr);
        }
        (_, NetMode::Host) => {
            s += if net.via_steam { "YOU ARE HOSTING (Steam lobby)\n\nI: invite Steam friends (overlay). Friends can also right-click you > Join Game.\n" } else { "YOU ARE HOSTING\n\n" };
            s += "ENTER: start the race (empty slots get AI rivals)     ESC: back\n";
        }
        (_, NetMode::Client) => {
            s += "JOINED\n\nThe host starts the race. ESC: leave\n";
        }
        _ => s += "ESC: back\n",
    }
    if !net.status.is_empty() {
        s += &format!("\n{}\n", net.status);
    }
    if !net.players.is_empty() {
        s += &format!("\nRIDERS ({}/{MAX_PLAYERS}):\n", net.players.len());
        for p in &net.players {
            let you = if p.slot == net.local_slot() && net.active() { "  <- you" } else { "" };
            let host = if p.slot == 0 { " (host)" } else { "" };
            s += &format!("  {}. {}{}  on a {}{}\n", p.slot + 1, p.name, host, p.breed.info().name, you);
        }
    }
    for mut t in &mut q {
        if t.0 != s {
            t.0 = s.clone();
        }
    }
}

/// Use the Steam persona as the online name.
fn steam_name(#[cfg(feature = "steam")] steam: Option<Res<crate::steam::Steam>>, mut net: ResMut<Net>) {
    #[cfg(feature = "steam")]
    if let Some(steam) = steam {
        net.display_name = Some(steam.persona());
    }
    let _ = &mut net;
}

// ============================================================ Steam lobbies (feature "steam")

#[cfg(feature = "steam")]
pub struct SteamNetPlugin;

#[cfg(feature = "steam")]
impl Plugin for SteamNetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, steam_events.before(pump_host).before(pump_client));
    }
}

#[cfg(feature = "steam")]
fn start_steam_host(commands: &mut Commands, net: &mut Net, run: &Run, phrase: &str, steam: &mut crate::steam::Steam) -> Result<(), String> {
    use renet_steam::{AccessPermission, SteamServerConfig, SteamServerTransport};
    // Friends-only until the lobby exists; then only lobby members may connect.
    let cfg = SteamServerConfig { max_clients: MAX_PLAYERS - 1, access_permission: AccessPermission::FriendsOnly };
    let transport = SteamServerTransport::new(steam.client.clone(), cfg).map_err(|_| "Steam networking refused to open a listen socket".to_string())?;
    commands.insert_resource(Server { server: RenetServer::new(ConnectionConfig::default()), transport: ServerTx::Steam(transport) });
    let display_name = net.display_name.clone();
    *net = Net { mode: NetMode::Host, intent: Intent::Host, slot: 0, display_name, via_steam: true, ..default() };
    net.players = vec![LobbyPlayer { slot: 0, name: my_name(net, 0), breed: run.breed, stats: run.player_stats(), look: run.look, phrase: phrase.to_string(), ready: true }];
    net.status = "Creating Steam lobby...".into();
    steam.create_lobby();
    println!("[horse] net: hosting over Steam as {:?}", steam.me());
    Ok(())
}

#[cfg(feature = "steam")]
#[allow(clippy::too_many_arguments)]
fn steam_events(
    mut commands: Commands,
    steam: Option<ResMut<crate::steam::Steam>>,
    mut net: ResMut<Net>,
    mut server: Option<ResMut<Server>>,
    client: Option<Res<Client>>,
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
) {
    use crate::steam::SteamEvent;
    let Some(mut steam) = steam else { return };
    for ev in steam.drain() {
        match ev {
            SteamEvent::LobbyCreated(Ok(lobby)) => {
                steam.publish_lobby(lobby);
                if let Some(srv) = server.as_deref_mut() {
                    if let ServerTx::Steam(t) = &mut srv.transport {
                        t.set_access_permissions(renet_steam::AccessPermission::InLobby(lobby));
                    }
                }
                net.status = "Steam lobby open! Press I to invite friends.".into();
                println!("[horse] steam: lobby {} created", lobby.raw());
            }
            SteamEvent::LobbyCreated(Err(e)) => net.status = format!("Couldn't create a Steam lobby: {e}"),
            SteamEvent::JoinRequested(lobby) => {
                if net.active() || server.is_some() || client.is_some() {
                    commands.remove_resource::<Server>();
                    commands.remove_resource::<Client>();
                }
                steam.leave_lobby();
                let display_name = net.display_name.clone();
                *net = Net { intent: Intent::Join, display_name, via_steam: true, status: "Joining your friend's Steam lobby...".into(), ..default() };
                steam.join_lobby(lobby);
                println!("[horse] steam: joining lobby {}", lobby.raw());
                if *state.get() != GameState::Lobby {
                    next.set(GameState::Lobby);
                }
            }
            SteamEvent::LobbyEntered(Ok(lobby)) => {
                let owner = steam.lobby_owner(lobby);
                steam.lobby = Some(lobby);
                if owner == steam.me() {
                    continue; // we're the host; this is our own lobby
                }
                match renet_steam::SteamClientTransport::new(steam.client.clone(), &owner) {
                    Ok(t) => {
                        commands.insert_resource(Client { client: RenetClient::new(ConnectionConfig::default()), transport: ClientTx::Steam(t) });
                        let display_name = net.display_name.clone();
                        *net = Net { mode: NetMode::Client, intent: Intent::Join, display_name, via_steam: true, ..default() };
                        net.status = "Connecting to the host over Steam...".into();
                        println!("[horse] steam: in lobby {}, connecting to host {:?}", lobby.raw(), owner);
                    }
                    Err(_) => net.status = "Steam couldn't open a connection to the host".into(),
                }
            }
            SteamEvent::LobbyEntered(Err(())) => net.status = "Couldn't join that Steam lobby (full, closed, or gone)".into(),
        }
    }
    if net.is_host() && net.via_steam && *state.get() == GameState::Lobby && keys.just_pressed(KeyCode::KeyI) {
        steam.open_invite_dialog();
    }
    // Left the game (ESC, series over, disconnect): leave the Steam lobby and clear "Join Game".
    if !net.active() && net.intent == Intent::None && steam.lobby.is_some() {
        steam.leave_lobby();
    }
}