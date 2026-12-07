from __future__ import annotations

import re

_ITEM_ALIASES: list[tuple[str, str]] = sorted(
    [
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
    ],
    key=lambda kv: -len(kv[0]),
)


def extract_coords(prompt_text: str) -> tuple[float, float, float] | None:
    nums = re.findall(r"-?\d+(?:\.\d+)?", prompt_text)
    if len(nums) >= 3:
        return float(nums[-3]), float(nums[-2]), float(nums[-1])
    return None


def extract_qty(prompt_text: str) -> int | None:
    lowered = prompt_text.lower()
    if "half stack" in lowered or "half a stack" in lowered:
        return 32
    if "a stack" in lowered:
        return 64
    match = re.search(r"\b(\d+)\b", lowered)
    if match:
        qty_val = int(match.group(1))
        if 1 <= qty_val <= 4096:
            return qty_val
    return None


def extract_resource(lowered: str) -> str:
    for phrase, canonical in _ITEM_ALIASES:
        if phrase in lowered:
            return canonical
    return "minecraft:oak_log"
