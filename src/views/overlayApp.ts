import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';

import {
  copyText,
  getBootstrapStatus,
  getSettings,
  checkTextFocusAx,
  hideOverlay,
  insertTextViaAccessibility,
  pasteClipboard,
  transcribeAudio,
  simulateTyping,
} from '../lib/api';
import { BrowserAudioRecorder } from '../lib/audioRecorder';
import { playInterfaceChime } from '../lib/sound';
import {
  INITIAL_APP_SETTINGS,
  INITIAL_BOOTSTRAP_STATUS,
  type AppSettings,
  type BootstrapStatus,
  type OverlayPhase,
  type RecordingErrorPayload,
  type RecordingErrorType,
  type RecordingLevelPayload,
  type RecordingStatusPayload,
} from '../lib/state';

const MIN_RECORDING_MS = 300;
const SUCCESS_DISMISS_DELAY_MS = 0;

export class OverlayController {
  private readonly currentWindow = getCurrentWindow();
  private bootstrapStatus: BootstrapStatus = INITIAL_BOOTSTRAP_STATUS;
  private settings: AppSettings = INITIAL_APP_SETTINGS;
  private phase: OverlayPhase = 'hidden';
  private feedbackMessage = '';
  private accessibilityHint = '';
  private sequenceId = 0;
  private timers = new Set<number>();
  private activeRecorder: BrowserAudioRecorder | null = null;
  private currentSessionId: string | null = null;
  private meterLevel = 0.12;
  private elapsedMs = 0;
  private processingWasHidden = false;
  private interactionsRegistered = false;
  private lastShell: HTMLElement | null = null;

  constructor(private readonly root: HTMLElement) {}

  async init(): Promise<void> {
    await this.loadInitialState();
    this.registerKeyboardShortcuts();
    this.registerInteractionHandlers();
    await this.registerBackendListeners();

    if (this.bootstrapStatus.shortcutError) {
      this.phase = 'error';
      this.feedbackMessage = 'Shortcut unavailable';
      this.accessibilityHint = this.bootstrapStatus.shortcutError;
    }

    this.render();
  }

  private async loadInitialState(): Promise<void> {
    const [bootstrapStatusResult, settingsResult] = await Promise.allSettled([
      getBootstrapStatus(),
      getSettings(),
    ]);

    if (bootstrapStatusResult.status === 'fulfilled') {
      this.bootstrapStatus = bootstrapStatusResult.value;
    } else {
      this.bootstrapStatus = {
        ...INITIAL_BOOTSTRAP_STATUS,
        shortcutError: `Could not read app bootstrap state: ${this.normalizeError(
          bootstrapStatusResult.reason,
        )}`,
      };
    }

    if (settingsResult.status === 'fulfilled') {
      this.settings = settingsResult.value;
    }
  }

  private registerKeyboardShortcuts(): void {
    window.addEventListener('keydown', (event) => {
      if (this.matchesShortcut(event, this.settings.cancelShortcut)) {
        event.preventDefault();
        void this.dismissOverlay();
        return;
      }

      if (event.key === 'Enter' && this.phase === 'listening') {
        event.preventDefault();
        void this.finishRecording();
      }
    });
  }

  private registerInteractionHandlers(): void {
    if (this.interactionsRegistered) {
      return;
    }

    this.interactionsRegistered = true;

    this.root.addEventListener('click', (event) => {
      const target = event.target as HTMLElement | null;
      const action = target?.closest<HTMLElement>('[data-action]')?.dataset.action;

      if (!action) {
        return;
      }

      event.preventDefault();

      switch (action) {
        case 'cancel':
        case 'dismiss':
          void this.dismissOverlay();
          break;
        case 'stop':
          void this.finishRecording();
          break;
      }
    });
  }

