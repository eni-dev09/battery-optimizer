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
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan,
            commands::apply,
            commands::rollback,
            commands::get_logs,
	    diagnostics::get_system_details,
	    diagnostics::get_top_processes,
        ])
        .run(tauri::generate_context!())
        .expect("Erreur lors du démarrage de l'application");
}
