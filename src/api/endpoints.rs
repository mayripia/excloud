use serde_json::Value;
use url::Url;

use super::client::{Api, API_BASE};
use super::error::{ApiError, ApiResult};
use super::models::*;

impl Api {
    // Private playlists return 404 without the owner's token.
    async fn playlist_value(&self, playlist_id: u64) -> ApiResult<Value> {
        let path = format!("/playlists/{playlist_id}");
        let params = [("representation", "full".to_string())];
        match self.get_auth(&path, &params).await {
            Ok(value) => Ok(value),
            Err(_) => self.get_public(&path, &params).await,
        }
    }

    pub async fn me(&self) -> ApiResult<User> {
        let value = self.get_auth("/me", &[]).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn user(&self, user_id: u64) -> ApiResult<User> {
        let value = self
            .get_public(&format!("/users/{user_id}"), &[])
            .await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn resolve(&self, url: &str) -> ApiResult<Value> {
        self.get_public("/resolve", &[("url", url.to_string())]).await
    }

    pub async fn stream_page(
        &self,
        next: Option<&str>,
    ) -> ApiResult<(Vec<TrackRef>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, true).await?,
            None => {
                self.get_auth(
                    "/stream",
                    &[("limit", "50".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        Ok(parse_track_page(&value))
    }

    pub async fn user_tracks_page(
        &self,
        user_id: u64,
        next: Option<&str>,
    ) -> ApiResult<(Vec<TrackRef>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    &format!("/users/{user_id}/tracks"),
                    &[("limit", "50".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        Ok(parse_track_page(&value))
    }

    pub async fn user_likes_page(
        &self,
        user_id: u64,
        next: Option<&str>,
    ) -> ApiResult<(Vec<TrackRef>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    &format!("/users/{user_id}/track_likes"),
                    &[("limit", "100".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        Ok(parse_track_page(&value))
    }

    pub async fn user_reposts_page(
        &self,
        user_id: u64,
        next: Option<&str>,
    ) -> ApiResult<(Vec<TrackRef>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    &format!("/stream/users/{user_id}/reposts"),
                    &[("limit", "50".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        Ok(parse_track_page(&value))
    }

    pub async fn my_playlists_page(
        &self,
        next: Option<&str>,
    ) -> ApiResult<(Vec<Playlist>, Option<String>)> {
        let me = self.me().await?;
        // Authenticated so the owner's private playlists are included.
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, true).await?,
            None => {
                self.get_auth(
                    &format!("/users/{}/playlists", me.id),
                    &[("limit", "50".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        Ok(parse_playlist_page(&value))
    }

    pub async fn playlist_add_track(&self, playlist_id: u64, track_id: u64) -> ApiResult<()> {
        let value = self.playlist_value(playlist_id).await?;
        let mut ids: Vec<u64> = value
            .get("tracks")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|t| !is_playlist_stub(t))
                    .filter_map(|t| t.get("id").and_then(Value::as_u64))
                    .collect()
            })
            .unwrap_or_default();
        if !ids.contains(&track_id) {
            ids.push(track_id);
        }
        // api-v2 expects track ids as plain numbers; object stubs produce
        // "Unable to parse JSON".
        let body = serde_json::json!({ "playlist": { "tracks": ids } });
        let url = self
            .make_url(API_BASE, &format!("/playlists/{playlist_id}"), &[])
            .await;
        self.send_mutation_json(reqwest::Method::PUT, url, body)
            .await
            .map(|_| ())
    }

    pub async fn playlist_remove_track(&self, playlist_id: u64, track_id: u64) -> ApiResult<()> {
        let value = self.playlist_value(playlist_id).await?;
        let ids: Vec<u64> = value
            .get("tracks")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|t| !is_playlist_stub(t))
                    .filter_map(|t| t.get("id").and_then(Value::as_u64))
                    .filter(|id| *id != track_id)
                    .collect()
            })
            .unwrap_or_default();
        let body = serde_json::json!({ "playlist": { "tracks": ids } });
        let url = self
            .make_url(API_BASE, &format!("/playlists/{playlist_id}"), &[])
            .await;
        self.send_mutation_json(reqwest::Method::PUT, url, body)
            .await
            .map(|_| ())
    }

    pub async fn playlist_update(
        &self,
        playlist_id: u64,
        title: &str,
        description: &str,
        private: bool,
    ) -> ApiResult<Playlist> {
        let current = self.playlist_value(playlist_id).await?;
        let ids: Vec<u64> = current
            .get("tracks")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|t| !is_playlist_stub(t))
                    .filter_map(|t| t.get("id").and_then(Value::as_u64))
                    .collect()
            })
            .unwrap_or_default();
        let body = serde_json::json!({
            "playlist": {
                "title": title,
                "description": description,
                "sharing": if private { "private" } else { "public" },
                "tracks": ids,
            }
        });
        let url = self
            .make_url(API_BASE, &format!("/playlists/{playlist_id}"), &[])
            .await;
        let value = self
            .send_mutation_json(reqwest::Method::PUT, url, body)
            .await?;
        if let Ok(playlist) = serde_json::from_value::<Playlist>(value.clone()) {
            if playlist.id != 0 {
                return Ok(playlist);
            }
        }
        self.playlist(playlist_id).await
    }

    pub async fn playlist_delete(&self, playlist_id: u64) -> ApiResult<()> {
        let url = self
            .make_url(API_BASE, &format!("/playlists/{playlist_id}"), &[])
            .await;
        self.send_mutation(reqwest::Method::DELETE, url)
            .await
            .map(|_| ())
    }

    pub async fn create_playlist(&self, title: &str, description: &str) -> ApiResult<Playlist> {
        let body = serde_json::json!({
            "playlist": {
                "title": title,
                "description": description,
                "sharing": "public",
                "tracks": [],
            }
        });
        let url = self.make_url(API_BASE, "/playlists", &[]).await;
        let value = self
            .send_mutation_json(reqwest::Method::POST, url, body)
            .await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn user_playlists_page(
        &self,
        user_id: u64,
        next: Option<&str>,
    ) -> ApiResult<(Vec<Playlist>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    &format!("/users/{user_id}/playlists"),
                    &[("limit", "50".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        Ok(parse_playlist_page(&value))
    }

    pub async fn user_followings_page(
        &self,
        user_id: u64,
        next: Option<&str>,
    ) -> ApiResult<(Vec<User>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    &format!("/users/{user_id}/followings"),
                    &[("limit", "50".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        let (items, next) = parse_page(value);
        let users = items
            .into_iter()
            .filter_map(|v| serde_json::from_value::<User>(unwrap_item(&v)).ok())
            .filter(|u| u.id != 0)
            .collect();
        Ok((users, next))
    }

    pub async fn user_playlist_likes_page(
        &self,
        user_id: u64,
        next: Option<&str>,
    ) -> ApiResult<(Vec<Playlist>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    &format!("/users/{user_id}/playlist_likes"),
                    &[("limit", "50".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        Ok(parse_playlist_page(&value))
    }

    pub async fn my_like_ids_page(
        &self,
        next: Option<&str>,
    ) -> ApiResult<(Vec<u64>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, true).await?,
            None => {
                self.get_auth(
                    "/me/track_likes/ids",
                    &[("limit", "100".into()), ("linked_partitioning", "1".into())],
                )
                .await?
            }
        };
        let (items, next) = parse_page(value);
        let ids = items
            .into_iter()
            .filter_map(|item| item.as_u64().or_else(|| item.get("id")?.as_u64()))
            .collect();
        Ok((ids, next))
    }

    pub async fn playlist(&self, playlist_id: u64) -> ApiResult<Playlist> {
        let mut value = self.playlist_value(playlist_id).await?;
        // Full playlists can embed nested playlist stubs inside `tracks`
        // (kind: "playlist"); they are not tracks and break rows/rendering.
        if let Some(tracks) = value.get_mut("tracks").and_then(Value::as_array_mut) {
            tracks.retain(|item| !is_playlist_stub(item));
        }
        Ok(serde_json::from_value(value)?)
    }

    pub async fn search_tracks_page(
        &self,
        query: &str,
        next: Option<&str>,
    ) -> ApiResult<(Vec<TrackRef>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    "/search/tracks",
                    &[
                        ("q", query.to_string()),
                        ("limit", "50".into()),
                        ("linked_partitioning", "1".into()),
                    ],
                )
                .await?
            }
        };
        Ok(parse_track_page(&value))
    }

    pub async fn search_users_page(        &self,
        query: &str,
        next: Option<&str>,
    ) -> ApiResult<(Vec<User>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    "/search/users",
                    &[
                        ("q", query.to_string()),
                        ("limit", "50".into()),
                        ("linked_partitioning", "1".into()),
                    ],
                )
                .await?
            }
        };
        let (items, next) = parse_page(value);
        let users = items
            .into_iter()
            .filter_map(|v| serde_json::from_value::<User>(unwrap_item(&v)).ok())
            .filter(|u| u.id != 0)
            .collect();
        Ok((users, next))
    }

    pub async fn search_playlists_page(
        &self,
        query: &str,
        next: Option<&str>,
    ) -> ApiResult<(Vec<Playlist>, Option<String>)> {
        let value = match next {
            Some(next) => self.get_url(&self.with_cid(next).await, false).await?,
            None => {
                self.get_public(
                    "/search/playlists",
                    &[
                        ("q", query.to_string()),
                        ("limit", "50".into()),
                        ("linked_partitioning", "1".into()),
                    ],
                )
                .await?
            }
        };
        Ok(parse_playlist_page(&value))
    }

    pub async fn tracks_by_ids(&self, ids: &[u64]) -> ApiResult<Vec<Track>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let list = ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let url = self
            .make_url(API_BASE, "/tracks", &[("ids", list)])
            .await;
        let value = self
            .get_value(url, self.session.is_logged_in())
            .await?;
        let array = value.as_array().cloned().unwrap_or_default();
        Ok(array
            .into_iter()
            .filter_map(|v| serde_json::from_value::<Track>(v).ok())
            .collect())
    }

    pub async fn track_full(&self, track_id: u64) -> ApiResult<Track> {
        let mut tracks = self.tracks_by_ids(&[track_id]).await?;
        tracks
            .pop()
            .ok_or_else(|| ApiError::Other("track not found".into()))
    }

    pub async fn stream_playlist_url(&self, track_id: u64) -> ApiResult<String> {
        let track = self.track_full(track_id).await?;
        if !track.streamable || track.policy.as_deref() == Some("BLOCK") {
            return Err(ApiError::GeoBlocked);
        }
        let auth = track.track_authorization.clone().unwrap_or_default();
        let media = track.media.ok_or(ApiError::GeoBlocked)?;
        let mut candidates: Vec<&Transcoding> = media.transcodings.iter().collect();
        let rank = |preset: &str| match preset {
            "aac_160k" => 0,
            "aac_96k" => 1,
            "abr_sq" => 2,
            _ => 9,
        };
        candidates.sort_by_key(|t| rank(&t.preset));

        for transcoding in candidates {
            let proto = transcoding.format.protocol.to_ascii_lowercase();
            if proto.starts_with("ctr") || proto.starts_with("cbc") {
                continue;
            }
            let Ok(mut url) = Url::parse(&transcoding.url) else {
                continue;
            };
            let (cid, _) = self.client_id.get(&self.net).await;
            {
                let mut q = url.query_pairs_mut();
                q.append_pair("client_id", &cid);
                if !auth.is_empty() {
                    q.append_pair("track_authorization", &auth);
                }
            }
            let value = match self
                .get_value(url.clone(), self.session.is_logged_in())
                .await
            {
                Ok(value) => value,
                Err(ApiError::Status { status: 401, .. }) => {
                    self.get_value(url, false).await?
                }
                Err(err) => return Err(err),
            };
            if let Some(url) = value.get("url").and_then(Value::as_str) {
                return Ok(url.to_string());
            }
        }
        Err(ApiError::GeoBlocked)
    }

    pub async fn like_track(&self, track_id: u64, like: bool) -> ApiResult<()> {
        let me = self.me().await?;
        let method = if like {
            reqwest::Method::PUT
        } else {
            reqwest::Method::DELETE
        };
        let url = self
            .make_url(
                API_BASE,
                &format!("/users/{}/track_likes/{track_id}", me.id),
                &[],
            )
            .await;
        self.send_mutation(method, url).await.map(|_| ())
    }

    pub async fn follow_user(&self, user_id: u64, follow: bool) -> ApiResult<()> {
        let method = if follow {
            reqwest::Method::POST
        } else {
            reqwest::Method::DELETE
        };
        let url = self
            .make_url(API_BASE, &format!("/me/followings/{user_id}"), &[])
            .await;
        self.send_mutation(method, url).await.map(|_| ())
    }

    pub async fn with_cid(&self, url: &str) -> String {
        let Ok(mut parsed) = Url::parse(url) else {
            return url.to_string();
        };
        let has_cid = parsed.query_pairs().any(|(key, _)| key == "client_id");
        if !has_cid {
            let (cid, _) = self.client_id.get(&self.net).await;
            parsed.query_pairs_mut().append_pair("client_id", &cid);
        }
        parsed.to_string()
    }
}

fn is_playlist_stub(value: &Value) -> bool {
    value.get("kind").and_then(Value::as_str) == Some("playlist")
        || value.get("type").and_then(Value::as_str) == Some("playlist")
}

fn parse_page(value: Value) -> (Vec<Value>, Option<String>) {
    let next = value
        .get("next_href")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let collection = value
        .get("collection")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    (collection, next)
}

fn unwrap_item(value: &Value) -> Value {
    if value.get("id").is_some() {
        return value.clone();
    }
    for key in ["track", "playlist", "user"] {
        if let Some(inner) = value.get(key)
            && inner.is_object()
        {
            return inner.clone();
        }
    }
    value.clone()
}

fn parse_track_page(value: &Value) -> (Vec<TrackRef>, Option<String>) {
    let (items, next) = parse_page(value.clone());
    let tracks = items
        .into_iter()
        .filter_map(|v| {
            if v.get("type").and_then(Value::as_str) == Some("playlist") {
                return None;
            }
            let item = unwrap_item(&v);
            if item.get("kind").and_then(Value::as_str) == Some("playlist") {
                return None;
            }
            serde_json::from_value::<Track>(item).ok()
        })
        .filter(|t| t.id != 0)
        .map(|t| t.to_ref())
        .collect();
    (tracks, next)
}

fn parse_playlist_page(value: &Value) -> (Vec<Playlist>, Option<String>) {
    let (items, next) = parse_page(value.clone());
    let playlists = items
        .into_iter()
        .filter_map(|v| {
            let item = unwrap_item(&v);
            serde_json::from_value::<Playlist>(item).ok()
        })
        .filter(|p| p.id != 0)
        .collect();
    (playlists, next)
}
