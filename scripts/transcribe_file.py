#!/usr/bin/env python3
"""Single-file faster-whisper adapter for the desktop app."""

from __future__ import annotations

import argparse
import json
import sys
import time
import warnings
from pathlib import Path

warnings.filterwarnings("ignore", category=RuntimeWarning)
warnings.filterwarnings(
    "ignore",
    message=r"urllib3 v2 only supports OpenSSL 1\.1\.1\+",
)

try:
    from urllib3.exceptions import NotOpenSSLWarning

    warnings.filterwarnings("ignore", category=NotOpenSSLWarning)
except Exception:  # noqa: BLE001 - optional dependency shape
    pass


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Transcribe one audio file with faster-whisper.")
    parser.add_argument("audio_path", nargs="?", help="Path to the local audio file.")
    parser.add_argument("--model", default="small")
    parser.add_argument("--language", default="auto", choices=["auto", "en", "es"])
    parser.add_argument("--device", default="auto")
    parser.add_argument("--compute-type", default="int8")
    parser.add_argument("--beam-size", default=1, type=int)
    parser.add_argument("--warm", action="store_true", help="Load the model and exit (no transcription).")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if not args.warm:
        if not args.audio_path:
            print("Audio path is required unless --warm is set.", file=sys.stderr)
            return 1
        audio_path = Path(args.audio_path).expanduser().resolve()
        if not audio_path.exists() or not audio_path.is_file():
            print(f"Audio file not found: {audio_path}", file=sys.stderr)
            return 1

    try:
        from faster_whisper import WhisperModel
    except ModuleNotFoundError:
        print(
            "faster-whisper is not installed in the project venv. "
            "Run `python -m pip install -r requirements.txt` first.",
            file=sys.stderr,
        )
        return 1

    def load_model(model_name: str, compute_type: str, device: str):
        return WhisperModel(
            model_name,
            device=device,
            compute_type=compute_type,
        )

    try:
        model_used = args.model
        compute_used = args.compute_type
        device_used = args.device

        try:
            model = load_model(model_used, compute_used, device_used)
        except Exception:
            # First fallback: keep requested model, force int8 on CPU.
            try:
                model = load_model(model_used, "int8", "cpu")
                compute_used = "int8"
                device_used = "cpu"
            except Exception:
                # Second fallback: small int8 cpu so we at least return something.
                model_used = "small"
                compute_used = "int8"
                device_used = "cpu"
                model = load_model(model_used, compute_used, device_used)

        if args.warm:
            # Just load the model to warm caches and exit.
            print(
                json.dumps(
                    {
                        "model": model_used,
                        "device": device_used,
                        "computeType": compute_used,
                        "transcriptionSeconds": 0.0,
                        "text": "",
                        "warm": True,
                    },
                    ensure_ascii=False,
                )
            )
            return 0

        started = time.perf_counter()
        segments, info = model.transcribe(
            str(audio_path),
            language=None if args.language == "auto" else args.language,
            beam_size=args.beam_size,
            vad_filter=False,
        )
        segment_list = list(segments)
        text = " ".join(segment.text.strip() for segment in segment_list).strip()
        transcription_seconds = time.perf_counter() - started
    except Exception as exc:  # noqa: BLE001 - CLI adapter should return readable errors
        print(str(exc), file=sys.stderr)
        return 1

    print(
        json.dumps(
            {
                "model": model_used,
                "detectedLanguage": getattr(info, "language", None),
                "languageProbability": getattr(info, "language_probability", None),
                "transcriptionSeconds": transcription_seconds,
                "text": text,
                "computeType": compute_used,
                "device": device_used,
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
