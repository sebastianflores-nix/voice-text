export type OverlayPhase =
  | 'hidden'
  | 'permission'
  | 'listening'
  | 'processing'
  | 'success'
  | 'error';

export interface BootstrapStatus {
  currentShortcut: string;
  settingsShortcut: string;
  shortcutError: string | null;
}

export type LanguageMode = 'auto' | 'en' | 'es';

export interface AppSettings {
  launchAtStartup: boolean;
  menuBarOnly: boolean;
  languageMode: LanguageMode;
  autoCopy: boolean;
  autoPaste: boolean;
  startStopSound: boolean;
  showFloatingIcon: boolean;
  openRecordingShortcut: string;
  cancelShortcut: string;
  openSettingsShortcut: string;
  maxRecordingLengthSeconds: number;
  stopOnSilence: boolean;
  showProcessingState: boolean;
  microphoneSource: string;
}

export interface MicrophoneDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export type MicrophonePermissionStatus =
  | 'notDetermined'
  | 'restricted'
  | 'denied'
  | 'authorized'
  | 'unknown';

export interface StoredRecording {
  audioPath: string;
  byteCount: number;
  durationMs: number;
}

export interface RecordingSessionStart {
  sessionId: string;
}

export interface TranscriptionResult {
  model: string;
  detectedLanguage: string | null;
  languageProbability: number | null;
  transcriptionSeconds: number;
  text: string;
}

export type RecordingStatusState =
  | 'requestingPermission'
  | 'starting'
  | 'listening'
  | 'stopping'
  | 'finalizing'
  | 'transcribing'
  | 'done'
  | 'error'
  | 'cancelled';

export interface RecordingStatusPayload {
  sessionId: string;
  state: RecordingStatusState;
  message: string | null;
  elapsedMs: number | null;
}

export type RecordingErrorType =
  | 'permissionError'
  | 'deviceError'
  | 'captureTimeout'
  | 'emptyAudio'
  | 'wavFinalizeError'
  | 'transcriptionError'
  | 'sidecarUnavailable';

export interface RecordingErrorPayload {
  sessionId: string;
  errorType: RecordingErrorType;
  message: string;
}

export interface RecordingLevelPayload {
  sessionId: string;
  level: number;
  elapsedMs: number;
}

export interface RecorderDiagnostics {
  permissionStatus: MicrophonePermissionStatus;
  selectedInputId: string;
  selectedInputName: string;
  activeSessionId: string | null;
  lastStatus: RecordingStatusPayload | null;
  lastError: RecordingErrorPayload | null;
  logPath: string;
}

export interface MicrophoneTestResult {
  ok: boolean;
  sessionId: string;
  message: string;
}

export interface FocusProbeResult {
  status: 'ok' | 'error' | 'unknown';
  bundleId: string | null;
  role: string | null;
  subrole: string | null;
  editable: boolean | null;
  isText: boolean;
  error: string | null;
}

export interface FocusProbeAxResult {
  status: 'ok' | 'error';
  bundleId: string | null;
  role: string | null;
  subrole: string | null;
  editable: boolean | null;
  isText: boolean;
  error: string | null;
}

export interface OverlayViewModel {
  phase: OverlayPhase;
  headline: string;
  detail: string;
  transcript: string;
  transcriptLabel: string;
  primaryAction: string | null;
  secondaryAction: string | null;
  showSpinner: boolean;
  showDot: boolean;
}

export const INITIAL_BOOTSTRAP_STATUS: BootstrapStatus = {
  currentShortcut: 'CTRL+SHIFT+SPACE',
  settingsShortcut: 'CMD+COMMA',
  shortcutError: null,
};

export const INITIAL_APP_SETTINGS: AppSettings = {
  launchAtStartup: true,
  menuBarOnly: false,
  languageMode: 'auto',
  autoCopy: true,
  autoPaste: true,
  startStopSound: true,
  showFloatingIcon: true,
  openRecordingShortcut: 'CTRL+SPACE',
  cancelShortcut: 'ESC',
  openSettingsShortcut: 'CMD+COMMA',
  maxRecordingLengthSeconds: Number.MAX_SAFE_INTEGER,
  stopOnSilence: false,
  showProcessingState: true,
  microphoneSource: 'system-default',
};

export const RECORDING_SHORTCUT_OPTIONS = [
  { value: 'CTRL+SPACE', label: 'Ctrl + Space (push-to-talk)' },
  { value: 'SHIFT', label: 'Hold Shift (push-to-talk)' },
  { value: 'CTRL+SHIFT+SPACE', label: 'Ctrl + Shift + Space' },
  { value: 'CTRL+SHIFT+KEYV', label: 'Ctrl + Shift + V' },
  { value: 'CMD+SHIFT+SPACE', label: 'Cmd + Shift + Space' },
  { value: 'CMD+SHIFT+KEYV', label: 'Cmd + Shift + V' },
  { value: 'CTRL+ALT+SPACE', label: 'Ctrl + Option + Space' },
  { value: 'CMD+ALT+SPACE', label: 'Cmd + Option + Space' },
] as const;

export const SETTINGS_SHORTCUT_OPTIONS = [
  { value: 'CMD+COMMA', label: 'Cmd + ,' },
  { value: 'CTRL+COMMA', label: 'Ctrl + ,' },
  { value: 'CMD+SHIFT+COMMA', label: 'Cmd + Shift + ,' },
  { value: 'CTRL+SHIFT+COMMA', label: 'Ctrl + Shift + ,' },
] as const;

export const CANCEL_SHORTCUT_OPTIONS = [
  { value: 'ESC', label: 'Esc' },
  { value: 'CMD+PERIOD', label: 'Cmd + .' },
  { value: 'CTRL+PERIOD', label: 'Ctrl + .' },
] as const;

export const LANGUAGE_OPTIONS: Array<{ value: LanguageMode; label: string }> = [
  { value: 'auto', label: 'Auto' },
  { value: 'es', label: 'Spanish' },
  { value: 'en', label: 'English' },
];

export const RECORDING_LENGTH_OPTIONS = [
  { value: 15, label: '15 seconds' },
  { value: 30, label: '30 seconds' },
  { value: 45, label: '45 seconds' },
  { value: 60, label: '60 seconds' },
];
