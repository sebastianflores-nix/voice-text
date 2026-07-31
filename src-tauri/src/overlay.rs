use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

pub const OVERLAY_WINDOW_LABEL: &str = "main";
pub const SETTINGS_WINDOW_LABEL: &str = "settings";
pub const FLOATING_WINDOW_LABEL: &str = "floating";

const BOTTOM_MARGIN: i32 = 30;
const TOP_SAFETY_MARGIN: i32 = 12;

pub fn overlay_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window(OVERLAY_WINDOW_LABEL)
        .ok_or_else(|| format!("The overlay window `{OVERLAY_WINDOW_LABEL}` was not found."))
}

pub fn prepare_overlay_window(window: &WebviewWindow) -> Result<(), String> {
    position_overlay_window(window)?;
    window
        .set_visible_on_all_workspaces(true)
        .map_err(stringify_error)?;
    window.set_always_on_top(true).map_err(stringify_error)?;
    window.set_shadow(false).map_err(stringify_error)?;
    window.hide().map_err(stringify_error)?;
    Ok(())
}

pub fn show_overlay(app: &AppHandle) -> Result<(), String> {
    let window = overlay_window(app)?;
    position_overlay_window(&window)?;
    let was_visible = window.is_visible().map_err(stringify_error)?;

    if !was_visible {
        window.show().map_err(stringify_error)?;
    }

    if !was_visible {
        window
            .emit("overlay://triggered", ())
            .map_err(stringify_error)?;
    }

    Ok(())
}

pub fn show_bootstrap_error(app: &AppHandle) -> Result<(), String> {
    let window = overlay_window(app)?;
    position_overlay_window(&window)?;
    window.show().map_err(stringify_error)?;
    window.set_focus().map_err(stringify_error)?;
    Ok(())
}

pub fn hide_overlay(app: &AppHandle) -> Result<(), String> {
    let window = overlay_window(app)?;

    if window.is_visible().map_err(stringify_error)? {
        window
            .emit("overlay://hidden", ())
            .map_err(stringify_error)?;
        window.hide().map_err(stringify_error)?;
    }

    Ok(())
}

pub fn emit_shortcut_released(app: &AppHandle) -> Result<(), String> {
    let window = overlay_window(app)?;
    window
        .emit("overlay://shortcut_release", ())
        .map_err(stringify_error)?;
    Ok(())
}

pub fn show_settings_window(app: &AppHandle) -> Result<(), String> {
    let window = ensure_settings_window(app)?;
    window.show().map_err(stringify_error)?;
    window.unminimize().map_err(stringify_error)?;
    window.set_focus().map_err(stringify_error)?;
    Ok(())
}

pub fn ensure_settings_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        return Ok(window);
    }

    let window = WebviewWindowBuilder::new(
        app,
        SETTINGS_WINDOW_LABEL,
        WebviewUrl::App("index.html".into()),
    )
    .title("Settings")
    .inner_size(1080.0, 780.0)
    .min_inner_size(900.0, 640.0)
    .visible(false)
    .resizable(true)
    .focused(false)
    .build()
    .map_err(stringify_error)?;

    window.center().map_err(stringify_error)?;
    Ok(window)
}

pub fn ensure_floating_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(window) = app.get_webview_window(FLOATING_WINDOW_LABEL) {
        return Ok(window);
    }

    let window = WebviewWindowBuilder::new(
        app,
        FLOATING_WINDOW_LABEL,
        WebviewUrl::App("index.html".into()),
    )
    .title("Floating Control")
    .inner_size(80.0, 80.0)
    .max_inner_size(80.0, 80.0)
    .min_inner_size(80.0, 80.0)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .visible(true)
    .resizable(false)
    .focused(false)
    .skip_taskbar(true)
    .build()
    .map_err(stringify_error)?;

    position_floating_window(&window)?;
    Ok(window)
}

pub fn show_floating(app: &AppHandle) -> Result<(), String> {
    let window = ensure_floating_window(app)?;
    position_floating_window(&window)?;
    window.show().map_err(stringify_error)?;
    Ok(())
}

pub fn hide_floating(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(FLOATING_WINDOW_LABEL) {
        window.hide().map_err(stringify_error)?;
    }
    Ok(())
}

fn position_overlay_window(window: &WebviewWindow) -> Result<(), String> {
    let monitor = window
        .current_monitor()
        .map_err(stringify_error)?
        .or(window.primary_monitor().map_err(stringify_error)?)
        .ok_or_else(|| "No active monitor was detected for the overlay window.".to_string())?;

    let work_area = monitor.work_area();
    let window_size = window.outer_size().map_err(stringify_error)?;

    let centered_x =
        work_area.position.x + ((work_area.size.width as i32 - window_size.width as i32) / 2).max(0);
    let bottom_y =
        work_area.position.y + work_area.size.height as i32 - window_size.height as i32 - BOTTOM_MARGIN;

    window
        .set_position(PhysicalPosition::new(
            centered_x,
            bottom_y.max(work_area.position.y + TOP_SAFETY_MARGIN),
        ))
        .map_err(stringify_error)?;

    Ok(())
}

fn position_floating_window(window: &WebviewWindow) -> Result<(), String> {
    let monitor = window
        .current_monitor()
        .map_err(stringify_error)?
        .or(window.primary_monitor().map_err(stringify_error)?)
        .ok_or_else(|| "No active monitor was detected for the floating control.".to_string())?;

    let work_area = monitor.work_area();
    let window_size = window.outer_size().map_err(stringify_error)?;

    let x = work_area.position.x + work_area.size.width as i32 - window_size.width as i32 - 18;
    let y = work_area.position.y + work_area.size.height as i32 - window_size.height as i32 - 18;

    window
        .set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(x, y)))
        .map_err(stringify_error)?;
    Ok(())
}

fn stringify_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}
