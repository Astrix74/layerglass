//! The native Windows entry point. The interface shares configuration reading, diagnostics, project
//! rules, and file access by ID with macOS.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod scope;
#[cfg(windows)]
mod view;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    if let Err(error) = window::run() {
        native_windows_gui::simple_message("Layerglass", &error.to_string());
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("Layerglass for Windows requires Windows.");
    std::process::ExitCode::FAILURE
}
