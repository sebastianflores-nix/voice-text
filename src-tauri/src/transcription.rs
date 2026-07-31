use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use once_cell::sync::Lazy;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

static SIDE_CAR: Lazy<Mutex<Option<SidecarProcess>>> = Lazy::new(|| Mutex::new(None));
static STREAM_SIDE_CAR: Lazy<Mutex<Option<SidecarProcess>>> = Lazy::new(|| Mutex::new(None));

const MODEL_NAME: &str = "small";
const DEVICE: &str = "cpu";
const COMPUTE_TYPE: &str = "int8";
const BEAM_SIZE: &str = "1";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredRecording {
    pub audio_path: String,
    pub byte_count: usize,
    pub duration_ms: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionResult {
    pub model: String,
    pub detected_language: Option<String>,
    pub language_probability: Option<f64>,
    pub transcription_seconds: f64,
    pub text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScriptOutput {
    model: String,
    detected_language: Option<String>,
    language_probability: Option<f64>,
    transcription_seconds: f64,
    text: String,
}

#[allow(dead_code)]
#[derive(Debug)]
struct SidecarProcess {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
}

pub fn save_recording_audio(bytes: Vec<u8>, extension: String) -> Result<StoredRecording, String> {
    if bytes.is_empty() {
        return Err("The recording did not contain any audio data.".to_string());
    }

    let sanitized_extension = sanitize_extension(&extension);
    let temp_dir = std::env::temp_dir().join("voice-to-text-overlay");
    fs::create_dir_all(&temp_dir).map_err(stringify_error)?;
    cleanup_stale_recordings(&temp_dir);

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(stringify_error)?
        .as_millis();
    let file_name = format!(
        "recording-{}-{}.{}",
        std::process::id(),
        timestamp,
        sanitized_extension
    );
    let audio_path = temp_dir.join(file_name);

    fs::write(&audio_path, bytes.as_slice()).map_err(stringify_error)?;

    Ok(StoredRecording {
        audio_path: audio_path.to_string_lossy().into_owned(),
        byte_count: bytes.len(),
        duration_ms: 0,
    })
}

pub fn transcribe_audio(audio_path: String, language: String) -> Result<TranscriptionResult, String> {
    let audio_path = PathBuf::from(audio_path);
    let mut cleanup = TempAudioFileCleanup::new(audio_path.clone());
    let t_start = std::time::Instant::now();

    if !audio_path.exists() {
        return Err(format!(
            "The audio file was not found: {}",
            audio_path.to_string_lossy()
        ));
    }

    let repo_root = repo_root()?;

    // Try the persistent sidecar first.
    match transcribe_via_sidecar(&repo_root, &audio_path, &language) {
        Ok(parsed) => {
            let t_done = t_start.elapsed().as_secs_f64();
            println!(
                "[transcription] model={} device={} compute={} total_secs={:.3} (sidecar)",
                parsed.model, DEVICE, COMPUTE_TYPE, t_done
            );

            cleanup.disarm();
            let _ = fs::remove_file(&audio_path);

            return Ok(TranscriptionResult {
                model: parsed.model,
                detected_language: parsed.detected_language,
                language_probability: parsed.language_probability,
                transcription_seconds: parsed.transcription_seconds,
                text: parsed.text,
            });
        }
        Err(sidecar_error) => {
            println!("[transcription] sidecar fallback: {sidecar_error}");
        }
    }

    // Fallback to one-shot CLI.
    let python_path = repo_root.join(".venv/bin/python");
    let script_path = repo_root.join("scripts/transcribe_file.py");

    if !python_path.exists() {
        return Err(format!(
            "Python runtime not found at {}. Create the project venv and install requirements before running the app.",
            python_path.to_string_lossy()
        ));
    }

    if !script_path.exists() {
        return Err(format!(
            "Transcription script not found at {}.",
            script_path.to_string_lossy()
        ));
    }

    let output = Command::new(&python_path)
        .current_dir(&repo_root)
        .arg(&script_path)
        .arg("--model")
        .arg(MODEL_NAME)
        .arg("--language")
        .arg(language)
        .arg("--device")
        .arg(DEVICE)
        .arg("--compute-type")
        .arg(COMPUTE_TYPE)
        .arg("--beam-size")
        .arg(BEAM_SIZE)
        .arg(audio_path.as_os_str())
        .env("OMP_NUM_THREADS", "4")
        .output()
        .map_err(|error| {
            format!(
                "Could not launch the faster-whisper sidecar via {}: {error}",
                python_path.to_string_lossy()
            )
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "The faster-whisper sidecar exited without a readable error.".to_string()
        } else {
            classify_sidecar_error(&stderr)
        });
    }

    let stdout = String::from_utf8(output.stdout)
        .map_err(|error| format!("Transcription output was not valid UTF-8: {error}"))?;
    let parsed: ScriptOutput = serde_json::from_str(stdout.trim()).map_err(|error| {
        format!("Could not parse transcription output from the Python sidecar: {error}")
    })?;
    let t_done = t_start.elapsed().as_secs_f64();
    println!(
        "[transcription] model={} device={} compute={} total_secs={:.3}",
        parsed.model, DEVICE, COMPUTE_TYPE, t_done
    );

    cleanup.disarm();
    let _ = fs::remove_file(&audio_path);

    Ok(TranscriptionResult {
        model: parsed.model,
        detected_language: parsed.detected_language,
        language_probability: parsed.language_probability,
        transcription_seconds: parsed.transcription_seconds,
        text: parsed.text,
    })
}

fn repo_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|path| path.to_path_buf())
        .ok_or_else(|| "Could not resolve the repository root from src-tauri.".to_string())
}