  private async registerBackendListeners(): Promise<void> {
    await listen('overlay://triggered', () => {
      void this.beginRecordingSession();
    });

    await listen('overlay://hidden', () => {
      this.resetToHidden();
    });

    await listen<AppSettings>('settings://updated', (event) => {
      this.settings = event.payload;
      this.render();
    });

    await listen<RecordingStatusPayload>('recording://status', (event) => {
      if (!this.isActiveSession(event.payload.sessionId)) {
        return;
      }

      this.handleNativeStatus(event.payload);
    });

    await listen<RecordingErrorPayload>('recording://error', (event) => {
      if (!this.isActiveSession(event.payload.sessionId)) {
        return;
      }

      void this.handleNativeError(event.payload);
    });

    await listen<RecordingLevelPayload>('recording://level', (event) => {
      if (!this.isActiveSession(event.payload.sessionId) || this.phase !== 'listening') {
        return;
      }

      this.meterLevel = event.payload.level;
      this.elapsedMs = event.payload.elapsedMs;
      this.updateWaveLevel();
    });

    await listen<string>('recording://silence', (event) => {
      if (
        this.phase === 'listening' &&
        this.settings.stopOnSilence &&
        this.isActiveSession(event.payload)
      ) {
        void this.finishRecording();
      }
    });

    await listen('overlay://shortcut_release', () => {
      if (this.phase === 'listening') {
        void this.finishRecording();
      }
    });
  }

  private async beginRecordingSession(): Promise<void> {
    const currentSequence = this.startFreshSequence();
    this.currentSessionId = null;

    if (this.bootstrapStatus.shortcutError) {
      this.showError('Shortcut unavailable', this.bootstrapStatus.shortcutError);
      return;
    }

    this.phase = 'permission';
    this.feedbackMessage = 'Requesting microphone';
    this.accessibilityHint = 'Preparing native microphone capture for a new recording session.';
    this.elapsedMs = 0;
    this.meterLevel = 0.12;
    this.render();

    try {
      const recorder = await BrowserAudioRecorder.start();
      if (currentSequence !== this.sequenceId) {
        recorder.cancel();
        return;
      }

      this.activeRecorder = recorder;
      this.currentSessionId = recorder.sessionId;
      this.phase = 'listening';
      this.feedbackMessage = 'Listening';
      this.accessibilityHint =
        'Recording locally. Press Enter to stop, or press your cancel shortcut to dismiss.';
      this.elapsedMs = 0;
      this.meterLevel = 0.18;
      this.render();

      if (this.settings.startStopSound) {
        void playInterfaceChime('start');
      }
    } catch (error) {
      if (currentSequence !== this.sequenceId) {
        return;
      }

      this.showError('Microphone unavailable', this.describeMicrophoneError(error));
    }
  }

  private async finishRecording(): Promise<void> {
    if (this.phase !== 'listening' || !this.activeRecorder) {
      return;
    }

    const currentSequence = this.sequenceId;
    const activeRecorder = this.activeRecorder;
    const sessionId = activeRecorder.sessionId;
    this.activeRecorder = null;
    this.clearTimers();

    if (this.settings.startStopSound) {
      void playInterfaceChime('stop');
    }

    this.phase = 'processing';
    this.feedbackMessage = 'Transcribing...';
    this.accessibilityHint = 'Finalizing audio and transcribing.';
    this.meterLevel = 0.1;
    this.processingWasHidden = false;

    if (this.settings.showProcessingState) {
      this.render();
    } else {
      try {
        await this.currentWindow.hide();
        this.processingWasHidden = true;
      } catch {
        this.render();
      }
    }

    try {
      const recording = await activeRecorder.stop();
      if (currentSequence !== this.sequenceId) {
        return;
      }

      if (recording.byteCount === 0 || recording.durationMs < MIN_RECORDING_MS) {
        throw new Error('The recording was too short. Speak for a little longer and try again.');
      }

      // Tiny settle so the spinner is visible while native finalization finishes.
      await this.sleep(70);

      const result = await transcribeAudio(
        sessionId,
        recording.audioPath,
        this.settings.languageMode,
      );
      if (currentSequence !== this.sequenceId) {
        return;
      }

      const transcript = result.text.trim();
      if (!transcript) {
        throw new Error('No speech was detected in the recording.');
      }

      if (this.settings.autoCopy || this.settings.autoPaste) {
        await copyText(transcript);
      }

      let shouldPaste = false;
      let skipMessage: string | null = null;

      if (this.settings.autoPaste) {
        try {
          await hideOverlay();
          await this.sleep(150);
        } catch {
          // continue even if hide fails
        }

        // Try native insert first (best effort)
        try {
          await insertTextViaAccessibility(transcript);
          this.resetToHidden();
          return;
        } catch {
          // fall through to typing
        }

        // Next, try simulated typing (best effort)
        try {
          await simulateTyping(transcript);
          this.resetToHidden();
          return;
        } catch {
          // fall through
        }

        let pasteFailed = false;
        try {
          await pasteClipboard();
          this.resetToHidden();
          return;
        } catch {
          pasteFailed = true;
        }

        if (pasteFailed) {
          // Fallback: type the text character by character (best-effort).
          try {
            await simulateTyping(transcript);
            this.resetToHidden();
            return;
          } catch {
            // ignore and show message below
          }

          await this.restoreWindowAfterHiddenProcessing();
          this.phase = 'success';
          this.feedbackMessage = 'Copied to clipboard (macOS blocked paste).';
          this.accessibilityHint = 'Paste shortcut was blocked; use Cmd+V manually.';
          this.render();
          this.schedule(() => void this.finishSuccessFlow(), 900);
          return;
        }
      }

      await this.restoreWindowAfterHiddenProcessing();
      this.phase = 'success';
      this.feedbackMessage = skipMessage ?? 'Done';
      this.accessibilityHint = skipMessage ?? 'Transcript ready.';
      this.render();

      this.schedule(() => {
        void this.finishSuccessFlow();
      }, skipMessage ? 700 : SUCCESS_DISMISS_DELAY_MS);
    } catch (error) {
      if (currentSequence !== this.sequenceId) {
        return;
      }

      await this.restoreWindowAfterHiddenProcessing();
      this.showError('Transcription failed', this.normalizeError(error));
    }
  }

