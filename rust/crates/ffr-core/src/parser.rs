use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SegmentKind {
    Preserved,
    Japanese,
    Latin,
    Space,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub text: String,
    pub kind: SegmentKind,
}

/// Japanese, Chinese, and Korean script ranges (excludes fullwidth ASCII and standalone punctuation).
const CJK_RANGES: &[(u32, u32)] = &[
    (0x1100, 0x11FF),   // Hangul Jamo
    (0x3040, 0x309F),   // Hiragana
    (0x30A0, 0x30FF),   // Katakana
    (0x3130, 0x318F),   // Hangul Compatibility Jamo
    (0x31F0, 0x31FF),   // Katakana Phonetic Extensions
    (0x3400, 0x4DBF),   // CJK Unified Ideographs Extension A
    (0x4E00, 0x9FFF),   // CJK Unified Ideographs (Chinese & Kanji)
    (0xA960, 0xA97F),   // Hangul Jamo Extended-A
    (0xAC00, 0xD7AF),   // Hangul Syllables
    (0xD7B0, 0xD7FF),   // Hangul Jamo Extended-B
    (0xF900, 0xFAFF),   // CJK Compatibility Ideographs
    (0xFF65, 0xFF9F),   // Halfwidth Katakana
    (0x20000, 0x2A6DF), // CJK Unified Ideographs Extension B
];

const JP_INLINE_PUNCT: &str = "〜～・ー！？。、・「」『』【】（）〔〕《》〈〉…‥!?,~-%";

fn is_kana(cp: u32) -> bool {
    (0x3040..=0x309F).contains(&cp)
        || (0x30A0..=0x30FF).contains(&cp)
        || (0x31F0..=0x31FF).contains(&cp)
        || (0xFF65..=0xFF9F).contains(&cp)
}

fn is_hangul(cp: u32) -> bool {
    (0x1100..=0x11FF).contains(&cp)
        || (0x3130..=0x318F).contains(&cp)
        || (0xA960..=0xA97F).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
        || (0xD7B0..=0xD7FF).contains(&cp)
}

fn is_han(cp: u32) -> bool {
    (0x3400..=0x4DBF).contains(&cp)
        || (0x4E00..=0x9FFF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0x20000..=0x2A6DF).contains(&cp)
}

/// Detect which CJK scripts appear in `text`: `"Japanese"`, `"Korean"`, and/or `"Chinese"`.
pub fn detect_cjk_scripts(text: &str) -> Vec<&'static str> {
    let mut has_kana = false;
    let mut has_hangul = false;
    let mut has_han = false;
    for ch in text.chars() {
        let cp = ch as u32;
        if is_kana(cp) {
            has_kana = true;
        } else if is_hangul(cp) {
            has_hangul = true;
        } else if is_han(cp) {
            has_han = true;
        }
    }
    let mut scripts = Vec::new();
    if has_kana {
        scripts.push("Japanese");
    }
    if has_hangul {
        scripts.push("Korean");
    }
    if has_han && !has_kana {
        scripts.push("Chinese");
    }
    scripts
}

fn preserved_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"前編|中編|後編|\[[A-Za-z0-9][A-Za-z0-9\-_. ]*\]|\b[A-Z]{2,6}-\d{2,5}\b|\((?:19|20)\d{2}\)|\b(?:4K|8K|1080p|720p|480p|FHD|UHD|HD|SDR|HDR10?)\b|\b(?:19|20)\d{2}\b|\b\d{4,}\b",
        )
        .expect("valid preserved filename regex")
    })
}

/// Story-part markers 前編 / 中編 / 後編 (and romaji Zenpen / Chūhen / Kōhen, Kouhen …) with the
/// separators and brackets around them. Groups: 1 = first, 2 = middle, 3 = last part.
fn story_part_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)[\s_\-・]*[【\[(（「『]?\s*(?:(前編|\bzenpen\b)|(中編|\bch[uū]u?hen\b)|(後編|\bk[oō][uo]?hen\b))\s*[】\])）」』]?",
        )
        .expect("valid story part regex")
    })
}

