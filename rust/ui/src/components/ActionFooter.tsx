import { Check, Languages, RotateCcw, Square, Wrench } from "lucide-react";

interface ActionFooterProps {
  totalFiles: number;
  problemsCount: number;
  fixableCount: number;
  cjkCheckedCount: number;
  readyToApplyCount: number;
  hasTranslatedRows: boolean;
  isTranslating: boolean;
  progressDone: number;
  progressTotal: number;
  etaSeconds: number | null;
  statusMessage: string;
  onFixProblems: () => void;
  onFixAndTranslate: () => void;
  onApplyChanges: () => void;
  onStopTranslation: () => void;
  onRescan: () => void;
}

function formatEta(seconds: number): string {
  if (seconds >= 60) {
    return `~${Math.floor(seconds / 60)}m ${Math.floor(seconds % 60)}s`;
  }
  return `~${Math.floor(seconds)}s`;
}

export function ActionFooter({
  totalFiles,
  problemsCount,
  fixableCount,
  cjkCheckedCount,
  readyToApplyCount,
  hasTranslatedRows,
  isTranslating,
  progressDone,
  progressTotal,
  etaSeconds,
  statusMessage,
  onFixProblems,
  onFixAndTranslate,
  onApplyChanges,
  onStopTranslation,
  onRescan,
}: ActionFooterProps) {
  const pct =
    progressTotal > 0
      ? Math.min(100, Math.round((progressDone / progressTotal) * 100))
      : 0;

  return (
    <footer className="bg-[#f9fafb] border-t border-[#e5e7eb] px-4 py-2.5 shrink-0">
      <div className="flex items-center justify-between gap-4 flex-wrap">
        {/* Left: Status / Progress */}
        <div className="flex-1 min-w-[240px]">
          {isTranslating ? (
            <div className="flex items-center gap-3">
              <div className="flex-1 h-2 bg-[#e5e7eb] rounded-full overflow-hidden max-w-md">
                <div
                  className="h-full bg-[#6366f1] transition-all duration-150"
                  style={{ width: `${pct}%` }}
                />
              </div>
              <span className="text-[12px] font-medium text-[#111827] tabular-nums">
                กำลังแปล {progressDone} / {progressTotal}
              </span>
              {etaSeconds !== null && (
                <span className="text-[11px] text-[#6b7280] tabular-nums">
                  {formatEta(etaSeconds)}
                </span>
              )}
            </div>
          ) : (
            <div className="flex flex-col gap-0.5">
              <div className="text-[12px] text-[#374151] font-medium">
                {totalFiles === 0
                  ? "โยนไฟล์หรือโฟลเดอร์เข้ามาเพื่อเริ่มสแกนอัตโนมัติ"
                  : `ทั้งหมด ${totalFiles} ไฟล์ · พบปัญหา ${problemsCount} ไฟล์ · ภาษาจีน/ญี่ปุ่น/เกาหลี ${cjkCheckedCount} ไฟล์`}
              </div>
              {statusMessage && (
                <div className="text-[11px] text-[#6b7280] truncate">
                  {statusMessage}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Right: Clean Two-Action Controls */}
        <div className="flex items-center gap-2.5">
          {isTranslating ? (
            <button
              type="button"
              onClick={onStopTranslation}
              className="inline-flex items-center gap-1.5 rounded-md bg-[#fee2e2] hover:bg-[#fecaca] text-[#dc2626] border border-[#fecaca] px-4 py-2 font-semibold cursor-pointer"
            >
              <Square className="w-3.5 h-3.5 fill-current" />
              Stop
            </button>
          ) : hasTranslatedRows ? (
            <>
              <button
                type="button"
                onClick={onRescan}
                title="กลับไปสแกนใหม่ก่อนบันทึก"
                className="inline-flex items-center gap-1.5 rounded-md bg-white hover:bg-[#f3f4f6] text-[#374151] border border-[#e5e7eb] px-3 py-2 font-medium cursor-pointer"
              >
                <RotateCcw className="w-3.5 h-3.5" />
                Re-scan
              </button>
              <button
                type="button"
                disabled={readyToApplyCount === 0}
                onClick={onApplyChanges}
                className="inline-flex items-center gap-1.5 rounded-md bg-[#10b981] hover:bg-[#059669] disabled:opacity-45 disabled:cursor-not-allowed text-white px-4 py-2 font-semibold cursor-pointer transition-colors"
              >
                <Check className="w-4 h-4" />
                Apply Changes ({readyToApplyCount})
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                disabled={fixableCount === 0}
                onClick={onFixProblems}
                title="แก้ปัญหาสัญลักษณ์ ชื่อซ้ำ และตัดความยาวชื่อ/Path ให้ปลอดภัยโดยไม่แปลภาษา"
                className="inline-flex items-center gap-1.5 rounded-md bg-[#f59e0b] hover:bg-[#d97706] disabled:opacity-45 disabled:cursor-not-allowed text-white px-4 py-2 font-semibold cursor-pointer transition-colors"
              >
                <Wrench className="w-3.5 h-3.5" />
                Fix Problem ({fixableCount})
              </button>

              <button
                type="button"
                disabled={fixableCount === 0 && cjkCheckedCount === 0}
                onClick={onFixAndTranslate}
                title="แปลชื่อไฟล์จีน/ญี่ปุ่น/เกาหลีเป็นอังกฤษ พร้อมแก้ปัญหาสัญลักษณ์และความยาว Path ให้ปลอดภัย"
                className="inline-flex items-center gap-1.5 rounded-md bg-[#6366f1] hover:bg-[#4f46e5] disabled:opacity-45 disabled:cursor-not-allowed text-white px-4 py-2 font-semibold cursor-pointer transition-colors"
              >
                <Languages className="w-4 h-4" />
                Fix + Translate ({cjkCheckedCount})
              </button>
            </>
          )}
        </div>
      </div>
    </footer>
  );
}
