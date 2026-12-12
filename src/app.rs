use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::api::collection::CollectionSource;
use crate::api::models::{Playlist, Track, TrackRef, User};
use crate::api::{Api, ClientIdManager, Session};
use crate::audio::{Engine, PlayState, Queue, RepeatMode};
use crate::config::{Paths, Settings};
use crate::i18n::t;
use crate::net::Network;
use crate::net::diagnostics::HostReport;
use crate::ui::images::ImageCache;

pub enum UiEvent {
    Me(Result<User, String>),
    ConnectFinished(Result<User, String>),
    Diagnostics(Vec<HostReport>),
    Toast(String),
    PlayUrl {
        track: TrackRef,
        start_ms: u64,
        result: Result<String, String>,
    },
    Image {
        url: String,
        result: Result<egui::ColorImage, String>,
    },
    Updates(Result<UpdateInfo, String>),
    UpdateProgress(f32),
    UpdateDownloaded(Result<std::path::PathBuf, String>),
    FeedPage(Result<(Vec<TrackRef>, Option<String>), String>),
    LikesPage(Result<(Vec<TrackRef>, Option<String>), String>),
    LikedPlaylistsPage(Result<(Vec<Playlist>, Option<String>), String>),
    PlaylistsPage(Result<(Vec<Playlist>, Option<String>), String>),
    PlaylistTracks {
        playlist_id: u64,
        result: Result<Playlist, String>,
    },
    PlaylistHydrated {
        playlist_id: u64,
        tracks: Vec<Track>,
    },
    ProfileUser {
        user_id: u64,
        result: Result<User, String>,
    },
    ProfileTracks {
        user_id: u64,
        result: Result<(Vec<TrackRef>, Option<String>), String>,
    },
    ProfileLikes {
        user_id: u64,
        result: Result<(Vec<TrackRef>, Option<String>), String>,
    },
    ProfileReposts {
        user_id: u64,
        result: Result<(Vec<TrackRef>, Option<String>), String>,
    },
    ProfilePlaylists {
        user_id: u64,
        result: Result<(Vec<Playlist>, Option<String>), String>,
    },
    ProfileFollowings {
        user_id: u64,
        result: Result<(Vec<User>, Option<String>), String>,
    },
    FollowDone {
        user_id: u64,
        result: Result<(), String>,
    },
    SearchTracks {
        generation: u64,
        result: Result<(Vec<TrackRef>, Option<String>), String>,
    },
    SearchUsers {
        generation: u64,
        result: Result<(Vec<User>, Option<String>), String>,
    },
    SearchPlaylists {
        generation: u64,
        result: Result<(Vec<Playlist>, Option<String>), String>,
    },
    ShuffleProgress(usize),
    ShuffleDone(Result<Vec<TrackRef>, String>),
    LikedIds(Vec<u64>),
    LikeDone {
        track: TrackRef,
        like: bool,
        result: Result<(), String>,
    },
    PlaylistAddDone {
        playlist_id: u64,
        track: TrackRef,
        result: Result<(), String>,
    },
    PlaylistRemoveDone {
        playlist_id: u64,
        track: TrackRef,
        index: usize,
        result: Result<(), String>,
    },
    PlaylistCreated(Result<Playlist, String>),
    PlaylistUpdated(Result<Playlist, String>),
    PlaylistDeleted(Result<u64, String>),
    PickerPlaylists(Result<Vec<Playlist>, String>),
    SearchFallback {
        generation: u64,
        tokens: Vec<String>,
        result: Result<(Vec<TrackRef>, Option<String>), String>,
    },
    CacheCleared(Result<u64, String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Feed,
    Search,
    Likes,
    Playlists,
    Profile,
    Settings,
    Connect,
}

impl Screen {
    pub fn label(self) -> &'static str {
        match self {
            Screen::Home => t("Home", "Главная"),
            Screen::Feed => t("Feed", "Лента"),
            Screen::Search => t("Search", "Поиск"),
            Screen::Likes => t("Likes", "Лайки"),
            Screen::Playlists => t("Playlists", "Плейлисты"),
            Screen::Profile => t("My profile", "Мой профиль"),
            Screen::Settings => t("Settings", "Настройки"),
            Screen::Connect => t("Connect", "Подключение"),
        }
    }

