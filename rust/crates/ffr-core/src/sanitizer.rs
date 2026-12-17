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

/// Shop/advert banners glued into names. Each entry is one phrase; words may be joined by
/// spaces, `_`, `.` or `-`. Add new ad phrases here.
const AD_PHRASES: &[&str] = &[
    // "Exclusive Sale Limited Quantity 50% OFF" with any short discount token ("70%",
    // "$10", "５０％") before OFF, or no discount at all.
    r"Exclusive{S}Sale{S}Limited{S}Quantity(?:(?:{S}?[^\s\[\](){}【】「」]{1,12}?){1,3}?{S}?OFF)?",
    // "Half price for first-time users only", "Half price".
    r"Half{S}price(?:{S}for{S}(?:the{S})?first{S}?time{S}(?:users?|buyers?|customers?)(?:{S}only)?)?",
];

fn ad_phrase_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let body = AD_PHRASES.join("|").replace("{S}", r"(?:[\s_.\-]+)");
        // Word-ish edges that still match when glued with `_` ("Pack_Half_price_x").
        let pattern = format!(
            r"(?i)[\[(【「]?[ _.\-]*(?:^|\b|_)(?:{body})(?:$|\b|_)[ _.\-]*[\])】」]?"
        );
        Regex::new(&pattern).expect("valid ad phrase regex")
    })
}

pub fn has_ad_phrase(text: &str) -> bool {
    ad_phrase_re().is_match(text)
}

/// Remove advert phrases and tidy the separators they leave behind; never empties the text.
pub fn strip_ad_phrases(text: &str) -> String {
    if !has_ad_phrase(text) {
        return text.to_string();
    }
    let removed = ad_phrase_re().replace_all(text, " ");
    let tidy = whitespace_re().replace_all(&removed, " ");
    let out = tidy.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '|' | '~' | '+' | ','));
    if out.is_empty() {
        text.to_string()
    } else {
        out.to_string()
    }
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

