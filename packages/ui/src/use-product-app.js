import { useEffect, useMemo, useRef, useState } from "react";
import { NO_HISTORY_READ, historyNotice, historyReadFailed, historyWasRead, knownMetric } from "./history-read.js";
import { inRepository, useRepositoryChoice } from "./repository-choice.js";
import { IN_TENDWRIGHT } from "./tendwright.js";
import { useSavedDashboardViews } from "./workspace.jsx";

function parseError(data, fallback) {
  return data?.error || data?.message || fallback;
}

export async function readJson(response) {
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(parseError(data, `Request failed: ${response.status}`));
  return data;
}

function githubStatusLabel(health, prefix = false) {
  if (health.github_ready || health.github?.token_verified) return prefix ? "GitHub verified" : "verified";
  if (health.github?.token_configured) return prefix ? "GitHub unverified" : "verification failed";
  return prefix ? "Token missing" : "token missing";
}

/**
 * Everything a standard product page knows and does: its runs, its form, its lists and
 * its links. The page only has to draw it. With `picksRepository` its lists keep to the
 * repository that someone chose.
 */
export function useProductApp({ apiBase, config, fetcher, picksRepository = false }) {
  const storagePrefix = `${config.productKey}.v3`;
  const dashboardDefaultView = config.dashboard?.defaultView || { sort: "default" };
  const inputRef = useRef(null);
  const lastChoice = useRef("");
  const initialRunId = useRef(typeof window === "undefined" ? "" : new URLSearchParams(window.location.search).get("run") || "");
  const tabs = [{ id: "workspace", label: config.workspaceLabel }, { id: "history", label: "History" }, ...(config.extraTabs || []).map(({ id, label }) => ({ id, label })), { id: "checks", label: "Checks" }, { id: "sources", label: "Sources" }];
  const [activeTab, setActiveTab] = useState(() => {
    const requested = new URLSearchParams(window.location.search).get("tab");
    if (tabs.some((tab) => tab.id === requested)) return requested;
    // A link to one run opens that run, not the page that was open last time.
    return initialRunId.current ? "workspace" : localStorage.getItem(`${storagePrefix}.tab`) || "workspace";
  });
  const [repository, setRepository] = useRepositoryChoice(!picksRepository ? null : IN_TENDWRIGHT ? undefined : `${storagePrefix}.repository`);
  const [form, setForm] = useState(() => ({
    ...config.defaultForm,
    ...(config.requiresRepo === false ? {} : { repo: repository || localStorage.getItem(`${storagePrefix}.repo`) || config.defaultForm.repo || "" }),
  }));
  const [health, setHealth] = useState({});
  const [checks, setChecks] = useState([]);
  const [overview, setOverview] = useState({ counts: {} });
  const [allHistory, setHistory] = useState([]);
  const history = useMemo(() => (repository ? allHistory.filter((entry) => inRepository(entry.repo, repository)) : allHistory), [allHistory, repository]);
  const [historyRead, setHistoryRead] = useState(NO_HISTORY_READ);
  const [result, setResult] = useState(null);
  const [selected, setSelected] = useState(null);
  const [query, setQuery] = useState("");
  const [historyQuery, setHistoryQuery] = useState("");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [running, setRunning] = useState(false);
  const dashboard = useSavedDashboardViews({
    storageKey: `${storagePrefix}.dashboard`,
    defaultView: dashboardDefaultView,
  });
  const historyDashboard = useSavedDashboardViews({
    storageKey: `${storagePrefix}.history-dashboard`,
    defaultView: config.historyDashboard?.defaultView || { sort: "newest" },
  });

  function show(loaded) {
    setResult(loaded);
    setSelected(null);
    setForm((current) => ({ ...current, ...config.formFromResult?.(loaded) }));
    // A link or a new run can be about another repository than the chosen one.
    if (picksRepository && repository && loaded.repo && !inRepository(loaded.repo, repository)) setRepository(loaded.repo);
  }

  async function refresh(loadLatest = false) {
    setLoading(true);
    setError("");
    try {
      const fetchOne = async (path) => {
        const response = await fetcher(`${apiBase}/${path}`);
        return { response, data: await readJson(response) };
      };
      const loads = await Promise.allSettled(["health", "startup/checks", "overview", "history"].map(fetchOne));
      const [nextHealth, nextChecks, nextOverview, nextHistory] = loads.map((settled) => settled.value);
      if (nextHealth) setHealth(nextHealth.data);
      if (nextChecks) setChecks(nextChecks.data.checks || []);
      if (!nextOverview || !nextHistory) setHistoryRead(historyReadFailed);
      const failed = loads.find((settled) => settled.status === "rejected");
      if (failed) throw failed.reason;
      const list = config.historyItems ? config.historyItems(nextHistory.data) : Array.isArray(nextHistory.data) ? nextHistory.data : [];
      setOverview(nextOverview.data);
      setHistory(list);
      setHistoryRead(historyWasRead(nextHistory.response));
      const requestedRunId = initialRunId.current;
      const resultId = requestedRunId || ((loadLatest || !result) ? list.find((entry) => inRepository(entry.repo, repository))?.id : "");
      if (resultId) {
        const loaded = await readJson(await fetcher(`${apiBase}/history/${encodeURIComponent(resultId)}`));
        show(loaded);
        initialRunId.current = "";
      }
    } catch (err) {
      setError(err.message || `${config.name} could not load.`);
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => { refresh(true); }, []);
  useEffect(() => { localStorage.setItem(`${storagePrefix}.tab`, activeTab); }, [activeTab]);
  useEffect(() => {
    const url = new URL(window.location.href);
    if (activeTab === "workspace") url.searchParams.delete("tab");
    else url.searchParams.set("tab", activeTab);
    window.history.replaceState({}, "", url.toString());
  }, [activeTab]);
  useEffect(() => {
    if (config.requiresRepo !== false) localStorage.setItem(`${storagePrefix}.repo`, form.repo || "");
  }, [config.requiresRepo, form.repo, storagePrefix]);
  useEffect(() => {
    if (typeof window === "undefined") return;
    const url = new URL(window.location.href);
    if (result?.id) url.searchParams.set("run", result.id);
    else url.searchParams.delete("run");
    window.history.replaceState({}, "", url.toString());
  }, [result?.id]);

  async function run() {
    const validationError = config.validate?.(form)
      || (config.requiresRepo === false || form.repo?.trim() ? "" : "Enter a repository in owner/name format before running.");
    if (validationError) {
      setError(validationError);
      setActiveTab("sources");
      setTimeout(() => inputRef.current?.focus(), 0);
      return;
    }
    setRunning(true);
    setError("");
    // An old ?run= link must not replace the run being started.
    initialRunId.current = "";
    try {
      const actionPath = typeof config.actionPath === "function" ? config.actionPath(form, health) : config.actionPath;
      const next = await readJson(await fetcher(`${apiBase}${actionPath}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(config.serialize(form, health)) }));
      show(next);
      if (activeTab !== "history") setActiveTab("workspace");
      await refresh(false);
    } catch (err) {
      setError(err.message || `${config.name} could not run.`);
    } finally {
      setRunning(false);
    }
  }

  async function load(id) {
    try {
      const loaded = await readJson(await fetcher(`${apiBase}/history/${encodeURIComponent(id)}`));
      show(loaded);
      setActiveTab("workspace");
    } catch (err) {
      setError(err.message || "Could not load that run.");
    }
  }

  /** Keep to one repository, and open its newest run. An empty name stands for all of them. */
  async function chooseRepository(name) {
    lastChoice.current = name;
    setRepository(name);
    if (!name || inRepository(result?.repo, name)) return;
    const newest = allHistory.find((entry) => inRepository(entry.repo, name));
    setResult(null);
    setSelected(null);
    setError("");
    setForm({ ...config.defaultForm, repo: name });
    if (!newest) return;
    try {
      const loaded = await readJson(await fetcher(`${apiBase}/history/${encodeURIComponent(newest.id)}`));
      if (lastChoice.current === name) show(loaded);
    } catch (err) {
      setError(err.message || "Could not load that run.");
    }
  }

  function enterRepository() {
    setForm({ ...config.defaultForm, repo: "" });
    setActiveTab("sources");
    setTimeout(() => inputRef.current?.focus(), 0);
  }

  const rawItems = config.items(result);
  const items = useMemo(() => rawItems.map(config.mapItem), [rawItems, config]);
  const filtered = useMemo(() => {
    const normalizedQuery = query.trim().toLowerCase();
    const matchesQuery = (item) => !normalizedQuery || `${item.id} ${item.title} ${item.meta} ${item.summary} ${(item.evidence || []).join(" ")}`.toLowerCase().includes(normalizedQuery);
    const next = items.filter((item) => matchesQuery(item) && (!config.dashboard?.filterItem || config.dashboard.filterItem(item, dashboard.view)));
    return config.dashboard?.sortItems ? [...next].sort((left, right) => config.dashboard.sortItems(left, right, dashboard.view.sort)) : next;
  }, [dashboard.view, items, query, config]);
  const dashboardFilters = config.dashboard?.filters?.(items, dashboard.view) || [];
  const filteredHistory = useMemo(() => {
    const normalizedQuery = historyQuery.trim().toLowerCase();
    const matchesQuery = (entry) => !normalizedQuery || `${entry.id} ${entry.repo} ${entry.pr_number} ${entry.pr_title} ${entry.readiness} ${entry.decision} ${entry.branch} ${entry.target_version} ${entry.target_tag} ${entry.summary} ${config.historySearchText?.(entry) || ""}`.toLowerCase().includes(normalizedQuery);
    const next = history.filter((entry) => matchesQuery(entry) && (!config.historyDashboard?.filterEntry || config.historyDashboard.filterEntry(entry, historyDashboard.view)));
    return config.historyDashboard?.sortEntries ? [...next].sort((left, right) => config.historyDashboard.sortEntries(left, right, historyDashboard.view.sort)) : next;
  }, [config, history, historyDashboard.view, historyQuery]);
  const historyFilters = config.historyDashboard?.filters?.(history, historyDashboard.view) || [];
  const metrics = (config.metrics?.(result, overview, health) || []).map((metric) => knownMetric(metric, historyRead));
  const notice = historyNotice(historyRead);
  const hero = config.hero?.(result, overview);
  const status = config.status?.(result, overview);
  const priorityItems = useMemo(() => {
    if (config.priorityItems) return config.priorityItems(items, result).slice(0, 3);
    return [...items]
      .filter((item) => ["hot", "warn"].includes(item.tone))
      .sort((left, right) => Number(right.score || 0) - Number(left.score || 0))
      .slice(0, 3);
  }, [config, items, result]);
  const formFields = typeof config.fields === "function" ? config.fields(health, form) : config.fields;
  const connectionLabel = config.connectionLabel?.(health) || githubStatusLabel(health, true);
  const connectionValue = config.connectionValue?.(health) || githubStatusLabel(health);
  const connectionName = config.connectionName || "GitHub";
  const targetLabel = config.targetLabel?.(result, form, overview)
    || result?.repo
    || form.repo
    || (config.requiresRepo === false ? "discovery scope" : "no repository selected");
  const canRun = config.canRun ? config.canRun(form, health) : config.requiresRepo === false || Boolean(form.repo?.trim());
  const queueTotal = config.queueTotal?.(result, items) ?? items.length;
  const queueTotalLabel = config.queueTotalLabel?.(result, items) || "tracked";
  const hasActiveDashboardFilter = Boolean(query.trim())
    || Object.entries(dashboardDefaultView).some(
      ([key, defaultValue]) => dashboard.view[key] !== defaultValue,
    );
  const hiddenQueueCount = filtered.length === 0 && items.length > 0 && hasActiveDashboardFilter
    ? items.length
    : 0;
  const showAllQueueItems = () => {
    dashboard.resetView();
    setQuery("");
  };
  const open = (item) => setSelected({ ...item, runId: result?.id, runCreatedAt: result?.created_at });

  return {
    activeTab, allHistory, canRun, chooseRepository, checks, connectionLabel, connectionName, connectionValue, dashboard, dashboardFilters, enterRepository, error, filtered,
    filteredHistory, form, formFields, health, hero, hiddenQueueCount, history, historyDashboard, historyFilters, historyQuery, historyRead, inputRef,
    items, load, loading, metrics, notice, overview, priorityItems, query, queueTotal, queueTotalLabel, refresh, repository,
    result, run, running, selected, setActiveTab, setError, setForm, setHistoryQuery, setQuery, setSelected, showAllQueueItems, status, tabs,
    targetLabel, open,
  };
}
