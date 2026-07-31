import {
  cancelNativeRecording,
  finishNativeRecording,
  startNativeRecording,
} from './api';

export interface RecordedAudio {
  audioPath: string;
  byteCount: number;
  durationMs: number;
  extension: string;
}

export class BrowserAudioRecorder {
  readonly sessionId: string;
  private isCancelled = false;

  private constructor(sessionId: string) {
    this.sessionId = sessionId;
  }

  static async start(): Promise<BrowserAudioRecorder> {
    const session = await startNativeRecording();
    return new BrowserAudioRecorder(session.sessionId);
  }

  async stop(): Promise<RecordedAudio> {
    if (this.isCancelled) {
      throw new Error('Recording cancelled.');
    }

    const recording = await finishNativeRecording(this.sessionId);

    return {
      audioPath: recording.audioPath,
      byteCount: recording.byteCount,
      durationMs: recording.durationMs,
      extension: 'wav',
    };
  }

  cancel(): void {
    this.isCancelled = true;
    void cancelNativeRecording(this.sessionId);
  }
}
