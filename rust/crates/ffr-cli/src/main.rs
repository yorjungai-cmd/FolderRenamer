use std::path::PathBuf;
use std::process::ExitCode;

use ffr_core::config::AppConfig;
use ffr_core::metadata::APP_VERSION;
use ffr_engine::shell_rename::shell_rename_paths;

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
    // SAFETY: both pointers are null-terminated UTF-16 slices alive for the duration of the call.
    unsafe {
        MessageBoxW(null_mut(), msg.as_ptr(), title.as_ptr(), MB_ICONERROR);
    }
}

#[cfg(not(windows))]
fn show_shell_error(_message: &str) {}

fn run(args: Vec<String>) -> Result<Vec<PathBuf>, (i32, String, bool)> {
    if args.len() <= 1 {
        return Err((
            2,
            "Usage: ffr-cli [--version | --shell-rename [--no-dialog] <file> [file ...]]"
                .to_string(),
            false,
        ));
    }

    if args[1] == "--version" || args[1] == "-V" {
        println!("{APP_VERSION}");
        return Ok(Vec::new());
    }

    if args[1] != "--shell-rename" {
        return Err((
            2,
            "Usage: ffr-cli [--version | --shell-rename [--no-dialog] <file> [file ...]]"
                .to_string(),
            false,
        ));
    }

    let mut no_dialog = false;
    let mut files: Vec<PathBuf> = Vec::new();
    for arg in args.into_iter().skip(2) {
        if arg == "--no-dialog" {
            no_dialog = true;
        } else {
            files.push(PathBuf::from(arg));
        }
    }

    if files.is_empty() {
        return Err((
            2,
            "Usage: FolderFileRenamer --shell-rename <file> [file ...]".to_string(),
            !no_dialog,
        ));
    }

    let rt = tokio::runtime::Runtime::new()
        .map_err(|e| (1, format!("Failed to initialize async runtime: {e}"), !no_dialog))?;
    let config = AppConfig::load();
    rt.block_on(shell_rename_paths(&files, &config, None, None))
        .map_err(|e| (1, e.to_string(), !no_dialog))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match run(args) {
        Ok(renamed) => {
            for path in renamed {
                println!("{}", path.display());
            }
            ExitCode::SUCCESS
        }
        Err((code, message, dialog)) => {
            eprintln!("{message}");
            if dialog {
                show_shell_error(&message);
            }
            ExitCode::from(code as u8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_version_and_usage_errors() {
        let ok = run(vec!["ffr-cli".into(), "--version".into()]).unwrap();
        assert!(ok.is_empty());

        let (code, _, dialog) = run(vec!["ffr-cli".into()]).unwrap_err();
        assert_eq!(code, 2);
        assert!(!dialog);

        let (code2, _, dialog2) =
            run(vec!["ffr-cli".into(), "--shell-rename".into(), "--no-dialog".into()])
                .unwrap_err();
        assert_eq!(code2, 2);
        assert!(!dialog2);
    }
}
