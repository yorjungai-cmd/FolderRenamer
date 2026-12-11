use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const WINDOWS_MAX_PATH: usize = 260;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RenameStatus {
    Renamed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameResult {
    pub old_path: String,
    pub new_path: String,
    pub status: RenameStatus,
    pub error: Option<String>,
}

pub fn abs_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn norm_path(path: &Path) -> String {
    let abs = abs_path(path);
    let s = abs.to_string_lossy();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.into_owned()
    }
}

/// Return true when the absolute path length reaches Windows legacy MAX_PATH.
pub fn full_path_exceeds_windows_limit(path: &Path, limit: usize) -> bool {
    abs_path(path).to_string_lossy().chars().count() >= limit
}

/// Return a list of conflicting destination paths (case-insensitive on Windows).
pub fn check_conflicts(renames: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    let mut seen: HashMap<String, PathBuf> = HashMap::new();
    let mut conflicts: Vec<PathBuf> = Vec::new();
    let mut recorded: HashSet<String> = HashSet::new();

    for (_, new) in renames {
        let key = norm_path(new);
        if let Some(first) = seen.get(&key) {
            if recorded.insert(key) {
                conflicts.push(first.clone());
            }
        } else {
            seen.insert(key, new.clone());
        }
    }
    conflicts
}

/// Return destination paths that already exist on disk, excluding same-file/case-only
/// renames and destinations vacated by another rename in the same batch.
pub fn check_filesystem_conflicts(renames: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    let moving_sources: HashSet<String> = renames
        .iter()
        .filter(|(old, new)| norm_path(old) != norm_path(new))
        .map(|(old, _)| norm_path(old))
        .collect();

    let mut conflicts = Vec::new();
    for (old, new) in renames {
        let n_old = norm_path(old);
        let n_new = norm_path(new);
        if n_old == n_new {
            continue;
        }
        if moving_sources.contains(&n_new) {
            continue;
        }
        if new.exists() {
            conflicts.push(new.clone());
        }
    }
    conflicts
}

pub fn check_missing_sources(renames: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    renames
        .iter()
        .filter(|(old, _)| !old.exists())
        .map(|(old, _)| old.clone())
        .collect()
}

pub(crate) fn move_single(src: &Path, dst: &Path) -> std::io::Result<()> {
    let src_parent = abs_path(src)
        .parent()
        .map(norm_path)
        .unwrap_or_default();
    let dst_parent = abs_path(dst)
        .parent()
        .map(norm_path)
        .unwrap_or_default();

    if src_parent == dst_parent {
        fs::rename(src, dst)
    } else {
        if dst.exists() && norm_path(src) != norm_path(dst) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("Destination already exists: {}", dst.display()),
            ));
        }
        match fs::rename(src, dst) {
            Ok(()) => Ok(()),
            Err(_) => {
                fs::copy(src, dst)?;
                fs::remove_file(src)?;
                Ok(())
            }
        }
    }
}

/// Rename each `(old, new)` pair safely, supporting Windows case-only renames
/// and swap/chain renames via two-phase temporary staging.
///
/// Pairs run deepest path first, one depth level at a time, so a folder is renamed
/// only after everything inside it. Results come back in that order; reverting them
/// in reverse restores parents before children.
pub fn apply_renames(renames: &[(PathBuf, PathBuf)]) -> Vec<RenameResult> {
    let mut by_depth: Vec<(usize, PathBuf, PathBuf)> = renames
        .iter()
        .map(|(o, n)| (abs_path(o).components().count(), o.clone(), n.clone()))
        .collect();
    by_depth.sort_by(|a, b| b.0.cmp(&a.0));
    let mut results = Vec::with_capacity(renames.len());
    for level in by_depth.chunk_by(|a, b| a.0 == b.0) {
        let pairs: Vec<(PathBuf, PathBuf)> =
            level.iter().map(|(_, o, n)| (o.clone(), n.clone())).collect();
        results.extend(apply_renames_level(&pairs));
    }
    results
}

