import { listen } from '@tauri-apps/api/event';

import {
  getRecorderDiagnostics,
  getSettings,
  getMicrophonePermissionStatus,
  listMicrophoneSources,
  openMicrophonePrivacySettings,
  runMicrophoneTest,
  saveSettings,
  showRecordingOverlay,
} from '../lib/api';
import {
  CANCEL_SHORTCUT_OPTIONS,
  INITIAL_APP_SETTINGS,
  LANGUAGE_OPTIONS,
  RECORDING_LENGTH_OPTIONS,
  RECORDING_SHORTCUT_OPTIONS,
  SETTINGS_SHORTCUT_OPTIONS,
  type AppSettings,
  type MicrophoneDevice,
  type MicrophoneTestResult,
  type MicrophonePermissionStatus,
  type RecorderDiagnostics,
  type RecordingErrorPayload,
  type RecordingStatusPayload,
} from '../lib/state';

type SettingsStatus = 'idle' | 'saving' | 'saved' | 'error';

export class SettingsController {
  private settings: AppSettings = INITIAL_APP_SETTINGS;
  private microphones: MicrophoneDevice[] = [
    {
      id: 'system-default',
      name: 'System Default',
      isDefault: true,
    },
  ];
  private busy = false;
  private status: SettingsStatus = 'idle';
  private errorMessage: string | null = null;
  private actionMessage: string | null = null;
  private microphonePermissionStatus: MicrophonePermissionStatus = 'unknown';
  private diagnostics: RecorderDiagnostics | null = null;
  private microphoneTestResult: MicrophoneTestResult | null = null;
  private selectedTab: 'general' | 'shortcuts' | 'recording' | 'diagnostics' = 'general';

  constructor(private readonly root: HTMLElement) {}

  async init(): Promise<void> {
    await this.loadInitialState();
    await this.registerListeners();
    this.render();
  }

  private async loadInitialState(): Promise<void> {
    const [settingsResult, microphonesResult, permissionResult, diagnosticsResult] =
      await Promise.allSettled([
      getSettings(),
      listMicrophoneSources(),
      getMicrophonePermissionStatus(),
      getRecorderDiagnostics(),
    ]);

    if (settingsResult.status === 'fulfilled') {
      this.settings = settingsResult.value;
    } else {
      this.status = 'error';
      this.errorMessage = `Could not load saved settings: ${this.normalizeError(
        settingsResult.reason,
      )}`;
    }

    if (microphonesResult.status === 'fulfilled' && microphonesResult.value.length > 0) {
      this.microphones = microphonesResult.value;
    }

    if (permissionResult.status === 'fulfilled') {
      this.microphonePermissionStatus = permissionResult.value;
    }

    if (diagnosticsResult.status === 'fulfilled') {
      this.diagnostics = diagnosticsResult.value;
    }
  }

  private async registerListeners(): Promise<void> {
    await listen<AppSettings>('settings://updated', (event) => {
      this.settings = event.payload;
      this.status = 'saved';
      this.errorMessage = null;
      this.render();
    });

    await listen<RecordingStatusPayload>('recording://status', (event) => {
      this.diagnostics = {
        ...(this.diagnostics ?? {
          permissionStatus: this.microphonePermissionStatus,
          selectedInputId: this.settings.microphoneSource,
          selectedInputName: this.settings.microphoneSource,
          activeSessionId: null,
          lastStatus: null,
          lastError: null,
          logPath: '',
        }),
        activeSessionId:
          event.payload.state === 'done' || event.payload.state === 'cancelled'
            ? null
            : event.payload.sessionId,
        lastStatus: event.payload,
      };
      this.render();
    });

    await listen<RecordingErrorPayload>('recording://error', (event) => {
      this.diagnostics = {
        ...(this.diagnostics ?? {
          permissionStatus: this.microphonePermissionStatus,
          selectedInputId: this.settings.microphoneSource,
          selectedInputName: this.settings.microphoneSource,
          activeSessionId: event.payload.sessionId,
          lastStatus: null,
          lastError: null,
          logPath: '',
        }),
        activeSessionId: event.payload.sessionId,
        lastError: event.payload,
      };
      this.render();
    });
  }

