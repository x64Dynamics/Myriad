use anyhow::Result;
use dashmap::DashMap;
use myriad_protocol_body::{spawn_lan_listener, LanWorldEntry, ProtocolBotClient, ProtocolBotConfig};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnedProtocolBotHandle {
    pub bot_name: String,
    pub mc_addr: String,
    pub mc_version: String,
    pub role: String,
}

pub struct BotSpawner {
    handles: DashMap<String, (SpawnedProtocolBotHandle, watch::Sender<bool>)>,
    lan_worlds: DashMap<String, LanWorldEntry>,
}

impl Default for BotSpawner {
    fn default() -> Self {
        Self {
            handles: DashMap::new(),
            lan_worlds: DashMap::new(),
        }
    }
}

impl BotSpawner {
    pub fn record_lan_world(&self, entry: LanWorldEntry) {
        self.lan_worlds.insert(entry.address.clone(), entry);
    }

    pub fn list_lan_worlds(&self, now_ms: u64) -> Vec<LanWorldEntry> {
        self.lan_worlds
            .retain(|_, v| now_ms.saturating_sub(v.discovered_at_ms) < 600_000);
        self.lan_worlds.iter().map(|e| e.value().clone()).collect()
    }

    pub fn spawn_protocol_bot(
        &self,
        bot_name: String,
        role: String,
        mc_addr: String,
        mc_version: String,
        brain_addr: String,
        access_token: Option<String>,
    ) -> Result<SpawnedProtocolBotHandle> {
        if let Some((_, (_, old_tx))) = self.handles.remove(&bot_name) {
            let _ = old_tx.send(true);
        }
        let (tx, rx) = watch::channel(false);
        let handle_meta = SpawnedProtocolBotHandle {
            bot_name: bot_name.clone(),
            mc_addr: mc_addr.clone(),
            mc_version: mc_version.clone(),
            role: role.clone(),
        };
        let cfg = ProtocolBotConfig {
            bot_id: format!("proto-{}", bot_name.to_ascii_lowercase()),
            bot_name: bot_name.clone(),
            mc_addr,
            mc_version,
            brain_addr,
            role_preset: role,
            access_token,
        };
        self.handles.insert(bot_name, (handle_meta.clone(), tx));
        tokio::spawn(async move {
            loop {
                if *rx.borrow() {
                    break;
                }
                let client = ProtocolBotClient::new(cfg.clone());
                let _ = client.run_until_shutdown(rx.clone()).await;
                if *rx.borrow() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            }
        });
        Ok(handle_meta)
    }

    pub fn stop_bot(&self, bot_name: &str) -> bool {
        if let Some((_, (_, tx))) = self.handles.remove(bot_name) {
            let _ = tx.send(true);
            true
        } else {
            false
        }
    }

    pub fn list_spawned(&self) -> Vec<SpawnedProtocolBotHandle> {
        self.handles.iter().map(|e| e.value().0.clone()).collect()
    }

    pub fn start_lan_watcher(self: &std::sync::Arc<Self>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<LanWorldEntry>();
        let _ = spawn_lan_listener(tx);
        let sp = std::sync::Arc::clone(self);
        tokio::spawn(async move {
            while let Some(entry) = rx.recv().await {
                sp.record_lan_world(entry);
            }
        });
    }
}
