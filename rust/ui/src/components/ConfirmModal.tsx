import type { ReactNode } from "react";

export interface ModalDialogState {
  title: string;
  message: string;
  tone?: "info" | "warning" | "confirm";
  confirmLabel?: string;
  cancelLabel?: string;
  onConfirm?: () => void;
}

interface ConfirmModalProps {
  dialog: ModalDialogState | null;
  onClose: () => void;
  children?: ReactNode;
}

export function ConfirmModal({ dialog, onClose }: ConfirmModalProps) {
  if (!dialog) return null;

  const isConfirm = dialog.tone === "confirm";
  const confirmBtnClass =
    dialog.tone === "warning"
      ? "bg-[#f59e0b] hover:bg-[#d97706] text-white"
      : "bg-[#6366f1] hover:bg-[#4f46e5] text-white";

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4">
      <div className="w-full max-w-md rounded-lg bg-white shadow-xl border border-[#e5e7eb] overflow-hidden">
        <div className="px-4 py-3 border-b border-[#e5e7eb] bg-[#f9fafb]">
          <h2 className="text-[14px] font-semibold text-[#111827]">
            {dialog.title}
          </h2>
        </div>

        <div className="px-4 py-4 text-[12px] text-[#374151] whitespace-pre-wrap select-text">
          {dialog.message}
        </div>

        <div className="px-4 py-2.5 bg-[#f9fafb] border-t border-[#e5e7eb] flex justify-end gap-2">
          {isConfirm && (
            <button
              type="button"
              onClick={onClose}
              className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
            >
              {dialog.cancelLabel ?? "Cancel"}
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              const fn = dialog.onConfirm;
              onClose();
              fn?.();
            }}
            className={`rounded-md px-3.5 py-1.5 font-medium cursor-pointer ${confirmBtnClass}`}
          >
            {dialog.confirmLabel ?? (isConfirm ? "Yes" : "OK")}
          </button>
        </div>
      </div>
    </div>
  );
}
