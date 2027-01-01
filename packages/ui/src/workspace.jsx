import { useEffect, useState } from "react";
import { Check, Copy } from "lucide-react";
import { V3_TEXT } from "./tokens.js";

function readStoredJson(key, fallback) {
  try {
    const value = JSON.parse(localStorage.getItem(key) || "null");
    return value ?? fallback;
  } catch {
    return fallback;
  }
}

export function useSavedDashboardViews({ storageKey, defaultView }) {
  const currentKey = `${storageKey}.current`;
  const savedKey = `${storageKey}.saved`;
  const [view, setView] = useState(() => ({ ...defaultView, ...readStoredJson(currentKey, {}) }));
  const [savedViews, setSavedViews] = useState(() => readStoredJson(savedKey, []));

  useEffect(() => { localStorage.setItem(currentKey, JSON.stringify(view)); }, [currentKey, view]);
  useEffect(() => { localStorage.setItem(savedKey, JSON.stringify(savedViews)); }, [savedKey, savedViews]);

  function updateView(key, value) {
    setView((current) => ({ ...current, [key]: value }));
  }

  function saveView(name) {
    const trimmed = name.trim();
    if (!trimmed) return false;
    setSavedViews((current) => [...current.filter((item) => item.name !== trimmed), { name: trimmed, view }]);
    return true;
  }

  function applyView(name) {
    const saved = savedViews.find((item) => item.name === name);
    if (saved) setView({ ...defaultView, ...saved.view });
  }

  function deleteView(name) {
    setSavedViews((current) => current.filter((item) => item.name !== name));
  }

  function resetView() {
    setView({ ...defaultView });
  }

  return { applyView, deleteView, resetView, saveView, savedViews, setView, updateView, view };
}

export const SCHEDULE_CADENCES = [
  { value: "1", label: "Hourly" },
  { value: "6", label: "Every 6 hours" },
  { value: "12", label: "Every 12 hours" },
  { value: "24", label: "Daily" },
  { value: "72", label: "Every 3 days" },
  { value: "168", label: "Weekly" },
];

export function describeScheduleExecution(execution) {
  if (!execution || typeof execution !== "object") {
    return "Unknown · execution evidence is missing";
  }
  switch (execution.state) {
    case "never_run":
      return "Never run";
    case "claimed":
      return `Claimed${execution.claimed_at ? ` · ${new Date(execution.claimed_at).toLocaleString()}` : ""}`;
    case "completed":
      return `Completed${execution.outcome ? ` · ${execution.outcome}` : ""}${execution.completed_at ? ` · ${new Date(execution.completed_at).toLocaleString()}` : ""}`;
    case "failed":
      return `Failed${execution.error ? ` · ${execution.error}` : ""}`;
    case "cancelled":
      return `Cancelled${execution.reason ? ` · ${execution.reason}` : ""}`;
    case "unknown":
      return `Unknown · ${execution.raw_status || "unrecognized execution evidence"}${execution.detail ? ` · ${execution.detail}` : ""}`;
    default:
      return `Unknown · unrecognized state ${String(execution.state || "missing")}`;
  }
}

