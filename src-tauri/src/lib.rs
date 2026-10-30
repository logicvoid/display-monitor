mod displays;
mod edid;

use displays::{AppliedMode, DisplayInfo, ModeRequest};

/// Enumerate every display attached to the desktop. The Win32 calls block for
/// a moment (mode enumeration), so keep them off the UI thread.
#[tauri::command]
async fn get_displays() -> Result<Vec<DisplayInfo>, String> {
    tauri::async_runtime::spawn_blocking(displays::enumerate)
        .await
        .map_err(|e| e.to_string())?
}

/// Change the resolution / refresh rate of one display. The UI first applies
/// with `persist = false`, then re-applies with `persist = true` once the user
/// confirms the result (or reverts to the previous mode on timeout).
#[tauri::command]
async fn set_display_mode(id: String, mode: ModeRequest, persist: bool) -> Result<AppliedMode, String> {
    tauri::async_runtime::spawn_blocking(move || displays::set_mode(&id, &mode, persist))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![get_displays, set_display_mode])
        .run(tauri::generate_context!())
        .expect("error while running Res Checker");
}
