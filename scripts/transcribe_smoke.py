#!/usr/bin/env python3
"""Minimal faster-whisper smoke test and benchmark for local audio files."""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path
from typing import Any


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run a small offline faster-whisper transcription smoke test."
    )
    parser.add_argument(
        "audio_files",
        nargs="+",
        help="One or more local audio files to transcribe.",
    )
    parser.add_argument(
        "--model",
        default="small",
        help="Whisper model size or local model path. Default: small",
    )
    parser.add_argument(
        "--language",
        default="auto",
        help="Language hint for all inputs. Use auto, es, or en. Default: auto",
    )
    parser.add_argument(
        "--compute-type",
        default="int8",
        help="CTranslate2 compute type. Default: int8",
    )
    parser.add_argument(
        "--device",
        default="cpu",
        help="Inference device. Default: cpu",
    )
    parser.add_argument(
        "--beam-size",
        type=int,
        default=5,
        help="Beam size for transcription. Default: 5",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON only.",
    )
    return parser.parse_args()


def validate_audio_files(paths: list[str]) -> list[Path]:
    resolved: list[Path] = []
    for raw in paths:
        path = Path(raw).expanduser().resolve()
        if not path.exists():
            raise FileNotFoundError(f"Audio file not found: {path}")
        if not path.is_file():
            raise FileNotFoundError(f"Audio path is not a file: {path}")
        resolved.append(path)
    return resolved


def load_model(args: argparse.Namespace):
    try:
        from faster_whisper import WhisperModel
    except ModuleNotFoundError as exc:
        raise RuntimeError(
            "faster-whisper is not installed. Activate the venv and run "
            "`python -m pip install -r requirements.txt` first."
        ) from exc

    started = time.perf_counter()
    model = WhisperModel(
        args.model,
        device=args.device,
        compute_type=args.compute_type,
    )
    return model, time.perf_counter() - started


def transcribe_file(model: Any, audio_path: Path, args: argparse.Namespace) -> dict[str, Any]:
    transcription_started = time.perf_counter()

    segments, info = model.transcribe(
        str(audio_path),
        language=None if args.language == "auto" else args.language,
        beam_size=args.beam_size,
        vad_filter=True,
    )
    segment_list = list(segments)
    transcript = " ".join(segment.text.strip() for segment in segment_list).strip()

    transcription_seconds = time.perf_counter() - transcription_started

    return {
        "audio_path": str(audio_path),
        "language_hint": args.language,
        "detected_language": getattr(info, "language", None),
        "language_probability": getattr(info, "language_probability", None),
        "duration_seconds": getattr(info, "duration", None),
        "transcription_seconds": transcription_seconds,
        "segment_count": len(segment_list),
        "text": transcript,
    }


def main() -> int:
    args = parse_args()

    try:
        audio_files = validate_audio_files(args.audio_files)
        model, model_load_seconds = load_model(args)
    except Exception as exc:  # noqa: BLE001 - this is a CLI spike script
        print(f"error: {exc}", file=sys.stderr)
        return 1

    results = [
        transcribe_file(model, audio_path=audio_path, args=args) for audio_path in audio_files
    ]

    payload = {
        "model": args.model,
        "device": args.device,
        "compute_type": args.compute_type,
        "beam_size": args.beam_size,
        "model_load_seconds": model_load_seconds,
        "results": results,
    }

    if args.json:
        print(json.dumps(payload, indent=2, ensure_ascii=False))
        return 0

    print(f"Model: {payload['model']}")
    print(f"Device: {payload['device']}")
    print(f"Compute type: {payload['compute_type']}")
    print(f"Model load: {payload['model_load_seconds']:.3f}s")

    for index, result in enumerate(results, start=1):
        print("")
        print(f"[{index}] {result['audio_path']}")
        print(
            "Detected language: "
            f"{result['detected_language']} "
            f"(p={result['language_probability']})"
        )
        print(f"Audio duration: {result['duration_seconds']}")
        print(f"Transcription time: {result['transcription_seconds']:.3f}s")
        print(f"Segments: {result['segment_count']}")
        print("Transcript:")
        print(result["text"])

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
