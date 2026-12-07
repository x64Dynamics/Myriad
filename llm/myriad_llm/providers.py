from __future__ import annotations

import json
import os
import re
import threading
import urllib.request
from abc import ABC, abstractmethod
from .schemas import (
    AiConfigState,
    AiConfigUpdate,
    IntentFallbackRequest,
    IntentFallbackResponse,
    PlanAndReplyRequest,
    PlanAndReplyResponse,
    ProceduralStep,
)

_CONFIG_LOCK = threading.Lock()
_RUNTIME_CFG: dict = {
    "backend": os.environ.get("MYRIAD_LLM_BACKEND", "local_procedural").lower() or "local_procedural",
    "base_url": os.environ.get("MYRIAD_LLM_BASE_URL") or os.environ.get("OLLAMA_URL", "http://127.0.0.1:11434"),
    "model": os.environ.get("MYRIAD_LLM_MODEL") or os.environ.get("OLLAMA_MODEL", "qwen2.5:3b"),
    "api_key": os.environ.get("MYRIAD_LLM_API_KEY", ""),
    "chatter_mode": os.environ.get("MYRIAD_CHATTER_MODE", "natural"),
    "autonomy_enabled": True,
}
if _RUNTIME_CFG["backend"] == "auto":
    _RUNTIME_CFG["backend"] = "local_procedural"


def get_runtime_config() -> AiConfigState:
    with _CONFIG_LOCK:
        return AiConfigState(
            backend=_RUNTIME_CFG["backend"],
            base_url=_RUNTIME_CFG["base_url"],
            model=_RUNTIME_CFG["model"],
            api_key_configured=bool(_RUNTIME_CFG["api_key"]),
            chatter_mode=_RUNTIME_CFG["chatter_mode"],
            autonomy_enabled=bool(_RUNTIME_CFG["autonomy_enabled"]),
        )


def update_runtime_config(patch: AiConfigUpdate) -> AiConfigState:
    with _CONFIG_LOCK:
        if patch.backend is not None:
            b = patch.backend.strip().lower()
            if b in ("local", "local_procedural", "rule_local_fallback", "auto"):
                b = "local_procedural"
            elif b in ("openai", "openai_compat", "vllm", "gemini"):
                b = "openai_compat"
            _RUNTIME_CFG["backend"] = b
        if patch.base_url is not None and patch.base_url.strip():
            _RUNTIME_CFG["base_url"] = patch.base_url.strip().rstrip("/")
        if patch.model is not None and patch.model.strip():
            _RUNTIME_CFG["model"] = patch.model.strip()
        if patch.api_key is not None:
            _RUNTIME_CFG["api_key"] = patch.api_key.strip()
        if patch.chatter_mode is not None:
            _RUNTIME_CFG["chatter_mode"] = patch.chatter_mode.strip().lower()
        if patch.autonomy_enabled is not None:
            _RUNTIME_CFG["autonomy_enabled"] = patch.autonomy_enabled
    return get_runtime_config()


class LLMProvider(ABC):
    name: str = "base"

    @abstractmethod
    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        raise NotImplementedError

    @abstractmethod
    def plan_and_reply(self, req: PlanAndReplyRequest) -> PlanAndReplyResponse:
        raise NotImplementedError


def _extract_coords(text: str) -> tuple[float, float, float] | None:
    nums = re.findall(r"-?\d+(?:\.\d+)?", text)
    if len(nums) >= 3:
        return float(nums[-3]), float(nums[-2]), float(nums[-1])
    return None


def _extract_qty(text: str) -> int | None:
    low = text.lower()
    if "half stack" in low or "half a stack" in low:
        return 32
    if "a stack" in low:
        return 64
    m = re.search(r"\b(\d+)\b", low)
    if m:
        val = int(m.group(1))
        if 1 <= val <= 4096:
            return val
    return None