  private async finishSuccessFlow(): Promise<void> {
    await this.dismissOverlay();
  }

  private async dismissOverlay(): Promise<void> {
    this.cancelActiveRecording();
    this.startFreshSequence();

    try {
      await hideOverlay();
    } catch (error) {
      this.showError('Could not close', this.normalizeError(error));
    }
  }

  private async handleNativeError(payload: RecordingErrorPayload): Promise<void> {
    await this.restoreWindowAfterHiddenProcessing();
    this.activeRecorder = null;
    this.phase = 'error';
    this.feedbackMessage = 'Transcription failed';
    this.accessibilityHint = payload.message;
    this.render();
  }

  private handleNativeStatus(payload: RecordingStatusPayload): void {
    const message = payload.message ?? '';
    this.elapsedMs = payload.elapsedMs ?? this.elapsedMs;

    switch (payload.state) {
      case 'requestingPermission':
      case 'starting':
        this.phase = 'permission';
        this.feedbackMessage = 'Preparing...';
        this.accessibilityHint = message || 'Preparing microphone access.';
        this.render();
        break;
      case 'listening':
        this.phase = 'listening';
        this.feedbackMessage = 'Listening';
        this.accessibilityHint = message || 'Listening locally.';
        this.render();
        break;
      case 'stopping':
      case 'finalizing':
      case 'transcribing':
        this.phase = 'processing';
        this.feedbackMessage = 'Transcribing...';
        this.accessibilityHint = message || 'Transcribing...';
        if (this.settings.showProcessingState || !this.processingWasHidden) {
          this.render();
        }
        break;
      case 'done':
      case 'error':
      case 'cancelled':
        break;
    }
  }

  private showError(message: string, detail: string): void {
    this.clearTimers();
    this.phase = 'error';
    this.feedbackMessage = message;
    this.accessibilityHint = detail;
    this.render();

    // Auto-dismiss after a short display so the UI does not stay stuck on error.
    this.schedule(() => {
      void this.dismissOverlay();
    }, 1100);
  }

  private resetToHidden(): void {
    this.cancelActiveRecording();
    this.clearTimers();
    this.sequenceId += 1;
    this.currentSessionId = null;
    this.phase = 'hidden';
    this.feedbackMessage = '';
    this.accessibilityHint = '';
    this.meterLevel = 0.12;
    this.elapsedMs = 0;
    this.processingWasHidden = false;
    this.render();
  }

