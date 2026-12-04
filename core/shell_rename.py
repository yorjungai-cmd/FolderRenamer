import os
from datetime import datetime
from pathlib import Path

from api.deepl_provider import DeepLProvider
from api.openrouter_provider import OpenRouterProvider
from config import AppConfig
from core.filename_parser import collect_japanese, parse_filename, reconstruct
from core.rename_engine import apply_renames, check_filesystem_conflicts, safe_filename_length
from core.sanitizer import sanitize
from core.session_store import save_session


class ShellRenameError(Exception):
    pass


def provider_from_config(config: AppConfig):
    if config.provider == "deepl" and config.deepl_key:
        return DeepLProvider(config.deepl_key, config.request_timeout_s)
    if config.provider == "openrouter" and config.openrouter_key:
        return OpenRouterProvider(
            config.openrouter_key,
            config.openrouter_model,
            config.request_timeout_s,
        )
    return None


def _record_shell_session(results: list[dict], config: AppConfig) -> None:
    renamed_only = [r for r in results if r.get("status") == "renamed"]
    if not renamed_only:
        return
    session = {
        "timestamp": datetime.now().isoformat(timespec="seconds"),
        "provider": f"shell:{config.provider}",
        "model": config.openrouter_model if config.provider == "openrouter" else None,
        "source_dirs": list({os.path.dirname(r["old_path"]) for r in results}),
        "files": results,
        "stats": {
            "renamed": len(renamed_only),
            "failed": sum(1 for r in results if r.get("status") == "failed"),
        },
    }
    try:
        save_session(session)
    except OSError:
        pass


def shell_rename_path(
    path: str,
    config: AppConfig | None = None,
    provider=None,
    *,
    record_session: bool = True,
) -> Path:
    config = config or AppConfig.load()
    source = Path(path)
    if not source.is_file():
        raise ShellRenameError(f"File not found: {source}")
    if source.suffix.lower() not in {ext.lower() for ext in config.file_extensions}:
        raise ShellRenameError(f"Unsupported file type: {source.suffix}")

    target = build_shell_rename_target(source, config, provider)
    if os.path.abspath(source) == os.path.abspath(target):
        return source
    conflicts = check_filesystem_conflicts([(str(source), str(target))])
    if conflicts:
        target = _next_available_path(target, source)

    result = apply_renames([(str(source), str(target))])[0]
    if result["status"] != "renamed":
        raise ShellRenameError(result["error"] or "Rename failed")
    if record_session:
        _record_shell_session([result], config)
    return Path(result["new_path"])


def shell_rename_paths(
    paths: list[str],
    config: AppConfig | None = None,
    provider=None,
) -> list[Path]:
    config = config or AppConfig.load()
    owns_provider = provider is None
    provider = provider or provider_from_config(config)
    renamed_paths: list[Path] = []
    session_entries: list[dict] = []
    errors: list[Exception] = []
    try:
        for path in paths:
            try:
                new_path = shell_rename_path(path, config, provider, record_session=False)
                renamed_paths.append(new_path)
                if not _same_path(Path(path), new_path):
                    session_entries.append({
                        "old_path": str(Path(path)),
                        "new_path": str(new_path),
                        "status": "renamed",
                        "error": None,
                    })
            except Exception as exc:
                errors.append(exc)
                session_entries.append({
                    "old_path": str(Path(path)),
                    "new_path": str(Path(path)),
                    "status": "failed",
                    "error": str(exc),
                })
    finally:
        if owns_provider and provider is not None:
            close_fn = getattr(provider, "close", None)
            if callable(close_fn):
                close_fn()

    _record_shell_session(session_entries, config)
    if errors:
        if len(errors) == 1:
            raise errors[0]
        raise ShellRenameError("\n".join(str(e) for e in errors))
    return renamed_paths


def build_shell_rename_target(source: Path, config: AppConfig, provider=None) -> Path:
    segments = parse_filename(source.stem)
    japanese = collect_japanese(segments)
    translated = {}
    if japanese:
        provider = provider or provider_from_config(config)
        if provider is None:
            raise ShellRenameError("No API key configured")
        texts = provider.translate([text for _, text in japanese])
        translated = {
            index: texts[pos] if pos < len(texts) else text
            for pos, (index, text) in enumerate(japanese)
        }

    stem = reconstruct(segments, translated) if translated else source.stem
    stem = sanitize(stem, config.sanitization).strip()
    stem = safe_filename_length(stem, source.suffix, max_chars=config.max_filename_chars)
    if not stem:
        raise ShellRenameError("Target filename is empty after sanitization")
    return source.with_name(stem + source.suffix)


def _next_available_path(target: Path, source: Path) -> Path:
    if not target.exists() or _same_path(target, source):
        return target

    base, ext = target.stem, target.suffix
    for i in range(2, 1000):
        tag = f"_{i}"
        stem = safe_filename_length(base, tag + ext) + tag
        candidate = target.with_name(stem + ext)
        if not candidate.exists() or _same_path(candidate, source):
            return candidate
    raise ShellRenameError("Could not find an available target filename")


def _same_path(a: Path, b: Path) -> bool:
    return os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))