def _extract_resource(low: str) -> str:
    aliases = [
        ("diamond ore", "minecraft:diamond_ore"),
        ("diamonds", "minecraft:diamond"),
        ("diamond", "minecraft:diamond"),
        ("iron ore", "minecraft:iron_ore"),
        ("iron", "minecraft:iron_ingot"),
        ("coal", "minecraft:coal"),
        ("oak log", "minecraft:oak_log"),
        ("wood", "minecraft:oak_log"),
        ("logs", "minecraft:oak_log"),
        ("tree", "minecraft:oak_log"),
        ("trees", "minecraft:oak_log"),
        ("cobblestone", "minecraft:cobblestone"),
        ("cobble", "minecraft:cobblestone"),
        ("stone", "minecraft:stone"),
        ("torch", "minecraft:torch"),
        ("torches", "minecraft:torch"),
        ("planks", "minecraft:oak_planks"),
        ("stick", "minecraft:stick"),
        ("sticks", "minecraft:stick"),
        ("chest", "minecraft:chest"),
        ("furnace", "minecraft:furnace"),
        ("crafting table", "minecraft:crafting_table"),
        ("wheat", "minecraft:wheat"),
        ("food", "minecraft:cooked_beef"),
    ]
    for phrase, canonical in sorted(aliases, key=lambda kv: -len(kv[0])):
        if phrase in low:
            return canonical
    return "minecraft:oak_log"


