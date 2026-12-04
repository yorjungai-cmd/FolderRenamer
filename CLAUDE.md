# Folder File Renamer — Claude Context

## What this project is

Windows desktop app (Python 3.11+ / PyQt6) that batch-translates Japanese filenames to English via DeepL or an OpenRouter LLM. Key workflow: add files → translate → preview per-file → approve → apply renames. Every rename session is saved and can be reverted.

## Key architecture rules

- **Core is Qt-free.** `core/` and `api/` have zero PyQt6 imports — they are pure Python and fully unit-tested. QThread workers in `workers/` bridge async work to the UI via signals.
- **Workers communicate only via signals.** Never call UI methods directly from a worker thread.
- **Config lives in `%APPDATA%\FolderFileRenamer\config.json`.** Load with `AppConfig.load()`, save with `config.save()`. API keys are DPAPI-protected at rest on Windows (legacy plaintext keys are read transparently). New fields go on `AppConfig`, `SanitizationConfig`, or `QuickFixConfig` as dataclass fields with defaults.
- **Sessions live in `%APPDATA%\FolderFileRenamer\sessions\`.** Auto-pruned to 50. `core/session_store.py` owns all session I/O.

## File map (quick reference)

| File | Responsibility |
|------|---------------|
| `main.py` | Entry — CLI `--shell-rename`, loads fonts, QSS, config, shows window |
| `app_metadata.py` | Single source of truth for `APP_VERSION`, `GITHUB_OWNER`, `GITHUB_REPO` |
| `config.py` | `AppConfig`, `SanitizationConfig`, `QuickFixConfig` + Windows DPAPI secret protection |
| `core/filename_parser.py` | CJK extraction; preserves studio codes/tags & keeps inline JP numbers/punctuation intact |
| `core/sanitizer.py` | Configurable filename cleaning (emoji, illegal chars, reserved Windows names) |
| `core/filename_audit.py` | Filename safety audit + Quick Fix suggestions & sibling deduplication |
| `core/rename_engine.py` | Case-insensitive conflict checks, two-phase swap/chain rename, `safe_filename_length` |
| `core/session_store.py` | Atomic JSON session save/load/safe revert/prune |
| `core/shell_rename.py` | Headless Explorer context-menu translate & rename with session logging |
| `core/update_checker.py` | GitHub Releases version check & SHA256-verified download |
| `api/base_provider.py` | `BaseProvider` ABC + HTTP retry/backoff helper |
| `api/deepl_provider.py` | DeepL batch translation (free/pro via `:fx`, 50-text chunking, connection reuse) |
| `api/openrouter_provider.py` | OpenRouter LLM translation (JSON/numbered parser) + `/auth/key` check + model listing |
| `workers/scan_worker.py` | Recursive folder scan QThread |
| `workers/translation_worker.py` | File/segment-bounded batched translation QThread with ETA + cancel |
| `workers/update_worker.py` | Cancellable update check & download QThreads |
| `ui/main_window.py` | Root window — toolbar, splitter, drag-drop, translate/quick-fix/apply workflow |
| `ui/update_controller.py` | Update check, prompt & download UI controller |
| `ui/file_queue_panel.py` | Left panel — folder tree, per-file status badges |
| `ui/preview_panel.py` | Right panel — preview table, search/filter, approve/reject/edit/trim, validation |
| `ui/progress_bar_widget.py` | Bottom bar — progress, ETA, Apply/Stop/Revert, `reset()` |
| `ui/settings_dialog.py` | Non-blocking API test/model fetch, sanitization, Quick Fix, file filters |
| `ui/history_dialog.py` | Session browser + revert readiness & safe revert |
| `tools/install_shell_extension.ps1` | Registers Explorer right-click menu using configured extensions |
| `resources/styles.qss` | QSS light theme (indigo accent, Inter font) |
| `folder_file_renamer.spec` | PyInstaller **single-file** spec (`exclude_binaries=False`, `upx=False`, 4 active Inter weights) |

## Filename length handling

Two layers, applied in order in `main_window._on_translation_result`:

1. **Soft limit** — `config.max_filename_chars` (0 = off). Trims the stem in Python chars.
2. **Hard limit** — `safe_filename_length(stem, ext, max_bytes=255)` in `rename_engine.py`. Trims by UTF-8 bytes.

Visual feedback in `PreviewPanel.set_translated`: yellow > 200 chars, red > 255 chars.

## Building

```bash
# Rust + Tauri v2 (primary portable single-file EXE)
npm --prefix rust/ui run build
cargo build --release --manifest-path rust/Cargo.toml -p ffr-tauri
# → rust\target\release\FolderFileRenamer.exe

# Legacy Python EXE
pyinstaller folder_file_renamer.spec --clean
# → dist\FolderFileRenamer.exe  (single file, no subfolder needed)
```

## Running

```bash
python main.py
# or Tauri dev:
# npm --prefix rust/ui run dev & cargo run --manifest-path rust/Cargo.toml -p ffr-tauri --no-default-features
```

## Testing

```bash
pytest -v
npm --prefix rust/ui test
cargo test --manifest-path rust/Cargo.toml --workspace
```

All tests live in `tests/`. Qt-free — no display required.

## .md files in this repo

| File | Purpose |
|------|---------|
| `README.md` | Public-facing project documentation |
| `CHANGELOG.md` | Version history (Keep a Changelog format) |
| `CLAUDE.md` | This file — Claude's working context |
| `docs/superpowers/plans/2026-06-01-folder-file-renamer.md` | Original TDD implementation plan (historical — all tasks complete) |
| `.pytest_cache/README.md` | Auto-generated by pytest — ignore |

## Patterns to follow

- Add UI controls in `_build_toolbar()` / `_build_ui()`, wire signals in `_connect_signals()`, handle in `_on_*` methods.
- New settings: add field to `AppConfig` (with default), add widget to `SettingsDialog._san_tab()` or `_filt_tab()`, load in `_load()`, save in `_save()`.
- New core logic: write test first in `tests/`, implement in `core/` with no Qt import.
- QSS object names use kebab-case (e.g. `setObjectName("btn-danger")`).

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

Rules:
- For codebase questions, first run `graphify query "<question>"` when graphify-out/graph.json exists. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
