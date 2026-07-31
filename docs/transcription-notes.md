# Transcription Notes

## Goal

Validate whether `faster-whisper` is viable as the single local transcription engine for the macOS-only MVP before integrating it into Tauri.

## Spike Scope

- one engine only: `faster-whisper`
- no app integration yet
- local audio files only
- benchmark first run and warm run on this Mac

## Test Harness

- Python virtual environment at `.venv`
- dependency file: `requirements.txt`
- smoke test script: `scripts/transcribe_smoke.py`

## Suggested Local Audio Fixtures

Use local files in `/tmp` to keep the repo clean.

The benchmark in this spike used two small public speech samples downloaded into `/tmp`:

```bash
curl -L https://raw.githubusercontent.com/ggerganov/whisper.cpp/master/samples/jfk.wav -o /tmp/vtt-sample-en.wav
curl -L https://github.com/espnet/espnet/files/4100928/test.wav.tar.gz -o /tmp/vtt-sample-es.tar.gz
tar -xzf /tmp/vtt-sample-es.tar.gz -C /tmp
```

Resulting benchmark files:

- English: `/tmp/vtt-sample-en.wav`
- Spanish: `/tmp/test.wav`

Note:

- Attempting to generate fixtures with macOS `say -o` produced empty AIFF containers on this machine, so downloaded local WAV files were used instead.

## Commands

Create the venv:

```bash
python3 -m venv .venv
source .venv/bin/activate
python -m pip install --upgrade pip
python -m pip install -r requirements.txt
```

Run the English smoke test:

```bash
python scripts/transcribe_smoke.py --model small --language en /tmp/vtt-sample-en.wav
```

Run the Spanish smoke test:

```bash
python scripts/transcribe_smoke.py --model small --language es /tmp/test.wav
```

Run both with auto language detection:

```bash
python scripts/transcribe_smoke.py --model small --language auto /tmp/vtt-sample-en.wav /tmp/test.wav
```

## Benchmarks

### Model Used

- model: `small`
- device: `cpu`
- compute type: `int8`
- beam size: `5`
- machine: Apple Silicon MacBook Pro (`arm64`)

### One-Time Setup Friction

- Python dependency install required explicit `requests`; `faster-whisper==1.1.1` imported it at runtime on this machine but it was not present transitively.
- First model fetch required network access once.
- Initial model download and first cold model load took about `45.6s`.

### First Run Latency

First fully local run after the model was already cached:

- model load: `1.227s`
- English sample (`11.0s` audio): `2.292s`
- Spanish sample (`14.0s` audio): `2.458s`

Observed transcripts:

- English: `And so, my fellow Americans, ask not what your country can do for you. Ask what you can do for your country.`
- Spanish: `¡Hola! ¡Hola, buenas noches! ¿Quién es? ¡Ah, Guillermo! ¡Ay, yo soy José! ¡Pero, ¿dibutte en Filadelfia?`

### Warm Run Latency

Second fully local run in a fresh process with the model already cached and warmed by the OS:

- model load: `0.459s`
- English sample (`11.0s` audio): `2.158s`
- Spanish sample (`14.0s` audio): `2.385s`

Explicit language-hint sanity checks also passed:

- `--language en`:
  - model load: `1.162s`
  - transcription: `1.740s`
  - detected language probability: `1.0`
- `--language es`:
  - model load: `1.162s`
  - transcription: `2.173s`
  - detected language probability: `1.0`

## Packaging / Runtime Notes

- The smoke test works fully offline after the one-time model download completes.
- This machine's system Python is `3.9.6` from Command Line Tools and emits an `urllib3` LibreSSL warning during startup. The warning does not block transcription, but it is a good signal that the eventual app integration should not depend on the system Python runtime.
- Current spike path implies packaging or bundling:
  - a Python runtime or sidecar process
  - `faster-whisper` dependencies
  - a local model cache strategy
- `small` on CPU `int8` is workable, but it does not obviously clear the product target of `<2s after stop` for `11-14s` samples on every run.
- The Spanish sample was transcribed successfully, but not perfectly. Accuracy appears good enough for a spike, not yet proven for production dictation quality.

## Recommendation

Proceed with `faster-whisper` as the MVP engine choice for now.

Why:

- local offline transcription is working on this Mac
- English and Spanish both transcribe successfully
- auto-detect and explicit language hints both work
- warm local performance is in a plausible MVP range

Caveats:

- packaging is the real risk, not the inference API
- system Python should not be the long-term runtime plan
- `small` may still be borderline for the `<2s` goal on longer clips, so real mic recordings should be benchmarked before locking the production model size
