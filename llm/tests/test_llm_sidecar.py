from __future__ import annotations

import json
import pathlib
import tempfile
import unittest

from myriad_llm.app import api_export_lora, api_extract_guide, health, intent_fallback
from myriad_llm.schemas import (
    GuideExtractRequest,
    IntentFallbackRequest,
    LoraExportRequest,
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
