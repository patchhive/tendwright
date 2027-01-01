import { useEffect } from "react";
import { Moon, Sun } from "lucide-react";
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
        <div className={`surface-dim mx-auto max-w-[1440px] px-5 py-4 grid gap-1 sm:grid-cols-3 sm:gap-4 text-[13px] ${V3_TEXT.mute}`}>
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

export { NO_HISTORY_READ, countLabel, historyNotice, historyReadFailed, historyUnknown, historyWasRead } from "./history-read.js";
export { AppFrame } from "./app-frame.jsx";
export { ListControls, RepositoryPicker, SearchField } from "./list-controls.jsx";
export { inRepository, useRepositoryChoice } from "./repository-choice.js";
export { suiteProduct } from "./suite-products.js";
export { StatusDot } from "./sidebar.jsx";
export { CopyButton, Dialog, EmptyNote, Facts, Hero, PageFooter, Panel, PanelHead, PanelTabs, Row, State, StatTiles } from "./page-parts.jsx";
export { FindingsPanel, MoreList, OutsideLink, ProductPage, StartupPanel, age, plainText, toneOf, useFailedRuns } from "./product-page.jsx";
export { RunField } from "./form-fields.jsx";
export { ProductIcon } from "./honeycomb.jsx";
export { SchedulePanel } from "./schedules.jsx";
export { PresetPanel, RepositoryListPanel, ServiceTokenPanel } from "./control-panels.jsx";
export { useSavedRuns } from "./saved-runs.js";
export { RelatedWork } from "./related-work.jsx";
export { pullOf } from "./related-work.js";
export { GitHubPanel, NotesPanel, ReportPanel, SavedDataPanel, TokenHelp, WarningsPanel, choices, saveFile } from "./product-parts.jsx";
export { ProductLoginScreen } from "./login-screen.jsx";
export { readJson } from "./use-product-app.js";
export { CopyMarkdownButton, GitHubPermissionGuidance, StartupCheckList, useSavedDashboardViews } from "./workspace.jsx";
