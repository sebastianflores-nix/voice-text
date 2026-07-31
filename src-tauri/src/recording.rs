use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    BufferSize, SampleFormat, SampleRate, Stream, StreamConfig,
};
use hound::{SampleFormat as WavSampleFormat, WavSpec, WavWriter};
use objc2::{class, msg_send};
use objc2_foundation::ns_string;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

const CAPTURE_TIMEOUT_MS: u64 = 1_500;
const FINALIZE_TIMEOUT_MS: u64 = 3_000;
const MIN_VALID_DURATION_MS: u64 = 250;
const LEVEL_EMIT_INTERVAL_MS: u64 = 70;
const SILENCE_THRESHOLD: f32 = 0.018;
const SILENCE_TRIGGER_MS: u64 = 3600;
const RECORDER_LOG_FILE: &str = "logs/recorder.log";
const RECORDER_LOG_ROLLED_FILE: &str = "logs/recorder.previous.log";
const MAX_LOG_SIZE_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrophoneDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MicrophonePermissionStatus {
    NotDetermined,
    Restricted,
    Denied,
    Authorized,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingSessionStart {
    pub session_id: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeRecordingResult {
    pub audio_path: String,
    pub byte_count: usize,
    pub duration_ms: u64,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RecordingStatusKind {
    RequestingPermission,
    Starting,
    Listening,
    Stopping,
    Finalizing,
    Transcribing,
    Done,
    Error,
    Cancelled,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatusPayload {
    pub session_id: String,
    pub state: RecordingStatusKind,
    pub message: Option<String>,
    pub elapsed_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RecordingErrorType {
    PermissionError,
    DeviceError,
    CaptureTimeout,
    EmptyAudio,
    WavFinalizeError,
    TranscriptionError,
    SidecarUnavailable,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingErrorPayload {
    pub session_id: String,
    pub error_type: RecordingErrorType,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingLevelPayload {
    pub session_id: String,
    pub level: f32,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecorderDiagnostics {
    pub permission_status: MicrophonePermissionStatus,
    pub selected_input_id: String,
    pub selected_input_name: String,
    pub active_session_id: Option<String>,
    pub last_status: Option<RecordingStatusPayload>,
    pub last_error: Option<RecordingErrorPayload>,
    pub log_path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrophoneTestResult {
    pub ok: bool,
    pub session_id: String,
    pub message: String,
}

#[derive(Default)]
pub struct NativeRecordingState {
    active: Mutex<Option<ActiveRecording>>,
    last_status: Arc<Mutex<Option<RecordingStatusPayload>>>,
    last_error: Arc<Mutex<Option<RecordingErrorPayload>>>,
}

struct ActiveRecording {
    session_id: String,
    audio_path: PathBuf,
    stream: StreamHandle,
    shared: Arc<Mutex<SharedRecording>>,
}

struct StreamHandle(Stream);

unsafe impl Send for StreamHandle {}
unsafe impl Sync for StreamHandle {}

struct SharedRecording {
    writer: Option<WavWriter<BufWriter<File>>>,
    sample_rate: u32,
    channels: u16,
    total_samples: u64,
    capture_alive: bool,
    fatal_error: Option<RecordingErrorPayload>,
    last_level_emit: Option<Instant>,
    last_voice_at: Option<Instant>,
    silence_emitted: bool,
}

pub fn list_microphone_sources() -> Result<Vec<MicrophoneDevice>, String> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|device| device.name().ok());

    let mut devices = vec![MicrophoneDevice {
        id: "system-default".to_string(),
        name: "System Default".to_string(),
        is_default: true,
    }];

    let mut seen = HashSet::new();
    let input_devices = host
        .input_devices()
        .map_err(|error| format!("Could not enumerate microphone inputs: {error}"))?;

    for device in input_devices {
        let name = device
            .name()
            .unwrap_or_else(|_| "Unknown microphone".to_string());

        if !seen.insert(name.clone()) {
            continue;
        }

        devices.push(MicrophoneDevice {
            id: name.clone(),
            name: name.clone(),
            is_default: default_name
                .as_ref()
                .map(|default_name| default_name == &name)
                .unwrap_or(false),
        });
    }

    Ok(devices)
}

pub fn microphone_permission_status() -> Result<MicrophonePermissionStatus, String> {
    let status = unsafe {
        let capture_device_class = class!(AVCaptureDevice);
        let status: i32 = msg_send![
            capture_device_class,
            authorizationStatusForMediaType: audio_media_type()
        ];
        status
    };

    Ok(match status {
        0 => MicrophonePermissionStatus::NotDetermined,
        1 => MicrophonePermissionStatus::Restricted,
        2 => MicrophonePermissionStatus::Denied,
        3 => MicrophonePermissionStatus::Authorized,
        _ => MicrophonePermissionStatus::Unknown,
    })
}

pub fn start_recording(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    microphone_source: &str,
    stop_on_silence: bool,
) -> Result<RecordingSessionStart, String> {
    if state.active.lock().map_err(lock_error)?.is_some() {
        return Err("A recording session is already active.".to_string());
    }

    let session_id = new_session_id()?;
    clear_last_error(state);
    emit_status(
        state,
        app,
        RecordingStatusPayload {
            session_id: session_id.clone(),
            state: RecordingStatusKind::RequestingPermission,
            message: Some("Requesting microphone".to_string()),
            elapsed_ms: Some(0),
        },
    );

    let permission = microphone_permission_status()?;
    match permission {
        MicrophonePermissionStatus::Denied | MicrophonePermissionStatus::Restricted => {
            let error = RecordingErrorPayload {
                session_id: session_id.clone(),
                error_type: RecordingErrorType::PermissionError,
                message: permission_message(permission),
            };
            emit_error(state, app, error.clone());
            return Err(error.message);
        }
        MicrophonePermissionStatus::NotDetermined => {
            if !request_microphone_access()? {
                let error = RecordingErrorPayload {
                    session_id: session_id.clone(),
                    error_type: RecordingErrorType::PermissionError,
                    message: "Microphone access was denied in macOS.".to_string(),
                };
                emit_error(state, app, error.clone());
                return Err(error.message);
            }
        }
        MicrophonePermissionStatus::Authorized | MicrophonePermissionStatus::Unknown => {}
    }

    emit_status(
        state,
        app,
        RecordingStatusPayload {
            session_id: session_id.clone(),
            state: RecordingStatusKind::Starting,
            message: Some("Starting recorder".to_string()),
            elapsed_ms: Some(0),
        },
    );

    let (device, _device_name) = resolve_input_device(microphone_source)?;
    let config = device
        .default_input_config()
        .map_err(|error| format!("Could not open the selected microphone: {error}"))?;
    let sample_format = config.sample_format();
    let config: StreamConfig = config.into();
    let config = StreamConfig {
        channels: config.channels,
        sample_rate: SampleRate(config.sample_rate.0),
        buffer_size: BufferSize::Default,
    };

    let audio_path = create_temp_recording_path()?;
    let writer = create_wav_writer(&audio_path, config.channels, config.sample_rate.0)?;
    let shared = Arc::new(Mutex::new(SharedRecording {
        writer: Some(writer),
        sample_rate: config.sample_rate.0,
        channels: config.channels,
        total_samples: 0,
        capture_alive: false,
        fatal_error: None,
        last_level_emit: None,
        last_voice_at: None,
        silence_emitted: false,
    }));

    let stream = match sample_format {
        SampleFormat::F32 => {
            let data_app = app.clone();
            let data_session = session_id.clone();
            let data_error = state.last_error.clone();
            let data_shared = shared.clone();
            let error_app = app.clone();
            let error_session = session_id.clone();
            let error_status = state.last_status.clone();
            let error_last = state.last_error.clone();
            let error_shared = shared.clone();
            device
                .build_input_stream(
                    &config,
                    move |data: &[f32], _| {
                        handle_input_buffer(
                            &data_app,
                            &data_session,
                            &data_error,
                            &data_shared,
                            data,
                            stop_on_silence,
                        );
                    },
                    move |error| {
                        handle_stream_error(
                            &error_app,
                            &error_session,
                            &error_status,
                            &error_last,
                            &error_shared,
                            format!("The microphone stream failed: {error}"),
                        );
                    },
                    None,
                )
                .map_err(|error| format!("Could not start the microphone stream: {error}"))?
        }
        SampleFormat::I16 => {
            let data_app = app.clone();
            let data_session = session_id.clone();
            let data_error = state.last_error.clone();
            let data_shared = shared.clone();
            let error_app = app.clone();
            let error_session = session_id.clone();
            let error_status = state.last_status.clone();
            let error_last = state.last_error.clone();
            let error_shared = shared.clone();
            device
                .build_input_stream(
                    &config,
                    move |data: &[i16], _| {
                        handle_input_buffer(
                            &data_app,
                            &data_session,
                            &data_error,
                            &data_shared,
                            data,
                            stop_on_silence,
                        );
                    },
                    move |error| {
                        handle_stream_error(
                            &error_app,
                            &error_session,
                            &error_status,
                            &error_last,
                            &error_shared,
                            format!("The microphone stream failed: {error}"),
                        );
                    },
                    None,
                )
                .map_err(|error| format!("Could not start the microphone stream: {error}"))?
        }
        SampleFormat::U16 => {
            let data_app = app.clone();
            let data_session = session_id.clone();
            let data_error = state.last_error.clone();
            let data_shared = shared.clone();
            let error_app = app.clone();
            let error_session = session_id.clone();
            let error_status = state.last_status.clone();
            let error_last = state.last_error.clone();
            let error_shared = shared.clone();
            device
                .build_input_stream(
                    &config,
                    move |data: &[u16], _| {
                        handle_input_buffer(
                            &data_app,
                            &data_session,
                            &data_error,
                            &data_shared,
                            data,
                            stop_on_silence,
                        );
                    },
                    move |error| {
                        handle_stream_error(
                            &error_app,
                            &error_session,
                            &error_status,
                            &error_last,
                            &error_shared,
                            format!("The microphone stream failed: {error}"),
                        );
                    },
                    None,
                )
                .map_err(|error| format!("Could not start the microphone stream: {error}"))?
        }
        other => {
            return Err(format!(
                "The selected microphone uses an unsupported sample format: {other:?}"
            ));
        }
    };

    stream
        .play()
        .map_err(|error| format!("Could not start pulling microphone audio: {error}"))?;

    emit_status(
        state,
        app,
        RecordingStatusPayload {
            session_id: session_id.clone(),
            state: RecordingStatusKind::Listening,
            message: Some("Listening".to_string()),
            elapsed_ms: Some(0),
        },
    );

    {
        let mut guard = state.active.lock().map_err(lock_error)?;
        *guard = Some(ActiveRecording {
            session_id: session_id.clone(),
            audio_path: audio_path.clone(),
            stream: StreamHandle(stream),
            shared: shared.clone(),
        });
    }

    append_log(
        app,
        &format!(
            "session={} event=start microphone={} audio_path={}",
            session_id,
            microphone_source,
            audio_path.display()
        ),
    );

    spawn_capture_timeout_watchdog(
        state.last_status.clone(),
        state.last_error.clone(),
        app.clone(),
        session_id.clone(),
        shared,
    );

    Ok(RecordingSessionStart { session_id })
}

pub fn finish_recording(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    session_id: String,
) -> Result<NativeRecordingResult, String> {
    let active = take_active_session(state, &session_id)?;

    emit_status(
        state,
        app,
        RecordingStatusPayload {
            session_id: session_id.clone(),
            state: RecordingStatusKind::Stopping,
            message: Some("Stopping recorder".to_string()),
            elapsed_ms: Some(elapsed_ms(&active.shared)),
        },
    );

    drop(active.stream);

    emit_status(
        state,
        app,
        RecordingStatusPayload {
            session_id: session_id.clone(),
            state: RecordingStatusKind::Finalizing,
            message: Some("Finalizing audio".to_string()),
            elapsed_ms: Some(elapsed_ms(&active.shared)),
        },
    );

    let finalize_result = finalize_recording_file(active.shared.clone(), active.audio_path.clone());
    let result = match finalize_result {
        Ok(result) => result,
        Err(error) => {
            let error_payload = error_payload(session_id.clone(), error.0, error.1);
            emit_error(state, app, error_payload.clone());
            return Err(error_payload.message);
        }
    };

    append_log(
        app,
        &format!(
            "session={} event=wav_validated bytes={} duration_ms={} path={}",
            session_id,
            result.byte_count,
            result.duration_ms,
            result.audio_path
        ),
    );

    Ok(result)
}

pub fn cancel_recording(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    session_id: String,
) -> Result<(), String> {
    let Some(active) = state.active.lock().map_err(lock_error)?.take() else {
        return Ok(());
    };

    if active.session_id != session_id {
        let mut guard = state.active.lock().map_err(lock_error)?;
        *guard = Some(active);
        return Ok(());
    }

    drop(active.stream);
    if active.audio_path.exists() {
        let _ = fs::remove_file(&active.audio_path);
    }

    emit_status(
        state,
        app,
        RecordingStatusPayload {
            session_id: session_id.clone(),
            state: RecordingStatusKind::Cancelled,
            message: Some("Recording cancelled".to_string()),
            elapsed_ms: Some(elapsed_ms(&active.shared)),
        },
    );

    append_log(app, &format!("session={} event=cancelled", session_id));
    Ok(())
}

pub fn emit_transcribing_status(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    session_id: &str,
) {
    emit_status(
        state,
        app,
        RecordingStatusPayload {
            session_id: session_id.to_string(),
            state: RecordingStatusKind::Transcribing,
            message: Some("Transcribing".to_string()),
            elapsed_ms: None,
        },
    );
}

pub fn emit_done_status(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    session_id: &str,
) {
    emit_status(
        state,
        app,
        RecordingStatusPayload {
            session_id: session_id.to_string(),
            state: RecordingStatusKind::Done,
            message: Some("Transcript ready".to_string()),
            elapsed_ms: None,
        },
    );
}

pub fn emit_transcription_error(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    session_id: &str,
    error_type: RecordingErrorType,
    message: String,
) {
    emit_error(
        state,
        app,
        RecordingErrorPayload {
            session_id: session_id.to_string(),
            error_type,
            message,
        },
    );
}

pub fn get_recorder_diagnostics(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    microphone_source: &str,
) -> Result<RecorderDiagnostics, String> {
    let (selected_input_id, selected_input_name) = resolve_selected_microphone_name(microphone_source)?;
    let active_session_id = state
        .active
        .lock()
        .map_err(lock_error)?
        .as_ref()
        .map(|active| active.session_id.clone());

    Ok(RecorderDiagnostics {
        permission_status: microphone_permission_status()?,
        selected_input_id,
        selected_input_name,
        active_session_id,
        last_status: state
            .last_status
            .lock()
            .map_err(lock_error)?
            .clone(),
        last_error: state.last_error.lock().map_err(lock_error)?.clone(),
        log_path: recorder_log_path(app)?.to_string_lossy().into_owned(),
    })
}

pub fn run_microphone_test(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    microphone_source: &str,
) -> Result<MicrophoneTestResult, String> {
    let started = start_recording(state, app, microphone_source, false)?;
    thread::sleep(Duration::from_millis(1_200));

    let active = state
        .active
        .lock()
        .map_err(lock_error)?
        .as_ref()
        .map(|active| active.session_id.clone());

    if active.as_deref() != Some(started.session_id.as_str()) {
        return Ok(MicrophoneTestResult {
            ok: false,
            session_id: started.session_id,
            message: "The microphone test stopped before audio capture became active.".to_string(),
        });
    }

    let capture_alive = state
        .active
        .lock()
        .map_err(lock_error)?
        .as_ref()
        .map(|active| {
            active
                .shared
                .lock()
                .map(|shared| shared.capture_alive)
                .unwrap_or(false)
        })
        .unwrap_or(false);

    let _ = cancel_recording(state, app, started.session_id.clone());

    Ok(MicrophoneTestResult {
        ok: capture_alive,
        session_id: started.session_id,
        message: if capture_alive {
            "The native recorder received microphone samples successfully.".to_string()
        } else {
            "The native recorder never received microphone samples. Check macOS microphone privacy and the selected input device.".to_string()
        },
    })
}

fn take_active_session(
    state: &State<'_, NativeRecordingState>,
    session_id: &str,
) -> Result<ActiveRecording, String> {
    let mut guard = state.active.lock().map_err(lock_error)?;
    let Some(active) = guard.take() else {
        return Err("There is no active recording session.".to_string());
    };

    if active.session_id != session_id {
        *guard = Some(active);
        return Err("The active recording session changed before it could be finalized.".to_string());
    }

    Ok(active)
}

fn finalize_recording_file(
    shared: Arc<Mutex<SharedRecording>>,
    audio_path: PathBuf,
) -> Result<NativeRecordingResult, (RecordingErrorType, String)> {
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        let result = finalize_recording_file_inner(shared, audio_path);
        let _ = tx.send(result);
    });

    rx.recv_timeout(Duration::from_millis(FINALIZE_TIMEOUT_MS))
        .map_err(|_| {
            (
                RecordingErrorType::WavFinalizeError,
                "The recorder took too long to finalize the WAV file.".to_string(),
            )
        })?
}

fn finalize_recording_file_inner(
    shared: Arc<Mutex<SharedRecording>>,
    audio_path: PathBuf,
) -> Result<NativeRecordingResult, (RecordingErrorType, String)> {
    let (writer, sample_rate, channels, total_samples, fatal_error) = {
        let mut guard = shared.lock().map_err(|_| {
            (
                RecordingErrorType::WavFinalizeError,
                "The recorder state was poisoned while finalizing the WAV file.".to_string(),
            )
        })?;

        (
            guard.writer.take(),
            guard.sample_rate,
            guard.channels,
            guard.total_samples,
            guard.fatal_error.clone(),
        )
    };

    if let Some(error) = fatal_error {
        return Err((error.error_type, error.message));
    }

    let Some(writer) = writer else {
        return Err((
            RecordingErrorType::WavFinalizeError,
            "The recorder never created a writable WAV file.".to_string(),
        ));
    };

    writer.finalize().map_err(|error| {
        (
            RecordingErrorType::WavFinalizeError,
            format!("Could not finalize the recorded WAV file: {error}"),
        )
    })?;

    let metadata = fs::metadata(&audio_path).map_err(|error| {
        (
            RecordingErrorType::WavFinalizeError,
            format!("Could not read the recorded WAV file metadata: {error}"),
        )
    })?;

    let byte_count = metadata.len() as usize;
    if byte_count <= 44 || total_samples == 0 {
        let _ = fs::remove_file(&audio_path);
        return Err((
            RecordingErrorType::EmptyAudio,
            "The recording did not contain any usable microphone audio.".to_string(),
        ));
    }

    let frame_count = total_samples / channels as u64;
    let duration_ms = frame_count
        .saturating_mul(1_000)
        .saturating_div(sample_rate as u64);

    if duration_ms < MIN_VALID_DURATION_MS {
        let _ = fs::remove_file(&audio_path);
        return Err((
            RecordingErrorType::EmptyAudio,
            "The recording was too short. Speak for a little longer and try again.".to_string(),
        ));
    }

    Ok(NativeRecordingResult {
        audio_path: audio_path.to_string_lossy().into_owned(),
        byte_count,
        duration_ms,
    })
}

fn handle_input_buffer<T>(
    app: &AppHandle,
    session_id: &str,
    last_error: &Arc<Mutex<Option<RecordingErrorPayload>>>,
    shared: &Arc<Mutex<SharedRecording>>,
    data: &[T],
    stop_on_silence: bool,
) where
    T: Copy + Send + 'static,
{
    if data.is_empty() {
        return;
    }

    let now = Instant::now();
    let mut samples_i16 = Vec::with_capacity(data.len());
    let mut peak = 0.0f32;

    for sample in data {
        let normalized = normalized_sample(*sample);
        peak = peak.max(normalized.abs());
        samples_i16.push(to_i16(*sample));
    }

    let mut guard = match shared.lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };

    if let Some(writer) = guard.writer.as_mut() {
        for sample in &samples_i16 {
            if writer.write_sample(*sample).is_err() {
                let error = RecordingErrorPayload {
                    session_id: session_id.to_string(),
                    error_type: RecordingErrorType::WavFinalizeError,
                    message: "The native recorder could not write to the WAV file.".to_string(),
                };
                guard.fatal_error = Some(error.clone());
                if let Ok(mut last_error_guard) = last_error.lock() {
                    *last_error_guard = Some(error.clone());
                }
                let _ = app.emit("recording://error", error);
                return;
            }
        }
    }

    guard.total_samples += samples_i16.len() as u64;
    guard.capture_alive = true;

    if peak >= SILENCE_THRESHOLD {
        guard.last_voice_at = Some(now);
        guard.silence_emitted = false;
    }

    let should_emit_level = guard
        .last_level_emit
        .map(|last_emit| now.duration_since(last_emit) >= Duration::from_millis(LEVEL_EMIT_INTERVAL_MS))
        .unwrap_or(true);

    if should_emit_level {
        guard.last_level_emit = Some(now);
        let elapsed_ms = guard
            .total_samples
            .saturating_div(guard.channels as u64)
            .saturating_mul(1_000)
            .saturating_div(guard.sample_rate as u64);
        let _ = app.emit(
            "recording://level",
            RecordingLevelPayload {
                session_id: session_id.to_string(),
                level: peak.clamp(0.02, 1.0),
                elapsed_ms,
            },
        );
    }

    if stop_on_silence
        && guard.capture_alive
        && !guard.silence_emitted
        && guard
            .last_voice_at
            .map(|last_voice| now.duration_since(last_voice) >= Duration::from_millis(SILENCE_TRIGGER_MS))
            .unwrap_or(false)
    {
        guard.silence_emitted = true;
        let _ = app.emit("recording://silence", session_id.to_string());
    }
}

fn handle_stream_error(
    app: &AppHandle,
    session_id: &str,
    last_status: &Arc<Mutex<Option<RecordingStatusPayload>>>,
    last_error: &Arc<Mutex<Option<RecordingErrorPayload>>>,
    shared: &Arc<Mutex<SharedRecording>>,
    message: String,
) {
    let error = RecordingErrorPayload {
        session_id: session_id.to_string(),
        error_type: RecordingErrorType::DeviceError,
        message,
    };

    if let Ok(mut guard) = shared.lock() {
        guard.fatal_error = Some(error.clone());
    }

    if let Ok(mut guard) = last_error.lock() {
        *guard = Some(error.clone());
    }

    if let Ok(mut guard) = last_status.lock() {
        *guard = Some(RecordingStatusPayload {
            session_id: session_id.to_string(),
            state: RecordingStatusKind::Error,
            message: Some(error.message.clone()),
            elapsed_ms: None,
        });
    }

    let _ = app.emit("recording://error", error);
}

fn emit_status(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    payload: RecordingStatusPayload,
) {
    if let Ok(mut guard) = state.last_status.lock() {
        *guard = Some(payload.clone());
    }

    append_log(
        app,
        &format!(
            "session={} event=status state={:?} message={}",
            payload.session_id,
            payload.state,
            payload.message.clone().unwrap_or_default()
        ),
    );

    let _ = app.emit("recording://status", payload);
}

fn emit_error(
    state: &State<'_, NativeRecordingState>,
    app: &AppHandle,
    payload: RecordingErrorPayload,
) {
    if let Ok(mut guard) = state.last_error.lock() {
        *guard = Some(payload.clone());
    }

    if let Ok(mut guard) = state.last_status.lock() {
        *guard = Some(RecordingStatusPayload {
            session_id: payload.session_id.clone(),
            state: RecordingStatusKind::Error,
            message: Some(payload.message.clone()),
            elapsed_ms: None,
        });
    }

    append_log(
        app,
        &format!(
            "session={} event=error type={:?} message={}",
            payload.session_id, payload.error_type, payload.message
        ),
    );

    let _ = app.emit("recording://error", payload);
}

fn clear_last_error(state: &State<'_, NativeRecordingState>) {
    if let Ok(mut guard) = state.last_error.lock() {
        *guard = None;
    }
}

fn resolve_input_device(selection: &str) -> Result<(cpal::Device, String), String> {
    let host = cpal::default_host();

    if selection == "system-default" {
        let device = host
            .default_input_device()
            .ok_or_else(|| "No default input device is available on this Mac.".to_string())?;
        let name = device
            .name()
            .unwrap_or_else(|_| "System Default".to_string());
        return Ok((device, name));
    }

    let mut input_devices = host
        .input_devices()
        .map_err(|error| format!("Could not enumerate microphone inputs: {error}"))?;

    input_devices
        .find_map(|device| {
            device
                .name()
                .ok()
                .filter(|name| name == selection)
                .map(|name| (device, name))
        })
        .ok_or_else(|| {
            format!(
                "The selected microphone `{selection}` is not currently available on this Mac."
            )
        })
}

fn resolve_selected_microphone_name(selection: &str) -> Result<(String, String), String> {
    if selection == "system-default" {
        return Ok(("system-default".to_string(), "System Default".to_string()));
    }

    let (_, name) = resolve_input_device(selection)?;
    Ok((selection.to_string(), name))
}

fn create_temp_recording_path() -> Result<PathBuf, String> {
    let temp_dir = std::env::temp_dir().join("voice-text-recordings");
    fs::create_dir_all(&temp_dir)
        .map_err(|error| format!("Could not create the temporary recording directory: {error}"))?;
    cleanup_stale_recordings(&temp_dir);

    Ok(temp_dir.join(format!("recording-{}.wav", new_session_id()?)))
}

fn create_wav_writer(
    audio_path: &Path,
    channels: u16,
    sample_rate: u32,
) -> Result<WavWriter<BufWriter<File>>, String> {
    let file = File::create(audio_path)
        .map_err(|error| format!("Could not create the temporary WAV file: {error}"))?;
    let writer = BufWriter::new(file);
    WavWriter::new(
        writer,
        WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: WavSampleFormat::Int,
        },
    )
    .map_err(|error| format!("Could not initialize the temporary WAV file: {error}"))
}

fn spawn_capture_timeout_watchdog(
    last_status: Arc<Mutex<Option<RecordingStatusPayload>>>,
    last_error: Arc<Mutex<Option<RecordingErrorPayload>>>,
    app: AppHandle,
    session_id: String,
    shared: Arc<Mutex<SharedRecording>>,
) {
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(CAPTURE_TIMEOUT_MS));

        let should_fail = shared
            .lock()
            .map(|guard| !guard.capture_alive && guard.fatal_error.is_none())
            .unwrap_or(false);

        if !should_fail {
            return;
        }

        let error = RecordingErrorPayload {
            session_id: session_id.clone(),
            error_type: RecordingErrorType::CaptureTimeout,
            message: "The recorder never received microphone samples. Check macOS microphone privacy and the selected input device.".to_string(),
        };

        if let Ok(mut guard) = shared.lock() {
            guard.fatal_error = Some(error.clone());
        }

        if let Ok(mut guard) = last_error.lock() {
            *guard = Some(error.clone());
        }

        if let Ok(mut guard) = last_status.lock() {
            *guard = Some(RecordingStatusPayload {
                session_id: session_id.clone(),
                state: RecordingStatusKind::Error,
                message: Some(error.message.clone()),
                elapsed_ms: Some(CAPTURE_TIMEOUT_MS),
            });
        }

        append_log(
            &app,
            &format!(
                "session={} event=error type={:?} message={}",
                error.session_id, error.error_type, error.message
            ),
        );
        let _ = app.emit("recording://error", error);
    });
}

