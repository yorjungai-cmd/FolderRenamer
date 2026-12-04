import os
import re
import shutil
import uuid
from typing import List, Tuple

WINDOWS_MAX_PATH = 260


def _norm_path(path: str) -> str:
    return os.path.normcase(os.path.abspath(path))


def full_path_exceeds_windows_limit(path: str, limit: int = WINDOWS_MAX_PATH) -> bool:
    """Return True when the absolute path length reaches Windows legacy MAX_PATH."""
    return len(os.path.abspath(path)) >= limit


def check_conflicts(renames: List[Tuple[str, str]]) -> List[str]:
    """Return a list of conflicting destination paths (case-insensitive on Windows)."""
    seen: dict[str, str] = {}
    conflicts: dict[str, str] = {}
    for _, new in renames:
        key = _norm_path(new)
        if key in seen:
            conflicts.setdefault(key, seen[key])
        else:
            seen[key] = new
    return list(conflicts.values())


def check_filesystem_conflicts(renames: List[Tuple[str, str]]) -> List[str]:
    """Return new_paths that already exist on disk.

    Excludes case-only/same-file renames and destinations vacated by another
    rename in the same batch (e.g. swap or chain renames).
    """
    moving_sources = {
        _norm_path(old)
        for old, new in renames
        if _norm_path(old) != _norm_path(new)
    }
    conflicts = []
    for old, new in renames:
        norm_old = _norm_path(old)
        norm_new = _norm_path(new)
        if norm_old == norm_new:
            continue
        if norm_new in moving_sources:
            continue
        if os.path.exists(new):
            conflicts.append(new)
    return conflicts


def check_missing_sources(renames: List[Tuple[str, str]]) -> List[str]:
    """Return a list of source paths that do not exist on disk."""
    return [old for old, _ in renames if not os.path.exists(old)]


def _move_single(src: str, dst: str) -> None:
    same_dir = _norm_path(os.path.dirname(os.path.abspath(src))) == _norm_path(
        os.path.dirname(os.path.abspath(dst))
    )
    if same_dir:
        os.rename(src, dst)
    else:
        if os.path.exists(dst) and _norm_path(src) != _norm_path(dst):
            raise FileExistsError(f"Destination already exists: {dst}")
        shutil.move(src, dst)


def apply_renames(renames: List[Tuple[str, str]]) -> List[dict]:
    """Rename each (old, new) pair and return per-file result dicts.

    Supports case-only renames on Windows as well as swap/chain renames
    (e.g. A -> B, B -> A or A -> B, B -> C) via a safe two-phase temporary move.
    """
    if not renames:
        return []

    norm_sources = {_norm_path(old) for old, _ in renames}
    staged: dict[int, str] = {}
    results: list[dict | None] = [None] * len(renames)

    # Phase 1: stage any item whose destination collides with another item's source
    # (or whose source is targeted by another item in this batch).
    norm_targets = {
        _norm_path(new) for old, new in renames if _norm_path(old) != _norm_path(new)
    }
    for idx, (old, new) in enumerate(renames):
        norm_old = _norm_path(old)
        norm_new = _norm_path(new)
        needs_stage = norm_old != norm_new and (
            norm_new in norm_sources or norm_old in norm_targets
        )
        if not needs_stage:
            continue
        folder = os.path.dirname(os.path.abspath(old))
        ext = os.path.splitext(old)[1]
        tmp_path = os.path.join(folder, f".__ffr_tmp_{uuid.uuid4().hex}{ext}")
        try:
            os.rename(old, tmp_path)
            staged[idx] = tmp_path
        except OSError as e:
            results[idx] = {
                "old_path": old,
                "new_path": new,
                "status": "failed",
                "error": str(e),
            }

    # Phase 2: perform final renames.
    for idx, (old, new) in enumerate(renames):
        if results[idx] is not None:
            continue
        current_src = staged.get(idx, old)
        try:
            if _norm_path(old) == _norm_path(new) and os.path.abspath(old) == os.path.abspath(new):
                results[idx] = {
                    "old_path": old,
                    "new_path": new,
                    "status": "renamed",
                    "error": None,
                }
                continue
            _move_single(current_src, new)
            results[idx] = {
                "old_path": old,
                "new_path": new,
                "status": "renamed",
                "error": None,
            }
        except OSError as e:
            if idx in staged and os.path.exists(current_src) and not os.path.exists(old):
                try:
                    os.rename(current_src, old)
                except OSError:
                    pass
            results[idx] = {
                "old_path": old,
                "new_path": new,
                "status": "failed",
                "error": str(e),
            }

    return [r for r in results if r is not None]