  private render(): void {
    const statusCopy =
      this.status === 'saving'
        ? 'Saving locally...'
        : this.status === 'saved'
          ? 'Saved locally'
          : this.status === 'error'
            ? 'Needs attention'
            : 'Local-only settings';
    const disabled = this.busy ? 'disabled' : '';

    this.root.innerHTML = `
      <main class="settings-shell">
        <section class="settings-layout" aria-live="polite">
          <aside class="settings-nav">
            <div class="settings-nav-header">
              <img class="settings-logo" src="/logo.png" alt="Voice Text logo" />
              <p class="settings-eyebrow">Voice Text</p>
              <p class="settings-appname">Settings</p>
            </div>
            <nav class="settings-nav-list">
              ${this.renderNavItem('general', 'General')}
              ${this.renderNavItem('shortcuts', 'Shortcuts')}
              ${this.renderNavItem('recording', 'Recording')}
              ${this.renderNavItem('diagnostics', 'Diagnostics')}
            </nav>
            <div class="settings-nav-cta-wrapper">
              <p class="settings-shortcut-hint">Shortcut: ${this.escapeHtml(this.describeShortcut(this.settings.openRecordingShortcut))}</p>
              <button class="settings-nav-cta" type="button" data-action="launch-pill">
                ▶︎ Try Recording
              </button>
            </div>
          </aside>

          <div class="settings-pane">
            <header class="settings-pane-header">
              <div>
                <h1 class="settings-title">${this.titleForTab()}</h1>
                <p class="settings-subtitle">${this.subtitleForTab()}</p>
              </div>
              <span class="settings-status-pill settings-status-pill--${this.status}">
                ${this.escapeHtml(statusCopy)}
              </span>
            </header>

            ${this.errorMessage ? `<p class="settings-banner settings-banner--error">${this.escapeHtml(this.errorMessage)}</p>` : ''}
            ${this.actionMessage ? `<p class="settings-banner settings-banner--info">${this.escapeHtml(this.actionMessage)}</p>` : ''}
            ${this.renderMicrophonePermissionBanner()}

            ${this.renderTabContent(disabled)}
          </div>
        </section>
      </main>
    `;

    this.bindControls();
  }

  private renderNavItem(tab: SettingsController['selectedTab'], label: string): string {
    const active = this.selectedTab === tab ? 'settings-nav-item--active' : '';
    return `<button class="settings-nav-item ${active}" data-tab="${tab}" type="button">${this.escapeHtml(label)}</button>`;
  }

  private titleForTab(): string {
    switch (this.selectedTab) {
      case 'general':
        return 'General';
      case 'shortcuts':
        return 'Shortcuts';
      case 'recording':
        return 'Recording';
      case 'diagnostics':
        return 'Diagnostics';
    }
  }

  private subtitleForTab(): string {
    switch (this.selectedTab) {
      case 'general':
        return 'Launch and output behavior.';
      case 'shortcuts':
        return 'Fast access from anywhere on your Mac.';
      case 'recording':
        return 'Input behavior and capture polish.';
      case 'diagnostics':
        return 'Native microphone health for the installed app.';
    }
  }