fn request_microphone_access() -> Result<bool, String> {
    Ok(!matches!(
        microphone_permission_status()?,
        MicrophonePermissionStatus::Denied | MicrophonePermissionStatus::Restricted
    ))
}

fn permission_message(status: MicrophonePermissionStatus) -> String {
    match status {
        MicrophonePermissionStatus::Denied => {
            "Microphone access is denied. Enable Voice Text in System Settings > Privacy & Security > Microphone.".to_string()
        }
        MicrophonePermissionStatus::Restricted => {
            "Microphone access is restricted on this Mac by system policy or parental controls.".to_string()
        }
        MicrophonePermissionStatus::NotDetermined => {
            "macOS has not decided microphone permission yet.".to_string()
        }
        MicrophonePermissionStatus::Authorized | MicrophonePermissionStatus::Unknown => {
            "Microphone permission status is unknown.".to_string()
        }
    }
}

fn append_log(app: &AppHandle, line: &str) {
    let Ok(path) = recorder_log_path(app) else {
        return;
    };

    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return;
        }
    }

    rotate_log_if_needed(&path);

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{timestamp}] {line}");
    }
}

fn rotate_log_if_needed(path: &Path) {
    let Ok(metadata) = fs::metadata(path) else {
        return;
    };

    if metadata.len() < MAX_LOG_SIZE_BYTES {
        return;
    }

    let rolled = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(Path::new(RECORDER_LOG_ROLLED_FILE).file_name().unwrap_or_default());
    let _ = fs::remove_file(&rolled);
    let _ = fs::rename(path, rolled);
}