fn sanitize_extension(extension: &str) -> String {
    let sanitized: String = extension
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect();

    if sanitized.is_empty() {
        "webm".to_string()
    } else {
        sanitized
    }
}

fn stringify_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn classify_sidecar_error(stderr: &str) -> String {
    let lower = stderr.to_lowercase();

    if lower.contains("model is not cached locally")
        || lower.contains("snapshot folder")
        || lower.contains("appropriate snapshot folder")
        || lower.contains("requested files in the disk cache")
        || lower.contains("local_files_only")
    {
        "The faster-whisper model is not cached locally yet. Run the smoke test once while online to download the model, then try again.".to_string()
    } else if lower.contains("faster-whisper is not installed") {
        "The Python sidecar dependencies are missing. Activate the project venv and run `python -m pip install -r requirements.txt`.".to_string()
    } else {
        stderr.to_string()
    }
}

fn spawn_stream_sidecar(repo_root: &Path) -> Result<SidecarProcess, String> {
    let python_path = repo_root.join(".venv/bin/python");
    let server_path = repo_root.join("scripts/transcribe_stream_server.py");

    if !python_path.exists() {
        return Err("Python runtime not found for stream sidecar".to_string());
    }
    if !server_path.exists() {
        return Err("Streaming transcription script not found".to_string());
    }

    let mut child = Command::new(&python_path)
        .current_dir(repo_root)
        .arg(&server_path)
        .arg("--model")
        .arg(MODEL_NAME)
        .arg("--device")
        .arg(DEVICE)
        .arg("--compute-type")
        .arg(COMPUTE_TYPE)
        .arg("--beam-size")
        .arg(BEAM_SIZE)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("Could not start streaming sidecar: {err}"))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Could not open streaming sidecar stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Could not open streaming sidecar stdout".to_string())?;

    Ok(SidecarProcess {
        child,
        stdin,
        reader: BufReader::new(stdout),
    })
}

fn send_stream_request(
    sidecar: &mut SidecarProcess,
    payload: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let req_str = payload.to_string();
    writeln!(sidecar.stdin, "{req_str}")
        .map_err(|err| format!("Stream sidecar stdin write failed: {err}"))?;

    let mut line = String::new();
    sidecar
        .reader
        .read_line(&mut line)
        .map_err(|err| format!("Stream sidecar stdout read failed: {err}"))?;

    let response: serde_json::Value = serde_json::from_str(line.trim())
        .map_err(|err| format!("Could not parse stream sidecar response: {err}"))?;

    Ok(response)
}

pub fn stream_start(repo_root: &Path, language: &str) -> Result<String, String> {
    let mut guard = STREAM_SIDE_CAR
        .lock()
        .map_err(|_| "Could not lock streaming sidecar mutex".to_string())?;

    if guard.is_none() {
        *guard = Some(spawn_stream_sidecar(repo_root)?);
    }

    let session_id = Uuid::new_v4().to_string();
    let req_id = Uuid::new_v4().to_string();
    let payload = json!({
        "id": req_id,
        "cmd": "start",
        "sessionId": session_id,
        "language": language,
    });

    let resp = match send_stream_request(guard.as_mut().unwrap(), payload) {
        Ok(resp) => resp,
        Err(err) => {
            *guard = None;
            return Err(err);
        }
    };

    if resp.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Ok(session_id)
    } else {
        let msg = resp
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Streaming start failed");
        Err(msg.to_string())
    }
}

pub fn stream_send_audio_chunk(
    repo_root: &Path,
    session_id: &str,
    chunk: &[u8],
) -> Result<Option<String>, String> {
    let mut guard = STREAM_SIDE_CAR
        .lock()
        .map_err(|_| "Could not lock streaming sidecar mutex".to_string())?;

    if guard.is_none() {
        *guard = Some(spawn_stream_sidecar(repo_root)?);
    }

    let req_id = Uuid::new_v4().to_string();
    let payload = json!({
        "id": req_id,
        "cmd": "audio",
        "sessionId": session_id,
        "chunkB64": B64.encode(chunk),
    });

    let resp = match send_stream_request(guard.as_mut().unwrap(), payload) {
        Ok(resp) => resp,
        Err(err) => {
            *guard = None;
            return Err(err);
        }
    };

    if resp.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        let partial = resp
            .get("partial")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        Ok(partial)
    } else {
        let msg = resp
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Streaming audio send failed");
        Err(msg.to_string())
    }
}