fn apply_renames_level(renames: &[(PathBuf, PathBuf)]) -> Vec<RenameResult> {
    if renames.is_empty() {
        return Vec::new();
    }

    let norm_sources: HashSet<String> = renames.iter().map(|(old, _)| norm_path(old)).collect();
    let norm_targets: HashSet<String> = renames
        .iter()
        .filter(|(old, new)| norm_path(old) != norm_path(new))
        .map(|(_, new)| norm_path(new))
        .collect();

    let mut staged: HashMap<usize, PathBuf> = HashMap::new();
    let mut results: Vec<Option<RenameResult>> = vec![None; renames.len()];

    // Phase 1: stage colliding sources to unique temporary names in the same folder.
    for (idx, (old, new)) in renames.iter().enumerate() {
        let n_old = norm_path(old);
        let n_new = norm_path(new);
        let needs_stage =
            n_old != n_new && (norm_sources.contains(&n_new) || norm_targets.contains(&n_old));
        if !needs_stage {
            continue;
        }
        let abs_old = abs_path(old);
        let folder = abs_old.parent().unwrap_or_else(|| Path::new("."));
        let ext = old
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let tmp_path = folder.join(format!(".__ffr_tmp_{}{}", Uuid::new_v4().simple(), ext));
        match fs::rename(old, &tmp_path) {
            Ok(()) => {
                staged.insert(idx, tmp_path);
            }
            Err(e) => {
                results[idx] = Some(RenameResult {
                    old_path: old.to_string_lossy().into_owned(),
                    new_path: new.to_string_lossy().into_owned(),
                    status: RenameStatus::Failed,
                    error: Some(e.to_string()),
                });
            }
        }
    }

    // Phase 2: move staged or original sources to final destinations.
    for (idx, (old, new)) in renames.iter().enumerate() {
        if results[idx].is_some() {
            continue;
        }
        let current_src = staged.get(&idx).map(PathBuf::as_path).unwrap_or(old.as_path());
        if norm_path(old) == norm_path(new) && abs_path(old) == abs_path(new) {
            results[idx] = Some(RenameResult {
                old_path: old.to_string_lossy().into_owned(),
                new_path: new.to_string_lossy().into_owned(),
                status: RenameStatus::Renamed,
                error: None,
            });
            continue;
        }
        match move_single(current_src, new) {
            Ok(()) => {
                results[idx] = Some(RenameResult {
                    old_path: old.to_string_lossy().into_owned(),
                    new_path: new.to_string_lossy().into_owned(),
                    status: RenameStatus::Renamed,
                    error: None,
                });
            }
            Err(e) => {
                if staged.contains_key(&idx) && current_src.exists() && !old.exists() {
                    let _ = fs::rename(current_src, old);
                }
                results[idx] = Some(RenameResult {
                    old_path: old.to_string_lossy().into_owned(),
                    new_path: new.to_string_lossy().into_owned(),
                    status: RenameStatus::Failed,
                    error: Some(e.to_string()),
                });
            }
        }
    }

    results.into_iter().flatten().collect()
}

fn volume_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)[(\[]?(?:\b(?:vol(?:ume)?|ch(?:apter)?|part|ep(?:isode)?s?|book|season|act)\.?\s*|#|(?:เล่ม|ตอน)(?:ที่)?\s*|第\s*)?\d+(?:\s*(?:-|–|~|to|,)?\s*\d+)*(?:\s*(?:화|권|편|话|話|集|卷|章|回))?[)\]]?$",
        )
        .expect("valid volume regex")
    })
}

const TRAILING_STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "been", "being", "between", "but", "by", "de",
    "for", "from", "her", "his", "in", "into", "is", "its", "my", "no", "of", "on", "onto", "or",
    "our", "over", "that", "the", "their", "these", "this", "those", "through", "to", "under",
    "wa", "was", "were", "which", "who", "whom", "whose", "with", "your", "about",
];

fn strip_dangling_stopwords(mut s: &str) -> &str {
    loop {
        s = s.trim_end_matches(|c| " .-_,~–—:;&+/".contains(c));
        let Some(last_space) = s.rfind(' ') else {
            break;
        };
        let tail = &s[last_space + 1..];
        let tail_lower = tail.to_ascii_lowercase();
        if TRAILING_STOP_WORDS.contains(&tail_lower.as_str()) {
            let prefix = s[..last_space].trim_end_matches(|c| " .-_,~–—:;&+/".contains(c));
            if prefix.is_empty() {
                break;
            }
            s = prefix;
        } else {
            break;
        }
    }
    s
}

