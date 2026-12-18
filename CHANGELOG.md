# Changelog

All notable changes to Folder File Renamer are documented here.  
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

---

## [Unreleased]

---

## [0.2.20] — 2026-12-18

### Fixed
- "Clear" now also empties "Remove words/characters", "Add prefix" and "Add suffix", so a prefix from a previous job is never added to the next batch by accident.

---

## [0.2.19] — 2026-12-17

### Fixed
- Scanning a whole drive (`C:\`, `D:\` …) no longer lists the drive itself as a folder with problems; only what is inside it is scanned.
- "Remove words/characters", "Add prefix" and "Add suffix" no longer come back after restarting the app; they are also emptied after each rename session.
- Hidden and system files and folders (e.g. `desktop.ini`, `System Volume Information`) and recycle bins (`$RECYCLE.BIN`) are skipped, including everything inside them. Names that merely start with a dot are still scanned.

---

## [0.2.18] — 2026-12-17

### Added
- Story-part markers 前編 / 中編 / 後編 (and romaji such as Zenpen, Chūhen, Kōhen, Kouhen) become part numbers: `Title 前編` → `Title_1`. 後編 becomes `_3` when the same folder has a 中編, otherwise `_2`. The markers are no longer sent to the translator.

### Changed
- The whole UI is in English.

### Fixed
- Removing characters (emoji, symbols, forbidden characters…) no longer leaves double spaces, even with "Double spaces" turned off.
- Names never end with a space before the extension (`Title .mp4` → `Title.mp4`), including after length trimming and in Explorer right-click renames.

---

## [0.2.17] — 2026-12-17

### Removed
- The legacy Python/PyQt6 app, its tests, resources, PyInstaller spec and CI job. The Rust app is the only version.
- Unused backend commands (`audit_filenames`, `trim_single_filename`, `trim_all_filenames`) and the code behind them.

### Changed
- The app no longer checks for updates by itself at startup; use the update button in the toolbar to check. The "App" settings tab (which only held that option) is gone.
- The Explorer context-menu installer registers only the Rust EXE and stops with a clear error if it has not been built.

### Fixed
- The app reported itself as v0.2.14, so the update check kept offering the version already installed. The version now comes from `rust/Cargo.toml` only.

---

## [0.2.16] — 2026-12-17

### Added
- Batch remove custom words/characters (comma-separated, case-insensitive) and batch add a prefix and/or suffix to every file name, from the fix options bar. Names with the added text still respect the length limit: only the core name is trimmed. Folders and names that already carry the prefix/suffix are left alone.
- Advertising phrases ("Exclusive Sale Limited Quantity 50% OFF", "Half price for first-time users only") are removed by default.

---

## [0.2.15] — 2026-12-11

### Added
- Folder names can be translated and renamed too (Settings → Filters → "Rename folder names too", on by default). A folder is renamed after everything inside it, and revert restores it first.

### Changed
- Names that collide after trimming or translation are numbered automatically (`_1`, `_2`, …) in original-name order instead of being flagged as conflicts.

---

## [0.2.14] — 2026-10-04

### Fixed
- The bottom-right action now changes from Stop to Apply Approved when translation finishes or is stopped.
- Initial window size fits the available screen area, keeping footer actions accessible on scaled and remote desktops.
- Apply Approved follows approval, rejection, conflict resolution and applied-file counts.
- Translation completion releases its worker and restores actions; scan completion handlers are connected before starting.

### Changed
- Filename trimming keeps whole words, balanced brackets and trailing chapter/volume numbers within character and UTF-8 limits.
- Filename cleanup handles invisible characters, stray Latin combining marks and reserved Windows names while preserving Thai text.

---

## [0.2.13] — 2026-07-09

### Fixed
- Scanning filename issues after clearing the queue now resets the preview filter to `All`, so approved quick-fix rows are visible instead of being hidden by a stale `Issues` filter.

---

## [0.2.12] — 2026-07-09

### Fixed
- Quick Fix deduplication now treats proposed names case-insensitively, avoiding cross-device collisions on Windows/macOS/Android targets.
- Added regression coverage that Quick Fix rename operations preserve file bytes and only change the filesystem name.

---

## [0.2.11] — 2026-07-09

### Added
- **Quick Fix settings** — Settings now includes checkboxes for which filename issues Quick Fix is allowed to repair.
- **Trailing tag cleanup** — optional Quick Fix rule removes ending metadata tags like `(AI Generated)`, `[Digital]`, `(English)`, and `[MTL]`.

---

## [0.2.10] — 2026-07-09

### Added
- **Filename issue scan** — after adding files or folders, scan queued filenames for long names, trailing spaces/dots, hidden-style names, reserved Windows names, emoji/pictographs, control/format/private-use characters, full-width compatibility characters, and repeated spaces.
- **Quick fix preview** — risky filenames are loaded into the preview table with suggested safe names, issue tooltips, and a toolbar **Quick Fix** action that applies approved fixes through the normal rename engine.

---

## [0.2.9] — 2026-07-09

### Fixed
- Explorer shell rename now uses the reliable selected-file token (`"%1"`) for static verbs, fixing the no-op right-click action seen with `%*`.
- Missing shell arguments now show a Windows error dialog instead of failing silently from the windowless EXE.

---

## [0.2.8] — 2026-07-09

### Added
- **Explorer multi-select rename** — select multiple supported video, `.cbz`, or `.cbr` files in Explorer, then run the right-click rename action once for the whole selection.

---

## [0.2.7] — 2026-07-09

### Added
- **Explorer fast rename** — right-click one or more supported video, `.cbz`, or `.cbr` files and run Japanese-to-English filename conversion without opening the main window.
- `.cbz` and `.cbr` are included in the default scan/filter list for comic archives.

### Fixed
- The Explorer context-menu installer now avoids stale dev builds: when source files are newer than `dist\FolderFileRenamer.exe`, it registers the source entrypoint instead of the old EXE.
- Shell rename failures now show a Windows error dialog instead of disappearing silently from the windowless EXE.

---

## [0.2.6] — 2026-06-09

### Fixed
- **Windows application icon** — the packaged executable and running taskbar button now use the Folder File Renamer folder-and-arrows icon instead of a generic fallback.
- The PyInstaller build now requires the icon resource, preventing releases from silently shipping without it.

### Added
- A deterministic multi-resolution icon generator and regression coverage for all required Windows icon sizes.

---

## [0.2.5] — 2026-06-02

### Added
- **Issues filter** — new `⚠ Issues` button in the preview header narrows the table to only rows with status `error`, `conflict`, or `pending` (everything that blocks a clean rename). The same filter is available in the Filter dropdown as "Issues".
- **Auto-focus on issues** — when a batch translation finishes and any errors or conflicts remain, the view automatically switches to the Issues filter so the user lands directly on rows that need attention.

---

## [0.2.4] — 2026-06-02

### Performance
- **Single repaint at batch end** — `end_bulk` now wraps conflict rechecks, action-widget creation for all rows, and the filter pass inside one `setUpdatesEnabled(False)` block. The table repaints once instead of once per file.
- **Filter changes suppress per-row repaints** — selecting a filter item on a large table now costs one repaint instead of one per row.
- **O(N) conflict detection** — `_recheck_all_conflicts_in_folder` was O(N²) (called `_flag_conflicts` for every row); rewritten to build a name-count map in one pass, then mark/clear conflicts in a second pass.
- **O(1) status counters** — `approved_count`, `count_by_status("error")`, and `count_by_status("conflict")` are now maintained incrementally as rows change state; no full table scan needed for batch-end summary.
- **Action widgets deferred during bulk** — during a batch translation, `_set_actions` is no longer called per result; `end_bulk` creates all action widgets in one batched pass.

### Fixed
- `add_row` wrapped all `setItem` calls in `blockSignals` — previously adding a row triggered `_on_item_changed` (the user-edit handler) which created spurious action buttons for "Translating…" rows.
- **Trim All deduplication against stable files** — if a file trimmed to a name already held by an untrimmed row, it kept the colliding name. The deduplication now pre-populates `in_use` from all non-trimmed rows before assigning suffixes.

---

## [0.2.3] — 2026-06-02

### Performance
- **Translate All no longer freezes on large batches** — introduced `begin_bulk` / `end_bulk` on `PreviewPanel`. During a batch: per-result filter reapplication (was O(N) × N = O(N²)) and conflict rechecks (same) are deferred. On `end_bulk`, one filter pass and one conflict recheck per distinct folder run instead.
- `add_row` loop wrapped in `setUpdatesEnabled(False)` / `setSortingEnabled(False)` to suppress 1 400+ layout recalculations during bulk table population.
- `get_approved_renames` call in `_on_translation_result` throttled to every 50 results (was every result, O(N) × N = O(N²)).

---

## [0.2.2] — 2026-06-01

### Added
- **✂ Trim All** — new button in the preview header trims every filename exceeding the configured length limit in one click; defers individual filter and conflict rechecks to a single batched pass at the end.
- **Smart suffix deduplication** — when Trim All causes multiple files in the same folder to resolve to the same name, they are renamed `stem_2.ext`, `stem_3.ext`, … avoiding collisions with each other and with untrimmed rows.
- **Per-row retry** — error rows now show a ↺ button that re-translates that single file without restarting the full batch.

### Fixed
- `mark_applied` now sets the row's UserRole to `"applied"`, making applied rows distinguishable from approved rows in all subsequent logic.
- Retry button (↺) was created but never connected; it now emits `retry_requested` and `MainWindow._on_retry_file` handles it.
- `_trim_all` previously processed rejected, applied, pending, and error rows; it now skips them via UserRole check.
- `_recheck_all_conflicts_in_folder` and `_approve_all` detected error state via `text.startswith("Error:")` text prefix rather than UserRole; switched to canonical UserRole checks.
- `_trim_all` called `_trim_row` per file, each triggering a full O(N) folder conflict recheck → O(N²) total; rewritten to batch all text changes then recheck once per distinct folder.

---

## [0.2.1] — 2026-05-31

### Fixed
- App version is now shown in the window title bar (`Folder File Renamer v0.2.1`).

---

## [0.2.0] — 2026-05-30

Initial public release.

### Added
- Batch Japanese → English filename translation via DeepL or any OpenRouter LLM.
- Smart filename parsing: preserves studio codes, resolution tags, bracketed labels, years; only sends CJK text to the API.
- Preview table with per-file approve / reject / inline-edit workflow.
- Conflict detection and visual highlighting for duplicate translated names.
- Filename length guard: yellow ≥ 200 chars, red ≥ 255 chars; configurable autotrim soft limit.
- Filename sanitization: emojis, Windows-illegal chars, full-width → ASCII, trailing dots, control chars, double spaces.
- Atomic apply with full session history and per-session revert.
- Recursive folder scan (QThread) with cancel support.
- Batched translation worker (QThread) with ETA, cancel, and per-batch delay.
- Settings dialog: API keys, provider, model, sanitization rules, file-type filter, autotrim limit.
- History dialog: session browser, per-file detail, revert action.
- In-app updater: checks GitHub Releases, downloads EXE, verifies SHA256, opens download folder.
- PyInstaller single-file EXE build.
- GitHub Actions CI: builds EXE and publishes GitHub Release on version tag.
