use anyhow::Result;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertMessage {
    pub severity: String,
    pub title: String,
    pub body: String,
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
