// Where a scan looks: one repository, or a search with limits.
export const DEFAULT_FORM = { target_repo: "", search_query: "", topics: "", languages: "rust, typescript, python", min_stars: "25", max_repos: "8", issues_per_repo: "30", stale_days: "45" };
const LIMITS = [["Minimum stars", "min_stars", 1, 1_000_000], ["Repository limit", "max_repos", 1, 25], ["Issues per repository", "issues_per_repo", 5, 100], ["Stale days", "stale_days", 1, 730]];

export const toList = (value) => String(value || "").split(/[\n,]/).map((entry) => entry.trim()).filter(Boolean);

/** A scan of one repository is saved as a search for "repo:owner/name". */
export function storedTarget(searchQuery = "") {
  const value = String(searchQuery).trim();
  return value.startsWith("repo:") ? value.slice(5).trim() : "";
}

export function toForm(params = {}) {
  const target = storedTarget(params.search_query);
  return {
    target_repo: target,
    search_query: target ? "" : params.search_query || "",
    topics: (params.topics || []).join(", "),
    languages: (params.languages || []).join(", "),
    min_stars: String(params.min_stars ?? 25),
    max_repos: String(params.max_repos ?? 8),
    issues_per_repo: String(params.issues_per_repo ?? 30),
    stale_days: String(params.stale_days ?? 45),
  };
}

export function toParams(form) {
  const target = form.target_repo?.trim() || "";
  return {
    search_query: target ? `repo:${target}` : form.search_query?.trim() || "",
    topics: toList(form.topics),
    languages: toList(form.languages),
    min_stars: Number(form.min_stars),
    max_repos: Number(form.max_repos),
    issues_per_repo: Number(form.issues_per_repo),
    stale_days: Number(form.stale_days),
  };
}

export const hasScope = (form) => Boolean(form.target_repo?.trim() || form.search_query?.trim() || toList(form.topics).length || toList(form.languages).length);

export function scopeProblem(form) {
  if (form.target_repo?.trim() && !/^[^/\s]+\/[^/\s]+$/.test(form.target_repo.trim())) return "Target repository must use owner/repository format.";
  if (!hasScope(form)) return "Provide a target repository or a discovery query, topic, or language before scanning.";
  const wrong = LIMITS.find(([, key, min, max]) => !Number.isInteger(Number(form[key])) || Number(form[key]) < min || Number(form[key]) > max);
  return wrong ? `${wrong[0]} must be a whole number from ${wrong[2]} through ${wrong[3]}.` : "";
}

export function scopeLabel(params, fallback = "discovery scope") {
  if (!params) return fallback;
  const target = storedTarget(params.search_query);
  if (target) return target;
  const parts = [params.search_query, ...(params.topics || []).map((topic) => `#${topic}`), ...(params.languages || [])].filter(Boolean);
  return parts.length ? parts.join(" · ") : "allowlisted repositories";
}

export function targetMode(scan) {
  return scan?.target_selection_mode || (storedTarget(scan?.search_query || scan?.params?.search_query) ? "direct" : "discovery");
}
