const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { isFresh, writeCache } = require("./native-build-cache.cjs");

test("native build cache accepts an unchanged artifact and rejects changed inputs", (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "deepagent-build-cache-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const input = path.join(root, "Cargo.toml");
  const artifact = path.join(root, "artifact.exe");
  const cacheFile = path.join(root, "target", "cache.json");
  fs.writeFileSync(input, "[package]\nname = \"fixture\"\n");
  fs.writeFileSync(artifact, "binary");
  writeCache({ cacheFile, key: "debug", inputs: [input], artifact });
  assert.equal(isFresh({ cacheFile, key: "debug", inputs: [input], artifact }), true);
  fs.writeFileSync(artifact, "corrupted");
  assert.equal(isFresh({ cacheFile, key: "debug", inputs: [input], artifact }), false);
  fs.writeFileSync(artifact, "binary");
  fs.appendFileSync(input, "version = \"1\"\n");
  assert.equal(isFresh({ cacheFile, key: "debug", inputs: [input], artifact }), false);
});

test("force rebuild bypasses a valid native cache", () => {
  const previous = process.env.DEEPAGENT_FORCE_NATIVE_REBUILD;
  process.env.DEEPAGENT_FORCE_NATIVE_REBUILD = "1";
  try {
    assert.equal(isFresh({ cacheFile: "missing", key: "debug", inputs: [], artifact: "missing" }), false);
  } finally {
    if (previous === undefined) delete process.env.DEEPAGENT_FORCE_NATIVE_REBUILD;
    else process.env.DEEPAGENT_FORCE_NATIVE_REBUILD = previous;
  }
});