pub fn has_story_part(text: &str) -> bool {
    story_part_re().is_match(text)
}

/// True when `name` carries a middle-part marker (中編 / Chūhen), i.e. the story has 3 parts.
pub fn mentions_middle_part(name: &str) -> bool {
    story_part_re().captures_iter(name).any(|c| c.get(2).is_some())
}

/// Turn story-part markers into `_1` / `_2` / `_3`. 後編 is part 3 when the story also has a
/// 中編 (`has_middle`), else part 2. A marker at the very start moves to the end.
pub fn number_story_parts(stem: &str, has_middle: bool) -> String {
    if !has_story_part(stem) {
        return stem.to_string();
    }
    let mut leading = None;
    let out = story_part_re().replace_all(stem, |c: &regex::Captures| {
        let n = if c.get(1).is_some() {
            1
        } else if c.get(2).is_some() || !has_middle {
            2
        } else {
            3
        };
        let m = c.get(0).expect("whole match");
        if m.start() == 0 {
            leading = Some(n);
            return String::new();
        }
        // Keep text that follows apart from the number ("Title_1 [1080p]").
        let needs_space = stem[m.end()..]
            .chars()
            .next()
            .is_some_and(|ch| !ch.is_whitespace() && !matches!(ch, '_' | '.' | '-'));
        format!("_{n}{}", if needs_space { " " } else { "" })
    });
    let out = out.trim();
    match leading {
        _ if out.is_empty() => stem.to_string(), // the marker is the whole name: leave it
        Some(n) => format!("{out}_{n}"),
        None => out.to_string(),
    }
}

pub fn is_cjk(ch: char) -> bool {
    let cp = ch as u32;
    CJK_RANGES.iter().any(|&(lo, hi)| lo <= cp && cp <= hi)
}

fn is_jp_connector(ch: char) -> bool {
    ch.is_ascii_digit() || ('\u{FF10}'..='\u{FF19}').contains(&ch) || JP_INLINE_PUNCT.contains(ch)
}

pub fn has_cjk(text: &str) -> bool {
    text.chars().any(is_cjk)
}

pub fn has_japanese(text: &str) -> bool {
    has_cjk(text)
}

pub fn parse_filename(stem: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut pos = 0;
    for m in preserved_re().find_iter(stem) {
        if m.start() > pos {
            segments.extend(classify_free(&stem[pos..m.start()]));
        }
        segments.push(Segment {
            text: m.as_str().to_string(),
            kind: SegmentKind::Preserved,
        });
        pos = m.end();
    }
    if pos < stem.len() {
        segments.extend(classify_free(&stem[pos..]));
    }
    segments
}

