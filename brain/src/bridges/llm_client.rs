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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProceduralStepDto {
    pub action: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub qty: Option<u32>,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub z: Option<f64>,
    #[serde(default)]
    pub radius: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanAndReplyRequest {
    pub sender: String,
    pub message: String,
    pub target_bot: Option<String>,
    pub world_context: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanAndReplyResponse {
    pub speaking_bot: String,
    pub reply: String,
    pub intent_type: String,
    #[serde(default)]
    pub steps: Vec<ProceduralStepDto>,
    #[serde(default)]
    pub confidence: f32,
    #[serde(default)]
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
            .timeout(Duration::from_millis(15000))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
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

    pub async fn plan_and_reply(&self, req: &PlanAndReplyRequest) -> Result<PlanAndReplyResponse> {
        let url = format!("{}/v1/plan-and-reply", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(req)
            .send()
            .await?
            .error_for_status()?
            .json::<PlanAndReplyResponse>()
            .await?;
        Ok(resp)
    }

    pub async fn sync_config(
        &self,
        backend: &str,
        base_url: &str,
        model: &str,
        api_key: Option<&str>,
        chatter_mode: &str,
        autonomy_enabled: bool,
    ) -> Result<()> {
        let url = format!("{}/v1/config", self.base_url);
        let mut body = serde_json::json!({
            "backend": backend,
            "base_url": base_url,
            "model": model,
            "chatter_mode": chatter_mode,
            "autonomy_enabled": autonomy_enabled,
        });
        if let Some(k) = api_key {
            body["api_key"] = serde_json::Value::String(k.to_string());
        }
        let _ = self.http.post(&url).json(&body).send().await?.error_for_status()?;
        Ok(())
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

pub fn extract_json_object(raw: &str) -> &str {
    let trimmed = raw.trim();
    let unfenced = if trimmed.starts_with("```") {
        let without_head = trimmed
            .trim_start_matches("```json")
            .trim_start_matches("```JSON")
            .trim_start_matches("```");
        without_head.rsplit_once("```").map(|(a, _)| a).unwrap_or(without_head).trim()
    } else {
        trimmed
    };
    if let (Some(start), Some(end)) = (unfenced.find('{'), unfenced.rfind('}')) {
        if start <= end {
            return &unfenced[start..=end];
        }
    }
    unfenced
}

/// Direct Rust LLM client for Ollama or OpenAI-compatible endpoints when sidecar is absent or synced directly.
pub async fn call_direct_llm_planner(
    backend: &str,
    base_url: &str,
    model: &str,
    api_key: &str,
    req: &PlanAndReplyRequest,
) -> Result<PlanAndReplyResponse> {
    let http = Client::builder()
        .timeout(Duration::from_millis(20000))
        .build()?;
    let system_prompt = "You are an autonomous AI companion living in a Minecraft survival community alongside the human player and fellow bots. Return ONLY valid JSON (no markdown fences): {\"speaking_bot\": str, \"reply\": str, \"intent_type\": str, \"steps\": [{\"action\": \"move_to|move_to_player|follow|guard|gather_block|craft|place_block|drop_to_player|attack_hostiles|explore|sort_storage|look_at|chat|stop\", \"target\": str?, \"item\": str?, \"qty\": int?, \"x\": float?, \"y\": float?, \"z\": float?, \"radius\": int?}]}. Respect each bot's persona, inventory, nearby_blocks, and recent_chat. If chatting casually or answering a question, set steps=[] or [look_at] and answer warmly without repeating previous lines.";

    if backend == "ollama" {
        let prompt = format!(
            "{}\nWorld context: {}\nSender: {}\nPreferred bot: {:?}\nMessage: {}",
            system_prompt, req.world_context, req.sender, req.target_bot, req.message
        );
        let url = format!("{}/api/generate", base_url.trim_end_matches('/'));
        let resp: serde_json::Value = http
            .post(&url)
            .json(&serde_json::json!({
                "model": model,
                "prompt": prompt,
                "stream": false,
                "format": "json"
            }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let raw_txt = resp.get("response").and_then(|v| v.as_str()).unwrap_or("{}");
        let parsed: serde_json::Value = serde_json::from_str(extract_json_object(raw_txt))?;
        let steps: Vec<ProceduralStepDto> = serde_json::from_value(
            parsed.get("steps").cloned().unwrap_or(serde_json::json!([])),
        )
        .unwrap_or_default();
        return Ok(PlanAndReplyResponse {
            speaking_bot: parsed
                .get("speaking_bot")
                .and_then(|v| v.as_str())
                .or(req.target_bot.as_deref())
                .unwrap_or("Kyro")
                .to_string(),
            reply: parsed
                .get("reply")
                .and_then(|v| v.as_str())
                .unwrap_or("On it!")
                .to_string(),
            intent_type: parsed
                .get("intent_type")
                .and_then(|v| v.as_str())
                .unwrap_or("ProceduralPlan")
                .to_string(),
            steps,
            confidence: 0.91,
            provider_used: format!("ollama:{}", model),
        });
    }

    if backend == "openai_compat" || backend == "openai" {
        let base = base_url.trim_end_matches('/');
        let url = if base.ends_with("/chat/completions") {
            base.to_string()
        } else if base.ends_with("/v1") {
            format!("{}/chat/completions", base)
        } else {
            format!("{}/v1/chat/completions", base)
        };
        let mut r = http.post(&url).json(&serde_json::json!({
            "model": model,
            "response_format": { "type": "json_object" },
            "messages": [
                { "role": "system", "content": system_prompt },
                { "role": "user", "content": serde_json::json!({ "sender": req.sender, "target_bot": req.target_bot, "message": req.message, "world_context": req.world_context }).to_string() }
            ]
        }));
        if !api_key.is_empty() {
            r = r.bearer_auth(api_key);
        }
        let resp: serde_json::Value = r.send().await?.error_for_status()?.json().await?;
        let content = resp["choices"][0]["message"]["content"].as_str().unwrap_or("{}");
        let parsed: serde_json::Value = serde_json::from_str(extract_json_object(content))?;
        let steps: Vec<ProceduralStepDto> = serde_json::from_value(
            parsed.get("steps").cloned().unwrap_or(serde_json::json!([])),
        )
        .unwrap_or_default();
        return Ok(PlanAndReplyResponse {
            speaking_bot: parsed
                .get("speaking_bot")
                .and_then(|v| v.as_str())
                .or(req.target_bot.as_deref())
                .unwrap_or("Kyro")
                .to_string(),
            reply: parsed
                .get("reply")
                .and_then(|v| v.as_str())
                .unwrap_or("On it!")
                .to_string(),
            intent_type: parsed
                .get("intent_type")
                .and_then(|v| v.as_str())
                .unwrap_or("ProceduralPlan")
                .to_string(),
            steps,
            confidence: 0.92,
            provider_used: format!("openai_compat:{}", model),
        });
    }

    anyhow::bail!("Unsupported direct backend '{}'", backend)
}
