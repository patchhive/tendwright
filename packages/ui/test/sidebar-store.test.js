import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import {
  inSidebarOrder, isSidebarShortcut, movePin, readPins, readSidebar, rememberWorkspace, savePins, setSidebar, togglePin, toggleSidebar, workspaceToReopen,
} from "../src/sidebar-store.js";

function storage() {
  const values = new Map();
  return { getItem: (key) => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) };
}

beforeEach(() => { globalThis.window = { localStorage: storage(), sessionStorage: storage() }; });

test("hiding remembers which menu to bring back", () => {
  assert.deepEqual(readSidebar(), { state: "expanded", shown: "expanded" });
  const hidden = toggleSidebar(setSidebar(readSidebar(), "compact"));
  assert.equal(hidden.state, "hidden");
  assert.deepEqual(readSidebar(), hidden);
  assert.equal(toggleSidebar(readSidebar()).state, "compact");
});

test("damaged choices fall back to the full menu and no pins", () => {
  window.localStorage.setItem("patchhive.sidebar.desktop", "{");
  window.localStorage.setItem("tendwright.pins", '{"a":1}');
  assert.equal(readSidebar().state, "expanded");
  assert.deepEqual(readPins(), []);
});

test("the menu works when the browser stores nothing", () => {
  globalThis.window = { get localStorage() { throw new Error("blocked"); }, get sessionStorage() { throw new Error("blocked"); } };
  assert.equal(toggleSidebar(readSidebar()).state, "hidden");
  rememberWorkspace("trust-gate");
  assert.equal(workspaceToReopen({ search: "", hash: "" }), null);
});

test("the shortcut stays out of the way of typing", () => {
  const press = (more) => isSidebarShortcut({ key: "b", ctrlKey: true, target: { tagName: "BODY" }, ...more });
  assert.equal(press(), true);
  assert.equal(press({ ctrlKey: false, metaKey: true, key: "B" }), true);
  for (const more of [{ ctrlKey: false }, { shiftKey: true }, { altKey: true }, { repeat: true }, { target: { tagName: "INPUT" } }, { target: { isContentEditable: true } }]) {
    assert.equal(press(more), false, JSON.stringify(more));
  }
});

test("pins come first, in the order someone gave them", () => {
  let pins = ["a", "b", "c"].reduce(togglePin, []);
  pins = savePins(movePin(pins, "c", "a"));
  assert.deepEqual(readPins(), ["c", "a", "b"]);
  assert.deepEqual(movePin(pins, "a", "gone"), pins);
  const products = ["x", "a", "b", "c"].map((slug) => ({ slug }));
  assert.deepEqual(inSidebarOrder(products, togglePin(pins, "a")).map(({ slug }) => slug), ["c", "b", "x", "a"]);
  // A pinned product that is not installed takes no place.
  assert.deepEqual(inSidebarOrder(products.slice(0, 2), pins).map(({ slug }) => slug), ["a", "x"]);
});

test("a new visit returns to the last specialist, and only a new visit", () => {
  const front = { search: "", hash: "" };
  assert.equal(workspaceToReopen(front), null);
  rememberWorkspace("merge-keeper");
  assert.equal(workspaceToReopen(front), null, "this tab is already in Tendwright");
  window.sessionStorage = storage();
  assert.equal(workspaceToReopen(front), "merge-keeper");
  assert.equal(workspaceToReopen({ search: "", hash: "#home" }), null);
  window.sessionStorage = storage();
  rememberWorkspace("hive-core");
  window.sessionStorage = storage();
  assert.equal(workspaceToReopen(front), null);
});