  private renderTabContent(disabled: string): string {
    switch (this.selectedTab) {
      case 'general':
        return this.renderSection(
          'General',
          'Launch and output behavior',
          [
            this.renderToggleRow(
              'Launch at startup',
              'Open the app automatically when you log into macOS.',
              'launchAtStartup',
              this.settings.launchAtStartup,
              disabled,
            ),
            this.renderToggleRow(
              'Menu bar only',
              'Hide the Dock icon and keep the app lightweight between recordings.',
              'menuBarOnly',
              this.settings.menuBarOnly,
              disabled,
            ),
            this.renderSelectRow(
              'Language',
              'Choose how the local transcription engine should interpret speech.',
              'languageMode',
              LANGUAGE_OPTIONS,
              this.settings.languageMode,
              disabled,
            ),
            this.renderToggleRow(
              'Show floating mic button',
              'Keep the walkie-talkie bubble visible to start recording with a click-and-hold.',
              'showFloatingIcon',
              this.settings.showFloatingIcon,
              disabled,
            ),
            this.renderToggleRow(
              'Auto-copy transcription',
              'Copy the finished transcript to the clipboard as soon as it is ready.',
              'autoCopy',
              this.settings.autoCopy,
              disabled,
            ),
            this.renderToggleRow(
              'Auto-paste',
              'Attempt to paste the transcript back into the previously focused app after success.',
              'autoPaste',
              this.settings.autoPaste,
              disabled,
            ),
            this.renderToggleRow(
              'Start/stop sound',
              'Play a short confirmation chime when recording starts and stops.',
              'startStopSound',
              this.settings.startStopSound,
              disabled,
            ),
          ].join(''),
        );
      case 'shortcuts':
        return this.renderSection(
          'Shortcuts',
          'Fast access from anywhere on your Mac',
          [
            this.renderSelectRow(
              'Open recording pill',
              'Global shortcut that brings up the floating pill and starts listening immediately.',
              'openRecordingShortcut',
              RECORDING_SHORTCUT_OPTIONS,
              this.settings.openRecordingShortcut,
              disabled,
            ),
            this.renderSelectRow(
              'Cancel',
              'Keyboard shortcut used while the pill is focused to dismiss the current session.',
              'cancelShortcut',
              CANCEL_SHORTCUT_OPTIONS,
              this.settings.cancelShortcut,
              disabled,
            ),
            this.renderSelectRow(
              'Open settings',
              'Global shortcut that opens this settings window even when the overlay is hidden.',
              'openSettingsShortcut',
              SETTINGS_SHORTCUT_OPTIONS,
              this.settings.openSettingsShortcut,
              disabled,
            ),
          ].join(''),
        );
      case 'recording':
        return this.renderSection(
          'Recording',
          'Input behavior and capture polish',
          [
            this.renderToggleRow(
              'Stop on silence',
              'Automatically stop after a short pause when the mic level stays low.',
              'stopOnSilence',
              this.settings.stopOnSilence,
              disabled,
            ),
            this.renderToggleRow(
              'Show processing state',
              'Keep the pill visible while faster-whisper is transcribing.',
              'showProcessingState',
              this.settings.showProcessingState,
              disabled,
            ),
            this.renderSelectRow(
              'Microphone source',
              'Pick the capture input used by the native recorder.',
              'microphoneSource',
              this.microphones.map((microphone) => ({
                value: microphone.id,
                label: microphone.name,
              })),
              this.settings.microphoneSource,
              disabled,
            ),
          ].join(''),
        );
      case 'diagnostics':
        return this.renderSection(
          'Diagnostics',
          'Native microphone health for the installed app',
          this.renderDiagnosticsSection(),
        );
    }
  }

  private renderMicrophonePermissionBanner(): string {
    switch (this.microphonePermissionStatus) {
      case 'authorized':
        return `
          <p class="settings-banner settings-banner--info">
            Microphone access is ready. Use “Launch recording pill” to test the native recorder.
          </p>
        `;
      case 'notDetermined':
        return `
          <p class="settings-banner settings-banner--info">
            macOS will ask for microphone permission the first time you start recording.
          </p>
        `;
      case 'denied':
        return `
          <p class="settings-banner settings-banner--error">
            Microphone access is currently denied in macOS. Use “Open microphone privacy” and enable Voice Text.
          </p>
        `;
      case 'restricted':
        return `
          <p class="settings-banner settings-banner--error">
            Microphone access is restricted on this Mac by system policy or parental controls.
          </p>
        `;
      case 'unknown':
      default:
        return '';
    }
  }

  private renderSection(title: string, subtitle: string, rows: string): string {
    return `
      <section class="settings-section">
        <header class="settings-section-header">
          <div>
            <h2 class="settings-section-title">${this.escapeHtml(title)}</h2>
            <p class="settings-section-subtitle">${this.escapeHtml(subtitle)}</p>
          </div>
        </header>
        <div class="settings-card">
          ${rows}
        </div>
      </section>
    `;
  }

