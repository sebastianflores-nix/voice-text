let sharedAudioContext: AudioContext | null = null;

function getAudioContext(): AudioContext | null {
  const Context = window.AudioContext || (window as typeof window & {
    webkitAudioContext?: typeof AudioContext;
  }).webkitAudioContext;

  if (!Context) {
    return null;
  }

  if (!sharedAudioContext) {
    sharedAudioContext = new Context();
  }

  return sharedAudioContext;
}

export async function playInterfaceChime(kind: 'start' | 'stop'): Promise<void> {
  const context = getAudioContext();
  if (!context) {
    return;
  }

  if (context.state === 'suspended') {
    await context.resume();
  }

  const oscillator = context.createOscillator();
  const gain = context.createGain();
  oscillator.type = 'sine';
  oscillator.frequency.value = kind === 'start' ? 640 : 520;
  gain.gain.value = 0.0001;

  oscillator.connect(gain);
  gain.connect(context.destination);

  const startTime = context.currentTime;
  gain.gain.exponentialRampToValueAtTime(0.08, startTime + 0.015);
  gain.gain.exponentialRampToValueAtTime(0.0001, startTime + 0.16);

  oscillator.start(startTime);
  oscillator.stop(startTime + 0.18);
}