fn prefer_clause_boundary(cut: &str, room_chars: usize) -> &str {
    let min_chars = (room_chars * 65) / 100;
    let separators = [" — ", " - ", ": ", "; ", ", ", " | "];
    let mut best_byte: Option<usize> = None;
    for sep in separators {
        if let Some(pos) = cut.rfind(sep) {
            let chars_before = cut[..pos].chars().count();
            if chars_before >= min_chars {
                best_byte = Some(match best_byte {
                    Some(prev) => prev.max(pos),
                    None => pos,
                });
            }
        }
    }
    if let Some(pos) = best_byte {
        return &cut[..pos];
    }
    if !cut.contains(' ') {
        let cjk_delims = ['。', '、', '！', '？', '・', '」', '】', '）', '』', '》', '〉'];
        if let Some((idx, ch)) = cut
            .char_indices()
            .rev()
            .find(|&(idx, ch)| cjk_delims.contains(&ch) && cut[..idx].chars().count() >= min_chars)
        {
            return &cut[..idx + ch.len_utf8()];
        }
    }
    cut
}

fn extract_balanced_volume_suffix(stem: &str, limit: usize) -> Option<(String, usize)> {
    let m = volume_re().find(stem)?;
    if m.start() > 0 {
        if let Some(prev) = stem[..m.start()].chars().next_back() {
            if prev.is_alphanumeric() {
                return None;
            }
        }
    }
    let mut raw = m.as_str().trim();
    if raw.chars().count() > limit / 2 {
        return None;
    }
    if (raw.ends_with(')') && !raw.contains('(')) || (raw.ends_with(']') && !raw.contains('[')) {
        raw = raw[..raw.len() - 1].trim();
    }
    if (raw.starts_with('(') && !raw.contains(')'))
        || (raw.starts_with('[') && !raw.contains(']'))
    {
        raw = raw[1..].trim();
    }
    if raw.is_empty() || raw.chars().count() > limit / 2 {
        return None;
    }
    Some((raw.to_string(), m.start()))
}

