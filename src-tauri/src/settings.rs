use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

pub const DEFAULT_OPEN_RECORDING_SHORTCUT: &str = "CTRL+SPACE";
pub const DEFAULT_OPEN_SETTINGS_SHORTCUT: &str = "CMD+COMMA";
pub const DEFAULT_CANCEL_SHORTCUT: &str = "ESC";
pub const SYSTEM_DEFAULT_MICROPHONE: &str = "system-default";

const SETTINGS_FILE_NAME: &str = "settings.json";
const ALLOWED_RECORDING_SHORTCUTS: [&str; 7] = [
    "CTRL+SPACE",
    "SHIFT",
    "CTRL+SHIFT+SPACE",
    "CTRL+SHIFT+KEYV",
    "CMD+SHIFT+SPACE",
    "CMD+SHIFT+KEYV",
    "CMD+ALT+SPACE",
];
const ALLOWED_SETTINGS_SHORTCUTS: [&str; 4] = [
    "CMD+COMMA",
    "CTRL+COMMA",
    "CMD+SHIFT+COMMA",
    "CTRL+SHIFT+COMMA",
];
const ALLOWED_CANCEL_SHORTCUTS: [&str; 3] = ["ESC", "CMD+PERIOD", "CTRL+PERIOD"];
const ALLOWED_RECORDING_LENGTHS: [u16; 4] = [15, 30, 45, 60];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub launch_at_startup: bool,
    pub menu_bar_only: bool,
    pub language_mode: String,
    pub auto_copy: bool,
    pub auto_paste: bool,
    pub start_stop_sound: bool,
    pub show_floating_icon: bool,
    #[serde(alias = "shortcut")]
    pub open_recording_shortcut: String,
    pub cancel_shortcut: String,
    pub open_settings_shortcut: String,
    pub max_recording_length_seconds: u16,
    pub stop_on_silence: bool,
    pub show_processing_state: bool,
    pub microphone_source: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            launch_at_startup: true,
            menu_bar_only: false,
            language_mode: "auto".to_string(),
            auto_copy: true,
            auto_paste: true,
            start_stop_sound: true,
            show_floating_icon: true,
            open_recording_shortcut: DEFAULT_OPEN_RECORDING_SHORTCUT.to_string(),
            cancel_shortcut: DEFAULT_CANCEL_SHORTCUT.to_string(),
            open_settings_shortcut: DEFAULT_OPEN_SETTINGS_SHORTCUT.to_string(),
            max_recording_length_seconds: u16::MAX,
            stop_on_silence: false,
            show_processing_state: true,
            microphone_source: SYSTEM_DEFAULT_MICROPHONE.to_string(),
        }
    }
}

pub fn load_settings<R: Runtime>(app: &AppHandle<R>) -> Result<AppSettings, String> {
    let settings_path = settings_path(app)?;

    if !settings_path.exists() {
        return Ok(AppSettings::default());
    }

    let contents = fs::read_to_string(&settings_path).map_err(|error| {
        format!(
            "Could not read persisted settings at {}: {error}",
            settings_path.to_string_lossy()
        )
    })?;
    let settings: AppSettings = serde_json::from_str(&contents).map_err(|error| {
        format!(
            "Could not parse persisted settings at {}: {error}",
            settings_path.to_string_lossy()
        )
    })?;

    validate_settings(&settings)?;
    Ok(settings)
}

pub fn persist_settings<R: Runtime>(
    app: &AppHandle<R>,
    settings: &AppSettings,
) -> Result<(), String> {
    validate_settings(settings)?;

    let settings_path = settings_path(app)?;
    if let Some(parent) = settings_path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "Could not create the settings directory at {}: {error}",
                parent.to_string_lossy()
            )
        })?;
    }

    let serialized =
        serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    fs::write(&settings_path, serialized).map_err(|error| {
        format!(
            "Could not persist settings to {}: {error}",
            settings_path.to_string_lossy()
        )
    })
}

pub fn validate_settings(settings: &AppSettings) -> Result<(), String> {
    if !ALLOWED_RECORDING_SHORTCUTS.contains(&settings.open_recording_shortcut.as_str()) {
        return Err(format!(
            "Unsupported recording shortcut `{}`. Use one of the built-in options only.",
            settings.open_recording_shortcut
        ));
    }

    if !ALLOWED_SETTINGS_SHORTCUTS.contains(&settings.open_settings_shortcut.as_str()) {
        return Err(format!(
            "Unsupported settings shortcut `{}`. Use one of the built-in options only.",
            settings.open_settings_shortcut
        ));
    }

    if !ALLOWED_CANCEL_SHORTCUTS.contains(&settings.cancel_shortcut.as_str()) {
        return Err(format!(
            "Unsupported cancel shortcut `{}`. Use one of the built-in options only.",
            settings.cancel_shortcut
        ));
    }

    if settings
        .open_recording_shortcut
        .eq_ignore_ascii_case(&settings.open_settings_shortcut)
    {
        return Err(
            "The recording shortcut and settings shortcut cannot use the same key combo."
                .to_string(),
        );
    }

    if settings.microphone_source.trim().is_empty() {
        return Err("The microphone source cannot be empty.".to_string());
    }

    match settings.language_mode.as_str() {
        "auto" | "en" | "es" => Ok(()),
        other => Err(format!(
            "Unsupported language mode `{other}`. Use auto, en, or es."
        )),
    }
}

fn settings_path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|path| path.join(SETTINGS_FILE_NAME))
        .map_err(|error| format!("Could not resolve the app settings directory: {error}"))
}
