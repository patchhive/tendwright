import { MessageSquareText } from "lucide-react";
import { choices, countLabel } from "@patchhivehq/ui";
import { headline } from "./desk.js";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { Workspace } from "./workspace.jsx";

const value = (input) => (input === null || input === undefined || input === "" ? "Unknown" : String(input));
const TONES = { attention: "hot", open: "hot", "follow-up": "warn", mixed: "warn", quiet: "warn", clear: "ok", resolved: "ok" };
const statusTone = (status) => TONES[status] || "neutral";
const statusRank = (status) => ({ open: 3, mixed: 2 })[status] || 1;
const evidenceText = (entry) => [entry.author_login ? `@${entry.author_login}` : "reviewer", entry.path, entry.excerpt, entry.resolved ? "resolved" : "open", entry.outdated ? "outdated" : ""].filter(Boolean).join(" · ");

export const config = {
  productKey: "review-bee",
  name: "ReviewBee",
  subtitle: "review resolution",
  icon: MessageSquareText,
  workspaceLabel: "Review desk",
  queueLabel: "Review checklist",
  description: "Reads the review threads of a pull request, drops the noise, and turns what is left into one checklist.",
  runLabel: "Review PR",
  runningLabel: "Reading reviews…",
  actionPath: "/review/github/pr",
  formTitle: "Choose a pull request",
  sourceHelp: "ReviewBee needs a GitHub token that can read pull requests. Here, publishing stays off unless you turn it on for a run. Webhook runs publish without asking.",
  searchPlaceholder: "Search checklist, path, reviewer, evidence…",
  emptyLabel: "No reviewer is waiting for a change.",
  defaultForm: { repo: "", pr_number: "", publish_comment: false },
  fields: [
    { key: "repo", label: "Repository", placeholder: "owner/repository", primary: true },
    { key: "pr_number", label: "Pull request number", placeholder: "123", type: "number", min: 1 },
    { key: "publish_comment", label: "Publish checklist comment", type: "checkbox" },
  ],
  validate: (form) => {
    if (!/^[^/\s]+\/[^/\s]+$/.test(form.repo?.trim() || "")) return "Enter a repository in owner/name format before reviewing.";
    if (!Number.isInteger(Number(form.pr_number)) || Number(form.pr_number) <= 0) return "Enter a pull request number greater than zero.";
    return "";
  },
  serialize: (form) => ({ repo: form.repo.trim(), pr_number: Number(form.pr_number), publish_comment: Boolean(form.publish_comment) }),
  formFromResult: (result) => ({ repo: result.repo || "", pr_number: result.pr_number ? String(result.pr_number) : "" }),
  items: (result) => result?.checklist || [],
  mapItem: (item) => ({
    id: item.key || item.title,
    title: item.title || "Review follow-up",
    meta: [item.category, item.path_hints?.join(", ")].filter(Boolean).join(" · "),
    summary: item.summary || item.prompt_hint,
    evidence: (item.evidence || []).map(evidenceText),
    links: (item.evidence || []).filter((entry) => entry.url).map((entry, index) => ({ label: `Review comment ${index + 1} · ${entry.path || `@${entry.author_login || "reviewer"}`}`, url: entry.url })),
    tags: [...(item.path_hints || []), ...(item.commenter_logins || []).map((reviewer) => `@${reviewer}`)],
    facts: [{ label: "Category", value: value(item.category) }, { label: "Status", value: value(item.status) }, { label: "Open threads", value: item.open_threads || 0 }, { label: "Resolved threads", value: item.resolved_threads || 0 }, { label: "Outdated threads", value: item.outdated_threads || 0 }, { label: "Comments", value: item.comment_count || 0 }, { label: "Reviewers", value: item.commenter_logins?.join(", ") || "Unknown" }],
    source: "GitHub review threads",
    score: item.status === "open" ? 100 : item.status === "mixed" ? 65 : 30,
    status: item.status || "follow-up",
    category: item.category || "general",
    reviewer: item.commenter_logins?.[0] || "unknown",
    openThreads: item.open_threads || 0,
    commentCount: item.comment_count || 0,
    tone: statusTone(item.status),
  }),
  dashboard: {
    defaultView: { status: "all", category: "all", reviewer: "all", sort: "pressure" },
    initialCount: 6,
    itemLabel: "items",
    filters: (items, view) => [
      { key: "status", label: "Status", value: view.status, options: choices(items.map((item) => item.status)) },
      { key: "category", label: "Category", value: view.category, options: choices(items.map((item) => item.category)) },
      { key: "reviewer", label: "Reviewer", value: view.reviewer, options: choices(items.map((item) => item.reviewer)) },
    ],
    filterItem: (item, view) => (view.status === "all" || item.status === view.status) && (view.category === "all" || item.category === view.category) && (view.reviewer === "all" || item.reviewer === view.reviewer),
    sortItems: (left, right, sort) => {
      if (sort === "threads") return right.openThreads - left.openThreads || right.commentCount - left.commentCount;
      if (sort === "comments") return right.commentCount - left.commentCount || right.openThreads - left.openThreads;
      if (sort === "title") return left.title.localeCompare(right.title);
      return statusRank(right.status) - statusRank(left.status) || right.openThreads - left.openThreads || right.commentCount - left.commentCount;
    },
    sortOptions: [{ value: "pressure", label: "Pressure first" }, { value: "threads", label: "Most open threads" }, { value: "comments", label: "Most comments" }, { value: "title", label: "Title · A to Z" }],
  },
  targetSubtitle: (result) => result?.pr_number ? `Pull request #${result.pr_number} · ${result.status || "saved"}` : "Review resolution",
  historyTitle: (entry) => `${entry.repo} · PR #${entry.pr_number}`,
  historySummary: (entry) => entry.summary || entry.pr_title,
  historyMeta: (entry) => `${countLabel(entry.open_items, "open item")} · ${countLabel(entry.resolved_items, "resolved item")} · ${countLabel(entry.reviewer_count, "reviewer")}`,
  historyIdentity: (entry) => `run ${String(entry.id || "unknown").slice(0, 8)}`,
  historyBadges: (entry) => [{ label: entry.status || "saved", tone: statusTone(entry.status) }, { label: countLabel(entry.open_items, "open item"), tone: entry.open_items ? "hot" : "neutral" }, { label: countLabel(entry.resolved_items, "resolved item"), tone: entry.resolved_items ? "ok" : "neutral" }],
  historyDashboard: {
    defaultView: { status: "all", repo: "all", sort: "newest" },
    initialCount: 6,
    searchPlaceholder: "Search repository, PR, status, summary…",
    filters: (entries, view) => [
      { key: "status", label: "Status", value: view.status, options: choices(entries.map((entry) => entry.status)) },
      { key: "repo", label: "Repository", value: view.repo, options: choices(entries.map((entry) => entry.repo)) },
    ],
    filterEntry: (entry, view) => (view.status === "all" || entry.status === view.status) && (view.repo === "all" || entry.repo === view.repo),
    sortEntries: (left, right, sort) => {
      if (sort === "oldest") return new Date(left.created_at) - new Date(right.created_at);
      if (sort === "pressure") return (right.open_items || 0) - (left.open_items || 0) || new Date(right.created_at) - new Date(left.created_at);
      if (sort === "repo") return left.repo.localeCompare(right.repo) || Number(left.pr_number) - Number(right.pr_number);
      return new Date(right.created_at) - new Date(left.created_at);
    },
    sortOptions: [{ value: "newest", label: "Newest first" }, { value: "oldest", label: "Oldest first" }, { value: "pressure", label: "Highest pressure" }, { value: "repo", label: "Repository" }],
  },
  headline: (app) => headline(app.result),
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
