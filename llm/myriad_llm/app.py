from __future__ import annotations

from fastapi import FastAPI, File, UploadFile
from .lora_pipeline import export_lora_dataset
from .modpack_reader import extract_modpack_guide
from .providers import select_configured_provider
from .schemas import (
    GuideExtractRequest,
    GuideExtractResponse,
    IntentFallbackRequest,
    IntentFallbackResponse,
    LoraExportRequest,
    LoraExportResponse,
    VoiceTranscribeResponse,
)
from .voice_stt import transcribe_audio_bytes

app = FastAPI(title="Myriad Optional LLM Sidecar", version="0.1.0")


@app.get("/health")
def health() -> dict[str, str]:
    provider = select_configured_provider()
    return {"status": "ok", "provider": provider.name}


@app.post("/v1/intent-fallback", response_model=IntentFallbackResponse)
def intent_fallback(req: IntentFallbackRequest) -> IntentFallbackResponse:
    provider = select_configured_provider()
    return provider.classify_intent(req)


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
