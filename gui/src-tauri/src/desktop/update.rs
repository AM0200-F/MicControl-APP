//! Updating Mic Control itself, with tauri-plugin-updater.
//!
//! Nothing here runs on its own. The webview calls [`app_update_check`] at most
//! once a day, and only when the user has allowed online checks (the same
//! switch as the DJI firmware list, see firmwareCheck.js). The manifest is
//! <https://miccontrol.app/app-update.json>, a copy of the `latest.json` the
//! release workflow attaches to each GitHub release; the website refreshes it
//! every day. The package itself comes from GitHub, only when the user clicks
//! "Update", and is installed only if its minisign signature matches the
//! public key in tauri.conf.json.
//!
//! Copies that can't replace themselves (the portable Windows exe, the Linux
//! .deb and .rpm, an app run from its disk image) are told about the new
//! version and get a link to the download page instead.
//!
//! For testing, `DJIMIC_UPDATE_URL` points the check at another manifest. It
//! must be https unless the build sets `dangerousInsecureTransportProtocol`
//! (`tauri build --config`, test builds only); the signature check applies
//! either way.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Url};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::{Updater, UpdaterExt};

/// Where the newest version is downloaded by hand.
const DOWNLOAD_URL: &str = "https://github.com/qubik89/MicControl-APP/releases/latest";
/// What's new in each version.
const CHANGELOG_URL: &str = "https://miccontrol.app/changelog/";

static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Serialize)]
pub struct AppUpdate {
    /// The new version, e.g. "1.9.0".
    version: String,
    /// The running version.
    current: String,
    /// Release date (YYYY-MM-DD), when the manifest gives one.
    date: Option<String>,
    /// Whether this copy can install it itself; otherwise offer the download.
    install: bool,
}

#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    total: Option<u64>,
    installing: bool,
}

/// Whether this copy of the app can replace itself.
fn installable() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    if cfg!(target_os = "macos") {
        // Run straight from the .dmg: read-only, nothing to replace.
        !exe.starts_with("/Volumes/")
    } else if cfg!(windows) {
        // The NSIS installer puts its uninstaller next to the exe; the
        // portable exe has none, and installing would turn it into an
        // installed copy somewhere else.
        exe.parent().is_some_and(|dir| dir.join("uninstall.exe").is_file())
    } else {
        // Linux: only the AppImage. The .deb and .rpm belong to the package
        // manager.
        std::env::var_os("APPIMAGE").is_some()
    }
}

fn updater(app: &AppHandle) -> Result<Updater, String> {
    let wireless_app = app.clone();
    let mut builder = app
        .updater_builder()
        .timeout(Duration::from_secs(30))
        // Windows quits through the installer: give the Wi-Fi back first, as on
        // any other quit.
        .on_before_exit(move || super::wireless::shutdown(&wireless_app));
    if let Some(url) = std::env::var("DJIMIC_UPDATE_URL").ok().filter(|u| !u.is_empty()) {
        let url = Url::parse(&url).map_err(|e| format!("DJIMIC_UPDATE_URL: {e}"))?;
        builder = builder.endpoints(vec![url]).map_err(|e| e.to_string())?;
    }
    builder.build().map_err(|e| e.to_string())
}

/// Whether there's a newer version. Asked by the webview at most once a day,
/// only with online checks allowed.
#[tauri::command]
pub async fn app_update_check(app: AppHandle) -> Result<Option<AppUpdate>, String> {
    let update = updater(&app)?.check().await.map_err(|e| e.to_string())?;
    Ok(update.map(|u| AppUpdate {
        version: u.version.clone(),
        current: u.current_version.clone(),
        date: u.date.map(|d| d.date().to_string()),
        install: installable(),
    }))
}

/// Download the new version, check its signature, install it and restart.
/// `app-update-progress` events report the bytes downloaded, then
/// `installing: true`. On Windows the installer takes over and closes the app.
#[tauri::command]
pub async fn app_update_install(app: AppHandle) -> Result<(), String> {
    if !installable() {
        return Err("This copy of the app can't update itself".into());
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("Already updating".into());
    }
    let result = install(&app).await;
    BUSY.store(false, Ordering::SeqCst);
    result?;
    // macOS and Linux: the new version is in place; start it. Leave the
    // Wi-Fi as it was first, as on any other quit.
    super::wireless::shutdown(&app);
    app.restart()
}

async fn install(app: &AppHandle) -> Result<(), String> {
    let update = updater(app)?
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or("There's no newer version")?;

    let mut done = 0u64;
    let mut last = Instant::now() - Duration::from_secs(1);
    let progress_app = app.clone();
    let installing_app = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                if last.elapsed() >= Duration::from_millis(100) || total == Some(done) {
                    last = Instant::now();
                    let _ = progress_app.emit("app-update-progress", Progress { done, total, installing: false });
                }
            },
            move || {
                let _ = installing_app.emit("app-update-progress", Progress { done: 0, total: None, installing: true });
            },
        )
        .await
        .map_err(|e| e.to_string())
}

/// Test builds (`--features update-selftest`): install the update right away
/// when DJIMIC_UPDATE_SELFTEST=1, as if "Update and restart" was clicked.
#[cfg(feature = "update-selftest")]
pub fn selftest(app: &AppHandle) {
    if std::env::var_os("DJIMIC_UPDATE_SELFTEST").is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        eprintln!("update selftest: installable={}", installable());
        if let Err(e) = app_update_install(app).await {
            eprintln!("update selftest failed: {e}");
        }
    });
}

/// Open the download page or the changelog (fixed URLs).
#[tauri::command]
pub fn open_app_page(app: AppHandle, page: String) -> Result<(), String> {
    let url = match page.as_str() {
        "download" => DOWNLOAD_URL,
        "changelog" => CHANGELOG_URL,
        _ => return Err("Unknown page".into()),
    };
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}
