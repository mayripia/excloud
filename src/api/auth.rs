use std::sync::{Arc, RwLock};

use serde::Deserialize;
use tokio::sync::Mutex;
use url::Url;

use super::client_id::ClientIdManager;
use super::error::{ApiError, ApiResult};
use super::jwt;
use crate::net::Network;
use crate::secrets::{self, StoredTokens};

#[derive(Clone, Debug)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    pub expires_at: u64,
    pub client_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    Anonymous,
    Valid { expires_at: u64 },
    NeedsReauth,
}

pub struct Session {
    tokens: RwLock<Option<Tokens>>,
    refresh_lock: Mutex<()>,
    net: Arc<Network>,
    client_id: Arc<ClientIdManager>,
    needs_reauth: RwLock<bool>,
}

impl Session {
    pub fn new(
        net: Arc<Network>,
        client_id: Arc<ClientIdManager>,
    ) -> Arc<Self> {
        let tokens = secrets::load().map(|t| Tokens {
            access: t.access_token,
            refresh: t.refresh_token,
            expires_at: t.expires_at,
            client_id: t.client_id,
        });
        Arc::new(Self {
            tokens: RwLock::new(tokens),
            refresh_lock: Mutex::new(()),
            net,
            client_id,
            needs_reauth: RwLock::new(false),
        })
    }

    pub fn status(&self) -> SessionStatus {
        if *self.needs_reauth.read().expect("session lock") {
            return SessionStatus::NeedsReauth;
        }
        match self.tokens.read().expect("session lock").as_ref() {
            Some(t) => SessionStatus::Valid {
                expires_at: t.expires_at,
            },
            None => SessionStatus::Anonymous,
        }
    }

    pub fn is_logged_in(&self) -> bool {
        self.tokens.read().expect("session lock").is_some()
    }

    pub fn access_token(&self) -> Option<String> {
        self.tokens
            .read()
            .ok()
            .and_then(|t| t.as_ref().map(|t| t.access.clone()))
    }

    pub fn refresh_token(&self) -> Option<String> {
        self.tokens
            .read()
            .ok()
            .and_then(|t| t.as_ref().map(|t| t.refresh.clone()))
    }

    pub fn set_tokens(&self, access: &str, refresh: &str) -> anyhow::Result<()> {
        let access = jwt::normalize(access);
        let claims = jwt::decode(&access).ok();
        let expires_at = claims
            .as_ref()
            .map(|c| c.exp.max(0) as u64)
            .filter(|e| *e > 0)
            .unwrap_or_else(|| crate::config::unix_now() + 3600);
        let client_id = claims.and_then(|c| c.client_id);
        let tokens = Tokens {
            access,
            refresh: refresh.trim().trim_matches('"').to_string(),
            expires_at,
            client_id,
        };
        secrets::save(&StoredTokens {
            access_token: tokens.access.clone(),
            refresh_token: tokens.refresh.clone(),
            expires_at: tokens.expires_at,
            client_id: tokens.client_id.clone(),
        })?;
        *self.tokens.write().expect("session lock") = Some(tokens);
        *self.needs_reauth.write().expect("session lock") = false;
        Ok(())
    }

    pub fn logout(&self) {
        *self.tokens.write().expect("session lock") = None;
        *self.needs_reauth.write().expect("session lock") = false;
        secrets::clear();
    }

    pub async fn auth_header(&self) -> ApiResult<String> {
        self.ensure_fresh().await?;
        let token = self
            .tokens
            .read()
            .ok()
            .and_then(|t| t.as_ref().map(|t| t.access.clone()))
            .ok_or(ApiError::AuthRequired)?;
        Ok(format!("OAuth {token}"))
    }

    pub async fn ensure_fresh(&self) -> ApiResult<()> {
        let snapshot = self.tokens.read().ok().and_then(|t| t.as_ref().cloned());
        let Some(tokens) = snapshot else {
            return Err(ApiError::AuthRequired);
        };
        // Without a refresh token there is nothing to rotate: keep using the
        // access token until SoundCloud rejects it.
        if tokens.refresh.trim().is_empty() {
            return Ok(());
        }
        if tokens.expires_at > crate::config::unix_now() + 180 {
            return Ok(());
        }
        self.force_refresh().await
    }

    pub async fn force_refresh(&self) -> ApiResult<()> {
        let _guard = self.refresh_lock.lock().await;
        let snapshot = self.tokens.read().ok().and_then(|t| t.as_ref().cloned());
        let Some(tokens) = snapshot else {
            return Err(ApiError::AuthRequired);
        };
        let client_id = match tokens.client_id.clone() {
            Some(id) => id,
            None => self.client_id.get(&self.net).await.0,
        };
        let url = Url::parse("https://secure.soundcloud.com/oauth/token")
            .map_err(|e| ApiError::Other(e.to_string()))?;
        let client = self.net.client_for(&url);
        let response = client
            .post(url)
            .form(&[
                ("client_id", client_id.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", tokens.refresh.as_str()),
            ])
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            tracing::warn!("token refresh rejected: {status} {body}");
            *self.needs_reauth.write().expect("session lock") = true;
            return Err(ApiError::AuthRequired);
        }
        #[derive(Deserialize)]
        struct RefreshResponse {
            access_token: String,
            refresh_token: Option<String>,
            expires_in: Option<u64>,
        }
        let body: RefreshResponse = response.json().await?;
        let access = jwt::normalize(&body.access_token);
        let refresh = body
            .refresh_token
            .filter(|r| !r.trim().is_empty())
            .unwrap_or_else(|| tokens.refresh.clone());
        let claims = jwt::decode(&access).ok();
        let expires_at = claims
            .as_ref()
            .map(|c| c.exp.max(0) as u64)
            .filter(|e| *e > 0)
            .unwrap_or_else(|| {
                crate::config::unix_now() + body.expires_in.unwrap_or(3600)
            });
        let client_id = claims.and_then(|c| c.client_id).or(tokens.client_id);
        let new_tokens = Tokens {
            access,
            refresh,
            expires_at,
            client_id,
        };
        // The refresh token is single-use: persist the rotated one before anything else.
        if let Err(err) = secrets::save(&StoredTokens {
            access_token: new_tokens.access.clone(),
            refresh_token: new_tokens.refresh.clone(),
            expires_at: new_tokens.expires_at,
            client_id: new_tokens.client_id.clone(),
        }) {
            tracing::error!("failed to persist rotated tokens: {err}");
        }
        *self.tokens.write().expect("session lock") = Some(new_tokens);
        Ok(())
    }
}
