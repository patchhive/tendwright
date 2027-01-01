// RepoReaper's own words for what the server reports, so that no page shows a raw code.

const STATUSES = {
  assigned: ["In progress", "run"],
  blocked: ["Blocked", "bad"],
  busy: ["Another run was going on", "warn"],
  cancelled: ["Stopped", "warn"],
  closed: ["Closed", "bad"],
  crashed: ["Interrupted", "bad"],
  done: ["Complete", "good"],
  eligible: ["Ready", "good"],
  error: ["Error", "bad"],
  failed: ["Failed", "bad"],
  fixed: ["Fixed", "good"],
  held: ["Held", "warn"],
  idle: ["Idle", "neutral"],
  interrupted: ["Interrupted", "bad"],
  merged: ["Merged", "good"],
  no_candidates: ["No matching issues", "neutral"],
  open: ["Open", "run"],
  partial: ["Partly done", "warn"],
  queued: ["Queued", "neutral"],
  refused: ["Did not start", "warn"],
  rejected: ["Rejected", "bad"],
  running: ["Running", "run"],
  skipped: ["Skipped", "warn"],
  stale: ["Issue is closed", "warn"],
  uncertain: ["Waiting for GitHub", "warn"],
  working: ["Working", "run"],
};

const PHASES = {
  analysis: "Writing the Scout report",
  apply: "Applying the patch",
  cleanup: "Finishing",
  discover: "Finding issues",
  fix: "Building fixes",
  idle: "Ready",
  patch: "Building fixes",
  policy: "Checking the rules",
  scan: "Finding issues",
  scoring: "Scoring issues",
  smith: "Reviewing the patch",
  starting: "Starting",
  stop: "Stopping",
  submit: "Opening a pull request",
  triage: "Choosing issues",
  validate: "Testing the patch",
};

const REASONS = {
  blocked: "Blocked by policy.",
  cancelled: "The run was stopped before this was finished.",
  duplicate: "A branch or a pull request for this issue already exists.",
  existing_pr: "A pull request for this issue already exists.",
  issue_closed: "The issue was closed before the pull request could open.",
  linked_pr_check_failed: "GitHub did not say whether a pull request already exists.",
  no_changes: "The patch changed no files.",
  no_patch: "No patch was written.",
  patch_error: "The patch could not be written.",
  policy: "Blocked by the repository's policy.",
  pr_budget_denied: "No pull request was left in the budget.",
  pr_budget_unavailable: "The pull request budget could not be read.",
  pr_limit_reached: "This owner already has as many open pull requests as allowed.",
  repository_policy_blocked: "The repository lists do not allow it.",
  smith_patch_error: "The Smith's corrected patch could not be applied.",
  smith_rejected: "The Smith rejected the patch.",
  smith_review_failed: "The Smith could not review the patch.",
  suite_policy_blocked: "Blocked by the suite's policy.",
  suite_policy_unavailable: "The suite's policy could not be read.",
  trust_gate_blocked: "The release review blocked the patch.",
  review_unavailable: "No patch was written, because the release review could not run.",
  trust_gate_unavailable: "The release review could not run.",
  watch_mode_disabled: "Watch mode is off.",
};

function inWords(value) {
  const words = String(value).replace(/[_-]+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function statusLabel(status) {
  const value = String(status || "unknown").toLowerCase();
  return STATUSES[value]?.[0] || inWords(value);
}

export function statusTone(status) {
  return STATUSES[String(status || "").toLowerCase()]?.[1] || "neutral";
}

export function phaseLabel(phase) {
  const value = String(phase || "idle").toLowerCase();
  return PHASES[value] || STATUSES[value]?.[0] || inWords(value);
}

/** Why an issue was left alone. What is not a code is already a sentence. */
export function reasonLabel(reason) {
  const value = String(reason || "").trim();
  if (!value || /\s/.test(value)) return value;
  const confidence = value.match(/^confidence_(\d+)$/)?.[1];
  if (confidence) return `The Smith was ${confidence}% confident, which is below the minimum.`;
  return REASONS[value.toLowerCase()] || `${inWords(value)}.`;
}

/** Why a run ended as it did: one line for each issue, or one for all. */
export function reasonLines(reason) {
  return String(reason || "").split("\n").map((line) => {
    const [, issue, code, rest] = line.match(/^(\S+ #\d+): ([a-z_0-9]+)\.? ?(.*)$/) || [];
    return issue ? [`${issue}: ${reasonLabel(code)}`, rest].filter(Boolean).join(" ") : reasonLabel(line);
  }).filter(Boolean);
}

/** An attempt is saved as skipped, also when the reason was a stop or the review. */
export function attemptStatus({ skip_reason: reason, status }) {
  if (status === "running") return "assigned";
  return status === "skipped" ? { cancelled: "cancelled", smith_rejected: "rejected" }[reason] || status : status;
}

export const ROLES = [
  { id: "scout", name: "Scout", job: "Find issues", about: "Finds open issues and scores how likely each one is to be fixed well." },
  { id: "judge", name: "Judge", job: "Select files", about: "Picks the files that matter for the issue, so the patch stays small." },
  { id: "reaper", name: "Reaper", job: "Write the patch", about: "Writes the fix within the files the Judge picked." },
  { id: "smith", name: "Smith", job: "Review", about: "Reviews the patch, corrects it, or rejects it." },
  { id: "gatekeeper", name: "Gatekeeper", job: "Validate", about: "Runs the tests and the release review. Nothing is published without it." },
];

export function roleName(role) {
  return ROLES.find((known) => known.id === role)?.name || inWords(role || "unknown");
}

export function money(value) {
  return Number.isFinite(Number(value)) && value !== null ? `$${Number(value).toFixed(4)}` : "Unknown";
}

export function when(value) {
  const date = new Date(value || NaN);
  return Number.isNaN(date.getTime()) ? "never" : date.toLocaleString();
}

export const plural = (count, one, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;
