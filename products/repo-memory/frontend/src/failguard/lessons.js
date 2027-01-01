// The words and rules of FailGuard: candidates, guardrails, and what came after a match.
import { plural, sameRepository } from "../memory.js";

export const toLines = (value) => String(value || "").split("\n").map((item) => item.trim()).filter(Boolean);
export const EMPTY_GUARD = { guard_path: "", guard_text: "", guard_check: "" };
export const EMPTY_CANDIDATE = { repo: "", source_type: "operator", source_ref: "", title: "", outcome: "", lesson: "", prevention: "", affected_paths: "", evidence: "" };
export const EMPTY_LESSON = { repo: "", title: "", outcome: "", lesson: "", prevention: "", affected_paths: "", evidence: "", disposition: "policy", pinned: true, whole_repo: false, ...EMPTY_GUARD };

/** The guard as the server takes it. Null when no test was filled in. */
export function guardFrom(form) {
  const [path, text, check] = [form.guard_path, form.guard_text, form.guard_check];
  return path.trim() || text.trim() ? { path: path.trim(), text, check: check.trim() } : null;
}
export const guardForm = (guard) => ({ guard_path: guard?.path || "", guard_text: guard?.text || "", guard_check: guard?.check || "" });

/** What the simulation needs to know of a lesson that is not saved yet. */
export const lessonScope = (repo, candidateId, form) => ({ repo, candidate_id: candidateId, affected_paths: toLines(form.affected_paths), disposition: form.disposition, pinned: form.pinned, guard: guardFrom(form) });

/** What the server takes for a lesson. Each list is one item on a line in the form. */
export function lessonBody(form) {
  const { guard_check, guard_path, guard_text, ...rest } = form;
  return { ...rest, affected_paths: toLines(form.affected_paths), evidence: toLines(form.evidence), guard: guardFrom({ guard_check, guard_path, guard_text }) };
}

/** A review starts from the AI's proposal when there is one. A person edits it before it counts. */
export function reviewFrom(candidate) {
  const proposal = candidate.interpretation?.status === "observed" ? candidate.interpretation : {};
  return { title: candidate.title || "", outcome: candidate.outcome || "", lesson: proposal.proposed_lesson || candidate.lesson || "", prevention: proposal.proposed_prevention || candidate.prevention || "", affected_paths: (candidate.affected_paths || []).join("\n"), evidence: (candidate.evidence || []).join("\n"), disposition: "policy", pinned: true, whole_repo: false, ...EMPTY_GUARD };
}

const words = (value) => String(value || "unknown").replaceAll("_", " ");
const ABSENT = { pending: "The AI has not read this yet.", not_configured: "No AI is set up, so there is no proposal.", disabled: "The AI is turned off, so there is no proposal.", admission_limited: "The AI's limit was reached, so there is no proposal yet." };
export function proposalText(interpretation) {
  if (interpretation?.status === "observed") return interpretation.summary;
  if (interpretation?.status === "failed") return `The AI could not read this (${words(interpretation.code)}). ${interpretation.message || ""}`.trim();
  if (interpretation?.status === "not_observed") return ABSENT[interpretation.reason] || `No proposal: ${words(interpretation.reason)}.`;
  return "It is unknown if the AI read this.";
}
export const proposalKind = (interpretation) => (interpretation?.status === "observed" ? words(interpretation.classification).replace("patch hive", "PatchHive") : "");

export const CANDIDATE_STATES = { open: { label: "Waiting for you", tone: "warn" }, promoted: { label: "Promoted", tone: "good" }, dismissed: { label: "Dismissed", tone: "neutral" } };
export const candidateState = (candidate) => CANDIDATE_STATES[candidate.status] || { label: words(candidate.status), tone: "neutral" };

const PRODUCTS = { "trust-gate": "TrustGate", "repo-reaper": "RepoReaper", "merge-keeper": "MergeKeeper", "release-sentry": "ReleaseSentry", "review-bee": "ReviewBee", reviewbee: "ReviewBee", trustgate: "TrustGate" };
export const productName = (consumer) => PRODUCTS[consumer] || words(consumer).replaceAll("-", " ");
const SOURCES = { operator: "A person", "trustgate-block": "TrustGate blocked it", "trustgate-warn": "TrustGate warned about it", "repo-reaper-rejection": "RepoReaper threw it out", "reviewbee-thread": "A ReviewBee thread", "reverted-pr": "A reverted pull request" };
/** An earlier form wrote TrustGate with a hyphen. Both spellings are one source. */
export const sourceOf = (candidate) => String(candidate.source_type || "").replace(/^trust-gate/, "trustgate");
export const sourceLabel = (source) => SOURCES[source.replace(/^trust-gate/, "trustgate")] || words(source).replaceAll("-", " ");
/** On its own, RepoMemory names only products that have really reported something. */
export const sourceChoices = (suite, candidates) => Object.keys(SOURCES).filter((source) => suite || ["operator", "reverted-pr"].includes(source) || candidates.some((candidate) => sourceOf(candidate) === source)).map((source) => ({ value: source, label: SOURCES[source] }));
export const consumersOf = (guardrail, matches, suite) => [...new Set((guardrail.suggestions || []).map((item) => item.consumer))].filter((consumer) => suite || matches.some((match) => match.consumer === consumer));

const STARTS = { "trustgate-block": 86, "trustgate-warn": 78, "repo-reaper-rejection": 82, "reverted-pr": 88, "reviewbee-thread": 74 };
/** A report gets a fixed weight for its kind, unless whoever sent it gave one. */
export function weightNote(candidate) {
  const value = Math.round(candidate.confidence || 0);
  const usual = (STARTS[sourceOf(candidate)] || 70) === value;
  return `${usual ? `Every report of this kind starts with a weight of ${value} of 100.` : `This report has a weight of ${value} of 100, given by whoever sent it or kept from an earlier report.`} It only puts the list in order. Nobody has measured it.`;
}

