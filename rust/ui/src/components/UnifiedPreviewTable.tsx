import { useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Pencil, RotateCcw, Search, X } from "lucide-react";
import {
  WINDOWS_MAX_PATH,
  computeWorkspaceCounts,
  matchesUnifiedFilter,
} from "../logic/previewState";
import type { FileRow, UnifiedFilter } from "../types";

interface UnifiedPreviewTableProps {
  rows: FileRow[];
  filter: UnifiedFilter;
  searchText: string;
  onFilterChange: (filter: UnifiedFilter) => void;
  onSearchChange: (text: string) => void;
  onToggleRow: (path: string) => void;
  onToggleAllVisible: (paths: string[], checked: boolean) => void;
  onCommitEdit: (path: string, newName: string) => void;
  onRetryFile: (path: string) => void;
}

function scriptBadge(script: string): { label: string; cls: string } {
  switch (script) {
    case "Japanese":
      return {
        label: "JA",
        cls: "bg-indigo-50 text-indigo-700 border-indigo-200",
      };
    case "Chinese":
      return {
        label: "ZH",
        cls: "bg-sky-50 text-sky-700 border-sky-200",
      };
    case "Korean":
      return {
        label: "KO",
        cls: "bg-violet-50 text-violet-700 border-violet-200",
      };
    default:
      return {
        label: script,
        cls: "bg-gray-100 text-gray-700 border-gray-200",
      };
  }
}

function StatusPill({ row }: { row: FileRow }) {
  switch (row.status) {
    case "translating":
      return (
        <span className="inline-flex items-center px-2 py-0.5 rounded-full text-[11px] font-medium bg-indigo-50 text-[#6366f1] border border-indigo-200">
          Translating…
        </span>
      );
    case "conflict":
      return (
        <span
          title="The new name clashes with another file in the same folder"
          className="inline-flex items-center px-2 py-0.5 rounded-full text-[11px] font-medium bg-amber-50 text-[#b45309] border border-amber-200"
        >
          Duplicate
        </span>
      );
    case "error":
      return (
        <span
          title={row.errorMessage || "An error occurred"}
          className="inline-flex items-center px-2 py-0.5 rounded-full text-[11px] font-medium bg-red-50 text-[#dc2626] border border-red-200"
        >
          Error
        </span>
      );
    case "applied":
      return (
        <span className="inline-flex items-center px-2 py-0.5 rounded-full text-[11px] font-medium bg-emerald-50 text-[#059669] border border-emerald-200">
          Renamed
        </span>
      );
    case "ready":
      return (
        <span className="inline-flex items-center px-2 py-0.5 rounded-full text-[11px] font-medium bg-emerald-50 text-[#059669] border border-emerald-200">
          {row.isTranslated ? "Translated" : "Ready to fix"}
        </span>
      );
    case "clean":
      return (
        <span className="inline-flex items-center px-2 py-0.5 rounded-full text-[11px] font-medium bg-gray-100 text-[#6b7280] border border-gray-200">
          {row.hasCjk ? "To translate" : "OK"}
        </span>
      );
  }
}

