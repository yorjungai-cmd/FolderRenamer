export interface SanitizationConfig {
  remove_illegal: boolean;
  remove_emoji: boolean;
  strip_dots_spaces: boolean;
  normalize_fullwidth: boolean;
  remove_control_chars: boolean;
  collapse_spaces: boolean;
  strip_leading_symbols: boolean;
  remove_foreign_symbols: boolean;
  remove_ad_phrases: boolean;
  replacement_char: string;
}

export interface QuickFixConfig {
  fix_long_names: boolean;
  fix_trailing_dots_spaces: boolean;
  fix_hidden_leading_dot: boolean;
  fix_reserved_names: boolean;
  fix_illegal_chars: boolean;
  fix_unreadable_chars: boolean;
  fix_emoji: boolean;
  fix_fullwidth: boolean;
  fix_repeated_spaces: boolean;
  remove_trailing_tags: boolean;
  fix_leading_symbols: boolean;
  fix_foreign_symbols: boolean;
  fix_ad_phrases: boolean;
  remove_words: string[];
  add_prefix: string;
  add_suffix: string;
}

export interface AppConfig {
  config_version: number;
  provider: string;
  deepl_key: string;
  openrouter_key: string;
  openrouter_model: string;
  batch_delay_ms: number;
  request_timeout_s: number;
  file_extensions: string[];
  scan_subdirectories: boolean;
  rename_folders: boolean;
  max_filename_chars: number;
  check_updates_on_startup: boolean;
  sanitization: SanitizationConfig;
  quick_fix: QuickFixConfig;
}

export interface AppInfo {
  version: string;
  github_owner: string;
  github_repo: string;
}

export type LengthLimitOption = 0 | 200 | 150 | 100;

export type RowStatus =
  | "clean"
  | "ready"
  | "translating"
  | "conflict"
  | "error"
  | "applied";

export interface ScannedFileInspection {
  path: string;
  folder: string;
  original_name: string;
  fixed_name: string;
  issues: string[];
  has_problems: boolean;
  has_cjk: boolean;
  detected_scripts: string[];
  original_len: number;
  fixed_len: number;
  full_path_len: number;
  fixed_full_path_len: number;
  path_still_too_long: boolean;
}

export interface FileRow {
  path: string;
  folder: string;
  originalName: string;
  newName: string;
  /** Safe filename suggested by Fix Problems before translation. */
  scannedFixedName: string;
  /** Raw reconstructed translated stem (before length trimming) for live toggle updates. */
  rawTranslatedStem?: string;
  isTranslated: boolean;
  checked: boolean;
  status: RowStatus;
  savedStatusBeforeConflict?: RowStatus;
  issues: string[];
  hasProblems: boolean;
  hasCjk: boolean;
  detectedScripts: string[];
  fullPathLen: number;
  pathStillTooLong: boolean;
  errorMessage?: string;
}

export type UnifiedFilter = "all" | "problems" | "cjk" | "ready" | "errors";

export interface FilenameIssue {
  path: string;
  original_name: string;
  fixed_name: string;
  issues: string[];
}

export interface ConnectionTestResult {
  ok: boolean;
  message: string;
  quota: string | null;
}

export interface PrepareTranslationResponse {
  started: boolean;
  total_jobs: number;
  no_op_paths: string[];
  queued_rows: { path: string; original_name: string }[];
}

export interface TranslationProgressPayload {
  done: number;
  total: number;
}

export interface TranslationResultPayload {
  file_id: string;
  raw_translated_stem: string | null;
  translated_name: string | null;
  full_path_len: number | null;
  path_still_too_long: boolean | null;
  notes: string[];
  error: string | null;
}

export interface TranslationStatusPayload {
  file_id: string;
  status: string;
}

export interface TranslationErrorPayload {
  file_id: string;
  message: string;
}

export interface ReformatItem {
  path: string;
  raw_translated_stem: string;
}

export interface ReformattedResult {
  path: string;
  translated_name: string;
  full_path_len: number;
  path_still_too_long: boolean;
  notes: string[];
  error: string | null;
}

export interface ApplyPair {
  old_path: string;
  new_name: string;
}

export interface RenameResultItem {
  old_path: string;
  new_path: string;
  status: "renamed" | "failed";
  error: string | null;
}

export interface ApplyRenamesResponse {
  kind:
    | "empty"
    | "invalid_filenames"
    | "conflicts"
    | "filesystem_conflicts"
    | "missing_sources"
    | "applied";
  messages: string[];
  results: RenameResultItem[];
  renamed_count: number;
  failed_count: number;
}

export interface SessionSummaryDto {
  path: string;
  timestamp: string;
  provider: string;
  model: string | null;
  renamed_count: number;
  failed_count: number;
  reverted: boolean;
}

export interface SessionInspectEntry {
  old_path: string;
  new_path: string;
  state: "ready" | "reverted" | "missing" | "blocked";
}

export interface SessionInspectDto {
  path: string;
  timestamp: string;
  provider: string;
  total_renamed: number;
  already_reverted: number;
  missing: number;
  blocked: number;
  revertible: number;
  entries: SessionInspectEntry[];
  truncated_count: number;
}

export interface RevertSessionResponse {
  reverted: number;
  skipped: number;
  failed: number;
  reverted_pairs: { new_path: string; old_path: string }[];
}

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  asset_url: string;
  asset_name: string;
  asset_size: number;
  notes: string;
  checksum_url: string;
  message: string;
}
