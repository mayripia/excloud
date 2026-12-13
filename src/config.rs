use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::api::models::TrackRef;
use crate::i18n::Language;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub ui: UiSettings,
    pub network: NetworkSettings,
    pub playback: PlaybackSettings,
    pub discord: DiscordSettings,
    pub hotkeys: HotkeySettings,
    pub client_id_cache: Option<ClientIdCache>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            ui: UiSettings::default(),
            network: NetworkSettings::default(),
            playback: PlaybackSettings::default(),
            discord: DiscordSettings::default(),
            hotkeys: HotkeySettings::default(),
            client_id_cache: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    pub language: Language,
    pub theme: Theme,
    pub close_to_tray: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSettings {
    pub dns_mode: DnsMode,
    pub doh_url: String,
    pub prefer_ipv4: bool,
    pub proxy_enabled: bool,
    pub proxy_url: String,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            dns_mode: DnsMode::Doh,
            doh_url: "https://1.1.1.1/dns-query".into(),
            prefer_ipv4: true,
            proxy_enabled: false,
            proxy_url: "socks5h://127.0.0.1:1080".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DnsMode {
    Doh,
    System,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackSettings {
    pub volume: f32,
    pub cache_mb: u64,
    pub cache_retention: CacheRetention,
    pub start_after_segments: usize,
    pub resume_enabled: bool,
    pub resume: Option<ResumeState>,
}

/// How long downloaded audio stays in the cache before the app deletes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheRetention {
    #[default]
    Never,
    Daily,
    Weekly,
    Monthly,
}

impl CacheRetention {
    pub fn max_age(self) -> Option<std::time::Duration> {
        let days = match self {
            Self::Never => return None,
            Self::Daily => 1,
            Self::Weekly => 7,
            Self::Monthly => 30,
        };
        Some(std::time::Duration::from_secs(days * 24 * 3600))
    }
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            volume: 0.8,
            cache_mb: 1024,
            cache_retention: CacheRetention::Never,
            start_after_segments: 2,
            resume_enabled: true,
            resume: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResumeState {
    pub track: TrackRef,
    pub position_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RpcMode {
    #[default]
    Artist,
    Track,
    Both,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscordSettings {
    pub enabled: bool,
    pub mode: RpcMode,
    pub website_button: bool,
}

impl Default for DiscordSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: RpcMode::Artist,
            website_button: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeySettings {
    pub enabled: bool,
    pub stop: HotkeyBinding,
    pub next: HotkeyBinding,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            stop: HotkeyBinding::new(0x44, 0x20, true, true, false, "Ctrl+Alt+D"),
            next: HotkeyBinding::new(0x53, 0x1F, true, true, false, "Ctrl+Alt+S"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyBinding {
    pub vk: u32,
    pub scan: u32,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub label: String,
    pub enabled: bool,
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        Self {
            vk: 0,
            scan: 0,
            ctrl: false,
            alt: false,
            shift: false,
            label: String::new(),
            enabled: false,
        }
    }
}

impl HotkeyBinding {
    pub fn new(
        vk: u32,
        scan: u32,
        ctrl: bool,
        alt: bool,
        shift: bool,
        label: &str,
    ) -> Self {
        Self {
            vk,
            scan,
            ctrl,
            alt,
            shift,
            label: label.into(),
            enabled: true,
        }
    }

    pub fn matches(&self, vk: u32, scan: u32, ctrl: bool, alt: bool, shift: bool) -> bool {
        self.enabled
            && self.vk != 0
            && self.vk == vk
            && (self.scan == 0 || self.scan == scan)
            && self.ctrl == ctrl
            && self.alt == alt
            && self.shift == shift
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClientIdCache {
    pub value: String,
    pub fetched_at: u64,
    pub app_version: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
}

impl Paths {
    pub fn discover() -> Self {
        if let Some(root) = portable_root() {
            let data_dir = root.join("data");
            let cache_dir = root.join("cache");
            let config_dir = root.join("config");
            let log_dir = data_dir.join("logs");
            for dir in [&data_dir, &cache_dir, &config_dir, &log_dir] {
                let _ = fs::create_dir_all(dir);
            }
            return Self {
                config_file: config_dir.join("config.json"),
                data_dir,
                cache_dir,
                log_dir,
            };
        }
        let pd = directories::ProjectDirs::from("", "", "SoundCloudLite")
            .expect("no local application directory");
        let data_dir = pd.data_local_dir().to_path_buf();
        let cache_dir = pd.cache_dir().to_path_buf();
        let log_dir = data_dir.join("logs");
        let config_file = pd.config_dir().join("config.json");
        for dir in [&data_dir, &cache_dir, &log_dir] {
            let _ = fs::create_dir_all(dir);
        }
        if let Some(parent) = config_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        Self {
            config_file,
            data_dir,
            cache_dir,
            log_dir,
        }
    }
}

fn portable_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    dir.join("portable.flag").exists().then_some(dir)
}

impl Settings {
    pub fn load(paths: &Paths) -> Self {
        match fs::read_to_string(&paths.config_file) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
                tracing::warn!("config parse failed: {err}; using defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        atomic_write(&paths.config_file, text.as_bytes())?;
        Ok(())
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
