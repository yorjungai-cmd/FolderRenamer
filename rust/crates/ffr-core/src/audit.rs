use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::config::{AppConfig, QuickFixConfig, SanitizationConfig};
use crate::parser::{detect_cjk_scripts, has_story_part, mentions_middle_part, number_story_parts};
use crate::rename_engine::{
    abs_path, effective_max_stem_chars, norm_path,
    safe_filename_length, WINDOWS_MAX_PATH,
};
use crate::sanitizer::{
    has_ad_phrase, has_emoji, is_foreign_symbol, is_reserved_windows_name, is_unreadable_char, protect_reserved_windows_name,
    sanitize,
};

pub const SAFE_WARN_CHARS: usize = 200;
pub const WARN_CHARS: usize = 200;
pub const MAX_CHARS: usize = 255;

pub fn filename_length_state(filename: &str) -> &'static str {
    let n = filename.chars().count();
    if n > MAX_CHARS {
        "exceeds_limit"
    } else if n > WARN_CHARS {
        "near_limit"
    } else {
        "normal"
    }
}

pub fn validate_manual_filename(filename: &str) -> Result<(), String> {
    if filename.trim().is_empty() {
        return Err("Filename cannot be empty".to_string());
    }
    if filename == "." || filename == ".." {
        return Err("Invalid filename".to_string());
    }
    if filename.contains('/') || filename.contains('\\') {
        return Err("Filename cannot contain path separators".to_string());
    }
    if illegal_re().is_match(filename) {
        return Err(
            r#"Filename contains illegal Windows characters (\ / : * ? " < > |)"#.to_string(),
        );
    }
    if filename.chars().any(is_unreadable_char) {
        return Err("Filename contains invisible or control characters".to_string());
    }
    if filename != filename.trim_end_matches([' ', '.']) {
        return Err("Filename cannot end with a space or dot on Windows".to_string());
    }
    let (stem, _) = split_ext(filename);
    if stem.trim_matches([' ', '.']).is_empty() {
        return Err("Filename stem cannot be empty".to_string());
    }
    if is_reserved_windows_name(stem) {
        return Err(format!("'{stem}' is a reserved Windows device name"));
    }
    if filename.len() > MAX_CHARS {
        return Err("Filename exceeds 255 UTF-8 bytes".to_string());
    }
    Ok(())
}

fn illegal_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"[\\/:*?"<>|]"#).expect("valid illegal chars regex"))
}

fn repeated_spaces_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r" {2,}").expect("valid repeated spaces regex"))
}

fn trailing_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\s*[\[(](?:AI Generated|Digital|English|Eng|Translated|MTL|Machine Translation|Web|DL|Scan|Scans)[\])]\s*$",
        )
        .expect("valid trailing tag regex")
    })
}

/// Split `name.ext` at the last dot, but only an ASCII-alphanumeric tail counts as an
/// extension, so folder names such as `Vol.1 作品` keep their whole name as the stem.
pub fn split_ext(filename: &str) -> (&str, &str) {
    let leading_dots = filename.bytes().take_while(|&b| b == b'.').count();
    if let Some(rel_dot) = filename[leading_dots..].rfind('.') {
        let dot = leading_dots + rel_dot;
        if filename[dot + 1..].bytes().all(|b| b.is_ascii_alphanumeric()) {
            return (&filename[..dot], &filename[dot..]);
        }
    }
    (filename, "")
}

pub fn filename_problems(filename: &str, options: &QuickFixConfig) -> Vec<String> {
    let (stem, _) = split_ext(filename);
    let mut problems = Vec::new();
    if options.fix_long_names
        && (filename.chars().count() > SAFE_WARN_CHARS || filename.len() > 255)
    {
        problems.push("Long filename".to_string());
    }
    if options.fix_trailing_dots_spaces
        && (stem != stem.trim_end_matches([' ', '.'])
            || filename != filename.trim_end_matches([' ', '.']))
    {
        problems.push("Trailing space or dot".to_string());
    }
    if options.fix_hidden_leading_dot && stem.starts_with('.') {
        problems.push("Hidden-style leading dot".to_string());
    }
    if options.fix_reserved_names && is_reserved_windows_name(stem) {
        problems.push("Reserved Windows name".to_string());
    }
    if options.fix_illegal_chars && illegal_re().is_match(filename) {
        problems.push("Windows-illegal character".to_string());
    }
    if options.fix_unreadable_chars && filename.chars().any(is_unreadable_char) {
        problems.push("Control/format/private-use character".to_string());
    }
    if options.fix_emoji && has_emoji(filename) {
        problems.push("Emoji or pictograph".to_string());
    }
    if options.fix_fullwidth && filename.nfkc().collect::<String>() != filename {
        problems.push("Compatibility/full-width character".to_string());
    }
    if options.fix_repeated_spaces && stem.contains("  ") {
        problems.push("Repeated spaces".to_string());
    }
    if options.remove_trailing_tags && trailing_tag_re().is_match(stem) {
        problems.push("Trailing metadata tag".to_string());
    }
    if options.fix_leading_symbols
        && stem.chars().next().is_some_and(|c| !c.is_alphanumeric())
        && stem.chars().any(char::is_alphanumeric)
    {
        problems.push("Leading symbol".to_string());
    }
    if options.fix_foreign_symbols && stem.chars().any(is_foreign_symbol) {
        problems.push("Foreign symbol".to_string());
    }
    if options.fix_ad_phrases && has_ad_phrase(&stem.nfkc().collect::<String>()) {
        problems.push("Advertising phrase".to_string());
    }
    if remove_custom_words(stem, &options.remove_words) != stem {
        problems.push("Custom word".to_string());
    }
    problems
}

