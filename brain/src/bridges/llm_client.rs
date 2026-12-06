use anyhow::Result;
use reqwest::multipart::{Form, Part};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntentFallbackRequest {
    pub text: String,
    pub available_bots: Vec<String>,
    pub sample_items: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntentFallbackResponse {
    pub intent_type: String,
    pub target_bot: Option<String>,
    pub item: Option<String>,
    pub qty: Option<u32>,
    pub explanation: String,
    pub provider_used: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceTranscribeResponse {
    pub transcript: String,
    pub engine: String,
}

#[derive(Clone)]
pub struct LlmSidecarClient {
    base_url: String,
    http: Client,
}

impl LlmSidecarClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_millis(2500))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http,
        }
    }

    pub async fn health(&self) -> bool {
        let url = format!("{}/health", self.base_url);
        self.http
            .get(&url)
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }

    pub async fn intent_fallback(&self, req: &IntentFallbackRequest) -> Result<IntentFallbackResponse> {
        let url = format!("{}/v1/intent-fallback", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(req)
            .send()
            .await?
            .error_for_status()?
            .json::<IntentFallbackResponse>()
            .await?;
        Ok(resp)
    }

    pub async fn transcribe_voice(
        &self,
        audio_bytes: Vec<u8>,
        filename: &str,
    ) -> Result<VoiceTranscribeResponse> {
        let url = format!("{}/v1/voice/transcribe", self.base_url);
        let part = Part::bytes(audio_bytes).file_name(filename.to_string());
        let form = Form::new().part("file", part);
        let resp = self
            .http
            .post(&url)
            .multipart(form)
            .send()
            .await?
            .error_for_status()?
            .json::<VoiceTranscribeResponse>()
            .await?;
        Ok(resp)
    }
}