function startupCheckTitle(check) {
  if (check.name || check.label) return check.name || check.label;
  const code = String(check.code || "").toLowerCase();
  const message = String(check.message || check.detail || check.msg || "").toLowerCase();
  if (message.includes("sqlite") || message.includes("database")) return "Database";
  if (message.includes("api-key") || message.includes("auth")) return "Authentication";
  if (message.includes("bot_github_user") || message.includes("github bot username")) return "GitHub identity";
  if (message.includes("patch/test worker capacity") || message.includes("reaper_max_active_workers")) return "Worker capacity";
  if (message.includes("hivecore repository policy") || message.includes("patchhive_hivecore_url")) return "HiveCore enforcement";
  if (message.includes("encryption_key") || message.includes("encrypted at rest") || message.includes("key material")) return "Secret encryption";
  if (message.includes("provider_api_key") || message.includes("patchhive_ai_url") || message.includes("ai gateway")) return "AI providers";
  if (message.includes("allowed roots") || message.includes("allowed_root") || message.includes("filesystem scans are confined")) return "Local filesystem access";
  if (message.includes("remote_fs") || message.includes("localhost callers") || message.includes("non-local clients")) return "Caller boundary";
  if (message.includes("temporary git clone") || message.includes("temporary clone") || message.includes("git cli")) return "GitHub intake";
  if (message.includes("webhook")) return "GitHub webhook";
  if (message.includes("public url") || message.includes("_public_url") || message.includes("public details link")) return "Public URL";
  if (code.includes("github") || message.includes("github token") || message.includes("github access") || message.includes("github accepted")) return "GitHub access";
  if (message.includes("approval policy")) return "Approval policy";
  if (message.includes("read-only") || message.includes("read only") || message.includes("does not merge") || message.includes("does not publish")) return "Safety boundary";
  if (message.includes("does not require a live ai provider") || message.includes("deterministic extraction")) return "Extraction mode";
  if (message.includes("builds durable repo memory")) return "Product mode";
  if (message.includes("reads ") || message.includes("returns a simple") || message.includes("turns ") || message.includes("combines ") || message.includes("detects ") || message.includes("ranks ") || message.includes("clusters ")) return "Product mode";
  if (message.includes("reviewbee")) return "ReviewBee";
  if (message.includes("reviews every patch itself")) return "Patch review";
  if (message.includes("trustgate")) return "TrustGate";
  if (message.includes("repomemory")) return "RepoMemory";
  return "Startup configuration";
}

function startupLevelClass(level) {
  if (level === "error" || level === "failed") return "border-red-900/30 bg-red-900/10 text-red-800 dark:border-red-400/25 dark:bg-red-500/10 dark:text-red-300";
  if (level === "warn" || level === "missing") return "border-amber-900/30 bg-amber-900/10 text-amber-800 dark:border-amber-400/25 dark:bg-amber-500/10 dark:text-amber-300";
  if (level === "ok" || level === "verified") return "border-emerald-900/30 bg-emerald-900/10 text-emerald-800 dark:border-emerald-400/25 dark:bg-emerald-500/10 dark:text-emerald-300";
  return `border-[var(--line)] bg-[var(--surface-soft)] ${V3_TEXT.mute}`;
}

export function StartupCheckList({ checks = [] }) {
  if (!checks.length) return <div className={`py-14 text-center text-[15px] ${V3_TEXT.mute}`}>No startup checks were returned.</div>;
  return <div className="space-y-2">{checks.map((check, index) => {
    const status = String(check.status || check.level || "info").toLowerCase();
    return <div className="surface-inset rounded-xl p-4" key={`${startupCheckTitle(check)}-${check.msg || check.message || index}`}><div className="flex items-start justify-between gap-3"><div className="min-w-0 [overflow-wrap:anywhere]"><div className={`text-[15px] font-semibold ${V3_TEXT.strong}`}>{startupCheckTitle(check)}</div><div className={`mt-1 text-[14px] leading-relaxed ${V3_TEXT.mute}`}>{check.message || check.detail || check.msg || "No detail returned."}</div></div><span className={`inline-flex min-h-7 shrink-0 items-center justify-center rounded-full border px-2.5 text-[12px] uppercase tracking-wider ${startupLevelClass(status)}`}>{status.replaceAll("_", " ")}</span></div></div>;
  })}</div>;
}

export function GitHubPermissionGuidance({ children }) {
  return <div className={`surface-inset mt-5 rounded-xl p-3 text-[14px] leading-relaxed ${V3_TEXT.mute}`}><span className={`font-semibold ${V3_TEXT.body}`}>GitHub access:</span> {children}</div>;
}

export function CopyMarkdownButton({ content, label = "Copy summary", onError }) {
  const [copied, setCopied] = useState(false);

  async function copy() {
    if (!content) return;
    try {
      await navigator.clipboard.writeText(content);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch (error) {
      onError?.(error);
    }
  }

  return <button disabled={!content} onClick={copy} className={`surface-inset flex h-9 items-center gap-2 rounded-full px-3 text-[14px] disabled:opacity-40 ${V3_TEXT.body}`} type="button">{copied ? <Check size={14} /> : <Copy size={14} />}{copied ? "Copied" : label}</button>;
}
