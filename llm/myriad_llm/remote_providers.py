from __future__ import annotations

import json
import re
import urllib.request
from .schemas import (
    IntentFallbackRequest,
    IntentFallbackResponse,
    PlanAndReplyRequest,
    PlanAndReplyResponse,
    ProceduralStep,
)


def _extract_json_object(raw_text: str) -> str:
    cleaned = raw_text.strip()
    if cleaned.startswith("```"):
        cleaned = re.sub(r"^```(?:json)?\s*", "", cleaned, flags=re.IGNORECASE)
        cleaned = re.sub(r"\s*```$", "", cleaned).strip()
    start_idx = cleaned.find("{")
    end_idx = cleaned.rfind("}")
    if start_idx != -1 and end_idx != -1 and start_idx <= end_idx:
        return cleaned[start_idx : end_idx + 1]
    return cleaned


def _build_llm_system_prompt() -> str:
    return (
        "You are an autonomous AI companion living in a Minecraft survival community alongside the human player and fellow bots. "
        "Respond naturally, warmly, concisely, and never repeat previous replies or boilerplate. "
        "Respect each bot's persona, inventory, nearby_blocks, and recent_chat in world_context. "
        "Return ONLY valid JSON (no markdown fences) matching:\n"
        "{\n"
        '  "speaking_bot": "<name of responding bot>",\n'
        '  "reply": "<natural 1-2 sentence in-game chat message>",\n'
        '  "intent_type": "ChatConversation|ComeToPlayer|GoToCoords|FollowPlayer|GuardPlayer|MineResource|CraftItem|DropItems|ExploreArea|HuntHostiles|SortStorage|ProceduralPlan|StatusReport|StopTask",\n'
        '  "steps": [ {"action": "move_to|move_to_player|follow|guard|gather_block|craft|place_block|drop_to_player|attack_hostiles|explore|sort_storage|look_at|chat|stop", "target": optional str, "item": optional str, "qty": optional int, "x": optional float, "y": optional float, "z": optional float, "radius": optional int} ]\n'
        "}\n"
        "If the player is just chatting or asking a question, set steps=[] (or [look_at]) and reply like a helpful Minecraft friend!"
    )


class LLMProviderBase:
    name: str = "base"

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        raise NotImplementedError

    def plan_and_reply(self, req: PlanAndReplyRequest) -> PlanAndReplyResponse:
        raise NotImplementedError


class OllamaProvider(LLMProviderBase):
    def __init__(self, endpoint: str = "http://127.0.0.1:11434", model: str = "qwen2.5:3b"):
        self.endpoint = endpoint.rstrip("/")
        self.model = model
        self.name = f"ollama:{model}"

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        plan_resp = self.plan_and_reply(
            PlanAndReplyRequest(
                sender="Player",
                message=req.text,
                world_context={"bots": [{"name": b} for b in req.available_bots]},
            )
        )
        return IntentFallbackResponse(
            intent_type=plan_resp.intent_type,
            target_bot=plan_resp.speaking_bot,
            item=next((s.item for s in plan_resp.steps if s.item), None),
            qty=next((s.qty for s in plan_resp.steps if s.qty is not None), None),
            explanation=plan_resp.reply,
            provider_used=plan_resp.provider_used,
        )

    def plan_and_reply(self, req: PlanAndReplyRequest) -> PlanAndReplyResponse:
        prompt = (
            f"{_build_llm_system_prompt()}\n\n"
            f"World context JSON: {json.dumps(req.world_context)[:2800]}\n"
            f"Sender: {req.sender}\n"
            f"Preferred bot: {req.target_bot or 'any'}\n"
            f"Message: {req.message}"
        )
        payload_bytes = json.dumps({"model": self.model, "prompt": prompt, "stream": False, "format": "json"}).encode("utf-8")
        request = urllib.request.Request(
            f"{self.endpoint}/api/generate",
            data=payload_bytes,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(request, timeout=20) as resp:
            response_payload = json.loads(resp.read().decode("utf-8"))
        parsed = json.loads(_extract_json_object(response_payload.get("response", "{}")))
        raw_steps = parsed.get("steps") or []
        steps = [ProceduralStep(**s) for s in raw_steps if isinstance(s, dict) and s.get("action")]
        return PlanAndReplyResponse(
            speaking_bot=parsed.get("speaking_bot") or req.target_bot or "Kyro",
            reply=parsed.get("reply") or "On it!",
            intent_type=parsed.get("intent_type") or ("ProceduralPlan" if steps else "ChatConversation"),
            steps=steps,
            confidence=0.92,
            provider_used=self.name,
        )


class OpenAICompatProvider(LLMProviderBase):
    """Supports llama.cpp server, vLLM, OpenAI, or Gemini OpenAI-compatible endpoints."""

    def __init__(self, base_url: str, model: str, api_key: str = ""):
        self.base_url = base_url.rstrip("/")
        self.model = model
        self.api_key = api_key
        self.name = f"openai_compat:{model}"

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        plan_resp = self.plan_and_reply(
            PlanAndReplyRequest(
                sender="Player",
                message=req.text,
                world_context={"bots": [{"name": b} for b in req.available_bots]},
            )
        )
        return IntentFallbackResponse(
            intent_type=plan_resp.intent_type,
            target_bot=plan_resp.speaking_bot,
            item=next((s.item for s in plan_resp.steps if s.item), None),
            qty=next((s.qty for s in plan_resp.steps if s.qty is not None), None),
            explanation=plan_resp.reply,
            provider_used=plan_resp.provider_used,
        )

    def plan_and_reply(self, req: PlanAndReplyRequest) -> PlanAndReplyResponse:
        headers = {"Content-Type": "application/json"}
        if self.api_key:
            headers["Authorization"] = f"Bearer {self.api_key}"
        payload = {
            "model": self.model,
            "response_format": {"type": "json_object"},
            "messages": [
                {"role": "system", "content": _build_llm_system_prompt()},
                {
                    "role": "user",
                    "content": json.dumps(
                        {
                            "sender": req.sender,
                            "target_bot": req.target_bot,
                            "message": req.message,
                            "world_context": req.world_context,
                        }
                    ),
                },
            ],
        }
        url = self.base_url if self.base_url.endswith("/chat/completions") else (
            f"{self.base_url}/chat/completions" if self.base_url.endswith("/v1") else f"{self.base_url}/v1/chat/completions"
        )
        request = urllib.request.Request(
            url,
            data=json.dumps(payload).encode("utf-8"),
            headers=headers,
            method="POST",
        )
        with urllib.request.urlopen(request, timeout=20) as resp:
            response_payload = json.loads(resp.read().decode("utf-8"))
        content = response_payload["choices"][0]["message"]["content"]
        parsed = json.loads(_extract_json_object(content))
        raw_steps = parsed.get("steps") or []
        steps = [ProceduralStep(**s) for s in raw_steps if isinstance(s, dict) and s.get("action")]
        return PlanAndReplyResponse(
            speaking_bot=parsed.get("speaking_bot") or req.target_bot or "Kyro",
            reply=parsed.get("reply") or "On it!",
            intent_type=parsed.get("intent_type") or ("ProceduralPlan" if steps else "ChatConversation"),
            steps=steps,
            confidence=0.93,
            provider_used=self.name,
        )
