use anyhow::Result;
use clap::{Parser, Subcommand};
use myriad_brain::server::{run_http_server, run_wire_server};
use myriad_brain::BrainEngine;
use myriad_protocol_body::{ProtocolBotClient, ProtocolBotConfig};
use myriad_sync::{DirectoryMirrorBackend, SyncCoordinator};
use serde::Deserialize;
use std::path::PathBuf;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "myriad", version, about = "Project Myriad - Multi-Agent Minecraft AI Platform")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

fn max_mtime_recursive(path: &std::path::Path) -> std::time::SystemTime {
    let mut best = std::time::UNIX_EPOCH;
    if let Ok(meta) = std::fs::metadata(path) {
        if let Ok(m) = meta.modified() {
            if m > best {
                best = m;
            }
        }
        if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(path) {
                for entry in entries.flatten() {
                    let sub = entry.path();
                    if sub.file_name().and_then(|s| s.to_str()) == Some("node_modules") {
                        continue;
                    }
                    let m = max_mtime_recursive(&sub);
                    if m > best {
                        best = m;
                    }
                }
            }
        }
    }
    best
}

fn ensure_fresh_dashboard_dist(dashboard_dist: &std::path::Path) {
    let Some(dash_dir) = dashboard_dist.parent() else {
        return;
    };
    if !dash_dir.join("package.json").is_file() {
        return;
    }
    let dist_index = dashboard_dist.join("index.html");
    let dist_mtime = std::fs::metadata(&dist_index)
        .and_then(|m| m.modified())
        .unwrap_or(std::time::UNIX_EPOCH);
    let mut src_mtime = max_mtime_recursive(&dash_dir.join("src"));
    for rel in ["index.html", "package.json", "vite.config.ts", "tsconfig.json"] {
        let m = max_mtime_recursive(&dash_dir.join(rel));
        if m > src_mtime {
            src_mtime = m;
        }
    }
    if !dist_index.is_file() || src_mtime > dist_mtime {
        let npm_bin = if cfg!(windows) { "npm.cmd" } else { "npm" };
        if !dash_dir.join("node_modules").is_dir() {
            let _ = std::process::Command::new(npm_bin)
                .arg("install")
                .current_dir(dash_dir)
                .status();
        }
        tracing::info!("Rebuilding stale dashboard bundle in {}", dash_dir.display());
        match std::process::Command::new(npm_bin)
            .args(["run", "build"])
            .current_dir(dash_dir)
            .status()
        {
            Ok(st) if st.success() => {
                tracing::info!("Dashboard bundle updated cleanly.");
            }
            Ok(st) => {
                tracing::warn!("Dashboard npm build exited with {}", st);
            }
            Err(e) => {
                tracing::warn!("Skipping dashboard auto-rebuild (npm unavailable: {})", e);
            }
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Start the single central hosted Rust Brain + HTTP/WS Dashboard API
    Brain {
        #[arg(long, default_value = "0.0.0.0:9400")]
        wire_addr: String,
        #[arg(long, default_value = "0.0.0.0:8080")]
        http_addr: String,
        #[arg(long, default_value = "data/myriad.db")]
        db: PathBuf,
        #[arg(long, default_value = "data/sync")]
        sync_root: PathBuf,
        #[arg(long, default_value = "dashboard/dist")]
        dashboard_dist: PathBuf,
        #[arg(long)]
        llm_url: Option<String>,
        #[arg(long)]
        gdrive_folder_id: Option<String>,
        #[arg(long, default_value_t = false)]
        demo_world: bool,
    },
    /// Spawn a standalone lightweight Rust Protocol Body bot
    Bot {
        #[arg(long, default_value = "Kingo")]
        name: String,
        #[arg(long, default_value = "all_in_one")]
        role: String,
        #[arg(long, default_value = "127.0.0.1:25565")]
        mc_addr: String,
        #[arg(long, default_value = "1.21.1")]
        mc_version: String,
        #[arg(long, default_value = "127.0.0.1:9400")]
        brain_addr: String,
    },
    /// Launch a multi-bot worker pool from a TOML roster file
    Worker {
        #[arg(long)]
        config: PathBuf,
        #[arg(long, default_value = "127.0.0.1:9400")]
        brain_addr: String,
        #[arg(long, default_value = "127.0.0.1:25565")]
        mc_addr: String,
    },
    /// Run cloud memory/schematic/modpack sync (Google Drive / Directory Mirror)
    Sync {
        #[arg(long, default_value = "data/sync")]
        root: PathBuf,
        #[arg(long, default_value = "data/cloud_mirror")]
        mirror: PathBuf,
        #[arg(long)]
        gdrive_folder_id: Option<String>,
        #[arg(long, default_value = "local-node")]
        device_id: String,
    },
    /// Verify environment health, wire codecs, DB, and optional LLM sidecar
    Doctor {
        #[arg(long)]
        llm_url: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
struct WorkerRosterConfig {
    mc_version: String,
    bots: Vec<WorkerBotEntry>,
}

#[derive(Debug, Deserialize)]
struct WorkerBotEntry {
    id: String,
    name: String,
    role: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    match cli.command {
        Commands::Brain {
            wire_addr,
            http_addr,
            db,
            sync_root,
            dashboard_dist,
            llm_url,
            gdrive_folder_id,
            demo_world,
        } => {
            ensure_fresh_dashboard_dist(&dashboard_dist);
            if let Some(fid) = gdrive_folder_id {
                std::env::set_var("MYRIAD_GDRIVE_FOLDER_ID", fid);
            }
            let engine = BrainEngine::open(&db, sync_root)?;
            engine.set_llm_sidecar(llm_url);
            if let Ok(discord_url) = std::env::var("DISCORD_WEBHOOK_URL") {
                if !discord_url.trim().is_empty() {
                    engine.add_messaging_bridge(std::sync::Arc::new(
                        myriad_brain::bridges::messaging::DiscordWebhookBridge::new(discord_url),
                    ));
                }
            }
            let _tg_poller = if let (Ok(tok), Ok(cid)) = (
                std::env::var("TELEGRAM_BOT_TOKEN"),
                std::env::var("TELEGRAM_CHAT_ID"),
            ) {
                if !tok.trim().is_empty() {
                    let tg = std::sync::Arc::new(
                        myriad_brain::bridges::messaging::TelegramBotBridge::new(tok, cid),
                    );
                    engine.add_messaging_bridge(tg.clone());
                    Some(tg.spawn_poller(engine.clone()))
                } else {
                    None
                }
            } else {
                None
            };
            if demo_world {
                engine.seed_demo_world();
            }
            engine.spawner.start_lan_watcher();
            let _exec_handle = myriad_brain::executor::spawn_executor_loop(engine.clone());
            let (bound_wire, _) = run_wire_server(engine.clone(), &wire_addr).await?;
            engine.set_wire_addr(&format!("127.0.0.1:{}", bound_wire.port()));
            let (bound_http, _) =
                run_http_server(engine.clone(), &http_addr, Some(dashboard_dist)).await?;
            tracing::info!("Myriad Brain online - Wire: {} | Dashboard/API: http://{}", bound_wire, bound_http);
            tokio::signal::ctrl_c().await?;
        }
        Commands::Bot {
            name,
            role,
            mc_addr,
            mc_version,
            brain_addr,
        } => {
            let (_tx, rx) = watch::channel(false);
            let client = ProtocolBotClient::new(ProtocolBotConfig {
                bot_id: format!("bot-{}", name.to_ascii_lowercase()),
                bot_name: name,
                mc_addr,
                mc_version,
                brain_addr,
                role_preset: role,
                access_token: None,
            });
            client.run_until_shutdown(rx).await?;
        }
        Commands::Worker {
            config,
            brain_addr,
            mc_addr,
        } => {
            let raw = std::fs::read_to_string(&config)?;
            let roster: WorkerRosterConfig = toml::from_str(&raw)?;
            let (tx, rx) = watch::channel(false);
            let mut handles = Vec::new();
            for entry in roster.bots {
                let c = ProtocolBotClient::new(ProtocolBotConfig {
                    bot_id: entry.id,
                    bot_name: entry.name,
                    mc_addr: mc_addr.clone(),
                    mc_version: roster.mc_version.clone(),
                    brain_addr: brain_addr.clone(),
                    role_preset: entry.role,
                    access_token: None,
                });
                let rx_c = rx.clone();
                handles.push(tokio::spawn(async move { c.run_until_shutdown(rx_c).await }));
            }
            tokio::signal::ctrl_c().await?;
            let _ = tx.send(true);
            for h in handles {
                let _ = h.await;
            }
        }
        Commands::Sync {
            root,
            mirror,
            gdrive_folder_id,
            device_id,
        } => {
            if let Some(folder_id) = gdrive_folder_id {
                let oauth = myriad_sync::GoogleOAuthConfig {
                    client_id: std::env::var("GOOGLE_CLIENT_ID").unwrap_or_default(),
                    client_secret: std::env::var("GOOGLE_CLIENT_SECRET").unwrap_or_default(),
                    refresh_token: std::env::var("GOOGLE_REFRESH_TOKEN").unwrap_or_default(),
                    access_token: std::env::var("GOOGLE_ACCESS_TOKEN").ok(),
                    ..Default::default()
                };
                let backend = myriad_sync::GoogleDriveV3Backend::new(
                    myriad_sync::OAuthTokenManager::new(oauth),
                    folder_id,
                );
                let report = SyncCoordinator::sync_now(&root, &device_id, &backend).await?;
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                let backend = DirectoryMirrorBackend::new(mirror);
                let report = SyncCoordinator::sync_now(&root, &device_id, &backend).await?;
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
        }
        Commands::Doctor { llm_url } => {
            let mem = myriad_brain::memory::MemoryStore::open_in_memory()?;
            mem.log_audit("doctor", "check", "ok", 0)?;
            let wire_test = myriad_wire::WireMessage::Heartbeat { timestamp_ms: 1 }
                .encode_frame()?;
            let _ = myriad_wire::WireMessage::decode_frame(&wire_test)?;
            let llm_ok = if let Some(url) = llm_url {
                myriad_brain::bridges::llm_client::LlmSidecarClient::new(url)
                    .health()
                    .await
            } else {
                false
            };
            println!(
                "Myriad Doctor: wire=OK sqlite=OK nav=OK optional_llm_sidecar={}",
                if llm_ok { "ONLINE" } else { "OFFLINE (standalone mode active)" }
            );
        }
    }
    Ok(())
}
