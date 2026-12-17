import { useEffect, useState } from "react";
import { Eye, EyeOff, RotateCcw } from "lucide-react";
import { api } from "../api";
import type { AppConfig, QuickFixConfig, SanitizationConfig } from "../types";

interface SettingsModalProps {
  open: boolean;
  config: AppConfig;
  previewSamples?: string[];
  onClose: () => void;
  onSaved: (config: AppConfig) => void;
}

const DEFAULT_SAMPLES = [
  "SSIS-123 🔥田中美久.mp4",
  "title：special／file.mp4",
];

type TabKey = "api" | "sanitization" | "filters" | "app";

const SAN_RULES: {
  key: keyof Omit<SanitizationConfig, "replacement_char">;
  label: string;
  desc: string;
}[] = [
  {
    key: "remove_illegal",
    label: "Remove Windows-illegal chars",
    desc: '\\ / : * ? " < > |',
  },
  {
    key: "remove_emoji",
    label: "Remove emojis",
    desc: "Strips emoji Unicode ranges",
  },
  {
    key: "strip_dots_spaces",
    label: "Strip leading/trailing dots/spaces",
    desc: "Windows forbids trailing .",
  },
  {
    key: "normalize_fullwidth",
    label: "Normalize full-width → ASCII",
    desc: "ａｂｃ → abc",
  },
  {
    key: "remove_control_chars",
    label: "Remove control characters",
    desc: "Strips invisible chars",
  },
  {
    key: "collapse_spaces",
    label: "Collapse multiple spaces",
    desc: '"a  b" → "a b"',
  },
  {
    key: "strip_leading_symbols",
    label: "Strip leading symbols",
    desc: '". # @ $ [SSIS] title" → "SSIS title"',
  },
  {
    key: "remove_ad_phrases",
    label: "Remove advertising phrases",
    desc: '"Exclusive Sale Limited Quantity 50% OFF", "Half price for first-time users only"',
  },
  {
    key: "remove_foreign_symbols",
    label: "Remove foreign symbols",
    desc: '・ 【 】 ⦅ ⦆ 「 」 → space (anywhere)',
  },
];

type QuickFixToggle = { [K in keyof QuickFixConfig]: QuickFixConfig[K] extends boolean ? K : never }[keyof QuickFixConfig];

const QUICK_FIX_RULES: { key: QuickFixToggle; label: string }[] = [
  { key: "fix_long_names", label: "Trim long filenames" },
  { key: "fix_trailing_dots_spaces", label: "Remove trailing spaces/dots" },
  { key: "fix_hidden_leading_dot", label: "Remove hidden-style leading dot" },
  { key: "fix_reserved_names", label: "Avoid reserved Windows names" },
  { key: "fix_illegal_chars", label: "Remove Windows-illegal characters" },
  {
    key: "fix_unreadable_chars",
    label: "Remove invisible/private-use characters",
  },
  { key: "fix_emoji", label: "Remove emojis/pictographs" },
  { key: "fix_fullwidth", label: "Normalize full-width characters" },
  { key: "fix_repeated_spaces", label: "Collapse repeated spaces" },
  {
    key: "remove_trailing_tags",
    label: "Remove trailing tags: (AI Generated), [Digital], (English), [MTL]",
  },
  {
    key: "fix_leading_symbols",
    label: "Strip leading symbols: . , # @ $ [ ]",
  },
  { key: "fix_foreign_symbols", label: "Remove foreign symbols: ・ 【 】 ⦅ ⦆" },
  {
    key: "fix_ad_phrases",
    label: "Remove ad phrases: Exclusive Sale Limited Quantity XXX OFF, Half price…",
  },
];

