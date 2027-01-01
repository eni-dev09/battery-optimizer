use crate::diagnostics;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, Emitter, Manager};

const GUID_BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const GUID_POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";
const GUID_HIGH_PERF: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "open", "Ouvrir Battery Optimizer", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let balanced_item =
        MenuItem::with_id(app, "scheme_balanced", "Utilisation normale", true, None::<&str>)?;
    let saver_item =
        MenuItem::with_id(app, "scheme_saver", "Économie d'énergie", true, None::<&str>)?;
    let perf_item =
        MenuItem::with_id(app, "scheme_perf", "Haute performance", true, None::<&str>)?;
    let restore_item =
        MenuItem::with_id(app, "restore", "Restaurer l'état initial", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_item,
            &sep1,
            &balanced_item,
            &saver_item,
            &perf_item,
            &restore_item,
            &sep2,
            &quit_item,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("Battery Optimizer")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
            "scheme_balanced" => {
                let _ = diagnostics::set_power_scheme(app.clone(), GUID_BALANCED.to_string());
                let _ = app.emit("power-changed", ());
            }
            "scheme_saver" => {
                let _ = diagnostics::set_power_scheme(app.clone(), GUID_POWER_SAVER.to_string());
                let _ = app.emit("power-changed", ());
            }
            "scheme_perf" => {
                let _ = diagnostics::set_power_scheme(app.clone(), GUID_HIGH_PERF.to_string());
                let _ = app.emit("power-changed", ());
            }
            "restore" => {
                let _ = diagnostics::restore_power_snapshot(app.clone());
                let _ = app.emit("power-changed", ());
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}