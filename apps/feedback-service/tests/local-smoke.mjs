// Run against the isolated local stack only. No real credentials, URLs or user files.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
const cwd = fileURLToPath(new URL("../", import.meta.url));
const compose = (...args) =>
  execFileSync("docker", ["compose", "-f", "compose.local.yaml", ...args], {
    cwd,
    encoding: "utf8",
    timeout: 60000,
  });
const url = "http://127.0.0.1:18787/api/v1/feedback";
const origin = "http://localhost:1420";
const headers = { Origin: origin };
async function ready() {
  for (let retry = 0; retry < 25; retry++) {
    const r = await fetch(url, {
      method: "OPTIONS",
      headers,
      redirect: "error",
      signal: AbortSignal.timeout(2000),
    }).catch(() => undefined);
    if (r?.status === 204) {
      assert.equal(r.headers.get("x-feedback-mode"), "local-simulation");
      assert.equal(r.headers.get("access-control-allow-origin"), origin);
      return;
    }
    await delay(500);
  }
  throw Error("Start compose.local.yaml and check the local proxy");
}
await ready();
const body = new FormData();
body.set("id", randomUUID());
body.set("kind", "bug");
body.set("description", "Synthetic local smoke test");
body.set("consent", "false");
const post = () =>
  fetch(url, { method: "POST", body, headers, redirect: "error", signal: AbortSignal.timeout(5000) });
const first = await post();
assert.equal(first.status, 200);
const result = await first.json();
assert.match(result.feedbackId, /^FB-[0-9A-F]{16}$/);
if (process.argv.includes("--restart")) {
  compose("restart", "feedback");
  await ready();
}
const replay = await post();
assert.equal(replay.status, 200);
assert.deepEqual(await replay.json(), result);
const matches = compose("logs", "--no-log-prefix", "feedback")
  .split("\n")
  .filter((line) => line.includes(result.feedbackId));
assert.equal(matches.length, 1, "a retry must not write another row");
assert.equal(JSON.parse(matches[0]).turns, 0);
body.set("description", "Changed content");
assert.equal((await post()).status, 409);
body.set("snapshot", "{}");
assert.equal((await post()).status, 400);
console.log("PASS", result.feedbackId, "one simulated record, conflict and missing consent rejected");
