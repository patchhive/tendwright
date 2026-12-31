import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import {
  PATCHHIVE_THEME_BOOTSTRAP,
  PATCHHIVE_THEME_DEFAULT_KEY,
  PATCHHIVE_THEME_KEY,
  resolvePatchHiveTheme,
} from "../src/theme-choice.js";

const ROOT = fileURLToPath(new URL("../../../", import.meta.url));

function browser(saved, systemPrefersDark) {
  const entries = new Map(Object.entries(saved));
  const localStorage = {
    get length() { return entries.size; },
    getItem: (key) => entries.get(key) ?? null,
    key: (index) => [...entries.keys()][index] ?? null,
    setItem: (key, value) => entries.set(key, value),
  };
  return { localStorage, systemPrefersDark };
}

function openPage({ localStorage, systemPrefersDark }) {
  const page = { theme: "", style: {} };
  const root = {
    classList: { toggle: (_name, dark) => { page.theme = dark ? "dark" : "light"; } },
    style: page.style,
  };
  vm.runInNewContext(PATCHHIVE_THEME_BOOTSTRAP, {
    document: { documentElement: root },
    localStorage,
    matchMedia: () => ({ matches: systemPrefersDark }),
  });
  assert.equal(page.style.colorScheme, page.theme);
  assert.equal(resolvePatchHiveTheme(localStorage, systemPrefersDark), page.theme);
  return page.theme;
}

test("a new browser starts dark and stays dark on later visits", () => {
  const fresh = browser({}, false);
  assert.equal(openPage(fresh), "dark");
  fresh.localStorage.setItem("merge-keeper.v3.tab", "workspace");
  assert.equal(openPage(fresh), "dark");
});

test("a browser that used PatchHive before keeps following the system", () => {
  assert.equal(openPage(browser({ "trust-gate.v3.tab": "history" }, false)), "light");
  assert.equal(openPage(browser({ "trust-gate.v3.tab": "history" }, true)), "dark");
});

test("a stored choice always wins", () => {
  assert.equal(openPage(browser({ [PATCHHIVE_THEME_KEY]: "light" }, true)), "light");
  assert.equal(openPage(browser({ [PATCHHIVE_THEME_KEY]: "dark", "a.v3.tab": "x" }, false)), "dark");
  assert.equal(openPage(browser({ [PATCHHIVE_THEME_KEY]: "light", [PATCHHIVE_THEME_DEFAULT_KEY]: "dark" }, true)), "light");
});

test("a browser that blocks storage still gets a theme", () => {
  const page = {};
  vm.runInNewContext(PATCHHIVE_THEME_BOOTSTRAP, {
    document: { documentElement: { classList: { toggle: (_name, dark) => { page.dark = dark; } }, style: {} } },
    get localStorage() { throw new Error("blocked"); },
  });
  assert.equal(page.dark, true);
});

const pages = existsSync(`${ROOT}products`)
  ? readdirSync(`${ROOT}products`).map((name) => `products/${name}/frontend/index.html`)
    .concat("templates/product-starter/scaffold/frontend/index.html")
    .filter((path) => existsSync(`${ROOT}${path}`))
  : [];

for (const path of pages) {
  test(`${path} loads nothing from outside and sets the theme first`, () => {
    const html = readFileSync(`${ROOT}${path}`, "utf8");
    assert.doesNotMatch(html, /(?:href|src)="(?:https?:)?\/\//);
    // HiveCore's older sections are dark only until they are rebuilt.
    if (!path.includes("hive-core")) assert.ok(html.includes(`<script>${PATCHHIVE_THEME_BOOTSTRAP}</script>`));
  });
}
