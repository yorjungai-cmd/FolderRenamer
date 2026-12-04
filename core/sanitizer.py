import re
import unicodedata
import emoji as _emoji
from config import SanitizationConfig

_ILLEGAL_RE = re.compile(r'[\\/:*?"<>|]')
_STRAY_MARKS_RE = re.compile(r'(?:^|(?<=\s))[\u0300-\u036f]+')
_RESERVED_RE = re.compile(r'^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)', re.IGNORECASE)


def is_reserved_windows_name(stem: str) -> bool:
    """Return True if stem (including multi-dot stems like 'CON.backup') is reserved on Windows."""
    return bool(_RESERVED_RE.match(stem.strip(" .")))


def protect_reserved_windows_name(stem: str) -> str:
    if not is_reserved_windows_name(stem):
        return stem
    head, dot, rest = stem.partition(".")
    return head + "_" + dot + rest


def sanitize(text: str, cfg: SanitizationConfig, *, protect_reserved: bool = True) -> str:
    if cfg.normalize_fullwidth:
        text = unicodedata.normalize("NFKC", text)
    if cfg.remove_emoji:
        text = _emoji.replace_emoji(text, replace=cfg.replacement_char)
    if cfg.remove_emoji or cfg.remove_control_chars:
        text = _STRAY_MARKS_RE.sub("", text)
    if cfg.remove_illegal:
        text = _ILLEGAL_RE.sub(cfg.replacement_char, text)
    if cfg.remove_control_chars:
        text = "".join(c for c in text if unicodedata.category(c) not in {"Cc", "Cf", "Cs", "Co"})
    if cfg.collapse_spaces:
        text = re.sub(r"\s+", " ", text)
    if cfg.strip_dots_spaces:
        text = text.strip(" .\t\r\n")
    if protect_reserved and cfg.remove_illegal and is_reserved_windows_name(text):
        text = protect_reserved_windows_name(text)
    return text
