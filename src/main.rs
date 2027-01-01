#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod ui;

fn main() {
    if std::env::args_os().any(|arg| arg == "--smoke-test") {
        ui::smoke();
        return;
    }
    ui::run();
}
