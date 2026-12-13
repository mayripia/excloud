use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use super::client::Api;
use super::error::{ApiError, ApiResult};
use super::models::TrackRef;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CollectionSource {
    MyLikes,
    UserLikes(u64),
    UserTracks(u64),
    UserReposts(u64),
    Playlist(u64),
    SearchTracks(String),
}

impl CollectionSource {
    pub fn cache_key(&self) -> String {
        match self {
            Self::MyLikes => "my_likes".into(),
            Self::UserLikes(id) => format!("user_{id}_likes"),
            Self::UserTracks(id) => format!("user_{id}_tracks"),
            Self::UserReposts(id) => format!("user_{id}_reposts"),
            Self::Playlist(id) => format!("playlist_{id}"),
            Self::SearchTracks(q) => format!("search_{q}"),
        }
    }
}

impl Api {
    pub async fn collect_tracks<F>(
        &self,
        source: &CollectionSource,
        on_progress: F,
        cancel: &AtomicBool,
    ) -> ApiResult<Vec<TrackRef>>
    where
        F: Fn(usize) + Send,
    {
        let key = source.cache_key();
        if let Some(cached) = self.cached_collection(&key)
            && !cached.is_empty()
        {
            on_progress(cached.len());
            return Ok(cached);
        }

        if matches!(source, CollectionSource::MyLikes) {
            return self.collect_my_likes(key, on_progress, cancel).await;
        }

        if let CollectionSource::Playlist(id) = source {
            let mut playlist = self.playlist(*id).await?;
            // Playlist payloads embed bare stubs for some tracks (they arrive
            // with only an id), which would otherwise reach the queue and the
            // player with empty titles. Pull the full objects before making refs.
            let stale: Vec<u64> = playlist
                .tracks
                .iter()
                .filter(|track| track.needs_hydration())
                .map(|track| track.id)
                .collect();
            if !stale.is_empty() {
                let mut fresh = std::collections::HashMap::new();
                for chunk in stale.chunks(50) {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(ApiError::Other("cancelled".into()));
                    }
                    match self.tracks_by_ids(chunk).await {
                        Ok(items) => {
                            fresh.extend(items.into_iter().map(|track| (track.id, track)));
                        }
                        Err(err) => tracing::warn!("playlist hydration failed: {err}"),
                    }
                    on_progress(playlist.tracks.len());
                }
                for item in playlist.tracks.iter_mut() {
                    if let Some(track) = fresh.remove(&item.id) {
                        *item = track;
                    }
                }
            }
            let tracks: Vec<TrackRef> = playlist.tracks.iter().map(|t| t.to_ref()).collect();
            on_progress(tracks.len());
            if playlist.track_count as usize > tracks.len() {
                tracing::warn!(
                    "playlist {} reports {} tracks but returned {}",
                    playlist.id,
                    playlist.track_count,
                    tracks.len()
                );
            }
            self.store_collection(key, tracks.clone());
            return Ok(tracks);
        }

        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut next: Option<String> = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(ApiError::Other("cancelled".into()));
            }
            let (page, next_href) = match source {
                CollectionSource::UserLikes(id) => {
                    self.user_likes_page(*id, next.as_deref()).await?
                }
                CollectionSource::UserTracks(id) => {
                    self.user_tracks_page(*id, next.as_deref()).await?
                }
                CollectionSource::UserReposts(id) => {
                    self.user_reposts_page(*id, next.as_deref()).await?
                }
                CollectionSource::SearchTracks(query) => {
                    self.search_tracks_page(query, next.as_deref()).await?
                }
                _ => unreachable!(),
            };
            for item in page {
                if seen.insert(item.id) {
                    items.push(item);
                }
            }
            on_progress(items.len());
            match next_href {
                Some(href) if !href.is_empty() => next = Some(href),
                _ => break,
            }
            if items.len() >= 50_000 {
                tracing::warn!("collection limit reached at {} items", items.len());
                break;
            }
        }
        self.store_collection(key, items.clone());
        Ok(items)
    }

    async fn collect_my_likes<F>(
        &self,
        key: String,
        on_progress: F,
        cancel: &AtomicBool,
    ) -> ApiResult<Vec<TrackRef>>
    where
        F: Fn(usize) + Send,
    {
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        let mut next: Option<String> = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(ApiError::Other("cancelled".into()));
            }
            let (page, next_href) = self.my_like_ids_page(next.as_deref()).await?;
            for id in page {
                if seen.insert(id) {
                    ids.push(id);
                }
            }
            on_progress(ids.len());
            match next_href {
                Some(href) if !href.is_empty() => next = Some(href),
                _ => break,
            }
            if ids.len() >= 50_000 {
                break;
            }
        }

        let mut refs = Vec::with_capacity(ids.len());
        let mut done = 0usize;
        for chunk in ids.chunks(50) {
            if cancel.load(Ordering::Relaxed) {
                return Err(ApiError::Other("cancelled".into()));
            }
            let tracks = self.tracks_by_ids(chunk).await?;
            for track in tracks {
                refs.push(track.to_ref());
            }
            done += chunk.len();
            on_progress(done);
        }

        if refs.is_empty() && !ids.is_empty() {
            // Hydration failed but the ids are valid; keep placeholders so shuffle covers them.
            for id in ids {
                refs.push(TrackRef {
                    id,
                    title: crate::trf!("Track {id}", "Трек {id}"),
                    playable: true,
                    ..Default::default()
                });
            }
        }
        self.store_collection(key, refs.clone());
        Ok(refs)
    }
}
