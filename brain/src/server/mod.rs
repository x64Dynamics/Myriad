pub mod routes_bots;
pub mod routes_world;
pub mod wire_srv;

use crate::engine::BrainEngine;
use anyhow::Result;
use axum::routing::{get, post};
use axum::Router;
use myriad_wire::{BlockPos, Vec3d};
use serde::Deserialize;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

pub use wire_srv::run_wire_server;

#[derive(Debug, Deserialize)]
pub struct CommandApiRequest {
    pub sender: Option<String>,
    pub text: String,
    pub sender_pos: Option<Vec3d>,
    pub dimension: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ControlBotRequest {
    pub paused: bool,
}

#[derive(Debug, Deserialize)]
pub struct StrategyQuery {
    pub item: String,
    pub qty: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct SchematicUploadRequest {
    pub name: String,
    pub format: String,
    pub content: String,
    pub origin: BlockPos,
}

#[derive(Debug, Deserialize)]
pub struct BotActionRequest {
    pub action_kind: String,
    #[serde(default)]
    pub payload: serde_json::Value,
    pub wait_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct SpawnProtocolBotRequest {
    pub bot_name: String,
    #[serde(default = "default_proto_role")]
    pub role: String,
    #[serde(default = "default_mc_addr")]
    pub mc_addr: String,
    #[serde(default = "default_mc_version")]
    pub mc_version: String,
    pub access_token: Option<String>,
}

fn default_proto_role() -> String {
    "all_in_one".to_string()
}

fn default_mc_addr() -> String {
    "127.0.0.1:25565".to_string()
}

fn default_mc_version() -> String {
    "1.21.1".to_string()
}

#[derive(Debug, Deserialize)]
pub struct ResolveApprovalRequest {
    pub approved: bool,
    pub actor: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct InboundIntegrationRequest {
    pub channel: Option<String>,
    pub sender: Option<String>,
    pub text: String,
    pub dispatch: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct CameraFocusRequest {
    pub bot_name: String,
    pub camera_type: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FrameQuery {
    pub focus: Option<u8>,
    pub camera_type: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct WorldMapQuery {
    pub cx: Option<i32>,
    pub cz: Option<i32>,
    pub ref_y: Option<i32>,
    pub radius: Option<i32>,
    pub dimension: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AiConfigUpdateRequest {
    pub backend: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub autonomy_enabled: Option<bool>,
    pub chatter_mode: Option<String>,
}

pub fn build_http_router(engine: Arc<BrainEngine>, dashboard_dist: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/api/status", get(routes_world::get_status))
        .route("/api/command", post(routes_world::post_command))
        .route("/api/approvals/{id}/resolve", post(routes_world::post_resolve_approval))
        .route("/api/voice/transcribe", post(routes_world::post_voice_transcribe))
        .route("/api/integrations/inbound", post(routes_world::post_inbound_integration))
        .route("/api/camera/focus", post(routes_bots::post_camera_focus))
        .route("/api/camera/clear", post(routes_bots::post_camera_clear))
        .route("/api/world/map", get(routes_world::get_world_map))
        .route("/api/ai/config", get(routes_world::get_ai_config).post(routes_world::post_ai_config))
        .route("/api/ai/test", post(routes_world::post_ai_test))
        .route("/api/bots/join", post(routes_bots::post_spawn_protocol_bot))
        .route("/api/bots/spawn-protocol", post(routes_bots::post_spawn_protocol_bot))
        .route("/api/bots/{name}/role", post(routes_bots::post_bot_role))
        .route("/api/bots/{name}/control", post(routes_bots::post_bot_control))
        .route("/api/bots/{name}/action", post(routes_bots::post_bot_action))
        .route("/api/bots/{name}/state", get(routes_bots::get_bot_state))
        .route("/api/bots/{name}/frame", get(routes_bots::get_bot_frame))
        .route("/api/bots/{name}/stream.mjpg", get(routes_bots::get_bot_mjpeg_stream))
        .route("/api/bots/{name}/disconnect", post(routes_bots::post_disconnect_bot))
        .route("/api/lan/worlds", get(routes_bots::get_lan_worlds))
        .route("/api/storage", get(routes_world::get_storage))
        .route("/api/strategies", get(routes_world::get_strategies))
        .route("/api/learning", get(routes_world::get_learning))
        .route("/api/neural", get(routes_world::get_neural))
        .route("/api/modpack", get(routes_world::get_modpack))
        .route("/api/modpack/plan", get(routes_world::get_modpack_plan))
        .route("/api/stocks", post(routes_world::post_stock))
        .route("/api/zones", post(routes_world::post_zone))
        .route("/api/schematics/upload", post(routes_world::post_schematic))
        .route("/api/map/snapshot", get(routes_world::get_map_snapshot))
        .route("/api/sync/trigger", post(routes_world::post_sync_trigger))
        .route("/api/lora/export", get(routes_world::get_lora_export))
        .route("/ws", get(routes_world::ws_handler))
        .with_state(engine)
        .layer(CorsLayer::permissive());

    if let Some(dist_dir) = dashboard_dist {
        if dist_dir.exists() {
            return api.fallback_service(ServeDir::new(dist_dir));
        }
    }
    api
}

pub async fn run_http_server(
    engine: Arc<BrainEngine>,
    bind_addr: &str,
    dashboard_dist: Option<PathBuf>,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let router = build_http_router(engine, dashboard_dist);
    let listener = TcpListener::bind(bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok((local_addr, handle))
}
