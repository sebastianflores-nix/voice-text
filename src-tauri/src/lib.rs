#[cfg(not(target_os = "macos"))]
compile_error!("Voice Text is intentionally macOS-only.");

mod overlay;
mod recording;
mod settings;
mod transcription;

use std::{process::Command, sync::Mutex};

use serde::Serialize;
use tauri::{ActivationPolicy, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt as AutostartExt;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

struct AppBootstrapState {
    shortcut_error: Mutex<Option<String>>,
    settings: Mutex<settings::AppSettings>,
}

impl Default for AppBootstrapState {
    fn default() -> Self {
        Self {
            shortcut_error: Mutex::new(None),
            settings: Mutex::new(settings::AppSettings::default()),
        }
    }
}

impl AppBootstrapState {
    fn set_shortcut_error(&self, message: String) {
        if let Ok(mut guard) = self.shortcut_error.lock() {
            *guard = Some(message);
        }
    }

    fn shortcut_error(&self) -> Option<String> {
        self.shortcut_error.lock().ok().and_then(|guard| guard.clone())
    }

    fn clear_shortcut_error(&self) {
        if let Ok(mut guard) = self.shortcut_error.lock() {
            *guard = None;
        }
    }

    fn settings(&self) -> settings::AppSettings {
        self.settings
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    fn set_settings(&self, settings: settings::AppSettings) {
        if let Ok(mut guard) = self.settings.lock() {
            *guard = settings;
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BootstrapStatus {
    current_shortcut: String,
    settings_shortcut: String,
    shortcut_error: Option<String>,
}

#[tauri::command]
fn get_bootstrap_status(state: State<'_, AppBootstrapState>) -> BootstrapStatus {
    let settings = state.settings();
    BootstrapStatus {
        current_shortcut: settings.open_recording_shortcut,
        settings_shortcut: settings.open_settings_shortcut,
        shortcut_error: state.shortcut_error(),
    }
}

#[tauri::command]
fn get_settings(state: State<'_, AppBootstrapState>) -> settings::AppSettings {
    state.settings()
}

#[tauri::command]
fn show_settings_window(app: tauri::AppHandle) -> Result<(), String> {
    overlay::show_settings_window(&app)
}

#[tauri::command]
fn show_recording_overlay(app: tauri::AppHandle) -> Result<(), String> {
    overlay::show_overlay(&app)
}

#[tauri::command]
fn hide_overlay(app: tauri::AppHandle) -> Result<(), String> {
    overlay::hide_overlay(&app)
}

#[tauri::command]
fn show_floating_icon(app: tauri::AppHandle) -> Result<(), String> {
    overlay::show_floating(&app)
}

#[tauri::command]
fn hide_floating_icon(app: tauri::AppHandle) -> Result<(), String> {
    overlay::hide_floating(&app)
}

#[tauri::command]
fn disable_floating_icon(
    app: tauri::AppHandle,
    state: State<'_, AppBootstrapState>,
) -> Result<settings::AppSettings, String> {
    let mut current = state.settings();
    if !current.show_floating_icon {
        return Ok(current);
    }

    current.show_floating_icon = false;
    settings::persist_settings(&app, &current)?;
    state.set_settings(current.clone());
    let _ = overlay::hide_floating(&app);
    let _ = app.emit("settings://updated", current.clone());
    Ok(current)
}

#[tauri::command]
fn emit_overlay_shortcut_release(app: tauri::AppHandle) -> Result<(), String> {
    overlay::emit_shortcut_released(&app)
}

#[tauri::command]
fn copy_text(app: tauri::AppHandle, text: String) -> Result<(), String> {
    app.clipboard()
        .write_text(text)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn paste_clipboard() -> Result<(), String> {
    let output = Command::new("osascript")
        .args([
            "-e",
            r#"tell application "System Events" to delay 0.12"#,
            "-e",
            r#"tell application "System Events" to keystroke "v" using command down"#,
        ])
        .output()
        .map_err(|error| format!("Could not run the macOS paste automation: {error}"))?;

    if output.status.success() {
        println!("[paste] cmd+v ok");
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        println!("[paste] cmd+v failed: {stderr}");
        Err(if stderr.is_empty() {
            "macOS blocked the simulated paste shortcut.".to_string()
        } else {
            format!("macOS blocked the simulated paste shortcut: {stderr}")
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FocusProbe {
    status: String,
    bundle_id: Option<String>,
    role: Option<String>,
    subrole: Option<String>,
    editable: Option<bool>,
    is_text: bool,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FocusProbeAx {
    status: String,
    bundle_id: Option<String>,
    role: Option<String>,
    subrole: Option<String>,
    editable: Option<bool>,
    is_text: bool,
    error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PartialPayload {
    session_id: String,
    partial: String,
}

#[tauri::command]
fn check_text_focus() -> FocusProbe {
    let script = r#"tell application "System Events"
set frontProc to first process whose frontmost is true
set bundleId to bundle identifier of frontProc
try
    set focusedEl to value of attribute "AXFocusedUIElement" of frontProc
    set roleName to value of attribute "AXRole" of focusedEl
    set subroleName to ""
    try
        set subroleName to value of attribute "AXSubrole" of focusedEl
    end try
    set editableVal to ""
    try
        set editableVal to value of attribute "AXEditable" of focusedEl
    end try
    return bundleId & \"||\" & roleName & \"||\" & subroleName & \"||\" & editableVal
on error errMsg number errNum
    return \"ERROR||\" & bundleId & \"||\" & errNum & \"||\" & errMsg
end try
end tell"#;

    let output = Command::new("osascript")
        .args(["-e", script])
        .output()
        .map_err(|e| e.to_string());

    if let Err(err) = output {
        return FocusProbe {
            status: "error".into(),
            bundle_id: None,
            role: None,
            subrole: None,
            editable: None,
            is_text: false,
            error: Some(err),
        };
    }

    let stdout = String::from_utf8_lossy(&output.unwrap().stdout)
        .trim()
        .to_string();

    if stdout.starts_with("ERROR||") {
        return FocusProbe {
            status: "unknown".into(),
            bundle_id: None,
            role: None,
            subrole: None,
            editable: None,
            is_text: false,
            error: Some(stdout),
        };
    }

    let parts: Vec<&str> = stdout.split("||").collect();
    let bundle_id = parts.get(0).map(|s| s.to_string());
    let role = parts.get(1).map(|s| s.to_string());
    let subrole = parts.get(2).map(|s| s.to_string());
    let editable = parts
        .get(3)
        .and_then(|s| s.parse::<bool>().ok());

    let is_text = role
        .as_deref()
        .map(|r| r.to_lowercase().contains("text"))
        .unwrap_or(false)
        || editable.unwrap_or(false);

    FocusProbe {
        status: "ok".into(),
        bundle_id,
        role,
        subrole,
        editable,
        is_text,
        error: None,
    }
}

#[tauri::command]
fn check_text_focus_ax() -> FocusProbeAx {
    // Ensure the process is trusted; if not, return unknown with hint.
    let trusted = ax::is_process_trusted();
    if !trusted {
        return FocusProbeAx {
            status: "error".into(),
            bundle_id: None,
            role: None,
            subrole: None,
            editable: None,
            is_text: false,
            error: Some("Accessibility permission not granted".into()),
        };
    }

    match ax::focused_element() {
        Ok(el) => {
            let role = el.role;
            let subrole = el.subrole;
            let editable = el.editable;
            let is_text = el.is_text;
            FocusProbeAx {
                status: "ok".into(),
                bundle_id: None,
                role,
                subrole,
                editable,
                is_text,
                error: None,
            }
        }
        Err(err) => FocusProbeAx {
            status: "error".into(),
            bundle_id: None,
            role: None,
            subrole: None,
            editable: None,
            is_text: false,
            error: Some(err),
        },
    }
}

#[tauri::command]
fn insert_text_via_accessibility(text: String) -> Result<(), String> {
    let trusted = ax::is_process_trusted();
    if !trusted {
        return Err("Accessibility permission not granted".into());
    }

    let result = ax::insert_text(&text);
    println!(
        "[ax-insert] trusted={} result={:?}",
        trusted,
        result.as_ref().map(|_| "ok").unwrap_or("err")
    );
    result
}

#[tauri::command]
fn simulate_typing(text: String) -> Result<(), String> {
    let escaped = text.replace('\\', "\\\\").replace('\"', "\\\"");
    let script = format!(
        r#"tell application "System Events" to keystroke "{}""#,
        escaped
    );

    let output = Command::new("osascript")
        .args(["-e", script.as_str()])
        .output()
        .map_err(|error| format!("Could not run the typing automation: {error}"))?;

    if output.status.success() {
        println!("[type] keystroke ok");
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        println!("[type] keystroke failed: {stderr}");
        Err(if stderr.is_empty() {
            "macOS blocked the simulated typing.".to_string()
        } else {
            format!("macOS blocked the simulated typing: {stderr}")
        })
    }
}
#[tauri::command]
fn open_microphone_privacy_settings() -> Result<(), String> {
    let output = Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        .output()
        .map_err(|error| format!("Could not open macOS microphone privacy settings: {error}"))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            "macOS did not open the microphone privacy settings.".to_string()
        } else {
            format!("macOS did not open the microphone privacy settings: {stderr}")
        })
    }
}

#[tauri::command]
fn list_microphone_sources() -> Result<Vec<recording::MicrophoneDevice>, String> {
    recording::list_microphone_sources()
}

#[tauri::command]
fn get_microphone_permission_status() -> Result<recording::MicrophonePermissionStatus, String> {
    recording::microphone_permission_status()
}

#[tauri::command]
fn get_recorder_diagnostics(
    app: tauri::AppHandle,
    state: State<'_, recording::NativeRecordingState>,
    bootstrap_state: State<'_, AppBootstrapState>,
) -> Result<recording::RecorderDiagnostics, String> {
    let settings = bootstrap_state.settings();
    recording::get_recorder_diagnostics(&state, &app, &settings.microphone_source)
}

#[tauri::command]
fn run_microphone_test(
    app: tauri::AppHandle,
    state: State<'_, recording::NativeRecordingState>,
    bootstrap_state: State<'_, AppBootstrapState>,
) -> Result<recording::MicrophoneTestResult, String> {
    let settings = bootstrap_state.settings();
    recording::run_microphone_test(&state, &app, &settings.microphone_source)
}

#[tauri::command]
fn save_recording_audio(
    bytes: Vec<u8>,
    extension: String,
) -> Result<transcription::StoredRecording, String> {
    transcription::save_recording_audio(bytes, extension)
}

#[tauri::command]
fn start_native_recording(
    app: tauri::AppHandle,
    state: State<'_, recording::NativeRecordingState>,
    bootstrap_state: State<'_, AppBootstrapState>,
) -> Result<recording::RecordingSessionStart, String> {
    let settings = bootstrap_state.settings();
    recording::start_recording(
        &state,
        &app,
        &settings.microphone_source,
        settings.stop_on_silence,
    )
}

#[tauri::command]
fn finish_native_recording(
    app: tauri::AppHandle,
    state: State<'_, recording::NativeRecordingState>,
    session_id: String,
) -> Result<recording::NativeRecordingResult, String> {
    recording::finish_recording(&state, &app, session_id)
}

#[tauri::command]
fn cancel_native_recording(
    app: tauri::AppHandle,
    state: State<'_, recording::NativeRecordingState>,
    session_id: String,
) -> Result<(), String> {
    recording::cancel_recording(&state, &app, session_id)
}

#[tauri::command]
fn transcribe_audio(
    app: tauri::AppHandle,
    state: State<'_, recording::NativeRecordingState>,
    session_id: String,
    audio_path: String,
    language: String,
) -> Result<transcription::TranscriptionResult, String> {
    recording::emit_transcribing_status(&state, &app, &session_id);

    match transcription::transcribe_audio(audio_path, language) {
        Ok(result) => {
            recording::emit_done_status(&state, &app, &session_id);
            Ok(result)
        }
        Err(error) => {
            let error_type = classify_transcription_error(&error);
            recording::emit_transcription_error(&state, &app, &session_id, error_type, error.clone());
            Err(error)
        }
    }
}

#[tauri::command]
fn stream_start_transcription(language: String) -> Result<String, String> {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| "Could not resolve repo root".to_string())?
        .to_path_buf();
    transcription::stream_start(&repo_root, &language)
}

#[tauri::command]
fn stream_send_chunk(
    app: tauri::AppHandle,
    chunk: Vec<u8>,
    session_id: String,
) -> Result<Option<String>, String> {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| "Could not resolve repo root".to_string())?
        .to_path_buf();
    let partial = transcription::stream_send_audio_chunk(&repo_root, &session_id, &chunk)?;

    if let Some(ref text) = partial {
        let _ = app.emit(
            "recording://partial",
            PartialPayload {
                session_id: session_id.clone(),
                partial: text.clone(),
            },
        );
    }

    Ok(partial)
}

#[tauri::command]
fn stream_stop_transcription(
    session_id: String,
    language: String,
) -> Result<transcription::TranscriptionResult, String> {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| "Could not resolve repo root".to_string())?
        .to_path_buf();
    transcription::stream_stop(&repo_root, &session_id, &language)
}

#[tauri::command]
fn save_settings(
    app: tauri::AppHandle,
    state: State<'_, AppBootstrapState>,
    settings: settings::AppSettings,
) -> Result<settings::AppSettings, String> {
    settings::validate_settings(&settings)?;
    validate_microphone_selection(&settings.microphone_source)?;

    let current_settings = state.settings();
    let shortcuts_changed = current_settings.open_recording_shortcut != settings.open_recording_shortcut
        || current_settings.open_settings_shortcut != settings.open_settings_shortcut;
    let launch_changed = current_settings.launch_at_startup != settings.launch_at_startup;
    let menu_changed = current_settings.menu_bar_only != settings.menu_bar_only;

    if shortcuts_changed {
        replace_registered_shortcuts(&app, &current_settings, &settings)?;
    }

    if launch_changed {
        if let Err(error) = apply_launch_at_startup(&app, settings.launch_at_startup) {
            if shortcuts_changed {
                let _ = replace_registered_shortcuts(&app, &settings, &current_settings);
            }
            return Err(error);
        }
    }

    if menu_changed {
        if let Err(error) = apply_menu_bar_mode(&app, settings.menu_bar_only) {
            if launch_changed {
                let _ = apply_launch_at_startup(&app, current_settings.launch_at_startup);
            }
            if shortcuts_changed {
                let _ = replace_registered_shortcuts(&app, &settings, &current_settings);
            }
            return Err(error);
        }
    }

    if let Err(error) = settings::persist_settings(&app, &settings) {
        if menu_changed {
            let _ = apply_menu_bar_mode(&app, current_settings.menu_bar_only);
        }
        if launch_changed {
            let _ = apply_launch_at_startup(&app, current_settings.launch_at_startup);
        }
        if shortcuts_changed {
            let _ = replace_registered_shortcuts(&app, &settings, &current_settings);
        }
        return Err(error);
    }

    state.set_settings(settings.clone());
    state.clear_shortcut_error();
    let _ = app.emit("settings://updated", settings.clone());

    Ok(settings)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let _ = overlay::show_settings_window(app);
        }))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("Voice Text")
                .arg("--autostart")
                .build(),
        )
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppBootstrapState::default())
        .manage(recording::NativeRecordingState::default())
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_status,
            get_settings,
            show_settings_window,
            show_recording_overlay,
            hide_overlay,
            show_floating_icon,
            hide_floating_icon,
            disable_floating_icon,
            emit_overlay_shortcut_release,
            copy_text,
            paste_clipboard,
        open_microphone_privacy_settings,
        list_microphone_sources,
        get_microphone_permission_status,
        get_recorder_diagnostics,
        run_microphone_test,
        save_recording_audio,
        start_native_recording,
        finish_native_recording,
        cancel_native_recording,
        transcribe_audio,
        stream_start_transcription,
        stream_send_chunk,
        stream_stop_transcription,
        save_settings
        ,
        check_text_focus,
        check_text_focus_ax,
        insert_text_via_accessibility,
        simulate_typing
    ])
        .setup(|app| {
            let window = overlay::overlay_window(&app.handle())?;
            overlay::prepare_overlay_window(&window)?;
            let _ = overlay::ensure_floating_window(&app.handle());

            let state = app.state::<AppBootstrapState>();
            let mut loaded_settings =
                settings::load_settings(&app.handle()).unwrap_or_else(|_| settings::AppSettings::default());

            if let Ok(is_enabled) = app.autolaunch().is_enabled() {
                loaded_settings.launch_at_startup = is_enabled;
            }

            if !microphone_exists(&loaded_settings.microphone_source) {
                loaded_settings.microphone_source = settings::SYSTEM_DEFAULT_MICROPHONE.to_string();
            }

            state.set_settings(loaded_settings.clone());

            apply_menu_bar_mode(&app.handle(), loaded_settings.menu_bar_only)?;
            if !loaded_settings.show_floating_icon {
                let _ = overlay::hide_floating(&app.handle());
            }

            if let Err(error) = register_global_shortcuts(&app.handle(), &loaded_settings) {
                state.set_shortcut_error(error.clone());
                let _ = overlay::show_bootstrap_error(&app.handle());
            } else {
                state.clear_shortcut_error();
            }

            if should_show_settings_on_launch() {
                let _ = overlay::show_settings_window(&app.handle());
            }

            // Preload transcription sidecar in background for faster first use.
            let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .map(|p| p.to_path_buf());
            if let Some(root) = repo_root {
                std::thread::spawn(move || {
                    transcription::warm_sidecar(&root);
                    transcription::warm_stream_sidecar(&root);
                });
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == overlay::SETTINGS_WINDOW_LABEL {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Voice Text");
}

fn register_global_shortcuts(
    app: &tauri::AppHandle,
    settings: &settings::AppSettings,
) -> Result<(), String> {
    let manager = app.global_shortcut();
    manager
        .unregister_all()
        .map_err(|error| format!("Could not clear the previous shortcuts: {error}"))?;

    manager
        .on_shortcut(settings.open_recording_shortcut.as_str(), |app, _shortcut, event| {
            match event.state() {
                ShortcutState::Pressed => {
                    let _ = overlay::show_overlay(app);
                }
                ShortcutState::Released => {
                    let _ = overlay::emit_shortcut_released(app);
                }
            }
        })
        .map_err(|error| {
            format!(
                "Could not register {}. Another app may already be using it.\n\nUnderlying error: {error}",
                settings.open_recording_shortcut
            )
        })?;

    manager
        .on_shortcut(settings.open_settings_shortcut.as_str(), |app, _shortcut, event| {
            if matches!(event.state(), ShortcutState::Pressed) {
                let _ = overlay::show_settings_window(app);
            }
        })
        .map_err(|error| {
            format!(
                "Could not register {}. Another app may already be using it.\n\nUnderlying error: {error}",
                settings.open_settings_shortcut
            )
        })
}

fn replace_registered_shortcuts(
    app: &tauri::AppHandle,
    current_settings: &settings::AppSettings,
    next_settings: &settings::AppSettings,
) -> Result<(), String> {
    if current_settings.open_recording_shortcut.eq_ignore_ascii_case(&next_settings.open_recording_shortcut)
        && current_settings
            .open_settings_shortcut
            .eq_ignore_ascii_case(&next_settings.open_settings_shortcut)
    {
        return Ok(());
    }

    match register_global_shortcuts(app, next_settings) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = register_global_shortcuts(app, current_settings);
            Err(error)
        }
    }
}

fn apply_launch_at_startup(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    if enabled {
        app.autolaunch()
            .enable()
            .map_err(|error| format!("Could not enable launch at startup: {error}"))
    } else {
        app.autolaunch()
            .disable()
            .map_err(|error| format!("Could not disable launch at startup: {error}"))
    }
}

fn apply_menu_bar_mode(app: &tauri::AppHandle, menu_bar_only: bool) -> Result<(), String> {
    if menu_bar_only {
        app.set_activation_policy(ActivationPolicy::Accessory)
            .map_err(|error| format!("Could not switch the app into menu bar mode: {error}"))?;
        app.set_dock_visibility(false)
            .map_err(|error| format!("Could not hide the Dock icon: {error}"))?;
    } else {
        app.set_activation_policy(ActivationPolicy::Regular)
            .map_err(|error| format!("Could not restore the regular app activation policy: {error}"))?;
        app.set_dock_visibility(true)
            .map_err(|error| format!("Could not restore the Dock icon: {error}"))?;
    }

    Ok(())
}

fn validate_microphone_selection(selection: &str) -> Result<(), String> {
    if selection == settings::SYSTEM_DEFAULT_MICROPHONE {
        return Ok(());
    }

    if microphone_exists(selection) {
        Ok(())
    } else {
        Err(format!(
            "The selected microphone `{selection}` is no longer available. Choose another input source."
        ))
    }
}

fn microphone_exists(selection: &str) -> bool {
    recording::list_microphone_sources()
        .map(|microphones| microphones.into_iter().any(|device| device.id == selection))
        .unwrap_or(false)
}

fn should_show_settings_on_launch() -> bool {
    !std::env::args().any(|argument| argument == "--autostart")
}

fn classify_transcription_error(error: &str) -> recording::RecordingErrorType {
    let lower = error.to_lowercase();

    if lower.contains("python runtime not found")
        || lower.contains("transcription script not found")
        || lower.contains("dependencies are missing")
        || lower.contains("model is not cached locally")
    {
        recording::RecordingErrorType::SidecarUnavailable
    } else {
        recording::RecordingErrorType::TranscriptionError
    }
}

mod ax {
    use core_foundation::{
        base::{CFTypeRef, TCFType},
        boolean::CFBoolean,
        string::{CFString, CFStringRef},
    };
    use std::ptr;

    #[allow(non_camel_case_types)]
    type AXUIElementRef = *const std::ffi::c_void;

    extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXUIElementCreateSystemWide() -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementSetAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: CFTypeRef,
        ) -> i32;
    }

    const KAX_SUCCESS: i32 = 0;

    fn cfstring(s: &str) -> CFString {
        CFString::new(s)
    }

    pub fn is_process_trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    #[derive(Debug)]
    pub struct FocusedElement {
        pub role: Option<String>,
        pub subrole: Option<String>,
        pub editable: Option<bool>,
        pub is_text: bool,
    }

    pub fn focused_element() -> Result<FocusedElement, String> {
        unsafe {
            let system = AXUIElementCreateSystemWide();
            if system.is_null() {
                return Err("Could not create system AX element".into());
            }

            let mut focused: CFTypeRef = ptr::null_mut();
            let status = AXUIElementCopyAttributeValue(
                system,
                cfstring("AXFocusedUIElement").as_concrete_TypeRef(),
                &mut focused,
            );
            if status != KAX_SUCCESS || focused.is_null() {
                return Err("No focused UI element".into());
            }

            let role = read_string_attr(focused as _, "AXRole");
            let subrole = read_string_attr(focused as _, "AXSubrole");
            let editable = read_bool_attr(focused as _, "AXEditable");
            let is_text = role
                .as_deref()
                .map(|r| r.to_lowercase().contains("text"))
                .unwrap_or(false)
                || editable.unwrap_or(false);

            Ok(FocusedElement {
                role,
                subrole,
                editable,
                is_text,
            })
        }
    }

    pub fn insert_text(text: &str) -> Result<(), String> {
        unsafe {
            let system = AXUIElementCreateSystemWide();
            if system.is_null() {
                return Err("Could not create system AX element".into());
            }
            let mut focused: CFTypeRef = ptr::null_mut();
            let status = AXUIElementCopyAttributeValue(
                system,
                cfstring("AXFocusedUIElement").as_concrete_TypeRef(),
                &mut focused,
            );
            if status != KAX_SUCCESS || focused.is_null() {
                return Err("No focused UI element".into());
            }

            let cf_text = cfstring(text);
            let set_status = AXUIElementSetAttributeValue(
                focused as _,
                cfstring("AXValue").as_concrete_TypeRef(),
                cf_text.as_concrete_TypeRef() as _,
            );

            if set_status == KAX_SUCCESS {
                return Ok(());
            }

            let set_status = AXUIElementSetAttributeValue(
                focused as _,
                cfstring("AXSelectedText").as_concrete_TypeRef(),
                cf_text.as_concrete_TypeRef() as _,
            );

            if set_status == KAX_SUCCESS {
                Ok(())
            } else {
                Err("The focused element did not accept text via Accessibility.".into())
            }
        }
    }

    unsafe fn read_string_attr(element: AXUIElementRef, name: &str) -> Option<String> {
        let mut value: CFTypeRef = ptr::null_mut();
        let status = AXUIElementCopyAttributeValue(
            element,
            cfstring(name).as_concrete_TypeRef(),
            &mut value,
        );
        if status != KAX_SUCCESS || value.is_null() {
            return None;
        }
        let cf_str = CFString::wrap_under_create_rule(value as _);
        Some(cf_str.to_string())
    }

    unsafe fn read_bool_attr(element: AXUIElementRef, name: &str) -> Option<bool> {
        let mut value: CFTypeRef = ptr::null_mut();
        let status = AXUIElementCopyAttributeValue(
            element,
            cfstring(name).as_concrete_TypeRef(),
            &mut value,
        );
        if status != KAX_SUCCESS || value.is_null() {
            return None;
        }
        let b = CFBoolean::wrap_under_create_rule(value as _);
        Some(b == CFBoolean::true_value())
    }
}
