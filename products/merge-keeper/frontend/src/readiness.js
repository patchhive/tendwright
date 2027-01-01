// What MergeKeeper's board and gates show, worked out from what the server saved.

export const DECISIONS = [
  { id: "blocked", label: "Blocked", tone: "bad", empty: "Nothing is blocked." },
  { id: "hold", label: "Hold", tone: "warn", empty: "Nothing is on hold." },
  { id: "ready", label: "Ready", tone: "good", empty: "Nothing is ready yet." },
];

export function decisionOf(entry) {
  return DECISIONS.find((decision) => decision.id === entry?.readiness) || { id: "unknown", label: "Unknown", tone: "neutral" };
}

/** The latest check of each pull request, newest first. GitHub ignores letter case in names. */
export function latestChecks(history) {
  const latest = new Map();
  for (const entry of history) {
    const key = `${String(entry.repo).toLowerCase()}#${entry.pr_number}`;
    const known = latest.get(key);
    if (!known || new Date(entry.created_at) > new Date(known.created_at)) latest.set(key, entry);
  }
  return [...latest.values()].sort((left, right) => new Date(right.created_at) - new Date(left.created_at));
}

const GATES = [
  { id: "approvals", label: "Approvals", keys: ["changes-requested", "no-approval"] },
  { id: "checks", label: "Checks", keys: ["checks-failing", "checks-pending", "checks-unknown", "no-checks"] },
  { id: "threads", label: "Threads", keys: ["open-review-threads", "open-threads", "review-bee-pressure", "review-bee-follow-up"] },
  { id: "merge", label: "Mergeable", keys: ["pr-closed", "already-merged", "draft-pr", "merge-conflict", "merge-state-uncertain", "merge-rules-unreadable", "merge-policy-hold"] },
  { id: "risk", label: "Risk", keys: null },
];

/** A measured number, or null when this check did not save it. */
function count(metrics, name) {
  return Number.isFinite(metrics?.[name]) ? metrics[name] : null;
}

function say(number, one, many = `${one}s`) {
  return number === null ? `Unknown ${many}` : `${number} ${number === 1 ? one : many}`;
}

/**
 * The five gates in order. A gate is closed by a blocker and waits because of a warning, so
 * it always agrees with the decision. Findings that no other gate knows belong to risk.
 */
export function gatesOf(result) {
  const { metrics } = result;
  const signals = [
    ...(result.blockers || []).map((signal) => ({ ...signal, state: "closed" })),
    ...(result.warnings || []).map((signal) => ({ ...signal, state: "waiting" })),
  ];
  const known = new Set(GATES.flatMap((gate) => gate.keys || []));
  const facts = {
    // Without a required approval nothing was passed here, so this gate is neither open nor shut.
    approvals: metrics?.unreviewed ? "Nobody has reviewed this" : say(count(metrics, "approvals"), "approval"),
    checks: `${count(metrics, "successful_checks") ?? "Unknown"} passed`,
    threads: `${count(metrics, "open_review_threads") ?? "Unknown"} open`,
    merge: { yes: "No conflict", no: "Conflict" }[result.mergeable] || "Not known yet",
    risk: say(count(metrics, "changed_files"), "file changed", "files changed"),
  };
  return GATES.map((gate) => {
    const mine = signals.filter((signal) => (gate.keys ? gate.keys.includes(signal.key) : !known.has(signal.key)));
    const passed = gate.id === "approvals" && result.approval_required === false && !metrics?.approvals ? "off" : "open";
    const state = mine.some((signal) => signal.state === "closed") ? "closed" : mine.length ? "waiting" : passed;
    return { ...gate, state, reason: mine[0]?.label || facts[gate.id], more: Math.max(0, mine.length - 1) };
  });
}
