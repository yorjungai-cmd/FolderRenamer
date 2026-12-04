import re
from dataclasses import dataclass
from typing import List, Tuple


@dataclass
class Segment:
    text: str
    kind: str  # 'preserved' | 'japanese' | 'latin' | 'space'


# True Japanese/CJK script ranges (excludes fullwidth ASCII and standalone CJK punctuation).
CJK_RANGES = [
    (0x3040, 0x309F),   # Hiragana
    (0x30A0, 0x30FF),   # Katakana
    (0x31F0, 0x31FF),   # Katakana Phonetic Extensions
    (0x3400, 0x4DBF),   # CJK Unified Ideographs Extension A
    (0x4E00, 0x9FFF),   # CJK Unified Ideographs
    (0xF900, 0xFAFF),   # CJK Compatibility Ideographs
    (0xFF65, 0xFF9F),   # Halfwidth Katakana
    (0x20000, 0x2A6DF), # CJK Unified Ideographs Extension B
]

# Characters that naturally glue inside a Japanese phrase (numbers, CJK punctuation, fullwidth marks)
# without triggering Japanese detection on their own.
_JP_INLINE_PUNCT = set("〜～・ー！？。、・「」『』【】（）〔〕《》〈〉…‥!?,~-%")

PRESERVED_PATTERNS = [
    r'\[[A-Za-z0-9][A-Za-z0-9\-_. ]*\]',  # [Uncensored], [BT], [4K], [1080p_HEVC]
    r'\b[A-Z]{2,6}-\d{2,5}\b',            # SSIS-123, ABP-789
    r'\((?:19|20)\d{2}\)',                # (2023), (1999)
    r'\b(?:4K|8K|1080p|720p|480p|FHD|UHD|HD|SDR|HDR10?)\b',
    r'\b(?:19|20)\d{2}\b',                # bare year
    r'\b\d{4,}\b',                        # long numeric run
]
_PRESERVED_RE = re.compile('|'.join(PRESERVED_PATTERNS))


def is_cjk(ch: str) -> bool:
    if not ch:
        return False
    cp = ord(ch)
    return any(lo <= cp <= hi for lo, hi in CJK_RANGES)


def _is_jp_connector(ch: str) -> bool:
    return ch.isdigit() or ch in _JP_INLINE_PUNCT


def has_japanese(text: str) -> bool:
    return any(is_cjk(c) for c in text)


def parse_filename(stem: str) -> List[Segment]:
    segments: List[Segment] = []
    pos = 0
    for m in _PRESERVED_RE.finditer(stem):
        if m.start() > pos:
            segments.extend(_classify_free(stem[pos:m.start()]))
        segments.append(Segment(text=m.group(), kind="preserved"))
        pos = m.end()
    if pos < len(stem):
        segments.extend(_classify_free(stem[pos:]))
    return segments


def _classify_free(text: str) -> List[Segment]:
    """Classify free text into space, japanese, and latin segments.

    Keeps digits and Japanese punctuation attached to Japanese phrases (e.g. '第1話',
    '彼女と3日間過ごした！') so translators receive coherent phrases instead of
    disconnected fragments, while keeping ASCII words/delimiters like ':file' separate.
    """
    result: List[Segment] = []
    buf = ""
    kind: str | None = None

    def flush():
        nonlocal buf, kind
        if buf:
            result.append(Segment(text=buf, kind=kind or "latin"))
            buf = ""
            kind = None

    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch in (" ", "\u3000"):
            flush()
            result.append(Segment(text=" ", kind="space"))
            i += 1
        elif is_cjk(ch):
            if kind == "japanese":
                buf += ch
            else:
                flush()
                buf, kind = ch, "japanese"
            i += 1
        elif kind == "japanese" and _is_jp_connector(ch):
            # Digits glue inside a Japanese phrase only when followed by more CJK
            # (e.g. '第1話', '彼女と3日間'); trailing sequence digits like '日本語1'
            # stay separate so file numbering is preserved even if a translator drops them.
            j = i
            has_digit = False
            while j < n and _is_jp_connector(text[j]):
                if text[j].isdigit():
                    has_digit = True
                j += 1
            next_ch = text[j] if j < n else ""
            if is_cjk(next_ch) or (not has_digit and next_ch in ("", " ", "\u3000")):
                buf += text[i:j]
                i = j
            else:
                flush()
                buf, kind = ch, "latin"
                i += 1
        else:
            if kind == "latin":
                buf += ch
            else:
                flush()
                buf, kind = ch, "latin"
            i += 1

    flush()
    return result


def collect_japanese(segments: List[Segment]) -> List[Tuple[int, str]]:
    return [(i, s.text) for i, s in enumerate(segments) if s.kind == "japanese"]


def reconstruct(segments: List[Segment], translations: dict) -> str:
    parts = [translations.get(i, s.text) for i, s in enumerate(segments)]
    return "".join(parts).strip()
