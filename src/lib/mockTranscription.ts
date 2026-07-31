const MOCK_TRANSCRIPTS = [
  'Necesito enviar este resumen antes de las cinco.',
  'Let us ship the fast overlay first and add real audio next.',
  'Podemos revisar esta idea en diez minutos y seguir con la build.',
];

export function pickMockTranscript(seed: number): string {
  return MOCK_TRANSCRIPTS[seed % MOCK_TRANSCRIPTS.length];
}
