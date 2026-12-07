from __future__ import annotations

import json
import pathlib
import tempfile
import unittest

from myriad_llm.app import (
    api_export_lora,
    api_extract_guide,
    get_config,
    health,
    intent_fallback,
    plan_and_reply,
    set_config,
)
from myriad_llm.schemas import (
    AiConfigUpdate,
    GuideExtractRequest,
    IntentFallbackRequest,
    LoraExportRequest,
    PlanAndReplyRequest,
)
from myriad_llm.voice_stt import transcribe_audio_bytes


class LlmSidecarTests(unittest.TestCase):
    def test_health_and_fallback_work_offline(self) -> None:
        h = health()
        self.assertEqual(h["status"], "ok")
        res = intent_fallback(
            IntentFallbackRequest(
                text="my bags are completely stuffed, can Kingo grab my drops?",
                available_bots=["Kyro", "Kingo"],
                sample_items=["minecraft:iron_ingot"],
            )
        )
        self.assertEqual(res.intent_type, "CollectPlayerLoot")
        self.assertEqual(res.target_bot, "Kingo")

    def test_procedural_plan_and_casual_conversation_no_fake_iron_ingot(self) -> None:
        set_config(AiConfigUpdate(backend="local_procedural"))
        greeting = plan_and_reply(
            PlanAndReplyRequest(
                sender="DevPlayer",
                message="hey kyro how are you doing today?",
                world_context={
                    "bots": [{"name": "Kyro", "pos": {"x": 5, "y": 64, "z": 5}, "health": 20, "food": 20}],
                    "players": [{"name": "DevPlayer", "x": 12, "y": 64, "z": -3}],
                    "nearby_blocks": ["minecraft:oak_log", "minecraft:grass_block"],
                    "is_day": True,
                },
            )
        )
        self.assertEqual(greeting.speaking_bot, "Kyro")
        self.assertNotEqual(greeting.intent_type, "CraftItem")
        self.assertIn(greeting.intent_type, ("ChatConversation", "StatusReport"))
        self.assertNotIn("lv_circuit", greeting.reply.lower())

        compound = plan_and_reply(
            PlanAndReplyRequest(
                sender="DevPlayer",
                message="kyro come here and chop 6 oak logs then craft oak planks and bring them to me",
                world_context={"bots": [{"name": "Kyro"}, {"name": "Kingo"}]},
            )
        )
        self.assertEqual(compound.speaking_bot, "Kyro")
        actions = [s.action for s in compound.steps]
        self.assertIn("move_to_player", actions)
        self.assertIn("gather_block", actions)
        self.assertIn("craft", actions)
        self.assertIn("drop_to_player", actions)

        from myriad_llm.providers import _extract_json_object
        fenced = '```json\n{"speaking_bot":"Kyro","reply":"Hi!","steps":[]}\n```'
        parsed = json.loads(_extract_json_object(fenced))
        self.assertEqual(parsed["speaking_bot"], "Kyro")

        cfg = get_config()
        self.assertEqual(cfg.backend, "local_procedural")
        updated = set_config(AiConfigUpdate(chatter_mode="lively", autonomy_enabled=False))
        self.assertEqual(updated.chatter_mode, "lively")
        self.assertFalse(updated.autonomy_enabled)
        set_config(AiConfigUpdate(chatter_mode="natural", autonomy_enabled=True))

    def test_patchouli_and_ftb_quests_extraction(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p_dir = pathlib.Path(tmp) / "patchouli" / "en_us" / "entries" / "machines"
            p_dir.mkdir(parents=True)
            (p_dir / "crusher.json").write_text(
                json.dumps(
                    {
                        "name": "$(6)Crusher Setup",
                        "category": "tech",
                        "pages": [
                            {"type": "text", "text": "&aUse mekanism:crusher with minecraft:redstone."}
                        ],
                    }
                ),
                encoding="utf-8",
            )
            p_resp = api_extract_guide(GuideExtractRequest(source_path=str(pathlib.Path(tmp) / "patchouli")))
            self.assertEqual(p_resp.quest_count, 1)
            self.assertEqual(p_resp.hints[0].title, "Crusher Setup")
            self.assertIn("mekanism:crusher", p_resp.hints[0].machine_hints)

            f_dir = pathlib.Path(tmp) / "ftbquests"
            f_dir.mkdir(parents=True)
            (f_dir / "steam_age.snbt").write_text(
                '{\n title: "&bSteam Macerator"\n tasks: [{ item: "gt:steam_macerator" }]\n description: ["Pulverizes ores"]\n}',
                encoding="utf-8",
            )
            f_resp = api_extract_guide(GuideExtractRequest(source_path=str(f_dir), kind="ftbquests"))
            self.assertEqual(f_resp.quest_count, 1)
            self.assertIn("gt:steam_macerator", f_resp.hints[0].machine_hints)

    def test_lora_export_and_voice_stt_contract(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            resp = api_export_lora(
                LoraExportRequest(
                    traces=[
                        {"raw_text": "sort base chests", "intent_json": "SortStorage", "confidence": 0.95},
                        {"raw_text": "mine 64 diamonds", "intent_json": "MineResource", "target_bot": "Kyro", "confidence": 0.94},
                    ],
                    output_dir=tmp,
                )
            )
            self.assertEqual(resp.total_examples, 2)
            self.assertTrue(pathlib.Path(resp.train_jsonl_path).exists())
            self.assertTrue(pathlib.Path(resp.axolotl_config_path).exists())
            self.assertTrue((pathlib.Path(tmp) / "Modelfile").exists())
            self.assertIn("myriad-nlu", (pathlib.Path(tmp) / "register_ollama.sh").read_text(encoding="utf-8"))

        stt = transcribe_audio_bytes(b"RIFF\x24\x00\x00\x00WAVEfmt ")
        self.assertIsInstance(stt.transcript, str)


if __name__ == "__main__":
    unittest.main()