/// Classify free text into space, japanese, and latin segments.
/// Keeps digits and Japanese punctuation attached to Japanese phrases (e.g. '第1話',
/// '彼女と3日間過ごした！') while keeping trailing digits and ASCII delimiters separate.
fn classify_free(text: &str) -> Vec<Segment> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut result = Vec::new();
    let mut buf = String::new();
    let mut kind: Option<SegmentKind> = None;

    let flush = |buf: &mut String, kind: &mut Option<SegmentKind>, out: &mut Vec<Segment>| {
        if !buf.is_empty() {
            out.push(Segment {
                text: std::mem::take(buf),
                kind: kind.unwrap_or(SegmentKind::Latin),
            });
            *kind = None;
        }
    };

    let mut i = 0;
    while i < n {
        let ch = chars[i];
        if ch == ' ' || ch == '\u{3000}' {
            flush(&mut buf, &mut kind, &mut result);
            result.push(Segment {
                text: " ".to_string(),
                kind: SegmentKind::Space,
            });
            i += 1;
        } else if is_cjk(ch) {
            if kind == Some(SegmentKind::Japanese) {
                buf.push(ch);
            } else {
                flush(&mut buf, &mut kind, &mut result);
                buf.push(ch);
                kind = Some(SegmentKind::Japanese);
            }
            i += 1;
        } else if kind == Some(SegmentKind::Japanese) && is_jp_connector(ch) {
            let mut j = i;
            let mut has_digit = false;
            while j < n && is_jp_connector(chars[j]) {
                if chars[j].is_ascii_digit() || ('\u{FF10}'..='\u{FF19}').contains(&chars[j]) {
                    has_digit = true;
                }
                j += 1;
            }
            let next_ch = chars.get(j).copied();
            let glue = match next_ch {
                Some(nc) if is_cjk(nc) => true,
                None | Some(' ') | Some('\u{3000}') if !has_digit => true,
                _ => false,
            };
            if glue {
                for &c in &chars[i..j] {
                    buf.push(c);
                }
                i = j;
            } else {
                flush(&mut buf, &mut kind, &mut result);
                buf.push(ch);
                kind = Some(SegmentKind::Latin);
                i += 1;
            }
        } else {
            if kind == Some(SegmentKind::Latin) {
                buf.push(ch);
            } else {
                flush(&mut buf, &mut kind, &mut result);
                buf.push(ch);
                kind = Some(SegmentKind::Latin);
            }
            i += 1;
        }
    }

    flush(&mut buf, &mut kind, &mut result);
    result
}

pub fn collect_cjk(segments: &[Segment]) -> Vec<(usize, String)> {
    segments
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == SegmentKind::Japanese)
        .map(|(i, s)| (i, s.text.clone()))
        .collect()
}

pub fn collect_japanese(segments: &[Segment]) -> Vec<(usize, String)> {
    collect_cjk(segments)
}

