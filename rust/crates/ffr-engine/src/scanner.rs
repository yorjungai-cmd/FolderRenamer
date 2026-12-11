use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use ffr_core::rename_engine::abs_path;
use tokio_util::sync::CancellationToken;
use walkdir::WalkDir;

fn has_matching_extension(path: &Path, exts: &HashSet<String>) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| exts.contains(&format!(".{}", e.to_lowercase())))
        .unwrap_or(false)
}

pub fn scan_paths<F>(
    paths: &[PathBuf],
    extensions: &[String],
    scan_subdirs: bool,
    include_folders: bool,
    cancel: &CancellationToken,
    mut on_file: F,
) -> usize
where
    F: FnMut(PathBuf),
{
    let exts: HashSet<String> = extensions.iter().map(|e| e.to_lowercase()).collect();
    let mut count = 0usize;

    for path in paths {
        if cancel.is_cancelled() {
            break;
        }
        if path.is_file() {
            if has_matching_extension(path, &exts) {
                on_file(abs_path(path));
                count += 1;
            }
        } else if path.is_dir() {
            if include_folders {
                on_file(abs_path(path));
                count += 1;
            }
            if scan_subdirs {
                for entry in WalkDir::new(path).min_depth(1).into_iter().flatten() {
                    if cancel.is_cancelled() {
                        break;
                    }
                    if entry.file_type().is_dir() && include_folders {
                        on_file(abs_path(entry.path()));
                        count += 1;
                        continue;
                    }
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let full = entry.path();
                    if has_matching_extension(full, &exts) {
                        on_file(abs_path(full));
                        count += 1;
                    }
                }
            } else if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    if cancel.is_cancelled() {
                        break;
                    }
                    let full = entry.path();
                    if include_folders && full.is_dir() {
                        on_file(abs_path(&full));
                        count += 1;
                        continue;
                    }
                    if !full.is_file() || !has_matching_extension(&full, &exts) {
                        continue;
                    }
                    on_file(abs_path(&full));
                    count += 1;
                }
            }
        }
    }

    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn non_recursive_skips_matching_subdirs() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("video.mp4");
        fs::write(&video, "x").unwrap();
        fs::create_dir(dir.path().join("fake.mp4")).unwrap();
        let sub = dir.path().join("nested");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("deep.mp4"), "y").unwrap();

        let mut found = Vec::new();
        let cancel = CancellationToken::new();
        let count = scan_paths(
            &[dir.path().to_path_buf()],
            &[".mp4".to_string()],
            false,
            false,
            &cancel,
            |p| found.push(p),
        );

        assert_eq!(count, 1);
        assert_eq!(found, vec![abs_path(&video)]);
    }

    #[test]
    fn include_folders_emits_root_and_subdirs() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("作品");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("a.mp4"), "x").unwrap();

        let mut found = Vec::new();
        let cancel = CancellationToken::new();
        scan_paths(
            &[dir.path().to_path_buf()],
            &[".mp4".to_string()],
            true,
            true,
            &cancel,
            |p| found.push(p),
        );
        found.sort();
        assert_eq!(
            found,
            vec![abs_path(dir.path()), abs_path(&sub), abs_path(&sub.join("a.mp4"))]
        );
    }

    #[test]
    fn respects_cancel_flag() {
        let dir = tempdir().unwrap();
        for i in 0..5 {
            fs::write(dir.path().join(format!("f{i}.mp4")), "x").unwrap();
        }
        let mut found = Vec::new();
        let cancel = CancellationToken::new();
        let count = scan_paths(
            &[dir.path().to_path_buf()],
            &[".mp4".to_string()],
            true,
            false,
            &cancel,
            |p| {
                found.push(p);
                if found.len() >= 2 {
                    cancel.cancel();
                }
            },
        );
        assert_eq!(count, 2);
        assert_eq!(found.len(), 2);
    }
}
