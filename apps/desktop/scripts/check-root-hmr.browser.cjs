// Exercise the real Vite update graph without editing files or notifying the desktop dev server.
const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require("playwright");

async function main() {
  const { createServer, normalizePath } = await import("vite");
  const root = path.resolve(__dirname, "..");
  const server = await createServer({
    root, logLevel: "error", cacheDir: "node_modules/.vite-check-duplicate-root",
    server: { host: "127.0.0.1", port: 0, strictPort: false, watch: null },
  });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch(process.env.UI_AUDIT_BROWSER
      ? { executablePath: process.env.UI_AUDIT_BROWSER }
      : { channel: process.platform === "win32" ? "msedge" : undefined });
    const errors = [];
    const views = [];
    for (const hash of ["", "#window=mobile-debug"]) {
      const page = await browser.newPage();
      page.on("pageerror", error => errors.push(error.message));
      page.on("console", message => {
        if (/createRoot\(|removeChild|ViewLoadBoundary/.test(message.text())) errors.push(message.text());
      });
      await page.goto(server.resolvedUrls.local[0] + hash, { waitUntil: "domcontentloaded", timeout: 90000 });
      const view = hash ? page.getByRole("button", { name: "文件树" }) : page.locator(".app-workspace");
      await view.waitFor({ timeout: 90000 });
      views.push({ page, view, started: await page.evaluate(() => performance.timeOrigin) });
    }

    for (const file of ["src/locales/zh.json", "src/api.ts", "src/main.tsx"]) {
      const updated = views.map(({ page }) => page.waitForEvent("console",
        message => message.text().includes("hot updated: /src/main.tsx")));
      server.watcher.emit("change", normalizePath(path.join(root, file)));
      await Promise.all(updated);
      for (const { page, view, started } of views) {
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
        assert.equal(await page.evaluate(() => performance.timeOrigin), started, "unexpected full page reload");
        assert.deepEqual(errors, [], file);
        await view.waitFor();
      }
    }
    assert.deepEqual(errors, []);
    console.log("Main and mobile debug views survived repeated hot updates.");
  } finally {
    await browser?.close();
    await server.close();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
