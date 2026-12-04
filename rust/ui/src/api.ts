import { invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  AppInfo,
  ApplyPair,
  ApplyRenamesResponse,
  ConnectionTestResult,
  FilenameIssue,
  PrepareTranslationResponse,
  ReformatItem,
  ReformattedResult,
  RevertSessionResponse,
  SanitizationConfig,
  ScannedFileInspection,
  SessionInspectDto,
  SessionSummaryDto,
  UpdateInfo,
} from "./types";

export const api = {
  getAppInfo: () => invoke<AppInfo>("get_app_info"),
  getConfig: () => invoke<AppConfig>("get_config"),
  saveConfig: (config: AppConfig) => invoke<void>("save_config", { config }),
  setLengthLimit: (maxFilenameChars: number) =>
    invoke<AppConfig>("set_length_limit", { maxFilenameChars }),
  previewSanitize: (samples: string[], sanitization: SanitizationConfig) =>
    invoke<string[]>("preview_sanitize", { samples, sanitization }),

  testDeeplConnection: (apiKey: string, timeoutS: number) =>
    invoke<ConnectionTestResult>("test_deepl_connection", { apiKey, timeoutS }),
  testOpenrouterConnection: (apiKey: string, model: string, timeoutS: number) =>
    invoke<ConnectionTestResult>("test_openrouter_connection", {
      apiKey,
      model,
      timeoutS,
    }),
  listOpenrouterModels: (apiKey: string, timeoutS: number) =>
    invoke<string[]>("list_openrouter_models", { apiKey, timeoutS }),

  scanPaths: (paths: string[]) => invoke<string[]>("scan_paths_cmd", { paths }),
  inspectQueuedFiles: (paths: string[]) =>
    invoke<ScannedFileInspection[]>("inspect_queued_files", { paths }),
  cancelActiveTasks: () => invoke<void>("cancel_active_tasks"),
  auditFilenames: (paths: string[]) =>
    invoke<FilenameIssue[]>("audit_filenames", { paths }),

  startTranslation: (paths: string[]) =>
    invoke<PrepareTranslationResponse>("start_translation", { paths }),
  retrySingleFile: (path: string) =>
    invoke<void>("retry_single_file", { path }),
  reformatTranslatedNames: (items: ReformatItem[]) =>
    invoke<ReformattedResult[]>("reformat_translated_names", { items }),

  validateFilename: (filename: string) =>
    invoke<{ valid: boolean; reason: string }>("validate_filename", { filename }),
  trimSingleFilename: (filename: string) =>
    invoke<string>("trim_single_filename", { filename }),
  trimAllFilenames: (
    rows: { path: string; translated_name: string; status: string }[]
  ) => invoke<Record<string, string>>("trim_all_filenames", { rows }),

  applyApprovedRenames: (
    pairs: ApplyPair[],
    mode: string,
    skipMissing: boolean
  ) =>
    invoke<ApplyRenamesResponse>("apply_approved_renames", {
      pairs,
      mode,
      skipMissing,
    }),

  listRenameSessions: () => invoke<SessionSummaryDto[]>("list_rename_sessions"),
  inspectSession: (sessionPath: string) =>
    invoke<SessionInspectDto>("inspect_session", { sessionPath }),
  revertRenameSession: (sessionPath: string) =>
    invoke<RevertSessionResponse>("revert_rename_session", { sessionPath }),

  checkForUpdates: () => invoke<UpdateInfo>("check_for_updates_cmd"),
  downloadUpdate: (updateInfo: UpdateInfo) =>
    invoke<string>("download_update_cmd", { updateInfo }),
  cancelUpdateDownload: () => invoke<void>("cancel_update_download"),
  openFolderInExplorer: (path: string) =>
    invoke<void>("open_folder_in_explorer", { path }),
  openExternalUrl: (url: string) =>
    invoke<void>("open_external_url", { url }),
};