class RuleAugmentedLocalFallback(LLMProvider):
    """Procedural context-aware planner & conversationalist (zero bogus crafting fallback)."""

    name = "local_procedural"
    _counter = 0

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        plan = self.plan_and_reply(
            PlanAndReplyRequest(
                sender="Player",
                message=req.text,
                world_context={"bots": [{"name": b} for b in req.available_bots]},
            )
        )
        first_item = next((s.item for s in plan.steps if s.item), None)
        first_qty = next((s.qty for s in plan.steps if s.qty is not None), None)
        return IntentFallbackResponse(
            intent_type=plan.intent_type,
            target_bot=plan.speaking_bot if plan.speaking_bot != "Myriad" else None,
            item=first_item,
            qty=first_qty,
            explanation=plan.reply,
            provider_used=self.name,
        )

    def plan_and_reply(self, req: PlanAndReplyRequest) -> PlanAndReplyResponse:
        RuleAugmentedLocalFallback._counter += 1
        idx = RuleAugmentedLocalFallback._counter
        raw = req.message.strip()
        low = raw.lower()
        ctx = req.world_context or {}
        bots = ctx.get("bots") or []
        players = ctx.get("players") or []
        nearby = ctx.get("nearby_blocks") or []
        is_day = ctx.get("is_day", True)

        bot_names = [b.get("name", "") for b in bots if isinstance(b, dict) and b.get("name")]
        target_bot = req.target_bot or next(
            (bn for bn in bot_names if re.search(rf"\b{re.escape(bn.lower())}\b", low)),
            None,
        )
        speaker = target_bot or (bot_names[idx % len(bot_names)] if bot_names else "Kyro")
        bot_info = next((b for b in bots if isinstance(b, dict) and b.get("name") == speaker), {})
        pos = bot_info.get("pos") or {}
        b_x = pos.get("x", 0.0)
        b_y = pos.get("y", 64.0)
        b_z = pos.get("z", 0.0)
        b_task = bot_info.get("active_task") or "keeping an eye on camp"
        p_info = next((p for p in players if isinstance(p, dict) and p.get("name", "").lower() == req.sender.lower()), None) or (
            players[0] if players else None
        )

        # Split compound requests ("come here and chop 4 oak logs") cleanly
        clauses = [c.strip() for c in re.split(r"\b(?:and then|then|after that|and)\b", raw, flags=re.IGNORECASE) if c.strip()]
        steps: list[ProceduralStep] = []
        primary_intent = "ChatConversation"
        last_item: str | None = None
        last_qty: int | None = None

        for clause in clauses or [raw]:
            cl = clause.lower()
            coords = _extract_coords(cl)
            qty = _extract_qty(cl)

            if any(k in cl for k in ("stop", "cancel", "stand down", "wait here", "nevermind", "halt")):
                steps.append(ProceduralStep(action="stop", target=req.sender))
                primary_intent = "StopTask"
            elif any(k in cl for k in ("come here", "come to me", "over here", "come over", "head to me", "fly to me", "fly here", "glide to me")):
                steps.append(ProceduralStep(action="move_to_player", target=req.sender))
                primary_intent = "ComeToPlayer"
            elif any(k in cl for k in ("follow", "stay with me", "walk with me")):
                steps.append(ProceduralStep(action="follow", target=req.sender))
                primary_intent = "FollowPlayer"
            elif any(k in cl for k in ("guard", "protect", "watch my back")):
                steps.append(ProceduralStep(action="guard", target=req.sender))
                primary_intent = "GuardPlayer"
            elif coords is not None and any(k in cl for k in ("go ", "walk", "move", "head", "run", "travel", "fly", "glide", "soar", "elytra", "wings", "rocket", "x")):
                steps.append(ProceduralStep(action="move_to", x=coords[0], y=coords[1], z=coords[2]))
                primary_intent = "GoToCoords"
            elif any(k in cl for k in ("bag", "pockets", "inv full", "inventory is full", "grab my loot", "pick up")):
                steps.append(ProceduralStep(action="move_to_player", target=req.sender))
                primary_intent = "CollectPlayerLoot"
            elif any(k in cl for k in ("drop", "give me", "hand me", "toss", "bring them", "bring it")):
                explicit = any(w in cl for w in ("wood", "log", "iron", "coal", "torch", "stone", "cobble", "diamond", "food", "steak", "planks"))
                item = _extract_resource(cl) if explicit else last_item
                q = qty or last_qty or 16
                steps.append(ProceduralStep(action="move_to_player", target=req.sender))
                steps.append(ProceduralStep(action="drop_to_player", target=req.sender, item=item, qty=q))
                primary_intent = "DropItems"
            elif any(k in cl for k in ("mine", "chop", "gather", "cut", "dig", "get some", "collect")):
                item = _extract_resource(cl)
                last_item = item
                last_qty = qty or 4
                steps.append(ProceduralStep(action="gather_block", item=item, qty=last_qty))
                primary_intent = "MineResource"
            elif any(k in cl for k in ("craft", "make me", "smelt")):
                item = _extract_resource(cl)
                last_item = item
                last_qty = qty or last_qty or 4
                steps.append(ProceduralStep(action="craft", item=item, qty=last_qty))
                primary_intent = "CraftItem"
            elif any(k in cl for k in ("place", "build")):
                item = _extract_resource(cl) if any(w in cl for w in ("stone", "cobble", "planks", "chest", "torch")) else "minecraft:cobblestone"
                cx, cy, cz = coords if coords is not None else (None, None, None)
                steps.append(ProceduralStep(action="place_block", item=item, x=cx, y=cy, z=cz))
                primary_intent = "ProceduralPlan"
            elif any(k in cl for k in ("attack", "fight", "kill", "hunt", "mob", "zombie", "skeleton", "creeper")):
                steps.append(ProceduralStep(action="attack_hostiles", radius=14))
                primary_intent = "HuntHostiles"
            elif any(k in cl for k in ("explore", "scout", "look around", "wander", "patrol")):
                steps.append(ProceduralStep(action="explore", radius=qty or 18))
                primary_intent = "ExploreArea"
            elif any(k in cl for k in ("organize", "tidy", "sort chest", "sort storage", "sort base")):
                steps.append(ProceduralStep(action="sort_storage"))
                primary_intent = "SortStorage"
            elif any(k in cl for k in ("strategy", "method", "best way", "compare")):
                primary_intent = "CompareStrategies"

        # Generate grounded, varied humanlike dialogue
        if steps:
            step_desc = ", ".join(
                f"walk over to you" if s.action == "move_to_player"
                else f"{'fly' if any(k in low for k in ('fly', 'glide', 'elytra', 'soar')) else 'walk'} to ({s.x:.0f}, {s.y:.0f}, {s.z:.0f})" if s.action == "move_to" and s.x is not None
                else f"follow right behind {s.target or 'you'}" if s.action == "follow"
                else f"keep watch for mobs" if s.action in ("guard", "attack_hostiles")
                else f"gather {s.qty or 4}x {(s.item or 'resources').split(':')[-1].replace('_', ' ')}" if s.action == "gather_block"
                else f"craft {s.qty or 1}x {(s.item or 'items').split(':')[-1].replace('_', ' ')}" if s.action == "craft"
                else f"place {(s.item or 'block').split(':')[-1].replace('_', ' ')}" if s.action == "place_block"
                else f"sort base chests" if s.action == "sort_storage"
                else f"drop {(s.item or 'spare gear').split(':')[-1]}" if s.action == "drop_to_player"
                else f"scout a {s.radius or 18}-block radius" if s.action == "explore"
                else "stand by"
                for s in steps
            )
            openers = [
                f"Gotcha, heading to {step_desc} right now.",
                f"On it — I'll {step_desc}.",
                f"Copy that, starting now ({step_desc}).",
                f"Sounds like a plan! Going to {step_desc}.",
            ]
            reply = openers[idx % len(openers)]
            if len(steps) > 1 and steps[-1].action != "look_at":
                steps.append(ProceduralStep(action="look_at", target=req.sender))
            return PlanAndReplyResponse(
                speaking_bot=speaker,
                reply=reply,
                intent_type="ProceduralPlan" if len(steps) > 1 else primary_intent,
                steps=steps,
                confidence=0.9,
                provider_used=self.name,
            )

        # Conversational / Status / Question handling (NEVER fake CraftItem!)
        learning_info = ctx.get("learning") or {}
        trail_cnt = int(learning_info.get("learned_trails") or 0)
        recipe_cnt = int(ctx.get("recipe_count") or 0)
        inv_items = bot_info.get("inventory") or []
        inv_preview = ", ".join(inv_items[:2]) if inv_items else "survival gear"
        learn_hint = f" ({trail_cnt} player trail nodes & {recipe_cnt} recipes learned)" if (trail_cnt or recipe_cnt) else ""

        if any(k in low for k in ("where are you", "coords", "position", "location")):
            loc_variants = [
                f"I'm over at ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}) — {b_task}. Carrying {inv_preview}.",
                f"Currently around X={b_x:.0f}, Y={b_y:.0f}, Z={b_z:.0f} ({b_task}){learn_hint}.",
            ]
            reply = loc_variants[idx % len(loc_variants)]
            steps.append(ProceduralStep(action="look_at", target=req.sender))
            primary_intent = "StatusReport"
        elif any(k in low for k in ("what are you doing", "status", "how are you", "how's it going", "hows it going", "wyd", "sup")):
            hp = bot_info.get("health", 20)
            food = bot_info.get("food", 20)
            near_str = ", ".join(nearby[:3]) if nearby else "open terrain"
            day_str = "Daylight looks clear" if is_day else "Getting dark out here, staying sharp"
            variants = [
                f"Doing great! Near ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}), HP {hp:.0f}/20, food {food}/20, carrying {inv_preview} — {b_task}.",
                f"All good on my end ({b_task}). {day_str}, spotting {near_str} nearby{learn_hint}.",
                f"Feeling solid at ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}) with {inv_preview}! Ready to fly, gather wood, mine, or follow you.",
            ]
            reply = variants[idx % len(variants)]
            steps.append(ProceduralStep(action="look_at", target=req.sender))
            primary_intent = "StatusReport"
        elif any(re.search(rf"\b{g}\b", low) for g in ("hi", "hey", "hello", "yo", "sup", "morning", "evening", "greetings")):
            p_hint = (
                f" I see you nearby at ({p_info.get('x', 0):.0f}, {p_info.get('z', 0):.0f})!"
                if isinstance(p_info, dict) and "x" in p_info
                else ""
            )
            greetings = [
                f"Hey {req.sender}! Ready to roll out with {inv_preview} whenever you need a hand.{p_hint}",
                f"Yo {req.sender}, what's the move? Want me to grab supplies, craft from our {recipe_cnt} known recipes, or fly out?",
                f"Hey there! Just finished checking camp at ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}){learn_hint} — good to see you!",
            ]
            reply = greetings[idx % len(greetings)]
            steps.append(ProceduralStep(action="look_at", target=req.sender))
        elif any(k in low for k in ("thanks", "thank you", "ty", "nice", "good job", "gg", "awesome", "cool")):
            thanks_replies = [
                f"Anytime, {req.sender}! Always happy to pitch in.",
                f"Teamwork makes survival easy — holler if you need gear from camp{learn_hint}!",
                "You got it! Keeping the community running smooth.",
            ]
            reply = thanks_replies[idx % len(thanks_replies)]
        else:
            near_hint = f" (seeing {', '.join(nearby[:2])} around me)" if nearby else ""
            casual = [
                f"Hear you loud and clear, {req.sender}! Want me to fly over, gather resources, craft gear, or scout around{near_hint}?",
                f"I'm at ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}) carrying {inv_preview}{learn_hint} — tell me where to go or what to build next!",
                f"Good call, {req.sender}. Say things like 'come here', 'fly to 80 75 -80', 'chop 6 oak logs', or 'follow me'!",
            ]
            reply = casual[idx % len(casual)]

        return PlanAndReplyResponse(
            speaking_bot=speaker,
            reply=reply,
            intent_type=primary_intent,
            steps=steps,
            confidence=0.86 if steps or primary_intent != "ChatConversation" else 0.78,
            provider_used=self.name,
        )


