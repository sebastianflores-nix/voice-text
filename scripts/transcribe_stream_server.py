#!/usr/bin/env python3
"""Persistent streaming server for faster-whisper (low-latency).

Protocol: JSON Lines over stdin/stdout.

Commands:
  {"id": "...", "cmd": "start", "sessionId": "...", "language": "auto|en|es"}
  {"id": "...", "cmd": "audio", "sessionId": "...", "chunkB64": "...", "eof": false}
  {"id": "...", "cmd": "stop", "sessionId": "..."}
  {"id": "...", "cmd": "ping"}

Responses (per request):
  {"id": "...", "ok": true}
  {"id": "...", "ok": true, "partial": "text", "transcriptionSeconds": 0.42}  # partial on audio
  {"id": "...", "ok": true, "text": "...", "detectedLanguage": "...", "languageProbability": 0.9, "transcriptionSeconds": 1.23, "model": "small", "device": "cpu", "computeType": "int8"}
  {"id": "...", "ok": false, "error": "..."}

Notes:
- For simplicity we currently buffer all audio per session and transcribe on stop.
- Audio chunks are expected as raw PCM16LE mono @16kHz encoded in base64.
"""

from __future__ import annotations

import argparse
import base64
import json
import sys
import time
import warnings
import wave
from pathlib import Path
from typing import Dict

warnings.filterwarnings("ignore", category=RuntimeWarning)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Streaming faster-whisper server")
    parser.add_argument("--model", default="tiny")
    parser.add_argument("--language", default="auto", choices=["auto", "en", "es"])
    parser.add_argument("--device", default="cpu")
    parser.add_argument("--compute-type", default="int8")
    parser.add_argument("--beam-size", default=1, type=int)
    return parser.parse_args()


def load_model(model_name: str, compute_type: str, device: str):
    from faster_whisper import WhisperModel

    return WhisperModel(model_name, device=device, compute_type=compute_type)


def ensure_model(args):
    try:
        model = load_model(args.model, args.compute_type, args.device)
        return model, args.model, args.compute_type, args.device
    except Exception:
        try:
            model = load_model(args.model, "int8", "cpu")
            return model, args.model, "int8", "cpu"
        except Exception:
            model = load_model("small", "int8", "cpu")
            return model, "small", "int8", "cpu"


def pcm16_to_wav_bytes(pcm: bytes, sample_rate: int = 16_000) -> bytes:
    import io

    buf = io.BytesIO()
    with wave.open(buf, "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(sample_rate)
        wf.writeframes(pcm)
    return buf.getvalue()


def transcribe_bytes(model, pcm: bytes, language: str, beam_size: int):
    import tempfile

    wav_bytes = pcm16_to_wav_bytes(pcm)
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=True) as tmp:
        tmp.write(wav_bytes)
        tmp.flush()
        started = time.perf_counter()
        segments, info = model.transcribe(
            tmp.name,
            language=None if language == "auto" else language,
            beam_size=beam_size,
            vad_filter=False,
        )
    text = " ".join(seg.text.strip() for seg in segments).strip()
    return {
        "text": text,
        "detectedLanguage": getattr(info, "language", None),
        "languageProbability": getattr(info, "language_probability", None),
        "transcriptionSeconds": time.perf_counter() - started,
    }


def main() -> int:
    args = parse_args()

    try:
        model, model_used, compute_used, device_used = ensure_model(args)
    except Exception as exc:  # noqa: BLE001
        print(json.dumps({"id": None, "ok": False, "error": f"Failed to load model: {exc}"}), flush=True)
        return 1

    sessions: Dict[str, bytearray] = {}
    session_lang: Dict[str, str] = {}

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
            req_id = req.get("id")
            cmd = req.get("cmd")

            if cmd == "ping":
                print(json.dumps({"id": req_id, "ok": True, "pong": True}), flush=True)
                continue

            if cmd == "start":
                sid = req.get("sessionId")
                if not sid:
                    raise ValueError("sessionId is required for start")
                sessions[sid] = bytearray()
                session_lang[sid] = req.get("language", args.language)
                print(json.dumps({"id": req_id, "ok": True}), flush=True)
                continue

            if cmd == "audio":
                sid = req.get("sessionId")
                if sid not in sessions:
                    raise ValueError("unknown session")
                chunk_b64 = req.get("chunkB64")
                if not chunk_b64:
                    raise ValueError("chunkB64 missing")
                sessions[sid].extend(base64.b64decode(chunk_b64))
                try:
                    partial = transcribe_bytes(
                        model,
                        bytes(sessions[sid]),
                        session_lang.get(sid, args.language),
                        args.beam_size,
                    )
                    print(
                        json.dumps(
                            {
                                "id": req_id,
                                "ok": True,
                                "partial": partial.get("text", ""),
                                "transcriptionSeconds": partial.get("transcriptionSeconds"),
                            },
                            ensure_ascii=False,
                        ),
                        flush=True,
                    )
                except Exception as exc:  # noqa: BLE001
                    print(json.dumps({"id": req_id, "ok": False, "error": str(exc)}), flush=True)
                continue

            if cmd == "stop":
                sid = req.get("sessionId")
                if sid not in sessions:
                    raise ValueError("unknown session")
                pcm = bytes(sessions.pop(sid))
                result = transcribe_bytes(
                    model,
                    pcm,
                    session_lang.pop(sid, req.get("language", args.language)),
                    args.beam_size,
                )
                result.update(
                    {
                        "id": req_id,
                        "ok": True,
                        "model": model_used,
                        "computeType": compute_used,
                        "device": device_used,
                    }
                )
                print(json.dumps(result, ensure_ascii=False), flush=True)
                continue

            raise ValueError(f"unknown cmd {cmd}")
        except Exception as exc:  # noqa: BLE001
            resp = {"id": req_id if "req_id" in locals() else None, "ok": False, "error": str(exc)}
            print(json.dumps(resp), flush=True)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
