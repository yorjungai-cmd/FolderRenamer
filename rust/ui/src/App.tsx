import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FilePlus, FolderPlus, Upload } from "lucide-react";
import { api } from "./api";
import { ActionFooter } from "./components/ActionFooter";
import { ConfirmModal, type ModalDialogState } from "./components/ConfirmModal";
import { FixOptionsBar } from "./components/FixOptionsBar";
import { HistoryModal } from "./components/HistoryModal";
import { SettingsModal } from "./components/SettingsModal";
import { TopBar } from "./components/TopBar";
import { UnifiedPreviewTable } from "./components/UnifiedPreviewTable";
import { UpdateModal } from "./components/UpdateModal";
import {
  computeFullPathLen,
  computeWorkspaceCounts,
  getDirname,
  remapRenamedParents,
  getFolderKey,
  inspectionToRow,
  autoNumberDuplicates,
  recheckConflictsForFolders,
  WINDOWS_MAX_PATH,
} from "./logic/previewState";
import type {
  AppConfig,
  FileRow,
  LengthLimitOption,
  RevertSessionResponse,
  TranslationErrorPayload,
  TranslationProgressPayload,
  TranslationResultPayload,
  UpdateInfo,
  UnifiedFilter,
} from "./types";

export default function App() {
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [appVersion, setAppVersion] = useState("0.2.14");
  const [rows, setRows] = useState<FileRow[]>([]);
  const [filter, setFilter] = useState<UnifiedFilter>("all");
  const [searchText, setSearchText] = useState("");
  const [statusMessage, setStatusMessage] = useState("");
  const [isDraggingOver, setIsDraggingOver] = useState(false);

  const [isTranslating, setIsTranslating] = useState(false);
  const [progressDone, setProgressDone] = useState(0);
  const [progressTotal, setProgressTotal] = useState(0);
  const [etaSeconds, setEtaSeconds] = useState<number | null>(null);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [modal, setModal] = useState<ModalDialogState | null>(null);

  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [availableUpdate, setAvailableUpdate] = useState<UpdateInfo | null>(
    null
  );
  const [downloadingUpdate, setDownloadingUpdate] = useState(false);
  const [downloadBytes, setDownloadBytes] = useState(0);
  const [downloadTotal, setDownloadTotal] = useState(0);

  const rowsRef = useRef<FileRow[]>(rows);
  rowsRef.current = rows;

  const inspectAndMergePaths = useCallback(async (rawPaths: string[]) => {
    if (rawPaths.length === 0) return;
    setStatusMessage("Scanning files and checking path length / symbols…");
    try {
      const scanned = await api.scanPaths(rawPaths);
      const existingPaths = rowsRef.current.map((r) => r.path);
      const seen = new Set(existingPaths.map((p) => p.toLowerCase()));
      const mergedPaths = [...existingPaths];
      let addedCount = 0;
      for (const p of scanned) {
        const key = p.toLowerCase();
        if (!seen.has(key)) {
          seen.add(key);
          mergedPaths.push(p);
          addedCount++;
        }
      }

      if (mergedPaths.length === 0) {
        setStatusMessage("No supported files found in the selected location");
        return;
      }

      const inspections = await api.inspectQueuedFiles(mergedPaths);
      const byPath = new Map(
        rowsRef.current.map((r) => [r.path.toLowerCase(), r])
      );

      const nextRows = inspections.map((insp) => {
        const prev = byPath.get(insp.path.toLowerCase());
        const fresh = inspectionToRow(insp);
        if (prev && prev.isTranslated) {
          return {
            ...prev,
            issues: fresh.issues,
            hasProblems: fresh.hasProblems,
            hasCjk: fresh.hasCjk,
            detectedScripts: fresh.detectedScripts,
            scannedFixedName: fresh.scannedFixedName,
          };
        }
        return fresh;
      });

      const checkedRows = recheckConflictsForFolders(nextRows);
      setRows(checkedRows);
      const c = computeWorkspaceCounts(checkedRows);
      setStatusMessage(
        `Added ${addedCount} files · ${c.total} total (${c.problems} with problems, ${c.cjk} CJK)`
      );
    } catch (e) {
      setStatusMessage("");
      setModal({
        title: "Scan Error",
        message: String(e),
        tone: "warning",
      });
    }
  }, []);

  const refreshInspectionsAndTranslations = useCallback(async () => {
    const current = rowsRef.current;
    if (current.length === 0) return;

    const allPaths = current.map((r) => r.path);
    const inspections = await api.inspectQueuedFiles(allPaths);
    const inspMap = new Map(inspections.map((i) => [i.path.toLowerCase(), i]));

    const translatedItems = current
      .filter((r) => r.isTranslated && r.rawTranslatedStem)
      .map((r) => ({
        path: r.path,
        raw_translated_stem: r.rawTranslatedStem!,
      }));

    const reformatted =
      translatedItems.length > 0
        ? await api.reformatTranslatedNames(translatedItems)
        : [];
    const reformatMap = new Map(
      reformatted.map((r) => [r.path.toLowerCase(), r])
    );

    setRows((prev) => {
      const updated = prev.map((row) => {
        const key = row.path.toLowerCase();
        const insp = inspMap.get(key);
        const refmt = reformatMap.get(key);
        if (row.isTranslated && refmt) {
          if (refmt.error) {
            return {
              ...row,
              status: "error" as const,
              errorMessage: refmt.error,
              scannedFixedName: insp?.fixed_name ?? row.scannedFixedName,
              issues: insp?.issues ?? row.issues,
              hasProblems: insp?.has_problems ?? row.hasProblems,
            };
          }
          return {
            ...row,
            newName: refmt.translated_name,
            fullPathLen: refmt.full_path_len,
            pathStillTooLong: refmt.path_still_too_long,
            status:
              refmt.translated_name !== row.originalName
                ? ("ready" as const)
                : ("clean" as const),
            errorMessage: undefined,
            scannedFixedName: insp?.fixed_name ?? row.scannedFixedName,
            issues: insp?.issues ?? row.issues,
            hasProblems: insp?.has_problems ?? row.hasProblems,
          };
        }
        if (insp) {
          const fresh = inspectionToRow(insp);
          // Keep the user's tick unless a fix option made the row (un)fixable.
          const wasFixable = row.newName !== row.originalName;
          const isFixable = fresh.newName !== fresh.originalName;
          return {
            ...fresh,
            checked: wasFixable === isFixable ? row.checked : fresh.checked,
          };
        }
        return row;
      });
      return recheckConflictsForFolders(autoNumberDuplicates(updated));
    });
  }, []);

  // Updates are only checked when the user presses the toolbar button.
  const handleCheckUpdates = useCallback(async () => {
    setCheckingUpdates(true);
    setStatusMessage("Checking for updates…");
    try {
      const info = await api.checkForUpdates();
      setStatusMessage("");
      if (!info.update_available) {
        setModal({
          title: "No Updates",
          message:
            info.message || "You are already running the latest version.",
          tone: "info",
        });
        return;
      }
      setAvailableUpdate(info);
    } catch (e) {
      setStatusMessage("");
      setModal({
        title: "Update Check Failed",
        message: String(e),
        tone: "warning",
      });
    } finally {
      setCheckingUpdates(false);
    }
  }, []);

  useEffect(() => {
    Promise.all([api.getConfig(), api.getAppInfo()]).then(([cfg, info]) => {
      setConfig(cfg);
      setAppVersion(info.version);
    });
  }, []);

  // Listen to Tauri backend events & drag-and-drop
  useEffect(() => {
    const unlisteners: Array<() => void> = [];
    let cancelled = false;

    const setup = async () => {
      const u1 = await listen<{ file_id: string; status: string }>(
        "translation:status",
        (ev) => {
          if (ev.payload.status === "translating") {
            setRows((prev) =>
              prev.map((r) =>
                r.path === ev.payload.file_id
                  ? { ...r, status: "translating" }
                  : r
              )
            );
          }
        }
      );

      const u2 = await listen<TranslationResultPayload>(
        "translation:result",
        (ev) => {
          const {
            file_id,
            raw_translated_stem,
            translated_name,
            full_path_len,
            path_still_too_long,
            error,
          } = ev.payload;

          setRows((prev) =>
            prev.map((r) => {
              if (r.path !== file_id) return r;
              if (error || !translated_name) {
                return {
                  ...r,
                  status: "error",
                  errorMessage: error ?? "Translation failed",
                };
              }
              return {
                ...r,
                newName: translated_name,
                rawTranslatedStem: raw_translated_stem ?? undefined,
                isTranslated: true,
                checked: true,
                status:
                  translated_name !== r.originalName ? "ready" : "clean",
                fullPathLen:
                  full_path_len ??
                  computeFullPathLen(r.folder, translated_name),
                pathStillTooLong: path_still_too_long ?? false,
                errorMessage: undefined,
              };
            })
          );
        }
      );

      const u3 = await listen<TranslationErrorPayload>(
        "translation:error",
        (ev) => {
          setRows((prev) =>
            prev.map((r) =>
              r.path === ev.payload.file_id
                ? {
                    ...r,
                    status: "error",
                    errorMessage: ev.payload.message,
                  }
                : r
            )
          );
        }
      );

      const u4 = await listen<TranslationProgressPayload>(
        "translation:progress",
        (ev) => {
          setProgressDone(ev.payload.done);
          setProgressTotal(ev.payload.total);
        }
      );

      const u5 = await listen<number>("translation:eta", (ev) => {
        setEtaSeconds(ev.payload);
      });

      const u6 = await listen("translation:finished", () => {
        setIsTranslating(false);
        setEtaSeconds(null);
        setRows((prev) => {
          const checked = recheckConflictsForFolders(autoNumberDuplicates(prev));
          const counts = computeWorkspaceCounts(checked);
          if (counts.issuesTotal > 0) {
            setFilter("errors");
          }
          setStatusMessage(
            `Translation and safety checks done · ${counts.readyToApply} files ready to rename`
          );
          return checked;
        });
      });

      const u7 = await listen<{ current: number; total: number }>(
        "update:progress",
        (ev) => {
          setDownloadBytes(ev.payload.current);
          setDownloadTotal(ev.payload.total);
        }
      );

      const u8 = await getCurrentWebview().onDragDropEvent((ev) => {
        if (ev.payload.type === "enter" || ev.payload.type === "over") {
          setIsDraggingOver(true);
        } else if (ev.payload.type === "leave") {
          setIsDraggingOver(false);
        } else if (ev.payload.type === "drop") {
          setIsDraggingOver(false);
          if (ev.payload.paths.length > 0) {
            inspectAndMergePaths(ev.payload.paths);
          }
        }
      });

      if (cancelled) {
        u1();
        u2();
        u3();
        u4();
        u5();
        u6();
        u7();
        u8();
        return;
      }
      unlisteners.push(u1, u2, u3, u4, u5, u6, u7, u8);
    };

    setup();
    return () => {
      cancelled = true;
      unlisteners.forEach((u) => u());
    };
  }, [inspectAndMergePaths]);

  const handleAddFolder = async () => {
    const picked = await openDialog({ directory: true, multiple: false });
    if (typeof picked === "string") {
      await inspectAndMergePaths([picked]);
    }
  };

  const handleAddFiles = async () => {
    const exts = (config?.file_extensions ?? []).map((e) =>
      e.replace(/^\./, "")
    );
    const picked = await openDialog({
      multiple: true,
      filters:
        exts.length > 0
          ? [{ name: "Supported Files", extensions: exts }]
          : undefined,
    });
    if (Array.isArray(picked) && picked.length > 0) {
      await inspectAndMergePaths(picked);
    } else if (typeof picked === "string") {
      await inspectAndMergePaths([picked]);
    }
  };

  // Remove-words / prefix / suffix are one-job tools: empty them after a rename or Clear
  // so they never leak into the next batch.
  const clearOneSessionOptions = useCallback(async () => {
    const cfg = await api.getConfig();
    const cleared = {
      ...cfg,
      quick_fix: { ...cfg.quick_fix, remove_words: [], add_prefix: "", add_suffix: "" },
    };
    await api.saveConfig(cleared);
    setConfig(cleared);
  }, []);

  const handleClear = async () => {
    await api.cancelActiveTasks();
    await clearOneSessionOptions();
    setRows([]);
    setFilter("all");
    setSearchText("");
    setIsTranslating(false);
    setProgressDone(0);
    setProgressTotal(0);
    setEtaSeconds(null);
    setStatusMessage("");
  };

  const handleChangeLengthLimit = async (limit: LengthLimitOption) => {
    const updated = await api.setLengthLimit(limit);
    setConfig(updated);
    await refreshInspectionsAndTranslations();
  };

  const handleFixOptionsChange = async (updated: AppConfig) => {
    setConfig(updated);
    await api.saveConfig(updated);
    await refreshInspectionsAndTranslations();
  };

  const commitRenames = useCallback(
    async (
      targetRows: FileRow[],
      mode: "issues" | "translate",
      skipMissing = false
    ) => {
      const pairs = targetRows
        .filter((r) => r.newName !== r.originalName)
        .map((r) => ({ old_path: r.path, new_name: r.newName }));
      if (pairs.length === 0) return;

      const res = await api.applyApprovedRenames(pairs, mode, skipMissing);
      if (res.kind === "invalid_filenames") {
        setModal({
          title: "Invalid Filenames",
          message: `${res.messages.length} target filename(s) are invalid:\n${res.messages.slice(0, 5).join("\n")}`,
          tone: "warning",
        });
        return;
      }
      if (res.kind === "conflicts" || res.kind === "filesystem_conflicts") {
        setModal({
          title: "Filename Conflict",
          message: res.messages[0],
          tone: "warning",
        });
        return;
      }
      if (res.kind === "missing_sources") {
        setModal({
          title: "Missing Source Files",
          message: res.messages[0],
          tone: "confirm",
          confirmLabel: "Skip & Continue",
          onConfirm: () => {
            commitRenames(targetRows, mode, true);
          },
        });
        return;
      }

      const byOld = new Map(res.results.map((r) => [r.old_path, r]));
      const renamedInOrder = res.results.filter((r) => r.status === "renamed");
      setRows((prev) =>
        remapRenamedParents(prev.map((row) => {
          const item = byOld.get(row.path);
          if (!item) return row;
          if (item.status === "renamed") {
            const folder = getDirname(item.new_path);
            const name =
              item.new_path.split(/[\\/]/).pop() ?? row.newName;
            return {
              ...row,
              path: item.new_path,
              folder,
              originalName: name,
              newName: name,
              scannedFixedName: name,
              status: "applied",
              checked: false,
              issues: [],
              hasProblems: false,
              fullPathLen: computeFullPathLen(folder, name),
              pathStillTooLong: false,
              errorMessage: undefined,
            };
          }
          return {
            ...row,
            status: "error",
            errorMessage: item.error ?? "Rename failed",
          };
        }), renamedInOrder)
      );

      if (res.renamed_count > 0) await clearOneSessionOptions();

      setStatusMessage(
        `Renamed ${res.renamed_count} files${res.failed_count > 0 ? ` · ${res.failed_count} failed` : ""}`
      );
      setModal({
        title: res.failed_count > 0 ? "Apply Complete (With Warnings)" : "Apply Complete",
        message:
          res.failed_count > 0
            ? `${res.renamed_count} file(s) renamed.\n${res.failed_count} file(s) failed.`
            : `✓ ${res.renamed_count} file(s) renamed safely.`,
        tone: res.failed_count > 0 ? "warning" : "info",
      });
    },
    [clearOneSessionOptions]
  );

  const handleFixProblems = () => {
    const targets = rows.filter(
      (r) =>
        r.checked &&
        r.status !== "applied" &&
        r.status !== "error" &&
        r.status !== "conflict" &&
        r.newName !== r.originalName
    );
    if (targets.length === 0) return;
    setModal({
      title: "Fix Problems",
      message: `Fix ${targets.length} problem filenames?\n(Fixes forbidden characters and duplicates, and trims name/path length, without translating)`,
      tone: "confirm",
      confirmLabel: `Fix ${targets.length} File(s)`,
      onConfirm: () => {
        commitRenames(targets, "issues");
      },
    });
  };

  const handleFixAndTranslate = async () => {
    if (isTranslating) return;
    const cjkTargets = rows.filter(
      (r) => r.checked && r.hasCjk && r.status !== "applied"
    );

    if (cjkTargets.length === 0) {
      // Fallback: if no CJK files checked, just run Fix Problems if any fixable files exist.
      handleFixProblems();
      return;
    }

    if (config) {
      const hasKey =
        (config.provider === "deepl" && config.deepl_key.trim().length > 0) ||
        (config.provider === "openrouter" &&
          config.openrouter_key.trim().length > 0);
      if (!hasKey) {
        setModal({
          title: "No API key set",
          message:
            "Add a DeepL or OpenRouter API key in Settings before using Fix + Translate",
          tone: "warning",
        });
        return;
      }
    }

    setStatusMessage(`Preparing to translate ${cjkTargets.length} files…`);
    try {
      const prep = await api.startTranslation(cjkTargets.map((r) => r.path));
      if (!prep.started) {
        setStatusMessage("No Chinese/Japanese/Korean text to translate");
        return;
      }
      setProgressDone(0);
      setProgressTotal(prep.total_jobs);
      setIsTranslating(true);
    } catch (e) {
      setModal({
        title: "Translation Error",
        message: String(e),
        tone: "warning",
      });
    }
  };

  const handleApplyChanges = () => {
    const targets = rows.filter(
      (r) =>
        r.checked &&
        r.status !== "applied" &&
        r.status !== "error" &&
        r.status !== "conflict" &&
        r.newName !== r.originalName
    );
    if (targets.length === 0) return;
    commitRenames(targets, "translate");
  };

  const handleRescan = async () => {
    const paths = rows.map((r) => r.path);
    setRows([]);
    setFilter("all");
    if (paths.length > 0) {
      await inspectAndMergePaths(paths);
    }
  };

  const handleToggleRow = (path: string) => {
    setRows((prev) => {
      const next = prev.map((r) =>
        r.path === path ? { ...r, checked: !r.checked } : r
      );
      return recheckConflictsForFolders(next, new Set([getFolderKey(path)]));
    });
  };

  const handleToggleAllVisible = (paths: string[], checked: boolean) => {
    const set = new Set(paths);
    setRows((prev) => {
      const dirty = new Set<string>();
      const next = prev.map((r) => {
        if (!set.has(r.path)) return r;
        dirty.add(getFolderKey(r.path));
        return { ...r, checked };
      });
      return recheckConflictsForFolders(next, dirty);
    });
  };

  const handleCommitEdit = async (path: string, newName: string) => {
    const res = await api.validateFilename(newName);
    setRows((prev) => {
      const next = prev.map((r) => {
        if (r.path !== path) return r;
        const fullPathLen = computeFullPathLen(r.folder, newName);
        if (!res.valid) {
          return {
            ...r,
            newName,
            status: "error" as const,
            errorMessage: res.reason,
            fullPathLen,
            pathStillTooLong: fullPathLen >= WINDOWS_MAX_PATH,
          };
        }
        return {
          ...r,
          newName,
          rawTranslatedStem: undefined,
          checked: newName !== r.originalName,
          status:
            newName !== r.originalName ? ("ready" as const) : ("clean" as const),
          errorMessage: undefined,
          fullPathLen,
          pathStillTooLong: fullPathLen >= WINDOWS_MAX_PATH,
        };
      });
      return recheckConflictsForFolders(next, new Set([getFolderKey(path)]));
    });
  };

  const handleRetryFile = async (path: string) => {
    setRows((prev) =>
      prev.map((r) =>
        r.path === path
          ? { ...r, status: "translating", errorMessage: undefined }
          : r
      )
    );
    try {
      await api.retrySingleFile(path);
    } catch (e) {
      setModal({
        title: "Retry Failed",
        message: String(e),
        tone: "warning",
      });
    }
  };

  const handleReverted = async (res: RevertSessionResponse) => {
    const pairMap = new Map(
      res.reverted_pairs.map((p) => [p.new_path.toLowerCase(), p.old_path])
    );
    if (pairMap.size > 0 && rows.length > 0) {
      const updatedPaths = rows.map(
        (r) => pairMap.get(r.path.toLowerCase()) ?? r.path
      );
      setRows([]);
      await inspectAndMergePaths(updatedPaths);
    }
    setModal({
      title: "Revert Complete",
      message: `Reverted: ${res.reverted}\nSkipped (not found / already reverted): ${res.skipped}\nFailed: ${res.failed}`,
      tone: "info",
    });
  };

  const handleStartUpdateDownload = async (info: UpdateInfo) => {
    setAvailableUpdate(null);
    setDownloadingUpdate(true);
    setDownloadBytes(0);
    setDownloadTotal(info.asset_size);
    try {
      const path = await api.downloadUpdate(info);
      setDownloadingUpdate(false);
      await api.openFolderInExplorer(path);
      setModal({
        title: "Update Ready",
        message:
          "The update was downloaded and verified.\n\nClose Folder File Renamer, then run the downloaded EXE or replace your current copy.",
        tone: "info",
      });
    } catch (e) {
      setDownloadingUpdate(false);
      setModal({
        title: "Update Download Failed",
        message: String(e),
        tone: "warning",
      });
    }
  };

  const counts = useMemo(() => computeWorkspaceCounts(rows), [rows]);
  const hasTranslatedRows = useMemo(
    () => rows.some((r) => r.isTranslated),
    [rows]
  );

  return (
    <div
      className="h-screen w-screen flex flex-col bg-[#f0f2f5] text-[#111827] overflow-hidden relative"
      data-version={appVersion}
    >
      <TopBar
        hasFiles={rows.length > 0}
        isTranslating={isTranslating}
        isCheckingUpdates={checkingUpdates}
        lengthLimit={config?.max_filename_chars ?? 0}
        onChangeLengthLimit={handleChangeLengthLimit}
        onAddFolder={handleAddFolder}
        onAddFiles={handleAddFiles}
        onClear={handleClear}
        onOpenHistory={() => setHistoryOpen(true)}
        onOpenSettings={() => setSettingsOpen(true)}
        onCheckUpdates={handleCheckUpdates}
      />

      <main className="flex-1 flex flex-col min-h-0">
        {rows.length === 0 ? (
          <div className="flex-1 flex items-center justify-center p-6">
            <div className="w-full max-w-lg rounded-xl border-2 border-dashed border-[#cbd5e1] bg-white px-8 py-12 text-center shadow-xs">
              <div className="mx-auto mb-3 w-12 h-12 rounded-full bg-[#eef2ff] text-[#6366f1] flex items-center justify-center">
                <Upload className="w-6 h-6" />
              </div>
              <h1 className="text-[16px] font-semibold text-[#111827]">
                Drop files or folders here
              </h1>
              <p className="mt-1.5 text-[12px] text-[#6b7280] leading-relaxed">
                They are scanned for filename problems, path length (Windows &lt; 260) and forbidden symbols,
                and Chinese, Japanese and Korean names are detected automatically
              </p>

              <div className="mt-6 flex items-center justify-center gap-3">
                <button
                  type="button"
                  onClick={handleAddFolder}
                  className="inline-flex items-center gap-1.5 rounded-md bg-[#6366f1] hover:bg-[#4f46e5] text-white px-4 py-2 font-medium cursor-pointer"
                >
                  <FolderPlus className="w-4 h-4" />
                  Add Folder
                </button>
                <button
                  type="button"
                  onClick={handleAddFiles}
                  className="inline-flex items-center gap-1.5 rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-4 py-2 font-medium cursor-pointer"
                >
                  <FilePlus className="w-4 h-4" />
                  Add Files
                </button>
              </div>
            </div>
          </div>
        ) : (
          <>
          {config && (
            <FixOptionsBar
              config={config}
              disabled={isTranslating}
              onChange={handleFixOptionsChange}
            />
          )}
          <UnifiedPreviewTable
            rows={rows}
            filter={filter}
            searchText={searchText}
            onFilterChange={setFilter}
            onSearchChange={setSearchText}
            onToggleRow={handleToggleRow}
            onToggleAllVisible={handleToggleAllVisible}
            onCommitEdit={handleCommitEdit}
            onRetryFile={handleRetryFile}
          />
          </>
        )}
      </main>

      <ActionFooter
        totalFiles={counts.total}
        problemsCount={counts.problems}
        fixableCount={counts.fixableChecked}
        cjkCheckedCount={counts.cjkChecked}
        readyToApplyCount={counts.readyToApply}
        hasTranslatedRows={hasTranslatedRows}
        isTranslating={isTranslating}
        progressDone={progressDone}
        progressTotal={progressTotal}
        etaSeconds={etaSeconds}
        statusMessage={statusMessage}
        onFixProblems={handleFixProblems}
        onFixAndTranslate={handleFixAndTranslate}
        onApplyChanges={handleApplyChanges}
        onStopTranslation={() => api.cancelActiveTasks()}
        onRescan={handleRescan}
      />

      {isDraggingOver && (
        <div className="fixed inset-0 z-40 bg-[#6366f1]/15 border-4 border-dashed border-[#6366f1] flex items-center justify-center pointer-events-none">
          <div className="rounded-xl bg-white/95 px-6 py-4 shadow-lg text-[14px] font-semibold text-[#4f46e5]">
            Drop files or folders to add and scan them
          </div>
        </div>
      )}

      {config && (
        <SettingsModal
          open={settingsOpen}
          config={config}
          onClose={() => setSettingsOpen(false)}
          onSaved={async (updated) => {
            setConfig(updated);
            await refreshInspectionsAndTranslations();
          }}
        />
      )}

      <HistoryModal
        open={historyOpen}
        onClose={() => setHistoryOpen(false)}
        onReverted={handleReverted}
      />

      <UpdateModal
        availableInfo={availableUpdate}
        downloading={downloadingUpdate}
        downloadBytes={downloadBytes}
        downloadTotal={downloadTotal}
        onDownload={handleStartUpdateDownload}
        onOpenRelease={(url) => api.openExternalUrl(url)}
        onDismissAvailable={() => setAvailableUpdate(null)}
        onCancelDownload={() => api.cancelUpdateDownload()}
      />

      <ConfirmModal dialog={modal} onClose={() => setModal(null)} />
    </div>
  );
}
