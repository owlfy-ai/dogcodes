import test from "node:test";
import assert from "node:assert/strict";
import { matchesTask } from "./taskSearch.ts";

test("empty and case insensitive search", () => {
  assert.equal(matchesTask("", []), true);
  assert.equal(matchesTask("dog", ["DogCodes"]), true);
});
