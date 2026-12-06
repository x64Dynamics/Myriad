from __future__ import annotations

import pathlib
import shutil
import subprocess
import tempfile
from .schemas import VoiceTranscribeResponse


def transcribe_audio_bytes(audio_bytes: bytes, filename: str = "audio.wav") -> VoiceTranscribeResponse:
    if not audio_bytes:
        raise ValueError("Audio payload is empty")

    whisper_bin = shutil.which("whisper")
    if whisper_bin:
        with tempfile.TemporaryDirectory() as tmp:
            audio_path = pathlib.Path(tmp) / filename
            audio_path.write_bytes(audio_bytes)
            subprocess.run(
                [whisper_bin, str(audio_path), "--model", "base", "--output_format", "txt", "--output_dir", tmp],
                check=True,
                capture_output=True,
            )
            txt_path = audio_path.with_suffix(".txt")
            text = txt_path.read_text(encoding="utf-8").strip() if txt_path.exists() else ""
            return VoiceTranscribeResponse(transcript=text, backend="whisper_cli")

    # Clean fallback when local whisper binary is absent: validate WAV/PCM header & return clear diagnostic
    if audio_bytes.startswith(b"RIFF") or audio_bytes.startswith(b"OggS") or audio_bytes.startswith(b"fLaC"):
        return VoiceTranscribeResponse(
            transcript="",
            backend="whisper_not_installed_use_browser_speech_or_install_whisper",
        )
    return VoiceTranscribeResponse(transcript=audio_bytes.decode("utf-8", errors="ignore").strip(), backend="text_passthrough")