export function SettingsModal({
  open,
  config,
  previewSamples = DEFAULT_SAMPLES,
  onClose,
  onSaved,
}: SettingsModalProps) {
  const [tab, setTab] = useState<TabKey>("api");
  const [draft, setDraft] = useState<AppConfig>(config);
  const [showDeeplKey, setShowDeeplKey] = useState(false);
  const [showOrKey, setShowOrKey] = useState(false);

  const [deeplStatus, setDeeplStatus] = useState<{
    text: string;
    tone: "muted" | "ok" | "warn" | "err";
  }>({ text: "", tone: "muted" });
  const [testingDeepl, setTestingDeepl] = useState(false);

  const [orStatus, setOrStatus] = useState<{
    text: string;
    tone: "muted" | "ok" | "warn" | "err";
  }>({ text: "", tone: "muted" });
  const [testingOr, setTestingOr] = useState(false);
  const [loadingModels, setLoadingModels] = useState(false);
  const [models, setModels] = useState<string[]>([]);

  const [extInput, setExtInput] = useState("");
  const [selectedExt, setSelectedExt] = useState<string | null>(null);
  const [previewAfter, setPreviewAfter] = useState<string[]>(previewSamples);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) {
      setDraft(structuredClone(config));
      setTab("api");
      setDeeplStatus({ text: "", tone: "muted" });
      setOrStatus({ text: "", tone: "muted" });
      setModels(config.openrouter_model ? [config.openrouter_model] : []);
      setSelectedExt(null);
      setExtInput("");
    }
  }, [open, config]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    api
      .previewSanitize(previewSamples, draft.sanitization)
      .then((res) => {
        if (!cancelled) setPreviewAfter(res);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [open, draft.sanitization, previewSamples]);

  if (!open) return null;

  const toneClass = (tone: "muted" | "ok" | "warn" | "err") => {
    switch (tone) {
      case "ok":
        return "text-[#10b981]";
      case "warn":
        return "text-[#b45309]";
      case "err":
        return "text-[#ef4444]";
      default:
        return "text-[#6b7280]";
    }
  };

  const handleTestDeepl = async () => {
    const key = draft.deepl_key.trim();
    if (!key) {
      setDeeplStatus({ text: "⚠ Enter API key first", tone: "warn" });
      return;
    }
    setTestingDeepl(true);
    setDeeplStatus({ text: "Testing…", tone: "muted" });
    try {
      const r = await api.testDeeplConnection(key, draft.request_timeout_s);
      const msg = `${r.ok ? "✓" : "✕"} ${r.message}${r.quota ? `  ·  ${r.quota}` : ""}`;
      setDeeplStatus({ text: msg, tone: r.ok ? "ok" : "err" });
    } catch (e) {
      setDeeplStatus({ text: `✕ ${String(e)}`, tone: "err" });
    } finally {
      setTestingDeepl(false);
    }
  };

  const handleTestOpenrouter = async () => {
    const key = draft.openrouter_key.trim();
    if (!key) {
      setOrStatus({ text: "⚠ Enter API key first", tone: "warn" });
      return;
    }
    setTestingOr(true);
    setOrStatus({ text: "Testing…", tone: "muted" });
    try {
      const r = await api.testOpenrouterConnection(
        key,
        draft.openrouter_model.trim(),
        draft.request_timeout_s
      );
      const msg = `${r.ok ? "✓" : "✕"} ${r.message}${r.quota ? `  ·  ${r.quota}` : ""}`;
      setOrStatus({ text: msg, tone: r.ok ? "ok" : "err" });
    } catch (e) {
      setOrStatus({ text: `✕ ${String(e)}`, tone: "err" });
    } finally {
      setTestingOr(false);
    }
  };

  const handleFetchModels = async () => {
    const key = draft.openrouter_key.trim();
    if (!key) {
      setOrStatus({ text: "⚠ Enter API key first", tone: "warn" });
      return;
    }
    setLoadingModels(true);
    setOrStatus({ text: "Loading models…", tone: "muted" });
    try {
      const fetched = await api.listOpenrouterModels(
        key,
        draft.request_timeout_s
      );
      setModels(fetched);
      setOrStatus({
        text: `✓ Loaded ${fetched.length} models`,
        tone: "ok",
      });
    } catch (e) {
      setOrStatus({ text: `✕ ${String(e)}`, tone: "err" });
    } finally {
      setLoadingModels(false);
    }
  };

  const handleAddExt = () => {
    let ext = extInput.trim().toLowerCase();
    if (!ext) return;
    if (!ext.startsWith(".")) ext = `.${ext}`;
    if (!draft.file_extensions.some((e) => e.toLowerCase() === ext)) {
      setDraft((prev) => ({
        ...prev,
        file_extensions: [...prev.file_extensions, ext],
      }));
    }
    setExtInput("");
  };

  const handleRemoveExt = () => {
    if (!selectedExt) return;
    setDraft((prev) => ({
      ...prev,
      file_extensions: prev.file_extensions.filter((e) => e !== selectedExt),
    }));
    setSelectedExt(null);
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const cleaned: AppConfig = {
        ...draft,
        deepl_key: draft.deepl_key.trim(),
        openrouter_key: draft.openrouter_key.trim(),
        openrouter_model: draft.openrouter_model.trim(),
      };
      await api.saveConfig(cleaned);
      onSaved(cleaned);
      onClose();
    } finally {
      setSaving(false);
    }
  };

  const isDeepl = draft.provider === "deepl";

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4">
      <div className="w-full max-w-[700px] max-h-[90vh] flex flex-col rounded-lg bg-white shadow-xl border border-[#e5e7eb] overflow-hidden">
        {/* Header + Tabs */}
        <div className="bg-[#f9fafb] border-b border-[#e5e7eb] px-4 pt-3 shrink-0">
          <h2 className="text-[15px] font-semibold text-[#111827] mb-2">
            Settings
          </h2>
          <div className="flex gap-1">
            {(
              [
                ["api", "API"],
                ["sanitization", "Sanitization"],
                ["filters", "File Filters"],
                ["app", "App"],
              ] as [TabKey, string][]
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                onClick={() => setTab(key)}
                className={`px-4 py-2 text-[12px] font-medium border-b-2 cursor-pointer ${
                  tab === key
                    ? "text-[#6366f1] border-[#6366f1]"
                    : "text-[#6b7280] border-transparent hover:text-[#111827]"
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-4 space-y-3">
          {tab === "api" && (
            <>
              <fieldset className="border border-[#e5e7eb] rounded-md p-3">
                <legend className="px-1.5 text-[11px] font-semibold text-[#6b7280]">
                  Translation Provider
                </legend>
                <div className="flex items-center gap-6">
                  <label className="inline-flex items-center gap-2 cursor-pointer">
                    <input
                      type="radio"
                      name="provider"
                      checked={isDeepl}
                      onChange={() =>
                        setDraft((p) => ({ ...p, provider: "deepl" }))
                      }
                      className="accent-[#6366f1]"
                    />
                    <span>DeepL</span>
                  </label>
                  <label className="inline-flex items-center gap-2 cursor-pointer">
                    <input
                      type="radio"
                      name="provider"
                      checked={!isDeepl}
                      onChange={() =>
                        setDraft((p) => ({ ...p, provider: "openrouter" }))
                      }
                      className="accent-[#6366f1]"
                    />
                    <span>OpenRouter</span>
                  </label>
                </div>
              </fieldset>

              <fieldset
                disabled={!isDeepl}
                className="border border-[#e5e7eb] rounded-md p-3 space-y-2 disabled:opacity-55"
              >
                <legend className="px-1.5 text-[11px] font-semibold text-[#6b7280]">
                  DeepL API
                </legend>
                <div className="flex items-center gap-2">
                  <div className="relative flex-1">
                    <input
                      type={showDeeplKey ? "text" : "password"}
                      value={draft.deepl_key}
                      onChange={(e) =>
                        setDraft((p) => ({ ...p, deepl_key: e.target.value }))
                      }
                      placeholder="API Key (ends :fx for free tier)"
                      className="w-full rounded border border-[#e5e7eb] px-2.5 py-1.5 pr-8 text-[12px] focus:outline-none focus:border-[#6366f1]"
                    />
                    <button
                      type="button"
                      onClick={() => setShowDeeplKey((v) => !v)}
                      className="absolute right-2 top-1/2 -translate-y-1/2 text-[#9ca3af] hover:text-[#374151] cursor-pointer"
                      title={showDeeplKey ? "Hide key" : "Show key"}
                    >
                      {showDeeplKey ? (
                        <EyeOff className="w-3.5 h-3.5" />
                      ) : (
                        <Eye className="w-3.5 h-3.5" />
                      )}
                    </button>
                  </div>
                  <button
                    type="button"
                    disabled={!isDeepl || testingDeepl}
                    onClick={handleTestDeepl}
                    className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
                  >
                    Test Connection
                  </button>
                </div>
                {deeplStatus.text && (
                  <p className={`text-[11px] ${toneClass(deeplStatus.tone)}`}>
                    {deeplStatus.text}
                  </p>
                )}
              </fieldset>

              <fieldset
                disabled={isDeepl}
                className="border border-[#e5e7eb] rounded-md p-3 space-y-2 disabled:opacity-55"
              >
                <legend className="px-1.5 text-[11px] font-semibold text-[#6b7280]">
                  OpenRouter API
                </legend>
                <div className="flex items-center gap-2">
                  <div className="relative flex-1">
                    <input
                      type={showOrKey ? "text" : "password"}
                      value={draft.openrouter_key}
                      onChange={(e) =>
                        setDraft((p) => ({
                          ...p,
                          openrouter_key: e.target.value,
                        }))
                      }
                      placeholder="API Key (sk-or-v1-…)"
                      className="w-full rounded border border-[#e5e7eb] px-2.5 py-1.5 pr-8 text-[12px] focus:outline-none focus:border-[#6366f1]"
                    />
                    <button
                      type="button"
                      onClick={() => setShowOrKey((v) => !v)}
                      className="absolute right-2 top-1/2 -translate-y-1/2 text-[#9ca3af] hover:text-[#374151] cursor-pointer"
                      title={showOrKey ? "Hide key" : "Show key"}
                    >
                      {showOrKey ? (
                        <EyeOff className="w-3.5 h-3.5" />
                      ) : (
                        <Eye className="w-3.5 h-3.5" />
                      )}
                    </button>
                  </div>
                  <button
                    type="button"
                    disabled={isDeepl || testingOr}
                    onClick={handleTestOpenrouter}
                    className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
                  >
                    Test Connection
                  </button>
                </div>

                <div className="flex items-center gap-2">
                  <span className="text-[#374151]">Model:</span>
                  <input
                    type="text"
                    list="openrouter-models-list"
                    value={draft.openrouter_model}
                    onChange={(e) =>
                      setDraft((p) => ({
                        ...p,
                        openrouter_model: e.target.value,
                      }))
                    }
                    className="flex-1 rounded border border-[#e5e7eb] px-2.5 py-1 text-[12px] focus:outline-none focus:border-[#6366f1]"
                  />
                  <datalist id="openrouter-models-list">
                    {models.map((m) => (
                      <option key={m} value={m} />
                    ))}
                  </datalist>
                  <button
                    type="button"
                    disabled={isDeepl || loadingModels}
                    onClick={handleFetchModels}
                    title="Fetch available OpenRouter models"
                    className="w-8 h-7 inline-flex items-center justify-center rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] cursor-pointer"
                  >
                    <RotateCcw
                      className={`w-3.5 h-3.5 ${loadingModels ? "animate-spin" : ""}`}
                    />
                  </button>
                </div>

                {orStatus.text && (
                  <p className={`text-[11px] ${toneClass(orStatus.tone)}`}>
                    {orStatus.text}
                  </p>
                )}
              </fieldset>

              <fieldset className="border border-[#e5e7eb] rounded-md p-3">
                <legend className="px-1.5 text-[11px] font-semibold text-[#6b7280]">
                  Request Timing
                </legend>
                <div className="flex items-center gap-6 flex-wrap">
                  <label className="flex items-center gap-2">
                    <span>Batch delay (ms):</span>
                    <input
                      type="number"
                      min={0}
                      max={10000}
                      step={50}
                      value={draft.batch_delay_ms}
                      onChange={(e) =>
                        setDraft((p) => ({
                          ...p,
                          batch_delay_ms: Math.max(
                            0,
                            Math.min(10000, Number(e.target.value) || 0)
                          ),
                        }))
                      }
                      className="w-24 rounded border border-[#e5e7eb] px-2 py-1 text-[12px]"
                    />
                  </label>
                  <label className="flex items-center gap-2">
                    <span>Timeout (s):</span>
                    <input
                      type="number"
                      min={5}
                      max={180}
                      value={draft.request_timeout_s}
                      onChange={(e) =>
                        setDraft((p) => ({
                          ...p,
                          request_timeout_s: Math.max(
                            5,
                            Math.min(180, Number(e.target.value) || 30)
                          ),
                        }))
                      }
                      className="w-20 rounded border border-[#e5e7eb] px-2 py-1 text-[12px]"
                    />
                  </label>
                </div>
              </fieldset>
            </>
          )}

          {tab === "sanitization" && (
            <>
              <div className="grid grid-cols-2 gap-3">
                {SAN_RULES.map((r) => (
                  <label
                    key={r.key}
                    className="flex items-start gap-2 cursor-pointer"
                  >
                    <input
                      type="checkbox"
                      checked={draft.sanitization[r.key]}
                      onChange={(e) =>
                        setDraft((p) => ({
                          ...p,
                          sanitization: {
                            ...p.sanitization,
                            [r.key]: e.target.checked,
                          },
                        }))
                      }
                      className="mt-0.5 accent-[#6366f1]"
                    />
                    <div>
                      <div className="text-[#111827]">{r.label}</div>
                      <div className="text-[10px] text-[#9ca3af]">{r.desc}</div>
                    </div>
                  </label>
                ))}
              </div>

              <div className="flex items-center gap-4 pt-1 flex-wrap">
                <span className="text-[#374151]">
                  Replace removed chars with:
                </span>
                {[
                  ["", "nothing"],
                  ["_", "underscore _"],
                  ["-", "dash -"],
                ].map(([val, label]) => (
                  <label
                    key={label}
                    className="inline-flex items-center gap-1.5 cursor-pointer"
                  >
                    <input
                      type="radio"
                      name="repchar"
                      checked={draft.sanitization.replacement_char === val}
                      onChange={() =>
                        setDraft((p) => ({
                          ...p,
                          sanitization: {
                            ...p.sanitization,
                            replacement_char: val,
                          },
                        }))
                      }
                      className="accent-[#6366f1]"
                    />
                    <span>{label}</span>
                  </label>
                ))}
              </div>

              <div className="flex items-center gap-3">
                <label className="flex items-center gap-2">
                  <span>Auto-trim filename to max chars (0 = off):</span>
                  <input
                    type="number"
                    min={0}
                    max={255}
                    value={draft.max_filename_chars}
                    onChange={(e) =>
                      setDraft((p) => ({
                        ...p,
                        max_filename_chars: Math.max(
                          0,
                          Math.min(255, Number(e.target.value) || 0)
                        ),
                      }))
                    }
                    className="w-24 rounded border border-[#e5e7eb] px-2 py-1 text-[12px]"
                  />
                </label>
              </div>

              <fieldset className="border border-[#e5e7eb] rounded-md p-3">
                <legend className="px-1.5 text-[11px] font-semibold text-[#6b7280]">
                  Quick Fix
                </legend>
                <div className="grid grid-cols-2 gap-2">
                  {QUICK_FIX_RULES.map((r) => (
                    <label
                      key={r.key}
                      className="flex items-center gap-2 cursor-pointer"
                    >
                      <input
                        type="checkbox"
                        checked={draft.quick_fix[r.key]}
                        onChange={(e) =>
                          setDraft((p) => ({
                            ...p,
                            quick_fix: {
                              ...p.quick_fix,
                              [r.key]: e.target.checked,
                            },
                          }))
                        }
                        className="accent-[#6366f1]"
                      />
                      <span>{r.label}</span>
                    </label>
                  ))}
                </div>
              </fieldset>

              <fieldset className="border border-[#e5e7eb] rounded-md p-3">
                <legend className="px-1.5 text-[11px] font-semibold text-[#6b7280]">
                  Live Preview
                </legend>
                <div className="border border-[#e5e7eb] rounded overflow-hidden">
                  <div className="grid grid-cols-2 bg-[#f9fafb] border-b border-[#e5e7eb] text-[10px] font-semibold text-[#9ca3af] uppercase">
                    <div className="px-2 py-1">Before</div>
                    <div className="px-2 py-1">After</div>
                  </div>
                  {previewSamples.map((sample, idx) => (
                    <div
                      key={sample}
                      className="grid grid-cols-2 border-b last:border-b-0 border-[#f3f4f6] text-[12px]"
                    >
                      <div className="px-2 py-1 truncate text-[#6b7280] select-text">
                        {sample}
                      </div>
                      <div className="px-2 py-1 truncate text-[#111827] select-text">
                        {previewAfter[idx] ?? sample}
                      </div>
                    </div>
                  ))}
                </div>
              </fieldset>
            </>
          )}

          {tab === "filters" && (
            <div className="space-y-3">
              <label className="inline-flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={draft.scan_subdirectories}
                  onChange={(e) =>
                    setDraft((p) => ({
                      ...p,
                      scan_subdirectories: e.target.checked,
                    }))
                  }
                  className="accent-[#6366f1]"
                />
                <span>Include files in subfolders recursively</span>
              </label>

              <label className="inline-flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={draft.rename_folders}
                  onChange={(e) =>
                    setDraft((p) => ({
                      ...p,
                      rename_folders: e.target.checked,
                    }))
                  }
                  className="accent-[#6366f1]"
                />
                <span>Rename folder names too (added folder and its subfolders)</span>
              </label>

              <div>
                <div className="mb-1.5 text-[#374151]">
                  File extensions to include:
                </div>
                <div className="border border-[#e5e7eb] rounded h-44 overflow-y-auto bg-white">
                  {draft.file_extensions.map((ext) => (
                    <button
                      key={ext}
                      type="button"
                      onClick={() => setSelectedExt(ext)}
                      className={`w-full text-left px-3 py-1.5 border-b border-[#f3f4f6] cursor-pointer ${
                        selectedExt === ext
                          ? "bg-[#eef2ff] text-[#111827] border-l-3 border-l-[#6366f1]"
                          : "hover:bg-[#f9fafb]"
                      }`}
                    >
                      {ext}
                    </button>
                  ))}
                </div>
              </div>

              <div className="flex items-center gap-2">
                <input
                  type="text"
                  value={extInput}
                  onChange={(e) => setExtInput(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      handleAddExt();
                    }
                  }}
                  placeholder=".mp4"
                  className="flex-1 rounded border border-[#e5e7eb] px-2.5 py-1.5 text-[12px] focus:outline-none focus:border-[#6366f1]"
                />
                <button
                  type="button"
                  onClick={handleAddExt}
                  className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
                >
                  Add
                </button>
                <button
                  type="button"
                  disabled={!selectedExt}
                  onClick={handleRemoveExt}
                  className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] disabled:opacity-50 text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
                >
                  Remove
                </button>
              </div>
            </div>
          )}

          {tab === "app" && (
            <div className="space-y-2">
              <label className="inline-flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={draft.check_updates_on_startup}
                  onChange={(e) =>
                    setDraft((p) => ({
                      ...p,
                      check_updates_on_startup: e.target.checked,
                    }))
                  }
                  className="accent-[#6366f1]"
                />
                <span>Check for updates when the app starts</span>
              </label>
              <p className="text-[#6b7280] text-[12px]">
                Manual update checks are always available from the main toolbar.
              </p>
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="bg-[#f9fafb] border-t border-[#e5e7eb] px-4 py-2.5 flex justify-end gap-2 shrink-0">
          <button
            type="button"
            onClick={onClose}
            className="rounded-md bg-[#f3f4f6] hover:bg-[#e5e7eb] text-[#374151] border border-[#e5e7eb] px-3 py-1.5 font-medium cursor-pointer"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={handleSave}
            className="rounded-md bg-[#6366f1] hover:bg-[#4f46e5] disabled:opacity-50 text-white px-4 py-1.5 font-medium cursor-pointer"
          >
            Save Settings
          </button>
        </div>
      </div>
    </div>
  );
}
