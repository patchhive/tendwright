// What a run may look at and spend. A mission and a dry run have the same scope, but a dry run
// has no settings for writing.

export const DEFAULTS = {
  target_mode: "direct",
  target_repo: "",
  search_query: "",
  language: "python",
  labels: "bug",
  min_stars: "50",
  max_repos: "10",
  max_issues: "10",
  min_fixability_score: "60",
  concurrency: "3",
  retry_count: "3",
  cost_budget_usd: "0.50",
};
export const DRY_DEFAULTS = { ...DEFAULTS, target_mode: "discovery", max_repos: "5", concurrency: "1" };

const MODES = [{ value: "direct", label: "Target repo" }, { value: "discovery", label: "Autonomous discovery" }];
const WRITING = ["concurrency", "retry_count"];

export function scopeFields(scope, dry) {
  const direct = scope.target_mode === "direct";
  return [
    { key: "target_mode", label: "Where to look", type: "select", options: MODES },
    direct
      ? { key: "target_repo", label: "Repository", placeholder: "owner/repository", primary: true }
      : { key: "search_query", label: "Search", placeholder: "topic:rust is:public", help: "Empty searches by language and stars. Otherwise your search replaces them." },
    { key: "language", label: "Language" },
    { key: "labels", label: "Issue labels", help: "Separate them with commas." },
    { key: "min_stars", label: "Minimum stars", type: "number", min: 0 },
    { key: "max_repos", label: "Repositories at most", type: "number", min: 1, max: 100 },
    { key: "max_issues", label: "Issues at most", type: "number", min: 1, max: 100 },
    { key: "min_fixability_score", label: "Minimum fixability", type: "number", min: 0, max: 100, help: dry ? "Issues below it are shown as held." : "Only issues with at least this score are worked on." },
    { key: "concurrency", label: "Fixes at the same time", type: "number", min: 1, max: 32 },
    { key: "retry_count", label: "Retries for each fix", type: "number", min: 0, max: 10 },
    { key: "cost_budget_usd", label: "AI budget in USD", type: "number", min: 0, step: "0.01", help: "The server's own limit applies too, whichever is lower." },
  ].filter((field) => !dry || !WRITING.includes(field.key));
}

export function isRepository(name) {
  return /^[^/\s]+\/[^/\s]+$/.test(String(name || "").trim());
}

/** What is wrong with a scope, or nothing. */
export function scopeProblem(scope) {
  return scope.target_mode === "direct" && !isRepository(scope.target_repo)
    ? "Enter a repository as owner/name. RepoReaper does not search GitHub instead."
    : "";
}

function number(value, fallback, min, max = Infinity) {
  const text = String(value ?? "").trim();
  const parsed = Number(text);
  return text && Number.isFinite(parsed) ? Math.min(max, Math.max(min, parsed)) : Number(fallback);
}

/** The request that the server understands. */
export function toRequest(scope, dry = false) {
  const whole = (key, min, max) => Math.round(number(scope[key], DEFAULTS[key], min, max));
  const labels = String(scope.labels || "").split(/[\n,]+/).map((label) => label.trim()).filter(Boolean);
  const request = {
    target_selection_mode: scope.target_mode,
    target_repo: scope.target_mode === "direct" ? scope.target_repo.trim() : "",
    search_query: scope.search_query.trim(),
    language: scope.language.trim() || DEFAULTS.language,
    labels: labels.length ? labels : [DEFAULTS.labels],
    min_stars: whole("min_stars", 0),
    max_repos: whole("max_repos", 1, 100),
    max_issues: whole("max_issues", 1, 100),
    min_fixability_score: whole("min_fixability_score", 0, 100),
    concurrency: whole("concurrency", 1, 32),
    retry_count: whole("retry_count", 0, 10),
    cost_budget_usd: number(scope.cost_budget_usd, 0, 0),
  };
  if (dry) for (const key of WRITING) delete request[key];
  return request;
}

/** The form for a request that was saved, for example with a schedule. */
export function fromRequest(request = {}, mode, defaults = DEFAULTS) {
  const scope = { ...defaults };
  for (const key of Object.keys(scope)) {
    const value = request[key];
    if (value !== undefined && value !== null) scope[key] = Array.isArray(value) ? value.join(", ") : String(value);
  }
  return { ...scope, target_mode: mode || request.target_selection_mode || (scope.target_repo ? "direct" : "discovery") };
}

export function whereLabel(scope) {
  return scope.target_mode === "direct" ? scope.target_repo.trim() || "No repository yet" : "Autonomous discovery";
}

/** What a run may spend: the lower of its own limit and the server's. Zero means no limit. */
export function budgetOf(scope, serverLimit) {
  const limits = [number(scope.cost_budget_usd, 0, 0), number(serverLimit, 0, 0)].filter((limit) => limit > 0);
  return limits.length ? Math.min(...limits) : 0;
}