  private renderToggleRow(
    title: string,
    description: string,
    field: keyof AppSettings,
    checked: boolean,
    disabled: string,
  ): string {
    return `
      <label class="settings-row settings-row--toggle">
        <div class="settings-row-copy">
          <span class="settings-row-title">${this.escapeHtml(title)}</span>
          <span class="settings-row-description">${this.escapeHtml(description)}</span>
        </div>
        <span class="settings-switch">
          <input
            type="checkbox"
            data-setting="${field}"
            data-control="toggle"
            ${checked ? 'checked' : ''}
            ${disabled}
          />
          <span class="settings-switch-track" aria-hidden="true"></span>
        </span>
      </label>
    `;
  }

  private renderSelectRow(
    title: string,
    description: string,
    field: keyof AppSettings,
    options: ReadonlyArray<{ value: string | number; label: string }>,
    value: string,
    disabled: string,
  ): string {
    return `
      <label class="settings-row">
        <div class="settings-row-copy">
          <span class="settings-row-title">${this.escapeHtml(title)}</span>
          <span class="settings-row-description">${this.escapeHtml(description)}</span>
        </div>
        <select class="settings-select" data-setting="${field}" data-control="select" ${disabled}>
          ${options
            .map(
              (option) => `
                <option value="${this.escapeHtml(String(option.value))}" ${
                  String(option.value) === value ? 'selected' : ''
                }>
                  ${this.escapeHtml(option.label)}
                </option>
              `,
            )
            .join('')}
        </select>
      </label>
    `;
  }

  private bindControls(): void {
    this.root
      .querySelector<HTMLElement>('[data-action="launch-pill"]')
      ?.addEventListener('click', () => {
        void this.launchRecordingPill();
      });

    this.root
      .querySelector<HTMLElement>('[data-action="open-mic-settings"]')
      ?.addEventListener('click', () => {
        void this.openMicrophoneSettings();
      });

    this.root.querySelectorAll<HTMLButtonElement>('[data-tab]').forEach((button) => {
      button.addEventListener('click', (event) => {
        const target = event.currentTarget as HTMLButtonElement;
        const tab = target.dataset.tab as typeof this.selectedTab;
        this.selectedTab = tab;
        this.render();
      });
    });

    this.root
      .querySelector<HTMLElement>('[data-action="test-mic"]')
      ?.addEventListener('click', () => {
        void this.testMicrophone();
      });

    this.root.querySelectorAll<HTMLInputElement>('[data-control="toggle"]').forEach((input) => {
      input.addEventListener('change', (event) => {
        const target = event.currentTarget as HTMLInputElement;
        const field = target.dataset.setting as keyof AppSettings;
        void this.persistSettings({ [field]: target.checked });

        if (field === 'showFloatingIcon') {
          if (target.checked) {
            void showFloatingIcon();
          } else {
            void hideFloatingIcon();
          }
        }
      });
    });

    this.root.querySelectorAll<HTMLSelectElement>('[data-control="select"]').forEach((input) => {
      input.addEventListener('change', (event) => {
        const target = event.currentTarget as HTMLSelectElement;
        const field = target.dataset.setting as keyof AppSettings;
        const value =
          field === 'maxRecordingLengthSeconds'
            ? Number(target.value)
            : target.value;
        void this.persistSettings({ [field]: value });
      });
    });
  }

  private async persistSettings(partial: Partial<AppSettings>): Promise<void> {
    if (this.busy) {
      return;
    }

    const previousSettings = { ...this.settings };
    const nextSettings = {
      ...previousSettings,
      ...partial,
    };

    this.settings = nextSettings;
    this.busy = true;
    this.status = 'saving';
    this.errorMessage = null;
    this.actionMessage = null;
    this.render();

    try {
      const savedSettings = await saveSettings(nextSettings);
      this.settings = savedSettings;
      this.status = 'saved';
      this.errorMessage = null;
      await this.refreshDiagnostics();
    } catch (error) {
      this.settings = previousSettings;
      this.status = 'error';
      this.errorMessage = this.normalizeError(error);
    } finally {
      this.busy = false;
      this.render();
    }
  }

