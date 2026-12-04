import {
  FilePlus,
  FolderPlus,
  History,
  RefreshCw,
  Settings,
  Trash2,
} from "lucide-react";
import type { LengthLimitOption } from "../types";

interface TopBarProps {
  hasFiles: boolean;
  isTranslating: boolean;
  isCheckingUpdates: boolean;
  lengthLimit: number;
  onChangeLengthLimit: (limit: LengthLimitOption) => void;
  onAddFolder: () => void;
  onAddFiles: () => void;
  onClear: () => void;
  onOpenHistory: () => void;
  onOpenSettings: () => void;
  onCheckUpdates: () => void;
}

const LENGTH_OPTIONS: { value: LengthLimitOption; label: string }[] = [
  { value: 0, label: "ไม่ลิมิท" },
  { value: 200, label: "< 200" },
  { value: 150, label: "< 150" },
  { value: 100, label: "< 100" },
];

export function TopBar({
  hasFiles,
  isTranslating,
  isCheckingUpdates,
  lengthLimit,
  onChangeLengthLimit,
  onAddFolder,
  onAddFiles,
  onClear,
  onOpenHistory,
  onOpenSettings,
  onCheckUpdates,
}: TopBarProps) {
  return (
    <header className="flex items-center justify-between gap-3 bg-[#f9fafb] border-b border-[#e5e7eb] px-3.5 py-2 shrink-0 flex-wrap">
      {/* Left: Add / Clear */}
      <div className="flex items-center gap-2">
        <button
          type="button"
          onClick={onAddFolder}
          title="เลือกโฟลเดอร์เพื่อสแกนหาปัญหาและชื่อไฟล์อัตโนมัติ"
          className="inline-flex items-center gap-1.5 rounded-md bg-[#6366f1] hover:bg-[#4f46e5] text-white px-3 py-1.5 font-medium cursor-pointer transition-colors"
        >
          <FolderPlus className="w-3.5 h-3.5" />
          Add Folder
        </button>

        <button
          type="button"
          onClick={onAddFiles}
          title="เลือกไฟล์เพื่อสแกนหาปัญหาอัตโนมัติ"
          className="inline-flex items-center gap-1.5 rounded-md bg-white hover:bg-[#f3f4f6] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer transition-colors"
        >
          <FilePlus className="w-3.5 h-3.5" />
          Add Files
        </button>

        {hasFiles && (
          <button
            type="button"
            onClick={onClear}
            title="ล้างรายการไฟล์ทั้งหมดและหยุดงานที่กำลังทำ"
            className="inline-flex items-center gap-1 rounded-md bg-[#fee2e2] hover:bg-[#fecaca] text-[#dc2626] border border-[#fecaca] px-2.5 py-1.5 font-medium cursor-pointer transition-colors"
          >
            <Trash2 className="w-3.5 h-3.5" />
            Clear
          </button>
        )}
      </div>

      {/* Center: Filename Length Toggle */}
      <div
        className="flex items-center gap-2 bg-white border border-[#e5e7eb] rounded-lg px-2 py-1"
        title="กำหนดความยาวชื่อไฟล์สูงสุด (รวมถึงบังคับให้ Path รวมไม่เกิน 260 ตัวอักษรสำหรับ Windows เสมอ)"
      >
        <span className="text-[11px] font-medium text-[#6b7280] pl-1">
          ความยาวชื่อไฟล์:
        </span>
        <div className="flex items-center gap-1">
          {LENGTH_OPTIONS.map((opt) => {
            const active = lengthLimit === opt.value;
            return (
              <button
                key={opt.value}
                type="button"
                disabled={isTranslating}
                onClick={() => onChangeLengthLimit(opt.value)}
                className={`px-2.5 py-1 rounded-md text-[11px] font-medium transition-colors cursor-pointer disabled:opacity-50 ${
                  active
                    ? "bg-[#6366f1] text-white shadow-xs"
                    : "text-[#374151] hover:bg-[#f3f4f6]"
                }`}
              >
                {opt.label}
              </button>
            );
          })}
        </div>
      </div>

      {/* Right: Utility Icons */}
      <div className="flex items-center gap-1.5">
        <button
          type="button"
          onClick={onOpenHistory}
          title="ประวัติการเปลี่ยนชื่อและย้อนกลับ (History & Revert)"
          className="inline-flex items-center gap-1.5 rounded-md bg-white hover:bg-[#f3f4f6] text-[#374151] border border-[#e5e7eb] px-2.5 py-1.5 font-medium cursor-pointer transition-colors"
        >
          <History className="w-3.5 h-3.5" />
          History
        </button>

        <button
          type="button"
          onClick={onOpenSettings}
          title="ตั้งค่า API (DeepL / OpenRouter) และกฎการล้างชื่อไฟล์"
          className="inline-flex items-center gap-1.5 rounded-md bg-white hover:bg-[#f3f4f6] text-[#374151] border border-[#e5e7eb] px-2.5 py-1.5 font-medium cursor-pointer transition-colors"
        >
          <Settings className="w-3.5 h-3.5" />
          Settings
        </button>

        <button
          type="button"
          disabled={isCheckingUpdates}
          onClick={onCheckUpdates}
          title="ตรวจสอบอัปเดต"
          className="w-8 h-[30px] inline-flex items-center justify-center rounded-md bg-white hover:bg-[#f3f4f6] disabled:opacity-50 text-[#374151] border border-[#e5e7eb] cursor-pointer transition-colors"
        >
          <RefreshCw
            className={`w-3.5 h-3.5 ${isCheckingUpdates ? "animate-spin" : ""}`}
          />
        </button>
      </div>
    </header>
  );
}
