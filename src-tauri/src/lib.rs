mod bridge;
mod chooser;
mod deeplink;
mod meet;
mod popups;
mod screenshare;
mod spots;
mod tray;
mod update;
mod winlog;

use tauri_plugin_dialog::DialogExt;

pub fn run() {
    let config_path = cooee_config::resolve_config_path();
    let (config, load_error) = match cooee_config::load_config(&config_path) {
        Ok(c) => (c, None),
        Err(e) => (
            cooee_config::parse_and_validate("").expect("the empty config is valid"),
            Some(format!(
                "{}: {e}\n\ncooee is running with its defaults.",
                config_path.display()
            )),
        ),
    };
    let builder = shell_core::register_plugins(tauri::Builder::default(), Some(&config_path), &[]);
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(config)
        .manage(meet::MeetState::default())
        .manage(chooser::Pending::default())
        .manage(spots::Hotkeys::default())
        .manage(spots::Placed::default())
        .manage(spots::ShareMinimised::default())
        .manage(update::Pending::default())
        .invoke_handler(tauri::generate_handler![
            bridge::meet_state,
            bridge::adapter_dump,
            bridge::share_picker_closed,
            bridge::share_window,
            bridge::share_stats,
            bridge::faces_sizes,
            bridge::faces_size,
            bridge::show_meet,
            chooser::choose_profile,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            #[cfg(target_os = "macos")]
            meet::raise_on_activate(app.handle());
            screenshare::load(app.handle());
            tray::install(app.handle())?;
            update::start(app.handle());
            spots::register_hotkeys(app.handle())?;
            deeplink::write_manifest(app.handle());
            if let Some(msg) = &load_error {
                app.dialog()
                    .message(msg)
                    .title("cooee config error")
                    .show(|_| {});
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building cooee")
        .run(|app, event| match event {
            // `open 'cooee://join?…'`, or a link router handing over a Meet link.
            tauri::RunEvent::Opened { urls } => {
                for url in &urls {
                    deeplink::handle_url(app, url.as_str());
                }
            }
            // A click on the Dock icon.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => meet::raise(app, "Dock icon"),
            // The last window closing (no exit code) leaves cooee in the menu bar; only an
            // explicit `app.exit` — the tray's Quit — ends it.
            tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } => api.prevent_exit(),
            _ => {}
        });
}
