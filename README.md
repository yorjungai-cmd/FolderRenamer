# Folder File Renamer

Windows desktop app that batch-translates Japanese filenames to English using DeepL or an OpenRouter LLM, with a preview-and-confirm workflow and session-based revert.

---

## Features

- **Add Folder / Add Files / Clear** — browse or drag-and-drop; clear resets everything including any in-progress translation
- **Smart parsing** — studio codes (`SSIS-123`), resolution tags (`4K`, `1080p`), bracketed labels (`[Uncensored]`) and years are preserved; only CJK text is sent for translation
- **Dual provider** — DeepL (batch of 50) or any OpenRouter model (batch of 5); configurable in Settings
- **Preview table** — per-file approve / reject / inline edit before committing any renames
- **Retry translation** — rows that failed with an error show a ↺ button to re-translate individually without re-running the whole batch
- **✂ Trim All** — trims every filename that exceeds the configured length limit in one click; files that would collide after trimming get `_2`, `_3`, … suffixes automatically
- **Issues filter** — a single `⚠ Issues` button narrows the table to only errors and conflicts; the view switches there automatically when a batch finishes with unresolved rows
- **Filename length guard** — translated names > 200 chars turn yellow (warning), > 255 chars turn red; optional autotrim limit in Settings
- **Filename issue scan** — after adding files or folders, scan for long names, trailing spaces/dots, hidden-style names, reserved Windows names, emoji/control/format/private-use characters, full-width compatibility characters, and repeated spaces
- **Quick fix preview** — risky filenames appear in the preview table with suggested safe names and can be applied through **Quick Fix** or the normal approved-rename flow; fixes rename file entries only and do not modify file contents
- **Quick Fix settings** — choose which issue types Quick Fix repairs, including optional removal of ending tags like `(AI Generated)`, `[Digital]`, `(English)`, and `[MTL]`
- **Sanitization** — strip emojis, Windows-illegal chars, full-width to ASCII, trailing dots, control chars, double spaces
- **Apply & Revert** — renames are written atomically; every session is saved to `%APPDATA%\FolderFileRenamer\sessions\` and can be reverted from the History dialog
- **Guided updates** — checks GitHub Releases for newer stable builds, downloads the EXE, verifies SHA256, then opens the update folder
- **Explorer fast rename** — optional right-click action renames selected supported video, `.cbz`, or `.cbr` files using the saved Settings API key without opening the main window
- **Large-folder performance** — 1 400+ file batches stay responsive throughout: O(N) conflict detection, deferred UI updates, single repaint at batch completion
- **Single-file EXE** — ships as one self-contained `FolderFileRenamer.exe`

---

## Quick Start

### Build single-file EXE (Rust + Tauri v2)

```bash
npm --prefix rust/ui install
npm --prefix rust/ui run build
cargo build --release --manifest-path rust/Cargo.toml -p ffr-tauri
# output: rust\target\release\FolderFileRenamer.exe
```

### Run from source (Legacy Python / PyQt6)

```bash
pip install -r requirements.txt
python main.py
```

### Build legacy Python EXE

```bash
pyinstaller folder_file_renamer.spec --clean
# output: dist\FolderFileRenamer.exe
```

---

## Requirements

| Package | Version |
|---------|---------|
| Python  | 3.11+   |
| PyQt6   | >= 6.6  |
| httpx   | >= 0.27 |
| emoji   | >= 2.12 |
| pytest  | >= 8.0 (dev) |

```bash
pip install -r requirements.txt
```

---

## Project Structure

```
Folder File Renamer/
├── main.py                    # Entry point — CLI shell rename, fonts, QSS, MainWindow
├── app_metadata.py            # Single source of truth for APP_VERSION & GitHub repo
├── config.py                  # AppConfig, SanitizationConfig, QuickFixConfig (DPAPI-protected keys)
├── folder_file_renamer.spec   # PyInstaller single-file build spec
│
├── core/
│   ├── filename_parser.py     # CJK segment extraction, preserving studio codes & tags
│   ├── sanitizer.py           # Configurable filename cleaning rules & reserved-name guards
│   ├── filename_audit.py      # Filename safety audit & Quick Fix suggestions
│   ├── rename_engine.py       # Case-insensitive conflict checks, two-phase rename, smart trim
│   ├── session_store.py       # Atomic JSON session persistence, safe revert, auto-prune (max 50)
│   ├── shell_rename.py        # Headless Explorer right-click translate & rename + session logging
│   └── update_checker.py      # GitHub Release check & SHA256-verified download
│
├── api/
│   ├── base_provider.py       # Abstract BaseProvider + HTTP retry/backoff helper
│   ├── deepl_provider.py      # DeepL batch translation (50-text chunking + connection reuse)
│   └── openrouter_provider.py # OpenRouter LLM translation (JSON/numbered parse) + auth check
│
├── workers/
│   ├── scan_worker.py         # QThread — recursive folder scan with cancel support
│   ├── translation_worker.py  # QThread — file/segment-bounded batched translation with ETA
│   └── update_worker.py       # QThread — cancellable update check & download workers
│
├── ui/
│   ├── main_window.py         # QMainWindow — toolbar, splitter, drag-drop, apply workflow
│   ├── update_controller.py   # Update check, prompt & download UI controller
│   ├── file_queue_panel.py    # Left panel — folder tree with per-file status badges
│   ├── preview_panel.py       # Right panel — preview table, search/filter, approve/reject/edit/trim
│   ├── progress_bar_widget.py # Bottom bar — progress, ETA, Apply / Stop / Revert buttons
│   ├── settings_dialog.py     # Async API testing, sanitization, Quick Fix, file filters
│   └── history_dialog.py      # Session list + per-file revert readiness + safe revert
│
├── tools/
│   ├── generate_icon.py
│   ├── install_shell_extension.ps1
│   └── uninstall_shell_extension.ps1
│
├── resources/
│   ├── styles.qss             # Indigo-accent light theme (Inter font)
│   ├── fonts/                 # Inter TTF variants (4 active weights bundled in EXE)
│   └── icon.ico
│
├── rust/                      # Rust + Tauri v2 desktop & CLI implementation
│   ├── Cargo.toml             # Cargo workspace (ffr-core, ffr-api, ffr-engine, ffr-cli, src-tauri)
│   ├── crates/
│   │   ├── ffr-core/          # Pure Rust config/DPAPI, parser, sanitizer, audit, rename engine, sessions
│   │   ├── ffr-api/           # DeepL, OpenRouter, and GitHub updater HTTP clients (reqwest + rustls)
│   │   ├── ffr-engine/        # Folder scanner, batch translator, and headless shell rename
│   │   └── ffr-cli/           # Standalone CLI binary (--shell-rename / --version)
│   ├── src-tauri/             # Tauri v2 backend + unified FolderFileRenamer.exe (--shell-rename + GUI)
│   └── ui/                    # React + TypeScript + Tailwind CSS + @tanstack/react-virtual frontend
│
└── tests/                     # Unit & offscreen Qt tests
```

---

## Configuration

Settings are persisted to `%APPDATA%\FolderFileRenamer\config.json`.

| Setting | Default | Description |
|---------|---------|-------------|
| `provider` | `deepl` | `deepl` or `openrouter` |
| `deepl_key` | — | DeepL API key (append `:fx` for free tier) |
| `openrouter_key` | — | OpenRouter API key (`sk-or-v1-...`) |
| `openrouter_model` | `google/gemini-2.5-flash` | Any model ID from OpenRouter |
| `file_extensions` | `.mp4 .mkv .avi ...` | Extensions to include when scanning folders |
| `scan_subdirectories` | `true` | Recurse into subfolders |
| `max_filename_chars` | `0` (off) | Autotrim stem to this many chars (0 = disabled) |
| `batch_delay_ms` | `200` | Delay between API batches (ms) |
| `request_timeout_s` | `30` | HTTP timeout per request (s) |
| `check_updates_on_startup` | `true` | Check GitHub Releases for stable updates when the app starts |

---

## Explorer Context Menu

Install the optional right-click action:

```powershell
powershell -ExecutionPolicy Bypass -File tools\install_shell_extension.ps1
```

Remove it:

```powershell
powershell -ExecutionPolicy Bypass -File tools\uninstall_shell_extension.ps1
```

The command uses the provider/API key saved in Settings and applies the same sanitization and filename-length rules as the main app. Multiple selected files are supported by Explorer invoking the action for each selected file.

---

## Updates & Releases

The app checks the latest stable GitHub Release from `yorjungai-cmd/FolderRenamer`. It downloads `FolderFileRenamer-vX.Y.Z.exe`, verifies it against `FolderFileRenamer-vX.Y.Z.exe.sha256`, then opens the downloaded file location. It does not overwrite the running EXE automatically.

To publish a client update:

```bash
git tag v0.2.1
git push origin v0.2.1
```

The release workflow builds the PyInstaller EXE and attaches the EXE plus SHA256 file to the GitHub Release.

Before any fix or update is tagged, increment `APP_VERSION` in `app_metadata.py` (`pyproject.toml` reads it dynamically).

Never reuse an existing tag for a changed build. Use the next patch/minor version so the in-app updater can always compare versions correctly.

---

## Filename Length Behaviour

Windows NTFS allows up to **255 characters** per filename component. However, deeply nested paths can hit the 260-char MAX_PATH limit even with shorter filenames.

| Translated name length | Preview colour | Meaning |
|------------------------|---------------|---------|
| <= 200 chars | Normal (dark) | Safe |
| 201 – 255 chars | Yellow | Warning — may cause issues in deep paths |
| > 255 chars | Red | Exceeds NTFS limit — trim before applying |

The hard trim (255-byte UTF-8) runs in `core/rename_engine.safe_filename_length` and always applies. The configurable soft limit (`max_filename_chars`) runs first, in Settings > Sanitization.

---

## Running Tests

```bash
pytest -v
```

Core logic (`filename_parser`, `sanitizer`, `rename_engine`, `session_store`, API providers) is pure Python — no Qt dependency — and is fully unit-tested. `test_preview_panel_logic.py` covers PreviewPanel behaviour (filter, bulk mode, conflict detection, trim deduplication, status counters) using the offscreen Qt platform — no display required.

---

## Session History & Revert

Every "Apply" writes a timestamped JSON file to `%APPDATA%\FolderFileRenamer\sessions\`. Open **History** (toolbar) to browse sessions and revert any of them. Sessions are pruned to the 50 most recent.
