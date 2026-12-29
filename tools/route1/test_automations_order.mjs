import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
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

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "route1-symlink-"));
try {
  const linkRoot = path.join(tmpDir, "repo-link");
  fs.symlinkSync(repoRoot, linkRoot);
  const run = spawnSync(
    process.execPath,
    [path.join(linkRoot, "tools", "route1", "capture.mjs"), "nonexistent", "dark", "1280", "832"],
    { encoding: "utf8" },
  );
  assert.notEqual(run.status, 0);
  assert.match(run.stderr, /unknown screen nonexistent/);
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
console.log("automations fallback order: parser, matcher, and symlink entry verified");
