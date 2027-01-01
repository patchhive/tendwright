import assert from "node:assert/strict";
import test from "node:test";
import { inRepository, readRepository, repositoryList } from "../src/repository-choice.js";

test("capitals do not make another repository", () => {
  assert.deepEqual(repositoryList(["Acme/Calc", "acme/calc", null, "acme/api"], "acme/calc"), ["acme/api", "acme/calc"]);
  assert.equal(inRepository("Acme/Calc", "acme/calc"), true);
});

test("without a choice everything counts, and with one a nameless thing does not", () => {
  assert.equal(inRepository(null, ""), true);
  assert.equal(inRepository(null, "acme/calc"), false);
});

test("a stored value that is not a repository is ignored", () => {
  const storage = (value) => ({ getItem: () => value });
  assert.equal(readRepository(storage("acme/calc"), "key"), "acme/calc");
  assert.equal(readRepository(storage("calc"), "key"), "");
  assert.equal(readRepository(null, "key"), "");
});