    fn requires_auth(self) -> bool {
        matches!(self, Screen::Feed | Screen::Likes | Screen::Playlists)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub screen: Screen,
    pub profile: Option<u64>,
    pub playlist: Option<u64>,
}

#[derive(Default)]
pub struct PagedTracks {
    pub items: Vec<TrackRef>,
    pub next: Option<String>,
    pub loading: bool,
    pub started: bool,
    pub error: Option<String>,
}

impl PagedTracks {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn apply(&mut self, result: Result<(Vec<TrackRef>, Option<String>), String>) {
        self.loading = false;
        self.started = true;
        match result {
            Ok((items, next)) => {
                let mut seen: HashSet<u64> = self.items.iter().map(|t| t.id).collect();
                for item in items {
                    if seen.insert(item.id) {
                        self.items.push(item);
                    }
                }
                self.next = next;
            }
            Err(err) => self.error = Some(err),
        }
    }
}

#[derive(Default)]
pub struct PagedPlaylists {
    pub items: Vec<Playlist>,
    pub next: Option<String>,
    pub loading: bool,
    pub started: bool,
    pub error: Option<String>,
}

impl PagedPlaylists {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn apply(&mut self, result: Result<(Vec<Playlist>, Option<String>), String>) {
        self.loading = false;
        self.started = true;
        match result {
            Ok((items, next)) => {
                let mut seen: HashSet<u64> = self.items.iter().map(|p| p.id).collect();
                for item in items {
                    if seen.insert(item.id) {
                        self.items.push(item);
                    }
                }
                self.next = next;
            }
            Err(err) => self.error = Some(err),
        }
    }
}

#[derive(Default)]
pub struct PagedUsers {
    pub items: Vec<User>,
    pub next: Option<String>,
    pub loading: bool,
    pub started: bool,
    pub error: Option<String>,
}

impl PagedUsers {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn apply(&mut self, result: Result<(Vec<User>, Option<String>), String>) {
        self.loading = false;
        self.started = true;
        match result {
            Ok((items, next)) => {
                let mut seen: HashSet<u64> = self.items.iter().map(|u| u.id).collect();
                for item in items {
                    if seen.insert(item.id) {
                        self.items.push(item);
                    }
                }
                self.next = next;
            }
            Err(err) => self.error = Some(err),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProfileTab {
    Tracks,
    Playlists,
    Likes,
    Reposts,
    Followings,
}

impl ProfileTab {
    pub fn label(self) -> &'static str {
        match self {
            ProfileTab::Tracks => t("Tracks", "Треки"),
            ProfileTab::Playlists => t("Playlists", "Плейлисты"),
            ProfileTab::Likes => t("Likes", "Лайки"),
            ProfileTab::Reposts => t("Reposts", "Репосты"),
            ProfileTab::Followings => t("Followings", "Подписки"),
        }
    }
}

pub struct ProfileState {
    pub user_id: u64,
    pub user: Option<User>,
    pub tab: ProfileTab,
    pub tracks: PagedTracks,
    pub likes: PagedTracks,
    pub reposts: PagedTracks,
    pub playlists: PagedPlaylists,
    pub followings: PagedUsers,
    pub loading_user: bool,
    pub error: Option<String>,
    pub follow_busy: bool,
    pub following: Option<bool>,
}

impl ProfileState {
    fn new(user_id: u64) -> Self {
        Self {
            user_id,
            user: None,
            tab: ProfileTab::Tracks,
            tracks: PagedTracks::default(),
            likes: PagedTracks::default(),
            reposts: PagedTracks::default(),
            playlists: PagedPlaylists::default(),
            followings: PagedUsers::default(),
            loading_user: false,
            error: None,
            follow_busy: false,
            following: None,
        }
    }
}

#[derive(Default)]
pub struct FeedState {
    pub tracks: PagedTracks,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LikesTab {
    Tracks,
    Playlists,
}

#[derive(Default)]
pub struct LikesState {
    pub tab: LikesTab,
    pub tracks: PagedTracks,
    pub playlists: PagedPlaylists,
}

impl Default for LikesTab {
    fn default() -> Self {
        LikesTab::Tracks
    }
}

#[derive(Default)]
pub struct PlaylistsState {
    pub all: PagedPlaylists,
    pub detail: Option<PlaylistDetail>,
}

pub struct PlaylistDetail {
    pub id: u64,
    pub playlist: Option<Playlist>,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchTab {
    Tracks,
    Users,
    Playlists,
}

impl SearchTab {
    pub fn label(self) -> &'static str {
        match self {
            SearchTab::Tracks => t("Tracks", "Треки"),
            SearchTab::Users => t("Users", "Пользователи"),
            SearchTab::Playlists => t("Playlists", "Плейлисты"),
        }
    }
}

pub struct SearchState {
    pub query: String,
    pub active_query: String,
    pub last_edit: Instant,
    pub generation: u64,
    pub fallback_used: bool,
    pub tab: SearchTab,
    pub tracks: PagedTracks,
    pub users: PagedUsers,
    pub playlists: PagedPlaylists,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            query: String::new(),
            active_query: String::new(),
            last_edit: Instant::now(),
            generation: 0,
            fallback_used: false,
            tab: SearchTab::Tracks,
            tracks: PagedTracks::default(),
            users: PagedUsers::default(),
            playlists: PagedPlaylists::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum JobMode {
    Shuffle,
    PlayAll,
}

pub struct JobState {
    pub label: String,
    pub loaded: usize,
    pub cancel: Arc<AtomicBool>,
    pub busy: bool,
    pub mode: JobMode,
}

#[derive(Default)]
pub struct LoginForm {
    pub paste: String,
    pub access: String,
    pub refresh: String,
    pub error: Option<String>,
    pub busy: bool,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub(crate) struct NowPlaying {
    pub track: TrackRef,
    pub url: String,
    pub generation: u64,
}

pub struct PlaylistPicker {
    pub track: TrackRef,
    pub pos: egui::Pos2,
    pub opened_at: Instant,
    pub playlists: Option<Result<Vec<Playlist>, String>>,
    pub adding: Option<u64>,
    pub scroll: f32,
}

pub struct PlaylistForm {
    pub title: String,
    pub description: String,
    pub busy: bool,
    pub error: Option<String>,
    pub opened_at: Instant,
}

impl Default for PlaylistForm {
    fn default() -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            busy: false,
            error: None,
            opened_at: Instant::now(),
        }
    }
}

pub struct PlaylistEditForm {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub private: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub confirm_delete: bool,
    pub delete_only: bool,
    pub opened_at: Instant,
}

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
}

#[derive(Clone, Debug, Default)]
pub struct UpdateState {
    pub checking: bool,
    pub latest: Option<String>,
    pub asset_url: Option<String>,
    pub error: Option<String>,
    pub progress: Option<f32>,
}

pub(crate) fn version_tuple(text: &str) -> (u64, u64, u64) {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next().and_then(|p| p.parse::<u64>().ok()).unwrap_or(0);
    (next(), next(), next())
}

async fn fetch_latest_release(net: &Network) -> anyhow::Result<UpdateInfo> {
    let response = net
        .direct
        .get("https://api.github.com/repos/mayripia/excloud/releases/latest")
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "excloud-update")
        .send()
        .await?
        .error_for_status()?;
    let body: serde_json::Value = response.json().await?;
    let version = body["tag_name"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("release has no tag"))?
        .trim_start_matches('v')
        .to_string();
    let url = body["assets"]
        .as_array()
        .and_then(|assets| {
            assets
                .iter()
                .find(|asset| asset["name"] == "excloud-setup.exe")
        })
        .and_then(|asset| asset["browser_download_url"].as_str())
        .ok_or_else(|| anyhow::anyhow!("release has no installer asset"))?
        .to_string();
    Ok(UpdateInfo { version, url })
}

async fn download_installer(
    net: &Network,
    url: &str,
    tx: &Sender<UiEvent>,
    ctx: &egui::Context,
) -> Result<std::path::PathBuf, String> {
    let response = net
        .direct
        .get(url)
        .header("User-Agent", "excloud-update")
        .send()
        .await
        .map_err(|err| err.to_string())?
        .error_for_status()
        .map_err(|err| err.to_string())?;
    let total = response.content_length();
    let dir = std::env::temp_dir().join("excloud-update");
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let path = dir.join("excloud-update.exe");
    let mut file = tokio::fs::File::create(&path)
        .await
        .map_err(|err| err.to_string())?;
    let mut response = response;
    let mut received = 0u64;
    while let Some(chunk) = response.chunk().await.map_err(|err| err.to_string())? {
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk)
            .await
            .map_err(|err| err.to_string())?;
        received += chunk.len() as u64;
        if let Some(total) = total.filter(|total| *total > 0) {
            let _ = tx.send(UiEvent::UpdateProgress(received as f32 / total as f32));
            ctx.request_repaint();
        }
    }
    Ok(path)
}

pub struct App {
    pub(crate) rt: tokio::runtime::Runtime,
    pub(crate) net: Arc<Network>,
    pub(crate) client_id: Arc<ClientIdManager>,
    pub(crate) session: Arc<Session>,
    pub(crate) api: Arc<Api>,
    pub(crate) paths: Paths,
    pub(crate) settings: Settings,
    pub(crate) screen: Screen,
    pub(crate) me: Option<User>,
    pub(crate) events_tx: Sender<UiEvent>,
    pub(crate) events_rx: Receiver<UiEvent>,
    pub(crate) ctx: egui::Context,
    pub(crate) login: LoginForm,
    pub(crate) window_styled: bool,
    pub(crate) diag: Option<Vec<HostReport>>,
    pub(crate) diag_running: bool,
    pub(crate) autostart: Option<bool>,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) images: ImageCache,
    /// Physical size of the rounded shell texture and its handle. Only built
    /// and drawn while the window is restored and its size has settled.
    pub(crate) bg: Option<(egui::Vec2, egui::TextureHandle)>,
    /// Small stretched copy of the shell gradient used while the rounded shell
    /// is not wanted (fullscreen, resize animations).
    pub(crate) bg_gradient: Option<egui::TextureHandle>,
    pub(crate) bg_last_size: Option<egui::Vec2>,
    /// Consecutive frames without a client-size change.
    pub(crate) bg_still_frames: u8,
    /// Last client size the 1px border region was applied for.
    pub(crate) region_for: Option<egui::Vec2>,
    pub(crate) feed: FeedState,
    pub(crate) likes: LikesState,
    pub(crate) playlists: PlaylistsState,
    pub(crate) profile: Option<ProfileState>,
    pub(crate) search: SearchState,
    pub(crate) job: Option<JobState>,
    pub(crate) queue: Queue,
    pub(crate) engine: Option<Engine>,
    pub(crate) playing: Option<NowPlaying>,
    /// Bar heights of the equalizer at the moment playback was stopped, so the
    /// row keeps showing a frozen indicator instead of losing it.
    pub(crate) eq_freeze: Option<(u64, [f32; 3])>,
    pub(crate) seek_drag: Option<f32>,
    pub(crate) handled_end: u64,
    pub(crate) handled_error: u64,
    pub(crate) hotkey_rx: Option<std::sync::mpsc::Receiver<crate::win::hotkeys::Action>>,
    pub(crate) liked_ids: HashSet<u64>,
    pub(crate) likes_bootstrapped: bool,
    pub(crate) picker: Option<PlaylistPicker>,
    pub(crate) playlist_form: Option<PlaylistForm>,
    pub(crate) playlist_edit: Option<PlaylistEditForm>,
    pub(crate) nav_back: Vec<Location>,
    pub(crate) nav_forward: Vec<Location>,
    pub(crate) screen_changed_at: Instant,
    pub(crate) discord: crate::discord::Discord,
    pub(crate) discord_key: Option<String>,
    pub(crate) discord_anchor: Option<(u64, u64, Instant)>,
    pub(crate) resume_pos: u64,
    pub(crate) resume_saved_at: Instant,
    pub(crate) about_focus: bool,
    pub(crate) my_playlist_ids: HashSet<u64>,
    pub(crate) home_viz: Vec<f32>,
    /// Spectrum frame captured on pause/stop; painted grey without decaying.
    pub(crate) viz_freeze: Option<Vec<f32>>,
    pub(crate) update: UpdateState,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, paths: Paths) -> Self {
        crate::ui::theme::apply(&cc.egui_ctx);

        let settings = Settings::load(&paths);
        crate::i18n::set(crate::i18n::resolve(settings.ui.language));
        let net = Network::build(&settings.network).expect("network client");
        let client_id = Arc::new(ClientIdManager::new(settings.client_id_cache.clone()));
        let session = Session::new(Arc::clone(&net), Arc::clone(&client_id));
        let api = Api::new(Arc::clone(&net), Arc::clone(&client_id), Arc::clone(&session));
        let (events_tx, events_rx) = mpsc::channel();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");

        let screen = if session.is_logged_in() {
            Screen::Feed
        } else {
            Screen::Connect
        };

        let engine = Engine::new(
            Arc::clone(&net),
            paths.cache_dir.clone(),
            rt.handle().clone(),
            settings.playback.volume,
            settings.playback.cache_mb * 1024 * 1024,
        )
        .map_err(|err| {
            tracing::warn!("audio engine unavailable: {err:#}");
            err
        })
        .ok();

        let hotkey_rx = crate::win::hotkeys::start(
            &settings.hotkeys.stop,
            &settings.hotkeys.next,
            cc.egui_ctx.clone(),
            settings.hotkeys.enabled,
        );
        if let Some(engine) = &engine {
            engine.set_volume(settings.playback.volume);
        }

        let mut app = Self {
            rt,
            net,
            client_id,
            session,
            api,
            paths,
            settings,
            screen,
            me: None,
            events_tx,
            events_rx,
            ctx: cc.egui_ctx.clone(),
            login: LoginForm::default(),
            window_styled: false,
            diag: None,
            diag_running: false,
            autostart: None,
            toasts: Vec::new(),
            images: ImageCache::default(),
            bg: None,
            bg_gradient: None,
            bg_last_size: None,
            bg_still_frames: 0,
            region_for: None,
            feed: FeedState::default(),
            likes: LikesState::default(),
            playlists: PlaylistsState::default(),
            profile: None,
            search: SearchState::default(),
            job: None,
            queue: Queue::new(),
            engine,
            playing: None,
            eq_freeze: None,
            seek_drag: None,
            handled_end: 0,
            handled_error: 0,
            hotkey_rx: Some(hotkey_rx),
            liked_ids: HashSet::new(),
            likes_bootstrapped: false,
            picker: None,
            playlist_form: None,
            playlist_edit: None,
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            screen_changed_at: Instant::now(),
            discord: crate::discord::Discord::spawn(),
            discord_key: None,
            discord_anchor: None,
            resume_pos: 0,
            resume_saved_at: Instant::now(),
            about_focus: false,
            my_playlist_ids: HashSet::new(),
            home_viz: Vec::new(),
            viz_freeze: None,
            update: UpdateState::default(),
        };
        if let Some(resume) = app.settings.playback.resume.clone()
            && app.settings.playback.resume_enabled
        {
            app.resume_pos = resume
                .position_ms
                .min(resume.track.duration_ms.saturating_sub(300));
            app.queue.set_items(vec![resume.track.clone()]);
            app.queue.start();
            app.playing = Some(NowPlaying {
                track: resume.track,
                url: String::new(),
                generation: 0,
            });
        }
        if app.session.is_logged_in() {
            app.spawn_fetch_me();
        }
        app.purge_old_cache();
        app
    }

    /// Deletes cached audio older than the retention window. Runs at startup
    /// and whenever the setting changes; the walk stays off the UI thread.
    pub(crate) fn purge_old_cache(&self) {
        let Some(max_age) = self.settings.playback.cache_retention.max_age() else {
            return;
        };
        let dir = self.paths.cache_dir.join("audio");
        self.rt.spawn_blocking(move || {
            let Some(cutoff) = std::time::SystemTime::now().checked_sub(max_age) else {
                return;
            };
            let Ok(entries) = std::fs::read_dir(&dir) else {
                return;
            };
            let mut removed = 0u32;
            let mut freed = 0u64;
            for entry in entries.flatten() {
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let Ok(modified) = meta.modified() else {
                    continue;
                };
                if modified < cutoff && std::fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                    freed += meta.len();
                }
            }
            if removed > 0 {
                tracing::info!("cache retention removed {removed} files ({freed} bytes)");
            }
        });
    }

    pub(crate) fn spawn_fetch_me(&self) {
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api.me().await.map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::Me(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_login(&mut self) {
        let access = self.login.access.trim().to_string();
        let refresh = self.login.refresh.trim().to_string();
        if access.is_empty() {
            self.login.error = Some(t("Enter oauth_token — or paste the cookies/JSON into the field above.", "Введите oauth_token — или вставьте cookies/JSON в поле выше.").into());
            return;
        }
        self.login.busy = true;
        self.login.error = None;

        let net = Arc::clone(&self.net);
        let client_id = Arc::clone(&self.client_id);
        let session = Arc::clone(&self.session);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = validate_tokens(&net, &client_id, &access, &refresh, &session).await;
            let _ = tx.send(UiEvent::ConnectFinished(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn logout(&mut self) {
        self.session.logout();
        self.me = None;
        self.nav_back.clear();
        self.nav_forward.clear();
        self.screen = Screen::Connect;
        self.screen_changed_at = Instant::now();
        self.login = LoginForm::default();
        self.feed = FeedState::default();
        self.likes = LikesState::default();
        self.playlists = PlaylistsState::default();
        self.profile = None;
        self.toast(t("Signed out", "Вы вышли из аккаунта"), false);
    }

    pub(crate) fn start_diagnostics(&mut self) {
        if self.diag_running {
            return;
        }
        self.diag_running = true;
        let net = Arc::clone(&self.net);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let reports = crate::net::diagnostics::diagnose(&net).await;
            let _ = tx.send(UiEvent::Diagnostics(reports));
            ctx.request_repaint();
        });
    }

    pub(crate) fn toast(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        if let Some(existing) = self.toasts.iter_mut().find(|toast| toast.text == text) {
            existing.at = Instant::now();
            return;
        }
        if self.toasts.len() >= 3 {
            self.toasts.remove(0);
        }
        self.toasts.push(Toast {
            text,
            error,
            at: Instant::now(),
        });
    }

    // ---- likes / playlists ----

    fn bootstrap_likes(&mut self) {
        if self.likes_bootstrapped || !self.session.is_logged_in() {
            return;
        }
        self.likes_bootstrapped = true;
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let mut ids = Vec::new();
            let mut next: Option<String> = None;
            loop {
                match api.my_like_ids_page(next.as_deref()).await {
                    Ok((page, more)) => {
                        ids.extend(page);
                        next = more;
                        if next.is_none() || ids.len() >= 5000 {
                            break;
                        }
                    }
                    Err(err) => {
                        tracing::warn!("like ids: {err}");
                        break;
                    }
                }
            }
            let _ = tx.send(UiEvent::LikedIds(ids));
            ctx.request_repaint();
        });
    }

    pub(crate) fn toggle_like(&mut self, track: &TrackRef) {
        if !self.session.is_logged_in() {
            self.go(Screen::Connect);
            return;
        }
        let like = !self.liked_ids.contains(&track.id);
        if like {
            self.liked_ids.insert(track.id);
            if !self.likes.tracks.items.iter().any(|item| item.id == track.id) {
                self.likes.tracks.items.insert(0, track.clone());
            }
        } else {
            self.liked_ids.remove(&track.id);
            self.likes
                .tracks
                .items
                .retain(|item| item.id != track.id);
        }
        let track_id = track.id;
        let full_track = track.clone();
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .like_track(track_id, like)
                .await
                .map_err(|err| err.user_message());
            let _ = tx.send(UiEvent::LikeDone {
                track: full_track,
                like,
                result,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn open_playlist_picker(&mut self, track: &TrackRef, pos: egui::Pos2) {
        if !self.session.is_logged_in() {
            self.go(Screen::Connect);
            return;
        }
        self.picker = Some(PlaylistPicker {
            track: track.clone(),
            pos,
            opened_at: Instant::now(),
            playlists: None,
            adding: None,
            scroll: 0.0,
        });
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .my_playlists_page(None)
                .await
                .map(|(items, _)| items)
                .map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::PickerPlaylists(result));
            ctx.request_repaint();
        });
    }

    fn add_to_playlist(&mut self, playlist_id: u64) {
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        if picker.adding.is_some() {
            return;
        }
        picker.adding = Some(playlist_id);
        let track_id = picker.track.id;
        let full_track = picker.track.clone();
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .playlist_add_track(playlist_id, track_id)
                .await
                .map_err(|err| err.user_message());
            let _ = tx.send(UiEvent::PlaylistAddDone {
                playlist_id,
                track: full_track,
                result,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn remove_from_playlist(&mut self, playlist_id: u64, track: &TrackRef, index: usize) {
        if let Some(detail) = self.playlists.detail.as_mut()
            && detail.id == playlist_id
            && let Some(playlist) = detail.playlist.as_mut()
        {
            playlist.tracks.retain(|item| item.id != track.id);
            playlist.track_count = playlist.track_count.saturating_sub(1);
        }
        if let Some(item) = self
            .playlists
            .all
            .items
            .iter_mut()
            .find(|item| item.id == playlist_id)
        {
            item.track_count = item.track_count.saturating_sub(1);
        }
        let track_id = track.id;
        let full_track = track.clone();
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .playlist_remove_track(playlist_id, track_id)
                .await
                .map_err(|err| err.user_message());
            let _ = tx.send(UiEvent::PlaylistRemoveDone {
                playlist_id,
                track: full_track,
                index,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn submit_playlist_form(&mut self) {
        let Some(form) = self.playlist_form.as_mut() else {
            return;
        };
        if form.busy {
            return;
        }
        let title = form.title.trim().to_string();
        if title.is_empty() {
            form.error = Some(t("Enter a playlist name", "Введите название плейлиста").into());
            return;
        }
        let description = form.description.trim().to_string();
        form.busy = true;
        form.error = None;
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .create_playlist(&title, &description)
                .await
                .map_err(|err| err.user_message());
            let _ = tx.send(UiEvent::PlaylistCreated(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn open_playlist_edit(&mut self) {
        let Some(detail) = self.playlists.detail.as_ref() else {
            return;
        };
        let Some(playlist) = detail.playlist.as_ref() else {
            return;
        };
        let playlist = playlist.clone();
        self.open_playlist_edit_for(&playlist);
    }

    pub(crate) fn open_playlist_edit_for(&mut self, playlist: &Playlist) {
        if self.me.is_some() && !self.is_playlist_owned(playlist) {
            return;
        }
        self.playlist_edit = Some(PlaylistEditForm {
            id: playlist.id,
            title: playlist.title.clone(),
            description: playlist.description.clone().unwrap_or_default(),
            private: playlist.sharing.as_deref() == Some("private")
                || playlist.secret_token.is_some(),
            busy: false,
            error: None,
            confirm_delete: false,
            delete_only: false,
            opened_at: Instant::now(),
        });
    }

    pub(crate) fn ask_delete_playlist(&mut self, playlist: &Playlist) {
        self.open_playlist_edit_for(playlist);
        if let Some(edit) = self.playlist_edit.as_mut() {
            edit.confirm_delete = true;
            edit.delete_only = true;
        }
    }

    fn submit_playlist_edit(&mut self) {
        let Some(edit) = self.playlist_edit.as_mut() else {
            return;
        };
        if edit.busy {
            return;
        }
        let title = edit.title.trim().to_string();
        if title.is_empty() {
            edit.error = Some(t("Enter a playlist name", "Введите название плейлиста").into());
            return;
        }
        let id = edit.id;
        let description = edit.description.trim().to_string();
        let private = edit.private;
        edit.busy = true;
        edit.error = None;
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .playlist_update(id, &title, &description, private)
                .await
                .map_err(|err| err.user_message());
            let _ = tx.send(UiEvent::PlaylistUpdated(result));
            ctx.request_repaint();
        });
    }

    fn delete_playlist(&mut self) {
        let Some(edit) = self.playlist_edit.as_mut() else {
            return;
        };
        if edit.busy {
            return;
        }
        edit.busy = true;
        edit.error = None;
        let id = edit.id;
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .playlist_delete(id)
                .await
                .map(|()| id)
                .map_err(|err| err.user_message());
            let _ = tx.send(UiEvent::PlaylistDeleted(result));
            ctx.request_repaint();
        });
    }

    fn apply_playlist_update(&mut self, mut playlist: Playlist) {
        let existing = self
            .playlists
            .all
            .items
            .iter()
            .find(|item| item.id == playlist.id)
            .cloned()
            .or_else(|| {
                self.playlists
                    .detail
                    .as_ref()
                    .and_then(|detail| detail.playlist.clone())
                    .filter(|detail| detail.id == playlist.id)
            });
        if let Some(old) = existing {
            // The PUT response omits the owner and full track list.
            if playlist.user.is_none() {
                playlist.user = old.user;
            }
            if playlist.permalink_url.is_empty() {
                playlist.permalink_url = old.permalink_url;
            }
            if playlist.artwork_url.is_none() {
                playlist.artwork_url = old.artwork_url;
            }
            if playlist.secret_token.is_none() {
                playlist.secret_token = old.secret_token;
            }
            if playlist.tracks.is_empty() && !old.tracks.is_empty() {
                playlist.tracks = old.tracks;
            }
            if playlist.track_count == 0 && old.track_count > 0 {
                playlist.track_count = old.track_count;
            }
        }
        if let Some(item) = self
            .playlists
            .all
            .items
            .iter_mut()
            .find(|item| item.id == playlist.id)
        {
            *item = playlist.clone();
        }
        if let Some(detail) = self.playlists.detail.as_mut()
            && detail.id == playlist.id
        {
            detail.playlist = Some(playlist);
            detail.loading = false;
            detail.error = None;
        }
    }

    pub(crate) fn clear_cache(&mut self) {
        let dir = self.paths.cache_dir.clone();
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = tokio::task::spawn_blocking(move || -> std::io::Result<u64> {
                let mut freed = 0;
                for entry in std::fs::read_dir(&dir)?.flatten() {
                    let path = entry.path();
                    if let Ok(meta) = entry.metadata() {
                        freed += meta.len();
                    }
                    if path.is_dir() {
                        std::fs::remove_dir_all(&path)?;
                    } else {
                        std::fs::remove_file(&path)?;
                    }
                }
                Ok(freed)
            })
            .await;
            let result = match result {
                Ok(Ok(freed)) => Ok(freed),
                Ok(Err(err)) => Err(err.to_string()),
                Err(err) => Err(err.to_string()),
            };
            let _ = tx.send(UiEvent::CacheCleared(result));
            ctx.request_repaint();
        });
    }

    fn spawn_search_fallback(&mut self, generation: u64, tokens: Vec<String>) {
        if tokens.is_empty() {
            return;
        }
        let queries: Vec<String> = tokens.iter().take(3).cloned().collect();
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = search_fallback(&api, &queries).await;
            let _ = tx.send(UiEvent::SearchFallback {
                generation,
                tokens,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn update_discord(&mut self) {
        use crate::audio::PlayState;
        use crate::discord::Update;

        let client_id = crate::discord::EMBEDDED_CLIENT_ID.to_string();
        if !self.settings.discord.enabled || client_id.is_empty() {
            if self.discord_key.is_some() {
                self.discord_key = None;
                self.discord_anchor = None;
                self.discord.send(Update::Clear);
            }
            return;
        }
        let Some(np) = self.playing.as_ref() else {
            if self.discord_key.is_some() {
                self.discord_key = None;
                self.discord_anchor = None;
                self.discord.send(Update::Clear);
            }
            return;
        };
        let Some(engine) = self.engine.as_ref() else {
            return;
        };
        let snap = engine.snapshot();
        // Presence is shown only while audio is actually running; pausing or
        // stopping removes it immediately.
        if !matches!(snap.state, PlayState::Playing | PlayState::Buffering) {
            if self.discord_key.is_some() {
                self.discord_key = None;
                self.discord_anchor = None;
                self.discord.send(Update::Clear);
            }
            return;
        }
        let key = format!("{client_id}\u{1f}{}", np.track.id);
        // Re-send only when the track changes or the position jumps away from
        // the wall-clock estimate (seek, loop restart). Sending on a timer
        // exhausts Discord's activity rate limit and delays new tracks.
        let drifted = matches!(snap.state, PlayState::Playing)
            && match self.discord_anchor {
                Some((track_id, anchor_pos, anchor_at)) if track_id == np.track.id => {
                    let expected =
                        anchor_pos + anchor_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    snap.position_ms.abs_diff(expected) > 1500
                }
                _ => false,
            };
        if self.discord_key.as_deref() == Some(key.as_str()) && !drifted {
            return;
        }
        self.discord_key = Some(key);
        self.discord_anchor = Some((np.track.id, snap.position_ms, Instant::now()));
        let artwork = np
            .track
            .artwork_url
            .as_ref()
            .map(|url| url.replace("t200x200", "t500x500"));
        self.discord.send(Update::Show {
            client_id,
            title: discord_text(&np.track.title),
            artist: discord_text(&np.track.artist),
            artwork,
            duration_ms: np.track.duration_ms,
            position_ms: snap.position_ms,
            playing: true,
        });
    }

    pub(crate) fn texture_for(&mut self, url: &str) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.images.get(url) {
            return Some(texture);
        }
        if self.images.is_known(url) {
            return None;
        }
        self.images.mark_loading(url);
        let net = Arc::clone(&self.net);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        let url_owned = url.to_string();
        self.rt.spawn(async move {
            let result = async {
                let parsed = url::Url::parse(&url_owned).map_err(|err| err.to_string())?;
                let bytes = net
                    .client_for(&parsed)
                    .get(parsed)
                    .send()
                    .await
                    .map_err(|err| err.to_string())?
                    .error_for_status()
                    .map_err(|err| err.to_string())?
                    .bytes()
                    .await
                    .map_err(|err| err.to_string())?;
                tokio::task::spawn_blocking(move || {
                    let image = image::load_from_memory(&bytes).map_err(|err| err.to_string())?;
                    let rgba = image.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    Ok::<egui::ColorImage, String>(egui::ColorImage::from_rgba_unmultiplied(
                        size,
                        rgba.as_raw(),
                    ))
                })
                .await
                .map_err(|err| err.to_string())?
            }
            .await;
            let _ = tx.send(UiEvent::Image {
                url: url_owned,
                result,
            });
            ctx.request_repaint();
        });
        None
    }

    pub(crate) fn emoji_texture(&mut self, slug: &str) -> Option<egui::TextureHandle> {
        let key = format!("emoji:{slug}");
        if let Some(texture) = self.images.get(&key) {
            return Some(texture);
        }
        if self.images.is_known(&key) {
            return None;
        }
        let file = self.paths.cache_dir.join("emoji").join(format!("{slug}.png"));
        if let Ok(bytes) = std::fs::read(&file)
            && let Ok(image) = image::load_from_memory(&bytes)
        {
            let rgba = image.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            let texture = self.ctx.load_texture(
                format!("img:{key}"),
                pixels,
                egui::TextureOptions::LINEAR,
            );
            self.images.insert(&key, texture.clone());
            return Some(texture);
        }
        self.images.mark_loading(&key);

        let net = Arc::clone(&self.net);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        let slug = slug.to_string();
        self.rt.spawn(async move {
            let mut candidates = vec![format!("{}/{slug}.png", crate::ui::emoji::CDN_BASE)];
            if slug.contains("-fe0f") {
                candidates.push(format!(
                    "{}/{}.png",
                    crate::ui::emoji::CDN_BASE,
                    slug.replace("-fe0f", "")
                ));
            }
            let mut result: Result<egui::ColorImage, String> =
                Err(t("emoji unavailable", "эмодзи недоступен").into());
            for url in candidates {
                let Ok(parsed) = url::Url::parse(&url) else {
                    continue;
                };
                let response = match net.client_for(&parsed).get(parsed).send().await {
                    Ok(response) => response,
                    Err(err) => {
                        result = Err(err.to_string());
                        continue;
                    }
                };
                if !response.status().is_success() {
                    result = Err(format!("HTTP {}", response.status()));
                    continue;
                }
                let bytes = match response.bytes().await {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        result = Err(err.to_string());
                        continue;
                    }
                };
                match image::load_from_memory(&bytes) {
                    Ok(image) => {
                        let rgba = image.to_rgba8();
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        if let Some(parent) = file.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let _ = std::fs::write(&file, &bytes);
                        result = Ok(egui::ColorImage::from_rgba_unmultiplied(
                            size,
                            rgba.as_raw(),
                        ));
                        break;
                    }
                    Err(err) => result = Err(err.to_string()),
                }
            }
            let _ = tx.send(UiEvent::Image { url: key, result });
            ctx.request_repaint();
        });
        None
    }

    // ---- loading: feed / likes / playlists ----

    pub(crate) fn load_feed_next(&mut self) {
        let state = &mut self.feed.tracks;
        if state.loading {
            return;
        }
        state.loading = true;
        state.started = true;
        let next = state.next.clone();
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .stream_page(next.as_deref())
                .await
                .map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::FeedPage(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn load_likes_next(&mut self) {
        let Some(me) = self.me.as_ref() else { return };
        let state = &mut self.likes.tracks;
        if state.loading {
            return;
        }
        state.loading = true;
        state.started = true;
        let next = state.next.clone();
        let user_id = me.id;
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .user_likes_page(user_id, next.as_deref())
                .await
                .map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::LikesPage(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn load_liked_playlists_next(&mut self) {
        let Some(me) = self.me.as_ref() else { return };
        let state = &mut self.likes.playlists;
        if state.loading {
            return;
        }
        state.loading = true;
        state.started = true;
        let next = state.next.clone();
        let user_id = me.id;
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .user_playlist_likes_page(user_id, next.as_deref())
                .await
                .map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::LikedPlaylistsPage(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn load_playlists_next(&mut self) {
        if self.me.is_none() {
            return;
        }
        let state = &mut self.playlists.all;
        if state.loading {
            return;
        }
        state.loading = true;
        state.started = true;
        let next = state.next.clone();
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .my_playlists_page(next.as_deref())
                .await
                .map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::PlaylistsPage(result));
            ctx.request_repaint();
        });
    }

    fn current_location(&self) -> Location {
        Location {
            screen: self.screen,
            profile: if self.screen == Screen::Profile {
                self.profile.as_ref().map(|profile| profile.user_id)
            } else {
                None
            },
            playlist: if self.screen == Screen::Playlists {
                self.playlists.detail.as_ref().map(|detail| detail.id)
            } else {
                None
            },
        }
    }

    pub(crate) fn go(&mut self, screen: Screen) {
        self.navigate_to(Location {
            screen,
            profile: None,
            playlist: None,
        });
    }

    fn navigate_to(&mut self, target: Location) {
        let current = self.current_location();
        if current == target {
            return;
        }
        self.nav_back.push(current);
        if self.nav_back.len() > 64 {
            self.nav_back.remove(0);
        }
        self.nav_forward.clear();
        self.apply_location(target);
    }

    pub(crate) fn go_back(&mut self) {
        if let Some(target) = self.nav_back.pop() {
            let current = self.current_location();
            self.nav_forward.push(current);
            self.apply_location(target);
        }
    }

    pub(crate) fn go_forward(&mut self) {
        if let Some(target) = self.nav_forward.pop() {
            let current = self.current_location();
            self.nav_back.push(current);
            self.apply_location(target);
        }
    }

    fn apply_location(&mut self, location: Location) {
        self.screen = location.screen;
        self.screen_changed_at = Instant::now();
        match location.screen {
            Screen::Profile => {
                let user_id = location
                    .profile
                    .or_else(|| self.me.as_ref().map(|me| me.id));
                if let Some(user_id) = user_id {
                    self.load_profile(user_id);
                }
            }
            Screen::Playlists => match location.playlist {
                Some(playlist_id) => self.load_playlist_detail(playlist_id),
                None => self.playlists.detail = None,
            },
            _ => {}
        }
    }

    pub(crate) fn open_playlist(&mut self, playlist_id: u64) {
        let same = self.screen == Screen::Playlists
            && self
                .playlists
                .detail
                .as_ref()
                .is_some_and(|detail| detail.id == playlist_id);
        if same {
            return;
        }
        self.navigate_to(Location {
            screen: Screen::Playlists,
            profile: None,
            playlist: Some(playlist_id),
        });
    }

    /// Reloads an open playlist without touching the navigation history.
    pub(crate) fn reload_playlist(&mut self, playlist_id: u64) {
        let open = self
            .playlists
            .detail
            .as_ref()
            .is_some_and(|detail| detail.id == playlist_id);
        if open {
            self.load_playlist_detail(playlist_id);
        }
    }

    fn load_playlist_detail(&mut self, playlist_id: u64) {
        self.playlists.detail = Some(PlaylistDetail {
            id: playlist_id,
            playlist: None,
            loading: true,
            error: None,
        });
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api.playlist(playlist_id).await.map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::PlaylistTracks {
                playlist_id,
                result,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn is_playlist_owned(&self, playlist: &Playlist) -> bool {
        let owner_matches = self
            .me
            .as_ref()
            .is_some_and(|me| playlist.user.as_ref().is_some_and(|user| user.id == me.id));
        owner_matches || self.my_playlist_ids.contains(&playlist.id)
    }

    /// Fills in missing metadata (title/artist/duration) for playlist entries
    /// that only arrived as ids.
    fn spawn_playlist_hydration(&self, playlist_id: u64, ids: Vec<u64>) {
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let mut tracks = Vec::new();
            for chunk in ids.chunks(50) {
                match api.tracks_by_ids(chunk).await {
                    Ok(items) => tracks.extend(items),
                    Err(err) => tracing::warn!("playlist hydration failed: {err}"),
                }
            }
            if !tracks.is_empty() {
                let _ = tx.send(UiEvent::PlaylistHydrated {
                    playlist_id,
                    tracks,
                });
                ctx.request_repaint();
            }
        });
    }

    // ---- loading: profiles ----

    pub(crate) fn open_profile(&mut self, user_id: u64) {
        let same = self.screen == Screen::Profile
            && self
                .profile
                .as_ref()
                .is_some_and(|profile| profile.user_id == user_id);
        if same {
            return;
        }
        self.navigate_to(Location {
            screen: Screen::Profile,
            profile: Some(user_id),
            playlist: None,
        });
    }

    fn load_profile(&mut self, user_id: u64) {
        let mut profile = ProfileState::new(user_id);
        if let Some(me) = &self.me
            && me.id == user_id
        {
            profile.user = Some(me.clone());
        }
        self.profile = Some(profile);
        if self.profile.as_ref().is_some_and(|p| p.user.is_none()) {
            self.spawn_profile_user(user_id);
        }
        self.load_profile_tab_next(ProfileTab::Tracks);
    }

    fn spawn_profile_user(&mut self, user_id: u64) {
        if let Some(profile) = &mut self.profile {
            profile.loading_user = true;
        }
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api.user(user_id).await.map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::ProfileUser { user_id, result });
            ctx.request_repaint();
        });
    }

    pub(crate) fn load_profile_tab_next(&mut self, tab: ProfileTab) {
        let (user_id, next) = {
            let Some(profile) = self.profile.as_mut() else {
                return;
            };
            let user_id = profile.user_id;
            let next = match tab {
                ProfileTab::Tracks => {
                    if profile.tracks.loading {
                        return;
                    }
                    profile.tracks.loading = true;
                    profile.tracks.started = true;
                    profile.tracks.next.clone()
                }
                ProfileTab::Likes => {
                    if profile.likes.loading {
                        return;
                    }
                    profile.likes.loading = true;
                    profile.likes.started = true;
                    profile.likes.next.clone()
                }
                ProfileTab::Reposts => {
                    if profile.reposts.loading {
                        return;
                    }
                    profile.reposts.loading = true;
                    profile.reposts.started = true;
                    profile.reposts.next.clone()
                }
                ProfileTab::Playlists => {
                    if profile.playlists.loading {
                        return;
                    }
                    profile.playlists.loading = true;
                    profile.playlists.started = true;
                    profile.playlists.next.clone()
                }
                ProfileTab::Followings => {
                    if profile.followings.loading {
                        return;
                    }
                    profile.followings.loading = true;
                    profile.followings.started = true;
                    profile.followings.next.clone()
                }
            };
            (user_id, next)
        };

        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            match tab {
                ProfileTab::Tracks => {
                    let result = api
                        .user_tracks_page(user_id, next.as_deref())
                        .await
                        .map_err(|err| format!("{err}"));
                    let _ = tx.send(UiEvent::ProfileTracks { user_id, result });
                }
                ProfileTab::Likes => {
                    let result = api
                        .user_likes_page(user_id, next.as_deref())
                        .await
                        .map_err(|err| format!("{err}"));
                    let _ = tx.send(UiEvent::ProfileLikes { user_id, result });
                }
                ProfileTab::Reposts => {
                    let result = api
                        .user_reposts_page(user_id, next.as_deref())
                        .await
                        .map_err(|err| format!("{err}"));
                    let _ = tx.send(UiEvent::ProfileReposts { user_id, result });
                }
                ProfileTab::Playlists => {
                    let result = api
                        .user_playlists_page(user_id, next.as_deref())
                        .await
                        .map_err(|err| format!("{err}"));
                    let _ = tx.send(UiEvent::ProfilePlaylists { user_id, result });
                }
                ProfileTab::Followings => {
                    let result = api
                        .user_followings_page(user_id, next.as_deref())
                        .await
                        .map_err(|err| format!("{err}"));
                    let _ = tx.send(UiEvent::ProfileFollowings { user_id, result });
                }
            }
            ctx.request_repaint();
        });
    }

    pub(crate) fn set_profile_tab(&mut self, tab: ProfileTab) {
        let Some(profile) = self.profile.as_mut() else {
            return;
        };
        if profile.tab == tab {
            return;
        }
        profile.tab = tab;
        let started = match tab {
            ProfileTab::Tracks => profile.tracks.started,
            ProfileTab::Likes => profile.likes.started,
            ProfileTab::Reposts => profile.reposts.started,
            ProfileTab::Playlists => profile.playlists.started,
            ProfileTab::Followings => profile.followings.started,
        };
        if !started {
            self.load_profile_tab_next(tab);
        }
    }

    pub(crate) fn toggle_follow(&mut self) {
        let Some(profile) = self.profile.as_mut() else {
            return;
        };
        if profile.follow_busy {
            return;
        }
        let user_id = profile.user_id;
        let follow = !profile.following.unwrap_or(false);
        profile.follow_busy = true;

        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .follow_user(user_id, follow)
                .await
                .map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::FollowDone { user_id, result });
            ctx.request_repaint();
        });
    }

    // ---- loading: search ----

    pub(crate) fn maybe_start_search(&mut self) {
        let query = self.search.query.trim().to_string();
        if query.is_empty() || query == self.search.active_query {
            return;
        }
        if self.search.last_edit.elapsed() < Duration::from_millis(320) {
            return;
        }
        self.start_search(&query);
    }

    pub(crate) fn start_search(&mut self, query: &str) {
        self.search.active_query = query.to_string();
        self.search.generation += 1;
        self.search.fallback_used = false;
        self.search.tracks.reset();
        self.search.users.reset();
        self.search.playlists.reset();
        self.load_search_more();
    }

    pub(crate) fn load_search_more(&mut self) {
        if self.search.active_query.is_empty() {
            return;
        }
        let generation = self.search.generation;
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        let query = self.search.active_query.clone();

        match self.search.tab {
            SearchTab::Tracks => {
                let state = &mut self.search.tracks;
                if state.loading {
                    return;
                }
                state.loading = true;
                state.started = true;
                let next = state.next.clone();
                self.rt.spawn(async move {
                    let result = api
                        .search_tracks_page(&query, next.as_deref())
                        .await
                        .map_err(|err| format!("{err}"));
                    let _ = tx.send(UiEvent::SearchTracks { generation, result });
                    ctx.request_repaint();
                });
            }
            SearchTab::Users => {
                let state = &mut self.search.users;
                if state.loading {
                    return;
                }
                state.loading = true;
                state.started = true;
                let next = state.next.clone();
                self.rt.spawn(async move {
                    let result = api
                        .search_users_page(&query, next.as_deref())
                        .await
                        .map_err(|err| format!("{err}"));
                    let _ = tx.send(UiEvent::SearchUsers { generation, result });
                    ctx.request_repaint();
                });
            }
            SearchTab::Playlists => {
                let state = &mut self.search.playlists;
                if state.loading {
                    return;
                }
                state.loading = true;
                state.started = true;
                let next = state.next.clone();
                self.rt.spawn(async move {
                    let result = api
                        .search_playlists_page(&query, next.as_deref())
                        .await
                        .map_err(|err| format!("{err}"));
                    let _ = tx.send(UiEvent::SearchPlaylists { generation, result });
                    ctx.request_repaint();
                });
            }
        }
    }

    // ---- full-collection jobs ----

    pub(crate) fn start_job(&mut self, source: CollectionSource, label: String, mode: JobMode) {
        if self.job.as_ref().is_some_and(|job| job.busy) {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.job = Some(JobState {
            label,
            loaded: 0,
            cancel: Arc::clone(&cancel),
            busy: true,
            mode,
        });
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let progress_tx = tx.clone();
            let progress_ctx = ctx.clone();
            let progress = move |loaded: usize| {
                let _ = progress_tx.send(UiEvent::ShuffleProgress(loaded));
                progress_ctx.request_repaint();
            };
            let result = api
                .collect_tracks(&source, progress, &cancel)
                .await
                .map_err(|err| format!("{err}"));
            let _ = tx.send(UiEvent::ShuffleDone(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn cancel_job(&mut self) {
        if let Some(job) = &mut self.job {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn handle_event(&mut self, event: UiEvent) {
        match event {
            UiEvent::Me(Ok(user)) => {
                self.me = Some(user);
                self.bootstrap_likes();
            }
            UiEvent::Me(Err(err)) => {
                tracing::warn!("loading /me failed: {err}");
                self.toast(crate::trf!("Profile failed to load: {err}", "Профиль не загружен: {err}"), true);
            }
            UiEvent::ConnectFinished(Ok(user)) => {
                self.login.busy = false;
                self.login.error = None;
                self.login.paste.clear();
                self.login.access.clear();
                self.login.refresh.clear();
                self.me = Some(user);
                self.nav_back.clear();
                self.nav_forward.clear();
                self.screen = Screen::Likes;
                self.screen_changed_at = Instant::now();
                self.toast(t("Account connected", "Аккаунт подключён"), false);
                self.bootstrap_likes();
            }
            UiEvent::ConnectFinished(Err(err)) => {
                self.login.busy = false;
                self.login.error = Some(err);
            }
            UiEvent::Diagnostics(reports) => {
                self.diag_running = false;
                self.diag = Some(reports);
            }
            UiEvent::Toast(text) => self.toast(text, true),
            UiEvent::PlayUrl {
                track,
                start_ms,
                result,
            } => {
                let pending = self
                    .playing
                    .as_ref()
                    .is_some_and(|np| np.track.id == track.id && np.url.is_empty());
                if !pending {
                    return;
                }
                match result {
                    Ok(url) => {
                        if let Some(engine) = &self.engine {
                            let key = crate::audio::download::cache_key(track.id, "stream");
                            engine.play(
                                track.id,
                                track.duration_ms,
                                key,
                                url.clone(),
                                start_ms,
                            );
                            let generation = engine.snapshot().generation;
                            self.playing = Some(NowPlaying {
                                track,
                                url,
                                generation,
                            });
                            self.handled_end = 0;
                            self.handled_error = 0;
                        }
                    }
                    Err(err) => {
                        self.playing = None;
                        self.toast(crate::trf!("Could not get the stream: {err}", "Не удалось получить поток: {err}"), true);
                    }
                }
            }
            UiEvent::Image { url, result } => match result {
                Ok(image) => {
                    let texture = self
                        .ctx
                        .load_texture(format!("img:{url}"), image, egui::TextureOptions::LINEAR);
                    self.images.insert(&url, texture);
                }
                Err(err) => {
                    tracing::debug!("image {url}: {err}");
                    self.images.mark_failed(&url);
                }
            },
            UiEvent::FeedPage(result) => self.feed.tracks.apply(result),
            UiEvent::LikesPage(result) => self.likes.tracks.apply(result),
            UiEvent::LikedPlaylistsPage(result) => self.likes.playlists.apply(result),
            UiEvent::PlaylistsPage(result) => {
                if let Ok((items, _)) = &result {
                    for playlist in items {
                        self.my_playlist_ids.insert(playlist.id);
                    }
                }
                self.playlists.all.apply(result);
            }
            UiEvent::PlaylistTracks {
                playlist_id,
                result,
            } => {
                let mut hydrate: Vec<u64> = Vec::new();
                if let Some(detail) = self.playlists.detail.as_mut()
                    && detail.id == playlist_id
                {
                    detail.loading = false;
                    match result {
                        Ok(playlist) => {
                            hydrate = playlist
                                .tracks
                                .iter()
                                .filter(|track| track.needs_hydration())
                                .map(|track| track.id)
                                .collect();
                            detail.playlist = Some(playlist);
                            detail.error = None;
                        }
                        Err(err) => detail.error = Some(err),
                    }
                }
                if !hydrate.is_empty() {
                    self.spawn_playlist_hydration(playlist_id, hydrate);
                }
            }
            UiEvent::PlaylistHydrated {
                playlist_id,
                tracks,
            } => {
                if let Some(detail) = self.playlists.detail.as_mut()
                    && detail.id == playlist_id
                    && let Some(playlist) = detail.playlist.as_mut()
                {
                    let fresh: HashMap<u64, Track> =
                        tracks.into_iter().map(|track| (track.id, track)).collect();
                    for item in playlist.tracks.iter_mut() {
                        if let Some(track) = fresh.get(&item.id) {
                            *item = track.clone();
                        }
                    }
                }
            }
            UiEvent::ProfileUser { user_id, result } => {
                if let Some(profile) = self.profile.as_mut()
                    && profile.user_id == user_id
                {
                    profile.loading_user = false;
                    match result {
                        Ok(user) => profile.user = Some(user),
                        Err(err) => profile.error = Some(err),
                    }
                }
            }
            UiEvent::ProfileTracks { user_id, result } => {
                if let Some(profile) = self.profile.as_mut()
                    && profile.user_id == user_id
                {
                    profile.tracks.apply(result);
                }
            }
            UiEvent::ProfileLikes { user_id, result } => {
                if let Some(profile) = self.profile.as_mut()
                    && profile.user_id == user_id
                {
                    profile.likes.apply(result);
                }
            }
            UiEvent::ProfileReposts { user_id, result } => {
                if let Some(profile) = self.profile.as_mut()
                    && profile.user_id == user_id
                {
                    profile.reposts.apply(result);
                }
            }
            UiEvent::ProfilePlaylists { user_id, result } => {
                if let Some(profile) = self.profile.as_mut()
                    && profile.user_id == user_id
                {
                    profile.playlists.apply(result);
                }
            }
            UiEvent::ProfileFollowings { user_id, result } => {
                if let Some(profile) = self.profile.as_mut()
                    && profile.user_id == user_id
                {
                    profile.followings.apply(result);
                }
            }
            UiEvent::FollowDone { user_id, result } => {
                if let Some(profile) = self.profile.as_mut()
                    && profile.user_id == user_id
                {
                    profile.follow_busy = false;
                    match result {
                        Ok(()) => {
                            let now_following = !profile.following.unwrap_or(false);
                            profile.following = Some(now_following);
                            let message = if now_following {
                                t("Followed", "Подписка оформлена")
                            } else {
                                t("Unfollowed", "Вы отписались")
                            };
                            self.toast(message, false);
                        }
                        Err(err) => self.toast(crate::trf!("SoundCloud rejected the action: {err}", "SoundCloud отклонил действие: {err}"), true),
                    }
                }
            }
            UiEvent::SearchTracks { generation, result } => {
                if generation == self.search.generation {
                    if let Ok((items, next)) = &result
                        && items.is_empty()
                        && next.is_none()
                        && !self.search.fallback_used
                    {
                        let tokens: Vec<String> = self
                            .search
                            .active_query
                            .split_whitespace()
                            .map(|token| token.to_lowercase())
                            .collect();
                        if tokens.len() >= 2 {
                            self.search.fallback_used = true;
                            self.spawn_search_fallback(generation, tokens);
                        }
                    }
                    self.search.tracks.apply(result);
                }
            }
            UiEvent::SearchUsers { generation, result } => {
                if generation == self.search.generation {
                    self.search.users.apply(result);
                }
            }
            UiEvent::SearchPlaylists { generation, result } => {
                if generation == self.search.generation {
                    self.search.playlists.apply(result);
                }
            }
            UiEvent::ShuffleProgress(loaded) => {
                if let Some(job) = &mut self.job {
                    job.loaded = loaded;
                }
            }
            UiEvent::ShuffleDone(result) => {
                let Some(mut job) = self.job.take() else {
                    return;
                };
                job.busy = false;
                match result {
                    Ok(items) => {
                        let total = items.len();
                        self.queue.shuffle = job.mode == JobMode::Shuffle;
                        self.queue.set_items(items);
                        let verb = if job.mode == JobMode::Shuffle {
                            t("shuffled", "перемешано")
                        } else {
                            t("queued", "в очереди")
                        };
                        self.toast(crate::trf!("{total} tracks {verb}", "{total} треков {verb}"), false);
                        let first = self.queue.start().cloned();
                        if let Some(track) = first {
                            self.play_track(track, 0);
                        }
                    }
                    Err(err) => {
                        if err.contains("cancelled") {
                            self.toast(t("Queue build cancelled", "Сборка очереди отменена"), false);
                        } else {
                            self.toast(crate::trf!("Could not build the queue: {err}", "Не удалось собрать треки: {err}"), true);
                        }
                    }
                }
            }
            UiEvent::LikedIds(ids) => {
                self.liked_ids.extend(ids);
            }
            UiEvent::LikeDone {
                track,
                like,
                result,
            } => match result {
                Ok(()) => {}
                Err(err) => {
                    if like {
                        self.liked_ids.remove(&track.id);
                        self.likes
                            .tracks
                            .items
                            .retain(|item| item.id != track.id);
                    } else {
                        self.liked_ids.insert(track.id);
                        if !self.likes.tracks.items.iter().any(|item| item.id == track.id) {
                            self.likes.tracks.items.insert(0, track);
                        }
                    }
                    self.toast(crate::trf!("Could not update the like: {err}", "Не удалось обновить лайк: {err}"), true);
                }
            },
            UiEvent::PlaylistAddDone {
                playlist_id,
                track,
                result,
            } => {
                if let Some(picker) = self.picker.as_mut() {
                    picker.adding = None;
                }
                match result {
                    Ok(()) => {
                        self.picker = None;
                        self.toast(t("Track added to the playlist", "Трек добавлен в плейлист"), false);
                        if let Some(detail) = self.playlists.detail.as_mut()
                            && detail.id == playlist_id
                            && let Some(playlist) = detail.playlist.as_mut()
                        {
                            if !playlist.tracks.iter().any(|item| item.id == track.id) {
                                playlist.tracks.push(Track {
                                    id: track.id,
                                    title: track.title.clone(),
                                    permalink_url: track.permalink_url.clone(),
                                    artwork_url: track.artwork_url.clone(),
                                    duration: track.duration_ms,
                                    full_duration: Some(track.duration_ms),
                                    streamable: track.playable,
                                    track_authorization: None,
                                    user: Some(User {
                                        id: track.user_id,
                                        username: track.artist.clone(),
                                        ..Default::default()
                                    }),
                                    ..Default::default()
                                });
                            }
                            playlist.track_count = playlist.track_count.max(playlist.tracks.len() as u64);
                        }
                        if let Some(item) = self
                            .playlists
                            .all
                            .items
                            .iter_mut()
                            .find(|item| item.id == playlist_id)
                        {
                            item.track_count += 1;
                        }
                    }
                    Err(err) => {
                        tracing::warn!("add_to_playlist failed: {err}");
                        self.toast(crate::trf!("Could not add the track: {err}", "Не удалось добавить трек: {err}"), true);
                    }
                }
            }
            UiEvent::PlaylistRemoveDone {
                playlist_id,
                track,
                index,
                result,
            } => {
                if let Err(err) = result {
                    tracing::warn!("remove_from_playlist failed: {err}");
                    if let Some(detail) = self.playlists.detail.as_mut()
                        && detail.id == playlist_id
                        && let Some(playlist) = detail.playlist.as_mut()
                    {
                        if !playlist.tracks.iter().any(|item| item.id == track.id) {
                            let at = index.min(playlist.tracks.len());
                            playlist.tracks.insert(at, track_from_ref(&track));
                        }
                        playlist.track_count += 1;
                    }
                    if let Some(item) = self
                        .playlists
                        .all
                        .items
                        .iter_mut()
                        .find(|item| item.id == playlist_id)
                    {
                        item.track_count += 1;
                    }
                    self.toast(crate::trf!("Could not remove the track: {err}", "Не удалось удалить трек: {err}"), true);
                }
            }
            UiEvent::PlaylistCreated(result) => {
                let Some(mut form) = self.playlist_form.take() else {
                    return;
                };
                form.busy = false;
                match result {
                    Ok(playlist) => {
                        self.toast(crate::trf!("Playlist “{}” created", "Плейлист «{}» создан", playlist.title), false);
                        self.my_playlist_ids.insert(playlist.id);
                        self.playlists.all.reset();
                        self.load_playlists_next();
                        self.open_playlist(playlist.id);
                    }
                    Err(err) => {
                        form.error = Some(crate::trf!("Could not create the playlist: {err}", "Не удалось создать плейлист: {err}"));
                        self.playlist_form = Some(form);
                    }
                }
            }
            UiEvent::PlaylistUpdated(result) => {
                let Some(edit) = self.playlist_edit.as_mut() else {
                    return;
                };
                edit.busy = false;
                match result {
                    Ok(playlist) => {
                        self.playlist_edit = None;
                        self.toast(t("Playlist updated", "Плейлист обновлён"), false);
                        self.apply_playlist_update(playlist);
                    }
                    Err(err) => {
                        if let Some(edit) = self.playlist_edit.as_mut() {
                            edit.error = Some(err.clone());
                        }
                        self.toast(crate::trf!("Could not save the playlist: {err}", "Не удалось сохранить плейлист: {err}"), true);
                    }
                }
            }
            UiEvent::PlaylistDeleted(result) => {
                let Some(edit) = self.playlist_edit.as_mut() else {
                    return;
                };
                edit.busy = false;
                match result {
                    Ok(playlist_id) => {
                        self.playlist_edit = None;
                        self.my_playlist_ids.remove(&playlist_id);
                        self.playlists
                            .all
                            .items
                            .retain(|playlist| playlist.id != playlist_id);
                        if self
                            .playlists
                            .detail
                            .as_ref()
                            .is_some_and(|detail| detail.id == playlist_id)
                        {
                            self.playlists.detail = None;
                        }
                        self.toast(t("Playlist deleted", "Плейлист удалён"), false);
                    }
                    Err(err) => {
                        if let Some(edit) = self.playlist_edit.as_mut() {
                            edit.error = Some(err.clone());
                        }
                        self.toast(crate::trf!("Could not delete the playlist: {err}", "Не удалось удалить плейлист: {err}"), true);
                    }
                }
            }
            UiEvent::PickerPlaylists(result) => {
                if let Ok(items) = &result {
                    for playlist in items {
                        self.my_playlist_ids.insert(playlist.id);
                    }
                }
                if let Some(picker) = self.picker.as_mut() {
                    picker.playlists = Some(result);
                }
            }
            UiEvent::SearchFallback {
                generation,
                tokens,
                result,
            } => {
                if generation != self.search.generation {
                    return;
                }
                let state = &mut self.search.tracks;
                state.loading = false;
                match result {
                    Ok((items, _)) => {
                        let filtered: Vec<TrackRef> = items
                            .into_iter()
                            .filter(|track| {
                                let hay = format!("{} {}", track.title, track.artist)
                                    .to_lowercase();
                                tokens.iter().all(|token| hay.contains(token))
                            })
                            .collect();
                        if !filtered.is_empty() {
                            state.items = filtered;
                            state.error = None;
                        }
                    }
                    Err(err) => {
                        if state.items.is_empty() {
                            state.error = Some(err);
                        }
                    }
                }
            }
            UiEvent::Updates(result) => {
                self.update.checking = false;
                match result {
                    Ok(info) => {
                        self.update.latest = Some(info.version);
                        self.update.asset_url = Some(info.url);
                        self.update.error = None;
                    }
                    Err(err) => {
                        self.update.error = Some(err);
                    }
                }
            }
            UiEvent::UpdateProgress(fraction) => self.update.progress = Some(fraction),
            UiEvent::UpdateDownloaded(result) => match result {
                Ok(path) => self.launch_update(path),
                Err(err) => {
                    self.update.progress = None;
                    self.update.error = Some(err);
                }
            },
            UiEvent::CacheCleared(result) => match result {
                Ok(bytes) => self.toast(
                    crate::trf!("Cache cleared · {:.1} MB", "Кэш очищен · {:.1} МБ", bytes as f64 / 1_048_576.0),
                    false,
                ),
                Err(err) => self.toast(crate::trf!("Could not clear the cache: {err}", "Не удалось очистить кэш: {err}"), true),
            },
        }
    }

    fn paint_background(&mut self, ctx: &egui::Context) {
        use crate::ui::theme;
        let screen = ctx.content_rect();
        let size = screen.size();
        #[cfg(target_os = "windows")]
        let maximized = crate::win::native::is_maximized();
        #[cfg(not(target_os = "windows"))]
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let ppp = ctx.pixels_per_point();
        let inset = (ppp.ceil() as i32).max(1);
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));

        let moving = self
            .bg_last_size
            .is_some_and(|prev| (prev - size).length() > 0.5);
        self.bg_last_size = Some(size);
        self.bg_still_frames = if moving {
            0
        } else {
            (self.bg_still_frames + 1).min(3)
        };
        // While the size changes every frame (edge drag, OS maximize/restore
        // zoom) draw the cheap stretched gradient with square corners. A small
        // delay before rounding prevents a rounded flash on the last zoom frame.
        let rounded = !maximized && self.bg_still_frames >= 2;

        let gradient = self
            .bg_gradient
            .get_or_insert_with(|| {
                let n = 64;
                let lerp = |a: [u8; 4], b: [u8; 4], t: f32| -> [f32; 3] {
                    [
                        a[0] as f32 + (b[0] as f32 - a[0] as f32) * t,
                        a[1] as f32 + (b[1] as f32 - a[1] as f32) * t,
                        a[2] as f32 + (b[2] as f32 - a[2] as f32) * t,
                    ]
                };
                let mut pixels = Vec::with_capacity(n * n);
                for y in 0..n {
                    let v = (y as f32 + 0.5) / n as f32;
                    for x in 0..n {
                        let u = (x as f32 + 0.5) / n as f32;
                        let top = lerp(
                            theme::GRAD_TOP.to_array(),
                            theme::GRAD_TOP_RIGHT.to_array(),
                            u,
                        );
                        let bottom = lerp(
                            theme::GRAD_BOTTOM_LEFT.to_array(),
                            theme::GRAD_BOTTOM.to_array(),
                            u,
                        );
                        pixels.push(egui::Color32::from_rgb(
                            (top[0] + (bottom[0] - top[0]) * v) as u8,
                            (top[1] + (bottom[1] - top[1]) * v) as u8,
                            (top[2] + (bottom[2] - top[2]) * v) as u8,
                        ));
                    }
                }
                ctx.load_texture(
                    "app-bg-flat",
                    egui::ColorImage::new([n, n], pixels),
                    egui::TextureOptions::LINEAR,
                )
            })
            .clone();

        // The 1px region (see clip_window_border) hides the outermost window
        // ring, so the rounded texture is generated for the visible area only:
        // its first row/column then land on the first visible row/column and
        // the full 26px arc stays inside the window at all four corners.
        let w = (size.x * ppp).round().max(1.0);
        let h = (size.y * ppp).round().max(1.0);
        let dims = egui::vec2(w - 2.0 * inset as f32, h - 2.0 * inset as f32);
        let stale = match &self.bg {
            Some((old, _)) => (*old - dims).length() > 0.5,
            None => true,
        };
        if rounded && stale {
            let tw = dims.x.max(1.0) as usize;
            let th = dims.y.max(1.0) as usize;
            let radius = theme::RADIUS_SHELL as f32 * ppp;
            let center = egui::pos2(tw as f32 * 0.5, th as f32 * 0.5);
            let inner = egui::vec2(tw as f32 * 0.5 - radius, th as f32 * 0.5 - radius);
            let feather = ppp.max(1.0);
            let band = radius + 1.0;
            let lerp = |a: [u8; 4], b: [u8; 4], t: f32| -> [f32; 3] {
                [
                    a[0] as f32 + (b[0] as f32 - a[0] as f32) * t,
                    a[1] as f32 + (b[1] as f32 - a[1] as f32) * t,
                    a[2] as f32 + (b[2] as f32 - a[2] as f32) * t,
                ]
            };
            let mut top = Vec::with_capacity(tw);
            let mut bottom = Vec::with_capacity(tw);
            for x in 0..tw {
                let u = (x as f32 + 0.5) / tw as f32;
                top.push(lerp(
                    theme::GRAD_TOP.to_array(),
                    theme::GRAD_TOP_RIGHT.to_array(),
                    u,
                ));
                bottom.push(lerp(
                    theme::GRAD_BOTTOM_LEFT.to_array(),
                    theme::GRAD_BOTTOM.to_array(),
                    u,
                ));
            }
            let mut pixels = Vec::with_capacity(tw * th);
            for y in 0..th {
                let v = (y as f32 + 0.5) / th as f32;
                let cy = y as f32 + 0.5;
                let near_y = cy < band || cy > th as f32 - band;
                for x in 0..tw {
                    let a = top[x];
                    let b = bottom[x];
                    let r = a[0] + (b[0] - a[0]) * v;
                    let g = a[1] + (b[1] - a[1]) * v;
                    let bl = a[2] + (b[2] - a[2]) * v;
                    // Only the corner boxes have partial alpha; the straight
                    // edges are opaque by construction, so skip the SDF there.
                    let cx = x as f32 + 0.5;
                    let alpha = if near_y && (cx < band || cx > tw as f32 - band) {
                        let qx = (cx - center.x).abs() - inner.x;
                        let qy = (cy - center.y).abs() - inner.y;
                        let outside = egui::vec2(qx.max(0.0), qy.max(0.0)).length();
                        let sd = outside + qx.max(qy).min(0.0) - radius;
                        ((feather * 0.5 - sd) / feather).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    pixels.push(egui::Color32::from_rgba_premultiplied(
                        (r * alpha) as u8,
                        (g * alpha) as u8,
                        (bl * alpha) as u8,
                        (alpha * 255.0) as u8,
                    ));
                }
            }
            let image = egui::ColorImage::new([tw, th], pixels);
            let handle = ctx.load_texture("app-bg", image, egui::TextureOptions::LINEAR);
            self.bg = Some((dims, handle));
        }

        let painter = ctx.layer_painter(egui::LayerId::background());
        match &self.bg {
            Some((_, texture)) if rounded => {
                // Paint onto the visible area; the quad's top row is presented
                // one pixel lower by the swapchain, which is exactly the 1px
                // region inset, so the texture's first row lands on the first
                // visible row (and its first column on the first visible
                // column, hence the horizontal inset).
                let ip = inset as f32 / ppp;
                let rect = egui::Rect::from_min_max(
                    screen.min + egui::vec2(ip, 0.0),
                    egui::pos2(
                        screen.left() + ip + dims.x / ppp,
                        screen.top() + dims.y / ppp,
                    ),
                );
                painter.image(texture.id(), rect, uv, egui::Color32::WHITE);
            }
            _ => {
                painter.image(gradient.id(), screen, uv, egui::Color32::WHITE);
            }
        }

        #[cfg(target_os = "windows")]
        {
            let want = if maximized { None } else { Some(size) };
            if self.region_for != want {
                crate::win::native::clip_window_border(inset, maximized);
                self.region_for = want;
            }
        }
        if !rounded && !maximized {
            ctx.request_repaint();
        }
    }

    fn draw_titlebar(&mut self, ui: &mut egui::Ui) {
        use crate::ui::theme;
        egui::Panel::top("titlebar")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 8)))
            .show(ui, |ui| {
                let drag_rect = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), 30.0),
                );
                let drag = ui.interact(
                    drag_rect,
                    egui::Id::new("titlebar-drag"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    toggle_maximized(ui.ctx());
                }
                ui.horizontal(|ui| {
                    ui.set_height(30.0);
                    // Keeps the wordmark at the same x position the icon used to occupy.
                    let _ = ui.allocate_exact_size(egui::vec2(19.0, 17.0), egui::Sense::hover());
                    let font = egui::FontId::proportional(15.0);
                    let ex = ui.painter().layout_no_wrap("ex".to_owned(), font.clone(), theme::ACCENT);
                    let cloud =
                        ui.painter().layout_no_wrap("/cloud".to_owned(), font, theme::TEXT);
                    let word_w = ex.size().x + 1.0 + cloud.size().x;
                    let (wordmark, _) =
                        ui.allocate_exact_size(egui::vec2(word_w, 30.0), egui::Sense::hover());
                    // Painted by hand so the wordmark sits exactly on the same
                    // vertical axis as the nav arrows.
                    let center_y = wordmark.center().y + 1.5;
                    ui.painter().galley(
                        egui::pos2(wordmark.left(), center_y - ex.size().y * 0.5),
                        ex,
                        theme::ACCENT,
                    );
                    ui.painter().galley(
                        egui::pos2(
                            wordmark.left() + word_w - cloud.size().x,
                            center_y - cloud.size().y * 0.5,
                        ),
                        cloud,
                        theme::TEXT,
                    );
                    let brand = ui.interact(
                        wordmark,
                        egui::Id::new("wordmark-brand"),
                        egui::Sense::click(),
                    );
                    if brand.clicked() {
                        self.about_focus = true;
                        self.go(Screen::Settings);
                    }
                    brand.on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let can_back = !self.nav_back.is_empty();
                        let can_forward = !self.nav_forward.is_empty();
                        if nav_arrow(ui, crate::ui::icons::Icon::ChevronLeft, can_back)
                            .on_hover_text(t("Back · mouse button 4", "Назад · кнопка мыши 4"))
                            .clicked()
                        {
                            self.go_back();
                        }
                        if nav_arrow(ui, crate::ui::icons::Icon::ChevronRight, can_forward)
                            .on_hover_text(t("Forward · mouse button 5", "Вперёд · кнопка мыши 5"))
                            .clicked()
                        {
                            self.go_forward();
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.horizontal(|ui| {
                            traffic_lights(ui);
                        });
                    });
                });
                let search_rect = egui::Rect::from_center_size(
                    egui::pos2(drag_rect.center().x + 12.0, drag_rect.center().y),
                    egui::vec2(235.0, 30.0),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(search_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| self.titlebar_search(ui),
                );
            });
    }

    fn titlebar_search(&mut self, ui: &mut egui::Ui) {
        use crate::ui::theme;
        egui::Frame::NONE
            .fill(theme::PANEL)
            .corner_radius(egui::CornerRadius::same(10))
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
                    crate::ui::icons::paint(ui, rect, crate::ui::icons::Icon::Search, theme::MUTED);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.search.query)
                            .frame(egui::Frame::NONE)
                            .vertical_align(egui::Align::Center)
                            .margin(egui::Margin::symmetric(4, 0))
                            .desired_width(170.0)
                            .hint_text(egui::RichText::new(t("Search", "Поиск")).size(12.5).color(theme::MUTED)),
                    );
                    if response.changed() {
                        self.search.last_edit = Instant::now();
                        if self.screen != Screen::Search {
                            self.go(Screen::Search);
                        }
                    }
                });
            });
    }

    fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        use crate::ui::icons::Icon;
        use crate::ui::theme;
        use crate::ui::widgets;
        let logged_in = self.session.is_logged_in();
        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(238.0)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                        let panel = ui.max_rect();
                        let card = egui::Rect::from_min_max(
                            egui::pos2(panel.left() + 12.0, panel.top() + 8.0),
                            egui::pos2(panel.right() - 8.0, panel.bottom() - 12.0),
                        );
                        // The bottom-left corner is concentric with the window
                        // shell's arc (center 26px from both edges), so the two
                        // curves stay parallel instead of crossing.
                        let radius = egui::CornerRadius {
                            nw: 20,
                            ne: 20,
                            sw: 14,
                            se: 20,
                        };
                        ui.painter().add(theme::soft_shadow(12).as_shape(card, radius));
                        ui.painter().rect(
                            card,
                            radius,
                            theme::SIDEBAR,
                            egui::Stroke::new(1.0, theme::BORDER),
                            egui::StrokeKind::Inside,
                        );
                        let mut ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(card.shrink2(egui::vec2(10.0, 12.0)))
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        ui.set_width(ui.available_width());
                        ui.label(
                            egui::RichText::new(t("LIBRARY", "БИБЛИОТЕКА"))
                                .color(theme::MUTED)
                                .size(10.0)
                                .strong(),
                        );
                        ui.add_space(6.0);
                        let items = [
                            (Screen::Feed, Icon::Feed, t("Feed", "Лента")),
                            (Screen::Home, Icon::Home, t("Home", "Главная")),
                            (Screen::Search, Icon::Search, t("Search", "Поиск")),
                            (Screen::Likes, Icon::Heart, t("Likes", "Лайки")),
                            (Screen::Playlists, Icon::Library, t("Playlists", "Плейлисты")),
                            (Screen::Profile, Icon::User, t("My profile", "Мой профиль")),
                        ];
                        for (screen, icon, label) in items {
                            ui.add_space(2.0);
                            let selected = self.screen == screen;
                            if widgets::nav_item(&mut ui, selected, icon, label).clicked() {
                                if screen.requires_auth() && !logged_in {
                                    self.go(Screen::Connect);
                                } else if screen == Screen::Profile {
                                    if let Some(me) = self.me.clone() {
                                        self.open_profile(me.id);
                                    } else {
                                        self.go(Screen::Connect);
                                    }
                                } else {
                                    self.go(screen);
                                }
                            }
                        }

                        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                            ui.add_space(6.0);
                            match self.me.clone() {
                                Some(user) => {
                                    ui.horizontal(|ui| {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(26.0, 26.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(
                                            rect.center(),
                                            13.0,
                                            theme::PANEL,
                                        );
                                        let initial = user
                                            .username
                                            .chars()
                                            .next()
                                            .map(|c| c.to_uppercase().to_string())
                                            .unwrap_or_default();
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            initial,
                                            egui::FontId::proportional(12.0),
                                            theme::TEXT,
                                        );
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 0.0;
                                            ui.label(
                                                egui::RichText::new(&user.username)
                                                    .strong()
                                                    .size(12.5),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!("@{}", user.permalink))
                                                    .color(theme::MUTED)
                                                    .size(10.5),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new(t("Sign out", "Выйти"))
                                                                .size(11.0)
                                                                .color(theme::MUTED),
                                                        )
                                                        .fill(egui::Color32::TRANSPARENT)
                                                        .stroke(egui::Stroke::NONE)
                                                        .corner_radius(egui::CornerRadius::same(6)),
                                                    )
                                                    .clicked()
                                                {
                                                    self.logout();
                                                }
                                            },
                                        );
                                    });
                                }
                                None => {
                                    ui.label(
                                        egui::RichText::new(t("Guest", "Гость")).color(theme::MUTED).size(12.0),
                                    );
                                    ui.add_space(4.0);
                                    if widgets::ghost_button(ui, t("Connect account", "Подключить аккаунт")).clicked() {
                                        self.go(Screen::Connect);
                                    }
                                }
                            }
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(6.0);
                            if widgets::nav_item(
                                ui,
                                self.screen == Screen::Settings,
                                Icon::Settings,
                                t("Settings", "Настройки"),
                            )
                            .clicked()
                            {
                                self.go(Screen::Settings);
                            }
                        });
            });
    }

    fn play_current(&mut self) {
        let track = match self.queue.current() {
            Some(track) => track.clone(),
            None => match self.queue.start().cloned() {
                Some(track) => track,
                None => return,
            },
        };
        self.play_track(track, 0);
    }

    pub(crate) fn play_track_now(&mut self, track: &TrackRef) {
        if self.screen == Screen::Home && self.queue.contains(track.id) {
            if let Some(index) = self.queue.items().iter().position(|item| item.id == track.id) {
                self.queue.play_at(index);
                self.play_current();
            }
            return;
        }
        let list: Vec<TrackRef> = match self.screen {
            Screen::Feed => self.feed.tracks.items.clone(),
            Screen::Search if self.search.tab == SearchTab::Tracks => {
                self.search.tracks.items.clone()
            }
            Screen::Likes if self.likes.tab == LikesTab::Tracks => {
                self.likes.tracks.items.clone()
            }
            Screen::Profile => self
                .profile
                .as_ref()
                .map(|profile| {
                    let items = match profile.tab {
                        ProfileTab::Tracks => &profile.tracks.items,
                        ProfileTab::Likes => &profile.likes.items,
                        ProfileTab::Reposts => &profile.reposts.items,
                        ProfileTab::Playlists | ProfileTab::Followings => return Vec::new(),
                    };
                    items.clone()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        if list.iter().any(|item| item.id == track.id) {
            self.queue.set_items(list);
            if let Some(index) = self.queue.items().iter().position(|item| item.id == track.id) {
                self.queue.play_at(index);
                self.play_current();
                return;
            }
        }
        let track = self
            .queue
            .play_track(track.clone())
            .cloned()
            .unwrap_or_else(|| track.clone());
        self.play_track(track, 0);
    }

    fn play_track(&mut self, track: TrackRef, start_ms: u64) {
        self.seek_drag = None;
        self.eq_freeze = None;
        self.viz_freeze = None;
        self.resume_pos = start_ms;
        self.settings.playback.resume = Some(crate::config::ResumeState {
            track: track.clone(),
            position_ms: start_ms,
        });
        self.save_settings();
        self.resume_saved_at = Instant::now();
        let key = crate::audio::download::cache_key(track.id, "stream");
        if self
            .playing
            .as_ref()
            .is_some_and(|np| np.track.id == track.id && !np.url.is_empty())
        {
            let url = self.playing.as_ref().map(|np| np.url.clone()).unwrap_or_default();
            if let Some(engine) = &self.engine {
                engine.play(track.id, track.duration_ms, key, url.clone(), start_ms);
                let generation = engine.snapshot().generation;
                self.playing = Some(NowPlaying {
                    track,
                    url,
                    generation,
                });
                self.handled_end = 0;
                self.handled_error = 0;
            }
            return;
        }

        if self.engine.is_none() {
            self.toast(t("Audio device unavailable", "Аудиоустройство недоступно"), true);
            return;
        }
        if let Some(engine) = &self.engine {
            engine.stop();
        }

        self.playing = Some(NowPlaying {
            track: track.clone(),
            url: String::new(),
            generation: 0,
        });
        let api = Arc::clone(&self.api);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .stream_playlist_url(track.id)
                .await
                .map_err(|err| err.to_string());
            let _ = tx.send(UiEvent::PlayUrl {
                track,
                start_ms,
                result,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn check_updates(&mut self) {
        if self.update.checking || self.update.progress.is_some() {
            return;
        }
        self.update = UpdateState {
            checking: true,
            ..UpdateState::default()
        };
        let net = Arc::clone(&self.net);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = fetch_latest_release(&net).await.map_err(|err| format!("{err:#}"));
            let _ = tx.send(UiEvent::Updates(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_update_download(&mut self) {
        let Some(url) = self.update.asset_url.clone() else {
            return;
        };
        if self.update.progress.is_some() {
            return;
        }
        self.update.error = None;
        self.update.progress = Some(0.0);
        let net = Arc::clone(&self.net);
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = download_installer(&net, &url, &tx, &ctx).await;
            let _ = tx.send(UiEvent::UpdateDownloaded(result));
            ctx.request_repaint();
        });
    }

    /// Hands over to the downloaded installer: it waits for this process to
    /// exit, replaces the exe in the same folder and starts the new build.
    fn launch_update(&mut self, installer: std::path::PathBuf) {
        self.persist_resume();
        self.save_settings();
        let pid = std::process::id().to_string();
        let spawned = std::process::Command::new(&installer)
            .args(["--update", "--from-pid", &pid])
            .spawn();
        if let Err(err) = spawned {
            self.update.progress = None;
            self.update.error = Some(format!("{err:#}"));
            return;
        }
        #[cfg(target_os = "windows")]
        if crate::win::native::terminate_now() {
            return;
        }
        std::process::exit(0);
    }

    fn toggle_playback(&mut self) {
        if self.engine.is_none() {
            self.toast(t("Audio device unavailable", "Аудиоустройство недоступно"), true);
            return;
        }
        let Some(np) = &self.playing else {
            self.play_current();
            return;
        };
        if np.url.is_empty() {
            let track = np.track.clone();
            let start = self.resume_pos;
            self.play_track(track, start);
            return;
        }
        let ended = self
            .engine
            .as_ref()
            .map(|engine| {
                let snap = engine.snapshot();
                snap.state == PlayState::Ended || snap.state == PlayState::Idle
            })
            .unwrap_or(true);
        if ended {
            let track = np.track.clone();
            self.play_track(track, 0);
            return;
        }
        let was_playing = self
            .engine
            .as_ref()
            .is_some_and(|engine| engine.snapshot().state == PlayState::Playing);
        if was_playing {
            // Pausing freezes both indicators at the frame they had right now;
            // the row and the home spectrum paint the stored frame grey in the
            // same frame instead of letting the animation run on.
            let now = self.ctx.input(|input| input.time) as f32;
            self.eq_freeze = Some((np.track.id, crate::ui::widgets::eq_levels(now)));
            self.viz_freeze = Some(self.home_viz.clone());
        } else {
            self.eq_freeze = None;
            self.viz_freeze = None;
        }
        if let Some(engine) = &self.engine {
            engine.toggle_pause();
        }
        self.persist_resume();
    }

    pub(crate) fn stop_playback(&mut self) {
        if let Some(np) = &self.playing {
            let now = self.ctx.input(|input| input.time) as f32;
            self.eq_freeze = Some((np.track.id, crate::ui::widgets::eq_levels(now)));
            self.viz_freeze = Some(self.home_viz.clone());
        }
        if let Some(engine) = &self.engine {
            engine.stop();
        }
        self.playing = None;
        self.seek_drag = None;
        self.resume_pos = 0;
        self.settings.playback.resume = None;
        self.save_settings();
        self.resume_saved_at = Instant::now();
    }

    pub(crate) fn toggle_shuffle(&mut self) {
        self.queue.set_shuffle(!self.queue.shuffle);
    }

    pub(crate) fn cycle_repeat(&mut self) {
        self.queue.repeat = match self.queue.repeat {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        self.settings.playback.volume = volume;
        if let Some(engine) = &self.engine {
            engine.set_volume(volume);
        }
    }

    pub(crate) fn save_settings(&self) {
        if let Err(err) = self.settings.save(&self.paths) {
            tracing::warn!("config save failed: {err:#}");
        }
    }

    /// Stores the loaded track and its position so playback state survives a
    /// restart or shutdown. Runs on transitions and every few seconds while
    /// playing.
    pub(crate) fn persist_resume(&mut self) {
        let resume = self.playing.as_ref().map(|np| crate::config::ResumeState {
            track: np.track.clone(),
            position_ms: if np.url.is_empty() {
                self.resume_pos
            } else {
                self.engine
                    .as_ref()
                    .map(|engine| engine.snapshot().position_ms)
                    .unwrap_or(self.resume_pos)
            },
        });
        self.settings.playback.resume = resume;
        self.resume_saved_at = Instant::now();
        self.save_settings();
    }

    fn next_track(&mut self) {
        match self.queue.skip().cloned() {
            Some(track) => self.play_track(track, 0),
            None => {
                if let Some(engine) = &self.engine {
                    engine.stop();
                }
                self.playing = None;
                self.seek_drag = None;
            }
        }
    }

    fn prev_track(&mut self) {
        let position = self
            .engine
            .as_ref()
            .map(|engine| engine.snapshot().position_ms)
            .unwrap_or(0);
        if position > 3000 {
            self.seek_to(0.0);
            return;
        }
        match self.queue.go_back().cloned() {
            Some(track) => self.play_track(track, 0),
            None => self.seek_to(0.0),
        }
    }

    fn seek_to(&mut self, fraction: f32) {
        let Some(np) = &self.playing else { return };
        if np.url.is_empty() {
            return;
        }
        let track = np.track.clone();
        let url = np.url.clone();
        let total = track.duration_ms;
        let mut target = (fraction.clamp(0.0, 1.0) as f64 * total as f64) as u64;
        if total > 0 {
            target = target.min(total.saturating_sub(300));
        }
        self.seek_drag = None;
        if let Some(engine) = &self.engine {
            let was_paused = engine.is_paused();
            let key = crate::audio::download::cache_key(track.id, "stream");
            engine.play(track.id, track.duration_ms, key, url.clone(), target);
            if was_paused {
                engine.pause();
            }
            let generation = engine.snapshot().generation;
            self.resume_pos = target;
            self.settings.playback.resume = Some(crate::config::ResumeState {
                track: track.clone(),
                position_ms: target,
            });
            self.save_settings();
            self.resume_saved_at = Instant::now();
            self.playing = Some(NowPlaying {
                track,
                url,
                generation,
            });
            self.handled_end = 0;
            self.handled_error = 0;
        }
    }

    fn seek_click(&mut self, fraction: f32) {
        let active = self.playing.as_ref().is_some_and(|np| !np.url.is_empty());
        if active {
            self.seek_to(fraction);
            return;
        }
        if self.engine.is_none() {
            self.toast(t("Audio device unavailable", "Аудиоустройство недоступно"), true);
            return;
        }
        let track = self
            .queue
            .current()
            .cloned()
            .or_else(|| self.playing.as_ref().map(|np| np.track.clone()));
        let Some(track) = track else { return };
        let target = (fraction.clamp(0.0, 1.0) as f64 * track.duration_ms as f64) as u64;
        self.play_track(track, target);
    }

    fn poll_playback(&mut self) {
        let Some(engine) = &self.engine else { return };
        let snap = engine.snapshot();
        let Some((generation, pending)) = self
            .playing
            .as_ref()
            .map(|np| (np.generation, np.url.is_empty()))
        else {
            return;
        };
        if pending || generation == 0 || snap.generation != generation {
            return;
        }
        match snap.state {
            PlayState::Error => {
                if self.handled_error != generation {
                    self.handled_error = generation;
                    let message = snap
                        .error
                        .clone()
                        .unwrap_or_else(|| t("Playback error", "Ошибка воспроизведения").into());
                    self.toast(message, true);
                }
            }
            PlayState::Ended => {
                if self.handled_end != generation {
                    self.handled_end = generation;
                    let next = self.queue.advance().cloned();
                    if let Some(track) = next {
                        self.play_track(track, 0);
                    }
                }
            }
            _ => {}
        }
    }

    fn draw_player(&mut self, ui: &mut egui::Ui) {
        use crate::ui::icons;
        use crate::ui::icons::Icon;
        use crate::ui::theme;
        use crate::ui::widgets;
        egui::Panel::bottom("player")
            .resizable(false)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                left: 6,
                right: 14,
                top: 4,
                bottom: 14,
            }))
            .show(ui, |ui| {
                egui::Frame::NONE
                    .fill(theme::SIDEBAR)
                    .corner_radius(egui::CornerRadius {
                        nw: 18,
                        ne: 18,
                        sw: 18,
                        se: 12,
                    })
                    .stroke(egui::Stroke::new(1.0, theme::BORDER))
                    .shadow(theme::soft_shadow_flat(10))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.set_min_height(64.0);
                        let bar_rect = ui.max_rect();
                        let center_width = (bar_rect.width() * 0.38).clamp(330.0, 520.0);
                        let center_rect = egui::Rect::from_min_size(
                            egui::pos2(bar_rect.center().x - center_width / 2.0, bar_rect.top()),
                            egui::vec2(center_width, 64.0),
                        );
                        let text_max = (center_rect.left() - bar_rect.left() - 94.0).max(96.0);
                        let snapshot = self.engine.as_ref().map(|engine| engine.snapshot());
                        let state = snapshot.as_ref().map(|snap| snap.state).unwrap_or(PlayState::Idle);
                        let current = self
                            .playing
                            .as_ref()
                            .map(|np| np.track.clone())
                            .or_else(|| self.queue.current().cloned());

                        ui.horizontal(|ui| {
                            ui.set_height(64.0);
                            match &current {
                                Some(track) => {
                                    widgets::artwork(
                                        self,
                                        ui,
                                        track.artwork_url.as_deref(),
                                        64.0,
                                        &track.title,
                                    );
                                    ui.add_space(12.0);
                                    let liked = self.liked_ids.contains(&track.id);
                                    let mut like_now = false;
                                    let mut add_now = false;
                                    let mut add_anchor = egui::Pos2::ZERO;
                                    ui.vertical(|ui| {
                                        ui.set_width(text_max);
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.with_layout(
                                            egui::Layout::top_down(egui::Align::Min),
                                            |ui| {
                                                ui.set_max_width(text_max);
                                                ui.add_space(4.0);
                                                widgets::rich_text(
                                                    ui,
                                                    self,
                                                    &track.title,
                                                    13.5,
                                                    theme::TEXT,
                                                    true,
                                                    false,
                                                );
                                                let artist_rect = widgets::rich_text(
                                                    ui,
                                                    self,
                                                    &track.artist,
                                                    11.5,
                                                    theme::MUTED,
                                                    false,
                                                    false,
                                                );
                                                let artist_label = ui.interact(
                                                    artist_rect,
                                                    egui::Id::new(("player-artist", track.id)),
                                                    egui::Sense::click(),
                                                );
                                                if track.user_id != 0 {
                                                    if artist_label.hovered() {
                                                        ui.ctx().set_cursor_icon(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                        ui.painter().hline(
                                                            artist_label.rect.x_range(),
                                                            artist_label.rect.bottom() - 1.0,
                                                            egui::Stroke::new(1.0, theme::MUTED),
                                                        );
                                                    }
                                                    if artist_label.clicked() {
                                                        self.open_profile(track.user_id);
                                                    }
                                                }
                                                ui.add_space(3.0);
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(text_max, 22.0),
                                                    egui::Layout::left_to_right(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing.x = 2.0;
                                                        like_now = widgets::mini_action(
                                                            ui,
                                                            if liked {
                                                                Icon::HeartFilled
                                                            } else {
                                                                Icon::Heart
                                                            },
                                                            if liked {
                                                                theme::ACCENT
                                                            } else {
                                                                theme::MUTED
                                                            },
                                                        )
                                                        .on_hover_text(if liked {
                                                            t("Remove from liked", "Убрать из любимых")
                                                        } else {
                                                            t("Add to liked", "Добавить в любимые")
                                                        })
                                                        .clicked();
                                                        let plus = widgets::mini_action(
                                                            ui,
                                                            Icon::Plus,
                                                            theme::MUTED,
                                                        )
                                                        .on_hover_text(t("Add to playlist", "Добавить в плейлист"));
                                                        add_now = plus.clicked();
                                                        add_anchor = plus.rect.left_bottom();
                                                    },
                                                );
                                            },
                                        );
                                    });
                                    if like_now {
                                        self.toggle_like(track);
                                    } else if add_now {
                                        self.open_playlist_picker(track, add_anchor);
                                    }
                                }
                                None => {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(64.0, 64.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        rect,
                                        egui::CornerRadius::same(14),
                                        theme::SURFACE,
                                    );
                                    let icon_rect = egui::Rect::from_center_size(
                                        rect.center(),
                                        egui::vec2(24.0, 24.0),
                                    );
                                    crate::ui::icons::paint(
                                        ui,
                                        icon_rect,
                                        Icon::Library,
                                        theme::MUTED,
                                    );
                                    ui.add_space(12.0);
                                    ui.vertical(|ui| {
                                        ui.set_max_width(text_max);
                                        ui.add_space(10.0);
                                        ui.label(
                                            egui::RichText::new(t("Nothing is playing", "Ничего не играет"))
                                                .strong()
                                                .size(14.0)
                                                .color(theme::TEXT),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(
                                                    t("Pick a track and press “Shuffle” or “Play all”", "Выберите трек и нажмите «Перемешать» или «Играть всё»"),
                                                )
                                                .color(theme::MUTED)
                                                .size(11.0),
                                            )
                                            .truncate(),
                                        );
                                    });
                                }
                            }
                        });

                        let controls_rect = egui::Rect::from_center_size(
                            egui::pos2(center_rect.center().x, bar_rect.top() + 23.0),
                            egui::vec2(center_width, 40.0),
                        );
                        let paused = state == PlayState::Paused;
                        let alive = matches!(
                            state,
                            PlayState::Buffering | PlayState::Playing | PlayState::Paused
                        );
                        let play_icon = if alive && !paused {
                            Icon::Pause
                        } else {
                            Icon::Play
                        };
                        let (repeat_icon, repeat_active) = match self.queue.repeat {
                            RepeatMode::Off => (Icon::Repeat, false),
                            RepeatMode::All => (Icon::Repeat, true),
                            RepeatMode::One => (Icon::RepeatOne, true),
                        };
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(controls_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let total = 30.0 * 2.0 + 38.0 * 2.0 + 40.0 + 4.0 * 6.0;
                                ui.add_space(((center_width - total) / 2.0).max(0.0));
                                let shuffle = widgets::control_toggle(
                                    ui,
                                    Icon::Shuffle,
                                    self.queue.shuffle,
                                    !self.queue.is_empty(),
                                );
                                if shuffle.clicked() {
                                    self.toggle_shuffle();
                                }
                                shuffle.on_hover_text(if self.queue.shuffle {
                                    t("Shuffle is on", "Перемешивание включено")
                                } else {
                                    t("Shuffle the queue", "Перемешать очередь")
                                });
                                if widgets::transport(
                                    ui,
                                    Icon::SkipBack,
                                    current.is_some(),
                                    false,
                                )
                                .on_hover_text(t("Previous track", "Предыдущий трек"))
                                .clicked()
                                {
                                    self.prev_track();
                                }
                                if widgets::transport(ui, play_icon, self.engine.is_some(), true)
                                    .on_hover_text(if play_icon == Icon::Play {
                                        t("Play", "Играть")
                                    } else {
                                        t("Pause", "Пауза")
                                    })
                                    .clicked()
                                {
                                    self.toggle_playback();
                                }
                                if widgets::transport(
                                    ui,
                                    Icon::SkipForward,
                                    !self.queue.is_empty(),
                                    false,
                                )
                                .on_hover_text(t("Next track", "Следующий трек"))
                                .clicked()
                                {
                                    self.next_track();
                                }
                                let repeat = widgets::control_toggle(ui, repeat_icon, repeat_active, true);
                                if repeat.clicked() {
                                    self.cycle_repeat();
                                }
                                repeat.on_hover_text(match self.queue.repeat {
                                    RepeatMode::Off => t("Repeat: whole queue", "Повтор: вся очередь"),
                                    RepeatMode::All => t("Repeat: one track", "Повтор: один трек"),
                                    RepeatMode::One => t("Repeat is off", "Повтор выключен"),
                                });
                            },
                        );

                        let duration = current.as_ref().map(|track| track.duration_ms).unwrap_or(0);
                        let pending_pos = self
                            .playing
                            .as_ref()
                            .filter(|np| np.url.is_empty())
                            .map(|_| self.resume_pos);
                        let position = if let Some(fraction) = self.seek_drag {
                            (fraction as f64 * duration as f64) as u64
                        } else if let Some(pending) = pending_pos {
                            pending.min(duration)
                        } else {
                            snapshot
                                .as_ref()
                                .map(|snap| snap.position_ms)
                                .unwrap_or(0)
                                .min(duration)
                        };
                        let enabled = current.is_some() && duration > 0 && self.engine.is_some();
                        let seek_y = bar_rect.top() + 55.0;
                        let time_width = 38.0;
                        let bar_left = center_rect.left() + time_width;
                        let bar_right = center_rect.right() - time_width;
                        ui.painter().text(
                            egui::pos2(center_rect.left(), seek_y),
                            egui::Align2::LEFT_CENTER,
                            widgets::fmt_duration(position),
                            egui::FontId::proportional(10.5),
                            theme::MUTED,
                        );
                        ui.painter().text(
                            egui::pos2(center_rect.right(), seek_y),
                            egui::Align2::RIGHT_CENTER,
                            widgets::fmt_duration(duration),
                            egui::FontId::proportional(10.5),
                            theme::MUTED,
                        );
                        let seek_rect = egui::Rect::from_min_max(
                            egui::pos2(bar_left, seek_y - 9.0),
                            egui::pos2(bar_right, seek_y + 9.0),
                        );
                        let response = ui.interact(
                            seek_rect,
                            egui::Id::new("seek-bar"),
                            if enabled {
                                egui::Sense::click_and_drag()
                            } else {
                                egui::Sense::hover()
                            },
                        );
                        let fraction = self.seek_drag.unwrap_or_else(|| {
                            if duration > 0 {
                                (position as f32 / duration as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            }
                        });
                        let line = egui::Rect::from_center_size(
                            egui::pos2((bar_left + bar_right) * 0.5, seek_y),
                            egui::vec2(bar_right - bar_left, 4.0),
                        );
                        let painter = ui.painter();
                        painter.rect_filled(line, egui::CornerRadius::same(2), theme::BORDER);
                        let filled = egui::Rect::from_min_size(
                            line.min,
                            egui::vec2(
                                line.width() * fraction.clamp(0.0, 1.0),
                                line.height(),
                            ),
                        );
                        painter.rect_filled(filled, egui::CornerRadius::same(2), theme::TEXT);
                        if enabled
                            && (response.hovered()
                                || response.dragged()
                                || self.seek_drag.is_some())
                        {
                            painter.circle_filled(
                                egui::pos2(filled.right(), line.center().y),
                                5.0,
                                theme::TEXT,
                            );
                        }
                        if enabled {
                            response
                                .clone()
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let fraction_at = |pos: egui::Pos2| {
                                ((pos.x - bar_left) / (bar_right - bar_left)).clamp(0.0, 1.0)
                            };
                            if response.dragged() || response.drag_started() {
                                if let Some(pos) = response.interact_pointer_pos() {
                                    self.seek_drag = Some(fraction_at(pos));
                                    ui.ctx().request_repaint();
                                }
                            } else if response.drag_stopped() {
                                let target = self.seek_drag.take().unwrap_or(fraction);
                                self.seek_click(target);
                            } else if response.clicked() {
                                if let Some(pos) = response.interact_pointer_pos() {
                                    self.seek_click(fraction_at(pos));
                                }
                            }
                        }

                        let volume = self
                            .engine
                            .as_ref()
                            .map(|engine| engine.volume())
                            .unwrap_or(self.settings.playback.volume);
                        // Center the volume group in the free right-hand area
                        // instead of gluing it to the window corner.
                        let vol_region_left = center_rect.right() + 12.0;
                        let vol_region_right = bar_rect.right() - 12.0;
                        let vol_width = 148.0;
                        let vol_left = vol_region_left
                            + ((vol_region_right - vol_region_left - vol_width) / 2.0).max(0.0);
                        let vol_right = vol_left + vol_width;
                        let speaker = egui::Rect::from_center_size(
                            egui::pos2(vol_left + 9.0, seek_y),
                            egui::vec2(18.0, 18.0),
                        );
                        icons::paint(
                            ui,
                            speaker,
                            if volume <= 0.005 {
                                Icon::VolumeMute
                            } else {
                                Icon::Volume
                            },
                            theme::MUTED,
                        );
                        let line_left = vol_left + 28.0;
                        let vol_hit = egui::Rect::from_min_max(
                            egui::pos2(line_left - 4.0, seek_y - 9.0),
                            egui::pos2(vol_right, seek_y + 9.0),
                        );
                        let response = ui.interact(
                            vol_hit,
                            egui::Id::new("volume-slider"),
                            egui::Sense::click_and_drag(),
                        );
                        let vol_line = egui::Rect::from_center_size(
                            egui::pos2((line_left + vol_right) * 0.5, seek_y),
                            egui::vec2(vol_right - line_left, 4.0),
                        );
                        let painter = ui.painter();
                        painter.rect_filled(vol_line, egui::CornerRadius::same(2), theme::BORDER);
                        let vol_filled = egui::Rect::from_min_size(
                            vol_line.min,
                            egui::vec2(vol_line.width() * volume.clamp(0.0, 1.0), 4.0),
                        );
                        painter.rect_filled(vol_filled, egui::CornerRadius::same(2), theme::TEXT);
                        let active_slider = response.hovered() || response.dragged();
                        if active_slider {
                            painter.circle_filled(
                                egui::pos2(vol_filled.right(), vol_line.center().y),
                                5.0,
                                theme::TEXT,
                            );
                            painter.text(
                                egui::pos2(speaker.center().x, seek_y - 10.0),
                                egui::Align2::CENTER_BOTTOM,
                                format!("{:.0}%", volume * 100.0),
                                egui::FontId::proportional(11.0),
                                theme::MUTED,
                            );
                        }
                        response
                            .clone()
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if response.clicked() || response.dragged() {
                            if let Some(pos) = response.interact_pointer_pos() {
                                let fraction =
                                    ((pos.x - line_left) / (vol_right - line_left)).clamp(0.0, 1.0);
                                self.set_volume(fraction);
                            }
                        }
                        if response.clicked() || response.drag_stopped() {
                            self.save_settings();
                        }
                    });
            });
    }

    fn draw_content(&mut self, ui: &mut egui::Ui) {
        use crate::ui::theme;
        let fade = (self.screen_changed_at.elapsed().as_secs_f32() / 0.16).clamp(0.0, 1.0);
        if fade < 1.0 {
            ui.ctx().request_repaint();
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                left: 6,
                right: 14,
                top: 8,
                bottom: 8,
            }))
            .show(ui, |ui| {
                ui.set_opacity(fade);
                egui::Frame::NONE
                    .fill(theme::SIDEBAR)
                    .corner_radius(egui::CornerRadius::same(theme::RADIUS_SHELL))
                    .stroke(egui::Stroke::new(1.0, theme::BORDER))
                    .shadow(theme::soft_shadow(24))
                    .inner_margin(egui::Margin::symmetric(22, 16))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        match self.screen {
                            Screen::Home => self.view_home(ui),
                            Screen::Connect => self.view_connect(ui),
                            Screen::Settings => self.view_settings(ui),
                            Screen::Feed => self.view_feed(ui),
                            Screen::Likes => self.view_likes(ui),
                            Screen::Playlists => self.view_playlists(ui),
                            Screen::Profile => self.view_profile(ui),
                            Screen::Search => self.view_search(ui),
                        }
                    });
            });
    }

    fn draw_toasts(&mut self, ui: &egui::Ui) {
        use crate::ui::theme;
        self.toasts
            .retain(|toast| toast.at.elapsed() < Duration::from_secs(4));
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::new("toasts"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-40.0, 76.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                for toast in self.toasts.iter().rev() {
                    let age = toast.at.elapsed().as_secs_f32();
                    let enter = (age / 0.14).clamp(0.0, 1.0);
                    let exit = ((4.0 - age) / 0.3).clamp(0.0, 1.0);
                    ui.set_opacity(enter.min(exit));
                    let dot = if toast.error {
                        theme::ERROR
                    } else {
                        theme::ACCENT
                    };
                    egui::Frame::NONE
                        .fill(theme::PANEL)
                        .corner_radius(egui::CornerRadius::same(12))
                        .stroke(egui::Stroke::new(1.0, theme::BORDER))
                        .shadow(theme::soft_shadow(16))
                        .inner_margin(egui::Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(7.0, 7.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(rect.center(), 3.5, dot);
                                ui.label(
                                    egui::RichText::new(&toast.text)
                                        .size(12.0)
                                        .color(theme::TEXT),
                                );
                            });
                        });
                    ui.add_space(6.0);
                }
                ui.set_opacity(1.0);
            });
    }

    fn draw_job_modal(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        let mut cancel = false;
        egui::Window::new(t("Building the queue", "Сборка очереди"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.label(&job.label);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::trf!("Collecting tracks… {} loaded", "Собираем треки… загружено {}", job.loaded));
                });
                ui.add_space(8.0);
                if ui.button(t("Cancel", "Отмена")).clicked() {
                    cancel = true;
                }
            });
        if cancel {
            self.cancel_job();
        }
    }

    fn draw_playlist_picker(&mut self, ctx: &egui::Context) {
        use crate::ui::theme;
        let Some(picker) = self.picker.as_ref() else {
            return;
        };
        let pos = picker.pos;
        let opened_at = picker.opened_at;
        let playlists = picker.playlists.clone();
        let track_title = picker.track.title.clone();
        let track_artist = picker.track.artist.clone();
        let adding = picker.adding;
        let picker_scroll = picker.scroll;
        let screen = ctx.content_rect();
        let track_label = if track_artist.is_empty() {
            track_title.clone()
        } else {
            format!("{track_artist} - {track_title}")
        };
        let measure = |text: &str, size: f32| {
            ctx.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        text.to_owned(),
                        egui::FontId::proportional(size),
                        theme::TEXT,
                    )
                    .size()
                    .x
            })
        };
        let mut need_w = measure(t("Add to playlist", "Добавить в плейлист"), 12.5) * 1.08;
        need_w = need_w.max(measure(&track_label, 11.0));
        if let Some(Ok(list)) = &playlists {
            for playlist in list {
                let label = format!("{}  ·  {}", playlist.title, playlist.track_count);
                need_w = need_w.max(measure(&label, 12.0));
            }
        }
        let inner_width = (need_w + 28.0).clamp(230.0, 400.0);
        let width = inner_width + 24.0;
        let x = (pos.x - width + 6.0).clamp(
            screen.left() + 8.0,
            (screen.right() - width - 14.0).max(screen.left() + 8.0),
        );
        let y = (pos.y + 6.0).clamp(
            screen.top() + 8.0,
            (screen.bottom() - 430.0).max(screen.top() + 8.0),
        );
        let mut choose: Option<u64> = None;
        let mut area_scroll = picker_scroll;
        let mut arrows: f32 = 0.0;
        let area = egui::Area::new(egui::Id::new("playlist-picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(x, y))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme::PANEL)
                    .corner_radius(egui::CornerRadius::same(12))
                    .stroke(egui::Stroke::new(1.0, theme::BORDER))
                    .shadow(theme::soft_shadow(18))
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(inner_width);
                        ui.label(egui::RichText::new(t("Add to playlist", "Добавить в плейлист")).strong().size(12.5));
                        crate::ui::widgets::rich_text(
                            ui,
                            self,
                            &track_label,
                            11.0,
                            theme::MUTED,
                            false,
                            false,
                        );
                        ui.add_space(6.0);
                        let (sep, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 1.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(sep, egui::CornerRadius::ZERO, theme::BORDER);
                        ui.add_space(6.0);
                        match &playlists {
                            None => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        egui::RichText::new(t("Loading playlists…", "Загружаем плейлисты…"))
                                            .color(theme::MUTED)
                                            .size(11.5),
                                    );
                                });
                            }
                            Some(Err(err)) => {
                                ui.colored_label(theme::ERROR, err);
                            }
                            Some(Ok(list)) if list.is_empty() => {
                                ui.label(
                                    egui::RichText::new(
                                        t("No playlists yet — create them in the Playlists tab", "Плейлистов нет — создайте их во вкладке «Плейлисты»"),
                                    )
                                    .color(theme::MUTED)
                                    .size(11.5),
                                );
                            }
                            Some(Ok(list)) => {
                                let scroll = ui
                                    .scope(|ui| {
                                        let scroll_style = &mut ui.style_mut().spacing.scroll;
                                        scroll_style.dormant_handle_opacity = 0.35;
                                        scroll_style.active_handle_opacity = 0.6;
                                        egui::ScrollArea::vertical()
                                            .id_salt("playlist-picker-scroll")
                                            .max_height(352.0)
                                            .vertical_scroll_offset(picker_scroll)
                                            .show(ui, |ui| {
                                                ui.vertical(|ui| {
                                                    for playlist in list {
                                                        let label = format!(
                                                            "{}  ·  {}",
                                                            playlist.title, playlist.track_count
                                                        );
                                                        let (rect, response) =
                                                            ui.allocate_exact_size(
                                                                egui::vec2(
                                                                    ui.available_width(),
                                                                    28.0,
                                                                ),
                                                                egui::Sense::click(),
                                                            );
                                                let t = ui.ctx().animate_bool_with_time(
                                                    response.id.with("hover"),
                                                    response.hovered() && adding.is_none(),
                                                    0.10,
                                                );
                                                if t > 0.0 {
                                                    ui.painter().rect_filled(
                                                        rect.shrink2(egui::vec2(2.0, 1.0)),
                                                        egui::CornerRadius::same(8),
                                                        egui::Color32::from_rgba_unmultiplied(
                                                            30,
                                                            31,
                                                            36,
                                                            (26.0 * t).round() as u8,
                                                        ),
                                                    );
                                                }
                                                let text_rect = egui::Rect::from_min_max(
                                                    egui::pos2(rect.left() + 8.0, rect.top()),
                                                    egui::pos2(rect.right() - 4.0, rect.bottom()),
                                                );
                                                ui.scope_builder(
                                                    egui::UiBuilder::new()
                                                        .max_rect(text_rect)
                                                        .layout(
                                                            egui::Layout::left_to_right(
                                                                egui::Align::Center,
                                                            ),
                                                        ),
                                                    |ui| {
                                                        crate::ui::widgets::rich_text(
                                                            ui,
                                                            self,
                                                            &label,
                                                            12.0,
                                                            theme::TEXT,
                                                            false,
                                                            false,
                                                        );
                                                    },
                                                );
                                                let enabled = adding.is_none();
                                                if enabled {
                                                    response
                                                        .clone()
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                }
                                                if enabled && response.clicked() {
                                                    choose = Some(playlist.id);
                                                }
                                                    }
                                                });
                                            })
                                    })
                                    .inner;
                                area_scroll = scroll.state.offset().y;
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if crate::ui::widgets::mini_action(
                                                ui,
                                                crate::ui::icons::Icon::ChevronDown,
                                                theme::MUTED,
                                            )
                                            .on_hover_text(t("Scroll down", "Прокрутить вниз"))
                                            .clicked()
                                            {
                                                arrows += 112.0;
                                            }
                                            if crate::ui::widgets::mini_action(
                                                ui,
                                                crate::ui::icons::Icon::ChevronUp,
                                                theme::MUTED,
                                            )
                                            .on_hover_text(t("Scroll up", "Прокрутить вверх"))
                                            .clicked()
                                            {
                                                arrows -= 112.0;
                                            }
                                        },
                                    );
                                });
                            }
                        }
                        if adding.is_some() {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    egui::RichText::new(t("Adding…", "Добавляем…"))
                                        .color(theme::MUTED)
                                        .size(11.0),
                                );
                            });
                        }
                    });
            });
        if let Some(picker) = self.picker.as_mut() {
            picker.scroll = (area_scroll + arrows).max(0.0);
        }
        if let Some(id) = choose {
            self.add_to_playlist(id);
        }
        let pointer = ctx.pointer_latest_pos().unwrap_or(egui::Pos2::ZERO);
        let inside = area.response.rect.contains(pointer);
        if ctx.input(|input| input.pointer.any_click())
            && !inside
            && opened_at.elapsed() > Duration::from_millis(220)
        {
            self.picker = None;
        }
        ctx.request_repaint_after(Duration::from_millis(150));
    }

    fn draw_playlist_form(&mut self, ctx: &egui::Context) {
        use crate::ui::theme;
        if self.playlist_form.is_none() {
            return;
        }
        let mut submit = false;
        let mut cancel = false;
        let form = self.playlist_form.as_mut().expect("checked above");
        egui::Window::new(t("New playlist", "Новый плейлист"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(320.0);
                ui.label(egui::RichText::new(t("Name", "Название")).color(theme::MUTED).small());
                ui.add(
                    egui::TextEdit::singleline(&mut form.title)
                        .hint_text(t("My playlist", "Мой плейлист"))
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new(t("Description", "Описание")).color(theme::MUTED).small());
                ui.add(
                    egui::TextEdit::multiline(&mut form.description)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                if let Some(err) = &form.error {
                    ui.add_space(4.0);
                    ui.colored_label(theme::ERROR, err);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = if form.busy { t("Creating…", "Создаём…") } else { t("Create", "Создать") };
                    if ui.add_enabled(!form.busy, egui::Button::new(label)).clicked() {
                        submit = true;
                    }
                    if ui.button(t("Cancel", "Отмена")).clicked() {
                        cancel = true;
                    }
                });
            });
        if submit {
            self.submit_playlist_form();
        }
        if cancel {
            self.playlist_form = None;
        }
    }

    fn draw_playlist_edit(&mut self, ctx: &egui::Context) {
        use crate::ui::theme;
        use crate::ui::widgets;
        if self.playlist_edit.is_none() {
            return;
        }
        let mut submit = false;
        let mut cancel = false;
        let mut ask_delete = false;
        let mut confirm_delete = false;
        let Some(form) = self.playlist_edit.as_mut() else {
            return;
        };
        let frame = egui::Frame::NONE
            .fill(theme::PANEL)
            .corner_radius(egui::CornerRadius::same(14))
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .shadow(theme::soft_shadow(20))
            .inner_margin(egui::Margin::symmetric(18, 14));
        // The click that opened the modal lands on the fresh backdrop and would
        // close it in the same frame; ignore backdrop clicks for a short grace.
        let fresh = form.opened_at.elapsed() < Duration::from_millis(220);
        let modal = egui::Modal::new(egui::Id::new("playlist-edit-modal"))
            .frame(frame)
            .backdrop_color(egui::Color32::from_black_alpha(36))
            .show(ctx, |ui| {
                let fade = (form.opened_at.elapsed().as_secs_f32() / 0.15).clamp(0.0, 1.0);
                if fade < 1.0 {
                    ui.ctx().request_repaint();
                }
                ui.set_opacity(fade);
                ui.set_min_width(360.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(if form.delete_only {
                            t("Delete playlist", "Удалить плейлист")
                        } else {
                            t("Edit playlist", "Изменить плейлист")
                        })
                        .strong()
                        .size(14.5),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::mini_action(
                            ui,
                            crate::ui::icons::Icon::Close,
                            theme::MUTED,
                        )
                        .on_hover_text(t("Close", "Закрыть"))
                        .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
                ui.add_space(4.0);
                if form.delete_only {
                    ui.colored_label(
                        theme::ERROR,
                        crate::trf!("Delete “{}”? This cannot be undone.", "Удалить «{}»? Это действие необратимо.", form.title.trim()),
                    );
                    if let Some(err) = &form.error {
                        ui.add_space(4.0);
                        ui.colored_label(theme::ERROR, err);
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let delete = egui::Button::new(
                            egui::RichText::new(t("Yes, delete", "Да, удалить"))
                                .color(egui::Color32::WHITE)
                                .strong(),
                        )
                        .fill(theme::ERROR)
                        .stroke(egui::Stroke::NONE);
                        if ui.add_enabled(!form.busy, delete).clicked() {
                            confirm_delete = true;
                        }
                        if ui.button(t("Cancel", "Отмена")).clicked() {
                            cancel = true;
                        }
                    });
                    return;
                }
                ui.label(egui::RichText::new(t("Name", "Название")).color(theme::MUTED).small());
                ui.add(
                    egui::TextEdit::singleline(&mut form.title).desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new(t("Description", "Описание")).color(theme::MUTED).small());
                ui.add(
                    egui::TextEdit::multiline(&mut form.description)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                ui.scope(|ui| {
                    let widgets = &mut ui.style_mut().visuals.widgets;
                    widgets.inactive.bg_fill = theme::PANEL;
                    widgets.inactive.bg_stroke =
                        egui::Stroke::new(1.0, theme::MUTED.gamma_multiply(0.55));
                    widgets.hovered.bg_fill = theme::SURFACE;
                    widgets.hovered.bg_stroke =
                        egui::Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.55));
                    ui.checkbox(
                        &mut form.private,
                        t("Private playlist (accessible by link only)", "Приватный плейлист (доступен только по ссылке)"),
                    );
                });
                if let Some(err) = &form.error {
                    ui.add_space(4.0);
                    ui.colored_label(theme::ERROR, err);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = if form.busy { t("Saving…", "Сохраняем…") } else { t("Save", "Сохранить") };
                    if ui.add_enabled(!form.busy, egui::Button::new(label)).clicked() {
                        submit = true;
                    }
                    if ui.button(t("Cancel", "Отмена")).clicked() {
                        cancel = true;
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                if form.confirm_delete {
                    ui.add_space(4.0);
                    ui.colored_label(
                        theme::ERROR,
                        crate::trf!("Delete “{}”? This cannot be undone.", "Удалить «{}»? Это действие необратимо.", form.title.trim()),
                    );
                    ui.horizontal(|ui| {
                        let delete = egui::Button::new(
                            egui::RichText::new(t("Yes, delete", "Да, удалить"))
                                .color(egui::Color32::WHITE)
                                .strong(),
                        )
                        .fill(theme::ERROR)
                        .stroke(egui::Stroke::NONE);
                        if ui.add_enabled(!form.busy, delete).clicked() {
                            confirm_delete = true;
                        }
                        if ui.button(t("Keep", "Не удалять")).clicked() {
                            form.confirm_delete = false;
                        }
                    });
                } else {
                    ui.add_space(4.0);
                    if ui
                        .add_enabled(
                            !form.busy,
                            egui::Button::new(
                                egui::RichText::new(t("Delete playlist", "Удалить плейлист")).color(theme::ERROR),
                            )
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(egui::Stroke::NONE),
                        )
                        .clicked()
                    {
                        ask_delete = true;
                    }
                }
            });
        if !fresh && modal.should_close() {
            cancel = true;
        }
        if ask_delete
            && let Some(form) = self.playlist_edit.as_mut()
        {
            form.confirm_delete = true;
        }
        if confirm_delete {
            self.delete_playlist();
        }
        if submit {
            self.submit_playlist_edit();
        }
        if cancel {
            self.playlist_edit = None;
        }
    }

    /// Every distinct press is applied in order: duplicates are collapsed in
    /// the hook (twin scan/media events). Shared by `ui` and `logic` so keys
    /// work while the window is minimized, when eframe runs no ui passes.
    fn apply_hotkeys(&mut self) {
        let mut hotkeys = Vec::new();
        if let Some(rx) = &self.hotkey_rx {
            while let Ok(action) = rx.try_recv() {
                hotkeys.push(action);
            }
        }
        for action in hotkeys {
            tracing::info!("hotkey {action:?} applied");
            match action {
                crate::win::hotkeys::Action::Stop => self.stop_playback(),
                crate::win::hotkeys::Action::Next => self.next_track(),
                crate::win::hotkeys::Action::Prev => self.prev_track(),
                crate::win::hotkeys::Action::Toggle => self.toggle_playback(),
            }
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_resume();
        self.save_settings();
        // Closing from the taskbar button (or while minimized) skips the next
        // ui() frame, so the old terminate path never ran and the destructors
        // of the audio/GL threads blocked the shutdown. End the process here.
        #[cfg(target_os = "windows")]
        if crate::win::native::terminate_now() {
            return;
        }
    }

    /// Runs instead of `ui` while the window is hidden (minimized): eframe
    /// skips painting passes there, so background hotkeys and the events they
    /// trigger (stream URL fetch, end of track) must be drained from here.
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events_rx.try_recv() {
            self.handle_event(event);
        }
        self.apply_hotkeys();
        self.poll_playback();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.window_styled {
            self.window_styled = true;
            #[cfg(target_os = "windows")]
            {
                crate::win::native::apply_window_style();
                crate::win::native::set_window_icons();
            }
        }

        if ui.ctx().input(|input| input.viewport().close_requested()) {
            self.persist_resume();
            self.save_settings();
            #[cfg(target_os = "windows")]
            if crate::win::native::terminate_now() {
                return;
            }
            std::process::exit(0);
        }

        while let Ok(event) = self.events_rx.try_recv() {
            self.handle_event(event);
        }

        self.apply_hotkeys();

        // Space toggles playback while the window is active, unless a text
        // field currently owns the keyboard.
        let space = ui.ctx().input(|input| {
            input.key_pressed(egui::Key::Space) && input.modifiers == egui::Modifiers::NONE
        }) && !ui.ctx().egui_wants_keyboard_input();
        if space {
            self.toggle_playback();
        }

        let (nav_back, nav_forward) = ui.ctx().input(|input| {
            (
                input.pointer.button_pressed(egui::PointerButton::Extra1)
                    || (input.modifiers.alt && input.key_pressed(egui::Key::ArrowLeft)),
                input.pointer.button_pressed(egui::PointerButton::Extra2)
                    || (input.modifiers.alt && input.key_pressed(egui::Key::ArrowRight)),
            )
        });
        if nav_back {
            self.go_back();
        }
        if nav_forward {
            self.go_forward();
        }

        self.maybe_start_search();
        self.poll_playback();
        let actively_playing = self.engine.as_ref().is_some_and(|engine| {
            matches!(
                engine.snapshot().state,
                crate::audio::PlayState::Playing | crate::audio::PlayState::Buffering
            )
        });
        if actively_playing && self.resume_saved_at.elapsed() >= Duration::from_secs(5) {
            self.persist_resume();
        }
        self.update_discord();

        self.paint_background(ui.ctx());
        self.draw_titlebar(ui);
        self.draw_sidebar(ui);
        self.draw_player(ui);
        self.draw_content(ui);

        self.draw_job_modal(ui.ctx());
        self.draw_playlist_form(ui.ctx());
        self.draw_playlist_edit(ui.ctx());
        self.draw_playlist_picker(ui.ctx());
        self.draw_toasts(ui);
        if !self.toasts.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        if self.search.last_edit.elapsed() < Duration::from_millis(320)
            && self.search.query.trim() != self.search.active_query
        {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if self.playing.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }
}

/// Strips invisible format controls (bidi overrides, isolates, zero-width
/// marks) that Discord would use to reorder or hide the visible text.
fn discord_text(text: &str) -> String {
    text.chars()
        .filter(|c| {
            let cp = *c as u32;
            !(matches!(
                cp,
                0x00AD | 0x061C | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0xFEFF
            ) || cp < 0x20
                || (0x7F..=0x9F).contains(&cp))
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn track_from_ref(track: &TrackRef) -> Track {    Track {
        id: track.id,
        title: track.title.clone(),
        permalink_url: track.permalink_url.clone(),
        artwork_url: track.artwork_url.clone(),
        duration: track.duration_ms,
        full_duration: Some(track.duration_ms),
        streamable: track.playable,
        user: Some(User {
            id: track.user_id,
            username: track.artist.clone(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn nav_arrow(ui: &mut egui::Ui, icon: crate::ui::icons::Icon, enabled: bool) -> egui::Response {
    use crate::ui::icons;
    use crate::ui::theme;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(22.0, 26.0),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let color = if !enabled {
        theme::MUTED.gamma_multiply(0.45)
    } else if response.hovered() {
        theme::TEXT
    } else {
        theme::MUTED
    };
    icons::paint(
        ui,
        egui::Rect::from_center_size(rect.center(), egui::vec2(13.0, 13.0)),
        icon,
        color,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn traffic_lights(ui: &mut egui::Ui) {
    let colors = [
        egui::Color32::from_rgb(255, 95, 86),
        egui::Color32::from_rgb(255, 189, 46),
        egui::Color32::from_rgb(39, 201, 63),
    ];
    // Laid out in a right-to-left scope, so the first allocated button lands on
    // the right. Close and maximize are swapped compared to macOS: the green
    // button sits on the left, the red one on the right.
    for (index, color) in colors.into_iter().enumerate() {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
        let center = rect.center();
        let hovered = response.hovered();
        ui.painter().circle_filled(
            center,
            7.0,
            if hovered {
                color
            } else {
                color.gamma_multiply(0.96)
            },
        );
        let glyph = egui::Stroke::new(1.25, egui::Color32::from_black_alpha(190));
        if hovered {
            match index {
            0 => {
                ui.painter().line_segment(
                    [
                        center + egui::vec2(-2.5, -2.5),
                        center + egui::vec2(2.5, 2.5),
                    ],
                    glyph,
                );
                ui.painter().line_segment(
                    [
                        center + egui::vec2(2.5, -2.5),
                        center + egui::vec2(-2.5, 2.5),
                    ],
                    glyph,
                );
            }
            1 => {
                ui.painter().line_segment(
                    [
                        center + egui::vec2(-2.7, 0.0),
                        center + egui::vec2(2.7, 0.0),
                    ],
                    glyph,
                );
            }
            _ => {
                ui.painter().line_segment(
                    [
                        center + egui::vec2(-2.8, 2.8),
                        center + egui::vec2(2.8, -2.8),
                    ],
                    glyph,
                );
                ui.painter().line_segment(
                    [
                        center + egui::vec2(2.8, -2.8),
                        center + egui::vec2(0.9, -2.8),
                    ],
                    glyph,
                );
                ui.painter().line_segment(
                    [
                        center + egui::vec2(2.8, -2.8),
                        center + egui::vec2(2.8, -0.9),
                    ],
                    glyph,
                );
                ui.painter().line_segment(
                    [
                        center + egui::vec2(-2.8, 2.8),
                        center + egui::vec2(-0.9, 2.8),
                    ],
                    glyph,
                );
                ui.painter().line_segment(
                    [
                        center + egui::vec2(-2.8, 2.8),
                        center + egui::vec2(-2.8, 0.9),
                    ],
                    glyph,
                );
            }
            }
        }
        if response.clicked() {
            match index {
                0 => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                1 => {
                    #[cfg(target_os = "windows")]
                    let handled = crate::win::native::minimize();
                    #[cfg(not(target_os = "windows"))]
                    let handled = false;
                    if !handled {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                }
                _ => toggle_maximized(ui.ctx()),
            }
        }
        ui.add_space(3.0);
    }
}

fn toggle_maximized(ctx: &egui::Context) {
    #[cfg(target_os = "windows")]
    if crate::win::native::toggle_maximize() {
        return;
    }
    let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
}

async fn validate_tokens(
    net: &Network,
    client_id: &ClientIdManager,
    access: &str,
    refresh: &str,
    session: &Session,
) -> Result<User, String> {
    let token = crate::api::jwt::normalize(access);
    let (cid, _) = client_id.get(net).await;
    let url = url::Url::parse(&format!("https://api-v2.soundcloud.com/me?client_id={cid}"))
        .map_err(|err| err.to_string())?;
    let response = net
        .client_for(&url)
        .get(url)
        .header("Authorization", format!("OAuth {token}"))
        .header("Accept", "application/json")
        .header("Referer", "https://soundcloud.com/")
        .send()
        .await
        .map_err(|err| crate::trf!("network unavailable: {err}", "сеть недоступна: {err}"))?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(t("token rejected (401). Copy oauth_token again.", "токен отклонён (401). Скопируйте oauth_token заново.").into());
    }
    if !status.is_success() {
        return Err(crate::trf!("api-v2 returned HTTP {status}", "api-v2 вернул HTTP {status}"));
    }
    let user: User = response
        .json()
        .await
        .map_err(|err| crate::trf!("unexpected /me response: {err}", "неожиданный ответ /me: {err}"))?;
    session
        .set_tokens(&token, refresh)
        .map_err(|err| crate::trf!("could not save tokens: {err}", "не удалось сохранить токены: {err}"))?;
    Ok(user)
}

// SoundCloud only matches whole tokens, so a combined multi-word query can come
// back empty; search each word and merge the pages instead.
async fn search_fallback(
    api: &Api,
    queries: &[String],
) -> Result<(Vec<TrackRef>, Option<String>), String> {
    let mut merged: Vec<TrackRef> = Vec::new();
    let mut first_err: Option<String> = None;
    for query in queries {
        match api.search_tracks_page(query, None).await {
            Ok((items, _)) => {
                for track in items {
                    if !merged.iter().any(|seen| seen.id == track.id) {
                        merged.push(track);
                    }
                }
            }
            Err(err) => {
                first_err.get_or_insert_with(|| err.to_string());
            }
        }
    }
    if merged.is_empty() {
        Err(first_err.unwrap_or_else(|| t("nothing found", "ничего не найдено").into()))
    } else {
        Ok((merged, None))
    }
}
