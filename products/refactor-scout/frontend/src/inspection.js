// What a saved scan looks at: one place, or a search on GitHub with limits.
export const DEFAULT_SETTINGS = { mode: "direct", repo_path: "", max_files: "250", query: "", topics: "", languages: "rust, typescript, python", min_stars: "25", cooldown_days: "30" };
const toList = (value) => String(value || "").split(/[\n,]+/).map((part) => part.trim()).filter(Boolean);
const whole = (value, min, max) => Number.isInteger(Number(value)) && Number(value) >= min && Number(value) <= max;

/** A preset keeps its settings in `params` and a schedule in `payload`. */
export function toSettings({ params, payload, target_selection_mode: mode }) {
  const saved = params || payload || {};
  const { cooldown_days, languages = [], min_stars, query = "", topics = [] } = saved.discovery || {};
  return { mode: mode || "direct", repo_path: saved.repo_path || "", max_files: String(saved.max_files || 250), query, topics: topics.join(", "), languages: languages.join(", "), min_stars: String(min_stars || 25), cooldown_days: String(cooldown_days || 30) };
}

export function toPayload(settings) {
  return {
    repo_path: settings.mode === "direct" ? settings.repo_path.trim() : "",
    max_files: Number(settings.max_files),
    discovery: { query: settings.query.trim(), topics: toList(settings.topics), languages: toList(settings.languages), min_stars: Number(settings.min_stars), cooldown_days: Number(settings.cooldown_days) },
  };
}

export function settingsProblem(settings) {
  if (!whole(settings.max_files, 25, 1500)) return "The most files must be a whole number from 25 to 1500.";
  if (settings.mode === "direct") return settings.repo_path.trim() ? "" : "Name a repository or a folder.";
  if (!settings.query.trim() && !toList(settings.topics).length && !toList(settings.languages).length) return "Name a search, a topic or a language.";
  if (!whole(settings.min_stars, 1, 10_000_000)) return "The fewest stars must be a whole number of at least 1.";
  return whole(settings.cooldown_days, 1, 365) ? "" : "The days of rest must be a whole number from 1 to 365.";
}

export function describe(settings) {
  if (settings.mode === "direct") return settings.repo_path.trim();
  return ["Search", settings.query.trim(), ...toList(settings.topics).map((topic) => `#${topic}`), ...toList(settings.languages)].filter(Boolean).join(", ");
}
