use crate::community::AiConfigPublicView;
use crate::domains::redstone::{plan_blueprint_build, Blueprint3D};
use crate::engine::{BrainEngine, CommandResponse, DashboardSnapshot, UniversalBotStateSnapshot};
use crate::memory::{StockRuleRecord, ZoneRecord};
use crate::modpack::strategy::{RankedStrategy, StrategyEvaluator};
use crate::roles::BotRoleProfile;
use anyhow::Result;
use axum::body::{Body, Bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream;
use myriad_nav::ProtectedZone;
use myriad_protocol_body::LanWorldEntry;
use myriad_sync::{
    DirectoryMirrorBackend, GoogleDriveV3Backend, GoogleOAuthConfig, OAuthTokenManager,
    SyncCoordinator,
};
use myriad_wire::codec::{read_async_frame, write_async_frame};
use myriad_wire::{BlockPos, Vec3d, WireMessage};
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

pub async fn run_wire_server(
    engine: Arc<BrainEngine>,
    bind_addr: &str,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind(bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let eng = Arc::clone(&engine);
    let handle = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let e = Arc::clone(&eng);
            tokio::spawn(async move {
                let _ = handle_wire_client(e, stream).await;
            });
        }
    });
    Ok((local_addr, handle))
}

async fn handle_wire_client(engine: Arc<BrainEngine>, stream: TcpStream) -> Result<()> {
    let (mut rd, mut wr) = stream.into_split();

    let (op, pay) = read_async_frame(&mut rd).await?;
    let WireMessage::Hello {
        bot_id,
        bot_name,
        body_kind,
        mc_version,
        loader,
        role_preset,
        ..
    } = WireMessage::decode_payload(op, &pay)?
    else {
        anyhow::bail!("first frame on wire must be Hello");
    };

    let (safety_profile, kinematics) = {
        let s = engine.safety.read();
        (s.profile.as_str().to_string(), s.kinematics.clone())
    };
    let welcome = WireMessage::Welcome {
        session_id: uuid::Uuid::new_v4().to_string(),
        autonomy_profile: safety_profile,
        kinematics,
    };
    write_async_frame(&mut wr, welcome.opcode(), &welcome.encode_payload()).await?;

    let (tx, mut rx) = mpsc::unbounded_channel::<WireMessage>();
    engine.register_bot(
        bot_id,
        bot_name.clone(),
        body_kind,
        mc_version,
        loader,
        role_preset,
        tx,
    );

    let write_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if write_async_frame(&mut wr, msg.opcode(), &msg.encode_payload())
                .await
                .is_err()
            {
                break;
            }
        }
    });

    while let Ok((opcode, payload)) = read_async_frame(&mut rd).await {
        if let Ok(msg) = WireMessage::decode_payload(opcode, &payload) {
            match msg {
                WireMessage::ChatInbound {
                    sender,
                    message,
                    sender_pos,
                    dimension,
                    ..
                } => {
                    let eng = Arc::clone(&engine);
                    tokio::spawn(async move {
                        let _ = eng
                            .process_command(&sender, &message, sender_pos, &dimension)
                            .await;
                    });
                }
                other => {
                    if let Some(replies) = engine.handle_wire_message(&bot_name, other) {
                        if let Some(sender) = engine.bot_senders.get(&bot_name) {
                            for r in replies {
                                let _ = sender.send(r);
                            }
                        }
                    }
                }
            }
        }
    }

    engine.unregister_bot(&bot_name);
    write_task.abort();
    Ok(())
}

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
    pub format: String, // "json" | "schem_base64"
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
    pub mc_addr: String,
    #[serde(default = "default_mc_version")]
    pub mc_version: String,
    pub access_token: Option<String>,
}

