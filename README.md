# Folder File Renamer

Windows desktop app that batch-translates Japanese/CJK file and folder names to English with DeepL or an OpenRouter LLM, fixes unsafe filenames, and lets you preview every change before renaming. Every rename session is saved and can be reverted.

Built with Rust + Tauri v2 and a React/TypeScript UI. Ships as one portable `FolderFileRenamer.exe`.

---

## Features

- **Add folders or files** by browsing or drag-and-drop. Folders are scanned recursively, and folder names can be translated too (Settings → Filters → "Rename folder names too").
- **Smart parsing**: studio codes (`SSIS-123`), resolution tags (`4K`, `1080p`), bracketed labels and years are kept; only CJK text is sent for translation.
- **Two providers**: DeepL (free or pro key) or any OpenRouter model.
- **Preview table**: search, filter to problem rows, edit names inline, retry failed translations, then apply only what you approve.
- **Fix unsafe names** with toggleable options: Windows-illegal characters, emoji, invisible/control characters, full-width characters, repeated spaces, trailing dots/spaces, leading symbols, foreign symbols, trailing tags like `[Digital]`, reserved names like `CON`, and advertising phrases.
- **Custom batch edits**: remove your own words or characters from every name, and add a prefix and/or suffix (e.g. `Taxi_`) to every file.
- **Length limits**: choose a maximum name length (or none). Names always fit the 255-byte NTFS limit and the 260-character Windows path limit; added prefixes/suffixes count toward the limit and only the core name is trimmed.
- **Duplicates** after cleaning or translation are numbered automatically (`_1`, `_2`, …).
- **Apply & revert**: every apply is saved as a session you can revert from History.
- **Explorer right-click rename** for supported files, without opening the app.
- **Update check** against GitHub Releases with SHA256-verified download.

---

## Build

Requires Rust (stable) and Node.js 22.

```bash
npm --prefix rust/ui ci
npm --prefix rust/ui run build
cargo build --release --manifest-path rust/Cargo.toml -p ffr-tauri
# output: rust\target\release\FolderFileRenamer.exe
```

Development:

```bash
npm --prefix rust/ui run dev
cargo run --manifest-path rust/Cargo.toml -p ffr-tauri --no-default-features
```

## Tests

```bash
cargo test --manifest-path rust/Cargo.toml --workspace
npm --prefix rust/ui test
```

---

## Project structure

```
Folder File Renamer/
├── rust/
│   ├── Cargo.toml          # Workspace; its version is the app version
│   ├── crates/
│   │   ├── ffr-core/       # Config (DPAPI keys), parser, sanitizer, audit/fixes, rename engine, sessions
│   │   ├── ffr-api/        # DeepL, OpenRouter and GitHub update clients
│   │   ├── ffr-engine/     # Folder scanner, batch translator, Explorer shell rename
│   │   └── ffr-cli/        # Standalone CLI (--shell-rename / --version)
│   ├── src-tauri/          # Tauri backend + FolderFileRenamer.exe
│   └── ui/                 # React + TypeScript + Tailwind frontend
├── tools/                  # Explorer context-menu install/uninstall scripts
└── .github/workflows/      # CI and tag-triggered release
```

---

## Configuration

Settings are stored in `%APPDATA%\FolderFileRenamer\config.json` and edited from the Settings window. API keys are encrypted with Windows DPAPI.

| Setting | Default | Description |
|---------|---------|-------------|
| `provider` | `deepl` | `deepl` or `openrouter` |
| `deepl_key` | — | DeepL API key (`:fx` suffix = free tier) |
| `openrouter_key` | — | OpenRouter API key |
| `openrouter_model` | `google/gemini-2.5-flash` | Any OpenRouter model ID |
| `file_extensions` | `.mp4 .mkv .avi …` | Extensions included when scanning folders |
| `max_filename_chars` | `0` (off) | Maximum whole filename length |
| `quick_fix.*` | — | Which fixes run, custom words to remove, prefix/suffix |

---

## Explorer context menu

```powershell
powershell -ExecutionPolicy Bypass -File tools\install_shell_extension.ps1
powershell -ExecutionPolicy Bypass -File tools\uninstall_shell_extension.ps1
```

The installer registers `rust\target\release\FolderFileRenamer.exe` (or the path given with `-AppPath`) for the extensions in your config. It uses the provider and API key saved in Settings and the same cleaning and length rules as the app.

---

## Releases & updates

The app checks the latest GitHub Release of `yorjungai-cmd/FolderRenamer`, downloads `FolderFileRenamer-vX.Y.Z.exe`, verifies it against the `.sha256` file and opens its folder. It never overwrites the running EXE.

To release, bump the version (`rust/Cargo.toml`, `rust/src-tauri/tauri.conf.json`, `rust/ui/package.json`), update `CHANGELOG.md`, then push a tag:

```bash
git tag vX.Y.Z
git push origin vX.Y.Z
```

The release workflow tests, builds and publishes the EXE and its SHA256 file. Never reuse a tag.

---

## Session history & revert

Each apply writes a JSON session to `%APPDATA%\FolderFileRenamer\sessions\` (the 50 most recent are kept). Open **History** to review and revert a session.
