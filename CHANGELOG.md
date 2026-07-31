# Changelog

## 2026-03-28

### Added

- New blue walkie app icon; regenerated all platform icon assets (`tauri icon`).

### Changed

- Processing state pill: centered “Transcribing”, no animated dots; spinner stays on right.
- Removed pill shadow/outline; disabled overlay window shadow to eliminate macOS border halo.
- `tauri.conf.json` now references `icons/icon.png`; overlay window shadow off.

### Verification

- `npm run build`
- `npm run tauri build` (app + dmg succeeded)
- Copied app to `/Applications/Voice Text.app`

### Open

- Warnings: `StreamHandle` dead_code; `ALLOWED_RECORDING_LENGTHS` unused.
- Manual mic/transcription QA on target Mac still pending.
- Packaging still depends on `.venv/bin/python` + cached `small` model.

## 2026-03-27

### Added

- native Rust microphone recording backed by local WAV capture
- macOS `NSMicrophoneUsageDescription` bundle metadata via `src-tauri/Info.plist`
- regenerated `.app` and `.dmg` bundles with the new microphone configuration

### Changed

- recording no longer depends on webview `MediaRecorder`
- frontend recording flow now calls native Tauri commands
- the existing overlay/settings/transcription flow stayed intact
- docs now reflect the native recording architecture and current packaging reality

### Dependencies

- added Rust crates: `cpal`, `hound`

### Verification

- `npm run build` passed
- `cargo check` passed
- Python sidecar compilation passed
- `npm run tauri build` passed
- `npm run tauri dev` started successfully

### Open

- still need manual end-to-end mic QA on the target Mac
- packaging is still blocked by the Python runtime + model cache requirements