/// Strip every user word (literal, case-insensitive), then tidy the gaps; never empties the stem.
pub fn remove_custom_words(stem: &str, words: &[String]) -> String {
    let alts: Vec<String> = words
        .iter()
        .filter(|w| !w.is_empty())
        .map(|w| regex::escape(w))
        .collect();
    if alts.is_empty() {
        return stem.to_string();
    }
    // ponytail: regex rebuilt per call; cache it if word lists ever get huge.
    let re = Regex::new(&format!("(?i){}", alts.join("|"))).expect("escaped words form a valid regex");
    if !re.is_match(stem) {
        return stem.to_string();
    }
    let removed = re.replace_all(stem, "");
    let tidy = repeated_spaces_re().replace_all(&removed, " ");
    let out = tidy.trim_matches(|c: char| c.is_whitespace() || matches!(c, '_' | '-'));
    if out.is_empty() {
        stem.to_string()
    } else {
        out.to_string()
    }
}

/// Story-part markers (前編/中編/後編) → `_1`/`_2`/`_3`; 後編 counts as part 3 when a file in
/// the same folder has a 中編.
pub fn number_parts_in_folder(path: &Path, stem: &str) -> String {
    if !has_story_part(stem) {
        return stem.to_string();
    }
    // ponytail: re-reads the folder per marked file; cache per folder if that ever gets slow.
    let dir = path.parent().unwrap_or_else(|| Path::new(""));
    let has_middle = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .any(|e| mentions_middle_part(&e.file_name().to_string_lossy()))
        })
        .unwrap_or(false);
    number_story_parts(stem, has_middle)
}

/// The prefix/suffix still to add to `stem`: illegal chars dropped; none for folders or when
/// already present (so re-running never stacks "Taxi_Taxi_").
fn affixes_for(path: &Path, stem: &str, options: &QuickFixConfig) -> (String, String) {
    if path.is_dir() {
        return (String::new(), String::new());
    }
    let clean = |s: &str| illegal_re().replace_all(s, "").into_owned();
    let (pre, suf) = (clean(&options.add_prefix), clean(&options.add_suffix));
    let lower = stem.to_lowercase();
    (
        if lower.starts_with(&pre.to_lowercase()) { String::new() } else { pre },
        if lower.ends_with(&suf.to_lowercase()) { String::new() } else { suf },
    )
}

/// `prefix + core + suffix + ext`, trimming only the core so the whole name meets the user
/// length limit, the 255-byte NTFS limit and the 260-char path limit.
pub fn fit_affixed_filename(
    parent_dir: &Path,
    prefix: &str,
    core: &str,
    suffix: &str,
    ext: &str,
    max_filename_chars: usize,
) -> String {
    // Prefix/suffix are budgeted like extension characters, so the core absorbs all trimming.
    let reserved = format!("{prefix}{suffix}{ext}");
    let cap = effective_max_stem_chars(parent_dir, &reserved, max_filename_chars);
    let trimmed = safe_filename_length(core, &reserved, MAX_CHARS, cap);
    let core = if trimmed.is_empty() && !core.is_empty() { "file" } else { &trimmed };
    join_stem_ext(&format!("{prefix}{core}{suffix}"), ext)
}