_VOLUME_RE = re.compile(
    r"[(\[]?(?:\b(?:vol(?:ume)?|ch(?:apter)?|part|ep(?:isode)?s?|book|season|act)\.?\s*"
    r"|#|(?:เล่ม|ตอน)(?:ที่)?\s*)?\d+(?:\s*(?:-|–|~|to|,)?\s*\d+)*[)\]]?$",
    re.IGNORECASE,
)


def _extract_balanced_volume_suffix(stem: str, limit: int) -> tuple[str, int]:
    """Return a safe trailing volume/chapter marker and its start index, or ('', len(stem))."""
    volume = _VOLUME_RE.search(stem)
    if not volume:
        return "", len(stem)
    if volume.start() > 0 and stem[volume.start() - 1].isalnum():
        return "", len(stem)
    raw = volume.group().strip()
    if len(raw) > limit // 2:
        return "", len(stem)
    # Strip unmatched outer brackets so e.g. "(my part 2)" doesn't leave an orphaned ")".
    if raw.endswith(")") and "(" not in raw:
        raw = raw[:-1].strip()
    elif raw.endswith("]") and "[" not in raw:
        raw = raw[:-1].strip()
    if raw.startswith("(") and ")" not in raw:
        raw = raw[1:].strip()
    elif raw.startswith("[") and "]" not in raw:
        raw = raw[1:].strip()
    if not raw or len(raw) > limit // 2:
        return "", len(stem)
    return raw, volume.start()


def trim_stem(stem: str, limit: int) -> str:
    """Trim at word boundaries, keeping a short trailing volume/chapter marker."""
    if limit <= 0:
        return ""
    if len(stem) <= limit:
        return stem
    suffix, volume_start = _extract_balanced_volume_suffix(stem, limit)
    body = stem[:volume_start] if suffix else stem
    room = limit - len(suffix) - 1 if suffix else limit
    cut = body[:room]
    if len(body) > room and not body[room].isspace():
        space = cut.rfind(" ")
        if space > 0:
            cut = cut[:space]
    stack = []
    pairs = {"(": ")", "[": "]", "{": "}"}
    for i, char in enumerate(cut):
        if char in pairs:
            stack.append((char, i))
        elif stack and char == pairs[stack[-1][0]]:
            stack.pop()
    if stack:
        cut = cut[:stack[0][1]]
    cut = cut.rstrip(" .-_,~–—:;&+")
    if not cut:
        return stem[:limit].rstrip(" .")
    return f"{cut} {suffix}" if suffix else cut


def safe_filename_length(stem: str, ext: str, max_bytes: int = 255, *, max_chars: int = 0) -> str:
    """Fit a stem within UTF-8 and optional stem-character limits; preserve ext."""
    available = max(max_bytes - len(ext.encode("utf-8")), 0)
    limit = min(len(stem), max_chars) if max_chars > 0 else len(stem)
    if len((stem + ext).encode("utf-8")) <= max_bytes and len(stem) <= limit:
        return stem
    while limit > 0:
        candidate = trim_stem(stem, limit)
        if len(candidate.encode("utf-8")) <= available:
            return candidate
        limit -= 1
    return ""
