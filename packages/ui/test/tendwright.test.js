import assert from "node:assert/strict";
import { test } from "node:test";
import { IN_TENDWRIGHT, pageAfterSignIn, signInAddress } from "../src/tendwright.js";

const origin = "http://localhost:8100";
const from = (address) => new URL(address, origin);

test("a build is not Tendwright's unless it says so", () => assert.equal(IN_TENDWRIGHT, false));

test("signing in returns to the same page", () => {
  for (const page of ["/apps/merge-keeper/?tab=history&run=7", "/apps/repo-reaper/#a b", "/control/"]) {
    const address = from(signInAddress(from(page)));
    assert.equal(address.pathname, "/");
    assert.equal(from(pageAfterSignIn(address.search, origin)).href, from(page).href);
  }
  assert.equal(signInAddress(from("/")), "/");
});

test("signing in never leads to another site or back to itself", () => {
  for (const next of ["https://evil.example/", "//evil.example/x", "/\\evil.example", "javascript:alert(1)", "/", "/?next=/", ""]) {
    assert.equal(pageAfterSignIn(`?next=${encodeURIComponent(next)}`, origin), null, next);
  }
});
