pub mod accounts;
pub mod config;
pub mod rclone;
pub mod sync;

pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