/// Non-ASCII punctuation/symbol (・ 】 ⦅ ⦆ 「 」 ★ …); letters/digits of any script are kept.
pub fn is_foreign_symbol(ch: char) -> bool {
    use GeneralCategory::*;
    !ch.is_ascii()
        && matches!(
            get_general_category(ch),
            ConnectorPunctuation
                | DashPunctuation
                | OpenPunctuation
                | ClosePunctuation
                | InitialPunctuation
                | FinalPunctuation
                | OtherPunctuation
                | MathSymbol
                | CurrencySymbol
                | ModifierSymbol
                | OtherSymbol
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

    if cfg.remove_ad_phrases {
        s = strip_ad_phrases(&s);
    }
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
    if cfg.remove_foreign_symbols && s.chars().any(is_foreign_symbol) {
        // Symbol → space so "A・B" stays "A B", then tidy the gaps we made.
        let spaced: String = s
            .chars()
            .map(|c| if is_foreign_symbol(c) { ' ' } else { c })
            .collect();
        s = whitespace_re().replace_all(spaced.trim(), " ").into_owned();
    }
    if cfg.collapse_spaces {
        s = whitespace_re().replace_all(&s, " ").into_owned();
    }
    if cfg.strip_dots_spaces {
        s = s
            .trim_matches(|c| matches!(c, ' ' | '.' | '\t' | '\r' | '\n'))
            .to_string();
    }
    if cfg.strip_leading_symbols {
        // Strip leading symbols/spaces (. , # @ $ [ …); never empty the stem.
        let t = s.trim_start_matches(|c: char| !c.is_alphanumeric());
        if !t.is_empty() {
            let dropped_bracket = s[..s.len() - t.len()].contains('[');
            let mut out = t.to_string();
            // "[SSIS-123] title" → "SSIS-123 title": drop the matching `]`, keep the content.
            if dropped_bracket {
                if let Some(i) = out.find(']') {
                    out.remove(i);
                    if out[i..].chars().next().is_some_and(|c| !c.is_whitespace()) {
                        out.insert(i, ' ');
                    }
                }
            }
            s = out.trim_end().to_string();
        }
    }
    // Removals leave gaps ("A 🔥 B" → "A  B"): squeeze them even when collapse_spaces is off.
    if s != text {
        while s.contains("  ") {
            s = s.replace("  ", " ");
        }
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
    fn removals_never_leave_double_spaces() {
        let cfg = cfg_default();
        assert!(!cfg.collapse_spaces, "even with the collapse option off");
        assert_eq!(sanitize("A 🔥 B", &cfg, true), "A B");
        assert_eq!(sanitize("A : B", &cfg, true), "A B");
        assert_eq!(sanitize("Clean  name", &cfg, true), "Clean  name", "untouched names keep their spaces");
    }

    #[test]
    fn remove_ad_phrases_any_discount() {
        let cfg = cfg_default();
        assert!(cfg.remove_ad_phrases, "on by default");
        assert_eq!(
            sanitize("Title Exclusive Sale Limited Quantity 50% OFF", &cfg, true),
            "Title"
        );
        assert_eq!(
            sanitize("Exclusive Sale Limited Quantity 70%OFF - My Video", &cfg, true),
            "My Video"
        );
        assert_eq!(
            sanitize("A [Exclusive Sale Limited Quantity $10 OFF] B", &cfg, true),
            "A B"
        );
        assert_eq!(
            sanitize("【exclusive sale limited quantity ５０％ ＯＦＦ】田中", &cfg, true),
            "田中"
        );
        assert_eq!(
            sanitize("Pack Exclusive_Sale_Limited_Quantity_30_percent_OFF (Digital)", &cfg, true),
            "Pack (Digital)"
        );
        assert_eq!(sanitize("X Exclusive Sale Limited Quantity", &cfg, true), "X");
        assert_eq!(
            sanitize("Comic Vol 2 Half price for first-time users only", &cfg, true),
            "Comic Vol 2"
        );
        assert_eq!(sanitize("(Half Price) Comic", &cfg, true), "Comic");
        assert_eq!(sanitize("Book_Half-price_for_first_time_users", &cfg, true), "Book");
        assert_eq!(sanitize("Halfprice Pricey", &cfg, true), "Halfprice Pricey");
        // Unrelated words and the phrase alone are left alone.
        assert_eq!(sanitize("Exclusive Interview 50% OFF", &cfg, true), "Exclusive Interview 50% OFF");
        assert_eq!(
            sanitize("Exclusive Sale Limited Quantity 50% OFF", &cfg, true),
            "Exclusive Sale Limited Quantity 50% OFF"
        );
        let off = SanitizationConfig {
            remove_ad_phrases: false,
            ..cfg_default()
        };
        assert_eq!(
            sanitize("T Exclusive Sale Limited Quantity 50% OFF", &off, true),
            "T Exclusive Sale Limited Quantity 50% OFF"
        );
    }

    #[test]
    fn strip_leading_symbols_and_brackets() {
        let cfg = SanitizationConfig {
            strip_leading_symbols: true,
            ..cfg_default()
        };
        assert_eq!(sanitize("..#@$ title", &cfg, true), "title");
        assert_eq!(sanitize(", 田中", &cfg, true), "田中");
        assert_eq!(sanitize("#[SSIS-123] x", &cfg, true), "SSIS-123 x");
        assert_eq!(sanitize("[SSIS-123]x [tag]", &cfg, true), "SSIS-123 x [tag]");
        assert_eq!(sanitize("[abc]", &cfg, true), "abc");
        assert_eq!(sanitize("123 #x", &cfg, true), "123 #x");
        assert_eq!(sanitize("###", &cfg, true), "###");
        // Off by default
        assert_eq!(sanitize("#title", &cfg_default(), true), "#title");
    }

    #[test]
    fn remove_foreign_symbols_keeps_letters_and_ascii() {
        let cfg = SanitizationConfig {
            remove_foreign_symbols: true,
            ..cfg_default()
        };
        assert_eq!(sanitize("【SSIS-123】田中・美久", &cfg, true), "SSIS-123 田中 美久");
        assert_eq!(sanitize("⦅title⦆ [x] #1", &cfg, true), "title [x] #1");
        assert_eq!(sanitize("スーパー々", &cfg, true), "スーパー々");
        assert_eq!(sanitize("ฮายาเสะ・ยูกะ", &cfg, true), "ฮายาเสะ ยูกะ");
        // Off by default
        assert_eq!(sanitize("A・B", &cfg_default(), true), "A・B");
    }

    #[test]
    fn reserved_names_and_mixed_trailing_dots_spaces() {
        let cfg = cfg_default();
        assert_eq!(sanitize("CON", &cfg, true), "CON_");
        assert_eq!(sanitize("con.backup", &cfg, true), "con_.backup");
        assert_eq!(sanitize("title. . ", &cfg, true), "title");
    }
}