def _extract_json_object(raw: str) -> str:
    txt = raw.strip()
    if txt.startswith("```"):
        txt = re.sub(r"^```(?:json)?\s*", "", txt, flags=re.IGNORECASE)
        txt = re.sub(r"\s*```$", "", txt).strip()
    s = txt.find("{")
    e = txt.rfind("}")
    if s != -1 and e != -1 and s <= e:
        return txt[s : e + 1]
    return txt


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


class OllamaProvider(LLMProvider):
    def __init__(self, endpoint: str = "http://127.0.0.1:11434", model: str = "qwen2.5:3b"):
        self.endpoint = endpoint.rstrip("/")
        self.model = model
        self.name = f"ollama:{model}"

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        res = self.plan_and_reply(
            PlanAndReplyRequest(
                sender="Player",
                message=req.text,
                world_context={"bots": [{"name": b} for b in req.available_bots]},
            )
        )
        return IntentFallbackResponse(
            intent_type=res.intent_type,
            target_bot=res.speaking_bot,
            item=next((s.item for s in res.steps if s.item), None),
            qty=next((s.qty for s in res.steps if s.qty is not None), None),
            explanation=res.reply,
            provider_used=res.provider_used,
        )

    def plan_and_reply(self, req: PlanAndReplyRequest) -> PlanAndReplyResponse:
        prompt = (
            f"{_build_llm_system_prompt()}\n\n"
            f"World context JSON: {json.dumps(req.world_context)[:2800]}\n"
            f"Sender: {req.sender}\n"
            f"Preferred bot: {req.target_bot or 'any'}\n"
            f"Message: {req.message}"
        )
        body = json.dumps({"model": self.model, "prompt": prompt, "stream": False, "format": "json"}).encode("utf-8")
        request = urllib.request.Request(
            f"{self.endpoint}/api/generate",
            data=body,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(request, timeout=20) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        parsed = json.loads(_extract_json_object(data.get("response", "{}")))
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


class OpenAICompatProvider(LLMProvider):
    """Supports llama.cpp server, vLLM, OpenAI, or Gemini OpenAI-compatible endpoints."""

    def __init__(self, base_url: str, model: str, api_key: str = ""):
        self.base_url = base_url.rstrip("/")
        self.model = model
        self.api_key = api_key
        self.name = f"openai_compat:{model}"

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        res = self.plan_and_reply(
            PlanAndReplyRequest(
                sender="Player",
                message=req.text,
                world_context={"bots": [{"name": b} for b in req.available_bots]},
            )
        )
        return IntentFallbackResponse(
            intent_type=res.intent_type,
            target_bot=res.speaking_bot,
            item=next((s.item for s in res.steps if s.item), None),
            qty=next((s.qty for s in res.steps if s.qty is not None), None),
            explanation=res.reply,
            provider_used=res.provider_used,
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
            raw = json.loads(resp.read().decode("utf-8"))
        content = raw["choices"][0]["message"]["content"]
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


def select_configured_provider() -> LLMProvider:
    cfg = get_runtime_config()
    if cfg.backend == "ollama":
        return OllamaProvider(cfg.base_url, cfg.model)
    if cfg.backend in ("openai", "openai_compat") and cfg.base_url:
        with _CONFIG_LOCK:
            key = _RUNTIME_CFG["api_key"]
        return OpenAICompatProvider(cfg.base_url, cfg.model, key)
    return RuleAugmentedLocalFallback()
