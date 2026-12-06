from __future__ import annotations

import json
import pathlib
from .schemas import LoraExportResponse

SYSTEM_PROMPT = (
    "You are MyriadMind, an ultra-fast Minecraft multi-agent planner. "
    "Translate player chat and world context into structured Myriad contracts and tool actions."
)


def export_lora_dataset(
    traces: list[dict],
    output_dir: str,
    base_model: str = "Qwen/Qwen2.5-1.5B-Instruct",
) -> LoraExportResponse:
    out = pathlib.Path(output_dir)
    out.mkdir(parents=True, exist_ok=True)

    examples = []
    for t in traces:
        raw_text = str(t.get("raw_text", "")).strip()
        if not raw_text:
            continue
        assistant_obj = {
            "intent": t.get("intent_json", ""),
            "target_bot": t.get("target_bot"),
            "confidence": t.get("confidence", 1.0),
        }
        examples.append(
            {
                "messages": [
                    {"role": "system", "content": SYSTEM_PROMPT},
                    {"role": "user", "content": raw_text},
                    {"role": "assistant", "content": json.dumps(assistant_obj, ensure_ascii=False)},
                ]
            }
        )

    split_idx = max(1, int(len(examples) * 0.9)) if len(examples) > 1 else len(examples)
    train_examples = examples[:split_idx]
    val_examples = examples[split_idx:] if split_idx < len(examples) else examples[:1]

    train_path = out / "myriad_train.jsonl"
    val_path = out / "myriad_val.jsonl"
    train_path.write_text("\n".join(json.dumps(x) for x in train_examples) + ("\n" if train_examples else ""), encoding="utf-8")
    val_path.write_text("\n".join(json.dumps(x) for x in val_examples) + ("\n" if val_examples else ""), encoding="utf-8")

    axolotl_cfg = f"""base_model: {base_model}
model_type: AutoModelForCausalLM
tokenizer_type: AutoTokenizer
load_in_4bit: true
adapter: qlora
lora_r: 16
lora_alpha: 32
lora_dropout: 0.05
datasets:
  - path: {train_path}
    type: chat_template
val_set_size: 0.0
sequence_len: 1024
micro_batch_size: 4
gradient_accumulation_steps: 4
num_epochs: 3
learning_rate: 0.0002
output_dir: {out / 'checkpoints'}
"""
    cfg_path = out / "axolotl_lora.yml"
    cfg_path.write_text(axolotl_cfg, encoding="utf-8")

    modelfile_path = out / "Modelfile"
    modelfile_path.write_text(
        f"""FROM {base_model}
SYSTEM "{SYSTEM_PROMPT}"
PARAMETER temperature 0.1
PARAMETER num_ctx 2048
# After QLoRA merge/GGUF export, replace FROM above with ./myriad-nlu-q4_k_m.gguf
""",
        encoding="utf-8",
    )

    register_sh = out / "register_ollama.sh"
    register_sh.write_text(
        """#!/usr/bin/env bash
set -euo pipefail
# 1. Train LoRA: accelerate launch -m axolotl.cli.train axolotl_lora.yml
# 2. Convert merged weights to GGUF and register into local Ollama:
ollama create myriad-nlu -f Modelfile
""",
        encoding="utf-8",
    )
    register_sh.chmod(0o755)

    return LoraExportResponse(
        train_jsonl_path=str(train_path),
        val_jsonl_path=str(val_path),
        axolotl_config_path=str(cfg_path),
        total_examples=len(examples),
    )
