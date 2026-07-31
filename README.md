# Voice to Text Overlay

`Voice to Text Overlay` is a macOS-only Tauri desktop app for fast voice capture. The repo now includes a dedicated settings window plus a floating recording pill overlay:

- Tauri shell with a persistent floating overlay window
- separate Settings window
- global recording shortcut with a faster default: hold `Ctrl+Space` (push-to-talk)
- global settings shortcut with a native-feeling default: `Cmd+,`
- native Rust microphone recording on macOS
- local temp audio storage
- offline `faster-whisper` transcription through a Python sidecar
- clipboard copy of the transcript
- optional auto-paste after success
- persisted app settings for launch behavior, shortcuts, recording flow, and output
- stronger recovery paths for runtime/model/permission failures

## Current Scope

Implemented now:

- macOS-only desktop shell
- single-instance app behavior
- bottom-centered floating recording pill with the states `hidden -> permission/setup -> listening -> processing -> success/error -> hidden`
- real end-to-end local recording, transcription, and clipboard flow
- dedicated settings window that survives app restarts through persisted settings
- safer cleanup of stale temp recordings
- microphone bundle metadata for macOS app permission prompts
- launch-at-startup toggle
- menu-bar-only toggle that hides the Dock icon
- microphone source picker
- local cancel shortcut setting
- max recording length, stop-on-silence, and processing-state preferences

Still not solved:

- shipping the Python runtime and model cleanly inside a distributable build
- production packaging of the `faster-whisper` sidecar path
- full manual QA coverage of the live microphone flow on every target machine
- making auto-paste fully dependable on Macs that have not granted Accessibility permissions yet

## Run Locally

1. Install JavaScript dependencies:

   ```bash
   npm install
   ```

2. Create the Python environment and install transcription dependencies:

   ```bash
   python3 -m venv .venv
   source .venv/bin/activate
   python -m pip install -r requirements.txt
   ```

3. Cache the `small` faster-whisper model locally at least once while online.

   The easiest path is the smoke test documented in [docs/transcription-notes.md](docs/transcription-notes.md).

4. Start the app:

   ```bash
   npm run tauri dev
   ```

5. Trigger the overlay from anywhere with **hold `Ctrl+Space`** (push-to-talk).

6. Open Settings from anywhere with `Cmd+,`.

7. Speak while holding; release (or press `Enter`) to stop and transcribe.

## Settings Window

The app now uses a dedicated Settings window instead of an inline panel.

Sections:

- General
  - launch at startup
  - menu bar only
  - language selector (`auto`, `es`, `en`)
  - auto-copy
  - auto-paste
  - start/stop sound
- Shortcuts
  - open recording pill
  - cancel while pill is focused
  - open settings
- Recording
  - max recording length
  - stop on silence
  - show processing state
  - microphone source

## Floating Pill Behavior

- Hold `Ctrl+Space` to open the floating recording pill and start recording immediately.
- If microphone permission is available, native recording starts as soon as you hold.
- Release the shortcut (or press `Enter`) to stop and begin local transcription.
- The configured cancel shortcut dismisses the pill.
- Success auto-paste (when enabled) happens immediately; success/error states auto-dismiss.

The listening pill is intentionally minimal:

- close icon on the left
- animated waveform in the center
- coral stop button on the right

## Shortcut Presets

Recording pill (push-to-talk):

- `Ctrl + Space` (default)
- `Ctrl + Shift + Space`
- `Ctrl + Shift + V`
- `Cmd + Shift + Space`
- `Cmd + Shift + V`
- `Ctrl + Option + Space`
- `Cmd + Option + Space`

Settings:

- `Cmd + ,`
- `Ctrl + ,`
- `Cmd + Shift + ,`
- `Ctrl + Shift + ,`

Cancel while pill is focused:

- `Esc`
- `Cmd + .`
- `Ctrl + .`

## Verification Commands

Frontend build:

```bash
npm run build
```

Rust check:

```bash
cd src-tauri && cargo check
```

Full macOS app build:

```bash
npm run tauri build
```

Python sidecar syntax check:

```bash
PYTHONPYCACHEPREFIX=/tmp/voice-to-text-pycache .venv/bin/python -m py_compile scripts/transcribe_file.py scripts/transcribe_smoke.py
```

## Known Limitations

- The current runtime expects `.venv/bin/python` to exist.
- The current runtime expects the `small` model to already be cached locally for offline app use.
- Microphone capture now runs through a native Rust recording layer that writes local WAV files before transcription.
- The generated macOS bundle now includes `NSMicrophoneUsageDescription`, so macOS can prompt for microphone access in the real app bundle.
- Auto-paste is best effort and depends on macOS Accessibility permissions for simulated `Cmd+V`.
- Packaging/distribution is still blocked by how the Python sidecar and model are shipped together.
- The transparent overlay uses Tauri's `macOSPrivateApi` flag, which is appropriate for this utility app but not App Store compatible as-is.

## Honest Runtime Failure Cases

The app now surfaces recoverable overlay errors for:

- microphone permission denied
- empty or too-short recordings
- missing `.venv`
- missing local model cache
- sidecar launch/transcription failures
- shortcut registration conflicts
