// Release builds on Windows use the GUI subsystem, so no console window opens behind the app.
// Debug builds (`make dev`) keep the console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    om_lib::run()
}
