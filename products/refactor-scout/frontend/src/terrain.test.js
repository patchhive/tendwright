import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_SETTINGS, settingsProblem, toPayload, toSettings } from "./inspection.js";
import { corner, headline, lineRange, ruler, scanMarkdown, territories, unranked } from "./terrain.js";

const finding = (path, more = {}) => ({ path, kind: "long_function", safety: "medium", effort: "medium", score: 50, line_start: 1, line_end: 10, title: "T", summary: "S", suggestion: "G", ...more });

test("each file is one tile, in the folder it belongs to", () => {
  const map = territories([finding("src/a.rs"), finding("src/a.rs", { safety: "high" }), finding("src/b.rs"), finding("main.rs")]);
  assert.deepEqual(map.map((folder) => [folder.folder, folder.count, folder.files.map((file) => file.path)]), [["src", 3, ["src/a.rs", "src/b.rs"]], ["Top folder", 1, ["main.rs"]]]);
  assert.equal(map[0].files[0].best.safety, "high");
});

test("the matrix loses nothing", () => {
  const list = [finding("a", { safety: "high", effort: "low" }), finding("b", { safety: "low" }), finding("c", { effort: undefined }), finding("d")];
  assert.equal(corner(list, "high", "low").length, 1);
  assert.deepEqual(unranked(list).map((entry) => entry.path), ["b", "c"]);
});

test("the ruler knows the length of a file only from a finding about all of it", () => {
  const parts = ruler([finding("a", { line_start: 51, line_end: 100 }), finding("a", { line_start: 60, line_end: 60 })]);
  assert.equal(parts.complete, false);
  assert.deepEqual(parts.bars.map((bar) => [bar.left, bar.width, bar.lane]), [[50, 50, 0], [59, 1, 1]]);
  assert.equal(ruler([finding("a", { kind: "large_file", line_end: 400 })]).complete, true);
  assert.equal(lineRange(finding("a", { line_end: 1 })), "line 1");
});

test("the headline offers easy wins only when there are some", () => {
  const scan = (opportunities) => ({ repo_name: "calc", metrics: { files_scanned: 9, opportunities: opportunities.length }, opportunities });
  assert.equal(headline(scan([finding("a", { safety: "high", effort: "low" })])).title, "1 easy win in calc");
  assert.equal(headline(scan([finding("a")])).title, "No easy wins in calc");
  assert.match(headline(scan([])).title, /looks tidy/);
  assert.match(scanMarkdown(scan([finding("a")])), /Review guidance: G/);
});

test("saved settings survive a round trip, and a search keeps no repository", () => {
  const settings = { ...DEFAULT_SETTINGS, mode: "discovery", repo_path: "a/b", topics: "cli, tools" };
  const payload = toPayload(settings);
  assert.equal(payload.repo_path, "");
  assert.deepEqual(toSettings({ payload, target_selection_mode: "discovery" }), { ...settings, repo_path: "" });
  assert.deepEqual(toSettings({ params: payload, target_selection_mode: "discovery" }).topics, "cli, tools");
  assert.match(settingsProblem({ ...DEFAULT_SETTINGS }), /Name a repository/);
  assert.match(settingsProblem({ ...settings, max_files: "3" }), /25 to 1500/);
  assert.equal(settingsProblem(settings), "");
});
