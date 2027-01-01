mod tray;
mod diagnostics;
pub mod commands;
pub mod journal;
pub mod platform;

use tauri::Manager;

use commands::AppState;

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let journal_dir = app.path().app_data_dir()?.join("logs");
            app.manage(AppState::new(journal_dir));
    	    	tray::setup_tray(app)?;
    		Ok(())
	})
	.on_window_event(|window, event| {
   			 if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        			let _ = window.hide();
        			api.prevent_close();
			}
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan,
            commands::apply,
            commands::rollback,
            commands::get_logs,
	    diagnostics::get_system_details,
	    diagnostics::get_live_activity,
            diagnostics::kill_process_by_name,
	    diagnostics::get_system_details,
            diagnostics::set_power_scheme,
            diagnostics::apply_power_tweaks,
            diagnostics::restore_power_snapshot,
            diagnostics::relaunch_as_admin,
        ])
        .run(tauri::generate_context!())
        .expect("Erreur lors du démarrage de l'application");
}
