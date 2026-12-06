from pydantic import BaseModel, Field


class IntentFallbackRequest(BaseModel):
    text: str
    available_bots: list[str] = Field(default_factory=list)
    sample_items: list[str] = Field(default_factory=list)


class IntentFallbackResponse(BaseModel):
    intent_type: str
    target_bot: str | None = None
    item: str | None = None
    qty: int | None = None
    explanation: str
    provider_used: str


class GuideExtractRequest(BaseModel):
    source_path: str
    kind: str = "auto"  # "auto" | "patchouli" | "ftbquests"


class ExtractedModpackHint(BaseModel):
    title: str
    category: str
    machine_hints: list[str] = Field(default_factory=list)
    item_refs: list[str] = Field(default_factory=list)
    summary: str


class GuideExtractResponse(BaseModel):
    hints: list[ExtractedModpackHint]
    quest_count: int = 0


class VoiceTranscribeResponse(BaseModel):
    transcript: str
    language: str = "en"
    backend: str


class LoraExportRequest(BaseModel):
    traces: list[dict]
    output_dir: str
    base_model: str = "Qwen/Qwen2.5-1.5B-Instruct"


class LoraExportResponse(BaseModel):
    train_jsonl_path: str
    val_jsonl_path: str
    axolotl_config_path: str
    total_examples: int
