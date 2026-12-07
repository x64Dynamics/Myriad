use super::{
    BotActionRequest, CameraFocusRequest, ControlBotRequest, FrameQuery, SpawnProtocolBotRequest,
};
use crate::engine::{BrainEngine, UniversalBotStateSnapshot};
use crate::roles::BotRoleProfile;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::stream;
use myriad_protocol_body::LanWorldEntry;
use myriad_wire::Vec3d;
use std::convert::Infallible;
use std::sync::Arc;

pub async fn post_camera_focus(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<CameraFocusRequest>,
) -> Json<serde_json::Value> {
    let cam_type = req.camera_type.unwrap_or_else(|| "FIRST_PERSON".to_string());
    Json(engine.focus_camera_on(&req.bot_name, &cam_type).await)
}

pub async fn post_camera_clear(State(engine): State<Arc<BrainEngine>>) -> Json<serde_json::Value> {
    Json(engine.clear_camera_focus().await)
}

pub async fn post_bot_role(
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

pub async fn post_bot_control(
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

pub async fn post_bot_action(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
    Json(req): Json<BotActionRequest>,
) -> Response {
    let payload = if req.payload.is_null() { serde_json::json!({}) } else { req.payload };
    let wait_ms = req.wait_ms.unwrap_or(2500).min(15000);
    match engine.send_universal_command(&name, &req.action_kind, payload, wait_ms).await {
        Ok(val) => (StatusCode::OK, Json(val)).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(serde_json::json!({ "error": e.to_string() }))).into_response(),
    }
}

pub async fn get_bot_state(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
) -> Json<UniversalBotStateSnapshot> {
    let canonical = engine.resolve_bot_name(&name).unwrap_or(name);
    Json(engine.universal_states.get(&canonical).map(|s| s.clone()).unwrap_or_default())
}

pub async fn get_bot_frame(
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

pub async fn get_bot_mjpeg_stream(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
) -> Response {
    let canonical = engine.resolve_bot_name(&name).unwrap_or(name);
    let body_stream = stream::unfold((engine, canonical, 0u64), |(engine, canonical, mut last_ts)| async move {
        for _ in 0..120 {
            let next_part: Option<Vec<u8>> = if let Some(frame) = engine.video_frames.get(&canonical) {
                if frame.timestamp_ms != last_ts || last_ts == 0 {
                    last_ts = frame.timestamp_ms.max(1);
                    let mut part = format!(
                        "--myriadframe\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n",
                        frame.mime, frame.bytes.len()
                    ).into_bytes();
                    part.extend_from_slice(&frame.bytes);
                    part.extend_from_slice(b"\r\n");
                    Some(part)
                } else {
                    None
                }
            } else {
                None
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

pub async fn get_lan_worlds(State(engine): State<Arc<BrainEngine>>) -> Json<Vec<LanWorldEntry>> {
    Json(engine.spawner.list_lan_worlds(BrainEngine::now_ms()))
}

pub async fn post_spawn_protocol_bot(
    State(engine): State<Arc<BrainEngine>>,
    Json(req): Json<SpawnProtocolBotRequest>,
) -> Response {
    let brain_addr = engine.wire_addr_advertised.read().clone();
    let bot_name = req.bot_name.clone();
    match engine.spawner.spawn_protocol_bot(
        req.bot_name, req.role, req.mc_addr, req.mc_version, brain_addr, req.access_token,
    ) {
        Ok(handle) => {
            engine.notify_coordinators_agent(&bot_name, true);
            (StatusCode::OK, Json(handle)).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ).into_response(),
    }
}

pub async fn post_disconnect_bot(
    State(engine): State<Arc<BrainEngine>>,
    Path(name): Path<String>,
) -> Json<serde_json::Value> {
    let canonical = engine.resolve_bot_name(&name).unwrap_or(name);
    let stopped = engine.spawner.stop_bot(&canonical);
    let _ = engine.send_universal_command(&canonical, "session.disconnect", serde_json::json!({}), 250).await;
    engine.unregister_bot(&canonical);
    engine.bots.remove(&canonical);
    engine.video_frames.remove(&canonical);
    Json(serde_json::json!({
        "ok": true,
        "bot_name": canonical,
        "stopped_protocol": stopped,
    }))
}
