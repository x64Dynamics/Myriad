use crate::domains::redstone::{plan_blueprint_build, Blueprint3D};
use crate::engine::{BrainEngine, CommandResponse, DashboardSnapshot};
use crate::memory::{StockRuleRecord, ZoneRecord};
use crate::modpack::strategy::{RankedStrategy, StrategyEvaluator};
use crate::roles::BotRoleProfile;
use anyhow::Result;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use myriad_nav::ProtectedZone;
use myriad_sync::{DirectoryMirrorBackend, SyncCoordinator};
use myriad_wire::codec::{read_async_frame, write_async_frame};
use myriad_wire::{BlockPos, Vec3d, WireMessage};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

pub async fn run_wire_server(engine: Arc<BrainEngine>, bind_addr: &str) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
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

pub fn build_http_router(engine: Arc<BrainEngine>, dashboard_dist: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/api/status", get(get_status))
        .route("/api/command", post(post_command))
        .route("/api/bots/{name}/role", post(post_bot_role))
        .route("/api/bots/{name}/control", post(post_bot_control))
        .route("/api/storage", get(get_storage))
        .route("/api/strategies", get(get_strategies))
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
    Json(engine.process_command(&sender, &req.text, req.sender_pos, &dim).await)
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
) -> Json<Vec<myriad_nav::world_cache::MapCellSample>> {
    Json(
        engine
            .world
            .sample_top_surface("minecraft:overworld", -32, 32, -32, 32),
    )
}

async fn post_sync_trigger(
    State(engine): State<Arc<BrainEngine>>,
) -> Result<Json<myriad_sync::SyncReport>, StatusCode> {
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
            Ok(_) = rx.recv() => {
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
