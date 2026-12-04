#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use ffr_core::config::AppConfig;
use ffr_core::metadata::APP_VERSION;
use ffr_engine::shell_rename::shell_rename_paths;

#[cfg(windows)]
fn attach_parent_console_if_present() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // SAFETY: Attaching to an existing parent console is safe and is a no-op if none exists.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console_if_present() {}

#[cfg(windows)]
fn show_shell_error(message: &str) {
    use std::ffi::OsStr;
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

    let msg: Vec<u16> = OsStr::new(message).encode_wide().chain(once(0)).collect();
    let title: Vec<u16> = OsStr::new("Folder File Renamer")
        .encode_wide()
        .chain(once(0))
        .collect();
    // SAFETY: null-terminated UTF-16 slices remain valid for the duration of MessageBoxW.
    unsafe {
        MessageBoxW(null_mut(), msg.as_ptr(), title.as_ptr(), MB_ICONERROR);
    }
}

#[cfg(not(windows))]
fn show_shell_error(_message: &str) {}

fn run_cli(args: &[String]) -> Option<ExitCode> {
    if args.len() <= 1 {
        return None;
    }
    let flag = args[1].as_str();
    if flag == "--version" || flag == "-V" {
        attach_parent_console_if_present();
        println!("{APP_VERSION}");
        return Some(ExitCode::SUCCESS);
    }
    if flag != "--shell-rename" {
        return None;
    }

    attach_parent_console_if_present();
    let mut no_dialog = false;
    let mut files: Vec<PathBuf> = Vec::new();
    for arg in args.iter().skip(2) {
        if arg == "--no-dialog" {
            no_dialog = true;
        } else {
            files.push(PathBuf::from(arg));
        }
    }

    if files.is_empty() {
        let message = "Usage: FolderFileRenamer --shell-rename <file> [file ...]";
        eprintln!("{message}");
        if !no_dialog {
            show_shell_error(message);
        }
        return Some(ExitCode::from(2));
    }

    let rt = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(e) => {
            let message = format!("Failed to initialize async runtime: {e}");
            eprintln!("{message}");
            if !no_dialog {
                show_shell_error(&message);
            }
            return Some(ExitCode::from(1));
        }
    };
    let config = AppConfig::load();
    match rt.block_on(shell_rename_paths(&files, &config, None, None)) {
        Ok(renamed) => {
            for path in renamed {
                println!("{}", path.display());
            }
            Some(ExitCode::SUCCESS)
        }
        Err(e) => {
            let message = e.to_string();
            eprintln!("{message}");
            if !no_dialog {
                show_shell_error(&message);
            }
            Some(ExitCode::from(1))
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = run_cli(&args) {
        return code;
    }
    ffr_tauri_lib::run();
    ExitCode::SUCCESS
}
