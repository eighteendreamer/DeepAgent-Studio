const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

test("Tauri can embed extensionless Vite assets on Windows", async () => {
  const { build, resolveConfig } = await import("vite");
  const config = await resolveConfig({ configFile: path.resolve(__dirname, "../vite.config.ts") }, "build");
  const result = await build({
    configFile: false, publicDir: false, logLevel: "silent",
    plugins: [{
      name: "license-fixture",
      resolveId: id => id === "fixture" ? id : null,
      load(id) {
        if (id !== "fixture") return;
        for (const name of ["LICENSE", "NOTICE", "example.css"]) {
          this.emitFile({ type: "asset", name, source: name });
        }
        return "console.log(1)";
      },
    }],
    build: { write: false, rollupOptions: { input: "fixture", output: config.build.rollupOptions.output } },
  });
  for (const [name, pattern] of [["LICENSE", /^assets\/LICENSE-[\w-]+$/], ["NOTICE", /^assets\/NOTICE-[\w-]+$/], ["example.css", /^assets\/example-[\w-]+\.css$/]]) {
    assert.match(result.output.find(item => item.source === name).fileName, pattern);
  }
});

test("the desktop prebundles the pet context menu before its WebView opens", async () => {
  const { resolveConfig } = await import("vite");
  const desktop = await resolveConfig({ configFile: path.resolve(__dirname, "../vite.config.ts") }, "serve");
  assert.ok(desktop.optimizeDeps.include.includes("@base-ui/react/context-menu"));
});

test("a standalone preview cannot overwrite the desktop dependency optimizer cache", async () => {
  const { resolveConfig, optimizeDeps } = await import("vite");
  const project = await resolveConfig({ configFile: path.resolve(__dirname, "../vite.config.ts") }, "serve");
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "deepagent-vite-cache-"));
  try {
    // Reproduce the actual desktop/standalone-preview cache layout only in a disposable root.
    const desktopCache = path.join(root, "node_modules", path.basename(project.cacheDir));
    const previewCache = path.join(root, "node_modules", ".vite");
    const options = (cacheDir, dependency) => ({
      configFile: false, root, cacheDir, logLevel: "silent",
      optimizeDeps: { noDiscovery: true, include: [dependency] },
      resolve: { alias: [{ find: dependency, replacement: require.resolve(dependency) }] },
    });
    await optimizeDeps(await resolveConfig(options(desktopCache, "react"), "serve"));
    const metadataPath = path.join(desktopCache, "deps/_metadata.json");
    const original = await fs.readFile(metadataPath, "utf8");
    await optimizeDeps(await resolveConfig(options(previewCache, "react/jsx-runtime"), "serve"));
    assert.equal(await fs.readFile(metadataPath, "utf8"), original,
      "starting a different preview must not replace metadata used by the running desktop");
    assert.ok(JSON.parse(original).optimized.react);
    assert.notEqual(path.resolve(desktopCache), path.resolve(previewCache));
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});
