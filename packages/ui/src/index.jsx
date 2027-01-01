import { useEffect } from "react";
import { Github, LogOut, Moon, Radio, Sun } from "lucide-react";
import { usePatchHiveTheme } from "./theme.jsx";
import { AppFrame } from "./app-frame.jsx";
import { IN_TENDWRIGHT } from "./tendwright.js";
import { V3_TEXT } from "./tokens.js";

export { PATCHHIVE_THEME_BOOTSTRAP, PATCHHIVE_THEME_KEY, usePatchHiveTheme } from "./theme.jsx";
export { V3_TEXT } from "./tokens.js";
// Compatibility exports for the remaining shared-package consumers. New
// product surfaces should use the canonical specialist primitives below.
export * from "./legacy-theme.js";
export * from "./legacy-primitives.jsx";
export { default as AgentCard } from "./legacy-components/AgentCard.jsx";
export { default as DiffViewer } from "./legacy-components/DiffViewer.jsx";
export { default as IssueRow } from "./legacy-components/IssueRow.jsx";
export { default as LoginPage } from "./legacy-components/LoginPage.jsx";
export { default as PanelErrorBoundary } from "./legacy-components/PanelErrorBoundary.jsx";

const PRODUCT_BRANDS = {
  "repo-reaper": { name: "RepoReaper", subtitle: "patch execution cell" },
  "signal-hive": { name: "SignalHive", subtitle: "reconnaissance cell" },
  "review-bee": { name: "ReviewBee", subtitle: "review resolution cell" },
  "trust-gate": { name: "TrustGate", subtitle: "trust guard cell" },
  "repo-memory": { name: "RepoMemory", subtitle: "memory comb" },
  "merge-keeper": { name: "MergeKeeper", subtitle: "merge readiness" },
  "flake-sting": { name: "FlakeSting", subtitle: "CI sting detector" },
  "dep-triage": { name: "DepTriage", subtitle: "dependency comb" },
  "vuln-triage": { name: "VulnTriage", subtitle: "security comb" },
  "refactor-scout": { name: "RefactorScout", subtitle: "cleanup scout cell" },
  "release-sentry": { name: "ReleaseSentry", subtitle: "release watch cell" },
  "hive-core": { name: "HiveCore", subtitle: "control center" },
};

export function ThemeToggle({ className = "" }) {
  const { dark, toggleTheme } = usePatchHiveTheme();
  return (
    <button
      type="button"
      onClick={toggleTheme}
      aria-label={dark ? "Switch to light mode" : "Switch to dark mode"}
      aria-pressed={dark}
      className={`surface-inset h-9 w-9 rounded-full grid place-items-center hover:brightness-110 theme-transition ${className}`}
    >
      {dark
        ? <Sun size={14} className={V3_TEXT.body} />
        : <Moon size={14} className={V3_TEXT.body} />}
    </button>
  );
}

export function ProductShell({ children, productKey }) {
  const brand = PRODUCT_BRANDS[productKey] || { name: productKey, subtitle: "maintenance cell" };
  useEffect(() => {
    const root = document.documentElement;
    const previous = root.dataset.product;
    root.dataset.product = productKey;
    return () => {
      if (previous) root.dataset.product = previous;
      else delete root.dataset.product;
    };
  }, [productKey]);

  const page = (
    <main
      className="theme-transition min-h-screen overflow-x-clip"
      style={{ background: "var(--page-bg)", color: "var(--text-body)" }}
    >
      <div>{children}</div>
      <footer className="px-6 pb-8">
        <div className={`surface-dim mx-auto max-w-[1440px] px-5 py-4 grid gap-1 sm:grid-cols-3 sm:gap-4 text-[11px] ${V3_TEXT.mute}`}>
          <span className={`font-semibold ${V3_TEXT.strong}`}>{brand.name} by PatchHive</span>
          <span className="sm:text-center">{brand.subtitle}</span>
          <span className="sm:text-right">Autonomous maintenance suite</span>
        </div>
      </footer>
    </main>
  );
  // In Tendwright every page has the sidebar, also one that keeps its own tabs for now.
  return IN_TENDWRIGHT ? <AppFrame name={brand.name} productKey={productKey}>{page}</AppFrame> : page;
}

