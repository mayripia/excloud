use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct User {
    pub id: u64,
    pub username: String,
    pub permalink: String,
    pub permalink_url: String,
    pub avatar_url: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub description: Option<String>,
    pub followers_count: u64,
    pub followings_count: u64,
    pub track_count: u64,
    pub playlist_count: u64,
    pub verified: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Track {
    pub id: u64,
    pub title: String,
    pub permalink_url: String,
    pub artwork_url: Option<String>,
    pub duration: u64,
    pub full_duration: Option<u64>,
    pub streamable: bool,
    pub policy: Option<String>,
    pub genre: Option<String>,
    pub likes_count: Option<u64>,
    pub playback_count: Option<u64>,
    pub created_at: Option<String>,
    pub display_date: Option<String>,
    pub release_date: Option<String>,
    pub track_authorization: Option<String>,
    pub user: Option<User>,
    pub media: Option<Media>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Media {
    pub transcodings: Vec<Transcoding>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Transcoding {
    pub url: String,
    pub preset: String,
    pub quality: Option<String>,
    pub format: TranscodingFormat,
    pub duration: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct TranscodingFormat {
    pub protocol: String,
    pub mime_type: String,
}

impl Track {
    pub fn artwork(&self, size: &str) -> Option<String> {
        let url = self.artwork_url.as_ref()?;
        if url.contains("-large.") {
            Some(url.replace("-large.", &format!("-{size}.")))
        } else {
            Some(url.clone())
        }
    }

    pub fn artist(&self) -> String {
        self.user
            .as_ref()
            .map(|u| u.username.clone())
            .unwrap_or_default()
    }

    pub fn duration_ms(&self) -> u64 {
        self.full_duration.unwrap_or(self.duration)
    }

    /// Playlist payloads sometimes embed bare stubs without title/artist info.
    pub fn needs_hydration(&self) -> bool {
        self.id != 0 && (self.title.is_empty() || self.user.is_none() || self.duration_ms() == 0)
    }

    pub fn is_playable(&self) -> bool {
        self.streamable
            && self.policy.as_deref() != Some("BLOCK")
            && self
                .media
                .as_ref()
                .map(|m| !m.transcodings.is_empty())
                .unwrap_or(false)
    }

    pub fn to_ref(&self) -> TrackRef {
        TrackRef {
            id: self.id,
            title: self.title.clone(),
            artist: self.artist(),
            duration_ms: self.duration_ms(),
            artwork_url: self.artwork("t200x200"),
            permalink_url: self.permalink_url.clone(),
            user_id: self.user.as_ref().map(|u| u.id).unwrap_or(0),
            playable: self.is_playable(),
            plays: self.playback_count,
            likes: self.likes_count,
            released: self
                .release_date
                .clone()
                .or_else(|| self.display_date.clone())
                .or_else(|| self.created_at.clone()),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct TrackRef {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub artwork_url: Option<String>,
    pub permalink_url: String,
    pub user_id: u64,
    pub playable: bool,
    pub plays: Option<u64>,
    pub likes: Option<u64>,
    pub released: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Playlist {
    pub id: u64,
    pub title: String,
    pub description: Option<String>,
    pub sharing: Option<String>,
    pub permalink_url: String,
    pub artwork_url: Option<String>,
    pub track_count: u64,
    pub duration: u64,
    pub is_album: bool,
    pub user: Option<User>,
    pub tracks: Vec<Track>,
    pub secret_token: Option<String>,
}

impl Playlist {
    pub fn artwork(&self, size: &str) -> Option<String> {
        let url = self.artwork_url.as_ref()?;
        if url.contains("-large.") {
            Some(url.replace("-large.", &format!("-{size}.")))
        } else {
            Some(url.clone())
        }
    }

    /// Playlist cover or, when the list payload has no cover, the first track's
    /// artwork (list endpoints often omit `artwork_url` but include tracks).
    pub fn cover(&self, size: &str) -> Option<String> {
        self.artwork(size)
            .or_else(|| self.tracks.first().and_then(|track| track.artwork(size)))
    }
}

#[derive(Clone, Debug, Default)]
pub struct SearchResults {
    pub tracks: Vec<TrackRef>,
    pub users: Vec<User>,
    pub playlists: Vec<Playlist>,
    pub tracks_next: Option<String>,
    pub users_next: Option<String>,
    pub playlists_next: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ProfileBundle {
    pub user: User,
    pub tracks: Vec<TrackRef>,
    pub tracks_next: Option<String>,
}
