# Folder File Renamer — Claude Context

## What this project is

Windows desktop app (Rust + Tauri v2, React/TypeScript UI) that batch-translates CJK filenames and folder names to English via DeepL or an OpenRouter LLM, and fixes unsafe names (illegal chars, emoji, ad phrases, custom words, length limits, prefix/suffix). Workflow: add files/folders → scan & inspect → translate → preview → apply renames. Every rename session is saved and can be reverted.

**All code lives in `rust/`.** The old Python/PyQt6 app was removed in v0.2.17 (still in git history); do not bring it back.

## Key architecture rules

- **Core is UI-free.** `ffr-core`, `ffr-api` and `ffr-engine` know nothing about Tauri; `src-tauri` exposes them as `#[tauri::command]`s and runs blocking work in `spawn_blocking`.
- **The UI talks to Rust only through `ui/src/api.ts`** (`invoke`) and Tauri events (e.g. `translation:status`).
- **Config lives in `%APPDATA%\FolderFileRenamer\config.json`.** `AppConfig::load()` / `save()`. New fields go on `AppConfig`, `SanitizationConfig` or `QuickFixConfig` with a default, a `parse_*` entry in `config.rs`, and the matching field in `ui/src/types.ts`. API keys are DPAPI-protected (`dpapi:` prefix).
- **Sessions live in `%APPDATA%\FolderFileRenamer\sessions\`**, pruned to 50. `session_store.rs` owns all session I/O.

## File map (`rust/`)

| File | Responsibility |
|------|---------------|
| `Cargo.toml` | Workspace; **`version` here is the app version** (`APP_VERSION` reads it) |
| `crates/ffr-core/src/config.rs` | `AppConfig`, `SanitizationConfig`, `QuickFixConfig`, DPAPI secrets |
| `crates/ffr-core/src/parser.rs` | CJK detection, filename → segments, `reconstruct` |
| `crates/ffr-core/src/sanitizer.rs` | Configurable cleaning (emoji, illegal/foreign symbols, ad phrases `AD_PHRASES`, reserved names) |
| `crates/ffr-core/src/audit.rs` | `inspect_files` (scan fixes), `apply_post_translation_safety`, custom word removal, prefix/suffix (`fit_affixed_filename`), duplicate numbering |
| `crates/ffr-core/src/rename_engine.rs` | Conflict checks, two-phase rename, `safe_filename_length`, `safe_path_filename`, path-limit math |
| `crates/ffr-core/src/session_store.rs` | Atomic session save/load/revert/prune |
| `crates/ffr-core/src/updater.rs` | Version compare, SHA256 helpers |
| `crates/ffr-core/src/metadata.rs` | `APP_VERSION`, `GITHUB_OWNER`, `GITHUB_REPO` |
| `crates/ffr-api/src/` | `TranslationProvider` trait + retry (`provider.rs`), `deepl.rs`, `openrouter.rs`, GitHub update check/download (`updater.rs`) |
| `crates/ffr-engine/src/` | `scanner.rs` (folder scan), `translator.rs` (batched jobs, cancel), `shell_rename.rs` (Explorer context-menu rename) |
| `crates/ffr-cli/src/main.rs` | `--version`, `--shell-rename` CLI |
| `src-tauri/src/lib.rs` | Tauri commands, app state, translation task wiring |
| `src-tauri/tauri.conf.json` | Window/bundle config (version + window title) |
| `ui/src/App.tsx` | Root component, scan/translate/apply flow, `refreshInspectionsAndTranslations` |
| `ui/src/components/` | `FixOptionsBar` (fix chips, remove words, prefix/suffix), `UnifiedPreviewTable`, `SettingsModal`, `HistoryModal`, `UpdateModal`, `TopBar`, `ActionFooter` |
| `ui/src/logic/previewState.ts` | Row state, duplicate numbering, conflict recheck (tested) |
| `../tools/install_shell_extension.ps1` | Registers the Explorer right-click menu (uses `rust\target\release\FolderFileRenamer.exe`) |

## Filename length handling

Applied in `audit.rs` for both scan fixes and translated names:

1. **User limit** — `config.max_filename_chars` (0 = off), whole name incl. prefix/suffix/extension.
2. **NTFS limit** — 255 UTF-8 bytes (`safe_filename_length`).
3. **Path limit** — full path < 260 chars (`effective_max_stem_chars`).

Prefix/suffix are budgeted like the extension, so only the core name is trimmed.

## Building

```bash
npm --prefix rust/ui run build
cargo build --release --manifest-path rust/Cargo.toml -p ffr-tauri
# → rust\target\release\FolderFileRenamer.exe (portable single file)
```

Dev: `npm --prefix rust/ui run dev` + `cargo run --manifest-path rust/Cargo.toml -p ffr-tauri --no-default-features`

## Testing

```bash
cargo test --manifest-path rust/Cargo.toml --workspace
npm --prefix rust/ui test
```

Rust tests sit in `#[cfg(test)]` modules next to the code; UI tests are `*.test.ts` (vitest).

## Every feature or fix

1. Write/extend a test, implement, run both test suites.
2. Bump the patch version in `rust/Cargo.toml`, `rust/src-tauri/tauri.conf.json` (version + window title), `rust/ui/package.json` and the top two entries of `rust/ui/package-lock.json`.
3. Add a dated section to `CHANGELOG.md` (Keep a Changelog).
4. Build the release EXE (above).

Commit/push/tag only when asked. Pushing a `v*` tag runs `.github/workflows/release.yml`, which publishes `FolderFileRenamer-vX.Y.Z.exe` + `.sha256` to GitHub Releases.

## Patterns to follow

- New fix option: field on `QuickFixConfig` (+ `SanitizationConfig` twin if it applies after translation), logic in `sanitizer.rs`/`audit.rs`, chip in `FixOptionsBar.tsx`, optional row in `SettingsModal.tsx`.
- New Tauri command: add in `src-tauri/src/lib.rs`, register in the handler list, wrap in `ui/src/api.ts`.
- UI text shown to users is mostly Thai.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

Rules:
- For codebase questions, first run `graphify query "<question>"` when graphify-out/graph.json exists. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
