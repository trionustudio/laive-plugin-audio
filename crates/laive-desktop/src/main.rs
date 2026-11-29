//! Janela desktop WebView2 para Windows. No macOS a janela é o launcher nativo em installer/LaiveAudioDriverLauncher.m.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod windows;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows::run()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("The WebView2 desktop window is available on Windows.");
    std::process::ExitCode::FAILURE
}
