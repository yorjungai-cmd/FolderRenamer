use std::sync::OnceLock;

use regex::Regex;
use unicode_general_category::{get_general_category, GeneralCategory};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use crate::config::SanitizationConfig;

fn illegal_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"[\\/:*?"<>|]"#).expect("valid illegal chars regex"))
}

fn reserved_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?i)(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)")
            .expect("valid reserved name regex")
    })
}

fn whitespace_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").expect("valid whitespace regex"))
}

pub fn is_reserved_windows_name(stem: &str) -> bool {
    let trimmed = stem.trim_matches(|c| c == ' ' || c == '.');
    reserved_re().is_match(trimmed)
}

pub fn protect_reserved_windows_name(stem: &str) -> String {
    if !is_reserved_windows_name(stem) {
        return stem.to_string();
    }
    if let Some((head, rest)) = stem.split_once('.') {
        format!("{head}_.{rest}")
    } else {
        format!("{stem}_")
    }
}

pub fn is_unreadable_char(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::Surrogate
            | GeneralCategory::PrivateUse
    )
}

pub fn is_emoji_grapheme(grapheme: &str) -> bool {
    if grapheme.is_empty() || grapheme.is_ascii() {
        return false;
    }
    if emojis::get(grapheme).is_some() {
        return true;
    }
    if let Some(stripped) = grapheme.strip_suffix('\u{FE0F}') {
        if !stripped.is_empty() && !stripped.is_ascii() && emojis::get(stripped).is_some() {
            return true;
        }
    }
    false
}

pub fn has_emoji(text: &str) -> bool {
    text.graphemes(true).any(is_emoji_grapheme)
}

pub fn replace_emoji(text: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for g in text.graphemes(true) {
        if is_emoji_grapheme(g) {
            out.push_str(replacement);
        } else {
            out.push_str(g);
        }
    }
    out
}

/// Remove combining diacritical marks (`U+0300..=U+036F`) at string start or right after whitespace.
/// Mirrors `(?:^|(?<=\s))[\u0300-\u036f]+` without regex lookbehind while preserving accented letters & Thai.
fn strip_stray_latin_marks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at_boundary = true;
    for ch in text.chars() {
        if at_boundary && ('\u{0300}'..='\u{036F}').contains(&ch) {
            continue;
        }
        out.push(ch);
        at_boundary = ch.is_whitespace();
    }
    out
}

pub fn sanitize(text: &str, cfg: &SanitizationConfig, protect_reserved: bool) -> String {
    let mut s = if cfg.normalize_fullwidth {
        text.nfkc().collect::<String>()
    } else {
        text.to_string()
    };

    if cfg.remove_emoji {
        s = replace_emoji(&s, &cfg.replacement_char);
    }
    if cfg.remove_emoji || cfg.remove_control_chars {
        s = strip_stray_latin_marks(&s);
    }
    if cfg.remove_illegal {
        s = illegal_re()
            .replace_all(&s, cfg.replacement_char.as_str())
            .into_owned();
    }
    if cfg.remove_control_chars {
        s = s.chars().filter(|&c| !is_unreadable_char(c)).collect();
    }
    if cfg.collapse_spaces {
        s = whitespace_re().replace_all(&s, " ").into_owned();
    }
    if cfg.strip_dots_spaces {
        s = s
            .trim_matches(|c| matches!(c, ' ' | '.' | '\t' | '\r' | '\n'))
            .to_string();
    }
    if protect_reserved && cfg.remove_illegal && is_reserved_windows_name(&s) {
        s = protect_reserved_windows_name(&s);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_default() -> SanitizationConfig {
        SanitizationConfig::default()
    }

    #[test]
    fn remove_and_replace_illegal_chars() {
        let cfg = SanitizationConfig {
            remove_illegal: true,
            replacement_char: String::new(),
            ..cfg_default()
        };
        assert_eq!(sanitize("file:name*here", &cfg, true), "filenamehere");

        let cfg2 = SanitizationConfig {
            remove_illegal: true,
            replacement_char: "_".to_string(),
            ..cfg_default()
        };
        assert_eq!(sanitize("file:name", &cfg2, true), "file_name");
    }

    #[test]
    fn remove_emoji_keeps_ascii_and_text() {
        let cfg = cfg_default();
        let result = sanitize("title 🔥 hot", &cfg, true);
        assert!(!result.contains('🔥'));
        assert!(result.contains("title"));
        assert_eq!(sanitize("SSIS-123 #1", &cfg, true), "SSIS-123 #1");
    }

    #[test]
    fn strip_dots_and_spaces() {
        let cfg = cfg_default();
        assert_eq!(sanitize("filename.", &cfg, true), "filename");
        assert_eq!(sanitize(".hidden_file", &cfg, true), "hidden_file");
        assert_eq!(sanitize("  filename  ", &cfg, true), "filename");
    }

    #[test]
    fn normalize_fullwidth_collapse_spaces_and_control_chars() {
        let cfg = cfg_default();
        assert_eq!(sanitize("ａｂｃ１２３", &cfg, true), "abc123");

        let cfg_collapse = SanitizationConfig {
            collapse_spaces: true,
            ..cfg_default()
        };
        assert_eq!(sanitize("a  b   c", &cfg_collapse, true), "a b c");

        let cfg_ctrl = SanitizationConfig {
            remove_control_chars: true,
            ..cfg_default()
        };
        assert_eq!(sanitize("file\x00name\x01", &cfg_ctrl, true), "filename");

        // Off by default
        assert_eq!(sanitize("a  b", &cfg, true), "a  b");
    }

    #[test]
    fn unreadable_chars_removed_without_damaging_thai() {
        let cfg = SanitizationConfig {
            remove_control_chars: true,
            ..cfg_default()
        };
        assert_eq!(
            sanitize("ฮายาเสะ\u{200b} ยูกะ\u{e000}", &cfg, true),
            "ฮายาเสะ ยูกะ"
        );
    }

    #[test]
    fn stray_latin_marks_removed_and_accents_kept() {
        let cfg = SanitizationConfig {
            collapse_spaces: true,
            ..cfg_default()
        };
        assert_eq!(
            sanitize("Title \u{030b} café ฮายาเสะ", &cfg, true),
            "Title café ฮายาเสะ"
        );
    }

    #[test]
    fn reserved_names_and_mixed_trailing_dots_spaces() {
        let cfg = cfg_default();
        assert_eq!(sanitize("CON", &cfg, true), "CON_");
        assert_eq!(sanitize("con.backup", &cfg, true), "con_.backup");
        assert_eq!(sanitize("title. . ", &cfg, true), "title");
    }
}
