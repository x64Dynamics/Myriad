use super::{
    AiConfigUpdateRequest, CommandApiRequest, InboundIntegrationRequest, ResolveApprovalRequest,
    SchematicUploadRequest, StrategyQuery, WorldMapQuery,
};
use crate::community::AiConfigPublicView;
use crate::domains::redstone::{plan_blueprint_build, Blueprint3D};
use crate::engine::{BrainEngine, CommandResponse, DashboardSnapshot};
use crate::memory::{StockRuleRecord, ZoneRecord};
use crate::modpack::strategy::{RankedStrategy, StrategyEvaluator};
use crate::neural::NeuralSnapshot;
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use myriad_nav::ProtectedZone;
use myriad_sync::{
    DirectoryMirrorBackend, GoogleDriveV3Backend, GoogleOAuthConfig, OAuthTokenManager,
    SyncCoordinator,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub async fn get_status(State(engine): State<Arc<BrainEngine>>) -> Json<DashboardSnapshot> {
    Json(engine.snapshot())
}

pub async fn post_command(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<CommandApiRequest>,
) -> Json<CommandResponse> {
    let sender = req.sender.unwrap_or_else(|| "Player".to_string());
    let dim = req.dimension.unwrap_or_else(|| "minecraft:overworld".to_string());
    Json(engine.process_command(&sender, &req.text, req.sender_pos, &dim).await)
}

pub async fn get_world_map(
    State(engine): State<Arc<BrainEngine>>,
    Query(q): Query<WorldMapQuery>,
) -> Json<Vec<myriad_nav::MapCellSample>> {
    let dim = q.dimension.unwrap_or_else(|| "minecraft:overworld".into());
    let radius = q.radius.unwrap_or(32).clamp(8, 64);
    let (cx, cz, ref_y) = if q.cx.is_some() && q.cz.is_some() {
        (q.cx.unwrap_or(0), q.cz.unwrap_or(0), q.ref_y.unwrap_or(68))
    } else if let Some(pl) = engine.player_positions.iter().find(|p| p.dimension == dim) {
        (pl.pos.x.floor() as i32, pl.pos.z.floor() as i32, pl.pos.y.floor() as i32)
    } else if let Some(b) = engine.bots.iter().find(|b| b.dimension == dim) {
        (b.pos.x.floor() as i32, b.pos.z.floor() as i32, b.pos.y.floor() as i32)
    } else {
        (0, 0, 68)
    };
    Json(engine.world.sample_surface_grid(&dim, cx, cz, ref_y, radius))
}

pub async fn get_ai_config(State(engine): State<Arc<BrainEngine>>) -> Json<AiConfigPublicView> {
    Json(engine.public_ai_config())
}

pub async fn post_ai_config(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<AiConfigUpdateRequest>,
) -> Json<AiConfigPublicView> {
    {
        let mut cfg = engine.community_config.write();
        if let Some(ref b) = req.backend { cfg.backend = b.trim().to_ascii_lowercase(); }
        if let Some(ref u) = req.base_url { cfg.base_url = u.trim().trim_end_matches('/').to_string(); }
        if let Some(ref m) = req.model { cfg.model = m.trim().to_string(); }
        if let Some(ref k) = req.api_key { cfg.api_key = k.trim().to_string(); }
        if let Some(auto) = req.autonomy_enabled { cfg.autonomy_enabled = auto; }
        if let Some(ref c) = req.chatter_mode { cfg.chatter_mode = c.trim().to_ascii_lowercase(); }
    }
    let cfg_snapshot = engine.community_config.read().clone();
    let sidecar = engine.llm_sidecar.read().clone();
    if let Some(client) = sidecar {
        let _ = client.sync_config(
            &cfg_snapshot.backend, &cfg_snapshot.base_url, &cfg_snapshot.model,
            req.api_key.as_deref(), &cfg_snapshot.chatter_mode, cfg_snapshot.autonomy_enabled,
        ).await;
    }
    let _ = engine.events_tx.send("ai_config".to_string());
    Json(engine.public_ai_config())
}

pub async fn post_ai_test(State(engine): State<Arc<BrainEngine>>) -> Json<serde_json::Value> {
    let t0 = std::time::Instant::now();
    let cfg = engine.community_config.read().clone();
    let has_sidecar = engine.llm_sidecar.read().is_some();
    let resp = engine.query_procedural_ai("DashboardPlayer", "hey team, quick status check!", None).await;
    let ms = t0.elapsed().as_millis() as u64;
    match resp {
        Some(r) => Json(serde_json::json!({
            "ok": true, "latency_ms": ms, "provider": r.provider_used,
            "speaking_bot": r.speaking_bot, "sample_reply": r.reply,
        })),
        None if (cfg.backend == "ollama" || cfg.backend == "openai_compat") && !has_sidecar => Json(serde_json::json!({
            "ok": false, "latency_ms": ms, "provider": format!("{}:{}", cfg.backend, cfg.model),
            "speaking_bot": "Myriad",
            "sample_reply": format!("Could not reach {} model '{}' at {} - check server/key or switch to local_procedural.", cfg.backend, cfg.model, cfg.base_url),
        })),
        None => Json(serde_json::json!({
            "ok": true, "latency_ms": ms, "provider": "built_in_rust_procedural",
            "speaking_bot": "Kyro", "sample_reply": "Offline procedural planner active and ready.",
        })),
    }
}

#[derive(Debug, Deserialize)]
pub struct StorageQuery {
    q: Option<String>,
}

pub async fn get_storage(
    State(engine): State<Arc<BrainEngine>>,
    Query(query): Query<StorageQuery>,
) -> Json<Vec<crate::memory::StorageEntryRecord>> {
    Json(engine.memory.search_storage(query.q.as_deref().unwrap_or("")).unwrap_or_default())
}

pub async fn get_strategies(
    State(engine): State<Arc<BrainEngine>>,
    Query(query): Query<StrategyQuery>,
) -> Json<Vec<RankedStrategy>> {
    let state = engine.modpack_state.read().clone();
    Json(StrategyEvaluator::evaluate(&query.item, query.qty.unwrap_or(128), &state))
}

pub async fn post_stock(State(engine): State<Arc<BrainEngine>>, Json(rule): Json<StockRuleRecord>) -> StatusCode {
    if engine.memory.upsert_stock_rule(&rule).is_ok() {
        let _ = engine.events_tx.send("stocks".into());
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

pub async fn post_zone(State(engine): State<Arc<BrainEngine>>, Json(zone): Json<ZoneRecord>) -> StatusCode {
    if zone.kind == "protected" {
        engine.world.add_protected_zone(ProtectedZone {
            name: zone.name.clone(), dim: zone.dimension.clone(), min: zone.min, max: zone.max,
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
pub struct SchematicUploadResponse {
    name: String,
    step_count: usize,
}

pub async fn post_schematic(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<SchematicUploadRequest>,
) -> Result<Json<SchematicUploadResponse>, StatusCode> {
    if req.format != "json" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let bp: Blueprint3D = serde_json::from_str(&req.content).map_err(|_| StatusCode::BAD_REQUEST)?;
    let steps = plan_blueprint_build(&bp, req.origin);
    engine.push_chat("Myriad", &format!("Loaded schematic '{}' ({} ordered build steps).", bp.name, steps.len()), "alert");
    Ok(Json(SchematicUploadResponse { name: bp.name, step_count: steps.len() }))
}

pub async fn get_map_snapshot(State(engine): State<Arc<BrainEngine>>) -> Json<Vec<myriad_nav::MapCellSample>> {
    Json(engine.world.sample_top_surface("minecraft:overworld", -32, 32, -32, 32))
}

pub async fn post_sync_trigger(State(engine): State<Arc<BrainEngine>>) -> Result<Json<myriad_sync::SyncReport>, StatusCode> {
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
            let report = SyncCoordinator::sync_now(&engine.sync_root, "brain-host", &backend).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            return Ok(Json(report));
        }
    }
    let backend = DirectoryMirrorBackend::new(engine.sync_root.join("_cloud_mirror"));
    let report = SyncCoordinator::sync_now(&engine.sync_root, "brain-host", &backend).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(report))
}

pub async fn get_lora_export(State(engine): State<Arc<BrainEngine>>) -> Json<Vec<crate::memory::NluTraceRecord>> {
    Json(engine.memory.export_nlu_traces().unwrap_or_default())
}

pub async fn ws_handler(ws: WebSocketUpgrade, State(engine): State<Arc<BrainEngine>>) -> impl IntoResponse {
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
                if ev_tag.starts_with("frame:") { continue; }
                if let Ok(snap) = serde_json::to_string(&engine.snapshot()) {
                    if socket.send(Message::Text(snap.into())).await.is_err() { break; }
                }
            }
            Some(msg) = socket.recv() => {
                if msg.is_err() { break; }
            }
        }
    }
}

pub async fn post_resolve_approval(
    State(engine): State<Arc<BrainEngine>>,
    Path(id): Path<String>,
    Json(req): Json<ResolveApprovalRequest>,
) -> Response {
    let actor = req.actor.unwrap_or_else(|| "DashboardPlayer".to_string());
    match engine.resolve_approval(&id, req.approved, &actor) {
        Ok(msg) => (StatusCode::OK, Json(serde_json::json!({
            "ok": true, "approval_id": id, "approved": req.approved, "message": msg
        }))).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(serde_json::json!({ "ok": false, "error": e.to_string() }))).into_response(),
    }
}

