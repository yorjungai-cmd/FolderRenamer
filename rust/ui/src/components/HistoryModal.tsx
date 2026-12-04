import { useEffect, useState } from "react";
import { History, RotateCcw } from "lucide-react";
import { api } from "../api";
import { getBasename } from "../logic/previewState";
import type {
  RevertSessionResponse,
  SessionInspectDto,
  SessionSummaryDto,
} from "../types";

interface HistoryModalProps {
  open: boolean;
  onClose: () => void;
  onReverted: (result: RevertSessionResponse) => void;
}

export function HistoryModal({ open, onClose, onReverted }: HistoryModalProps) {
  const [sessions, setSessions] = useState<SessionSummaryDto[]>([]);
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [inspect, setInspect] = useState<SessionInspectDto | null>(null);
  const [loadingList, setLoadingList] = useState(false);
  const [reverting, setReverting] = useState(false);
  const [confirming, setConfirming] = useState(false);

  useEffect(() => {
    if (!open) return;
    setConfirming(false);
    setLoadingList(true);
    api
      .listRenameSessions()
      .then((list) => {
        setSessions(list);
        if (list.length > 0) {
          setSelectedPath(list[0].path);
        } else {
          setSelectedPath(null);
          setInspect(null);
        }
      })
      .finally(() => setLoadingList(false));
  }, [open]);

  useEffect(() => {
    if (!open || !selectedPath) return;
    let cancelled = false;
    api.inspectSession(selectedPath).then((res) => {
      if (!cancelled) setInspect(res);
    });
    return () => {
      cancelled = true;
    };
  }, [open, selectedPath]);

  if (!open) return null;

  const warnings: string[] = [];
  if (inspect) {
    if (inspect.already_reverted > 0) {
      warnings.push(`${inspect.already_reverted} already reverted`);
    }
    if (inspect.missing > 0) {
      warnings.push(`${inspect.missing} moved/deleted (will be skipped)`);
    }
    if (inspect.blocked > 0) {
      warnings.push(
        `${inspect.blocked} blocked because original filename already exists`
      );
    }
  }

  const doRevert = async () => {
    if (!selectedPath) return;
    setReverting(true);
    try {
      const res = await api.revertRenameSession(selectedPath);
      onReverted(res);
      onClose();
    } finally {
      setReverting(false);
      setConfirming(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4">
      <div className="w-full max-w-[780px] h-[520px] max-h-[90vh] flex flex-col rounded-lg bg-white shadow-xl border border-[#e5e7eb] overflow-hidden">
        {/* Header */}
        <div className="px-4 py-3 border-b border-[#e5e7eb] bg-white flex items-center gap-2 shrink-0">
          <History className="w-4 h-4 text-[#374151]" />
          <h2 className="text-[15px] font-semibold text-[#111827]">
            Rename History
          </h2>
        </div>

        {/* Body split */}
        <div className="flex-1 flex min-h-0">
          {/* Left: Sessions */}
          <div className="w-60 border-r border-[#e5e7eb] flex flex-col bg-white shrink-0">
            <div className="px-3 py-1.5 text-[10px] font-semibold text-[#9ca3af] uppercase border-b border-[#e5e7eb]">
              Past Sessions
            </div>
            <div className="flex-1 overflow-y-auto">
              {loadingList ? (
                <div className="p-3 text-[#9ca3af]">Loading…</div>
              ) : sessions.length === 0 ? (
                <div className="p-3 text-[#9ca3af]">No sessions yet.</div>
              ) : (
                sessions.map((s) => {
                  const ts = s.timestamp.slice(0, 16).replace("T", ", ");
                  const active = selectedPath === s.path;
                  return (
                    <button
                      key={s.path}
                      type="button"
                      onClick={() => {
                        setConfirming(false);
                        setSelectedPath(s.path);
                      }}
                      className={`w-full text-left px-3 py-2 border-b border-[#f3f4f6] cursor-pointer ${
                        active
                          ? "bg-[#eef2ff] border-l-3 border-l-[#6366f1]"
                          : "hover:bg-[#f9fafb]"
                      } ${s.reverted ? "text-[#9ca3af]" : "text-[#111827]"}`}
                    >
                      <div className="font-medium truncate">
                        {ts}
                        {s.reverted ? " (reverted)" : ""}
                      </div>
                      <div className="text-[11px] text-[#6b7280]">
                        {s.renamed_count} files renamed
                      </div>
                    </button>
                  );
                })
              )}
            </div>
          </div>

          {/* Right: Session details */}
          <div className="flex-1 flex flex-col min-w-0">
            <div className="px-3 py-1.5 text-[10px] font-semibold text-[#9ca3af] uppercase border-b border-[#e5e7eb] shrink-0">
              {inspect
                ? `${inspect.timestamp.slice(0, 16).replace("T", " ")}  ·  ${inspect.total_renamed} files  ·  ${inspect.provider.toUpperCase()}`
                : ""}
            </div>

            {warnings.length > 0 && (
              <div className="px-3 py-1.5 bg-[#fffbeb] text-[#92400e] border-b border-[#fcd34d] text-[11px] shrink-0">
                ⚠ {warnings.join(" · ")}
              </div>
            )}

            <div className="grid grid-cols-[28px_1fr_1fr] bg-[#f9fafb] border-b border-[#e5e7eb] text-[10px] font-semibold text-[#9ca3af] uppercase shrink-0">
              <div className="px-1.5 py-1 text-center" />
              <div className="px-2 py-1">Current Name → restore to</div>
              <div className="px-2 py-1">Original Name</div>
            </div>

            <div className="flex-1 overflow-y-auto">
              {inspect?.entries.map((entry, idx) => {
                const iconMeta = {
                  ready: {
                    icon: "✓",
                    cls: "text-[#10b981]",
                    tip: "Ready to revert",
                  },
                  reverted: {
                    icon: "↺",
                    cls: "text-[#6366f1]",
                    tip: "Already reverted",
                  },
                  missing: {
                    icon: "⚠",
                    cls: "text-[#f59e0b]",
                    tip: "File moved or deleted",
                  },
                  blocked: {
                    icon: "⛔",
                    cls: "text-[#ef4444]",
                    tip: "Original filename already exists on disk",
                  },
                }[entry.state];
                const isReady = entry.state === "ready";
                return (
                  <div
                    key={`${entry.old_path}-${idx}`}
                    className="grid grid-cols-[28px_1fr_1fr] items-center border-b border-[#f3f4f6] text-[12px] py-1"
                  >
                    <div
                      className={`text-center font-bold ${iconMeta.cls}`}
                      title={iconMeta.tip}
                    >
                      {iconMeta.icon}
                    </div>
                    <div
                      className={`px-2 truncate select-text ${
                        isReady ? "text-[#6b7280]" : "text-[#d1d5db]"
                      }`}
                      title={entry.new_path}
                    >
                      {getBasename(entry.new_path)}
                    </div>
                    <div
                      className={`px-2 truncate select-text ${
                        isReady ? "text-[#111827]" : "text-[#9ca3af]"
                      }`}
                      title={entry.old_path}
                    >
                      {getBasename(entry.old_path)}
                    </div>
                  </div>
                );
              })}

              {inspect && inspect.truncated_count > 0 && (
                <div className="px-3 py-2 text-[#9ca3af]">
                  … {inspect.truncated_count} more files
                </div>
              )}
            </div>
          </div>
        </div>

        {/* Footer */}
        <div className="bg-[#f9fafb] border-t border-[#e5e7eb] px-4 py-2.5 flex items-center justify-between gap-2 shrink-0">
          <span className="text-[10px] text-[#9ca3af]">
            Reverting restores original filenames without overwriting existing
            files.
          </span>

          <div className="flex items-center gap-2">
            {confirming ? (
              <>
                <span className="text-[11px] text-[#dc2626] font-medium">
                  Restore {inspect?.revertible ?? 0} file(s)?
                </span>
                <button
                  type="button"
                  disabled={reverting}
                  onClick={doRevert}
                  className="rounded-md bg-[#dc2626] hover:bg-[#b91c1c] text-white px-3 py-1.5 font-medium cursor-pointer"
                >
                  Confirm Revert
                </button>
                <button
                  type="button"
                  onClick={() => setConfirming(false)}
                  className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
                >
                  Cancel
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  onClick={onClose}
                  className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
                >
                  Close
                </button>
                <button
                  type="button"
                  disabled={!inspect || inspect.revertible === 0}
                  onClick={() => setConfirming(true)}
                  className="inline-flex items-center gap-1.5 rounded-md bg-[#fee2e2] hover:bg-[#fecaca] disabled:opacity-50 disabled:cursor-not-allowed text-[#dc2626] border border-[#fecaca] px-3 py-1.5 font-medium cursor-pointer"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  Revert {inspect?.revertible ?? 0} File
                  {inspect?.revertible === 1 ? "" : "s"}
                </button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
