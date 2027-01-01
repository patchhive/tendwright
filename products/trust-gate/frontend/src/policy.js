// The rules and report texts of a repository, as the form shows them and as the server saves them.
export const DEFAULT_RULES = {
  repo: "", notes: "", max_files: "12", max_additions: "400", max_deletions: "250",
  blocked_paths: ".github/workflows/, infra/, terraform/, migrations/, schema.sql",
  warn_paths: "auth/, permissions, billing, Dockerfile, docker-compose",
  require_test_for_paths: "src/, app/, lib/, server/, backend/",
  test_paths: "tests/, __tests__/, .test., .spec.",
  suspicious_terms: "TODO, FIXME, skip ci, eval(, exec(, unsafe, curl | sh, rm -rf, password, secret, token",
  blocked_terms: "BEGIN PRIVATE KEY, PRIVATE KEY-----, ghp_, github_pat_, sk-, AKIA",
};
const LISTS = ["blocked_paths", "warn_paths", "require_test_for_paths", "test_paths", "suspicious_terms", "blocked_terms"];
const LIMITS = ["max_files", "max_additions", "max_deletions"];

const split = (value) => String(value || "").split(",").map((item) => item.trim()).filter(Boolean);

export function rulesToForm(rules = {}) {
  const form = { ...DEFAULT_RULES, repo: rules.repo || "", notes: rules.notes || "" };
  for (const key of LISTS) if (rules[key]) form[key] = rules[key].join(", ");
  for (const key of LIMITS) form[key] = String(rules[key] ?? DEFAULT_RULES[key]);
  return form;
}

export function formToRules(form) {
  const rules = { repo: form.repo.trim(), notes: form.notes.trim() };
  for (const key of LISTS) rules[key] = split(form[key]);
  for (const key of LIMITS) rules[key] = Number(form[key]) || Number(DEFAULT_RULES[key]);
  return rules;
}

export const isRepository = (name) => /^[^/\s]+\/[^/\s]+$/.test(String(name || "").trim());
export const sameRepository = (left, right) => String(left || "").trim().toLowerCase() === String(right || "").trim().toLowerCase();
