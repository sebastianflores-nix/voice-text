import { invoke } from '@tauri-apps/api/core';

import type {
  AppSettings,
  BootstrapStatus,
  LanguageMode,
  MicrophoneDevice,
  MicrophoneTestResult,
  MicrophonePermissionStatus,
  RecorderDiagnostics,
  RecordingSessionStart,
  FocusProbeResult,
  FocusProbeAxResult,
  StoredRecording,
  TranscriptionResult,
} from './state';

export function getBootstrapStatus(): Promise<BootstrapStatus> {
  return invoke<BootstrapStatus>('get_bootstrap_status');
}

export function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>('get_settings');
}

export function showSettingsWindow(): Promise<void> {
  return invoke('show_settings_window');
}

export function showRecordingOverlay(): Promise<void> {
  return invoke('show_recording_overlay');
}

export function hideOverlay(): Promise<void> {
  return invoke('hide_overlay');
}

export function showFloatingIcon(): Promise<void> {
  return invoke('show_floating_icon');
}

export function hideFloatingIcon(): Promise<void> {
  return invoke('hide_floating_icon');
}

export function disableFloatingIcon(): Promise<AppSettings> {
  return invoke<AppSettings>('disable_floating_icon');
}

export function emitOverlayShortcutRelease(): Promise<void> {
  return invoke('emit_overlay_shortcut_release');
}

export function copyText(text: string): Promise<void> {
  return invoke('copy_text', { text });
}

export function pasteClipboard(): Promise<void> {
  return invoke('paste_clipboard');
}

export function simulateTyping(text: string): Promise<void> {
  return invoke('simulate_typing', { text });
}

export function openMicrophonePrivacySettings(): Promise<void> {
  return invoke('open_microphone_privacy_settings');
}

export function listMicrophoneSources(): Promise<MicrophoneDevice[]> {
  return invoke<MicrophoneDevice[]>('list_microphone_sources');
}

export function getMicrophonePermissionStatus(): Promise<MicrophonePermissionStatus> {
  return invoke<MicrophonePermissionStatus>('get_microphone_permission_status');
}

export function getRecorderDiagnostics(): Promise<RecorderDiagnostics> {
  return invoke<RecorderDiagnostics>('get_recorder_diagnostics');
}

export function checkTextFocus(): Promise<FocusProbeResult> {
  return invoke<FocusProbeResult>('check_text_focus');
}

export function checkTextFocusAx(): Promise<FocusProbeAxResult> {
  return invoke<FocusProbeAxResult>('check_text_focus_ax');
}

export function insertTextViaAccessibility(text: string): Promise<void> {
  return invoke('insert_text_via_accessibility', { text });
}

export function runMicrophoneTest(): Promise<MicrophoneTestResult> {
  return invoke<MicrophoneTestResult>('run_microphone_test');
}

export function saveRecordingAudio(
  bytes: Uint8Array,
  extension: string,
): Promise<StoredRecording> {
  return invoke<StoredRecording>('save_recording_audio', {
    bytes: Array.from(bytes),
    extension,
  });
}

export function startNativeRecording(): Promise<RecordingSessionStart> {
  return invoke<RecordingSessionStart>('start_native_recording');
}

export function finishNativeRecording(sessionId: string): Promise<StoredRecording> {
  return invoke<StoredRecording>('finish_native_recording', { sessionId });
}

export function cancelNativeRecording(sessionId: string): Promise<void> {
  return invoke('cancel_native_recording', { sessionId });
}

export function transcribeAudio(
  sessionId: string,
  audioPath: string,
  language: LanguageMode,
): Promise<TranscriptionResult> {
  return invoke<TranscriptionResult>('transcribe_audio', {
    sessionId,
    audioPath,
    language,
  });
}

export function saveSettings(settings: AppSettings): Promise<AppSettings> {
  return invoke<AppSettings>('save_settings', {
    settings,
  });
}
