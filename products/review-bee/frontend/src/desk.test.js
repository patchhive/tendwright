import assert from "node:assert/strict";
import { test } from "node:test";
import { WHOLE, byNeed, filesOf, headline, newerReview, reviewMarkdown } from "./desk.js";

const item = (title, status, path, more = {}) => ({ title, status, path_hints: path ? [path] : [], commenter_logins: ["mira"], ...more });
const items = [item("a", "resolved", "docs"), item("b", "open", "src/a.rs"), item("c", "mixed", "src/a.rs"), item("d", "open", "", { evidence: [] })];

test("files with open work come first, and feedback without a file keeps a place", () => {
  assert.deepEqual(filesOf(items).map((file) => [file.path, file.open]), [["src/a.rs", 2], [WHOLE, 1], ["docs", 0]]);
  assert.deepEqual(byNeed(items).map((one) => one.title), ["b", "d", "c", "a"]);
});

test("the headline counts a partly done item as left", () => {
  assert.equal(headline({ pr_number: 7, pr_title: "Fix", checklist: items }).title, "3 things left to fix");
  assert.equal(headline({ pr_number: 7, checklist: [items[0]], status: "clear" }).title, "Every requested change is resolved");
  assert.match(headline({ pr_number: 7, checklist: [], status: "quiet" }).lead, /nothing about its tests/);
});

test("only a later review of the same pull request is newer", () => {
  const result = { repo: "Acme/Calc", pr_number: 7, created_at: "2027-01-01T10:00:00Z" };
  const entries = [{ repo: "acme/calc", pr_number: 7, created_at: "2027-01-01T09:00:00Z" }, { repo: "acme/calc", pr_number: 8, created_at: "2027-01-02T09:00:00Z" }];
  assert.equal(newerReview(entries, result), null);
  assert.equal(newerReview([...entries, { id: "n", repo: "acme/calc", pr_number: 7, created_at: "2027-01-01T11:00:00Z" }], result).id, "n");
});

test("the copied text is the published report when there is one", () => {
  assert.equal(reviewMarkdown({ github_report: { report_markdown: "x" } }), "x");
  assert.match(reviewMarkdown({ repo: "a/b", pr_number: 1, checklist: items }), /- \[x\] \*\*a\*\*/);
});