/// `stem + ext` with no space left before the extension ("Title .mp4" → "Title.mp4").
pub fn join_stem_ext(stem: &str, ext: &str) -> String {
    let trimmed = stem.trim_end();
    format!("{}{ext}", if trimmed.is_empty() { stem } else { trimmed })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannedFileInspection {
    pub path: String,
    pub folder: String,
    pub original_name: String,
    pub fixed_name: String,
    pub issues: Vec<String>,
    pub has_problems: bool,
    pub has_cjk: bool,
    pub detected_scripts: Vec<String>,
    pub original_len: usize,
    pub fixed_len: usize,
    pub full_path_len: usize,
    pub fixed_full_path_len: usize,
    pub path_still_too_long: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostTranslationSafety {
    pub safe_name: String,
    pub full_path_len: usize,
    pub path_still_too_long: bool,
    pub notes: Vec<String>,
}

fn clean_stem_for_quick_fix(raw_stem: &str, config: &AppConfig) -> String {
    let options = &config.quick_fix;
    let cfg = SanitizationConfig {
        remove_illegal: options.fix_illegal_chars,
        remove_emoji: options.fix_emoji,
        strip_dots_spaces: options.fix_trailing_dots_spaces,
        normalize_fullwidth: options.fix_fullwidth,
        remove_control_chars: options.fix_unreadable_chars,
        collapse_spaces: options.fix_repeated_spaces,
        strip_leading_symbols: options.fix_leading_symbols,
        remove_foreign_symbols: options.fix_foreign_symbols,
        remove_ad_phrases: options.fix_ad_phrases,
        replacement_char: config.sanitization.replacement_char.clone(),
    };
    let mut stem = remove_custom_words(raw_stem, &options.remove_words);
    if options.remove_trailing_tags {
        while trailing_tag_re().is_match(&stem) {
            stem = trailing_tag_re().replace(&stem, "").into_owned();
        }
    }
    stem = sanitize(&stem, &cfg, options.fix_reserved_names);
    if options.fix_trailing_dots_spaces {
        stem = stem.trim_end_matches([' ', '.']).to_string();
    }
    if options.fix_repeated_spaces {
        stem = repeated_spaces_re().replace_all(&stem, " ").into_owned();
    }
    if options.fix_hidden_leading_dot {
        stem = stem.trim_start_matches('.').to_string();
    }
    if options.fix_reserved_names && is_reserved_windows_name(&stem) {
        stem = protect_reserved_windows_name(&stem);
    }
    if stem.is_empty() {
        stem = "renamed".to_string();
    }
    stem
}

/// Apply post-translation symbol sanitization, Windows path (<260), and user length toggle.
pub fn apply_post_translation_safety(
    file_path: &Path,
    raw_translated_stem: &str,
    config: &AppConfig,
) -> Result<PostTranslationSafety, String> {
    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let (_, raw_ext) = split_ext(file_name);
    let ext = raw_ext.trim_end_matches([' ', '.']);

    let mut effective_san = config.sanitization.clone();
    effective_san.remove_illegal = true;
    effective_san.strip_dots_spaces = true;

    let mut stem = remove_custom_words(raw_translated_stem, &config.quick_fix.remove_words);
    stem = number_parts_in_folder(file_path, &stem);
    if config.quick_fix.remove_trailing_tags {
        while trailing_tag_re().is_match(&stem) {
            stem = trailing_tag_re().replace(&stem, "").into_owned();
        }
    }
    stem = sanitize(&stem, &effective_san, true);
    stem = repeated_spaces_re().replace_all(&stem, " ").into_owned();
    stem = stem.trim_matches([' ', '.']).to_string();
    if stem.is_empty() {
        return Err("Filename is empty after sanitization".to_string());
    }
    if is_reserved_windows_name(&stem) {
        stem = protect_reserved_windows_name(&stem);
    }

    let parent_dir = file_path.parent().unwrap_or_else(|| Path::new(""));
    let (prefix, suffix) = affixes_for(file_path, &stem, &config.quick_fix);
    let safe_name =
        fit_affixed_filename(parent_dir, &prefix, &stem, &suffix, ext, config.max_filename_chars);
    let fixed_abs = abs_path(&parent_dir.join(&safe_name));
    let fixed_full_path_len = fixed_abs.to_string_lossy().chars().count();
    let path_still_too_long = fixed_full_path_len >= WINDOWS_MAX_PATH;

    let mut notes = Vec::new();
    if safe_name != format!("{raw_translated_stem}{raw_ext}") {
        notes.push("Cleaned / trimmed for safety".to_string());
    }
    if path_still_too_long {
        notes.push("Parent folder path ≥ 260 chars".to_string());
    }

    Ok(PostTranslationSafety {
        safe_name,
        full_path_len: fixed_full_path_len,
        path_still_too_long,
        notes,
    })
}

/// Auto-scan queued file paths for Windows/app compatibility problems & CJK languages.
pub fn inspect_files(paths: &[String], config: &AppConfig) -> Vec<ScannedFileInspection> {
    let mut results: Vec<ScannedFileInspection> = Vec::with_capacity(paths.len());

    for path in paths {
        let source = Path::new(path);
        let original = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string());
        let parent_dir = source.parent().unwrap_or_else(|| Path::new(""));
        let folder = parent_dir.to_string_lossy().into_owned();
        let (raw_stem, raw_ext) = split_ext(&original);
        let ext = if config.quick_fix.fix_trailing_dots_spaces {
            raw_ext.trim_end_matches([' ', '.'])
        } else {
            raw_ext
        };

        let detected_scripts: Vec<String> = detect_cjk_scripts(raw_stem)
            .into_iter()
            .map(str::to_string)
            .collect();
        let has_cjk = !detected_scripts.is_empty();

        // Build problem list calibrated to the active length toggle + Windows path limit.
        let mut qf_for_scan = config.quick_fix.clone();
        qf_for_scan.fix_long_names = false;
        let mut issues = filename_problems(&original, &qf_for_scan);

        let orig_chars = original.chars().count();
        let full_path_len = abs_path(source).to_string_lossy().chars().count();
        let exceeds_path = full_path_len >= WINDOWS_MAX_PATH;
        let exceeds_ntfs = original.len() > MAX_CHARS || orig_chars > MAX_CHARS;
        let exceeds_toggle =
            config.max_filename_chars > 0 && orig_chars >= config.max_filename_chars;

        if exceeds_path {
            issues.push("Path ≥ 260 chars".to_string());
        }
        if exceeds_ntfs {
            issues.push("Exceeds 255-char limit".to_string());
        } else if exceeds_toggle {
            issues.push(format!("Length ≥ {}", config.max_filename_chars));
        }

        if has_story_part(raw_stem) {
            issues.push("Story part → number".to_string());
        }
        let cleaned_stem = number_parts_in_folder(source, &clean_stem_for_quick_fix(raw_stem, config));
        let (prefix, suffix) = affixes_for(source, &cleaned_stem, &config.quick_fix);
        let has_affix = !prefix.is_empty() || !suffix.is_empty();
        if has_affix {
            issues.push("Add prefix/suffix".to_string());
        }
        let fixed_name = if config.quick_fix.fix_long_names || exceeds_toggle || exceeds_path || exceeds_ntfs || has_affix {
            // Same length rules as before, now counted on the name *with* prefix/suffix.
            fit_affixed_filename(parent_dir, &prefix, &cleaned_stem, &suffix, ext, config.max_filename_chars)
        } else {
            join_stem_ext(&safe_filename_length(&cleaned_stem, ext, MAX_CHARS, 0), ext)
        };
        let fixed_chars = fixed_name.chars().count();
        if has_affix && config.max_filename_chars > 0 && fixed_chars >= config.max_filename_chars {
            issues.push(format!("Prefix/suffix too long for {} chars", config.max_filename_chars));
        } else if has_affix
            && !exceeds_toggle
            && prefix.chars().count() + cleaned_stem.chars().count() + suffix.chars().count() + ext.chars().count()
                != fixed_chars
        {
            issues.push("Trimmed to fit prefix/suffix".to_string());
        }

        if fixed_name != original && issues.is_empty() {
            issues.push("Needs safer characters".to_string());
        }

        let fixed_abs = abs_path(&parent_dir.join(&fixed_name));
        let fixed_full_path_len = fixed_abs.to_string_lossy().chars().count();
        let path_still_too_long = fixed_full_path_len >= WINDOWS_MAX_PATH;
        let fixed_len = fixed_name.chars().count();
        let has_problems = !issues.is_empty() || fixed_name != original;

        results.push(ScannedFileInspection {
            path: path.clone(),
            folder,
            original_name: original,
            fixed_name,
            issues,
            has_problems,
            has_cjk,
            detected_scripts,
            original_len: orig_chars,
            fixed_len,
            full_path_len,
            fixed_full_path_len,
            path_still_too_long,
        });
    }

    deduplicate_scanned_inspections(&mut results);
    for item in &mut results {
        let parent_dir = Path::new(&item.path)
            .parent()
            .unwrap_or_else(|| Path::new(""));
        item.fixed_len = item.fixed_name.chars().count();
        item.fixed_full_path_len = abs_path(&parent_dir.join(&item.fixed_name))
            .to_string_lossy()
            .chars()
            .count();
        item.path_still_too_long = item.fixed_full_path_len >= WINDOWS_MAX_PATH;
        item.has_problems = !item.issues.is_empty() || item.fixed_name != item.original_name;
    }

    results
}

fn deduplicate_scanned_inspections(items: &mut [ScannedFileInspection]) {
    let mut changing_sources_by_folder: HashMap<String, HashSet<String>> = HashMap::new();
    for item in items.iter() {
        if item.fixed_name != item.original_name {
            let dir = Path::new(&item.path)
                .parent()
                .unwrap_or_else(|| Path::new(""));
            changing_sources_by_folder
                .entry(folder_key(dir))
                .or_default()
                .insert(item.original_name.to_lowercase());
        }
    }

    let mut seen_by_folder: HashMap<String, HashSet<String>> = HashMap::new();
    for item in items.iter() {
        if item.fixed_name == item.original_name {
            let dir = Path::new(&item.path)
                .parent()
                .unwrap_or_else(|| Path::new(""));
            seen_by_folder
                .entry(folder_key(dir))
                .or_default()
                .insert(item.original_name.to_lowercase());
        }
    }

    // Group changing items by (folder, target name), in first-seen order.
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    let mut group_of: HashMap<(String, String), usize> = HashMap::new();
    let mut checked_dirs: HashSet<String> = HashSet::new();
    for (i, item) in items.iter().enumerate() {
        if item.fixed_name == item.original_name {
            continue;
        }
        let raw_dir = Path::new(&item.path)
            .parent()
            .unwrap_or_else(|| Path::new(""));
        let folder = folder_key(raw_dir);
        if !checked_dirs.contains(&folder) && !raw_dir.as_os_str().is_empty() && raw_dir.is_dir() {
            checked_dirs.insert(folder.clone());
            let seen = seen_by_folder.entry(folder.clone()).or_default();
            let moving = changing_sources_by_folder.get(&folder);
            if let Ok(entries) = fs::read_dir(raw_dir) {
                for entry in entries.flatten() {
                    let entry_cf = entry.file_name().to_string_lossy().to_lowercase();
                    if !moving.is_some_and(|set| set.contains(&entry_cf)) {
                        seen.insert(entry_cf);
                    }
                }
            }
        }
        let key = (folder.clone(), item.fixed_name.to_lowercase());
        let g = *group_of.entry(key).or_insert_with(|| {
            groups.push((folder, Vec::new()));
            groups.len() - 1
        });
        groups[g].1.push(i);
    }

    // Unique names keep their spot first, so numbering never steals one.
    let mut clashing = Vec::new();
    for (folder, idx) in groups {
        let seen = seen_by_folder.entry(folder.clone()).or_default();
        let name = items[idx[0]].fixed_name.to_lowercase();
        if idx.len() == 1 && !seen.contains(&name) {
            seen.insert(name);
        } else {
            clashing.push((folder, idx));
        }
    }

    // Clashing names become `_1`, `_2`, … in original-name order.
    for (folder, mut idx) in clashing {
        let seen = seen_by_folder.entry(folder).or_default();
        idx.sort_by(|&a, &b| natural_cmp(&items[a].original_name, &items[b].original_name));
        let mut n = 1usize;
        for i in idx {
            let name = items[i].fixed_name.clone();
            let (stem, ext) = split_ext(&name);
            let candidate = loop {
                let tag = format!("_{n}{ext}");
                n += 1;
                let c = format!("{}{}", safe_filename_length(stem, &tag, MAX_CHARS, 0), tag);
                if !seen.contains(&c.to_lowercase()) {
                    break c;
                }
            };
            seen.insert(candidate.to_lowercase());
            items[i].fixed_name = candidate;
        }
    }
}

/// Case-insensitive natural order, so `ep2` sorts before `ep10`.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Chunk {
        Num(usize, String),
        Text(String),
    }
    fn key(s: &str) -> Vec<Chunk> {
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| Regex::new(r"[0-9]+|[^0-9]+").expect("valid chunk regex"));
        re.find_iter(s)
            .map(|m| {
                let t = m.as_str();
                if t.as_bytes()[0].is_ascii_digit() {
                    let d = t.trim_start_matches('0');
                    Chunk::Num(d.len(), d.to_string())
                } else {
                    Chunk::Text(t.to_lowercase())
                }
            })
            .collect()
    }
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}

