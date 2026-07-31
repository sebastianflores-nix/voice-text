# Dev Notes

## Current Repo State

Recording is session-aware with Diagnostics; installed app is the source of truth. Latest build includes the new blue icon, pill without outline/shadow, centered “Transcribing”, and `.dmg` packaging now succeeds; app is copied to `/Applications/Voice Text.app`.

## Main Implementation Paths

Frontend:

- render overlay UI
- manage state transitions
- call native recording commands (sessionId-based)
- call transcription and clipboard commands
- load/save minimal settings
 - show live status line, timer, level; persist errors until dismiss

Native Rust:

- show/hide/position overlay
- register shortcut
- persist settings
- record microphone audio natively with capture validation + timeouts
- manage temp files and rotate recorder logs
- emit `recording://status|error|level|silence` per session
- invoke Python transcription sidecar (single engine) after WAV validation
- copy transcript to clipboard

Python sidecar:

- run `faster-whisper`
- transcribe one local file in `auto` / `en` / `es`
- return JSON back to Rust

## Important Files

- `src/main.ts`: overlay controller
- `src/lib/audioRecorder.ts`: frontend wrapper around native recording commands with sessionId
- `src/lib/api.ts`: typed Tauri bridge
- `src/lib/state.ts`: app types including recording status/error/diagnostics
- `src-tauri/src/lib.rs`: command registration and app bootstrap
- `src-tauri/src/recording.rs`: native recording with sessions, validation, diagnostics, logging
- `src-tauri/src/transcription.rs`: temp audio + Python sidecar invocation
- `src-tauri/src/settings.rs`: settings persistence
- `src-tauri/src/overlay.rs`: overlay positioning and visibility
- `src-tauri/Info.plist`: merged macOS bundle metadata for microphone access

## Commands

Run dev app:

```bash
npm run tauri dev
```

Build frontend: `npm run build`

Check Rust: `cd src-tauri && cargo check`

Build app/dmg: `npm run tauri build`

Check Python sidecars: `PYTHONPYCACHEPREFIX=/tmp/voice-to-text-pycache .venv/bin/python -m py_compile scripts/transcribe_file.py scripts/transcribe_smoke.py`

## Current Runtime Assumptions

- macOS-only
- `.venv/bin/python` exists
- `faster-whisper` is installed in that venv
- `small` model is already cached locally
- bundled app now includes `NSMicrophoneUsageDescription`
 - the installed app lives at `/Applications/Voice Text.app`

## Still Pending

- Manual mic/transcription QA in bundled app (permission prompt, level movement, stop, transcript, errors).
- Packaging strategy for Python runtime + model cache (still relies on `.venv/bin/python` and cached `small` model).
- Build warnings: `StreamHandle` dead_code; `ALLOWED_RECORDING_LENGTHS` unused.

## Watchouts

- Keep overlay window shadow disabled; leave pill without border/shadow to avoid visible outline.
- Do not reintroduce browser/webview recording.
- Do not add streaming, history, or auto-paste.
- Keep one engine only; keep recording layer native and stable.
- Diagnostics panel is the preferred way to surface failures.
