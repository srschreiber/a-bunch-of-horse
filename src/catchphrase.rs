//! Catchphrases: yours is typed in on the cowboy screen, spoken by Windows' built-in
//! text-to-speech (System.Speech via PowerShell), and shouted in races with T.
//! Online, each rider's phrase text travels in the lobby and every machine voices it locally,
//! so only the text crosses the network.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::audio::{PlaybackMode, Volume};
use bevy::prelude::*;

use crate::net::Net;

pub const MAX_LEN: usize = 80;

type Pending = Arc<Mutex<Option<Result<Vec<u8>, String>>>>;

#[derive(Resource)]
pub struct Catchphrase {
    /// The saved phrase (empty = none; T falls back to the stock taunts).
    pub text: String,
    /// What's being typed while editing.
    pub draft: String,
    pub editing: bool,
    /// Spoken clip of `text`, once generated.
    pub clip: Option<Handle<AudioSource>>,
    /// True while TTS is running.
    pub busy: bool,
    pub error: Option<String>,
    pending: Option<Pending>,
    play_when_ready: bool,
    /// HORSE_PHRASE debug override: not saved, voiced into the cache folder.
    temp: bool,
}

fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Horse")
}

/// Where other riders' (and debug) phrases are voiced, keyed by the text.
fn cache_path(text: &str) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    dir().join("voices").join(format!("{:016x}.wav", h.finish()))
}

fn load_clip(audio: &mut Assets<AudioSource>, path: &Path) -> Option<Handle<AudioSource>> {
    let bytes = std::fs::read(path).ok().filter(|b| b.len() > 44)?;
    Some(audio.add(AudioSource { bytes: Arc::from(bytes.into_boxed_slice()) }))
}

impl FromWorld for Catchphrase {
    fn from_world(world: &mut World) -> Self {
        let over = std::env::var("HORSE_PHRASE").ok().map(|s| clean(&s));
        let temp = over.is_some();
        let text = over.unwrap_or_else(|| std::fs::read_to_string(dir().join("catchphrase.txt")).map(|s| clean(&s)).unwrap_or_default());
        let mut cp = Catchphrase {
            text: text.clone(),
            draft: String::new(),
            editing: false,
            clip: None,
            busy: false,
            error: None,
            pending: None,
            play_when_ready: false,
            temp,
        };
        if text.is_empty() {
            return cp;
        }
        let path = cp.wav_path();
        match load_clip(&mut world.resource_mut::<Assets<AudioSource>>(), &path) {
            Some(h) => cp.clip = Some(h),
            None => cp.speak(false),
        }
        cp
    }
}

/// Printable characters only, trimmed and capped.
pub fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(MAX_LEN).collect::<String>().trim().to_string()
}

impl Catchphrase {
    fn wav_path(&self) -> PathBuf {
        if self.temp {
            cache_path(&self.text)
        } else {
            dir().join("catchphrase.wav")
        }
    }

    pub fn start_edit(&mut self) {
        self.editing = true;
        self.draft = self.text.clone();
    }

    pub fn cancel_edit(&mut self) {
        self.editing = false;
        self.draft.clear();
    }

    /// Save the draft and (re)generate the voice clip; plays it when it's ready.
    pub fn commit(&mut self) {
        self.editing = false;
        let t = clean(&self.draft);
        self.draft.clear();
        if t == self.text && self.clip.is_some() {
            self.play_when_ready = true;
            return;
        }
        self.text = t;
        self.temp = false;
        let _ = std::fs::create_dir_all(dir());
        let _ = std::fs::write(dir().join("catchphrase.txt"), &self.text);
        self.clip = None;
        self.error = None;
        if self.text.is_empty() {
            let _ = std::fs::remove_file(dir().join("catchphrase.wav"));
            self.pending = None;
            self.busy = false;
            return;
        }
        self.speak(true);
    }

    fn speak(&mut self, play: bool) {
        self.pending = Some(spawn_synth(self.text.clone(), self.wav_path()));
        self.busy = true;
        self.play_when_ready = play;
    }

    pub fn play(&self, commands: &mut Commands) -> bool {
        match &self.clip {
            Some(h) => {
                play_voice(commands, h, 1.0);
                true
            }
            None => false,
        }
    }
}

pub fn play_voice(commands: &mut Commands, h: &Handle<AudioSource>, vol: f32) {
    commands.spawn((
        AudioPlayer(h.clone()),
        PlaybackSettings { mode: PlaybackMode::Despawn, volume: Volume::Linear(vol), speed: 0.92, ..default() },
    ));
}

