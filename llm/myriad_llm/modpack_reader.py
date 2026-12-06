from __future__ import annotations

import json
import pathlib
import re
from .schemas import ExtractedModpackHint, GuideExtractResponse

PATCHOULI_FMT_RE = re.compile(r"\$\([^)]*\)")
MC_COLOR_RE = re.compile(r"[&§][0-9a-fk-or]")
ITEM_ID_RE = re.compile(r"\b[a-z0-9_]+:[a-z0-9_./]+\b")
SNBT_TITLE_RE = re.compile(r'title:\s*"([^"]+)"')
SNBT_ITEM_RE = re.compile(r'item:\s*"([a-z0-9_]+:[a-z0-9_./]+)"')
SNBT_DESC_RE = re.compile(r'description:\s*\[(.*?)\]', re.DOTALL)


def strip_formatting(text: str) -> str:
    return MC_COLOR_RE.sub("", PATCHOULI_FMT_RE.sub("", text)).strip()


def extract_patchouli_dir(root: pathlib.Path) -> GuideExtractResponse:
    hints: list[ExtractedModpackHint] = []
    for json_file in sorted(root.rglob("entries/**/*.json")):
        data = json.loads(json_file.read_text(encoding="utf-8"))
        title = strip_formatting(str(data.get("name", json_file.stem)))
        category = str(data.get("category", "general"))
        pages = data.get("pages", [])
        text_parts: list[str] = []
        refs: set[str] = set()
        machines: set[str] = set()
        for p in pages:
            if isinstance(p, dict):
                for key in ("text", "title", "recipe", "recipe2", "multiblock"):
                    val = p.get(key)
                    if isinstance(val, str):
                        clean = strip_formatting(val)
                        text_parts.append(clean)
                        for m in ITEM_ID_RE.findall(clean):
                            refs.add(m)
                            if any(w in m for w in ("furnace", "assembler", "crusher", "macerator", "reactor", "basin", "mixer")):
                                machines.add(m)
        hints.append(
            ExtractedModpackHint(
                title=title,
                category=category,
                machine_hints=sorted(machines),
                item_refs=sorted(refs),
                summary=" ".join(text_parts)[:400],
            )
        )
    return GuideExtractResponse(hints=hints, quest_count=len(hints))


def extract_ftbquests_dir(root: pathlib.Path) -> GuideExtractResponse:
    hints: list[ExtractedModpackHint] = []
    for snbt_file in sorted(root.rglob("*.snbt")):
        raw = snbt_file.read_text(encoding="utf-8", errors="ignore")
        title_m = SNBT_TITLE_RE.search(raw)
        title = strip_formatting(title_m.group(1)) if title_m else snbt_file.stem
        items = sorted(set(SNBT_ITEM_RE.findall(raw)))
        desc_m = SNBT_DESC_RE.search(raw)
        summary = strip_formatting(desc_m.group(1).replace('"', ""))[:400] if desc_m else ""
        machines = [i for i in items if any(w in i for w in ("furnace", "macerator", "compressor", "assembler", "coke", "boiler"))]
        hints.append(
            ExtractedModpackHint(
                title=title,
                category="ftbquests",
                machine_hints=machines,
                item_refs=items,
                summary=summary,
            )
        )
    return GuideExtractResponse(hints=hints, quest_count=len(hints))


def extract_modpack_guide(source_path: str, kind: str = "auto") -> GuideExtractResponse:
    root = pathlib.Path(source_path)
    if not root.exists():
        return GuideExtractResponse(hints=[], quest_count=0)
    if kind == "patchouli" or (kind == "auto" and any(root.rglob("entries/**/*.json"))):
        return extract_patchouli_dir(root)
    return extract_ftbquests_dir(root)
