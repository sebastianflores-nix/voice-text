import {
  disableFloatingIcon,
  emitOverlayShortcutRelease,
  showRecordingOverlay,
} from '../lib/api';
import { getCurrentWindow } from '@tauri-apps/api/window';

export class FloatingButtonController {
  private isPressed = false;
  private isDragging = false;
  private dragThreshold = 6;
  private pressedAt: number | null = null;
  private startedRecording = false;
  private startMouse: { x: number; y: number } | null = null;
  private startWindow: { x: number; y: number } | null = null;
  private appWindow = getCurrentWindow();

  constructor(private readonly root: HTMLElement) {}

  async init(): Promise<void> {
    this.render();
    this.bind();
  }

  private render(): void {
    const iconSvg = `<svg xmlns="http://www.w3.org/2000/svg" height="30px" viewBox="0 -960 960 960" width="30px" fill="#0000F5"><path d="M292.17-9.62q-9.5-9.61-9.5-23.83 0-14.22 9.61-23.72 9.62-9.5 23.84-9.5 14.21 0 23.71 9.62t9.5 23.83q0 14.22-9.61 23.72Q330.1 0 315.88 0q-14.21 0-23.71-9.62ZM480 0q-13.88 0-23.27-9.83-9.4-9.84-9.4-23.5 0-13.67 9.49-23.5 9.48-9.84 23.5-9.84 14.01 0 23.85 9.62Q514-47.43 514-33.22 514-19 504.22-9.5 494.45 0 480 0Zm140.83-9.62q-9.5-9.61-9.5-23.83 0-14.22 9.62-23.72 9.62-9.5 23.83-9.5 14.22 0 23.72 9.62 9.5 9.62 9.5 23.83Q678-19 668.38-9.5 658.77 0 644.55 0q-14.22 0-23.72-9.62ZM403.67-447.61q-31-32.28-31-78.39v-247.33q0-44.45 31.29-75.56 31.3-31.11 76-31.11 44.71 0 76.04 31.11 31.33 31.11 31.33 75.56V-526q0 46.11-31 78.39T480-415.33q-45.33 0-76.33-32.28Zm43 327.61v-132q-105.34-12-176-90.17Q200-420.33 200-526h66.67q0 88.33 62.36 149.17Q391.38-316 479.86-316q88.47 0 150.97-60.83 62.5-60.84 62.5-149.17H760q0 105.67-70.67 183.83-70.66 78.17-176 90.17v132h-66.66Z"/></svg>`;
    this.root.innerHTML = `
      <main class="floating-shell">
        <button class="floating-button" aria-label="Start recording" type="button">
          <span class="floating-svg" aria-hidden="true">${iconSvg}</span>
          <span class="floating-close" aria-label="Hide floating button">×</span>
        </button>
      </main>
    `;
  }

  private bind(): void {
    const button = this.root.querySelector<HTMLButtonElement>('.floating-button');
    if (!button) return;

    const handlePressStart = async (event?: PointerEvent | Event) => {
      if ((event?.target as HTMLElement | null)?.classList.contains('floating-close')) {
        return;
      }
      if (event instanceof PointerEvent) {
        this.startMouse = { x: event.screenX, y: event.screenY };
        const pos = await this.appWindow.outerPosition();
        this.startWindow = { x: pos.x, y: pos.y };
        this.isDragging = false;
        this.pressedAt = Date.now();
        this.startedRecording = false;
        button.setPointerCapture(event.pointerId);
      }
      if (this.isPressed) return;
      this.isPressed = true;
      button.classList.add('floating-button--active');
      try {
        await showRecordingOverlay();
        if (!this.isDragging) {
          this.startedRecording = true;
        }
      } catch (error) {
        console.error('showRecordingOverlay failed', error);
        this.startedRecording = false;
      }
    };

    const handlePressEnd = () => {
      if (!this.isPressed) return;
      this.isPressed = false;
      button.classList.remove('floating-button--active');
      if (this.startedRecording) {
        void emitOverlayShortcutRelease();
      }
      this.startedRecording = false;
      this.pressedAt = null;
    };

    const handlePointerMove = async (event: PointerEvent) => {
      if (!this.startMouse || !this.startWindow) return;
      const dx = event.screenX - this.startMouse.x;
      const dy = event.screenY - this.startMouse.y;
      if (Math.abs(dx) + Math.abs(dy) > this.dragThreshold) {
        this.isDragging = true;
        if (this.isPressed) {
          this.isPressed = false;
          button.classList.remove('floating-button--active');
          if (this.startedRecording) {
            void emitOverlayShortcutRelease();
          }
          this.startedRecording = false;
        }
      }
      if (this.isDragging) {
        const nextX = this.startWindow.x + dx;
        const nextY = this.startWindow.y + dy;
        await this.appWindow.setPosition({ x: Math.round(nextX), y: Math.round(nextY) });
      }
    };

    const handlePointerUp = (event: PointerEvent) => {
      if (this.isDragging) {
        this.startMouse = null;
        this.startWindow = null;
        this.isDragging = false;
        button.releasePointerCapture(event.pointerId);
        return;
      }

      if (this.isPressed) {
        this.isPressed = false;
        button.classList.remove('floating-button--active');
        if (this.startedRecording) {
          void emitOverlayShortcutRelease();
        }
      }
      this.startedRecording = false;
      this.pressedAt = null;
    };

    button.addEventListener('pointerdown', handlePressStart);
    button.addEventListener('pointermove', handlePointerMove);
    button.addEventListener('pointerup', handlePointerUp);
    button.addEventListener('pointercancel', handlePointerUp);

    const close = this.root.querySelector<HTMLElement>('.floating-close');
    close?.addEventListener('click', (event) => {
      event.stopPropagation();
      void disableFloatingIcon();
    });
  }
}
