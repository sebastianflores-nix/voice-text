#!/usr/bin/env python3
"""Persistent faster-whisper server for low-latency desktop use.

Reads JSON lines on stdin and writes JSON responses on stdout.
Request schema:
  {"id": "uuid", "audioPath": "/abs/path.wav", "language": "auto|en|es", "beamSize": 3}

Responses:
  success: {"id": ..., "ok": true, "text": str, "model": str, "device": str, "computeType": str, "detectedLanguage": str|null, "languageProbability": float|null, "transcriptionSeconds": float}
  error:   {"id": ..., "ok": false, "error": str}
"""

from __future__ import annotations

import argparse
import json
import sys
import time
import warnings
from pathlib import Path

warnings.filterwarnings("ignore", category=RuntimeWarning)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Persistent faster-whisper server")
    parser.add_argument("--model", default="small")
    parser.add_argument("--language", default="auto", choices=["auto", "en", "es"])
    parser.add_argument("--device", default="mps")
    parser.add_argument("--compute-type", default="int8")
    parser.add_argument("--beam-size", default=1, type=int)
    return parser.parse_args()


def load_model(model_name: str, compute_type: str, device: str):
    from faster_whisper import WhisperModel

    return WhisperModel(model_name, device=device, compute_type=compute_type)


def ensure_model(args):
    # Try requested configuration, then int8 cpu. (We avoid repeated network fetch attempts offline.)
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


def transcribe(model, req, defaults):
    audio_path = Path(req.get("audioPath", "")).expanduser()
    if not audio_path.exists():
        return {"ok": False, "error": f"Audio file not found: {audio_path}"}

    language = req.get("language", defaults["language"])
    language_arg = None if language == "auto" else language
    beam_size = int(req.get("beamSize", defaults["beam_size"]))

    started = time.perf_counter()
    segments, info = model.transcribe(
        str(audio_path), language=language_arg, beam_size=beam_size, vad_filter=False
    )
    text = " ".join(seg.text.strip() for seg in segments).strip()
    return {
        "ok": True,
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

    defaults = {
        "language": args.language,
        "beam_size": args.beam_size,
        "model": model_used,
        "computeType": compute_used,
        "device": device_used,
    }

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
            req_id = req.get("id")
            if req.get("kind") == "ping":
                print(json.dumps({"id": req_id, "ok": True, "pong": True}), flush=True)
                continue
            result = transcribe(model, req, defaults)
            result.update({
                "id": req_id,
                "model": defaults["model"],
                "computeType": defaults["computeType"],
                "device": defaults["device"],
            })
            print(json.dumps(result, ensure_ascii=False), flush=True)
        except Exception as exc:  # noqa: BLE001
            resp = {"id": req_id if 'req_id' in locals() else None, "ok": False, "error": str(exc)}
            print(json.dumps(resp), flush=True)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
