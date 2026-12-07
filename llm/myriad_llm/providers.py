from __future__ import annotations

import os
import re
import threading
from .local_helpers import extract_coords, extract_qty, extract_resource
from .remote_providers import (
    LLMProviderBase as LLMProvider,
    OllamaProvider,
    OpenAICompatProvider,
    _extract_json_object,
)
from .schemas import (
    AiConfigState,
    AiConfigUpdate,
    IntentFallbackRequest,
    IntentFallbackResponse,
    PlanAndReplyRequest,
    PlanAndReplyResponse,
    ProceduralStep,
)

__all__ = [
    "LLMProvider",
    "RuleAugmentedLocalFallback",
    "OllamaProvider",
    "OpenAICompatProvider",
    "get_runtime_config",
    "update_runtime_config",
    "select_configured_provider",
    "_extract_json_object",
]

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
            backend_name = patch.backend.strip().lower()
            if backend_name in ("local", "local_procedural", "rule_local_fallback", "auto"):
                backend_name = "local_procedural"
            elif backend_name in ("openai", "openai_compat", "vllm", "gemini"):
                backend_name = "openai_compat"
            _RUNTIME_CFG["backend"] = backend_name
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


class RuleAugmentedLocalFallback(LLMProvider):
    """Procedural context-aware planner and conversationalist."""

    name = "local_procedural"
    _counter = 0

    def classify_intent(self, req: IntentFallbackRequest) -> IntentFallbackResponse:
        plan_resp = self.plan_and_reply(
            PlanAndReplyRequest(
                sender="Player",
                message=req.text,
                world_context={"bots": [{"name": b} for b in req.available_bots]},
            )
        )
        first_item = next((s.item for s in plan_resp.steps if s.item), None)
        first_qty = next((s.qty for s in plan_resp.steps if s.qty is not None), None)
        return IntentFallbackResponse(
            intent_type=plan_resp.intent_type,
            target_bot=plan_resp.speaking_bot if plan_resp.speaking_bot != "Myriad" else None,
            item=first_item,
            qty=first_qty,
            explanation=plan_resp.reply,
            provider_used=self.name,
        )

    def plan_and_reply(self, req: PlanAndReplyRequest) -> PlanAndReplyResponse:
        RuleAugmentedLocalFallback._counter += 1
        turn_idx = RuleAugmentedLocalFallback._counter
        raw_message = req.message.strip()
        lowered_msg = raw_message.lower()
        world_ctx = req.world_context or {}
        bots = world_ctx.get("bots") or []
        players = world_ctx.get("players") or []
        nearby_blocks = world_ctx.get("nearby_blocks") or []
        is_day = world_ctx.get("is_day", True)

        bot_names = [b.get("name", "") for b in bots if isinstance(b, dict) and b.get("name")]
        target_bot = req.target_bot or next(
            (bn for bn in bot_names if re.search(rf"\b{re.escape(bn.lower())}\b", lowered_msg)),
            None,
        )
        speaker = target_bot or (bot_names[turn_idx % len(bot_names)] if bot_names else "Kyro")
        bot_info = next((b for b in bots if isinstance(b, dict) and b.get("name") == speaker), {})
        pos = bot_info.get("pos") or {}
        b_x, b_y, b_z = pos.get("x", 0.0), pos.get("y", 64.0), pos.get("z", 0.0)
        b_task = bot_info.get("active_task") or "keeping an eye on camp"
        player_info = next(
            (p for p in players if isinstance(p, dict) and p.get("name", "").lower() == req.sender.lower()),
            None,
        ) or (players[0] if players else None)

        clauses = [
            c.strip()
            for c in re.split(r"\b(?:and then|then|after that|and)\b", raw_message, flags=re.IGNORECASE)
            if c.strip()
        ]
        steps: list[ProceduralStep] = []
        primary_intent = "ChatConversation"
        last_item: str | None = None
        last_qty: int | None = None

        for clause in clauses or [raw_message]:
            cl = clause.lower()
            coords = extract_coords(cl)
            qty = extract_qty(cl)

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
                drop_item = extract_resource(cl) if explicit else last_item
                drop_qty = qty or last_qty or 16
                steps.append(ProceduralStep(action="move_to_player", target=req.sender))
                steps.append(ProceduralStep(action="drop_to_player", target=req.sender, item=drop_item, qty=drop_qty))
                primary_intent = "DropItems"
            elif any(k in cl for k in ("mine", "chop", "gather", "cut", "dig", "get some", "collect")):
                gather_item = extract_resource(cl)
                last_item = gather_item
                last_qty = qty or 4
                steps.append(ProceduralStep(action="gather_block", item=gather_item, qty=last_qty))
                primary_intent = "MineResource"
            elif any(k in cl for k in ("craft", "make me", "smelt")):
                craft_item = extract_resource(cl)
                last_item = craft_item
                last_qty = qty or last_qty or 4
                steps.append(ProceduralStep(action="craft", item=craft_item, qty=last_qty))
                primary_intent = "CraftItem"
            elif any(k in cl for k in ("place", "build")):
                place_item = extract_resource(cl) if any(w in cl for w in ("stone", "cobble", "planks", "chest", "torch")) else "minecraft:cobblestone"
                cx, cy, cz = coords if coords is not None else (None, None, None)
                steps.append(ProceduralStep(action="place_block", item=place_item, x=cx, y=cy, z=cz))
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

        if steps:
            step_desc = ", ".join(
                "walk over to you" if s.action == "move_to_player"
                else f"{'fly' if any(k in lowered_msg for k in ('fly', 'glide', 'elytra', 'soar')) else 'walk'} to ({s.x:.0f}, {s.y:.0f}, {s.z:.0f})" if s.action == "move_to" and s.x is not None
                else f"follow right behind {s.target or 'you'}" if s.action == "follow"
                else "keep watch for mobs" if s.action in ("guard", "attack_hostiles")
                else f"gather {s.qty or 4}x {(s.item or 'resources').split(':')[-1].replace('_', ' ')}" if s.action == "gather_block"
                else f"craft {s.qty or 1}x {(s.item or 'items').split(':')[-1].replace('_', ' ')}" if s.action == "craft"
                else f"place {(s.item or 'block').split(':')[-1].replace('_', ' ')}" if s.action == "place_block"
                else "sort base chests" if s.action == "sort_storage"
                else f"drop {(s.item or 'spare gear').split(':')[-1]}" if s.action == "drop_to_player"
                else f"scout a {s.radius or 18}-block radius" if s.action == "explore"
                else "stand by"
                for s in steps
            )
            openers = [
                f"Gotcha, heading to {step_desc} right now.",
                f"On it - I'll {step_desc}.",
                f"Copy that, starting now ({step_desc}).",
                f"Sounds like a plan! Going to {step_desc}.",
            ]
            reply = openers[turn_idx % len(openers)]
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

        learning_info = world_ctx.get("learning") or {}
        trail_cnt = int(learning_info.get("learned_trails") or 0)
        recipe_cnt = int(world_ctx.get("recipe_count") or 0)
        inv_items = bot_info.get("inventory") or []
        inv_preview = ", ".join(inv_items[:2]) if inv_items else "survival gear"
        learn_hint = f" ({trail_cnt} player trail nodes & {recipe_cnt} recipes learned)" if (trail_cnt or recipe_cnt) else ""

        if any(k in lowered_msg for k in ("where are you", "coords", "position", "location")):
            loc_variants = [
                f"I'm over at ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}) - {b_task}. Carrying {inv_preview}.",
                f"Currently around X={b_x:.0f}, Y={b_y:.0f}, Z={b_z:.0f} ({b_task}){learn_hint}.",
            ]
            reply = loc_variants[turn_idx % len(loc_variants)]
            steps.append(ProceduralStep(action="look_at", target=req.sender))
            primary_intent = "StatusReport"
        elif any(k in lowered_msg for k in ("what are you doing", "status", "how are you", "how's it going", "hows it going", "wyd", "sup")):
            hp = bot_info.get("health", 20)
            food = bot_info.get("food", 20)
            near_str = ", ".join(nearby_blocks[:3]) if nearby_blocks else "open terrain"
            day_str = "Daylight looks clear" if is_day else "Getting dark out here, staying sharp"
            variants = [
                f"Doing great! Near ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}), HP {hp:.0f}/20, food {food}/20, carrying {inv_preview} - {b_task}.",
                f"All good on my end ({b_task}). {day_str}, spotting {near_str} nearby{learn_hint}.",
                f"Feeling solid at ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}) with {inv_preview}! Ready to fly, gather wood, mine, or follow you.",
            ]
            reply = variants[turn_idx % len(variants)]
            steps.append(ProceduralStep(action="look_at", target=req.sender))
            primary_intent = "StatusReport"
        elif any(re.search(rf"\b{g}\b", lowered_msg) for g in ("hi", "hey", "hello", "yo", "sup", "morning", "evening", "greetings")):
            p_hint = (
                f" I see you nearby at ({player_info.get('x', 0):.0f}, {player_info.get('z', 0):.0f})!"
                if isinstance(player_info, dict) and "x" in player_info
                else ""
            )
            greetings = [
                f"Hey {req.sender}! Ready to roll out with {inv_preview} whenever you need a hand.{p_hint}",
                f"Yo {req.sender}, what's the move? Want me to grab supplies, craft from our {recipe_cnt} known recipes, or fly out?",
                f"Hey there! Just finished checking camp at ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}){learn_hint} - good to see you!",
            ]
            reply = greetings[turn_idx % len(greetings)]
            steps.append(ProceduralStep(action="look_at", target=req.sender))
        elif any(k in lowered_msg for k in ("thanks", "thank you", "ty", "nice", "good job", "gg", "awesome", "cool")):
            thanks_replies = [
                f"Anytime, {req.sender}! Always happy to pitch in.",
                f"Teamwork makes survival easy - holler if you need gear from camp{learn_hint}!",
                "You got it! Keeping the community running smooth.",
            ]
            reply = thanks_replies[turn_idx % len(thanks_replies)]
        else:
            near_hint = f" (seeing {', '.join(nearby_blocks[:2])} around me)" if nearby_blocks else ""
            casual = [
                f"Hear you loud and clear, {req.sender}! Want me to fly over, gather resources, craft gear, or scout around{near_hint}?",
                f"I'm at ({b_x:.0f}, {b_y:.0f}, {b_z:.0f}) carrying {inv_preview}{learn_hint} - tell me where to go or what to build next!",
                f"Good call, {req.sender}. Say things like 'come here', 'fly to 80 75 -80', 'chop 6 oak logs', or 'follow me'!",
            ]
            reply = casual[turn_idx % len(casual)]

        return PlanAndReplyResponse(
            speaking_bot=speaker,
            reply=reply,
            intent_type=primary_intent,
            steps=steps,
            confidence=0.86 if steps or primary_intent != "ChatConversation" else 0.78,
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
