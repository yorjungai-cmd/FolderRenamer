import base64
import ctypes
import json
import os
import sys
from dataclasses import asdict, dataclass, field
from typing import List

APPDATA = os.environ.get("APPDATA", os.path.expanduser("~"))
CONFIG_DIR = os.path.join(APPDATA, "FolderFileRenamer")
CONFIG_FILE = os.path.join(CONFIG_DIR, "config.json")
CONFIG_VERSION = 2
VIDEO_EXTENSIONS = [
    ".mp4", ".mkv", ".avi", ".ts", ".wmv", ".flv", ".mov", ".iso", ".m2ts"
]
DEFAULT_FILE_EXTENSIONS = VIDEO_EXTENSIONS + [".cbz", ".cbr"]
DEFAULT_OPENROUTER_MODEL = "google/gemini-2.5-flash"

_DPAPI_PREFIX = "dpapi:"
_CRYPTPROTECT_UI_FORBIDDEN = 0x01


class _DataBlob(ctypes.Structure):
    _fields_ = [
        ("cbData", ctypes.c_uint32),
        ("pbData", ctypes.POINTER(ctypes.c_byte)),
    ]


def _protect_secret(value: str) -> str:
    """Encrypt an API key using Windows DPAPI (per-user scope); no-op on other OSes."""
    if not value or sys.platform != "win32":
        return value
    if value.startswith(_DPAPI_PREFIX):
        return value
    try:
        raw = value.encode("utf-8")
        buf = ctypes.create_string_buffer(raw, len(raw))
        in_blob = _DataBlob(len(raw), ctypes.cast(buf, ctypes.POINTER(ctypes.c_byte)))
        out_blob = _DataBlob()
        crypt32 = ctypes.windll.crypt32
        kernel32 = ctypes.windll.kernel32
        ok = crypt32.CryptProtectData(
            ctypes.byref(in_blob),
            None,
            None,
            None,
            None,
            _CRYPTPROTECT_UI_FORBIDDEN,
            ctypes.byref(out_blob),
        )
        if not ok:
            return value
        try:
            encrypted = ctypes.string_at(out_blob.pbData, out_blob.cbData)
            return _DPAPI_PREFIX + base64.b64encode(encrypted).decode("ascii")
        finally:
            kernel32.LocalFree(out_blob.pbData)
    except Exception:
        return value


def _unprotect_secret(value: str) -> str:
    """Decrypt a DPAPI-protected API key; transparently reads legacy plaintext values."""
    if not value or not isinstance(value, str):
        return ""
    if not value.startswith(_DPAPI_PREFIX):
        return value
    if sys.platform != "win32":
        return ""
    try:
        raw = base64.b64decode(value[len(_DPAPI_PREFIX):])
        buf = ctypes.create_string_buffer(raw, len(raw))
        in_blob = _DataBlob(len(raw), ctypes.cast(buf, ctypes.POINTER(ctypes.c_byte)))
        out_blob = _DataBlob()
        crypt32 = ctypes.windll.crypt32
        kernel32 = ctypes.windll.kernel32
        ok = crypt32.CryptUnprotectData(
            ctypes.byref(in_blob),
            None,
            None,
            None,
            None,
            _CRYPTPROTECT_UI_FORBIDDEN,
            ctypes.byref(out_blob),
        )
        if not ok:
            return ""
        try:
            decrypted = ctypes.string_at(out_blob.pbData, out_blob.cbData)
            return decrypted.decode("utf-8")
        finally:
            kernel32.LocalFree(out_blob.pbData)
    except Exception:
        return ""


@dataclass
class SanitizationConfig:
    remove_illegal: bool = True
    remove_emoji: bool = True
    strip_dots_spaces: bool = True
    normalize_fullwidth: bool = True
    remove_control_chars: bool = False
    collapse_spaces: bool = False
    replacement_char: str = ""


@dataclass
class QuickFixConfig:
    fix_long_names: bool = True
    fix_trailing_dots_spaces: bool = True
    fix_hidden_leading_dot: bool = True
    fix_reserved_names: bool = True
    fix_illegal_chars: bool = True
    fix_unreadable_chars: bool = True
    fix_emoji: bool = True
    fix_fullwidth: bool = True
    fix_repeated_spaces: bool = True
    remove_trailing_tags: bool = False


@dataclass
class AppConfig:
    config_version: int = CONFIG_VERSION
    provider: str = "deepl"
    deepl_key: str = ""
    openrouter_key: str = ""
    openrouter_model: str = DEFAULT_OPENROUTER_MODEL
    batch_delay_ms: int = 200
    request_timeout_s: int = 30
    file_extensions: List[str] = field(default_factory=lambda: DEFAULT_FILE_EXTENSIONS.copy())
    scan_subdirectories: bool = True
    max_filename_chars: int = 0
    check_updates_on_startup: bool = True
    sanitization: SanitizationConfig = field(default_factory=SanitizationConfig)
    quick_fix: QuickFixConfig = field(default_factory=QuickFixConfig)

    def save(self):
        import config as _cfg_module

        os.makedirs(_cfg_module.CONFIG_DIR, exist_ok=True)
        payload = asdict(self)
        payload["config_version"] = CONFIG_VERSION
        payload["deepl_key"] = _protect_secret(self.deepl_key)
        payload["openrouter_key"] = _protect_secret(self.openrouter_key)
        tmp_path = f"{_cfg_module.CONFIG_FILE}.tmp"
        with open(tmp_path, "w", encoding="utf-8") as f:
            json.dump(payload, f, indent=2)
        os.replace(tmp_path, _cfg_module.CONFIG_FILE)

    @classmethod
    def load(cls) -> "AppConfig":
        import config as _cfg_module

        if not os.path.exists(_cfg_module.CONFIG_FILE):
            return cls()
        try:
            with open(_cfg_module.CONFIG_FILE, "r", encoding="utf-8") as f:
                data = json.load(f)
            if not isinstance(data, dict):
                return cls()
            raw_version = data.get("config_version", 1)
            if not isinstance(raw_version, int):
                raw_version = 1
            san_data = data.pop("sanitization", {})
            if not isinstance(san_data, dict):
                san_data = {}
            quick_fix_data = data.pop("quick_fix", {})
            if not isinstance(quick_fix_data, dict):
                quick_fix_data = {}
            cfg = cls(**{k: v for k, v in data.items() if k in cls.__dataclass_fields__})
            cfg.deepl_key = _unprotect_secret(cfg.deepl_key)
            cfg.openrouter_key = _unprotect_secret(cfg.openrouter_key)
            if not isinstance(cfg.file_extensions, list):
                cfg.file_extensions = DEFAULT_FILE_EXTENSIONS.copy()
            elif raw_version < 2 and cfg.file_extensions == VIDEO_EXTENSIONS:
                cfg.file_extensions = DEFAULT_FILE_EXTENSIONS.copy()
            cfg.config_version = CONFIG_VERSION
            cfg.sanitization = SanitizationConfig(**{
                k: v for k, v in san_data.items()
                if k in SanitizationConfig.__dataclass_fields__
            })
            cfg.quick_fix = QuickFixConfig(**{
                k: v for k, v in quick_fix_data.items()
                if k in QuickFixConfig.__dataclass_fields__
            })
            return cfg
        except Exception:
            return cls()
