import { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  ArrowLeft,
  ArrowUpRight,
  ChevronDown,
  ChevronUp,
  Clock,
  Cpu,
  Database,
  ExternalLink,
  GitBranch,
  Github,
  KeyRound,
  ShieldAlert,
  Sparkles,
  Zap,
} from "lucide-react";
import { createApiFetcher, useApiKeyAuth } from "@patchhivehq/product-shell/auth";
import {
  ActivityTimeline,
  CopyMarkdownButton,
  DashboardControls,
  GitHubPermissionGuidance,
  HistoryDashboard,
  MetricCard,
  PriorityHighlights,
  ProductHeader,
  ProductShell,
  ProgressiveList,
  ScanWarnings,
  StartupCheckList,
  ThemeToggle,
  V3_TEXT,
  NO_HISTORY_READ,
  historyNotice,
  historyReadFailed,
  historyUnknown,
  historyWasRead,
  useSavedDashboardViews,
} from "@patchhivehq/ui";
import { API } from "./config.js";

const TABS = [
  { id: "triage", label: "Triage" },
  { id: "history", label: "History" },
  { id: "checks", label: "Checks" },
  { id: "sources", label: "Sources" },
];

const DASHBOARD_VIEW_KEY = "vuln-triage.v3.dashboard-views";
const HISTORY_VIEW_KEY = "vuln-triage.v3.history-views";
const DEFAULT_DASHBOARD_VIEW = {
  status: "all",
  priority: "all",
  owner: "all",
  severity: "all",
  sort: "score-desc",
  grouping: "dependencies",
};
const DEFAULT_HISTORY_VIEW = {
  repo: "all",
  urgency: "all",
  feed: "all",
  sort: "newest",
};
const TIMELINE_TYPES = ["status", "priority", "owner", "notes"];
const PRIORITY_RANK = { "fix now": 3, "plan next": 2, watch: 1 };
const SEVERITY_RANK = { critical: 5, high: 4, medium: 3, moderate: 3, low: 2, unknown: 1 };
const SECURITY_SCOPE_HINT = "Use a classic PAT with public_repo (recommended for public repositories) or repo (private repositories), plus security_events. The token owner must have security-alert access.";

const METRIC_TONES = {
  fix_now: "from-orange-700/70 to-red-900/60",
  plan_next: "from-amber-600/70 to-yellow-800/50",
  watch: "from-slate-500/70 to-slate-800/60",
  runtime_scoped: "from-stone-500/70 to-stone-800/60",
};

const RECOMMENDATION_CLASSES = {
  "fix now": "bg-red-900/10 text-red-800 border-red-900/30 dark:bg-red-500/10 dark:text-red-300 dark:border-red-400/25",
  "plan next": "bg-amber-900/10 text-amber-800 border-amber-900/30 dark:bg-amber-500/10 dark:text-amber-300 dark:border-amber-400/25",
  watch: "bg-stone-800/10 text-stone-800 border-stone-800/30 dark:bg-stone-500/10 dark:text-stone-300 dark:border-stone-400/25",
};

const SEVERITY_CLASSES = {
  critical: "from-red-800 to-orange-700 text-white",
  high: "from-orange-700 to-amber-600 text-white",
  medium: "from-amber-700 to-yellow-700 text-white",
  moderate: "from-amber-700 to-yellow-700 text-white",
  low: "from-slate-600 to-slate-800 text-white",
};

function parseError(data, fallback) {
  return data?.error || data?.message || fallback;
}

async function readJson(response) {
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(parseError(data, `Request failed: ${response.status}`));
  return data;
}

