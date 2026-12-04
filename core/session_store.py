import json
import os
import shutil
from datetime import datetime
from typing import List

APPDATA = os.environ.get("APPDATA", os.path.expanduser("~"))
SESSIONS_DIR = os.path.join(APPDATA, "FolderFileRenamer", "sessions")
MAX_SESSIONS = 50


def _ensure():
    os.makedirs(SESSIONS_DIR, exist_ok=True)


def _write_json_atomic(path: str, data: dict) -> None:
    tmp_path = f"{path}.tmp"
    with open(tmp_path, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
    os.replace(tmp_path, path)


def _same_path(a: str, b: str) -> bool:
    return os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def save_session(data: dict) -> str:
    _ensure()
    ts = datetime.now().strftime("%Y%m%d_%H%M%S_%f")
    path = os.path.join(SESSIONS_DIR, f"{ts}.json")
    _write_json_atomic(path, data)
    _prune()
    return path


def list_sessions() -> List[dict]:
    _ensure()
    sessions = []
    for fname in sorted(os.listdir(SESSIONS_DIR), reverse=True):
        if not fname.endswith(".json"):
            continue
        fpath = os.path.join(SESSIONS_DIR, fname)
        try:
            with open(fpath, "r", encoding="utf-8") as f:
                data = json.load(f)
            sessions.append({"path": fpath, **data})
        except Exception:
            continue
    return sessions


def load_session(path: str) -> dict:
    with open(path, "r", encoding="utf-8") as f:
        return json.load(f)


def revert_session(path: str) -> dict:
    data = load_session(path)
    reverted = skipped = failed = 0
    for entry in data.get("files", []):
        if entry.get("status") != "renamed":
            continue
        if entry.get("revert_status") == "reverted":
            skipped += 1
            continue
        old_p, new_p = entry["old_path"], entry["new_path"]
        if not os.path.exists(new_p):
            entry["revert_status"] = "skipped"
            skipped += 1
            continue
        if os.path.exists(old_p) and not _same_path(old_p, new_p):
            entry["revert_status"] = "failed: original filename already exists"
            failed += 1
            continue
        try:
            same_dir = _same_path(os.path.dirname(new_p), os.path.dirname(old_p))
            if same_dir:
                os.rename(new_p, old_p)
            else:
                shutil.move(new_p, old_p)
            entry["revert_status"] = "reverted"
            reverted += 1
        except OSError as e:
            entry["revert_status"] = f"failed: {e}"
            failed += 1
    renamed_entries = [e for e in data.get("files", []) if e.get("status") == "renamed"]
    if renamed_entries and all(e.get("revert_status") == "reverted" for e in renamed_entries):
        data["reverted"] = True
    _write_json_atomic(path, data)
    return {"reverted": reverted, "skipped": skipped, "failed": failed}


def _prune():
    files = sorted(f for f in os.listdir(SESSIONS_DIR) if f.endswith(".json"))
    while len(files) > MAX_SESSIONS:
        os.remove(os.path.join(SESSIONS_DIR, files.pop(0)))
