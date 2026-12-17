import { Check, SlidersHorizontal } from "lucide-react";
import type { AppConfig, QuickFixConfig, SanitizationConfig } from "../types";

type BoolKeys<T> = { [K in keyof T]: T[K] extends boolean ? K : never }[keyof T];

// One chip drives Fix Problem (quick_fix) and, where one exists, the post-translation twin (sanitization).
const FIX_OPTIONS: {
  qf: BoolKeys<QuickFixConfig>;
  san?: BoolKeys<SanitizationConfig>;
  label: string;
  hint: string;
}[] = [
  { qf: "fix_ad_phrases", san: "remove_ad_phrases", label: "Ad phrases", hint: "Exclusive Sale Limited Quantity 50% OFF / Half price for first-time users only" },
  { qf: "fix_leading_symbols", san: "strip_leading_symbols", label: "Leading symbols", hint: ". , # @ $ [ ]" },
  { qf: "fix_foreign_symbols", san: "remove_foreign_symbols", label: "Foreign symbols", hint: "・ 【 】 ⦅ ⦆ 「 」" },
  { qf: "fix_emoji", san: "remove_emoji", label: "Emoji", hint: "🔥 ⭐" },
  { qf: "fix_illegal_chars", san: "remove_illegal", label: "Forbidden characters", hint: '\\ / : * ? " < > |' },
  { qf: "fix_fullwidth", san: "normalize_fullwidth", label: "Full-width → normal", hint: "ａｂｃ → abc" },
  { qf: "fix_unreadable_chars", san: "remove_control_chars", label: "Invisible characters", hint: "zero-width / control" },
  { qf: "fix_repeated_spaces", san: "collapse_spaces", label: "Double spaces", hint: '"a  b" → "a b"' },
  { qf: "fix_trailing_dots_spaces", san: "strip_dots_spaces", label: "Trailing dots/spaces", hint: '"name. " → "name"' },
  { qf: "fix_hidden_leading_dot", label: "Leading dot", hint: ".hidden → hidden" },
  { qf: "remove_trailing_tags", label: "Trailing tags", hint: "[Digital] (English) [MTL]" },
  { qf: "fix_reserved_names", label: "Windows reserved names", hint: "CON → CON_" },
  { qf: "fix_long_names", label: "Trim long names", hint: "Name/path over the limit" },
];

interface FixOptionsBarProps {
  config: AppConfig;
  disabled: boolean;
  onChange: (config: AppConfig) => void;
}

export function FixOptionsBar({ config, disabled, onChange }: FixOptionsBarProps) {
  const toggle = (opt: (typeof FIX_OPTIONS)[number]) => {
    const on = !config.quick_fix[opt.qf];
    onChange({
      ...config,
      quick_fix: { ...config.quick_fix, [opt.qf]: on },
      sanitization: opt.san
        ? { ...config.sanitization, [opt.san]: on }
        : config.sanitization,
    });
  };

  // Text fields commit on blur/Enter so the whole list is re-inspected once, not per keystroke.
  const setText = (patch: Partial<QuickFixConfig>) =>
    onChange({ ...config, quick_fix: { ...config.quick_fix, ...patch } });
  const qf = config.quick_fix;
  const textField = (label: string, placeholder: string, value: string, commit: (v: string) => void) => (
    <label className="inline-flex items-center gap-1 text-[11px] text-[#6b7280]">
      {label}
      <input
        key={value}
        defaultValue={value}
        disabled={disabled}
        placeholder={placeholder}
        onBlur={(e) => e.target.value !== value && commit(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        className="w-36 rounded border border-[#e5e7eb] px-2 py-0.5 text-[11px] text-[#374151] disabled:opacity-45"
      />
    </label>
  );

  return (
    <div className="flex flex-col gap-1.5 px-4 py-2 bg-white border-b border-[#e5e7eb] shrink-0">
      <div className="flex items-start gap-2">
        <div className="flex items-center gap-1 pt-1 text-[11px] font-semibold text-[#6b7280] whitespace-nowrap">
          <SlidersHorizontal className="w-3.5 h-3.5" />
          Fix:
        </div>
        <div className="flex flex-wrap gap-1.5">
          {FIX_OPTIONS.map((opt) => {
            const on = config.quick_fix[opt.qf];
            return (
              <button
                key={opt.qf}
                type="button"
                disabled={disabled}
                aria-pressed={on}
                title={opt.hint}
                onClick={() => toggle(opt)}
                className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-[11px] font-medium cursor-pointer transition-colors disabled:opacity-45 disabled:cursor-not-allowed ${
                  on
                    ? "bg-[#eef2ff] border-[#a5b4fc] text-[#4338ca]"
                    : "bg-white border-[#e5e7eb] text-[#9ca3af] hover:text-[#374151]"
                }`}
              >
                {on && <Check className="w-3 h-3" />}
                {opt.label}
              </button>
            );
          })}
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-3 pl-[92px]">
        {textField("Remove words/characters:", "comma-separated, e.g. [SAMPLE], #", qf.remove_words.join(", "), (v) =>
          setText({ remove_words: v.split(",").map((w) => w.trim()).filter(Boolean) })
        )}
        {textField("Add prefix:", "e.g. Taxi_", qf.add_prefix, (v) => setText({ add_prefix: v }))}
        {textField("Add suffix:", "e.g. _EN", qf.add_suffix, (v) => setText({ add_suffix: v }))}
        <span className="text-[10px] text-[#9ca3af]">Added text counts toward the length limit</span>
      </div>
    </div>
  );
}