fn default_proto_role() -> String {
    "all_in_one".to_string()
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
        .route("/api/status", get(get_status))
        .route("/api/command", post(post_command))
        .route("/api/approvals/{id}/resolve", post(post_resolve_approval))
        .route("/api/voice/transcribe", post(post_voice_transcribe))
        .route("/api/integrations/inbound", post(post_inbound_integration))
        .route("/api/camera/focus", post(post_camera_focus))
        .route("/api/camera/clear", post(post_camera_clear))
        .route("/api/world/map", get(get_world_map))
        .route("/api/ai/config", get(get_ai_config).post(post_ai_config))
        .route("/api/ai/test", post(post_ai_test))
        .route("/api/bots/spawn-protocol", post(post_spawn_protocol_bot))
        .route("/api/bots/{name}/role", post(post_bot_role))
        .route("/api/bots/{name}/control", post(post_bot_control))
        .route("/api/bots/{name}/action", post(post_bot_action))
        .route("/api/bots/{name}/state", get(get_bot_state))
        .route("/api/bots/{name}/frame", get(get_bot_frame))
        .route("/api/bots/{name}/stream.mjpg", get(get_bot_mjpeg_stream))
        .route("/api/bots/{name}/disconnect", post(post_disconnect_bot))
        .route("/api/lan/worlds", get(get_lan_worlds))
        .route("/api/storage", get(get_storage))
        .route("/api/strategies", get(get_strategies))
        .route("/api/learning", get(get_learning))
        .route("/api/modpack", get(get_modpack))
        .route("/api/modpack/plan", get(get_modpack_plan))
        .route("/api/stocks", post(post_stock))
        .route("/api/zones", post(post_zone))
        .route("/api/schematics/upload", post(post_schematic))
        .route("/api/map/snapshot", get(get_map_snapshot))
        .route("/api/sync/trigger", post(post_sync_trigger))
        .route("/api/lora/export", get(get_lora_export))
        .route("/ws", get(ws_handler))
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

async fn get_status(State(engine): State<Arc<BrainEngine>>) -> Json<DashboardSnapshot> {
    Json(engine.snapshot())
}

async fn post_command(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<CommandApiRequest>,
) -> Json<CommandResponse> {
    let sender = req.sender.unwrap_or_else(|| "Player".to_string());
    let dim = req.dimension.unwrap_or_else(|| "minecraft:overworld".to_string());
    Json(
        engine
            .process_command(&sender, &req.text, req.sender_pos, &dim)
            .await,
    )
}

async fn post_camera_focus(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<CameraFocusRequest>,
) -> Json<serde_json::Value> {
    let cam_type = req.camera_type.unwrap_or_else(|| "FIRST_PERSON".to_string());
    Json(engine.focus_camera_on(&req.bot_name, &cam_type).await)
}

async fn post_camera_clear(State(engine): State<Arc<BrainEngine>>) -> Json<serde_json::Value> {
    Json(engine.clear_camera_focus().await)
}

async fn get_world_map(
    State(engine): State<Arc<BrainEngine>>,
    Query(q): Query<WorldMapQuery>,
) -> Json<Vec<myriad_nav::MapCellSample>> {
    let dim = q.dimension.unwrap_or_else(|| "minecraft:overworld".into());
    let radius = q.radius.unwrap_or(32).clamp(8, 64);
    let (cx, cz, ref_y) = if q.cx.is_some() && q.cz.is_some() {
        (q.cx.unwrap_or(0), q.cz.unwrap_or(0), q.ref_y.unwrap_or(68))
    } else if let Some(pl) = engine.player_positions.iter().find(|p| p.dimension == dim) {
        (
            pl.pos.x.floor() as i32,
            pl.pos.z.floor() as i32,
            pl.pos.y.floor() as i32,
        )
    } else if let Some(b) = engine.bots.iter().find(|b| b.dimension == dim) {
        (
            b.pos.x.floor() as i32,
            b.pos.z.floor() as i32,
            b.pos.y.floor() as i32,
        )
    } else {
        (0, 0, 68)
    };
    Json(engine.world.sample_surface_grid(&dim, cx, cz, ref_y, radius))
}

async fn get_ai_config(State(engine): State<Arc<BrainEngine>>) -> Json<AiConfigPublicView> {
    Json(engine.public_ai_config())
}

async fn post_ai_config(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<AiConfigUpdateRequest>,
) -> Json<AiConfigPublicView> {
    {
        let mut cfg = engine.community_config.write();
        if let Some(ref b) = req.backend {
            cfg.backend = b.trim().to_ascii_lowercase();
        }
        if let Some(ref u) = req.base_url {
            cfg.base_url = u.trim().trim_end_matches('/').to_string();
        }
        if let Some(ref m) = req.model {
            cfg.model = m.trim().to_string();
        }
        if let Some(ref k) = req.api_key {
            cfg.api_key = k.trim().to_string();
        }
        if let Some(auto) = req.autonomy_enabled {
            cfg.autonomy_enabled = auto;
        }
        if let Some(ref c) = req.chatter_mode {
            cfg.chatter_mode = c.trim().to_ascii_lowercase();
        }
    }

    let cfg_snapshot = engine.community_config.read().clone();
    let sidecar = engine.llm_sidecar.read().clone();
    if let Some(client) = sidecar {
        let _ = client
            .sync_config(
                &cfg_snapshot.backend,
                &cfg_snapshot.base_url,
                &cfg_snapshot.model,
                req.api_key.as_deref(),
                &cfg_snapshot.chatter_mode,
                cfg_snapshot.autonomy_enabled,
            )
            .await;
    }

    let _ = engine.events_tx.send("ai_config".to_string());
    Json(engine.public_ai_config())
}

async fn post_ai_test(State(engine): State<Arc<BrainEngine>>) -> Json<serde_json::Value> {
    let t0 = std::time::Instant::now();
    let cfg = engine.community_config.read().clone();
    let has_sidecar = engine.llm_sidecar.read().is_some();
    let resp = engine
        .query_procedural_ai("DashboardPlayer", "hey team, quick status check!", None)
        .await;
    let ms = t0.elapsed().as_millis() as u64;
    match resp {
        Some(r) => Json(serde_json::json!({
            "ok": true,
            "latency_ms": ms,
            "provider": r.provider_used,
            "speaking_bot": r.speaking_bot,
            "sample_reply": r.reply,
        })),
        None if (cfg.backend == "ollama" || cfg.backend == "openai_compat") && !has_sidecar => Json(serde_json::json!({
            "ok": false,
            "latency_ms": ms,
            "provider": format!("{}:{}", cfg.backend, cfg.model),
            "speaking_bot": "Myriad",
            "sample_reply": format!(
                "Could not reach {} model '{}' at {} — check server/key or switch to local_procedural.",
                cfg.backend, cfg.model, cfg.base_url
            ),
        })),
        None => Json(serde_json::json!({
            "ok": true,
            "latency_ms": ms,
            "provider": "built_in_rust_procedural",
            "speaking_bot": "Kyro",
            "sample_reply": "Offline procedural planner active and ready.",
        })),
    }
}

async fn post_bot_role(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
    Json(profile): Json<BotRoleProfile>,
) -> StatusCode {
    if engine.update_bot_role(&name, profile) {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    }
}

async fn post_bot_control(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
    Json(req): Json<ControlBotRequest>,
) -> StatusCode {
    if engine.bots.contains_key(&name) {
        engine.set_bot_paused(&name, req.paused);
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    }
}

async fn post_bot_action(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
    Json(req): Json<BotActionRequest>,
) -> Response {
    let payload = if req.payload.is_null() {
        serde_json::json!({})
    } else {
        req.payload
    };
    let wait_ms = req.wait_ms.unwrap_or(2500).min(15000);
    match engine
        .send_universal_command(&name, &req.action_kind, payload, wait_ms)
        .await
    {
        Ok(val) => (StatusCode::OK, Json(val)).into_response(),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn get_bot_state(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
) -> Json<UniversalBotStateSnapshot> {
    let canonical = engine.resolve_bot_name(&name).unwrap_or(name);
    Json(
        engine
            .universal_states
            .get(&canonical)
            .map(|s| s.clone())
            .unwrap_or_default(),
    )
}

async fn get_bot_frame(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
    Query(fq): Query<FrameQuery>,
) -> Response {
    let canonical = engine.resolve_bot_name(&name).unwrap_or(name);
    if fq.focus == Some(1) {
        let cam_type = fq.camera_type.unwrap_or_else(|| "FIRST_PERSON".to_string());
        let eng_clone = Arc::clone(&engine);
        let canon_clone = canonical.clone();
        tokio::spawn(async move {
            let _ = eng_clone.focus_camera_on(&canon_clone, &cam_type).await;
        });
    }

    let now = BrainEngine::now_ms();
    if let Some(frame) = engine.video_frames.get(&canonical) {
        if now.saturating_sub(frame.timestamp_ms) <= 15_000 {
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, frame.mime.as_str())
                .header("X-Myriad-Camera-Source", "opengl_3d")
                .header(header::CACHE_CONTROL, "no-store, max-age=0")
                .body(Body::from(frame.bytes.clone()))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    }
    if let Some(bot) = engine.bots.get(&canonical) {
        let mut entities: Vec<(String, Vec3d)> = engine
            .bots
            .iter()
            .filter(|b| b.dimension == bot.dimension && b.bot_name != bot.bot_name)
            .map(|b| (b.bot_name.clone(), b.pos))
            .collect();
        for p in engine.player_positions.iter() {
            if p.dimension == bot.dimension && !entities.iter().any(|(n, _)| n == &p.name) {
                entities.push((p.name.clone(), p.pos));
            }
        }
        let is_day = engine.world_env.read().is_day;
        let svg = crate::viewport::render_synthetic_bot_svg_with_env(&bot, &engine.world, &entities, is_day);
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")
            .header("X-Myriad-Camera-Source", "voxel_pov")
            .header(header::CACHE_CONTROL, "no-store, max-age=0")
            .body(Body::from(svg))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }
    StatusCode::NOT_FOUND.into_response()
}

async fn get_bot_mjpeg_stream(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
) -> Response {
    let canonical = engine.resolve_bot_name(&name).unwrap_or(name);
    let body_stream = stream::unfold((engine, canonical, 0u64), |(engine, canonical, mut last_ts)| async move {
        for _ in 0..120 {
            let next_part: Option<Vec<u8>> = {
                if let Some(frame) = engine.video_frames.get(&canonical) {
                    if frame.timestamp_ms != last_ts || last_ts == 0 {
                        last_ts = frame.timestamp_ms.max(1);
                        let mut part = format!(
                            "--myriadframe\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n",
                            frame.mime,
                            frame.bytes.len()
                        )
                        .into_bytes();
                        part.extend_from_slice(&frame.bytes);
                        part.extend_from_slice(b"\r\n");
                        Some(part)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(part) = next_part {
                return Some((Ok::<Vec<u8>, Infallible>(part), (engine, canonical, last_ts)));
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        Some((Ok::<Vec<u8>, Infallible>(Vec::new()), (engine, canonical, last_ts)))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "multipart/x-mixed-replace; boundary=myriadframe")
        .header(header::CACHE_CONTROL, "no-store, max-age=0")
        .body(Body::from_stream(body_stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn get_lan_worlds(State(engine): State<Arc<BrainEngine>>) -> Json<Vec<LanWorldEntry>> {
    Json(engine.spawner.list_lan_worlds(BrainEngine::now_ms()))
}

async fn post_spawn_protocol_bot(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<SpawnProtocolBotRequest>,
) -> Response {
    let brain_addr = engine.wire_addr_advertised.read().clone();
    match engine.spawner.spawn_protocol_bot(
        req.bot_name,
        req.role,
        req.mc_addr,
        req.mc_version,
        brain_addr,
        req.access_token,
    ) {
        Ok(handle) => (StatusCode::OK, Json(handle)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn post_disconnect_bot(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
) -> Json<serde_json::Value> {
    let canonical = engine.resolve_bot_name(&name).unwrap_or(name);
    let stopped = engine.spawner.stop_bot(&canonical);
    let _ = engine
        .send_universal_command(&canonical, "session.disconnect", serde_json::json!({}), 250)
        .await;
    engine.unregister_bot(&canonical);
    engine.bots.remove(&canonical);
    engine.video_frames.remove(&canonical);
    Json(serde_json::json!({
        "ok": true,
        "bot_name": canonical,
        "stopped_protocol": stopped,
    }))
}

#[derive(Debug, Deserialize)]
struct StorageQuery {
    q: Option<String>,
}

async fn get_storage(
    State(engine): State<Arc<BrainEngine>>,
    Query(query): Query<StorageQuery>,
) -> Json<Vec<crate::memory::StorageEntryRecord>> {
    Json(
        engine
            .memory
            .search_storage(query.q.as_deref().unwrap_or(""))
            .unwrap_or_default(),
    )
}

async fn get_strategies(
    State(engine): State<Arc<BrainEngine>>,
    Query(query): Query<StrategyQuery>,
) -> Json<Vec<RankedStrategy>> {
    let state = engine.modpack_state.read().clone();
    Json(StrategyEvaluator::evaluate(
        &query.item,
        query.qty.unwrap_or(128),
        &state,
    ))
}

async fn post_stock(
    State(engine): State<Arc<BrainEngine>>,
    Json(rule): Json<StockRuleRecord>,
) -> StatusCode {
    if engine.memory.upsert_stock_rule(&rule).is_ok() {
        let _ = engine.events_tx.send("stocks".into());
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

async fn post_zone(
    State(engine): State<Arc<BrainEngine>>,
    Json(zone): Json<ZoneRecord>,
) -> StatusCode {
    if zone.kind == "protected" {
        engine.world.add_protected_zone(ProtectedZone {
            name: zone.name.clone(),
            dim: zone.dimension.clone(),
            min: zone.min,
            max: zone.max,
        });
    }
    if engine.memory.upsert_zone(&zone).is_ok() {
        engine.push_hud_updates();
        let _ = engine.events_tx.send("zones".into());
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

#[derive(Debug, Serialize)]
struct SchematicUploadResponse {
    name: String,
    step_count: usize,
}

async fn post_schematic(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<SchematicUploadRequest>,
) -> Result<Json<SchematicUploadResponse>, StatusCode> {
    let bp: Blueprint3D = if req.format == "json" {
        serde_json::from_str(&req.content).map_err(|_| StatusCode::BAD_REQUEST)?
    } else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let steps = plan_blueprint_build(&bp, req.origin);
    engine.push_chat(
        "Myriad",
        &format!("Loaded schematic '{}' ({} ordered build steps).", bp.name, steps.len()),
        "alert",
    );
    Ok(Json(SchematicUploadResponse {
        name: bp.name,
        step_count: steps.len(),
    }))
}

async fn get_map_snapshot(
    State(engine): State<Arc<BrainEngine>>,
) -> Json<Vec<myriad_nav::MapCellSample>> {
    Json(
        engine
            .world
            .sample_top_surface("minecraft:overworld", -32, 32, -32, 32),
    )
}

async fn post_sync_trigger(
    State(engine): State<Arc<BrainEngine>>,
) -> Result<Json<myriad_sync::SyncReport>, StatusCode> {
    if let Ok(folder_id) = std::env::var("MYRIAD_GDRIVE_FOLDER_ID") {
        let trimmed = folder_id.trim();
        if !trimmed.is_empty() {
            let oauth = GoogleOAuthConfig {
                client_id: std::env::var("GOOGLE_CLIENT_ID").unwrap_or_default(),
                client_secret: std::env::var("GOOGLE_CLIENT_SECRET").unwrap_or_default(),
                refresh_token: std::env::var("GOOGLE_REFRESH_TOKEN").unwrap_or_default(),
                access_token: std::env::var("GOOGLE_ACCESS_TOKEN").ok(),
                ..Default::default()
            };
            let backend = GoogleDriveV3Backend::new(OAuthTokenManager::new(oauth), trimmed);
            let report = SyncCoordinator::sync_now(&engine.sync_root, "brain-host", &backend)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            return Ok(Json(report));
        }
    }

    let mirror_dir = engine.sync_root.join("_cloud_mirror");
    let backend = DirectoryMirrorBackend::new(mirror_dir);
    let report = SyncCoordinator::sync_now(&engine.sync_root, "brain-host", &backend)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(report))
}

async fn get_lora_export(
    State(engine): State<Arc<BrainEngine>>,
) -> Json<Vec<crate::memory::NluTraceRecord>> {
    Json(engine.memory.export_nlu_traces().unwrap_or_default())
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(engine): State<Arc<BrainEngine>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, engine))
}

async fn handle_ws(mut socket: WebSocket, engine: Arc<BrainEngine>) {
    let mut rx = engine.events_tx.subscribe();
    if let Ok(initial) = serde_json::to_string(&engine.snapshot()) {
        if socket.send(Message::Text(initial.into())).await.is_err() {
            return;
        }
    }
    loop {
        tokio::select! {
            Ok(ev_tag) = rx.recv() => {
                if ev_tag.starts_with("frame:") {
                    continue;
                }
                if let Ok(snap) = serde_json::to_string(&engine.snapshot()) {
                    if socket.send(Message::Text(snap.into())).await.is_err() {
                        break;
                    }
                }
            }
            Some(msg) = socket.recv() => {
                if msg.is_err() {
                    break;
                }
            }
        }
    }
}

async fn post_resolve_approval(
    State(engine): State<Arc<BrainEngine>>,
    Path(id): Path<String>,
    Json(req): Json<ResolveApprovalRequest>,
) -> Response {
    let actor = req.actor.unwrap_or_else(|| "DashboardPlayer".to_string());
    match engine.resolve_approval(&id, req.approved, &actor) {
        Ok(msg) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "ok": true,
                "approval_id": id,
                "approved": req.approved,
                "message": msg
            })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn post_voice_transcribe(
    State(engine): State<Arc<BrainEngine>>,
    body: Bytes,
) -> Response {
    let mut audio_bytes = body.to_vec();
    let mut filename = "voice.webm".to_string();
    let mut hint: Option<String> = None;
    let mut dispatch = false;

    if body.first().copied() == Some(b'{') {
        if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&body) {
            if let Some(f) = val.get("filename").and_then(|v| v.as_str()) {
                filename = f.to_string();
            }
            if let Some(h) = val.get("transcript_hint").and_then(|v| v.as_str()) {
                hint = Some(h.to_string());
            }
            dispatch = val.get("dispatch").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(b64) = val.get("audio_base64").and_then(|v| v.as_str()) {
                let cleaned = b64.split(',').last().unwrap_or(b64);
                audio_bytes = decode_base64_simple(cleaned);
            }
        }
    }

    let sidecar = engine.llm_sidecar.read().clone();
    if let Some(client) = sidecar {
        if let Ok(stt) = client.transcribe_voice(audio_bytes.clone(), &filename).await {
            if dispatch && !stt.transcript.trim().is_empty() {
                let _ = engine
                    .process_command("VoicePlayer", &stt.transcript, None, "minecraft:overworld")
                    .await;
            }
            return (
                StatusCode::OK,
                Json(serde_json::json!({
                    "ok": true,
                    "transcript": stt.transcript,
                    "engine": stt.engine,
                })),
            )
                .into_response();
        }
    }

    let fallback_text = hint.unwrap_or_else(|| {
        if audio_bytes.is_empty() {
            String::new()
        } else {
            "status".to_string()
        }
    });
    if dispatch && !fallback_text.is_empty() {
        let _ = engine
            .process_command("VoicePlayer", &fallback_text, None, "minecraft:overworld")
            .await;
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "ok": true,
            "transcript": fallback_text,
            "engine": "brain_fallback",
            "sidecar_configured": engine.llm_sidecar.read().is_some(),
        })),
    )
        .into_response()
}

async fn post_inbound_integration(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<InboundIntegrationRequest>,
) -> Json<CommandResponse> {
    let channel = req.channel.unwrap_or_else(|| "discord".into());
    let sender = format!("{}:{}", channel, req.sender.unwrap_or_else(|| "User".into()));
    Json(
        engine
            .process_command(&sender, &req.text, None, "minecraft:overworld")
            .await,
    )
}

#[derive(Debug, Deserialize)]
struct ModpackQuery {
    q: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ModpackPlanQuery {
    item: String,
    qty: Option<u32>,
}

async fn get_learning(
    State(engine): State<Arc<BrainEngine>>,
) -> Json<crate::learning::LearningSnapshot> {
    Json(engine.learning_snapshot())
}

async fn get_modpack(
    State(engine): State<Arc<BrainEngine>>,
    Query(query): Query<ModpackQuery>,
) -> Json<serde_json::Value> {
    Json(engine.modpack_overview(query.q.as_deref()))
}

async fn get_modpack_plan(
    State(engine): State<Arc<BrainEngine>>,
    Query(query): Query<ModpackPlanQuery>,
) -> Json<crate::modpack::recipe_graph::CraftPlan> {
    Json(engine.plan_modpack_craft(&query.item, query.qty.unwrap_or(1).clamp(1, 512)))
}

fn decode_base64_simple(input: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut val = 0u32;
    let mut bits = -8i32;
    for &b in input.as_bytes() {
        let d = match b {
            b'A'..=b'Z' => (b - b'A') as i32,
            b'a'..=b'z' => (b - b'a' + 26) as i32,
            b'0'..=b'9' => (b - b'0' + 52) as i32,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        val = (val << 6) | (d as u32);
        bits += 6;
        if bits >= 0 {
            out.push(((val >> bits) & 0xFF) as u8);
            bits -= 8;
        }
    }
    out
}
