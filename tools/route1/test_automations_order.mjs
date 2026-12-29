import assert from "node:assert/strict";
import { parseFallbackOrder, fallbackOrderMatches } from "./capture.mjs";

const wanted = parseFallbackOrder("Weekly finances update|Email monitor|Find flights for a trip");
assert.deepEqual(wanted, ["Weekly finances update", "Email monitor", "Find flights for a trip"]);
assert.deepEqual(parseFallbackOrder(""), []);
assert.deepEqual(parseFallbackOrder(undefined), []);
assert.equal(fallbackOrderMatches(["A", "B", "C", "Email monitor", "Sleep coaching", "Weekly finances update"], wanted), false);
assert.equal(fallbackOrderMatches(["A", "B", "C", "Weekly finances update", "Email monitor", "Find flights for a trip"], wanted), true);
assert.equal(fallbackOrderMatches(["A", "B", "C", "Email monitor", "Weekly finances update", "Find flights for a trip"], wanted), false);
assert.equal(fallbackOrderMatches(["A", "B", "C", "Weekly finances update", "Email monitor"], wanted), false);
assert.equal(fallbackOrderMatches(["A", "B", "C"], []), true);
console.log("automations fallback order: parser and matcher verified");