pub fn stream_stop(
    repo_root: &Path,
    session_id: &str,
    language: &str,
) -> Result<TranscriptionResult, String> {
    let mut guard = STREAM_SIDE_CAR
        .lock()
        .map_err(|_| "Could not lock streaming sidecar mutex".to_string())?;

    if guard.is_none() {
        *guard = Some(spawn_stream_sidecar(repo_root)?);
    }

    let req_id = Uuid::new_v4().to_string();
    let payload = json!({
        "id": req_id,
        "cmd": "stop",
        "sessionId": session_id,
        "language": language,
    });

    let resp = match send_stream_request(guard.as_mut().unwrap(), payload) {
        Ok(resp) => resp,
        Err(err) => {
            *guard = None;
            return Err(err);
        }
    };

    if resp.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let msg = resp
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Streaming stop failed");
        return Err(msg.to_string());
    }

    Ok(TranscriptionResult {
        model: resp
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or(MODEL_NAME)
            .to_string(),
        detected_language: resp
            .get("detectedLanguage")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        language_probability: resp.get("languageProbability").and_then(|v| v.as_f64()),
        transcription_seconds: resp
            .get("transcriptionSeconds")
            .and_then(|v| v.as_f64())
            .unwrap_or_default(),
        text: resp
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
    })
}

fn transcribe_via_sidecar(
    repo_root: &Path,
    audio_path: &Path,
    language: &str,
) -> Result<ScriptOutput, String> {
    let mut guard = SIDE_CAR
        .lock()
        .map_err(|_| "Could not lock sidecar mutex".to_string())?;

    if guard.is_none() {
        *guard = Some(spawn_sidecar(repo_root)?);
    }

    // If spawn failed after this point, reset and error out so fallback path can run.
    let result = send_sidecar_request(guard.as_mut().unwrap(), audio_path, language);
    if result.is_err() {
        *guard = None;
    }
    result
}

fn spawn_sidecar(repo_root: &Path) -> Result<SidecarProcess, String> {
    let python_path = repo_root.join(".venv/bin/python");
    let server_path = repo_root.join("scripts/transcribe_server.py");

    if !python_path.exists() {
        return Err("Python runtime not found for sidecar".to_string());
    }
    if !server_path.exists() {
        return Err("Transcribe server script not found".to_string());
    }

    let mut child = Command::new(&python_path)
        .current_dir(repo_root)
        .arg(&server_path)
        .arg("--model")
        .arg(MODEL_NAME)
        .arg("--device")
        .arg(DEVICE)
        .arg("--compute-type")
        .arg(COMPUTE_TYPE)
        .arg("--beam-size")
        .arg(BEAM_SIZE)
        .env("OMP_NUM_THREADS", "4")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("Could not start transcribe sidecar: {err}"))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Could not open sidecar stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Could not open sidecar stdout".to_string())?;

    Ok(SidecarProcess {
        child,
        stdin,
        reader: BufReader::new(stdout),
    })
}

fn send_sidecar_request(
    sidecar: &mut SidecarProcess,
    audio_path: &Path,
    language: &str,
) -> Result<ScriptOutput, String> {
    let req_id = Uuid::new_v4().to_string();
    let payload = json!({
        "id": req_id,
        "audioPath": audio_path,
        "language": language,
        "beamSize": BEAM_SIZE,
    });

    writeln!(sidecar.stdin, "{}", payload.to_string())
        .map_err(|err| format!("Sidecar stdin write failed: {err}"))?;

    let mut line = String::new();
    sidecar
        .reader
        .read_line(&mut line)
        .map_err(|err| format!("Sidecar stdout read failed: {err}"))?;

    let response: serde_json::Value = serde_json::from_str(line.trim())
        .map_err(|err| format!("Could not parse sidecar response: {err}"))?;

    if response.get("id").and_then(|v| v.as_str()) != Some(req_id.as_str()) {
        return Err("Sidecar response mismatch".to_string());
    }

    if response.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let err_msg = response
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown sidecar error");
        return Err(err_msg.to_string());
    }

    Ok(ScriptOutput {
        model: response
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or(MODEL_NAME)
            .to_string(),
        detected_language: response
            .get("detectedLanguage")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        language_probability: response
            .get("languageProbability")
            .and_then(|v| v.as_f64()),
        transcription_seconds: response
            .get("transcriptionSeconds")
            .and_then(|v| v.as_f64())
            .unwrap_or_default(),
        text: response
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
    })
}

pub fn warm_sidecar(repo_root: &Path) {
    if let Ok(mut guard) = SIDE_CAR.lock() {
        if guard.is_none() {
            if let Ok(sidecar) = spawn_sidecar(repo_root) {
                *guard = Some(sidecar);
            }
        }
    }
}

pub fn warm_stream_sidecar(repo_root: &Path) {
    if let Ok(mut guard) = STREAM_SIDE_CAR.lock() {
        if guard.is_none() {
            if let Ok(sidecar) = spawn_stream_sidecar(repo_root) {
                *guard = Some(sidecar);
            }
        }
    }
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

struct TempAudioFileCleanup {
    audio_path: PathBuf,
    armed: bool,
}

impl TempAudioFileCleanup {
    fn new(audio_path: PathBuf) -> Self {
        Self {
            audio_path,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempAudioFileCleanup {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.audio_path);
        }
    }
}