function timeAgo(value) {
  if (!value) return "never";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return String(value);
  const seconds = Math.max(0, Math.floor((Date.now() - date.getTime()) / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 48) return `${hours}h`;
  return `${Math.floor(hours / 24)}d`;
}

function findingId(finding) {
  return finding.identifiers?.[0] || finding.key || finding.title || "finding";
}

function findingPackage(finding) {
  const parts = [finding.package_name, finding.ecosystem].filter(Boolean);
  return parts.join(" · ") || "repository code";
}

function countLabel(value, singular, plural = `${singular}s`) {
  return `${value || 0} ${(value || 0) === 1 ? singular : plural}`;
}

function asCount(value) {
  const count = Number(value || 0);
  return Number.isFinite(count) ? count : 0;
}

function recommendation(value) {
  const normalized = String(value || "watch").replaceAll("_", " ").toLowerCase();
  if (normalized.includes("fix")) return "fix now";
  if (normalized.includes("plan")) return "plan next";
  return "watch";
}

function findingStatus(finding) {
  return String(finding.status || finding.state || "open").replaceAll("_", " ").toLowerCase();
}

function findingOwner(finding) {
  return finding.owner || finding.owner_hint || "repo maintainers";
}

function findingSeverity(finding) {
  return String(finding.severity || "unknown").toLowerCase();
}

function findingActivity(finding) {
  const at = finding.created_at || new Date().toISOString();
  const source = String(finding.source || "GitHub").replaceAll("_", " ");
  const events = [
    { id: "status", kind: "status", at, actor: source, message: `Status recorded as ${findingStatus(finding)}` },
    { id: "priority", kind: "priority", at, actor: "VulnTriage", message: `Priority classified as ${recommendation(finding.recommendation)}` },
    { id: "owner", kind: "owner", at, actor: "VulnTriage", message: `Owner scope routed to ${findingOwner(finding)}` },
  ];
  (finding.evidence || []).forEach((message, index) => {
    events.push({ id: `notes-${index}`, kind: "notes", at, actor: source, message });
  });
  return events;
}

function runtimeScoped(metrics) {
  return metrics.runtime_scoped ?? metrics.runtime_exposed ?? 0;
}

function compareFindings(left, right, sort) {
  if (sort === "score-asc") return Number(left.score || 0) - Number(right.score || 0);
  if (sort === "severity-desc") return (SEVERITY_RANK[findingSeverity(right)] || 0) - (SEVERITY_RANK[findingSeverity(left)] || 0) || Number(right.score || 0) - Number(left.score || 0);
  if (sort === "priority-desc") return (PRIORITY_RANK[recommendation(right.recommendation)] || 0) - (PRIORITY_RANK[recommendation(left.recommendation)] || 0) || Number(right.score || 0) - Number(left.score || 0);
  if (sort === "newest") return new Date(right.created_at || 0).getTime() - new Date(left.created_at || 0).getTime();
  if (sort === "owner") return findingOwner(left).localeCompare(findingOwner(right)) || Number(right.score || 0) - Number(left.score || 0);
  return Number(right.score || 0) - Number(left.score || 0);
}

function strongerRecommendation(left, right) {
  return (PRIORITY_RANK[recommendation(left)] || 0) >= (PRIORITY_RANK[recommendation(right)] || 0) ? left : right;
}

function strongerSeverity(left, right) {
  return (SEVERITY_RANK[findingSeverity({ severity: left })] || 0) >= (SEVERITY_RANK[findingSeverity({ severity: right })] || 0) ? left : right;
}

function groupDependencyFindings(findings, sort = "priority-desc") {
  const groups = new Map();
  const direct = [];
  for (const finding of findings) {
    if (finding.source !== "dependency_alert") {
      direct.push({ type: "finding", finding });
      continue;
    }
    const packageName = finding.package_name || finding.title || "dependency";
    const ecosystem = finding.ecosystem || "unknown";
    const manifest = finding.location || "manifest";
    const key = `${packageName.toLowerCase()}::${ecosystem.toLowerCase()}::${manifest.toLowerCase()}`;
    const group = groups.get(key) || {
      type: "dependency-group",
      key,
      packageName,
      ecosystem,
      manifest,
      findings: [],
      highestSeverity: finding.severity || "unknown",
      recommendation: finding.recommendation || "watch",
      maxScore: 0,
    };
    group.findings.push(finding);
    group.maxScore = Math.max(group.maxScore, asCount(finding.score));
    group.highestSeverity = strongerSeverity(group.highestSeverity, finding.severity);
    group.recommendation = strongerRecommendation(group.recommendation, finding.recommendation);
    groups.set(key, group);
  }
  return [...groups.values(), ...direct].sort((left, right) => {
    const leftFinding = left.type === "finding" ? left.finding : { score: left.maxScore, recommendation: left.recommendation, severity: left.highestSeverity };
    const rightFinding = right.type === "finding" ? right.finding : { score: right.maxScore, recommendation: right.recommendation, severity: right.highestSeverity };
    return compareFindings(leftFinding, rightFinding, sort);
  });
}

function warningLabel(warning) {
  const value = String(warning || "");
  const lower = value.toLowerCase();
  if (value.includes("PATCHHIVE_GITHUB_TOKEN_RO is not set") || value.includes("BOT_GITHUB_TOKEN is not set") || value.includes("GITHUB_TOKEN is not set")) return "Security feeds were skipped because GitHub token access is not configured.";
  if (value.includes("403 Forbidden") || value.includes("[missing_token_scope]") || value.includes("[forbidden]") || lower.includes("resource not accessible")) return `${value.includes("dependabot") ? "Dependabot" : "Code scanning"} alerts could not be read. ${SECURITY_SCOPE_HINT}`;
  if (lower.includes("dependabot alerts are disabled")) return "Dependabot alerts are disabled for this repository, so dependency vulnerability pressure is unavailable.";
  if (lower.includes("code scanning is not enabled")) return "Code scanning is not enabled for this repository, so code-level security findings are unavailable.";
  return value;
}

function scanSummary(scan) {
  if (!scan) return "No scan selected.";
  const hasFindings = asCount(scan.metrics?.tracked_findings) > 0 || Boolean(scan.findings?.length);
  if (!hasFindings && scan.warnings?.length) return `VulnTriage did not receive actionable findings for ${scan.repo}, and one or more GitHub security feeds could not be read.`;
  return scan.summary || `Saved VulnTriage scan for ${scan.repo}.`;
}

function buildScanMarkdown(scan) {
  if (!scan) return "";
  const metrics = scan.metrics || {};
  const lines = [
    `# VulnTriage scan for ${scan.repo}`,
    "",
    scanSummary(scan),
    "",
    `- Tracked findings: ${asCount(metrics.tracked_findings)}`,
    `- Fix now: ${asCount(metrics.fix_now)}`,
    `- Plan next: ${asCount(metrics.plan_next)}`,
    `- Watch: ${asCount(metrics.watch)}`,
    `- Code scanning alerts: ${asCount(metrics.code_scanning_alerts)}`,
    `- Dependabot alerts: ${asCount(metrics.dependency_alerts)}`,
    `- Runtime scoped (heuristic): ${runtimeScoped(metrics)}`,
    `- Owner scoped: ${asCount(metrics.owner_scoped)}`,
  ];
  const groups = groupDependencyFindings(scan.findings || []);
  if (groups.length) {
    lines.push("", "## Top remediation groups", "");
    groups.slice(0, 8).forEach((item) => {
      if (item.type === "dependency-group") {
        const top = item.findings[0] || {};
        lines.push(`- [${recommendation(item.recommendation)}] ${item.packageName} / ${item.manifest} — ${countLabel(item.findings.length, "alert")} — ${top.summary || top.title || "security advisory"}`);
      } else {
        const finding = item.finding;
        lines.push(`- [${recommendation(finding.recommendation)}] ${finding.title || findingId(finding)} — ${finding.summary || finding.next_action || finding.location || "security finding"}`);
      }
    });
  }
  if (scan.warnings?.length) {
    lines.push("", "## Warnings", "");
    scan.warnings.forEach((warning) => lines.push(`- ${warningLabel(warning)}`));
  }
  return lines.join("\n");
}

function LoginScreen({ auth }) {
  const [key, setKey] = useState("");
  const [setupCode, setSetupCode] = useState("");
  const [error, setError] = useState(auth.authError || "");
  const [busy, setBusy] = useState(false);
  const [generatedKey, setGeneratedKey] = useState("");

  async function submit(event) {
    event.preventDefault();
    if (!key.trim()) return;
    setBusy(true);
    setError("");
    try {
      await auth.authenticate(key);
    } catch (err) {
      setError(err.message || "Invalid API key.");
    } finally {
      setBusy(false);
    }
  }

  async function generate() {
    setBusy(true);
    setError("");
    try {
      const value = await auth.generateKey({ autoLogin: false, setupCode });
      setGeneratedKey(value);
      setKey(value);
    } catch (err) {
      setError(err.message || "Could not generate an API key.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <ProductShell productKey="vuln-triage">
      <div className="min-h-[calc(100vh-80px)] grid place-items-center px-6 py-20">
        <section className="surface w-full max-w-lg p-8 overflow-hidden">
          <div className="absolute -top-20 -right-16 h-56 w-56 rounded-full opacity-40 blur-2xl" style={{ backgroundImage: "var(--orb-1)" }} />
          <div className="relative">
            <div className="flex items-center justify-between">
              <div className="h-12 w-12 rounded-xl grid place-items-center text-white" style={{ backgroundImage: "linear-gradient(135deg, var(--accent-2), var(--accent-3))", boxShadow: "var(--accent-glow)" }}>
                <ShieldAlert size={20} />
              </div>
              <ThemeToggle />
            </div>
            <div className={`mt-7 text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>PatchHive · Secure product session</div>
            <h1 className={`font-display mt-2 text-[38px] leading-tight tracking-[-0.03em] font-semibold ${V3_TEXT.strong}`}>Open VulnTriage.</h1>
            <p className={`mt-3 text-[14px] leading-relaxed ${V3_TEXT.body}`}>Use the local API key to connect this security queue to the VulnTriage backend.</p>
            <form className="mt-7 space-y-3" onSubmit={submit}>
              {auth.setupCodeRequired ? <>
                <label className={`block text-[10px] uppercase tracking-[0.2em] ${V3_TEXT.mute}`} htmlFor="setup-code">Setup code</label>
                <div className="surface-inset h-11 rounded-xl px-3 flex items-center gap-2"><KeyRound size={14} className={V3_TEXT.dim} /><input id="setup-code" value={setupCode} onChange={(event) => setSetupCode(event.target.value)} className={`bg-transparent outline-none w-full text-[13px] ${V3_TEXT.strong}`} autoComplete="off" spellCheck={false} /></div>
                <p className={`text-[11px] ${V3_TEXT.mute}`}>First start: copy the code from this product's log, then generate a key and save it.</p>
              </> : null}
              <label className={`block text-[10px] uppercase tracking-[0.2em] ${V3_TEXT.mute}`} htmlFor="api-key">API key</label>
              <div className="surface-inset h-11 rounded-xl px-3 flex items-center gap-2">
                <KeyRound size={14} className={V3_TEXT.dim} />
                <input id="api-key" value={key} onChange={(event) => setKey(event.target.value)} className={`bg-transparent outline-none w-full text-[13px] ${V3_TEXT.strong}`} type="password" autoComplete="current-password" />
              </div>
              {error ? <p className="text-[12px] text-red-700 dark:text-red-300">{error}</p> : null}
              {generatedKey ? <p className={`text-[11px] ${V3_TEXT.mute}`}>Save this key now. It will not be shown again.<code className={`surface-inset mt-2 block select-all break-all rounded-xl p-3 font-mono text-[12px] ${V3_TEXT.strong}`}>{generatedKey}</code></p> : null}
              <div className="flex gap-2 pt-2">
                <button disabled={busy || !key.trim()} className="h-10 flex-1 rounded-full text-[12px] font-semibold text-white disabled:opacity-50" style={{ backgroundImage: "linear-gradient(90deg, var(--accent), var(--accent-2))", boxShadow: "var(--accent-glow)" }} type="submit">
                  {busy ? "Connecting…" : "Connect"}
                </button>
                {auth.bootstrapRequired ? <button disabled={busy} onClick={generate} className={`surface-inset h-10 px-4 rounded-full text-[12px] ${V3_TEXT.body}`} type="button">Generate key</button> : null}
              </div>
            </form>
          </div>
        </section>
      </div>
    </ProductShell>
  );
}

function LoadingScreen() {
  return (
    <ProductShell productKey="vuln-triage">
      <div className={`min-h-[calc(100vh-80px)] grid place-items-center text-[13px] ${V3_TEXT.mute}`}>Connecting to VulnTriage…</div>
    </ProductShell>
  );
}

function FindingRow({ finding, onOpen }) {
  const severity = String(finding.severity || "low").toLowerCase();
  const rec = recommendation(finding.recommendation);
  return (
    <button type="button" onClick={() => onOpen(finding)} className="surface-inset group rounded-xl p-4 hover:brightness-110 hover:shadow-[0_10px_30px_-15px_rgba(15,23,42,0.35)] w-full text-left">
      <div className="grid grid-cols-[auto_1fr] sm:grid-cols-[auto_1fr_auto] gap-4 items-center">
        <div className={`h-12 w-12 rounded-xl bg-gradient-to-br ${SEVERITY_CLASSES[severity] || SEVERITY_CLASSES.low} grid place-items-center shadow-inner`}>
          <span className="font-display font-semibold text-[15px] tabular-nums">{Number(finding.score || 0).toFixed(1)}</span>
        </div>
        <div className="min-w-0">
          <div className={`flex items-center gap-2 text-[10px] uppercase tracking-[0.2em] ${V3_TEXT.mute}`}>
            <span className="truncate">{findingId(finding)}</span><span className="opacity-40">·</span><span>{String(finding.source || "scan").replaceAll("_", " ")}</span><span className="opacity-40">·</span><span>{timeAgo(finding.created_at)}</span>
          </div>
          <div className={`mt-1 font-display font-medium text-[16px] tracking-tight ${V3_TEXT.strong} truncate`}>{finding.title || finding.summary}</div>
          <div className={`mt-1 text-[12px] ${V3_TEXT.mute} font-mono truncate`}>
            {finding.location || "repository"} <span className={V3_TEXT.dim}>·</span> <span className={V3_TEXT.body}>{findingPackage(finding)}</span>
          </div>
        </div>
        <div className="col-span-2 sm:col-span-1 flex items-center justify-end gap-2">
          {finding.owner_hint ? <span className={`hidden xl:inline surface-inset rounded-full px-2.5 py-1 text-[10px] ${V3_TEXT.body}`}>{finding.owner_hint}</span> : null}
          <span className={`text-[10px] uppercase tracking-widest px-2.5 py-1 rounded-full border ${RECOMMENDATION_CLASSES[rec]}`}>{rec}</span>
          <ArrowUpRight size={14} className={`${V3_TEXT.dim} group-hover:translate-x-0.5 group-hover:-translate-y-0.5 transition`} />
        </div>
      </div>
    </button>
  );
}

function DependencyGroupRow({ group, onOpen }) {
  const [expanded, setExpanded] = useState(false);
  const severity = findingSeverity({ severity: group.highestSeverity });
  const rec = recommendation(group.recommendation);
  const owners = [...new Set(group.findings.map(findingOwner))];
  const runtimeCount = group.findings.filter((finding) => String(finding.reachability || "").toLowerCase().includes("runtime")).length;
  return (
    <div className="surface-inset rounded-xl p-4">
      <button type="button" onClick={() => setExpanded((value) => !value)} className="grid w-full grid-cols-[auto_1fr_auto] items-center gap-4 text-left">
        <div className={`h-12 w-12 rounded-xl bg-gradient-to-br ${SEVERITY_CLASSES[severity] || SEVERITY_CLASSES.low} grid place-items-center shadow-inner`}>
          <span className="font-display font-semibold text-[15px] tabular-nums">{group.maxScore.toFixed(1)}</span>
        </div>
        <div className="min-w-0">
          <div className={`text-[10px] uppercase tracking-[0.2em] ${V3_TEXT.mute}`}>Dependabot remediation group · {countLabel(group.findings.length, "alert")}</div>
          <div className={`mt-1 truncate font-display text-[16px] font-medium tracking-tight ${V3_TEXT.strong}`}>{group.packageName} <span className={V3_TEXT.dim}>/ {group.manifest}</span></div>
          <div className={`mt-1 truncate text-[12px] font-mono ${V3_TEXT.mute}`}>{group.ecosystem} · {owners.length} owner scope{owners.length === 1 ? "" : "s"}{runtimeCount ? ` · ${runtimeCount} runtime scoped` : ""}</div>
        </div>
        <div className="flex items-center gap-2">
          <span className={`hidden sm:inline text-[10px] uppercase tracking-widest px-2.5 py-1 rounded-full border ${RECOMMENDATION_CLASSES[rec]}`}>{rec}</span>
          {expanded ? <ChevronUp size={14} className={V3_TEXT.dim} /> : <ChevronDown size={14} className={V3_TEXT.dim} />}
        </div>
      </button>
      {expanded ? <div className="mt-4 space-y-2 border-t pt-4" style={{ borderColor: "var(--surface-border-2)" }}>
        <div className={`pb-1 text-[11px] ${V3_TEXT.mute}`}>Choose an alert to inspect its evidence, references, and remediation details.</div>
        {group.findings.map((finding) => <FindingRow finding={finding} key={finding.key || findingId(finding)} onOpen={onOpen} />)}
      </div> : null}
    </div>
  );
}

function FindingDetail({ finding, onBack }) {
  const severity = String(finding.severity || "low").toLowerCase();
  const rec = recommendation(finding.recommendation);
  const references = [...new Set([finding.html_url, ...(finding.references || [])].filter(Boolean))];
  const activity = useMemo(() => findingActivity(finding), [finding]);

  return (
    <>
      <header className="px-3 sm:px-6 pt-3 sm:pt-6">
        <div className="surface mx-auto max-w-[1200px] px-5 h-16 flex items-center justify-between">
          <button onClick={onBack} className={`flex items-center gap-2 text-[12px] ${V3_TEXT.body}`} type="button"><ArrowLeft size={14} /> Back to queue</button>
          <div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>PatchHive · Finding detail</div>
          <ThemeToggle />
        </div>
      </header>
      <div className="mx-auto max-w-[1200px] px-3 sm:px-6 pt-8 pb-24 grid grid-cols-12 gap-6">
        <section className="col-span-12 lg:col-span-8 space-y-6">
          <div className="surface p-8">
            <div className="flex items-start gap-5">
              <div className={`h-16 w-16 rounded-2xl bg-gradient-to-br ${SEVERITY_CLASSES[severity] || SEVERITY_CLASSES.low} grid place-items-center shadow-inner shrink-0`}>
                <div className="text-center"><div className="font-display font-semibold text-[18px] tabular-nums leading-none">{Number(finding.score || 0).toFixed(1)}</div><div className="mt-1 text-[9px] uppercase tracking-widest opacity-80">{severity}</div></div>
              </div>
              <div className="min-w-0 flex-1">
                <div className={`flex flex-wrap items-center gap-2 text-[10px] uppercase tracking-[0.2em] ${V3_TEXT.mute}`}><span>{findingId(finding)}</span><span className="opacity-40">·</span><span>{String(finding.source || "scan").replaceAll("_", " ")}</span></div>
                <h1 className={`mt-2 font-display text-[32px] leading-tight tracking-tight font-semibold ${V3_TEXT.strong}`}>{finding.title || finding.summary}</h1>
                <div className={`mt-2 text-[13px] font-mono ${V3_TEXT.mute}`}>{finding.location || "repository"} <span className={V3_TEXT.dim}>·</span> <span className={V3_TEXT.body}>{findingPackage(finding)}</span></div>
              </div>
            </div>
            <div className="mt-8 grid grid-cols-2 sm:grid-cols-4 gap-3 text-[12px]">
              <Meta label="Detected" value={finding.created_at ? new Date(finding.created_at).toLocaleDateString() : "scan time"} />
              <Meta label="Owner" value={finding.owner_hint || "repo maintainers"} />
              <Meta label="Priority" value={rec} />
              <Meta label="Reachability" value={finding.reachability || "unknown"} />
            </div>
          </div>
          <div className="surface p-6">
            <div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Context</div>
            <p className={`mt-3 text-[14px] leading-relaxed ${V3_TEXT.body}`}>{finding.summary || "No summary was returned by this security feed."}</p>
            <div className={`mt-6 text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Remediation</div>
            <p className={`mt-3 text-[14px] leading-relaxed ${V3_TEXT.body}`}>{finding.next_action || "Review the finding and plan the smallest safe remediation."}</p>
            {finding.evidence?.length ? <ul className={`mt-6 space-y-2 text-[12px] ${V3_TEXT.body}`}>{finding.evidence.map((item) => <li className="surface-inset rounded-xl p-3" key={item}>{item}</li>)}</ul> : null}
          </div>
          <ActivityTimeline caption="derived from saved GitHub evidence" eventTypes={TIMELINE_TYPES} events={activity} />
        </section>
        <aside className="col-span-12 lg:col-span-4 space-y-6">
          <div className="surface p-6">
            <div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Finding status</div>
            <div className={`mt-4 inline-flex text-[10px] uppercase tracking-widest px-3 py-1.5 rounded-full border ${RECOMMENDATION_CLASSES[rec]}`}>{rec}</div>
            <dl className="mt-5 space-y-3">
              <SideValue label="Severity" value={severity} />
              <SideValue label="Tool" value={finding.tool_name || finding.source || "GitHub"} />
              <SideValue label="Package" value={findingPackage(finding)} />
            </dl>
          </div>
          {references.length ? <div className="surface p-6"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>References</div><div className="mt-4 space-y-2">{references.map((href) => <a className={`surface-inset rounded-xl p-3 flex items-center justify-between text-[12px] ${V3_TEXT.body}`} href={href} key={href} rel="noreferrer" target="_blank"><span className="truncate">Open source</span><ExternalLink size={12} /></a>)}</div></div> : null}
        </aside>
      </div>
    </>
  );
}

function Meta({ label, value }) {
  return <div className="surface-inset rounded-xl p-3"><div className={`text-[10px] uppercase tracking-widest ${V3_TEXT.mute}`}>{label}</div><div className={`mt-1 text-[13px] ${V3_TEXT.strong} truncate`}>{value}</div></div>;
}

function SideValue({ label, value }) {
  return <div className="flex items-center justify-between gap-4"><dt className={`text-[11px] ${V3_TEXT.mute}`}>{label}</dt><dd className={`text-[12px] ${V3_TEXT.strong} text-right`}>{value}</dd></div>;
}

function MainProduct({ auth }) {
  const fetcher = useMemo(() => createApiFetcher(auth.apiKey), [auth.apiKey]);
  const repoInput = useRef(null);
  const [activeTab, setActiveTab] = useState(() => localStorage.getItem("vuln-triage.v3.tab") || "triage");
  const [form, setForm] = useState(() => ({
    repo: localStorage.getItem("vuln-triage.v3.repo") || "",
    include_code_scanning: true,
    include_dependency_alerts: true,
  }));
  const [health, setHealth] = useState({});
  const [checks, setChecks] = useState([]);
  const [history, setHistory] = useState([]);
  const [historyRead, setHistoryRead] = useState(NO_HISTORY_READ);
  const [scan, setScan] = useState(null);
  const [selectedFinding, setSelectedFinding] = useState(null);
  const [query, setQuery] = useState("");
  const [historyQuery, setHistoryQuery] = useState("");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [running, setRunning] = useState(false);
  const dashboard = useSavedDashboardViews({ storageKey: DASHBOARD_VIEW_KEY, defaultView: DEFAULT_DASHBOARD_VIEW });
  const historyDashboard = useSavedDashboardViews({ storageKey: HISTORY_VIEW_KEY, defaultView: DEFAULT_HISTORY_VIEW });

  async function refresh({ loadLatest = false } = {}) {
    setError("");
    setLoading(true);
    try {
      const [nextHealth, nextChecks] = await Promise.all([
        readJson(await fetcher(`${API}/health`)),
        readJson(await fetcher(`${API}/startup/checks`)),
      ]);
      setHealth(nextHealth);
      setChecks(nextChecks.checks || []);
      let nextHistory;
      try {
        const response = await fetcher(`${API}/history`);
        nextHistory = await readJson(response);
        setHistoryRead(historyWasRead(response));
      } catch (err) {
        setHistoryRead(historyReadFailed);
        throw err;
      }
      setHistory(Array.isArray(nextHistory) ? nextHistory : []);
      const latest = Array.isArray(nextHistory) ? nextHistory[0] : null;
      if ((loadLatest || !scan) && latest?.id) {
        setScan(await readJson(await fetcher(`${API}/history/${encodeURIComponent(latest.id)}`)));
      }
    } catch (err) {
      setError(err.message || "Could not load VulnTriage.");
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => { refresh({ loadLatest: true }); }, []);
  useEffect(() => { localStorage.setItem("vuln-triage.v3.tab", activeTab); }, [activeTab]);
  useEffect(() => { localStorage.setItem("vuln-triage.v3.repo", form.repo); }, [form.repo]);

  async function runScan() {
    if (!form.repo.trim()) {
      setError("Enter a repository in owner/name format before running a scan.");
      setActiveTab("sources");
      window.setTimeout(() => repoInput.current?.focus(), 0);
      return;
    }
    setRunning(true);
    setError("");
    try {
      const result = await readJson(await fetcher(`${API}/scan/github/findings`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(form),
      }));
      setScan(result);
      setSelectedFinding(null);
      setActiveTab("triage");
      await refresh();
    } catch (err) {
      setError(err.message || "The security scan failed.");
    } finally {
      setRunning(false);
    }
  }

  async function loadScan(id) {
    setError("");
    try {
      setScan(await readJson(await fetcher(`${API}/history/${encodeURIComponent(id)}`)));
      setActiveTab("triage");
    } catch (err) {
      setError(err.message || "Could not load that scan.");
    }
  }

  const findings = scan?.findings || [];
  const ownerOptions = useMemo(() => [...new Set(findings.map(findingOwner))].sort(), [findings]);
  const filtered = useMemo(() => findings.filter((finding) => {
    if (dashboard.view.status !== "all" && findingStatus(finding) !== dashboard.view.status) return false;
    if (dashboard.view.priority !== "all" && recommendation(finding.recommendation) !== dashboard.view.priority) return false;
    if (dashboard.view.owner !== "all" && findingOwner(finding) !== dashboard.view.owner) return false;
    if (dashboard.view.severity !== "all" && findingSeverity(finding) !== dashboard.view.severity) return false;
    const text = `${findingId(finding)} ${finding.title} ${finding.summary} ${finding.location} ${finding.package_name}`.toLowerCase();
    return !query.trim() || text.includes(query.trim().toLowerCase());
  }).sort((left, right) => compareFindings(left, right, dashboard.view.sort)), [dashboard.view, findings, query]);
  const queueItems = useMemo(() => dashboard.view.grouping === "dependencies" ? groupDependencyFindings(filtered, dashboard.view.sort) : filtered.map((finding) => ({ type: "finding", finding })), [dashboard.view.grouping, dashboard.view.sort, filtered]);
  const dashboardFilters = [
    { key: "status", label: "Status", value: dashboard.view.status, options: [{ value: "all", label: "All" }, ...[...new Set(findings.map(findingStatus))].sort().map((value) => ({ value, label: value }))] },
    { key: "priority", label: "Priority", value: dashboard.view.priority, options: [{ value: "all", label: "All" }, ...["fix now", "plan next", "watch"].map((value) => ({ value, label: value }))] },
    { key: "owner", label: "Owner", value: dashboard.view.owner, options: [{ value: "all", label: "All" }, ...ownerOptions.map((value) => ({ value, label: value }))] },
    { key: "severity", label: "Severity", value: dashboard.view.severity, options: [{ value: "all", label: "All" }, ...["critical", "high", "medium", "moderate", "low"].map((value) => ({ value, label: value }))] },
    { key: "grouping", label: "Grouping", value: dashboard.view.grouping, options: [{ value: "dependencies", label: "Dependency groups" }, { value: "individual", label: "Individual alerts" }] },
  ];
  const metrics = scan?.metrics || {};
  const activeRepo = scan?.repo || form.repo || "No repository selected";
  const priorityFindings = useMemo(() => [...findings]
    .sort((left, right) => Number(right.score || 0) - Number(left.score || 0))
    .slice(0, 3)
    .map((finding) => {
      const rec = recommendation(finding.recommendation);
      return {
        id: findingId(finding),
        title: finding.title || finding.summary || findingId(finding),
        summary: finding.summary || finding.next_action || finding.location,
        score: Math.round(Number(finding.score || 0)),
        status: rec,
        tone: rec === "fix now" ? "hot" : rec === "plan next" ? "warn" : "neutral",
        finding,
      };
    }), [findings]);
  const filteredHistory = useMemo(() => history.filter((item) => {
    if (historyDashboard.view.repo !== "all" && item.repo !== historyDashboard.view.repo) return false;
    if (historyDashboard.view.urgency === "fix-now" && !asCount(item.fix_now)) return false;
    if (historyDashboard.view.urgency === "plan-next" && !asCount(item.plan_next)) return false;
    if (historyDashboard.view.urgency === "watch-only" && (asCount(item.fix_now) || asCount(item.plan_next))) return false;
    if (historyDashboard.view.feed === "code" && !asCount(item.code_scanning_alerts)) return false;
    if (historyDashboard.view.feed === "dependencies" && !asCount(item.dependency_alerts)) return false;
    const text = `${item.id} ${item.repo} ${item.summary}`.toLowerCase();
    return !historyQuery.trim() || text.includes(historyQuery.trim().toLowerCase());
  }).sort((left, right) => {
    if (historyDashboard.view.sort === "oldest") return new Date(left.created_at) - new Date(right.created_at);
    if (historyDashboard.view.sort === "tracked-desc") return asCount(right.tracked_findings) - asCount(left.tracked_findings) || new Date(right.created_at) - new Date(left.created_at);
    if (historyDashboard.view.sort === "fix-now-desc") return asCount(right.fix_now) - asCount(left.fix_now) || new Date(right.created_at) - new Date(left.created_at);
    if (historyDashboard.view.sort === "repo") return left.repo.localeCompare(right.repo) || new Date(right.created_at) - new Date(left.created_at);
    return new Date(right.created_at) - new Date(left.created_at);
  }), [history, historyDashboard.view, historyQuery]);
  const historyFilters = [
    { key: "repo", label: "Repository", value: historyDashboard.view.repo, options: [{ value: "all", label: "All" }, ...[...new Set(history.map((item) => item.repo).filter(Boolean))].sort().map((repo) => ({ value: repo, label: repo }))] },
    { key: "urgency", label: "Urgency", value: historyDashboard.view.urgency, options: [{ value: "all", label: "All" }, { value: "fix-now", label: "Has fix now" }, { value: "plan-next", label: "Has plan next" }, { value: "watch-only", label: "Watch only" }] },
    { key: "feed", label: "Feed", value: historyDashboard.view.feed, options: [{ value: "all", label: "All" }, { value: "code", label: "Code scanning" }, { value: "dependencies", label: "Dependabot" }] },
  ];

  if (selectedFinding) {
    return <ProductShell productKey="vuln-triage"><FindingDetail finding={selectedFinding} onBack={() => setSelectedFinding(null)} /></ProductShell>;
  }

  return (
    <ProductShell productKey="vuln-triage">
      <ProductHeader
        activeTab={activeTab}
        githubLabel={health.github_ready ? "GitHub verified" : health.github?.token_configured ? "GitHub unverified" : "Token missing"}
        icon={ShieldAlert}
        onRun={runScan}
        onTabChange={setActiveTab}
        productName="VulnTriage"
        runDisabled={running}
        runLabel={running ? "Scanning…" : "Run scan"}
        subtitle="security queue"
        tabs={TABS}
      />
      <div className="mx-auto max-w-[1440px] px-3 sm:px-6 pt-6 sm:pt-10 pb-24">
        {error ? <div className="surface mb-6 px-5 py-4 text-[12px] text-red-800 dark:text-red-300">{error}</div> : null}
        {historyNotice(historyRead) ? <div className="surface mb-6 px-5 py-4 text-[12px] text-amber-800 dark:text-amber-300">{historyNotice(historyRead)}</div> : null}
        {activeTab === "triage" ? (
          <>
            <section className="grid grid-cols-12 gap-6 items-stretch">
              <div className="surface col-span-12 lg:col-span-8 p-6 sm:p-10">
                <div className={`flex items-center gap-2 text-[11px] tracking-[0.2em] uppercase ${V3_TEXT.mute}`}><Sparkles size={12} style={{ color: "var(--accent-2)" }} /> Security queue · {activeRepo}</div>
                <h1 className={`font-display mt-4 text-[44px] sm:text-[68px] leading-[0.95] tracking-[-0.03em] font-semibold ${V3_TEXT.strong}`}>
                  Security findings <br />
                  ranked by{" "}<span className="bg-clip-text text-transparent" style={{ backgroundImage: "linear-gradient(90deg, var(--accent), var(--accent-2), #cbd5e1)" }}>urgency.</span>
                </h1>
                <p className={`mt-6 max-w-xl text-[15px] ${V3_TEXT.body} leading-relaxed`}>Reads GitHub code scanning and Dependabot alerts, then sorts them into fix-now, plan-next, and watch—all in one calm, luminous surface.</p>
                <div className="mt-8 flex flex-wrap gap-2">
                  {[activeRepo, countLabel(metrics.code_scanning_alerts, "code finding"), countLabel(metrics.dependency_alerts, "dependency alert")].map((value, index) => <span key={`${value}-${index}`} className={`surface-inset px-3 h-8 rounded-full text-[12px] flex items-center gap-2 ${index === 0 ? V3_TEXT.strong : V3_TEXT.mute}`}><span className="h-1.5 w-1.5 rounded-full" style={{ background: index === 0 ? "var(--accent-2)" : "var(--text-dim)" }} />{value}</span>)}
                </div>
              </div>
              <div className="surface col-span-12 lg:col-span-4 p-6 overflow-hidden">
                <div className="absolute -top-20 -right-16 h-56 w-56 rounded-full opacity-40 blur-2xl" style={{ backgroundImage: "var(--orb-1)" }} />
                <div className="relative">
                  <div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute} flex items-center gap-1.5`}><Clock size={11} /> Current assessment</div>
                  <div className={`mt-3 font-display text-[46px] font-semibold ${V3_TEXT.strong} leading-none`}>{scan?.warnings?.length ? "partial" : metrics.fix_now ? "fix now" : metrics.plan_next ? "plan next" : metrics.tracked_findings ? "watch" : scan ? "clear" : "idle"}</div>
                  <div className={`mt-2 text-[12px] leading-relaxed ${V3_TEXT.mute}`}>{scanSummary(scan)}</div>
                  <div className="mt-6 h-2 rounded-full overflow-hidden" style={{ background: "var(--surface-border)" }}><div className="h-full rounded-full" style={{ width: scan ? "100%" : "8%", backgroundImage: "linear-gradient(90deg, var(--accent), var(--accent-2))" }} /></div>
                  <PriorityHighlights className="mt-6" emptyLabel={scan ? "No active security findings in this scan." : "Run a security scan to load prioritized findings."} items={priorityFindings} label="Prioritized findings" onOpen={(item) => setSelectedFinding(item.finding)} />
                </div>
              </div>
            </section>
            <ScanWarnings formatWarning={warningLabel} warnings={scan?.warnings || []} />
            <section className="mt-8 grid grid-cols-2 lg:grid-cols-4 gap-4">
              <MetricCard icon={Activity} label="Fix now" value={metrics.fix_now || 0} footerLeft="live" footerRight="highest urgency" tone={METRIC_TONES.fix_now} />
              <MetricCard icon={Activity} label="Plan next" value={metrics.plan_next || 0} footerLeft="live" footerRight="owner follow-up" tone={METRIC_TONES.plan_next} />
              <MetricCard icon={Activity} label="Watch" value={metrics.watch || 0} footerLeft="live" footerRight="low pressure" tone={METRIC_TONES.watch} />
              <MetricCard icon={Activity} label="Runtime scoped" value={runtimeScoped(metrics)} footerLeft="heuristic" footerRight="not exploit proof" tone={METRIC_TONES.runtime_scoped} />
            </section>
            <section className="mt-8 grid grid-cols-12 gap-6">
              <div className="col-span-12 lg:col-span-8 space-y-6">
                <div className="surface p-5">
                  <div className="mb-4">
                    <div className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
                      <div><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Findings</div><div className={`font-display text-2xl mt-0.5 tracking-tight ${V3_TEXT.strong}`}>{filtered.length} in view <span className={`${V3_TEXT.dim} font-normal`}>/ {findings.length} tracked</span></div></div>
                      <div className="flex items-center gap-2">
                        <CopyMarkdownButton content={buildScanMarkdown(scan)} onError={() => setError("Could not copy the scan summary to the clipboard.")} />
                        <button onClick={() => scan?.id ? loadScan(scan.id) : refresh({ loadLatest: true })} className={`surface-inset h-9 rounded-full px-3 text-[11px] ${V3_TEXT.body}`} type="button">Refresh</button>
                      </div>
                    </div>
                  </div>
                  <DashboardControls
                    filters={dashboardFilters}
                    onApplySavedView={dashboard.applyView}
                    onDeleteSavedView={dashboard.deleteView}
                    onFilterChange={dashboard.updateView}
                    onQueryChange={setQuery}
                    onReset={() => { dashboard.resetView(); setQuery(""); }}
                    onSaveView={dashboard.saveView}
                    onSortChange={(value) => dashboard.updateView("sort", value)}
                    query={query}
                    savedViews={dashboard.savedViews}
                    sort={dashboard.view.sort}
                    sortOptions={[
                      { value: "score-desc", label: "Score · high first" },
                      { value: "score-asc", label: "Score · low first" },
                      { value: "severity-desc", label: "Severity" },
                      { value: "priority-desc", label: "Priority" },
                      { value: "newest", label: "Newest" },
                      { value: "owner", label: "Owner" },
                    ]}
                  />
                  <div className="mt-5">
                    {loading ? <div className={`py-14 text-center text-[13px] ${V3_TEXT.mute}`}>Loading findings…</div> : <ProgressiveList
                      empty={<div className={`py-14 text-center text-[13px] ${V3_TEXT.mute}`}>No findings match this view.</div>}
                      initialCount={6}
                      itemLabel={dashboard.view.grouping === "dependencies" ? "queue items" : "findings"}
                      items={queueItems}
                      renderItem={(item) => item.type === "dependency-group"
                        ? <DependencyGroupRow group={item} key={item.key} onOpen={setSelectedFinding} />
                        : <FindingRow finding={item.finding} key={item.finding.key || findingId(item.finding)} onOpen={setSelectedFinding} />}
                    />}
                  </div>
                </div>
              </div>
              <aside className="col-span-12 lg:col-span-4 space-y-6">
                <div className="surface p-5 overflow-hidden">
                  <div className="absolute -top-10 -right-10 h-32 w-32 rounded-full opacity-60 blur-2xl" style={{ backgroundImage: "var(--orb-1)" }} />
                  <div className="relative"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Active repo</div><div className={`mt-2 font-display text-[22px] font-semibold ${V3_TEXT.strong}`}>{activeRepo}</div><div className={`mt-1 text-[12px] ${V3_TEXT.mute}`}>{scan ? `${countLabel(metrics.tracked_findings, "finding")} from GitHub security feeds · scanned ${timeAgo(scan.created_at)} ago` : "GitHub security feeds"}</div></div>
                </div>
                <div className="surface p-5">
                  <div className="flex items-center justify-between mb-3"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Feeds</div><Zap size={13} style={{ color: "var(--accent-2)" }} /></div>
                  {[["Code scanning", metrics.code_scanning_alerts || 0, "bg-orange-600"], ["Dependabot", metrics.dependency_alerts || 0, "bg-amber-500"], ["Owner scoped", metrics.owner_scoped || 0, "bg-slate-500"], ["Runtime scoped", runtimeScoped(metrics), "bg-red-700"]].map(([label, value, dot], index) => <div key={label} className={`flex items-center justify-between py-2.5 ${index ? "border-t" : ""}`} style={index ? { borderColor: "var(--surface-border-2)" } : undefined}><span className={`flex items-center gap-2 text-[13px] ${V3_TEXT.body}`}><span className={`h-1.5 w-1.5 rounded-full ${dot}`} />{label}</span><span className={`font-display text-[15px] font-semibold tabular-nums ${V3_TEXT.strong}`}>{value}</span></div>)}
                </div>
                <div className="surface p-5">
                  <div className="flex items-center justify-between mb-3"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Recent scans</div><Cpu size={13} className={V3_TEXT.mute} /></div>
                  {history.slice(0, 4).map((item, index) => <button key={item.id} onClick={() => loadScan(item.id)} className={`w-full flex items-center justify-between py-2 text-left ${index ? "border-t" : ""}`} style={index ? { borderColor: "var(--surface-border-2)" } : undefined} type="button"><div><div className={`text-[13px] ${V3_TEXT.strong}`}>{item.repo}</div><div className={`text-[11px] ${V3_TEXT.mute}`}>{timeAgo(item.created_at)} ago · {countLabel(item.tracked_findings, "finding")}</div></div><span className={`text-[10px] uppercase tracking-wider px-2 py-0.5 rounded-full border ${item.fix_now ? RECOMMENDATION_CLASSES["fix now"] : item.plan_next ? RECOMMENDATION_CLASSES["plan next"] : RECOMMENDATION_CLASSES.watch}`}>{item.fix_now ? "hold" : item.plan_next ? "plan" : "watch"}</span></button>)}
                  {!history.length && !historyUnknown(historyRead) ? <div className={`py-6 text-center text-[12px] ${V3_TEXT.mute}`}>No saved scans yet.</div> : null}
                </div>
              </aside>
            </section>
          </>
        ) : null}
        {activeTab === "history" ? <HistoryTab dashboard={historyDashboard} filters={historyFilters} totalCount={historyUnknown(historyRead) ? "unknown" : history.length} items={filteredHistory} loadScan={loadScan} loading={loading} onQueryChange={setHistoryQuery} onRefresh={() => refresh({ loadLatest: false })} query={historyQuery} /> : null}
        {activeTab === "checks" ? <ChecksTab checks={checks} health={health} onRefresh={() => refresh({ loadLatest: false })} /> : null}
        {activeTab === "sources" ? <SourcesTab form={form} health={health} onChange={setForm} onRun={runScan} repoInput={repoInput} running={running} /> : null}
      </div>
    </ProductShell>
  );
}

function HistoryTab({ dashboard, filters, items, loadScan, loading, onQueryChange, onRefresh, query, totalCount }) {
  return <HistoryDashboard dashboard={dashboard} emptyLabel="No saved scans match this view." filters={filters} itemLabel="scans" items={items} loading={loading} onQueryChange={onQueryChange} onRefresh={onRefresh} query={query} renderItem={(item) => <button className="surface-inset rounded-xl p-4 w-full text-left flex items-center justify-between gap-4" key={item.id} onClick={() => loadScan(item.id)} type="button"><div className="min-w-0 flex-1"><div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between"><div className={`font-display text-[16px] ${V3_TEXT.strong}`}>{item.repo}</div><div className="flex shrink-0 flex-wrap gap-2"><span className={`inline-flex min-h-7 items-center justify-center rounded-full border px-2.5 text-[10px] ${RECOMMENDATION_CLASSES["fix now"]}`}>{item.fix_now || 0} fix now</span><span className={`inline-flex min-h-7 items-center justify-center rounded-full border px-2.5 text-[10px] ${RECOMMENDATION_CLASSES["plan next"]}`}>{item.plan_next || 0} plan next</span><span className={`inline-flex min-h-7 items-center justify-center rounded-full border px-2.5 text-[10px] ${RECOMMENDATION_CLASSES.watch}`}>{item.watch || 0} watch</span></div></div>{item.summary ? <div className={`mt-1 line-clamp-2 text-[12px] ${V3_TEXT.body}`}>{item.summary}</div> : null}<div className={`mt-2 flex flex-wrap gap-x-2 gap-y-1 text-[11px] ${V3_TEXT.mute}`}><span>{new Date(item.created_at).toLocaleString()}</span><span>· run {String(item.id || "unknown").slice(0, 8)}</span><span>· {countLabel(item.tracked_findings, "finding")}</span><span>· {asCount(item.code_scanning_alerts)} code / {asCount(item.dependency_alerts)} dependency</span></div></div><ArrowUpRight size={14} className={`${V3_TEXT.dim} shrink-0`} /></button>} searchPlaceholder="Search repository, summary, run ID…" sortOptions={[{ value: "newest", label: "Newest first" }, { value: "oldest", label: "Oldest first" }, { value: "fix-now-desc", label: "Most fix now" }, { value: "tracked-desc", label: "Most findings" }, { value: "repo", label: "Repository" }]} title="Scan history." totalCount={totalCount} />;
}

function ChecksTab({ checks, health, onRefresh }) {
  return <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,2fr)_minmax(320px,1fr)]"><section className="surface p-6"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Startup evidence</div><h1 className={`font-display mt-2 text-[42px] tracking-tight font-semibold ${V3_TEXT.strong}`}>System checks.</h1><div className="mt-7"><StartupCheckList checks={checks} /></div></section><aside className="space-y-6"><section className="surface p-6"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Unified backend</div><div className={`mt-3 font-display text-[46px] font-semibold ${V3_TEXT.strong}`}>{health.status || "unknown"}</div><dl className="mt-6 space-y-3"><SideValue label="Database" value={health.db_ok ? "ready" : "unavailable"} /><SideValue label="GitHub" value={health.github_ready ? "verified" : health.github?.token_configured ? "verification failed" : "token missing"} /><SideValue label="Saved scans" value={String(health.scan_count ?? "unavailable")} /></dl><button onClick={onRefresh} className={`surface-inset mt-6 h-10 w-full rounded-full text-[12px] ${V3_TEXT.body}`} type="button">Refresh checks</button></section><section className="surface p-6"><div className={`flex items-center gap-2 text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}><GitBranch size={12}/> GitHub security-read path</div><dl className="mt-5 space-y-3"><SideValue label="Token" value={health.github_ready ? "verified" : health.github?.token_configured ? "unverified" : "missing"}/><SideValue label="Code scanning" value="per target"/><SideValue label="Dependabot" value="per target"/><SideValue label="Mode" value="read only"/></dl><GitHubPermissionGuidance>{SECURITY_SCOPE_HINT}</GitHubPermissionGuidance></section><section className="surface p-6"><div className={`flex items-center gap-2 text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}><Database size={12}/> Product state</div><div className="surface-inset mt-5 rounded-xl p-3"><div className={`text-[10px] uppercase tracking-wider ${V3_TEXT.mute}`}>Database path</div><div className={`mt-1 break-all text-[12px] ${V3_TEXT.strong}`}>{health.db_path || "unknown"}</div></div><dl className="mt-4 space-y-3"><SideValue label="Authentication" value={health.auth_enabled ? "enabled" : "disabled"}/><SideValue label="Repositories" value={String(health.repo_count ?? "unavailable")}/></dl></section></aside></div>;
}

function SourcesTab({ form, health, onChange, onRun, repoInput, running }) {
  return <div className="grid grid-cols-12 gap-6"><section className="surface col-span-12 lg:col-span-8 p-8"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>GitHub intake</div><h1 className={`font-display mt-2 text-[42px] tracking-tight font-semibold ${V3_TEXT.strong}`}>Choose a repository.</h1><p className={`mt-3 max-w-xl text-[14px] ${V3_TEXT.body}`}>VulnTriage reads security feeds without changing repository code.</p><div className="mt-7"><label className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`} htmlFor="repo">Repository</label><div className="surface-inset mt-2 rounded-xl h-12 px-4 flex items-center gap-2"><Github size={14} className={V3_TEXT.dim} /><input id="repo" ref={repoInput} value={form.repo} onChange={(event) => onChange((current) => ({ ...current, repo: event.target.value }))} placeholder="owner/repository" className={`bg-transparent outline-none w-full text-[13px] ${V3_TEXT.strong}`} /></div></div><div className="mt-5 grid grid-cols-2 gap-3">{[["include_code_scanning", "Code scanning alerts"], ["include_dependency_alerts", "Dependabot alerts"]].map(([key, label]) => <label className={`surface-inset rounded-xl p-4 flex items-center gap-3 text-[13px] ${V3_TEXT.body}`} key={key}><input checked={form[key]} onChange={(event) => onChange((current) => ({ ...current, [key]: event.target.checked }))} type="checkbox" className="accent-[color:var(--accent-2)]" />{label}</label>)}</div><button disabled={running || !form.repo.trim()} onClick={onRun} className="mt-6 h-11 px-5 rounded-full text-[12px] font-semibold text-white disabled:opacity-50" style={{ backgroundImage: "linear-gradient(90deg, var(--accent), var(--accent-2))", boxShadow: "var(--accent-glow)" }} type="button">{running ? "Scanning…" : "Run security scan"}</button></section><aside className="surface col-span-12 lg:col-span-4 p-6 overflow-hidden"><div className="absolute -top-16 -right-12 h-48 w-48 rounded-full opacity-40 blur-2xl" style={{ backgroundImage: "var(--orb-1)" }} /><div className="relative"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Connection</div><div className={`mt-3 font-display text-[36px] font-semibold ${V3_TEXT.strong}`}>{health.github_ready ? "Verified" : health.github?.token_configured ? "Unverified" : "Needs token"}</div><p className={`mt-3 text-[13px] leading-relaxed ${V3_TEXT.body}`}>{health.github_ready ? "GitHub accepted the token. Security-feed access is verified for each repository during its scan." : health.github?.token_configured ? "GitHub could not verify the configured token. Check startup evidence before scanning." : "Configure a GitHub token with security-alert read access before scanning."}</p><GitHubPermissionGuidance>{SECURITY_SCOPE_HINT}</GitHubPermissionGuidance></div></aside></div>;
}

export default function App() {
  const auth = useApiKeyAuth({ apiBase: API, storageKey: "vuln-triage_api_key" });
  if (!auth.checked) return <LoadingScreen />;
  if (auth.needsAuth) return <LoginScreen auth={auth} />;
  return <MainProduct auth={auth} />;
}
