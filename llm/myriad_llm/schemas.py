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


class ProceduralStep(BaseModel):
    action: str  # move_to | move_to_player | follow | guard | gather_block | craft | drop_to_player | attack_hostiles | explore | look_at | chat | stop
    target: str | None = None
    item: str | None = None
    qty: int | None = None
    x: float | None = None
    y: float | None = None
    z: float | None = None
    radius: int | None = None


class PlanAndReplyRequest(BaseModel):
    sender: str = "Player"
    message: str
    target_bot: str | None = None
    world_context: dict = Field(default_factory=dict)


class PlanAndReplyResponse(BaseModel):
    speaking_bot: str
    reply: str
    intent_type: str
    steps: list[ProceduralStep] = Field(default_factory=list)
    confidence: float = 0.9
    provider_used: str


class AiConfigState(BaseModel):
    backend: str = "local_procedural"  # local_procedural | ollama | openai_compat
    base_url: str = "http://127.0.0.1:11434"
    model: str = "qwen2.5:3b"
    api_key_configured: bool = False
    chatter_mode: str = "natural"  # off | natural | lively
    autonomy_enabled: bool = True


class AiConfigUpdate(BaseModel):
    backend: str | None = None
    base_url: str | None = None
    model: str | None = None
    api_key: str | None = None
    chatter_mode: str | None = None
    autonomy_enabled: bool | None = None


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
