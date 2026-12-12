use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use url::Url;

use super::auth::Session;
use super::client_id::ClientIdManager;
use super::error::{ApiError, ApiResult};
use super::models::TrackRef;
use crate::net::{Network, browser_user_agent};

pub const API_BASE: &str = "https://api-v2.soundcloud.com";

pub struct Api {
    pub net: Arc<Network>,
    pub client_id: Arc<ClientIdManager>,
    pub session: Arc<Session>,
    collections: Mutex<HashMap<String, (Instant, Vec<TrackRef>)>>,
    datadome: tokio::sync::OnceCell<Option<String>>,
}

impl Api {
    pub fn new(
        net: Arc<Network>,
        client_id: Arc<ClientIdManager>,
        session: Arc<Session>,
    ) -> Arc<Self> {
        Arc::new(Self {
            net,
            client_id,
            session,
            collections: Mutex::new(HashMap::new()),
            datadome: tokio::sync::OnceCell::new(),
        })
    }

    // SoundCloud's write endpoints (playlist update, playlist create) sit behind
    // DataDome, which challenges requests without the browser's datadome cookie.
    async fn datadome_cookie(&self) -> Option<String> {
        self.datadome
            .get_or_init(|| async {
                tokio::task::spawn_blocking(crate::browser_cookies::find_datadome)
                    .await
                    .ok()
                    .flatten()
            })
            .await
            .clone()
    }

    pub async fn make_url(
        &self,
        base: &str,
        path: &str,
        params: &[(&str, String)],
    ) -> Url {
        let (cid, app_version) = self.client_id.get(&self.net).await;
        let mut url = Url::parse(&format!("{base}{path}")).expect("valid SoundCloud url");
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("client_id", &cid);
            if let Some(version) = app_version {
                query.append_pair("app_version", &version);
            }
            for (key, value) in params {
                query.append_pair(key, value);
            }
        }
        url
    }

    pub async fn get_value(&self, url: Url, auth: bool) -> ApiResult<Value> {
        let mut attempt = 0;
        let mut refreshed = false;
        loop {
            attempt += 1;
            let client = self.net.client_for(&url);
            let mut request = client
                .get(url.clone())
                .header("Accept", "application/json")
                .header("Referer", "https://soundcloud.com/")
                .header("User-Agent", browser_user_agent());
            if auth {
                let header = self.session.auth_header().await?;
                request = request.header("Authorization", header);
            }
            let response = request.send().await?;
            let status = response.status();

            if status == reqwest::StatusCode::UNAUTHORIZED && auth && !refreshed {
                refreshed = true;
                if self.session.force_refresh().await.is_err() {
                    return Err(ApiError::AuthRequired);
                }
                continue;
            }

            if status == reqwest::StatusCode::TOO_MANY_REQUESTS && attempt <= 3 {
                let wait = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(1)
                    .min(5);
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }

            if status.is_server_error() && attempt <= 2 {
                tokio::time::sleep(Duration::from_millis(400 * attempt as u64)).await;
                continue;
            }

            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                let body = body.chars().take(400).collect::<String>();
                return Err(ApiError::Status {
                    status: status.as_u16(),
                    body,
                });
            }

            return Ok(response.json::<Value>().await?);
        }
    }

    pub async fn send_mutation(
        &self,
        method: reqwest::Method,
        url: Url,
    ) -> ApiResult<Value> {
        self.send_mutation_with_body(method, url, None).await
    }

    pub async fn send_mutation_json(
        &self,
        method: reqwest::Method,
        url: Url,
        body: Value,
    ) -> ApiResult<Value> {
        self.send_mutation_with_body(method, url, Some(body)).await
    }

    async fn send_mutation_with_body(
        &self,
        method: reqwest::Method,
        url: Url,
        body: Option<Value>,
    ) -> ApiResult<Value> {
        let mut refreshed = false;
        let datadome = self.datadome_cookie().await;
        loop {
            let client = self.net.client_for(&url);
            let auth = self.session.auth_header().await?;
            let mut request = client
                .request(method.clone(), url.clone())
                .header("Accept", "application/json")
                .header("Referer", "https://soundcloud.com/")
                .header("Authorization", auth)
                .header("User-Agent", browser_user_agent());
            if let Some(cookie) = &datadome {
                request = request.header("Cookie", format!("datadome={cookie}"));
            }
            if let Some(body) = &body {
                request = request
                    .header("Content-Type", "application/json; charset=utf-8")
                    .body(body.to_string());
            }
            let response = request.send().await?;
            let status = response.status();
            if status == reqwest::StatusCode::UNAUTHORIZED && !refreshed {
                refreshed = true;
                self.session.force_refresh().await?;
                continue;
            }
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                tracing::warn!("mutation {method} {status}: {body}");
                return Err(ApiError::Status {
                    status: status.as_u16(),
                    body: body.chars().take(400).collect(),
                });
            }
            let text = response.text().await.unwrap_or_default();
            if text.trim().is_empty() {
                return Ok(Value::Null);
            }
            return Ok(serde_json::from_str(&text).unwrap_or(Value::Null));
        }
    }

    pub async fn get_public(&self, path: &str, params: &[(&str, String)]) -> ApiResult<Value> {
        let url = self.make_url(API_BASE, path, params).await;
        self.get_value(url, false).await
    }

    pub async fn get_auth(&self, path: &str, params: &[(&str, String)]) -> ApiResult<Value> {
        let url = self.make_url(API_BASE, path, params).await;
        self.get_value(url, true).await
    }

    pub async fn get_url(&self, url: &str, auth: bool) -> ApiResult<Value> {
        let parsed = Url::parse(url).map_err(|e| ApiError::Other(e.to_string()))?;
        self.get_value(parsed, auth).await
    }

    pub fn cached_collection(&self, key: &str) -> Option<Vec<TrackRef>> {
        self.collections
            .lock()
            .ok()
            .and_then(|cache| cache.get(key).map(|(_, v)| v.clone()))
    }

    pub fn store_collection(&self, key: String, items: Vec<TrackRef>) {
        if let Ok(mut cache) = self.collections.lock() {
            if cache.len() > 24 {
                cache.clear();
            }
            cache.insert(key, (Instant::now(), items));
        }
    }
}
