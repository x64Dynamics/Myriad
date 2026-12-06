use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    pub access_token: Option<String>,
    pub token_uri: String,
}

impl Default for GoogleOAuthConfig {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            client_secret: String::new(),
            refresh_token: String::new(),
            access_token: None,
            token_uri: "https://oauth2.googleapis.com/token".to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
}

pub struct OAuthTokenManager {
    config: GoogleOAuthConfig,
    cached_token: Arc<RwLock<Option<String>>>,
    http: Client,
}

impl OAuthTokenManager {
    pub fn new(config: GoogleOAuthConfig) -> Self {
        let initial = config.access_token.clone();
        Self {
            config,
            cached_token: Arc::new(RwLock::new(initial)),
            http: Client::new(),
        }
    }

    pub async fn get_bearer_token(&self) -> Result<String> {
        if let Some(tok) = self.cached_token.read().await.clone() {
            if !tok.is_empty() {
                return Ok(tok);
            }
        }
        self.refresh_access_token().await
    }

    pub async fn refresh_access_token(&self) -> Result<String> {
        if self.config.refresh_token.is_empty() {
            anyhow::bail!("OAuth refresh_token is empty; provide an access_token or refresh_token");
        }
        let params = [
            ("client_id", self.config.client_id.as_str()),
            ("client_secret", self.config.client_secret.as_str()),
            ("refresh_token", self.config.refresh_token.as_str()),
            ("grant_type", "refresh_token"),
        ];
        let resp = self
            .http
            .post(&self.config.token_uri)
            .form(&params)
            .send()
            .await
            .context("failed to contact OAuth token endpoint")?
            .error_for_status()
            .context("OAuth token refresh returned HTTP error")?
            .json::<TokenResponse>()
            .await
            .context("invalid OAuth token response JSON")?;
        *self.cached_token.write().await = Some(resp.access_token.clone());
        Ok(resp.access_token)
    }
}
