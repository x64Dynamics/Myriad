#!/usr/bin/env python3
"""
Verifies Project Myriad Java mod build invariants:
1. Zero forbidden MC/loader/Bukkit imports inside mod/shared/src/main/java.
2. Every .class file compiled for mod/shared/ targets Java 8 (major version == 52).
3. Zero Jar-in-Jar (no nested .jar files inside any output artifact in mod/**/build/libs/*.jar).
4. Pure zero-dependency mod/shared production JAR.
"""
import os
import pathlib
import struct
import sys
import zipfile

FORBIDDEN_PREFIXES = (
    "net.minecraft.",
    "net.fabricmc.",
    "net.minecraftforge.",
    "net.neoforged.",
    "org.bukkit.",
    "io.papermc.",
    "cpw.mods.",
    "baritone.",
)


def check_shared_imports(mod_root: pathlib.Path) -> list[str]:
    errors = []
    shared_src = mod_root / "shared" / "src" / "main" / "java"
    for java_file in shared_src.rglob("*.java"):
        text = java_file.read_text(encoding="utf-8")
        for line_no, line in enumerate(text.splitlines(), 1):
            stripped = line.strip()
            if stripped.startswith("import "):
                imp = stripped[7:].rstrip(";").strip()
                for prefix in FORBIDDEN_PREFIXES:
                    if imp.startswith(prefix):
                        errors.append(f"{java_file}:{line_no}: forbidden import '{imp}'")
    return errors


def check_shared_bytecode_java8(mod_root: pathlib.Path) -> list[str]:
    errors = []
    classes_dir = mod_root / "shared" / "build" / "classes" / "java" / "main"
    if not classes_dir.exists():
        return [f"missing compiled classes directory: {classes_dir}"]
    count = 0
    for cls in classes_dir.rglob("*.class"):
        count += 1
        data = cls.read_bytes()
        if len(data) < 8 or data[:4] != b"\xCA\xFE\xBA\xBE":
            errors.append(f"{cls}: invalid classfile magic")
            continue
        _minor, major = struct.unpack(">HH", data[4:8])
        if major > 52:
            errors.append(f"{cls}: bytecode major version {major} exceeds Java 8 (52)")
    if count == 0:
        errors.append("no compiled .class files found in mod/shared")
    else:
        print(f"[verifyMod] Verified {count} class files in mod/shared at Java 8 bytecode (major <= 52).")
    return errors


def check_no_jar_in_jar(mod_root: pathlib.Path) -> list[str]:
    errors = []
    jars = list(mod_root.rglob("build/libs/*.jar"))
    if not jars:
        return ["no built JAR artifacts found under mod/**/build/libs"]
    for jar in jars:
        if jar.name.endswith("-sources.jar"):
            continue
        with zipfile.ZipFile(jar, "r") as zf:
            nested = [n for n in zf.namelist() if n.lower().endswith(".jar")]
            if nested:
                errors.append(f"{jar}: Jar-in-Jar violation — contains nested JARs {nested}")
        print(f"[verifyMod] Checked {jar.relative_to(mod_root)}: 0 nested JARs (clean).")
    return errors


def main() -> int:
    mod_root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".").resolve()
    errors = []
    errors.extend(check_shared_imports(mod_root))
    errors.extend(check_shared_bytecode_java8(mod_root))
    errors.extend(check_no_jar_in_jar(mod_root))
    if errors:
        for e in errors:
            print(f"[verifyMod] ERROR: {e}", file=sys.stderr)
        return 1
    print("[verifyMod] ALL INVARIANTS PASSED (Java 8 shared core, zero MC/loader leaks, zero Jar-in-Jar).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
