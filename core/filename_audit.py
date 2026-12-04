import os
import re
import unicodedata
from dataclasses import dataclass
from pathlib import Path

import emoji as _emoji

from config import AppConfig, QuickFixConfig, SanitizationConfig
from core.rename_engine import full_path_exceeds_windows_limit, safe_filename_length
from core.sanitizer import (
    is_reserved_windows_name,
    protect_reserved_windows_name,
    sanitize,
)

SAFE_WARN_CHARS = 200
RESERVED_NAMES = {
    "CON", "PRN", "AUX", "NUL",
    *(f"COM{i}" for i in range(1, 10)),
    *(f"LPT{i}" for i in range(1, 10)),
}
TRAILING_TAG_RE = re.compile(
    r"\s*[\[(](?:AI Generated|Digital|English|Eng|Translated|MTL|Machine Translation|Web|DL|Scan|Scans)[\])]\s*$",
    re.IGNORECASE,
)


@dataclass
class FilenameIssue:
    path: str
    original_name: str
    fixed_name: str
    issues: list[str]


def audit_paths(paths: list[str], config: AppConfig) -> list[FilenameIssue]:
    issues = [issue for path in paths if (issue := audit_path(path, config))]
    _deduplicate_fixed_names(issues, all_paths=paths)
    return issues


def audit_path(path: str, config: AppConfig) -> FilenameIssue | None:
    source = Path(path)
    original = source.name
    fixed = suggest_safe_filename(original, config)
    problems = filename_problems(original, config.quick_fix)
    if config.quick_fix.fix_long_names and full_path_exceeds_windows_limit(path):
        if "Full path exceeds 260-char Windows limit" not in problems:
            problems.append("Full path exceeds 260-char Windows limit")
    if fixed != original and "Needs safer characters" not in problems:
        problems.append("Needs safer characters")
    if not problems:
        return None
    return FilenameIssue(path=str(source), original_name=original, fixed_name=fixed, issues=problems)


def filename_problems(filename: str, options: QuickFixConfig | None = None) -> list[str]:
    options = options or QuickFixConfig()
    stem, ext = os.path.splitext(filename)
    problems: list[str] = []
    if options.fix_long_names and (len(filename) > SAFE_WARN_CHARS or len(filename.encode("utf-8")) > 255):
        problems.append("Long filename")
    if options.fix_trailing_dots_spaces and (stem != stem.rstrip(" .") or filename != filename.rstrip(" .")):
        problems.append("Trailing space or dot")
    if options.fix_hidden_leading_dot and stem.startswith("."):
        problems.append("Hidden-style leading dot")
    if options.fix_reserved_names and is_reserved_windows_name(stem):
        problems.append("Reserved Windows name")
    if options.fix_illegal_chars and re.search(r'[\\/:*?"<>|]', filename):
        problems.append("Windows-illegal character")
    if options.fix_unreadable_chars and any(unicodedata.category(ch) in {"Cc", "Cf", "Cs", "Co"} for ch in filename):
        problems.append("Control/format/private-use character")
    if options.fix_emoji and _emoji.emoji_count(filename):
        problems.append("Emoji or pictograph")
    if options.fix_fullwidth and unicodedata.normalize("NFKC", filename) != filename:
        problems.append("Compatibility/full-width character")
    if options.fix_repeated_spaces and "  " in stem:
        problems.append("Repeated spaces")
    if options.remove_trailing_tags and TRAILING_TAG_RE.search(stem):
        problems.append("Trailing metadata tag")
    return problems


def suggest_safe_filename(filename: str, config: AppConfig) -> str:
    options = config.quick_fix
    stem, ext = os.path.splitext(filename)
    if options.fix_trailing_dots_spaces:
        ext = ext.rstrip(" .")
    cfg = SanitizationConfig(
        remove_illegal=options.fix_illegal_chars,
        remove_emoji=options.fix_emoji,
        strip_dots_spaces=options.fix_trailing_dots_spaces,
        normalize_fullwidth=options.fix_fullwidth,
        remove_control_chars=options.fix_unreadable_chars,
        collapse_spaces=options.fix_repeated_spaces,
        replacement_char=config.sanitization.replacement_char,
    )
    if options.remove_trailing_tags:
        while TRAILING_TAG_RE.search(stem):
            stem = TRAILING_TAG_RE.sub("", stem)
    stem = sanitize(stem, cfg, protect_reserved=options.fix_reserved_names)
    if options.fix_trailing_dots_spaces:
        stem = stem.rstrip(" .")
    if options.fix_repeated_spaces:
        stem = re.sub(r" {2,}", " ", stem)
    if options.fix_hidden_leading_dot:
        stem = stem.lstrip(".")
    if options.fix_reserved_names and is_reserved_windows_name(stem):
        stem = protect_reserved_windows_name(stem)
    if not stem:
        stem = "renamed"
    if options.fix_long_names:
        soft_limit = config.max_filename_chars if config.max_filename_chars > 0 else max(SAFE_WARN_CHARS - len(ext), 1)
    else:
        soft_limit = 0
    return safe_filename_length(stem, ext, max_chars=soft_limit) + ext


def _deduplicate_fixed_names(
    issues: list[FilenameIssue],
    all_paths: list[str] | None = None,
) -> None:
    issue_sources_by_folder: dict[str, set[str]] = {}
    for issue in issues:
        folder = os.path.normcase(os.path.abspath(os.path.dirname(issue.path)))
        issue_sources_by_folder.setdefault(folder, set()).add(issue.original_name.casefold())

    seen_by_folder: dict[str, set[str]] = {}
    # Seed with untouched siblings in all_paths and existing files on disk.
    for path in all_paths or []:
        raw_dir = os.path.dirname(path)
        folder = os.path.normcase(os.path.abspath(raw_dir))
        name_cf = os.path.basename(path).casefold()
        if name_cf not in issue_sources_by_folder.get(folder, set()):
            seen_by_folder.setdefault(folder, set()).add(name_cf)

    checked_dirs: set[str] = set()
    for issue in issues:
        raw_dir = os.path.dirname(issue.path)
        folder = os.path.normcase(os.path.abspath(raw_dir))
        seen = seen_by_folder.setdefault(folder, set())
        if folder not in checked_dirs and raw_dir and os.path.isdir(raw_dir):
            checked_dirs.add(folder)
            moving = issue_sources_by_folder.get(folder, set())
            try:
                for entry in os.listdir(raw_dir):
                    entry_cf = entry.casefold()
                    if entry_cf not in moving:
                        seen.add(entry_cf)
            except OSError:
                pass

        name = issue.fixed_name
        if name.casefold() in seen and name.casefold() != issue.original_name.casefold():
            stem, ext = os.path.splitext(name)
            i = 2
            candidate = safe_filename_length(stem, f"_{i}{ext}") + f"_{i}{ext}"
            while candidate.casefold() in seen:
                i += 1
                candidate = safe_filename_length(stem, f"_{i}{ext}") + f"_{i}{ext}"
            issue.fixed_name = candidate
        seen.add(issue.fixed_name.casefold())
