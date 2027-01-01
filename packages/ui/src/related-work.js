// What other products saved about the same pull request or repository. Only Tendwright can
// know this: a product that runs alone has no neighbors to ask.
import { inRepository } from "./repository-choice.js";

const count = (value, one, many = `${one}s`) => `${Number(value || 0)} ${Number(value || 0) === 1 ? one : many}`;
const said = (words, entry, key) => words[entry[key]] || { label: entry[key] || "Saved", tone: "neutral" };
const found = (value, one, tone = "warn") => ({ label: count(value, one), tone: value ? tone : "good" });

/**
 * Each product's list of saved runs, and how its answer reads in a few words. `pull` marks a
 * product whose runs are about one pull request.
 */
export const NEIGHBORS = [
  { slug: "trust-gate", items: (data) => data.reviews, pull: true, state: (entry) => said({ block: { label: "Blocked", tone: "bad" }, warn: { label: "Needs a look", tone: "warn" }, safe: { label: "Within the rules", tone: "good" } }, entry, "recommendation") },
  { slug: "review-bee", pull: true, state: (entry) => found(entry.open_items, "open item") },
  { slug: "merge-keeper", pull: true, state: (entry) => said({ blocked: { label: "Blocked", tone: "bad" }, hold: { label: "On hold", tone: "warn" }, ready: { label: "Ready", tone: "good" } }, entry, "readiness") },
  {
    slug: "repo-memory", name: "FailGuard", path: "failguard/candidates?status=all", items: (data) => data.candidates, pull: true,
    subject: (entry) => pullOf(entry.source_ref), when: (entry) => entry.last_seen_at || entry.updated_at, address: (entry) => `tab=failguard&candidate=${encodeURIComponent(entry.id)}`,
    state: (entry) => said({ open: { label: "Waits for your review", tone: "warn" }, promoted: { label: "Already a guardrail", tone: "good" }, dismissed: { label: "Dismissed", tone: "neutral" } }, entry, "status"),
  },
  {
    slug: "repo-reaper", path: "pr-tracking", pull: true, items: (data) => data.prs?.map((entry) => ({ ...entry, id: `${entry.run_id}-${entry.pr_number}` })),
    when: (entry) => entry.opened_at, address: (entry) => `run=${encodeURIComponent(entry.run_id)}`,
    state: (entry) => (entry.merged ? { label: "Wrote it, merged", tone: "good" } : entry.state === "closed" ? { label: "Wrote it, closed", tone: "neutral" } : { label: "Wrote it, open", tone: "warn" }),
  },
  { slug: "release-sentry", state: (entry) => said({ hold: { label: "No go", tone: "bad" }, watch: { label: "Wait", tone: "warn" }, ready: { label: "Go", tone: "good" } }, entry, "decision") },
  { slug: "flake-sting", state: (entry) => found(entry.flaky_signals, "flaky signal") },
  { slug: "dep-triage", state: (entry) => ({ label: `${count(entry.update_now, "upgrade")} for today`, tone: entry.update_now ? "warn" : "good" }) },
  { slug: "vuln-triage", state: (entry) => ({ label: `${count(entry.fix_now, "finding")} to fix now`, tone: entry.fix_now ? "bad" : "good" }) },
  { slug: "repo-memory", items: (data) => data.history, state: (entry) => ({ label: count(entry.memories_created, "lesson"), tone: "neutral" }) },
];

/** The saved runs in a neighbor's answer, or null when the answer is not the list it should be. */
export function entriesIn(neighbor, data) {
  const entries = neighbor.items ? neighbor.items(data || {}) : data;
  return Array.isArray(entries) ? entries : null;
}

/** The repository and number in a link to a pull request on GitHub. */
export function pullOf(link) {
  const [, repo, number] = /^https:\/\/github\.com\/([^/]+\/[^/]+)\/pull\/(\d+)/.exec(String(link || "")) || [];
  return repo ? { repo, number: Number(number) } : null;
}

const subjectOf = (neighbor, entry) => (neighbor.subject ? neighbor.subject(entry) : { repo: entry.repo, number: neighbor.pull ? Number(entry.pr_number) || null : null });
const whenOf = (neighbor, entry) => (neighbor.when ? neighbor.when(entry) : entry.created_at);

/**
 * The newest saved answer of each neighbor about each subject. A neighbor whose runs are about
 * pull requests is shown only for the same pull request, never for another one.
 */
export function relatedWork(about, lists, except) {
  const rows = [];
  for (const { repo, number } of about) {
    for (const { entries, neighbor } of lists) {
      if (!repo || neighbor.slug === except || (neighbor.pull && !number)) continue;
      const newest = entries
        .filter((entry) => { const subject = subjectOf(neighbor, entry); return subject && inRepository(subject.repo, repo) && (!neighbor.pull || subject.number === Number(number)); })
        .sort((left, right) => new Date(whenOf(neighbor, right)) - new Date(whenOf(neighbor, left)))[0];
      if (!newest || rows.some((row) => row.neighbor === neighbor && row.id === newest.id)) continue;
      rows.push({ id: newest.id, neighbor, subject: neighbor.pull ? `${repo} #${number}` : repo, when: whenOf(neighbor, newest), address: `/apps/${neighbor.slug}/?${neighbor.address ? neighbor.address(newest) : `run=${encodeURIComponent(newest.id)}`}`, ...neighbor.state(newest) });
    }
  }
  return rows.sort((left, right) => Number(Boolean(right.neighbor.pull)) - Number(Boolean(left.neighbor.pull)));
}
