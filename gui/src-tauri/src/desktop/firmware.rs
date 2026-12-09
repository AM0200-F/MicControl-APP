//! Putting an official firmware file on a DJI Mic 2 or DJI Mic (2021).
//!
//! The webview's firmware wizard opens DJI's download page, lets the user pick
//! the `.bin` and a drive, and calls [`firmware_install`], which copies and
//! checks it on a worker thread while `firmware-progress` events report the
//! bytes written. Drives are checked against the mounted ones, so the webview
//! can't write anywhere else. See `recordings::firmware`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use recordings::firmware::{self, Drive, Error, Installed};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    total: u64,
}

/// Drives mounted now.
#[tauri::command]
pub async fn firmware_drives() -> Vec<Drive> {
    tauri::async_runtime::spawn_blocking(firmware::drives).await.unwrap_or_default()
}

/// Ask for the downloaded `.bin`. `None` when the dialog is dismissed.
#[tauri::command]
pub async fn firmware_pick_file(app: AppHandle) -> Option<String> {
    let mut dialog = app.dialog().file().add_filter("DJI firmware", &["bin", "BIN"]);
    if let Ok(dir) = tauri::Manager::path(&app).download_dir() {
        dialog = dialog.set_directory(dir);
    }
    dialog
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
}

/// Show the downloaded `.bin` in Finder or File Explorer, for copying by hand
/// when the unit doesn't appear as a drive.
#[tauri::command]
pub fn firmware_reveal(app: AppHandle, file: String) -> Result<(), String> {
    let file = PathBuf::from(file);
    if !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin")) || !file.is_file() {
        return Err("Not a firmware file".into());
    }
    app.opener().reveal_item_in_dir(file).map_err(|e| e.to_string())
}

/// Copy `file` to the root of `drive` and check it.
#[tauri::command]
pub async fn firmware_install(app: AppHandle, file: String, drive: String) -> Result<Installed, Error> {
    let drive = PathBuf::from(drive);
    firmware::check_drive(&drive)?;
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err(Error::Io("A copy is already running".into()));
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut last = Instant::now() - Duration::from_secs(1);
        firmware::install(PathBuf::from(file).as_path(), &drive, |done, total| {
            if done == total || last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                let _ = app.emit("firmware-progress", Progress { done, total });
            }
        })
    })
    .await
    .unwrap_or_else(|e| Err(Error::Io(e.to_string())));
    BUSY.store(false, Ordering::SeqCst);
    result
}

/// Safely remove the drive the firmware went on.
#[tauri::command]
pub async fn firmware_eject(drive: String) -> Result<(), String> {
    let drive = PathBuf::from(drive);
    if BUSY.load(Ordering::SeqCst) {
        return Err("Wait for the copy to finish".into());
    }
    if !firmware::is_mounted(&drive) {
        return Err("That drive is no longer connected".into());
    }
    tauri::async_runtime::spawn_blocking(move || super::recordings::eject(&drive))
        .await
        .map_err(|e| e.to_string())?
}