  private startFreshSequence(): number {
    this.clearTimers();
    this.sequenceId += 1;
    return this.sequenceId;
  }

  private schedule(callback: () => void, delayMs: number): void {
    const timerId = window.setTimeout(() => {
      this.timers.delete(timerId);
      callback();
    }, delayMs);

    this.timers.add(timerId);
  }

  private clearTimers(): void {
    for (const timerId of this.timers) {
      window.clearTimeout(timerId);
    }

    this.timers.clear();
  }

  private cancelActiveRecording(): void {
    this.activeRecorder?.cancel();
    this.activeRecorder = null;
  }

  private render(): void {
    if (this.phase === 'hidden') {
      this.root.innerHTML = '';
      return;
    }

    this.root.innerHTML = `
      <main
        class="overlay-shell overlay-shell--pill"
        data-phase="${this.phase}"
        style="--wave-level: ${Math.min(1, Math.max(0.08, this.meterLevel))};"
      >
        <section class="pill pill--${this.phase}" aria-live="polite" aria-label="${this.escapeHtml(
          this.accessibilityHint || this.feedbackMessage || 'Voice Text recorder',
        )}">
          ${this.renderPillContents()}
        </section>
      </main>
    `;

    this.lastShell = this.root.querySelector('.overlay-shell--pill');
    this.updateWaveLevel();
  }

  private renderPillContents(): string {
    switch (this.phase) {
      case 'listening':
        return `
          <button class="pill-btn pill-btn--ghost" type="button" data-action="cancel" aria-label="Cancel recording">
            <span class="pill-icon pill-icon--close" aria-hidden="true"></span>
          </button>
          <div class="pill-center pill-center--wave pill-listening-center" data-action="stop" role="button" aria-label="Stop recording">
            ${this.renderWaveform()}
            <span class="pill-shortcut-label">${this.escapeHtml(
              this.describeShortcut(this.settings.openRecordingShortcut),
            )}</span>
          </div>
          <button class="pill-btn pill-btn--stop" type="button" data-action="stop" aria-label="Stop recording">
            <span class="pill-stop-glyph" aria-hidden="true"></span>
          </button>
        `;
      case 'processing':
      case 'permission':
        return `
          <div class="pill-center pill-center--text pill-center--processing">
            <span class="pill-text pill-text--processing">${this.escapeHtml(this.feedbackMessage || 'Transcribing')}</span>
          </div>
          <div class="pill-spinner" aria-hidden="true"></div>
        `;
      case 'success':
        return `
          <button class="pill-feedback pill-feedback--success" type="button" data-action="dismiss" aria-label="Dismiss success">
            <span class="pill-feedback-icon pill-feedback-icon--success" aria-hidden="true"></span>
            <span class="pill-text pill-text--strong">${this.escapeHtml(this.feedbackMessage || 'Done')}</span>
          </button>
        `;
      case 'error':
        return `
          <button class="pill-feedback pill-feedback--error" type="button" data-action="dismiss" aria-label="Dismiss error">
            <span class="pill-feedback-icon pill-feedback-icon--error" aria-hidden="true"></span>
            <span class="pill-text pill-text--strong">${this.escapeHtml(this.feedbackMessage || 'Transcription failed')}</span>
          </button>
        `;
      case 'hidden':
        return '';
    }
  }

  private renderWaveform(): string {
    return `
      <div class="pill-waveform">
        <span style="--bar-index: 0;"></span>
        <span style="--bar-index: 1;"></span>
        <span style="--bar-index: 2;"></span>
        <span style="--bar-index: 3;"></span>
        <span style="--bar-index: 4;"></span>
        <span style="--bar-index: 5;"></span>
      </div>
    `;
  }

  private updateWaveLevel(): void {
    const shell = this.lastShell || this.root.querySelector<HTMLElement>('.overlay-shell--pill');
    if (!shell) return;
    shell.style.setProperty('--wave-level', `${Math.min(1, Math.max(0.12, this.meterLevel))}`);
  }