  private async launchRecordingPill(): Promise<void> {
    try {
      this.actionMessage = `Launching the recording pill. You can also use ${this.describeShortcut(
        this.settings.openRecordingShortcut,
      )}.`;
      this.errorMessage = null;
      this.render();
      await showRecordingOverlay();
    } catch (error) {
      this.errorMessage = this.normalizeError(error);
      this.actionMessage = null;
      this.render();
    }
  }

  private async openMicrophoneSettings(): Promise<void> {
    try {
      await openMicrophonePrivacySettings();
      this.actionMessage =
        'Opened macOS microphone privacy settings. Make sure Voice Text is allowed.';
      this.errorMessage = null;
      this.render();
    } catch (error) {
      this.errorMessage = this.normalizeError(error);
      this.actionMessage = null;
      this.render();
    }
  }

  private renderDiagnosticsSection(): string {
    const diagnostics = this.diagnostics;
    const permission =
      diagnostics?.permissionStatus ?? this.microphonePermissionStatus ?? 'unknown';
    const lastStatus = diagnostics?.lastStatus;
    const lastError = diagnostics?.lastError;

    return `
      <div class="settings-diagnostics">
        <div class="settings-row">
          <div class="settings-row-copy">
            <span class="settings-row-title">Permission status</span>
            <span class="settings-row-description">${this.escapeHtml(permission)}</span>
          </div>
          <button class="settings-hero-button" type="button" data-action="test-mic">
            Test microphone
          </button>
        </div>
        <div class="settings-row">
          <div class="settings-row-copy">
            <span class="settings-row-title">Selected input</span>
            <span class="settings-row-description">${this.escapeHtml(
              diagnostics?.selectedInputName ?? 'System Default',
            )}</span>
          </div>
          <span class="settings-inline-pill">${this.escapeHtml(
            diagnostics?.activeSessionId ? 'Active session' : 'Idle',
          )}</span>
        </div>
        <div class="settings-row">
          <div class="settings-row-copy">
            <span class="settings-row-title">Last recorder status</span>
            <span class="settings-row-description">${this.escapeHtml(
              lastStatus?.message ?? lastStatus?.state ?? 'No recorder events yet.',
            )}</span>
          </div>
          <span class="settings-inline-pill">${this.escapeHtml(lastStatus?.state ?? 'none')}</span>
        </div>
        <div class="settings-row">
          <div class="settings-row-copy">
            <span class="settings-row-title">Last error</span>
            <span class="settings-row-description">${this.escapeHtml(
              lastError?.message ?? 'No recorder errors logged yet.',
            )}</span>
          </div>
          <span class="settings-inline-pill settings-inline-pill--error">${this.escapeHtml(
            lastError?.errorType ?? 'none',
          )}</span>
        </div>
        ${
          diagnostics?.logPath
            ? `<div class="settings-row">
                <div class="settings-row-copy">
                  <span class="settings-row-title">Recorder log</span>
                  <span class="settings-row-description">${this.escapeHtml(diagnostics.logPath)}</span>
                </div>
              </div>`
            : ''
        }
      </div>
    `;
  }

  private async testMicrophone(): Promise<void> {
    try {
      this.actionMessage = 'Running a short native microphone test...';
      this.errorMessage = null;
      this.render();
      this.microphoneTestResult = await runMicrophoneTest();
      await this.refreshDiagnostics();
      this.actionMessage = this.microphoneTestResult.message;
      this.render();
    } catch (error) {
      this.errorMessage = this.normalizeError(error);
      this.actionMessage = null;
      await this.refreshDiagnostics();
      this.render();
    }
  }

  private async refreshDiagnostics(): Promise<void> {
    const [permissionResult, diagnosticsResult] = await Promise.allSettled([
      getMicrophonePermissionStatus(),
      getRecorderDiagnostics(),
    ]);

    if (permissionResult.status === 'fulfilled') {
      this.microphonePermissionStatus = permissionResult.value;
    }

    if (diagnosticsResult.status === 'fulfilled') {
      this.diagnostics = diagnosticsResult.value;
    }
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

    return 'An unknown error occurred while saving settings.';
  }
}
