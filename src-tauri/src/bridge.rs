//! Commands the Meet adapter calls over Tauri IPC (allowed to `https://meet.google.com` only, by
//! capabilities/meet.json).

use tauri::{AppHandle, Manager};

use crate::meet::{CallState, MeetState};

#[tauri::command]
pub fn meet_state(app: AppHandle, in_call: bool, capturing: bool, sharing: bool) {
    let next = CallState {
        in_call,
        capturing,
        sharing,
    };
    let left = app.state::<MeetState>().report(next);
    crate::popups::close_disallowed(&app);
    if left {
        let a = app.clone();
        let _ = app.run_on_main_thread(move || crate::meet::go_home(&a));
    }
}

/// Meet's screen-share request settled: the window picker, if one opened, has closed.
#[tauri::command]
pub fn share_picker_closed(app: AppHandle) {
    crate::screenshare::picker_closed(&app);
}

/// A button on the share window's toolbar: a size, `minimise` or `restore`. Returns whether the
/// window is now minimised.
#[tauri::command]
pub fn share_window(app: AppHandle, action: String) -> Result<bool, String> {
    crate::spots::share_window(&app, &action)
}

/// The share window's stream measurements, one line in `window-events.log`.
#[tauri::command]
pub fn share_stats(app: AppHandle, json: String) {
    crate::winlog::note(&app, &format!("share stats {json}"));
}

/// The faces window's size buttons: the config's sizes, smallest first, as [width, height].
#[tauri::command]
pub fn faces_sizes(app: AppHandle) -> Vec<(u32, u32)> {
    crate::spots::faces_sizes(&app)
}

/// A faces-window size button: resize it to the config's `index`th size.
#[tauri::command]
pub fn faces_size(app: AppHandle, index: usize) {
    crate::spots::faces_size(&app, index);
}

/// The controls window's Show Meet button: bring the Meet window to the front.
#[tauri::command]
pub fn show_meet(app: AppHandle) {
    if let Some(w) = crate::meet::meet_window(&app) {
        shell_core::focus::bring_forward(&w);
    }
}

/// Write the adapter's layout snapshot to `<app data>/adapter-dump.json` and reveal it — once per
/// tray request; an unrequested call is ignored.
#[tauri::command]
pub fn adapter_dump(app: AppHandle, json: String) -> Result<(), String> {
    if !app.state::<MeetState>().take_snapshot_request() {
        return Ok(());
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("adapter-dump.json");
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    let _ = std::process::Command::new("open")
        .arg("-R")
        .arg(&path)
        .status();
    Ok(())
}
