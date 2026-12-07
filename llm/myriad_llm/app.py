from __future__ import annotations

from fastapi import FastAPI, File, UploadFile
from .lora_pipeline import export_lora_dataset
from .modpack_reader import extract_modpack_guide
from .providers import (
    RuleAugmentedLocalFallback,
    get_runtime_config,
    select_configured_provider,
    update_runtime_config,
)
from .schemas import (
    AiConfigState,
    AiConfigUpdate,
    GuideExtractRequest,
    GuideExtractResponse,
    IntentFallbackRequest,
    IntentFallbackResponse,
    LoraExportRequest,
    LoraExportResponse,
    PlanAndReplyRequest,
    PlanAndReplyResponse,
    VoiceTranscribeResponse,
)
from .voice_stt import transcribe_audio_bytes

app = FastAPI(title="Myriad AI & Procedural Sidecar", version="0.2.0")


@app.get("/health")
def health() -> dict[str, str]:
    provider = select_configured_provider()
    return {"status": "ok", "provider": provider.name}


@app.get("/v1/config", response_model=AiConfigState)
def get_config() -> AiConfigState:
    return get_runtime_config()


@app.post("/v1/config", response_model=AiConfigState)
def set_config(patch: AiConfigUpdate) -> AiConfigState:
    return update_runtime_config(patch)


@app.post("/v1/intent-fallback", response_model=IntentFallbackResponse)
def intent_fallback(req: IntentFallbackRequest) -> IntentFallbackResponse:
    provider = select_configured_provider()
    try:
        return provider.classify_intent(req)
    except Exception:
        return RuleAugmentedLocalFallback().classify_intent(req)


@app.post("/v1/plan-and-reply", response_model=PlanAndReplyResponse)
def plan_and_reply(req: PlanAndReplyRequest) -> PlanAndReplyResponse:
    provider = select_configured_provider()
    try:
        return provider.plan_and_reply(req)
    except Exception:
        return RuleAugmentedLocalFallback().plan_and_reply(req)


@app.post("/v1/extract-modpack-guide", response_model=GuideExtractResponse)
def api_extract_guide(req: GuideExtractRequest) -> GuideExtractResponse:
    return extract_modpack_guide(req.source_path, req.kind)


@app.post("/v1/voice/transcribe", response_model=VoiceTranscribeResponse)
async def api_transcribe(file: UploadFile = File(...)) -> VoiceTranscribeResponse:
    raw = await file.read()
    return transcribe_audio_bytes(raw, file.filename or "audio.wav")


@app.post("/v1/training/export-lora", response_model=LoraExportResponse)
def api_export_lora(req: LoraExportRequest) -> LoraExportResponse:
    return export_lora_dataset(req.traces, req.output_dir, req.base_model)