const OLD_COUNTS = Date.parse("2026-12-31T00:00:00Z");
/** Reports of the same problem together, the newest first. */
export function failures(candidates) {
  const groups = new Map();
  for (const candidate of candidates) {
    const key = `${String(candidate.repo).toLowerCase()}|${candidate.correlation_key || candidate.id}`;
    groups.set(key, [...(groups.get(key) || []), candidate]);
  }
  return [...groups].map(([key, list]) => {
    const newest = [...list].sort((left, right) => new Date(right.updated_at) - new Date(left.updated_at))[0];
    const first = Math.min(...list.map((item) => Date.parse(item.created_at)));
    return {
      key, candidate: newest, first,
      last: Math.max(...list.map((item) => Date.parse(item.last_seen_at || item.updated_at))),
      count: list.reduce((sum, item) => sum + (item.occurrence_count || 1), 0),
      uncertain: first < OLD_COUNTS,
      returned: list.some((item) => item.recurrence_of),
    };
  }).sort((left, right) => right.last - left.last);
}

export const STATES = {
  matched: { label: "No result yet", tone: "neutral" },
  compliant: { label: "Already followed it", tone: "good" },
  corrected: { label: "Fixed", tone: "good" },
  intervention: { label: "Needs a fix", tone: "warn" },
  overridden: { label: "Let through anyway", tone: "bad" },
  abandoned: { label: "Dropped", tone: "neutral" },
  false_positive: { label: "Lesson did not belong", tone: "bad" },
  missed: { label: "Missed by the lesson", tone: "bad" },
};
export const DECISIONS = Object.keys(STATES).filter((state) => state !== "missed").map((state) => ({ value: state, label: STATES[state].label }));
export const DECIDED_BY = { person: "decided by a person", recheck: "from a later commit", pull_request: "from the pull request", report: "from a reported failure", check: "from the lesson's test" };
export const CHANGE_RESULTS = { merged: "Merged", closed_unmerged: "Closed without merging" };

/** Changes a lesson matched. Misses are counted apart, because there was no match. */
export const matchedChanges = (counts = {}) => Object.entries(counts || {}).reduce((total, [state, count]) => (state === "missed" ? total : total + count), 0);
export const knownResults = (counts = {}) => matchedChanges(counts) - (counts?.matched || 0);
export function outcomeSummary(counts) {
  const matched = matchedChanges(counts);
  const known = knownResults(counts);
  if (!matched) return "No matched changes recorded yet.";
  return `${plural(matched, "change")} matched. ${known ? `${known} ${known === 1 ? "has" : "have"} a known result.` : "None has a known result yet."}`;
}

const VERDICTS = { safe: "within the rules", warn: "warned", block: "blocked" };
const verdict = (value) => VERDICTS[value] || value;
export function changeEffect(change) {
  if (!change.after) return `Was ${verdict(change.before)}, unclear now`;
  return change.before === change.after ? `Already ${verdict(change.before)}` : `Was ${verdict(change.before)}, would be ${verdict(change.after)}`;
}
/** What the simulation says about the failure that the lesson came from. */
export function ownFailure(result) {
  if (result.guarded && result.reported && !result.reported_caught) return "The failure it came from is among them. Only running the test can tell if it would have been caught.";
  if (!result.reported) return "The change this failure came from is not among them.";
  if (result.reported_caught === result.reported) return "It would have caught the failure it came from.";
  return result.reported_caught ? `It would have caught this failure ${result.reported_caught} of ${result.reported} times.` : "It would not have caught the failure it came from. Check its files.";
}
export function guardNote(result) {
  const kept = result.guard_kept ? `${plural(result.guard_kept, "change")} touched its files and kept the test, so the lesson lets ${result.guard_kept === 1 ? "it" : "them"} through.` : "";
  const unsure = result.unsure ? `${plural(result.unsure, "change")} touched the test's file, and the saved diff does not show if the test changed. The file itself is read on a pull request.` : "";
  return [kept, unsure].filter(Boolean).join(" ");
}
export function notReplayed(result, suite) {
  if (result.status === "trust_gate_not_connected") return `${suite ? "TrustGate is" : "Saved reviews of earlier changes are"} not connected, so there is nothing to try this lesson on. The setting PATCHHIVE_TRUST_GATE_URL connects ${suite ? "it" : "them"}.`;
  if (result.status === "nothing_to_replay") return `There are no ${result.unreadable ? "readable " : ""}reviews of this repository yet. That does not mean that the lesson has no effect.`;
  return result.message || "The simulation could not run.";
}

/** Promoted and dismissed candidates by week. This is work done, not a sign that lessons help. */
export function reviewWeeks(candidates, weeks = 8) {
  const start = (time) => { const date = new Date(time); date.setHours(0, 0, 0, 0); date.setDate(date.getDate() - ((date.getDay() + 6) % 7)); return date.getTime(); };
  const found = new Map();
  for (const candidate of candidates) {
    if (!["promoted", "dismissed"].includes(candidate.status)) continue;
    const week = start(candidate.updated_at);
    const entry = found.get(week) || { week, promoted: 0, dismissed: 0 };
    entry[candidate.status] += 1;
    found.set(week, entry);
  }
  return [...found.values()].sort((left, right) => right.week - left.week).slice(0, weeks);
}

export const ofRepository = (items, repository) => (repository ? items.filter((item) => sameRepository(item.repo, repository)) : items);
