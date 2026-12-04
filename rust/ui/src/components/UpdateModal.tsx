import type { UpdateInfo } from "../types";

interface UpdateModalProps {
  availableInfo: UpdateInfo | null;
  downloading: boolean;
  downloadBytes: number;
  downloadTotal: number;
  onDownload: (info: UpdateInfo) => void;
  onOpenRelease: (url: string) => void;
  onDismissAvailable: () => void;
  onCancelDownload: () => void;
}

export function UpdateModal({
  availableInfo,
  downloading,
  downloadBytes,
  downloadTotal,
  onDownload,
  onOpenRelease,
  onDismissAvailable,
  onCancelDownload,
}: UpdateModalProps) {
  if (downloading) {
    const pct =
      downloadTotal > 0
        ? Math.min(100, Math.round((downloadBytes / downloadTotal) * 100))
        : 0;
    const mbRead = (downloadBytes / (1024 * 1024)).toFixed(2);
    const mbTotal =
      downloadTotal > 0 ? (downloadTotal / (1024 * 1024)).toFixed(2) : "?";
    return (
      <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4">
        <div className="w-full max-w-md rounded-lg bg-white shadow-xl border border-[#e5e7eb] overflow-hidden">
          <div className="px-4 py-3 border-b border-[#e5e7eb] bg-[#f9fafb]">
            <h2 className="text-[14px] font-semibold text-[#111827]">
              Downloading Update
            </h2>
          </div>
          <div className="p-4 space-y-2">
            <p className="text-[#374151]">
              Downloading verified update ({mbRead} MB / {mbTotal} MB)…
            </p>
            <div className="h-2 bg-[#e5e7eb] rounded-full overflow-hidden">
              <div
                className="h-full bg-[#6366f1] transition-all duration-150"
                style={{ width: `${pct}%` }}
              />
            </div>
          </div>
          <div className="px-4 py-2.5 bg-[#f9fafb] border-t border-[#e5e7eb] flex justify-end">
            <button
              type="button"
              onClick={onCancelDownload}
              className="rounded-md bg-[#fee2e2] hover:bg-[#fecaca] text-[#dc2626] border border-[#fecaca] px-3 py-1.5 font-medium cursor-pointer"
            >
              Cancel
            </button>
          </div>
        </div>
      </div>
    );
  }

  if (!availableInfo) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4">
      <div className="w-full max-w-lg rounded-lg bg-white shadow-xl border border-[#e5e7eb] overflow-hidden">
        <div className="px-4 py-3 border-b border-[#e5e7eb] bg-[#f9fafb]">
          <h2 className="text-[14px] font-semibold text-[#111827]">
            Update Available
          </h2>
        </div>

        <div className="p-4 space-y-3">
          <div className="text-[13px] font-semibold text-[#111827]">
            Folder File Renamer {availableInfo.latest_version} is available.
          </div>
          <p className="text-[#374151]">
            You are running {availableInfo.current_version}. Download the
            verified update now?
          </p>
          {availableInfo.notes && (
            <pre className="max-h-44 overflow-y-auto rounded border border-[#e5e7eb] bg-[#f9fafb] p-2.5 text-[11px] text-[#374151] whitespace-pre-wrap select-text">
              {availableInfo.notes.slice(0, 4000)}
            </pre>
          )}
        </div>

        <div className="px-4 py-2.5 bg-[#f9fafb] border-t border-[#e5e7eb] flex justify-end gap-2">
          <button
            type="button"
            onClick={onDismissAvailable}
            className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
          >
            Later
          </button>
          {availableInfo.release_url && (
            <button
              type="button"
              onClick={() => onOpenRelease(availableInfo.release_url)}
              className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
            >
              Open Release
            </button>
          )}
          <button
            type="button"
            onClick={() => onDownload(availableInfo)}
            className="rounded-md bg-[#6366f1] hover:bg-[#4f46e5] text-white px-3.5 py-1.5 font-medium cursor-pointer"
          >
            Download
          </button>
        </div>
      </div>
    </div>
  );
}