pub fn trim_stem(stem: &str, limit: usize) -> String {
    if limit == 0 {
        return String::new();
    }
    if stem.chars().count() <= limit {
        return stem.to_string();
    }

    let vol = extract_balanced_volume_suffix(stem, limit);
    let (body, suffix) = match &vol {
        Some((suf, start)) => (&stem[..*start], Some(suf.as_str())),
        None => (stem, None),
    };

    let room = match suffix {
        Some(suf) => limit.saturating_sub(suf.chars().count()).saturating_sub(1),
        None => limit,
    };

    let body_chars: Vec<(usize, char)> = body.char_indices().collect();
    let mut cut = if body_chars.len() > room {
        let byte_end = body_chars[room].0;
        let next_ch = body_chars[room].1;
        let mut slice = &body[..byte_end];
        if !next_ch.is_whitespace() {
            if let Some(space) = slice.rfind(' ') {
                if space > 0 {
                    slice = &slice[..space];
                }
            }
        }
        slice
    } else {
        body
    };

    if body_chars.len() > room {
        cut = prefer_clause_boundary(cut, room);
    }

    let mut stack: Vec<(char, usize)> = Vec::new();
    for (idx, ch) in cut.char_indices() {
        match ch {
            '(' | '[' | '{' => stack.push((ch, idx)),
            ')' | ']' | '}' => {
                if let Some(&(open, _)) = stack.last() {
                    let matches = matches!(
                        (open, ch),
                        ('(', ')') | ('[', ']') | ('{', '}')
                    );
                    if matches {
                        stack.pop();
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(&(_, first_unclosed_byte)) = stack.first() {
        cut = &cut[..first_unclosed_byte];
    }

    cut = strip_dangling_stopwords(cut);
    cut = cut.trim_end_matches(|c| " .-_,~–—:;&+/".contains(c));
    if cut.is_empty() {
        return stem
            .chars()
            .take(limit)
            .collect::<String>()
            .trim_end_matches([' ', '.'])
            .to_string();
    }

    match suffix {
        Some(suf) => format!("{cut} {suf}"),
        None => cut.to_string(),
    }
}

/// Compute the strictest stem-character cap respecting both `max_total_filename_chars`
/// (`0` = no limit, `200` = strictly `< 200`, etc.) and the Windows `< 260` full-path limit.
pub fn effective_max_stem_chars(
    parent_dir: &Path,
    ext: &str,
    max_total_filename_chars: usize,
) -> usize {
    let ext_chars = ext.chars().count();
    let user_stem_cap = if max_total_filename_chars > 0 {
        max_total_filename_chars
            .saturating_sub(1)
            .saturating_sub(ext_chars)
            .max(1)
    } else {
        usize::MAX
    };

    let path_stem_cap = if parent_dir.as_os_str().is_empty() {
        usize::MAX
    } else {
        let abs_parent = abs_path(parent_dir);
        let parent_str = abs_parent.to_string_lossy();
        let parent_chars = parent_str.trim_end_matches(['\\', '/']).chars().count();
        (WINDOWS_MAX_PATH - 1)
            .saturating_sub(parent_chars + 1 + ext_chars)
            .max(1)
    };

    let combined = user_stem_cap.min(path_stem_cap);
    if combined == usize::MAX {
        0
    } else {
        combined
    }
}

/// Fit `stem + ext` inside `parent_dir` respecting `< max_total_filename_chars`,
/// Windows `< 260` full path, and 255-byte UTF-8 limits while preserving meaning.
pub fn safe_path_filename(
    parent_dir: &Path,
    stem: &str,
    ext: &str,
    max_total_filename_chars: usize,
) -> String {
    let cap = effective_max_stem_chars(parent_dir, ext, max_total_filename_chars);
    let trimmed = safe_filename_length(stem, ext, 255, cap);
    let final_stem = if trimmed.is_empty() && !stem.is_empty() {
        "file".to_string()
    } else {
        trimmed
    };
    format!("{final_stem}{ext}")
}

pub fn safe_filename_length(stem: &str, ext: &str, max_bytes: usize, max_chars: usize) -> String {
    let available = max_bytes.saturating_sub(ext.len());
    let stem_chars = stem.chars().count();
    let mut limit = if max_chars > 0 {
        stem_chars.min(max_chars)
    } else {
        stem_chars
    };

    if stem.len() + ext.len() <= max_bytes && stem_chars <= limit {
        return stem.to_string();
    }
    while limit > 0 {
        let candidate = trim_stem(stem, limit);
        if candidate.len() <= available {
            return candidate;
        }
        limit -= 1;
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn conflict_and_missing_source_checks() {
        assert!(check_conflicts(&[
            (PathBuf::from("a.mp4"), PathBuf::from("b.mp4")),
            (PathBuf::from("c.mp4"), PathBuf::from("d.mp4")),
        ])
        .is_empty());

        let conflicts = check_conflicts(&[
            (PathBuf::from("a.mp4"), PathBuf::from("same.mp4")),
            (PathBuf::from("b.mp4"), PathBuf::from("same.mp4")),
        ]);
        assert_eq!(conflicts, vec![PathBuf::from("same.mp4")]);

        let dir = tempdir().unwrap();
        let missing = dir.path().join("gone.mp4");
        let existing = dir.path().join("here.mp4");
        fs::write(&existing, "").unwrap();
        let missing_res = check_missing_sources(&[
            (missing.clone(), PathBuf::from("x")),
            (existing.clone(), PathBuf::from("y")),
        ]);
        assert_eq!(missing_res, vec![missing]);
    }

    #[test]
    fn apply_renames_success_and_failure() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("old.mp4");
        let dst = dir.path().join("new.mp4");
        fs::write(&src, "data").unwrap();

        let results = apply_renames(&[(src.clone(), dst.clone())]);
        assert_eq!(results[0].status, RenameStatus::Renamed);
        assert!(dst.exists());
        assert!(!src.exists());

        let fail = apply_renames(&[(dir.path().join("nope.mp4"), dir.path().join("x.mp4"))]);
        assert_eq!(fail[0].status, RenameStatus::Failed);
        assert!(fail[0].error.is_some());
    }

    #[test]
    fn smart_trim_preserves_words_volumes_and_brackets() {
        assert_eq!(safe_filename_length("short", ".mp4", 255, 0), "short");

        let cases = [
            ("honestly said", 11, "honestly"),
            ("My Long Story About Things 1-3", 20, "My Long Story 1-3"),
            ("Some Title Here Ch.1-6", 15, "Some Ch.1-6"),
            ("Diary of Mine 1 to 4", 15, "Diary 1 to 4"),
            ("Title [Artist (Circle Name)] End", 20, "Title"),
            ("Ano Hi honestly said that day (2)", 20, "Ano Hi honestly (2)"),
            ("The Secret Garden of the Ancient Kingdom", 26, "The Secret Garden"),
            ("Summer Breeze - Complete Edition", 22, "Summer Breeze"),
        ];
        for (stem, limit, expected) in cases {
            assert_eq!(safe_filename_length(stem, ".cbz", 255, limit), expected);
        }

        let trimmed = trim_stem("Very Long Title Here (my part 2)", 20);
        assert!(!trimmed.contains(')') || trimmed.contains('('));
    }

    #[test]
    fn smart_trim_multibyte_limits_and_extension_budget() {
        let stem = format!("{} Vol. 12", "日本語".repeat(100));
        let result = safe_filename_length(&stem, ".cbz", 255, 0);
        assert!(result.len() + ".cbz".len() <= 255);
        assert!(result.ends_with("Vol. 12"));

        assert_eq!(safe_filename_length("title", ".extension", 3, 0), "");

        let long_stem = "a".repeat(300);
        let trunc = safe_filename_length(&long_stem, ".mp4", 255, 0);
        assert!(trunc.len() + ".mp4".len() <= 255);
    }

    #[test]
    fn filesystem_conflicts_and_swap_and_case_only_rename() {
        let dir = tempdir().unwrap();
        let existing = dir.path().join("exists.mp4");
        fs::write(&existing, "").unwrap();
        let src = dir.path().join("source.mp4");
        assert_eq!(
            check_filesystem_conflicts(&[(src, existing.clone())]),
            vec![existing.clone()]
        );
        assert!(check_filesystem_conflicts(&[(existing.clone(), existing)]).is_empty());

        if cfg!(windows) {
            let dup = check_conflicts(&[
                (dir.path().join("a.mp4"), dir.path().join("Foo.mp4")),
                (dir.path().join("b.mp4"), dir.path().join("foo.mp4")),
            ]);
            assert_eq!(dup.len(), 1);

            let case_src = dir.path().join("case.mp4");
            let case_dst = dir.path().join("Case.mp4");
            fs::write(&case_src, "hello").unwrap();
            assert!(
                check_filesystem_conflicts(&[(case_src.clone(), case_dst.clone())]).is_empty()
            );
            let res = apply_renames(&[(case_src, case_dst)]);
            assert_eq!(res[0].status, RenameStatus::Renamed);
            let names: Vec<String> = fs::read_dir(dir.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.eq_ignore_ascii_case("case.mp4"))
                .collect();
            assert_eq!(names, vec!["Case.mp4"]);
        }

        let a = dir.path().join("a.mp4");
        let b = dir.path().join("b.mp4");
        fs::write(&a, "from-a").unwrap();
        fs::write(&b, "from-b").unwrap();
        let pairs = vec![(a.clone(), b.clone()), (b.clone(), a.clone())];
        assert!(check_filesystem_conflicts(&pairs).is_empty());
        let results = apply_renames(&pairs);
        assert!(results.iter().all(|r| r.status == RenameStatus::Renamed));
        assert_eq!(fs::read_to_string(&a).unwrap(), "from-b");
        assert_eq!(fs::read_to_string(&b).unwrap(), "from-a");
    }

    #[test]
    fn renames_folder_and_its_contents_in_one_batch() {
        let dir = tempdir().unwrap();
        let folder = dir.path().join("作品");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("映像.mp4"), "x").unwrap();

        // Parent listed first on purpose: the engine must still do the child first.
        let results = apply_renames(&[
            (folder.clone(), dir.path().join("Work")),
            (folder.join("映像.mp4"), folder.join("Video.mp4")),
        ]);
        assert!(results.iter().all(|r| r.status == RenameStatus::Renamed));
        assert!(dir.path().join("Work").join("Video.mp4").exists());
        assert!(!folder.exists());
    }

    #[test]
    fn safe_path_filename_enforces_toggle_and_260_path_limit() {
        let short_dir = PathBuf::from(r"C:\Videos");
        let long_stem = "The Journey to the Hidden Mountain Valley of Dreams Vol. 2";
        let out_100 = safe_path_filename(&short_dir, long_stem, ".mp4", 100);
        assert!(out_100.chars().count() < 100);
        assert!(out_100.ends_with(".mp4"));

        let out_45 = safe_path_filename(&short_dir, long_stem, ".mp4", 45);
        assert!(out_45.chars().count() < 45);
        assert!(!out_45.ends_with(" of.mp4"));
        assert!(!out_45.ends_with(" the.mp4"));

        let deep_dir = PathBuf::from(format!(r"C:\{}", "folder\\".repeat(32)));
        let deep_out = safe_path_filename(&deep_dir, long_stem, ".mp4", 0);
        let full = deep_dir.join(&deep_out);
        assert!(full.to_string_lossy().chars().count() < WINDOWS_MAX_PATH);
    }
}
