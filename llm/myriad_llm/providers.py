from __future__ import annotations

import json
import os
import urllib.request
from abc import ABC, abstractmethod
from .schemas import IntentFallbackRequest, IntentFallbackResponse


class LLMProvider(ABC):
    name: str = "base"

    @abstractmethod
    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        raise NotImplementedError


class RuleAugmentedLocalFallback(LLMProvider):
    """Zero-network deterministic fallback when no Ollama / vLLM / Cloud API key is configured."""

    name = "rule_local_fallback"

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        low = req.text.lower()
        target_bot = next((b for b in req.available_bots if b.lower() in low), None)
        if any(k in low for k in ("bag", "pockets", "full", "take", "drop", "haul", "overflow")):
            return IntentFallbackResponse(
                intent_type="CollectPlayerLoot",
                target_bot=target_bot,
                explanation="Matched player inventory offload request.",
                provider_used=self.name,
            )
        if any(k in low for k in ("strategy", "method", "best way", "faster", "alternative")):
            return IntentFallbackResponse(
                intent_type="CompareStrategies",
                target_bot=target_bot,
                item=req.sample_items[0] if req.sample_items else "minecraft:iron_ingot",
                explanation="Matched multi-strategy comparison request.",
                provider_used=self.name,
            )
        if any(k in low for k in ("organize", "tidy", "clean up", "chest", "drawer")):
            return IntentFallbackResponse(
                intent_type="SortStorage",
                target_bot=target_bot,
                explanation="Matched storage organization request.",
                provider_used=self.name,
            )
        return IntentFallbackResponse(
            intent_type="CraftItem",
            target_bot=target_bot,
            item=req.sample_items[0] if req.sample_items else None,
            qty=1,
            explanation="Defaulted ambiguous phrasing to crafting/assistant lookup.",
            provider_used=self.name,
        )


class OllamaProvider(LLMProvider):
    def __init__(self, endpoint: str = "http://127.0.0.1:11434", model: str = "qwen2.5:3b"):
        self.endpoint = endpoint.rstrip("/")
        self.model = model
        self.name = f"ollama:{model}"

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        prompt = (
            "Return JSON with keys intent_type (CollectPlayerLoot|BringItems|SortStorage|"
            "CompareStrategies|CraftItem), target_bot, item, qty, explanation for: "
            + req.text
        )
        body = json.dumps({"model": self.model, "prompt": prompt, "stream": False, "format": "json"}).encode("utf-8")
        request = urllib.request.Request(
            f"{self.endpoint}/api/generate",
            data=body,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(request, timeout=5) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        parsed = json.loads(data.get("response", "{}"))
        return IntentFallbackResponse(
            intent_type=parsed.get("intent_type", "CraftItem"),
            target_bot=parsed.get("target_bot"),
            item=parsed.get("item"),
            qty=parsed.get("qty"),
            explanation=parsed.get("explanation", "Ollama classification"),
            provider_used=self.name,
        )


class OpenAICompatProvider(LLMProvider):
    """Supports llama.cpp server, vLLM, OpenAI, or Gemini OpenAI-compatible endpoints."""

    def __init__(self, base_url: str, model: str, api_key: str = ""):
        self.base_url = base_url.rstrip("/")
        self.model = model
        self.api_key = api_key
        self.name = f"openai_compat:{model}"

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        headers = {"Content-Type": "application/json"}
        if self.api_key:
            headers["Authorization"] = f"Bearer {self.api_key}"
        payload = {
            "model": self.model,
            "response_format": {"type": "json_object"},
            "messages": [
                {
                    "role": "system",
                    "content": "Map Minecraft bot instruction to JSON {intent_type,target_bot,item,qty,explanation}.",
                },
                {"role": "user", "content": req.text},
            ],
        }
        request = urllib.request.Request(
            f"{self.base_url}/v1/chat/completions",
            data=json.dumps(payload).encode("utf-8"),
            headers=headers,
            method="POST",
        )
        with urllib.request.urlopen(request, timeout=8) as resp:
            raw = json.loads(resp.read().decode("utf-8"))
        content = raw["choices"][0]["message"]["content"]
        parsed = json.loads(content)
        return IntentFallbackResponse(
            intent_type=parsed.get("intent_type", "CraftItem"),
            target_bot=parsed.get("target_bot"),
            item=parsed.get("item"),
            qty=parsed.get("qty"),
            explanation=parsed.get("explanation", "OpenAI-compat classification"),
            provider_used=self.name,
        )


def select_configured_provider() -> LLMProvider:
    backend = os.environ.get("MYRIAD_LLM_BACKEND", "auto").lower()
    if backend == "ollama":
        return OllamaProvider(
            os.environ.get("OLLAMA_URL", "http://127.0.0.1:11434"),
            os.environ.get("OLLAMA_MODEL", "qwen2.5:3b"),
        )
    if backend == "openai" and os.environ.get("MYRIAD_LLM_BASE_URL"):
        return OpenAICompatProvider(
            os.environ["MYRIAD_LLM_BASE_URL"],
            os.environ.get("MYRIAD_LLM_MODEL", "gpt-4o-mini"),
            os.environ.get("MYRIAD_LLM_API_KEY", ""),
        )
    return RuleAugmentedLocalFallback()