export function UnifiedPreviewTable({
  rows,
  filter,
  searchText,
  onFilterChange,
  onSearchChange,
  onToggleRow,
  onToggleAllVisible,
  onCommitEdit,
  onRetryFile,
}: UnifiedPreviewTableProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [editingPath, setEditingPath] = useState<string | null>(null);
  const [draftName, setDraftName] = useState("");

  const counts = useMemo(() => computeWorkspaceCounts(rows), [rows]);

  const visibleRows = useMemo(
    () => rows.filter((r) => matchesUnifiedFilter(r, filter, searchText)),
    [rows, filter, searchText]
  );

  const virtualizer = useVirtualizer({
    count: visibleRows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 52,
    overscan: 10,
  });

  const selectableVisible = useMemo(
    () => visibleRows.filter((r) => r.status !== "applied"),
    [visibleRows]
  );
  const allVisibleChecked =
    selectableVisible.length > 0 &&
    selectableVisible.every((r) => r.checked);

  const startEdit = (row: FileRow) => {
    if (row.status === "applied" || row.status === "translating") return;
    setEditingPath(row.path);
    setDraftName(row.newName);
  };

  const commitEdit = (path: string) => {
    setEditingPath(null);
    onCommitEdit(path, draftName);
  };

  const tabs: {
    key: UnifiedFilter;
    label: string;
    count: number;
    badgeCls?: string;
    hidden?: boolean;
  }[] = [
    { key: "all", label: "All", count: counts.total },
    {
      key: "problems",
      label: "Problems",
      count: counts.problems,
      badgeCls: counts.problems > 0 ? "text-[#b45309]" : undefined,
    },
    {
      key: "cjk",
      label: "CJK (Chinese/Japanese/Korean)",
      count: counts.cjk,
      badgeCls: counts.cjk > 0 ? "text-[#4f46e5]" : undefined,
    },
    {
      key: "ready",
      label: "Ready to rename",
      count: counts.readyToApply,
      badgeCls: counts.readyToApply > 0 ? "text-[#059669]" : undefined,
    },
    {
      key: "errors",
      label: "Duplicates / errors",
      count: counts.issuesTotal,
      badgeCls: "text-[#dc2626]",
      hidden: counts.issuesTotal === 0 && filter !== "errors",
    },
  ];

  return (
    <section className="flex-1 flex flex-col min-h-0 bg-white">
      {/* Compact Filter Strip */}
      <div className="flex items-center justify-between gap-2 px-3.5 py-2 bg-[#f9fafb] border-b border-[#e5e7eb] shrink-0 flex-wrap">
        <div className="flex items-center gap-1.5 flex-wrap">
          {tabs
            .filter((t) => !t.hidden)
            .map((t) => {
              const active = filter === t.key;
              return (
                <button
                  key={t.key}
                  type="button"
                  onClick={() => onFilterChange(t.key)}
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] font-medium border cursor-pointer transition-colors ${
                    active
                      ? "bg-[#eef2ff] text-[#4f46e5] border-[#c7d2fe]"
                      : "bg-white text-[#374151] border-[#e5e7eb] hover:bg-[#f3f4f6]"
                  }`}
                >
                  <span>{t.label}</span>
                  <span
                    className={`text-[11px] font-semibold tabular-nums ${
                      active ? "text-[#4f46e5]" : t.badgeCls || "text-[#9ca3af]"
                    }`}
                  >
                    {t.count}
                  </span>
                </button>
              );
            })}
        </div>

        <div className="relative flex items-center">
          <Search className="w-3.5 h-3.5 text-[#9ca3af] absolute left-2.5 pointer-events-none" />
          <input
            type="text"
            value={searchText}
            onChange={(e) => onSearchChange(e.target.value)}
            placeholder="Search file or folder names…"
            className="w-56 rounded-md border border-[#e5e7eb] bg-white pl-7 pr-6 py-1 text-[12px] focus:outline-none focus:border-[#6366f1]"
          />
          {searchText && (
            <button
              type="button"
              onClick={() => onSearchChange("")}
              className="absolute right-1.5 text-[#9ca3af] hover:text-[#374151] cursor-pointer"
              title="Clear search"
            >
              <X className="w-3 h-3" />
            </button>
          )}
        </div>
      </div>

      {/* Table Header */}
      <div className="grid grid-cols-[38px_1fr_1fr_150px] items-center bg-[#f9fafb] border-b border-[#e5e7eb] text-[11px] font-semibold text-[#6b7280] shrink-0">
        <div className="flex items-center justify-center py-2">
          <input
            type="checkbox"
            checked={allVisibleChecked}
            onChange={(e) =>
              onToggleAllVisible(
                selectableVisible.map((r) => r.path),
                e.target.checked
              )
            }
            title="Select / deselect all shown"
            className="accent-[#6366f1] cursor-pointer"
          />
        </div>
        <div className="px-2 py-2">Original file &amp; problems</div>
        <div className="px-2 py-2">New name (double-click to edit)</div>
        <div className="px-2 py-2 text-right pr-3">Status / actions</div>
      </div>

      {/* Virtualized Rows */}
      <div ref={scrollRef} className="flex-1 overflow-y-auto relative">
        {visibleRows.length === 0 ? (
          <div className="flex items-center justify-center h-full text-[#9ca3af] text-[12px]">
            No files match this filter
          </div>
        ) : (
          <div
            style={{
              height: `${virtualizer.getTotalSize()}px`,
              width: "100%",
              position: "relative",
            }}
          >
            {virtualizer.getVirtualItems().map((vRow) => {
              const row = visibleRows[vRow.index];
              const isEditing = editingPath === row.path;
              const nameChanged = row.newName !== row.originalName;
              const charLen = Array.from(row.newName).length;
              const pathWarn = row.pathStillTooLong || row.fullPathLen >= WINDOWS_MAX_PATH;

              return (
                <div
                  key={row.path}
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    width: "100%",
                    height: `${vRow.size}px`,
                    transform: `translateY(${vRow.start}px)`,
                  }}
                  className={`grid grid-cols-[38px_1fr_1fr_150px] items-center border-b border-[#f3f4f6] hover:bg-[#f8fafc] ${
                    row.status === "error"
                      ? "bg-red-50/40"
                      : row.status === "conflict"
                      ? "bg-amber-50/40"
                      : ""
                  }`}
                >
                  {/* Checkbox */}
                  <div className="flex items-center justify-center">
                    <input
                      type="checkbox"
                      disabled={row.status === "applied"}
                      checked={row.checked}
                      onChange={() => onToggleRow(row.path)}
                      className="accent-[#6366f1] cursor-pointer disabled:opacity-40"
                    />
                  </div>

                  {/* Original + Folder + Issue/Script Badges */}
                  <div className="px-2 min-w-0 flex flex-col justify-center gap-0.5">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span
                        className="truncate text-[#111827] font-medium select-text"
                        title={row.path}
                      >
                        {row.originalName}
                      </span>
                      {row.detectedScripts.map((sc) => {
                        const b = scriptBadge(sc);
                        return (
                          <span
                            key={sc}
                            className={`shrink-0 px-1.5 py-0 rounded text-[10px] font-semibold border ${b.cls}`}
                          >
                            {b.label}
                          </span>
                        );
                      })}
                    </div>
                    <div className="flex items-center gap-1.5 min-w-0 overflow-hidden">
                      <span
                        className="truncate text-[11px] text-[#9ca3af]"
                        title={row.folder}
                      >
                        {row.folder}
                      </span>
                      {row.issues.slice(0, 3).map((iss) => (
                        <span
                          key={iss}
                          className="shrink-0 px-1.5 py-0 rounded text-[10px] font-medium bg-amber-50 text-[#b45309] border border-amber-200"
                        >
                          {iss}
                        </span>
                      ))}
                      {row.issues.length > 3 && (
                        <span
                          className="shrink-0 text-[10px] text-[#b45309]"
                          title={row.issues.join("\n")}
                        >
                          +{row.issues.length - 3}
                        </span>
                      )}
                    </div>
                  </div>

                  {/* New Name + Path/Char Metrics */}
                  <div
                    className="px-2 min-w-0 flex flex-col justify-center gap-0.5"
                    onDoubleClick={() => startEdit(row)}
                  >
                    {isEditing ? (
                      <input
                        autoFocus
                        type="text"
                        value={draftName}
                        onChange={(e) => setDraftName(e.target.value)}
                        onBlur={() => commitEdit(row.path)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            commitEdit(row.path);
                          } else if (e.key === "Escape") {
                            e.preventDefault();
                            setEditingPath(null);
                          }
                        }}
                        className="w-full rounded border border-[#6366f1] bg-white px-2 py-1 text-[12px] text-[#111827] focus:outline-none select-text"
                      />
                    ) : (
                      <>
                        <div
                          className={`truncate font-medium select-text ${
                            row.status === "error"
                              ? "text-[#dc2626]"
                              : row.status === "conflict"
                              ? "text-[#b45309]"
                              : row.status === "applied"
                              ? "text-[#059669]"
                              : nameChanged
                              ? "text-[#111827]"
                              : "text-[#9ca3af]"
                          }`}
                          title={
                            row.errorMessage ||
                            row.newName
                          }
                        >
                          {row.errorMessage
                            ? `Error: ${row.errorMessage}`
                            : row.newName}
                        </div>
                        <div className="flex items-center gap-2 text-[10px]">
                          <span className="text-[#9ca3af] tabular-nums">
                            {charLen} chars
                          </span>
                          <span
                            className={`tabular-nums ${
                              pathWarn
                                ? "text-[#dc2626] font-semibold"
                                : "text-[#9ca3af]"
                            }`}
                            title={
                              pathWarn
                                ? "Full path is still over 260 characters (folders nested too deep)"
                                : "Full path length after renaming"
                            }
                          >
                            path {row.fullPathLen}/260
                            {pathWarn ? " ⚠" : ""}
                          </span>
                        </div>
                      </>
                    )}
                  </div>

                  {/* Status & Actions */}
                  <div className="px-2 pr-3 flex items-center justify-end gap-1.5">
                    <StatusPill row={row} />
                    {row.status === "error" && (
                      <button
                        type="button"
                        onClick={() => onRetryFile(row.path)}
                        title="Retry translating this file"
                        className="w-6 h-6 inline-flex items-center justify-center rounded border border-[#e5e7eb] bg-white hover:bg-[#f3f4f6] text-[#374151] cursor-pointer"
                      >
                        <RotateCcw className="w-3 h-3" />
                      </button>
                    )}
                    {row.status !== "applied" && row.status !== "translating" && (
                      <button
                        type="button"
                        onClick={() => startEdit(row)}
                        title="Edit the name manually"
                        className="w-6 h-6 inline-flex items-center justify-center rounded border border-[#e5e7eb] bg-white hover:bg-[#f3f4f6] text-[#374151] cursor-pointer"
                      >
                        <Pencil className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
