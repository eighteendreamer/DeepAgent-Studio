const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

async function updater(check) {
  const { transformWithEsbuild } = await import("vite");
  const file = path.resolve(__dirname, "../src/update.ts");
  const { code } = await transformWithEsbuild(fs.readFileSync(file, "utf8"), file, {
    format: "cjs", define: { "import.meta": "{}" },
  });
  const module = { exports: {} };
  const deps = {
    "@tauri-apps/plugin-updater": { check },
    "./api": { runtimePrepareForUpdate: async () => {} },
    react: require("react"),
  };
  vm.runInNewContext(code, { module, require: (name) => deps[name], window: { __TAURI_INTERNALS__: {} } });
  return module.exports;
}

test("title bar and settings share one check, download, progress and exit install", async () => {
  let checks = 0, downloads = 0, installs = 0;
  const api = await updater(async () => {
    checks++;
    return {
      version: "2", currentVersion: "1",
      async download(progress) {
        downloads++;
        progress({ event: "Started", data: { contentLength: 12 } });
        progress({ event: "Progress", data: { chunkLength: 6 } });
        assert.equal(api.getUpdateState().progress.percent, 50);
      },
      async install() { installs++; assert.equal(api.getUpdateState().kind, "installing"); },
      async close() {},
    };
  });
  const check = api.checkForAvailableUpdateInfo();
  assert.equal(api.getUpdateState().kind, "checking");
  await Promise.all([check, api.downloadUpdateForNextShutdown(), api.downloadUpdateForNextShutdown()]);
  assert.equal(api.getUpdateState().kind, "downloaded");
  assert.equal((await api.checkForAvailableUpdateInfo()).version, "2");
  assert.equal(api.hasDownloadedUpdate(), true);
  assert.equal(await api.downloadUpdateForNextShutdown(), true);
  assert.deepEqual(await Promise.all([api.installDownloadedUpdate(), api.installDownloadedUpdate()]), [true, true]);
  assert.deepEqual([checks, downloads, installs], [1, 1, 1]);
  assert.equal(api.hasDownloadedUpdate(), false);
});

test("check failure, current version and download retry stay distinguishable", async () => {
  let n = 0, attempts = 0;
  const api = await updater(async () => {
    if (++n === 1) throw Error("offline");
    if (n === 2) return null;
    return { version: "3", async download() { if (!attempts++) throw Error("interrupted"); } };
  });
  await assert.rejects(api.checkForAvailableUpdateInfo(), /offline/);
  assert.equal(api.getUpdateState().kind, "error");
  assert.equal(await api.checkForAvailableUpdateInfo(), null);
  assert.equal(api.getUpdateState().kind, "current");
  assert.equal(await api.downloadUpdateForNextShutdown(), false);
  assert.equal(api.getUpdateState().kind, "error");
  assert.equal(await api.downloadUpdateForNextShutdown(), true);
  assert.equal(api.getUpdateState().kind, "downloaded");
});
