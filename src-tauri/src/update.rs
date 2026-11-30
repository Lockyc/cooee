//! Self-update. cooee checks at launch and every `INTERVAL`, downloads a new version in the
//! background and installs it when cooee quits, so an update never restarts it mid-call. The tray's
//! update item names the waiting version and applies it at once when clicked.

use std::sync::Mutex;
use std::time::Duration;

use tauri::menu::MenuItem;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The tray item's menu id.
pub const ITEM: &str = "update";
/// The tray item's label while no update is waiting.
pub const CHECK_LABEL: &str = "Check for Updates…";
/// How often a running cooee checks, matching the sibling apps' sidebar check.
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// A downloaded update waiting for cooee to quit.
#[derive(Default)]
pub struct Pending(Mutex<Option<(Update, Vec<u8>)>>);

/// The tray's update item, kept to relabel it when an update is waiting.
pub struct Item(pub MenuItem<Wry>);

/// Check now and then every `INTERVAL`, on a thread of its own.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        tauri::async_runtime::block_on(check(&app, false));
        std::thread::sleep(INTERVAL);
    });
}

/// The tray item: restart into a waiting update, else check now and say what was found.
pub fn on_click(app: &AppHandle) {
    if install_pending(app) {
        app.restart();
    }
    let app = app.clone();
    std::thread::spawn(move || tauri::async_runtime::block_on(check(&app, true)));
}

/// Install a waiting update, if there is one. Called on Quit and by the tray item; true when one
/// was installed.
pub fn install_pending(app: &AppHandle) -> bool {
    let Some((update, bytes)) = app.state::<Pending>().0.lock().unwrap().take() else {
        return false;
    };
    match update.install(bytes) {
        Ok(()) => {
            eprintln!("cooee: installed {}", update.version);
            true
        }
        Err(e) => {
            eprintln!("cooee: can't install {}: {e}", update.version);
            false
        }
    }
}

async fn check(app: &AppHandle, manual: bool) {
    let current = app.package_info().version.to_string();
    if let Some((update, _)) = app.state::<Pending>().0.lock().unwrap().as_ref() {
        if manual {
            tell(app, &waiting(&update.version));
        }
        return;
    }
    let found = match app.updater() {
        Ok(u) => u.check().await,
        Err(e) => Err(e),
    };
    match found {
        Ok(Some(update)) => match update.download(|_, _| {}, || {}).await {
            Ok(bytes) => {
                eprintln!("cooee: downloaded {} (running {current})", update.version);
                let _ = app
                    .state::<Item>()
                    .0
                    .set_text(format!("Restart to Update to {}", update.version));
                if manual {
                    tell(app, &waiting(&update.version));
                }
                *app.state::<Pending>().0.lock().unwrap() = Some((update, bytes));
            }
            Err(e) => {
                eprintln!("cooee: can't download {}: {e}", update.version);
                if manual {
                    tell(
                        app,
                        &format!(
                            "cooee {} is out, but the download failed: {e}",
                            update.version
                        ),
                    );
                }
            }
        },
        Ok(None) => {
            if manual {
                tell(app, &format!("cooee {current} is the latest version."));
            }
        }
        Err(e) => {
            eprintln!("cooee: update check failed: {e}");
            if manual {
                tell(app, &format!("cooee couldn't check for updates: {e}"));
            }
        }
    }
}

fn waiting(version: &str) -> String {
    format!(
        "cooee {version} is downloaded. It installs when you quit cooee, or choose \
         Restart to Update to {version} in the menu bar to install it now."
    )
}

fn tell(app: &AppHandle, message: &str) {
    use tauri_plugin_dialog::DialogExt;
    app.dialog().message(message).title("cooee").show(|_| {});
}
