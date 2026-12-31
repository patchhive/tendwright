import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const css = readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");
const light = [...css.matchAll(/^\[data-product="([\w-]+)"\] \{ --accent: (#\w{6}); --accent-cell: (#\w{6}); --accent-edge: #\w{6}; --accent-fill: (#\w{6}); \}/gm)];
const dark = [...css.matchAll(/^\.dark\[data-product="([\w-]+)"\], \.dark \[data-product="\1"\] \{ --accent: (#\w{6}); \}/gm)];

function luminance(hex) {
  const [r, g, b] = [1, 3, 5].map((at) => {
    const value = parseInt(hex.slice(at, at + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(one, other) {
  const [high, low] = [luminance(one), luminance(other)].sort((a, b) => b - a);
  return (high + 0.05) / (low + 0.05);
}

test("all twelve products have an accent for each theme", () => {
  assert.equal(light.length, 12);
  assert.deepEqual(dark.map((row) => row[1]), light.map((row) => row[1]));
});

test("icons stand out and filled buttons are readable", () => {
  for (const [, product, icon, cell, fill] of light) {
    assert.ok(contrast(icon, cell) >= 3, `${product} light icon`);
    assert.ok(contrast(fill, "#ffffff") >= 4.5, `${product} light button`);
  }
  for (const [, product, accent] of dark) {
    assert.ok(contrast(accent, "#191f27") >= 4.5, `${product} dark icon`);
    assert.ok(contrast(accent, "#0b0e12") >= 4.5, `${product} dark button`);
  }
});