pub fn reconstruct(segments: &[Segment], translations: &HashMap<usize, String>) -> String {
    let mut out = String::new();
    for (i, seg) in segments.iter().enumerate() {
        if let Some(t) = translations.get(&i) {
            out.push_str(t);
        } else {
            out.push_str(&seg.text);
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn story_parts_become_numbers() {
        // Two-part story: 後編 is part 2; with a 中編 it is part 3.
        assert_eq!(number_story_parts("Title 前編", false), "Title_1");
        assert_eq!(number_story_parts("Title【中編】", true), "Title_2");
        assert_eq!(number_story_parts("Title (後編)", false), "Title_2");
        assert_eq!(number_story_parts("Title 後編", true), "Title_3");
        // Romaji from a translator, any case/macron/spelling.
        assert_eq!(number_story_parts("My Story Zenpen", false), "My Story_1");
        assert_eq!(number_story_parts("My Story - Chūhen", true), "My Story_2");
        assert_eq!(number_story_parts("My Story kouhen [1080p]", true), "My Story_3 [1080p]");
        assert_eq!(number_story_parts("My Story Kōhen", false), "My Story_2");
        // Glued text keeps a space; a leading marker moves to the end; a bare marker stays.
        assert_eq!(number_story_parts("Title【前編】Extra", false), "Title_1 Extra");
        assert_eq!(number_story_parts("前編 Title", false), "Title_1");
        assert_eq!(number_story_parts("前編", false), "前編");
        // No false hits inside other words.
        assert_eq!(number_story_parts("Kohenry Zenpenx", false), "Kohenry Zenpenx");
        assert!(mentions_middle_part("作品 中編.mp4"));
        assert!(!mentions_middle_part("作品 後編.mp4"));
        // Markers are kept out of translation.
        let segs = parse_filename("タイトル前編");
        assert_eq!(segs.last().unwrap().kind, SegmentKind::Preserved);
        assert_eq!(collect_cjk(&segs), vec![(0, "タイトル".to_string())]);
    }

    #[test]
    fn has_japanese_checks() {
        assert!(has_japanese("田中美久"));
        assert!(!has_japanese("SSIS-123 Hello"));
        assert!(!has_japanese("Movie（2024）"));
        assert!(!has_japanese("ＡＢＣ １２３"));
    }

    #[test]
    fn studio_resolution_bracket_and_year_preserved() {
        let segs = parse_filename("SSIS-123 田中美久");
        let preserved: Vec<&str> = segs
            .iter()
            .filter(|s| s.kind == SegmentKind::Preserved)
            .map(|s| s.text.as_str())
            .collect();
        assert!(preserved.contains(&"SSIS-123"));

        let segs = parse_filename("ABP-001 タイトル 4K");
        let preserved: Vec<&str> = segs
            .iter()
            .filter(|s| s.kind == SegmentKind::Preserved)
            .map(|s| s.text.as_str())
            .collect();
        assert!(preserved.contains(&"4K"));
        assert!(preserved.contains(&"ABP-001"));

        let segs = parse_filename("[Uncensored] タイトル");
        let preserved: Vec<&str> = segs
            .iter()
            .filter(|s| s.kind == SegmentKind::Preserved)
            .map(|s| s.text.as_str())
            .collect();
        assert!(preserved.contains(&"[Uncensored]"));

        let segs = parse_filename("タイトル (2023)");
        let preserved: Vec<&str> = segs
            .iter()
            .filter(|s| s.kind == SegmentKind::Preserved)
            .map(|s| s.text.as_str())
            .collect();
        assert!(preserved.contains(&"(2023)"));
    }

    #[test]
    fn reconstruct_and_collect_japanese() {
        let segs = parse_filename("SSIS-123 田中美久 4K");
        let jp = collect_japanese(&segs);
        assert_eq!(jp.len(), 1);
        let mut translations = HashMap::new();
        for (idx, _) in jp {
            translations.insert(idx, "Tanaka Miku".to_string());
        }
        let result = reconstruct(&segs, &translations);
        assert!(result.contains("SSIS-123"));
        assert!(result.contains("Tanaka Miku"));
        assert!(result.contains("4K"));
        assert!(!result.contains("田中美久"));

        let latin_segs = parse_filename("hello world 2023");
        assert!(collect_japanese(&latin_segs).is_empty());
    }

    #[test]
    fn inline_numbers_stay_in_japanese_phrase_while_trailing_digits_stay_separate() {
        let segs = parse_filename("第1話 彼女と3日間過ごした！");
        let jp_texts: Vec<String> = collect_japanese(&segs)
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        assert_eq!(jp_texts, vec!["第1話", "彼女と3日間過ごした！"]);

        let trailing = parse_filename("日本語0");
        let trailing_jp: Vec<String> = collect_japanese(&trailing)
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        assert_eq!(trailing_jp, vec!["日本語"]);
    }

    #[test]
    fn chinese_japanese_korean_detection_and_segmentation() {
        assert_eq!(detect_cjk_scripts("中文标题 第1集"), vec!["Chinese"]);
        assert_eq!(detect_cjk_scripts("テストタイトル"), vec!["Japanese"]);
        assert_eq!(detect_cjk_scripts("한국어 제목 제1화"), vec!["Korean"]);
        assert_eq!(
            detect_cjk_scripts("[Sub] 한국어 标题 テスト (2024)"),
            vec!["Japanese", "Korean"]
        );

        let ko = parse_filename("[Sub] 한국어 제목 (2024)");
        let ko_cjk: Vec<String> = collect_cjk(&ko).into_iter().map(|(_, t)| t).collect();
        assert_eq!(ko_cjk, vec!["한국어", "제목"]);

        let zh = parse_filename("SSIS-123 中文标题第1集");
        let zh_cjk: Vec<String> = collect_cjk(&zh).into_iter().map(|(_, t)| t).collect();
        assert_eq!(zh_cjk, vec!["中文标题第1集"]);
    }
}