/// Run Windows TTS on a background thread.
fn spawn_synth(text: String, out: PathBuf) -> Pending {
    let slot: Pending = Arc::new(Mutex::new(None));
    let s2 = slot.clone();
    std::thread::spawn(move || {
        let r = synth(&text, &out);
        if let Ok(mut s) = s2.lock() {
            *s = Some(r);
        }
    });
    slot
}

/// The text goes in through an environment variable, never into the PowerShell command line,
/// so quotes, `$` and the like in a phrase (including one typed by another player) are harmless.
fn synth(text: &str, out: &Path) -> Result<Vec<u8>, String> {
    if let Some(d) = out.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = out.with_extension(format!("{}.tmp.wav", std::process::id()));
    let script = "Add-Type -AssemblyName System.Speech; \
        $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
        try { $s.SelectVoice('Microsoft David Desktop') } catch {}; \
        $s.Rate = 0; \
        $s.SetOutputToWaveFile($env:HORSE_TTS_OUT); \
        $s.Speak($env:HORSE_TTS_TEXT); \
        $s.Dispose()";
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .env("HORSE_TTS_TEXT", text)
        .env("HORSE_TTS_OUT", &tmp)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let o = cmd.output().map_err(|e| format!("couldn't start text-to-speech: {e}"))?;
    let bytes = std::fs::read(&tmp).map_err(|_| {
        let err = String::from_utf8_lossy(&o.stderr);
        format!("text-to-speech failed {}", err.lines().next().unwrap_or("").trim())
    })?;
    if bytes.len() <= 44 {
        let _ = std::fs::remove_file(&tmp);
        return Err("text-to-speech produced no audio".into());
    }
    let _ = std::fs::remove_file(out);
    if std::fs::rename(&tmp, out).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(bytes)
}

fn take(p: &Pending) -> Option<Result<Vec<u8>, String>> {
    p.lock().ok().and_then(|mut s| s.take())
}

/// Picks up your own finished TTS job.
pub fn poll_catchphrase(mut commands: Commands, mut cp: ResMut<Catchphrase>, mut audio: ResMut<Assets<AudioSource>>) {
    let Some(slot) = cp.pending.clone() else { return };
    let Some(r) = take(&slot) else { return };
    cp.pending = None;
    cp.busy = false;
    match r {
        Ok(bytes) => {
            cp.clip = Some(audio.add(AudioSource { bytes: Arc::from(bytes.into_boxed_slice()) }));
            cp.error = None;
            if cp.play_when_ready {
                cp.play(&mut commands);
            }
        }
        Err(e) => {
            warn!("[horse] catchphrase: {e}");
            cp.error = Some(e);
        }
    }
    cp.play_when_ready = false;
}

// ============================================================ other riders' phrases

#[derive(Default)]
struct Voiced {
    clip: Option<Handle<AudioSource>>,
    pending: Option<Pending>,
}

/// Voiced clips of the other online riders' catchphrases, keyed by phrase text.
#[derive(Resource, Default)]
pub struct PhraseBank {
    by_text: HashMap<String, Voiced>,
}

impl PhraseBank {
    pub fn clip(&self, text: &str) -> Option<&Handle<AudioSource>> {
        self.by_text.get(text).and_then(|v| v.clip.as_ref())
    }
}

/// Voices any lobby phrase we haven't got yet (cached on disk by text), and collects finished jobs.
pub fn sync_phrase_bank(net: Res<Net>, mut bank: ResMut<PhraseBank>, mut audio: ResMut<Assets<AudioSource>>) {
    if net.active() && net.is_changed() {
        let me = net.local_slot();
        for p in net.players.iter().filter(|p| p.slot != me) {
            let text = clean(&p.phrase);
            if text.is_empty() || bank.by_text.contains_key(&text) {
                continue;
            }
            let path = cache_path(&text);
            let mut v = Voiced::default();
            match load_clip(&mut audio, &path) {
                Some(h) => v.clip = Some(h),
                None => v.pending = Some(spawn_synth(text.clone(), path)),
            }
            bank.by_text.insert(text, v);
        }
    }
    for (text, v) in bank.by_text.iter_mut() {
        let Some(p) = v.pending.clone() else { continue };
        let Some(r) = take(&p) else { continue };
        v.pending = None;
        match r {
            Ok(bytes) => v.clip = Some(audio.add(AudioSource { bytes: Arc::from(bytes.into_boxed_slice()) })),
            Err(e) => warn!("[horse] couldn't voice \"{text}\": {e}"),
        }
    }
}