export function ProductHeader({
  activeTab,
  githubLabel = "patchhive",
  icon: Icon,
  onRun,
  onSignOut,
  onTabChange,
  productName,
  runDisabled = false,
  runLabel = "Run scan",
  subtitle,
  tabs = [],
}) {
  // Beside Tendwright's sidebar there is less room, and that has the theme and sign-out buttons.
  const crowded = IN_TENDWRIGHT && tabs.length > 5;
  const signOut = IN_TENDWRIGHT ? undefined : onSignOut;
  return (
    <header className="px-3 sm:px-6 pt-3 sm:pt-6">
      <div className="surface mx-auto max-w-[1440px] px-3 sm:px-5 min-h-16 flex items-center justify-between gap-2 overflow-hidden">
        <div className="flex shrink-0 items-center gap-3">
          <div className="accent-badge h-10 w-10 rounded-xl grid place-items-center">
            {Icon ? <Icon size={18} /> : null}
          </div>
          <div className="hidden leading-tight sm:block">
            <div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>PatchHive · {productName}</div>
            <div className={`font-display text-[16px] font-semibold tracking-tight ${V3_TEXT.strong}`}>
              {productName} <span className={`${V3_TEXT.dim} hidden font-normal 2xl:inline`}>— {subtitle}</span>
            </div>
          </div>
        </div>
        <nav className={`surface-inset hidden min-w-0 items-center gap-1 rounded-full p-1 ${crowded ? "2xl:flex" : "xl:flex"}`} aria-label={`${productName} sections`}>
          {tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => onTabChange?.(tab.id)}
              className={`h-8 shrink-0 whitespace-nowrap rounded-full px-3 text-[12px] transition ${activeTab === tab.id ? `bg-white shadow ${V3_TEXT.strong} dark:bg-white/15` : `${V3_TEXT.mute} hover:opacity-100`}`}
            >
              {tab.label}
            </button>
          ))}
        </nav>
        <div className="flex shrink-0 items-center gap-2">
          {IN_TENDWRIGHT ? null : <ThemeToggle />}
          <div className={`surface-inset h-9 px-3 rounded-full text-[12px] ${V3_TEXT.body} hidden sm:flex items-center gap-2`}>
            <Github size={13} /> <span className="hidden sm:inline">{githubLabel}</span>
          </div>
          <button
            type="button"
            onClick={onRun}
            disabled={runDisabled}
            className="accent-button h-9 px-3 sm:px-4 rounded-full text-[12px] font-semibold disabled:opacity-50 flex items-center gap-2 whitespace-nowrap"
          >
            <Radio size={13} /> {runLabel}
          </button>
          {signOut ? (
            <button
              type="button"
              onClick={signOut}
              aria-label={`Sign out of ${productName}`}
              className={`surface-inset hidden h-9 w-9 rounded-full place-items-center hover:brightness-110 sm:grid ${V3_TEXT.mute}`}
            >
              <LogOut size={13} />
            </button>
          ) : null}
        </div>
      </div>
      <nav className={`surface-inset mx-auto mt-2 flex max-w-[1440px] flex-wrap items-center justify-center gap-1 rounded-2xl p-1 ${crowded ? "2xl:hidden" : "xl:hidden"}`} aria-label={`${productName} compact sections`}>
        {tabs.map((tab) => (
          <button
            key={tab.id}
            type="button"
            onClick={() => onTabChange?.(tab.id)}
            className={`h-8 shrink-0 whitespace-nowrap rounded-full px-3 text-[12px] transition ${activeTab === tab.id ? `bg-white shadow ${V3_TEXT.strong} dark:bg-white/15` : `${V3_TEXT.mute} hover:opacity-100`}`}
          >
            {tab.label}
          </button>
        ))}
        {signOut ? (
          <button type="button" onClick={signOut} className={`h-8 shrink-0 rounded-full px-4 text-[12px] ${V3_TEXT.mute}`}>
            Sign out
          </button>
        ) : null}
      </nav>
    </header>
  );
}

export function Surface({ as: Component = "div", className = "", children, ...props }) {
  return <Component className={`surface ${className}`} {...props}>{children}</Component>;
}

export function MetricCard({ label, value, footerLeft, footerRight, icon: Icon }) {
  return (
    <div className="surface p-5 overflow-hidden">
      <div className="relative">
        <div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>{label}</div>
        <div className={`mt-3 font-display text-[46px] font-semibold tabular-nums ${V3_TEXT.strong} leading-none`}>
          {String(value ?? 0)}
        </div>
        <div className={`mt-4 flex flex-col items-start gap-1 text-[11px] sm:flex-row sm:items-center sm:justify-between ${V3_TEXT.mute}`}>
          <span className="flex items-center gap-1">{Icon ? <Icon size={11} /> : null}{footerLeft}</span>
          <span>{footerRight}</span>
        </div>
      </div>
    </div>
  );
}

export { NO_HISTORY_READ, historyNotice, historyReadFailed, historyUnknown, historyWasRead } from "./history-read.js";
export { AppFrame } from "./app-frame.jsx";
export { ListControls, RepositoryPicker, SearchField } from "./list-controls.jsx";
export { inRepository, useRepositoryChoice } from "./repository-choice.js";
export { suiteProduct } from "./suite-products.js";
export { StatusDot } from "./sidebar.jsx";
export { CopyButton, Dialog, EmptyNote, Facts, Hero, Panel, PanelHead, PanelTabs, Row, State, StatTiles } from "./page-parts.jsx";
export { FindingsPanel, MoreList, OutsideLink, ProductPage, StartupPanel, age, plainText, toneOf, useFailedRuns } from "./product-page.jsx";
export { RunField } from "./form-fields.jsx";
export { ProductIcon } from "./honeycomb.jsx";
export { SchedulePanel } from "./schedules.jsx";
export { PresetPanel, RepositoryListPanel, ServiceTokenPanel } from "./control-panels.jsx";
export { useSavedRuns } from "./saved-runs.js";
export { RelatedWork } from "./related-work.jsx";
export { pullOf } from "./related-work.js";
export { GitHubPanel, NotesPanel, ReportPanel, SavedDataPanel, TokenHelp, WarningsPanel, choices, saveFile } from "./product-parts.jsx";
export { countLabel, IntegratedProductApp, PriorityHighlights, ProductLoginScreen, readJson } from "./integrated-product.jsx";
export { ActivityTimeline, CopyMarkdownButton, DashboardControls, describeScheduleExecution, GitHubPermissionGuidance, GuidanceNotice, HistoryDashboard, ProductScheduleManager, ProgressiveList, ScanWarnings, StartupCheckList, useSavedDashboardViews } from "./workspace.jsx";
export {
  ControlButton,
  ControlField,
  ControlPanelTitle,
  ControlSelectField,
  ProductControlSection,
  ProductControlsLayout,
  ProductControlsPair,
  ProductControlsSafetyBoundary,
  ProductTargetScopeSection,
} from "./control-surface.jsx";