fn recorder_log_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|path| path.join(RECORDER_LOG_FILE))
        .map_err(|error| format!("Could not resolve the recorder log path: {error}"))
}

fn cleanup_stale_recordings(temp_dir: &Path) {
    let max_age = Duration::from_secs(60 * 60 * 12);
    let now = SystemTime::now();

    let Ok(entries) = fs::read_dir(temp_dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        let Ok(elapsed) = now.duration_since(modified) else {
            continue;
        };
        if elapsed >= max_age {
            let _ = fs::remove_file(path);
        }
    }
}

fn new_session_id() -> Result<String, String> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_millis();
    Ok(format!("session-{}-{millis}", std::process::id()))
}

fn audio_media_type() -> &'static objc2_foundation::NSString {
    ns_string!("soun")
}

fn lock_error(_: std::sync::PoisonError<std::sync::MutexGuard<'_, impl Sized>>) -> String {
    "The recorder state became unavailable because a previous operation panicked.".to_string()
}

fn error_payload(
    session_id: String,
    error_type: RecordingErrorType,
    message: String,
) -> RecordingErrorPayload {
    RecordingErrorPayload {
        session_id,
        error_type,
        message,
    }
}

fn elapsed_ms(shared: &Arc<Mutex<SharedRecording>>) -> u64 {
    shared
        .lock()
        .map(|guard| {
            guard
                .total_samples
                .saturating_div(guard.channels as u64)
                .saturating_mul(1_000)
                .saturating_div(guard.sample_rate as u64)
        })
        .unwrap_or(0)
}

fn normalized_sample<T>(sample: T) -> f32
where
    T: Copy,
{
    let value = to_i16(sample);
    value as f32 / i16::MAX as f32
}

fn to_i16<T>(sample: T) -> i16
where
    T: Copy,
{
    unsafe {
        if std::mem::size_of::<T>() == std::mem::size_of::<f32>() {
            let value = *(&sample as *const T as *const f32);
            return (value.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        }

        if std::mem::size_of::<T>() == std::mem::size_of::<i16>() {
            return *(&sample as *const T as *const i16);
        }

        if std::mem::size_of::<T>() == std::mem::size_of::<u16>() {
            let value = *(&sample as *const T as *const u16);
            return (value as i32 - i16::MAX as i32 - 1) as i16;
        }
    }

    0
}