fn folder_key(dir: &Path) -> String {
    norm_path(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name the scan would suggest for a bare filename.
    fn fix(name: &str, config: &AppConfig) -> String {
        inspect_files(&[name.to_string()], config).remove(0).fixed_name
    }
    use crate::rename_engine::{apply_renames, RenameStatus};
    use std::path::PathBuf;
    use tempfile::tempdir;

    #[test]
    fn split_ext_splits_only_real_extensions() {
        assert_eq!(split_ext("file.mp4"), ("file", ".mp4"));
        assert_eq!(split_ext(".hidden"), (".hidden", ""));
        assert_eq!(split_ext(".hidden.txt"), (".hidden", ".txt"));
        assert_eq!(split_ext("..dots"), ("..dots", ""));
        assert_eq!(split_ext("file."), ("file", "."));
        assert_eq!(split_ext("a.b.cbz"), ("a.b", ".cbz"));
        assert_eq!(split_ext("Vol.1 作品"), ("Vol.1 作品", ""));
        assert_eq!(split_ext("作品.第2巻"), ("作品.第2巻", ""));
    }

    #[test]
    fn detects_long_trailing_unreadable_fullwidth_and_reserved() {
        let cfg = AppConfig {
            max_filename_chars: 20,
            ..Default::default()
        };
        let long_name = format!("{}.cbz", "a".repeat(240));
        assert!(filename_problems(&long_name, &QuickFixConfig::default())
            .contains(&"Long filename".to_string()));
        assert_eq!(
            fix(&long_name, &cfg),
            format!("{}.cbz", "a".repeat(15)) // whole name stays under 20
        );

        let default_cfg = AppConfig::default();
        assert!(filename_problems("name .mp4", &QuickFixConfig::default())
            .contains(&"Trailing space or dot".to_string()));
        assert_eq!(fix("name .mp4", &default_cfg), "name.mp4");

        let bad_name = "bad\u{200b}\u{e000}🔥name.cbz";
        let probs = filename_problems(bad_name, &QuickFixConfig::default());
        assert!(probs.contains(&"Control/format/private-use character".to_string()));
        assert!(probs.contains(&"Emoji or pictograph".to_string()));
        assert_eq!(fix(bad_name, &default_cfg), "badname.cbz");

        let fw_name = "ｔｉｔｌｅ  name.cbr";
        let fw_probs = filename_problems(fw_name, &QuickFixConfig::default());
        assert!(fw_probs.contains(&"Compatibility/full-width character".to_string()));
        assert!(fw_probs.contains(&"Repeated spaces".to_string()));
        assert_eq!(fix(fw_name, &default_cfg), "title name.cbr");

        assert!(filename_problems("CON.mp4", &QuickFixConfig::default())
            .contains(&"Reserved Windows name".to_string()));
        assert!(filename_problems("CON.backup.mp4", &QuickFixConfig::default())
            .contains(&"Reserved Windows name".to_string()));
        assert_eq!(fix("CON.mp4", &default_cfg), "CON_.mp4");
    }

    #[test]
    fn trailing_tag_removal_and_disabled_options_and_byte_preservation() {
        let disabled = AppConfig::default();
        let mut enabled = AppConfig::default();
        enabled.quick_fix.remove_trailing_tags = true;

        assert_eq!(
            fix("comic (AI Generated).cbz", &disabled),
            "comic (AI Generated).cbz"
        );
        assert!(!filename_problems("comic [Digital].cbz", &disabled.quick_fix)
            .contains(&"Trailing metadata tag".to_string()));
        assert_eq!(
            fix("comic (AI Generated).cbz", &enabled),
            "comic.cbz"
        );
        assert_eq!(
            fix("comic [Digital].cbz", &enabled),
            "comic.cbz"
        );
        assert_eq!(
            fix("comic (English).cbz", &enabled),
            "comic.cbz"
        );
        assert_eq!(
            fix("comic [MTL).cbz", &enabled),
            "comic.cbz"
        );
        assert!(filename_problems("comic [Digital].cbz", &enabled.quick_fix)
            .contains(&"Trailing metadata tag".to_string()));

        // Leading/foreign symbol fixes are opt-in.
        let plain = AppConfig::default();
        assert_eq!(fix("#【A】x・y.mp4", &plain), "#【A】x・y.mp4");
        let mut sym = AppConfig::default();
        sym.quick_fix.fix_leading_symbols = true;
        sym.quick_fix.fix_foreign_symbols = true;
        assert_eq!(fix("#【A】x・y.mp4", &sym), "A x y.mp4");
        assert_eq!(fix("[SSIS-1] t.mp4", &sym), "SSIS-1 t.mp4");
        let probs = filename_problems("#【A】x.mp4", &sym.quick_fix);
        assert!(probs.contains(&"Leading symbol".to_string()));
        assert!(probs.contains(&"Foreign symbol".to_string()));

        // Advert phrases are removed by default.
        let ads = AppConfig::default();
        assert_eq!(
            fix("Movie Exclusive Sale Limited Quantity 50% OFF.mp4", &ads),
            "Movie.mp4"
        );
        assert!(filename_problems("Movie Exclusive Sale Limited Quantity 99% OFF.mp4", &ads.quick_fix)
            .contains(&"Advertising phrase".to_string()));

        let mut no_spaces = AppConfig::default();
        no_spaces.quick_fix.fix_repeated_spaces = false;
        assert!(!inspect_files(&["bad  name.cbz".to_string()], &no_spaces)[0].has_problems);

        let mut no_res = AppConfig::default();
        no_res.quick_fix.fix_reserved_names = false;
        assert_eq!(fix("CON.mp4", &no_res), "CON.mp4");

        let mut no_trail = AppConfig::default();
        no_trail.quick_fix.fix_trailing_dots_spaces = false;
        // Dots are kept with the option off, but never a space before the extension.
        assert_eq!(fix("hello. .mp4", &no_trail), "hello..mp4");
        assert_eq!(fix("hello .mp4", &no_trail), "hello.mp4");

        let trim_cfg = AppConfig {
            max_filename_chars: 15,
            ..Default::default()
        };
        assert_eq!(
            fix("Some Title Here Ch.1-6.cbz", &trim_cfg),
            "Some Title.cbz"
        );

        let dir = tempdir().unwrap();
        let original = dir.path().join("bad  name.cbz");
        let bytes = b"PK\x03\x04fake comic archive bytes";
        fs::write(&original, bytes).unwrap();
        let issue = inspect_files(
            &[original.to_string_lossy().into_owned()],
            &AppConfig::default(),
        )
        .remove(0);
        let res = apply_renames(&[(
            PathBuf::from(&issue.path),
            dir.path().join(&issue.fixed_name),
        )]);
        assert_eq!(res[0].status, RenameStatus::Renamed);
        assert_eq!(fs::read(dir.path().join("bad name.cbz")).unwrap(), bytes);
    }

    #[test]
    fn manual_filename_validation_and_length_state() {
        assert_eq!(filename_length_state("short.mp4"), "normal");
        assert_eq!(
            filename_length_state(&format!("{}.mp4", "a".repeat(197))),
            "near_limit"
        );
        assert_eq!(
            filename_length_state(&format!("{}.mp4", "a".repeat(252))),
            "exceeds_limit"
        );

        assert!(validate_manual_filename("Clean Title (2024).mp4").is_ok());
        assert!(validate_manual_filename("   ").is_err());
        assert!(validate_manual_filename(".").is_err());
        assert!(validate_manual_filename("..").is_err());
        assert!(validate_manual_filename("dir/name.mp4").is_err());
        assert!(validate_manual_filename("bad:name.mp4").is_err());
        assert!(validate_manual_filename("bad\u{200b}name.mp4").is_err());
        assert!(validate_manual_filename("trailing .mp4").is_ok());
        assert!(validate_manual_filename("trailing.mp4 ").is_err());
        assert!(validate_manual_filename("trailing.mp4.").is_err());
        assert!(validate_manual_filename("CON.mp4").is_err());
        assert!(validate_manual_filename(" .mp4").is_err());
        assert!(validate_manual_filename(&format!("{}.mp4", "あ".repeat(90))).is_err());
    }

    #[test]
    fn inspect_files_numbers_clashes_by_original_name() {
        assert_eq!(natural_cmp("ep2", "EP10"), std::cmp::Ordering::Less);

        let dir = tempdir().unwrap();
        let later = dir.path().join("Show😀.mp4");
        let first = dir.path().join("Show🔥.mp4");
        fs::write(&later, "a").unwrap();
        fs::write(&first, "b").unwrap();
        let inspected = inspect_files(
            &[
                later.to_string_lossy().into_owned(),
                first.to_string_lossy().into_owned(),
            ],
            &AppConfig::default(),
        );
        assert_eq!(inspected[0].fixed_name, "Show_2.mp4");
        assert_eq!(inspected[1].fixed_name, "Show_1.mp4");
    }

    #[test]
    fn inspect_files_detects_cjk_length_toggle_and_deep_paths() {
        let dir = tempdir().unwrap();
        let deep = dir.path().join("a".repeat(120)).join("b".repeat(80));
        fs::create_dir_all(&deep).unwrap();
        let deep_file = deep.join("The Mysterious Adventure of the Lost World Vol. 1.mp4");
        let ko_file = dir.path().join("한국어 제목 🔥.mkv");
        let clean_file = dir.path().join("Clean_Name.mp4");
        fs::write(&deep_file, "x").unwrap();
        fs::write(&ko_file, "y").unwrap();
        fs::write(&clean_file, "z").unwrap();

        let cfg = AppConfig {
            max_filename_chars: 100,
            ..Default::default()
        };
        let inspected = inspect_files(
            &[
                deep_file.to_string_lossy().into_owned(),
                ko_file.to_string_lossy().into_owned(),
                clean_file.to_string_lossy().into_owned(),
            ],
            &cfg,
        );

        assert!(inspected[0].has_problems);
        assert!(inspected[0].fixed_full_path_len < WINDOWS_MAX_PATH);
        assert!(inspected[0].fixed_len < 100);

        assert!(inspected[1].has_problems);
        assert!(inspected[1].has_cjk);
        assert_eq!(inspected[1].detected_scripts, vec!["Korean"]);
        assert_eq!(inspected[1].fixed_name, "한국어 제목.mkv");

        assert!(!inspected[2].has_problems);
        assert!(!inspected[2].has_cjk);
    }

    #[test]
    fn custom_word_removal_and_prefix_suffix_respect_length_limit() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir_all(&sub).unwrap();
        let short = dir.path().join("[SAMPLE] Night Drive sample.mp4");
        let long = dir.path().join(format!("{}.mp4", "x".repeat(40)));
        let done = dir.path().join("Taxi_Done.mp4");
        for f in [&short, &long, &done] {
            fs::write(f, "x").unwrap();
        }
        let mut cfg = AppConfig {
            max_filename_chars: 30,
            ..Default::default()
        };
        cfg.quick_fix.remove_words = vec!["[sample]".into(), "Sample".into()];
        cfg.quick_fix.add_prefix = "Taxi:_".into(); // illegal ':' is dropped
        let paths: Vec<String> = [&short, &long, &done, &sub]
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let got = inspect_files(&paths, &cfg);

        // Words removed case-insensitively, gaps tidied, prefix added.
        assert_eq!(got[0].fixed_name, "Taxi_Night Drive.mp4");
        assert!(got[0].issues.contains(&"Custom word".to_string()));
        // Prefix kept whole; the core is trimmed so the total stays under the limit.
        assert!(got[1].fixed_name.starts_with("Taxi_xxx"));
        assert!(got[1].fixed_len < 30, "{}", got[1].fixed_name);
        // Already prefixed (any case) and folders are left alone.
        assert_eq!(got[2].fixed_name, "Taxi_Done.mp4");
        assert_eq!(got[3].fixed_name, "sub");

        // Suffix and translated path go through the same rules.
        cfg.quick_fix.add_prefix.clear();
        cfg.quick_fix.add_suffix = "_END".into();
        let safe = apply_post_translation_safety(&long, &"y".repeat(60), &cfg).unwrap();
        assert!(safe.safe_name.ends_with("_END.mp4"));
        assert!(safe.safe_name.chars().count() < 30, "{}", safe.safe_name);

        // Removing everything keeps the original instead of an empty name.
        assert_eq!(remove_custom_words("Sample", &["sample".into()]), "Sample");
    }

    #[test]
    fn story_parts_numbered_with_folder_context() {
        let two = tempdir().unwrap();
        let three = tempdir().unwrap();
        for name in ["物語 前編.mp4", "物語 後編.mp4"] {
            fs::write(two.path().join(name), "x").unwrap();
        }
        for name in ["物語 前編.mp4", "物語 中編.mp4", "物語 後編.mp4"] {
            fs::write(three.path().join(name), "x").unwrap();
        }
        let cfg = AppConfig::default();
        let last_of_two = two.path().join("物語 後編.mp4");
        let last_of_three = three.path().join("物語 後編.mp4");
        // Translation keeps the marker, then it becomes the part number.
        let safe = apply_post_translation_safety(&last_of_two, "Story 後編", &cfg).unwrap();
        assert_eq!(safe.safe_name, "Story_2.mp4");
        let safe = apply_post_translation_safety(&last_of_three, "Story 後編", &cfg).unwrap();
        assert_eq!(safe.safe_name, "Story_3.mp4");
        // The scan suggests the same numbering.
        let scanned = inspect_files(&[last_of_three.to_string_lossy().into_owned()], &cfg);
        assert_eq!(scanned[0].fixed_name, "物語_3.mp4");
        assert!(scanned[0].issues.contains(&"Story part → number".to_string()));
    }

    #[test]
    fn post_translation_safety_cleans_symbols_and_respects_path_limit() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("원본.mp4");
        let cfg = AppConfig {
            max_filename_chars: 40,
            ..Default::default()
        };
        let safe = apply_post_translation_safety(
            &file,
            "The Legend: of the Crystal Castle of Shadows?",
            &cfg,
        )
        .unwrap();
        assert!(!safe.safe_name.contains(':'));
        assert!(!safe.safe_name.contains('?'));
        assert!(safe.safe_name.chars().count() < 40);
        assert!(safe.full_path_len < WINDOWS_MAX_PATH);
    }
}
