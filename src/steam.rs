//! Steam integration (cargo feature `steam`): lobbies, friend invites, and Steam P2P networking for renet.
//!
//! Flow:
//! * Host: H on the title screen creates a friends-only Steam lobby and a Steam P2P renet server.
//!   I (or the button) opens the Steam overlay invite dialog. Rich presence lets friends "Join Game" too.
//! * Friend: accepting the invite fires GameLobbyJoinRequested (or launches us with `+connect_lobby <id>`);
//!   we join the lobby, find its owner, and connect a renet client to them over Steam networking.
//!
//! Development uses Valve's public test app 480 (Spacewar). Set HORSE_STEAM_APPID once Horse has its own app id.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use steamworks::{CallbackHandle, Client, GameLobbyJoinRequested, LobbyId, LobbyType, SteamId};

pub const DEV_APP_ID: u32 = 480;

pub enum SteamEvent {
    LobbyCreated(Result<LobbyId, String>),
    JoinRequested(LobbyId),
    LobbyEntered(Result<LobbyId, ()>),
}

#[derive(Resource)]
pub struct Steam {
    pub client: Client,
    pub lobby: Option<LobbyId>,
    pub events: Arc<Mutex<Vec<SteamEvent>>>,
    _join_cb: CallbackHandle,
}

impl Steam {
    pub fn me(&self) -> SteamId {
        self.client.user().steam_id()
    }

    pub fn persona(&self) -> String {
        self.client.friends().name()
    }

    pub fn create_lobby(&self) {
        let ev = self.events.clone();
        self.client.matchmaking().create_lobby(LobbyType::FriendsOnly, crate::net::MAX_PLAYERS as u32, move |r| {
            ev.lock().unwrap().push(SteamEvent::LobbyCreated(r.map_err(|e| format!("{e}"))));
        });
    }

    pub fn join_lobby(&self, lobby: LobbyId) {
        let ev = self.events.clone();
        self.client.matchmaking().join_lobby(lobby, move |r| {
            ev.lock().unwrap().push(SteamEvent::LobbyEntered(r));
        });
    }

    pub fn leave_lobby(&mut self) {
        if let Some(l) = self.lobby.take() {
            self.client.matchmaking().leave_lobby(l);
        }
        self.client.friends().clear_rich_presence();
    }

    pub fn lobby_owner(&self, lobby: LobbyId) -> SteamId {
        self.client.matchmaking().lobby_owner(lobby)
    }

    /// Host side, once the lobby exists: tag it, let friends "Join Game" from their friends list.
    pub fn publish_lobby(&mut self, lobby: LobbyId) {
        self.lobby = Some(lobby);
        let mm = self.client.matchmaking();
        mm.set_lobby_data(lobby, "game", "horse");
        mm.set_lobby_joinable(lobby, true);
        let fr = self.client.friends();
        fr.set_rich_presence("connect", Some(&format!("+connect_lobby {}", lobby.raw())));
        fr.set_rich_presence("status", Some("Hosting a HORSE race"));
    }

    pub fn open_invite_dialog(&self) {
        if let Some(l) = self.lobby {
            self.client.friends().activate_invite_dialog(l);
        }
    }

    pub fn drain(&self) -> Vec<SteamEvent> {
        self.client.run_callbacks();
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

/// Must run before the window/renderer exist so the Steam overlay can hook the swapchain.
pub fn init() -> Option<Steam> {
    if std::env::var("HORSE_NO_STEAM").is_ok() {
        return None;
    }
    let app_id = std::env::var("HORSE_STEAM_APPID").ok().and_then(|v| v.parse().ok()).unwrap_or(DEV_APP_ID);
    let client = match Client::init_app(app_id) {
        Ok(c) => c,
        Err(e) => {
            println!("[horse] steam: not available ({e}); online play falls back to direct IP");
            return None;
        }
    };
    client.networking_utils().init_relay_network_access();
    let events: Arc<Mutex<Vec<SteamEvent>>> = Arc::default();
    let ev = events.clone();
    let join_cb = client.register_callback(move |r: GameLobbyJoinRequested| {
        ev.lock().unwrap().push(SteamEvent::JoinRequested(r.lobby_steam_id));
    });
    // Launched from an invite while the game wasn't running: `+connect_lobby <id>`.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "+connect_lobby") {
        if let Some(id) = args.get(i + 1).and_then(|s| s.parse::<u64>().ok()) {
            events.lock().unwrap().push(SteamEvent::JoinRequested(LobbyId::from_raw(id)));
        }
    }
    if let Some(id) = std::env::var("HORSE_STEAM_LOBBY").ok().and_then(|s| s.parse::<u64>().ok()) {
        events.lock().unwrap().push(SteamEvent::JoinRequested(LobbyId::from_raw(id)));
    }
    let steam = Steam { client, lobby: None, events, _join_cb: join_cb };
    println!("[horse] steam: signed in as '{}' (app {app_id})", steam.persona());
    Some(steam)
}
