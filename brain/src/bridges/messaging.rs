use crate::engine::BrainEngine;
use anyhow::Result;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertMessage {
    pub severity: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboundExternalMessage {
    pub update_id: i64,
    pub channel: String,
    pub sender: String,
    pub text: String,
}

pub trait MessagingBridge: Send + Sync {
    fn channel_name(&self) -> &str;
    fn send_alert<'a>(&'a self, alert: &'a AlertMessage) -> BoxFuture<'a, Result<()>>;
}

pub struct DiscordWebhookBridge {
    webhook_url: String,
    http: Client,
}

impl DiscordWebhookBridge {
    pub fn new(webhook_url: impl Into<String>) -> Self {
        Self {
            webhook_url: webhook_url.into(),
            http: Client::new(),
        }
    }
}

impl MessagingBridge for DiscordWebhookBridge {
    fn channel_name(&self) -> &str {
        "discord_webhook"
    }

    fn send_alert<'a>(&'a self, alert: &'a AlertMessage) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let payload = serde_json::json!({
                "content": format!("**[{}] {}**\n{}", alert.severity.to_uppercase(), alert.title, alert.body)
            });
            self.http
                .post(&self.webhook_url)
                .json(&payload)
                .send()
                .await?
                .error_for_status()?;
            Ok(())
        })
    }
}

pub struct TelegramBotBridge {
    api_base: String,
    bot_token: String,
    chat_id: String,
    http: Client,
}

impl TelegramBotBridge {
    pub fn new(bot_token: impl Into<String>, chat_id: impl Into<String>) -> Self {
        Self {
            api_base: "https://api.telegram.org".to_string(),
            bot_token: bot_token.into(),
            chat_id: chat_id.into(),
            http: Client::new(),
        }
    }

    pub fn with_api_base(mut self, base: impl Into<String>) -> Self {
        self.api_base = base.into().trim_end_matches('/').to_string();
        self
    }

    /// Polls Telegram Bot API `getUpdates?offset=...` for incoming player commands & inline approvals.
    pub async fn poll_updates(&self, offset: i64) -> Result<Vec<InboundExternalMessage>> {
        let url = format!(
            "{}/bot{}/getUpdates?offset={}&timeout=0",
            self.api_base, self.bot_token, offset
        );
        let body: serde_json::Value = self
            .http
            .get(&url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let mut out = Vec::new();
        if let Some(arr) = body.get("result").and_then(|v| v.as_array()) {
            for item in arr {
                let update_id = item.get("update_id").and_then(|v| v.as_i64()).unwrap_or(0);
                if let Some(msg) = item.get("message") {
                    let chat_match = self.chat_id.is_empty()
                        || msg
                            .get("chat")
                            .and_then(|c| c.get("id"))
                            .and_then(|id| id.as_i64())
                            .map(|id| id.to_string() == self.chat_id)
                            .unwrap_or(false);
                    if chat_match {
                        if let Some(text) = msg.get("text").and_then(|v| v.as_str()) {
                            let sender = msg
                                .get("from")
                                .and_then(|f| f.get("username").or_else(|| f.get("first_name")))
                                .and_then(|s| s.as_str())
                                .unwrap_or("TelegramUser")
                                .to_string();
                            out.push(InboundExternalMessage {
                                update_id,
                                channel: "telegram".into(),
                                sender,
                                text: text.to_string(),
                            });
                        }
                    }
                } else if let Some(cb) = item.get("callback_query") {
                    if let Some(data) = cb.get("data").and_then(|v| v.as_str()) {
                        let sender = cb
                            .get("from")
                            .and_then(|f| f.get("username").or_else(|| f.get("first_name")))
                            .and_then(|s| s.as_str())
                            .unwrap_or("TelegramUser")
                            .to_string();
                        out.push(InboundExternalMessage {
                            update_id,
                            channel: "telegram".into(),
                            sender,
                            text: data.to_string(),
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn spawn_poller(
        self: Arc<Self>,
        engine: Arc<BrainEngine>,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut offset = 0i64;
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if let Ok(updates) = self.poll_updates(offset).await {
                    for u in updates {
                        if u.update_id >= offset {
                            offset = u.update_id + 1;
                        }
                        let resp = engine
                            .process_command(&u.sender, &u.text, None, "minecraft:overworld")
                            .await;
                        if !resp.replies.is_empty() {
                            let alert = AlertMessage {
                                severity: "info".into(),
                                title: format!("Reply to {}", u.sender),
                                body: resp.replies.join("\n"),
                            };
                            let _ = self.send_alert(&alert).await;
                        }
                    }
                }
            }
        })
    }
}

impl MessagingBridge for TelegramBotBridge {
    fn channel_name(&self) -> &str {
        "telegram"
    }

    fn send_alert<'a>(&'a self, alert: &'a AlertMessage) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let url = format!("{}/bot{}/sendMessage", self.api_base, self.bot_token);
            let payload = serde_json::json!({
                "chat_id": self.chat_id,
                "text": format!("[{}] {}\n{}", alert.severity.to_uppercase(), alert.title, alert.body)
            });
            self.http
                .post(&url)
                .json(&payload)
                .send()
                .await?
                .error_for_status()?;
            Ok(())
        })
    }
}