  private describeShortcut(value: string): string {
    return value
      .replaceAll('CMD', 'Cmd')
      .replaceAll('CTRL', 'Ctrl')
      .replaceAll('ALT', 'Option')
      .replaceAll('SHIFT', 'Shift')
      .replaceAll('KEY', '')
      .replaceAll('SPACE', 'Space')
      .replaceAll('COMMA', ',')
      .replaceAll('PERIOD', '.')
      .replaceAll('+', ' + ');
  }

  private isActiveSession(sessionId: string): boolean {
    return this.currentSessionId !== null && this.currentSessionId === sessionId;
  }

  private titleForErrorType(errorType: RecordingErrorType): string {
    switch (errorType) {
      case 'permissionError':
        return 'Microphone permission blocked';
      case 'deviceError':
        return 'Microphone unavailable';
      case 'captureTimeout':
        return 'No microphone signal';
      case 'emptyAudio':
        return 'Recording was empty';
      case 'wavFinalizeError':
        return 'Could not finalize audio';
      case 'sidecarUnavailable':
        return 'Transcription runtime missing';
      case 'transcriptionError':
      default:
        return 'Transcription failed';
    }
  }

  private statusHeadlineForState(
    state: Extract<RecordingStatusPayload['state'], 'stopping' | 'finalizing' | 'transcribing'>,
  ): string {
    switch (state) {
      case 'stopping':
        return 'Stopping recorder';
      case 'finalizing':
        return 'Finalizing audio';
      case 'transcribing':
        return 'Transcribing';
    }
  }

  private matchesShortcut(event: KeyboardEvent, shortcut: string): boolean {
    if (shortcut === 'ESC') {
      return event.key === 'Escape';
    }

    const parts = shortcut.toUpperCase().split('+');
    const requiresMeta = parts.includes('CMD');
    const requiresCtrl = parts.includes('CTRL');
    const requiresAlt = parts.includes('ALT');
    const requiresShift = parts.includes('SHIFT');
    const key = parts.at(-1);

    const codeMatches =
      key === 'PERIOD'
        ? event.code === 'Period'
        : key === 'COMMA'
          ? event.code === 'Comma'
          : key === 'SPACE'
            ? event.code === 'Space'
            : key === 'ESC'
              ? event.key === 'Escape'
              : key?.startsWith('KEY')
                ? event.code === key
                : false;

    return (
      codeMatches &&
      event.metaKey === requiresMeta &&
      event.ctrlKey === requiresCtrl &&
      event.altKey === requiresAlt &&
      event.shiftKey === requiresShift
    );
  }

  private formatLanguageMode(languageMode: AppSettings['languageMode']): string {
    switch (languageMode) {
      case 'auto':
        return 'Auto';
      case 'en':
        return 'English';
      case 'es':
        return 'Spanish';
    }
  }

  private formatElapsed(): string {
    const totalSeconds = Math.max(0, Math.floor(this.elapsedMs / 1_000));
    const minutes = Math.floor(totalSeconds / 60)
      .toString()
      .padStart(2, '0');
    const seconds = (totalSeconds % 60).toString().padStart(2, '0');
    return `${minutes}:${seconds}`;
  }

  private describeMicrophoneError(error: unknown): string {
    const message = this.normalizeError(error);

    if (/denied|notallowed|permission/i.test(message)) {
      return 'Microphone permission was denied. Allow microphone access for the app and try again.';
    }

    return message;
  }

  private sleep(durationMs: number): Promise<void> {
    return new Promise((resolve) => {
      window.setTimeout(resolve, durationMs);
    });
  }

  private async restoreWindowAfterHiddenProcessing(): Promise<void> {
    if (!this.processingWasHidden) {
      return;
    }

    this.processingWasHidden = false;

    try {
      await this.currentWindow.show();
    } catch {
      // Best effort only.
    }
  }

  private escapeHtml(value: string): string {
    return value
      .replaceAll('&', '&amp;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;')
      .replaceAll("'", '&#39;');
  }

  private normalizeError(error: unknown): string {
    if (error instanceof Error) {
      return error.message;
    }

    if (typeof error === 'string') {
      return error;
    }

    if (typeof error === 'object' && error !== null && 'message' in error) {
      return String(error.message);
    }

    return 'An unknown error occurred.';
  }

}
