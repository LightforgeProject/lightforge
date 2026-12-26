//! `lightforge-gamelogin.exe <request file>`: see the library half.

// Wine opens a window for a console program.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod windows;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows::main()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("lightforge-gamelogin only works as a Windows program, inside a Wine prefix");
    std::process::ExitCode::from(2)
}