pub async fn post_voice_transcribe(State(engine): State<Arc<BrainEngine>>, body: Bytes) -> Response {
    let mut audio_bytes = body.to_vec();
    let mut filename = "voice.webm".to_string();
    let mut hint: Option<String> = None;
    let mut dispatch = false;
    if body.first().copied() == Some(b'{') {
        if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&body) {
            if let Some(f) = val.get("filename").and_then(|v| v.as_str()) { filename = f.to_string(); }
            if let Some(h) = val.get("transcript_hint").and_then(|v| v.as_str()) { hint = Some(h.to_string()); }
            dispatch = val.get("dispatch").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(b64) = val.get("audio_base64").and_then(|v| v.as_str()) {
                audio_bytes = decode_base64_simple(b64.split(',').last().unwrap_or(b64));
            }
        }
    }
    let sidecar = engine.llm_sidecar.read().clone();
    if let Some(client) = sidecar {
        if let Ok(stt) = client.transcribe_voice(audio_bytes.clone(), &filename).await {
            if dispatch && !stt.transcript.trim().is_empty() {
                let _ = engine.process_command("VoicePlayer", &stt.transcript, None, "minecraft:overworld").await;
            }
            return (StatusCode::OK, Json(serde_json::json!({ "ok": true, "transcript": stt.transcript, "engine": stt.engine }))).into_response();
        }
    }
    let fallback_text = hint.unwrap_or_else(|| if audio_bytes.is_empty() { String::new() } else { "status".to_string() });
    if dispatch && !fallback_text.is_empty() {
        let _ = engine.process_command("VoicePlayer", &fallback_text, None, "minecraft:overworld").await;
    }
    (StatusCode::OK, Json(serde_json::json!({
        "ok": true, "transcript": fallback_text, "engine": "brain_fallback",
        "sidecar_configured": engine.llm_sidecar.read().is_some(),
    }))).into_response()
}

pub async fn post_inbound_integration(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<InboundIntegrationRequest>,
) -> Json<CommandResponse> {
    let channel = req.channel.unwrap_or_else(|| "discord".into());
    let sender = format!("{}:{}", channel, req.sender.unwrap_or_else(|| "User".into()));
    Json(engine.process_command(&sender, &req.text, None, "minecraft:overworld").await)
}

#[derive(Debug, Deserialize)]
pub struct ModpackQuery {
    q: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ModpackPlanQuery {
    item: String,
    qty: Option<u32>,
}

pub async fn get_learning(State(engine): State<Arc<BrainEngine>>) -> Json<crate::learning::LearningSnapshot> {
    Json(engine.learning_snapshot())
}

pub async fn get_neural(State(engine): State<Arc<BrainEngine>>) -> Json<NeuralSnapshot> {
    Json(engine.neural.snapshot())
}

pub async fn get_modpack(State(engine): State<Arc<BrainEngine>>, Query(query): Query<ModpackQuery>) -> Json<serde_json::Value> {
    Json(engine.modpack_overview(query.q.as_deref()))
}

pub async fn get_modpack_plan(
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
