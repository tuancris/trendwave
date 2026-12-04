#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod catalog;
mod discovery;
mod language;
mod library;
#[cfg(any(windows, target_os = "macos"))]
mod media_controls;
mod model;

#[cfg(target_os = "macos")]
#[path = "platform/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "platform/windows.rs"]
mod platform;

fn main() {
    #[cfg(any(windows, target_os = "macos"))]
    platform::run();
    #[cfg(not(any(windows, target_os = "macos")))]
    eprintln!("This desktop player supports Windows and macOS.");
}

#[cfg(any(windows, target_os = "macos"))]
mod updates;
