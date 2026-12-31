// Run against the desktop Vite server. Only the sample app and an isolated browser profile are used.
const assert = require("node:assert/strict");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

(async () => {
  const browser = await chromium.launch(process.env.UI_AUDIT_BROWSER
    ? { executablePath: process.env.UI_AUDIT_BROWSER }
    : { channel: process.platform === "win32" ? "msedge" : undefined });
  try {
    const context = await browser.newContext({ viewport: { width: 1120, height: 760 }, colorScheme: "light" });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    // Mount the real snapshot listener before the first project is selected.
    await page.addInitScript(() => {
      const listeners = new Map();
      window.__emitDebug = (event, payload) => {
        for (const [handler, name] of listeners) {
          if (name === event) handler({ payload });
        }
      };
      window.__fileReads = [];
      window.__TAURI_INTERNALS__ = {
        transformCallback: handler => handler,
        async invoke(command, args) {
          if (command === "plugin:event|listen") {
            listeners.set(args.handler, args.event);
            return args.handler;
          }
          if (command === "list_project_files" || command === "preview_open_file") {
            window.__fileReads.push([command, args.projectPath ?? args.path]);
            return window.__readFixture(command, args);
          }
        },
      };
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_, id) => listeners.delete(id) };
    });
    const url = new URL("/#window=mobile-debug", process.env.MOBILE_DEBUG_URL || "http://127.0.0.1:1420");
    await page.goto(url.href);
    const click = name => page.getByRole("button", { name, exact: true }).click();
    const drawer = page.locator('[data-slot="arc-drawer"][data-side="right"]');
    const panel = page.locator("aside");
    const row = path => panel.getByRole("button").filter({ hasText: path });
    const resize = drawer.getByRole("separator", { name: "调整请求详情宽度" });
    const drag = async (handle, dx) => {
      const box = await handle.boundingBox();
      const x = box.x + box.width / 2;
      const y = box.y + box.height / 2;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + dx, y, { steps: 8 });
      await page.mouse.up();
    };
    const waitForDrawer = () => page.waitForFunction(() => {
      const bounds = document.querySelector("aside").getBoundingClientRect();
      const details = document.querySelector('[data-slot="arc-drawer"]').getBoundingClientRect();
      return details.left >= bounds.left - 0.5 && Math.abs(details.right - bounds.right) < 0.5;
    });
    const closed = async () => {
      await drawer.waitFor({ state: "detached" });
      assert.equal(await panel.getByText("请求网址").count(), 0);
      assert.equal(await panel.locator('[aria-expanded="true"]').count(), 0);
    };
    const background = locator => locator.evaluate(el => getComputedStyle(el).backgroundColor);
    await click("网络");
    await closed();
    const session = row("/api/session");
    const width = (await panel.boundingBox()).width;
    assert.equal((await session.boundingBox()).width, width);
    assert.equal(await session.locator(":scope > span").count(), 4);
    await session.click();
    await drawer.getByText("请求网址").waitFor();
    await click("负载");
    assert.match(await drawer.innerText(), /pixel-9/);
    await click("响应");
    assert.match(await drawer.innerText(), /sess_preview_001/);
    assert.equal((await session.boundingBox()).width, width);

    // The drawer resizes independently of the preview divider and stays pinned to the right.
    await page.setViewportSize({ width: 1700, height: 900 });
    await waitForDrawer();
    const initial = await drawer.boundingBox();
    const widePanel = await panel.boundingBox();
    await drag(resize, -120);
    const expanded = await drawer.boundingBox();
    assert.equal(expanded.width, initial.width + 120);
    assert.equal(expanded.x + expanded.width, initial.x + initial.width);
    assert.deepEqual(await panel.boundingBox(), widePanel);
    assert.match(await drawer.innerText(), /sess_preview_001/);
    await drag(resize, 340);
    assert.equal((await drawer.boundingBox()).width, Number(await resize.getAttribute("aria-valuemin")));
    await resize.dblclick();
    assert.equal((await drawer.boundingBox()).width, initial.width);
    await resize.press("ArrowLeft");
    assert.equal((await drawer.boundingBox()).width, initial.width + 16);
    await drag(resize, -500);
    assert.equal((await drawer.boundingBox()).width, Number(await resize.getAttribute("aria-valuemax")));
    await drag(resize, 100);
    const preferred = (await drawer.boundingBox()).width;
    await drag(page.locator('[data-slot="resizable-handle"]'), 180);
    await page.waitForFunction(previous => {
      const details = document.querySelector('[data-slot="arc-drawer"]');
      return details && details.getBoundingClientRect().width < previous;
    }, preferred);
    await waitForDrawer();
    await drag(page.locator('[data-slot="resizable-handle"]'), -180);
    await page.waitForFunction(previous =>
      document.querySelector('[data-slot="arc-drawer"]').getBoundingClientRect().width === previous, preferred);
    await click("时间");
    for (const lang of require("./test-i18n.cjs").browserLanguages) {
      const labels = require(`../src/locales/${lang}.json`).mobileDebug;
      await page.evaluate(async language => {
        const { default: i18n } = await import("/src/i18n.ts");
        await i18n.changeLanguage(language);
      }, lang);
      await drawer.getByText(labels.queued, { exact: true }).waitFor();
      await drawer.getByText(labels.wait, { exact: true }).waitFor();
      await drawer.getByRole("button", { name: labels.timing, pressed: true, exact: true }).waitFor();
    }
    assert.match(await drawer.innerText(), /总耗时/);
    const light = await background(drawer);
    assert.equal(light, await background(page.locator("main > div").first()));

    // Exercise the real cross-window storage listener with the drawer still open.
    const peer = await context.newPage();
    await peer.goto(url.href);
    await peer.evaluate(async () => {
      const { defaultV2State } = await import("/src/theme/themeStorage.ts");
      const { THEME_STORAGE_KEY } = await import("/src/theme/themeTypes.ts");
      const state = defaultV2State();
      state.mode = "dark";
      state.revision++;
      localStorage.setItem(THEME_STORAGE_KEY, JSON.stringify(state));
    });
    await page.waitForSelector("html.dark", { state: "attached" });
    await peer.close();
    const dark = await background(drawer);
    assert.notEqual(dark, light);
    assert.equal(dark, await background(page.locator("main > div").first()));
    const filter = page.getByLabel("过滤请求");
    await filter.evaluate(el => Promise.all(el.getAnimations().map(animation => animation.finished)));
    assert.equal(dark, await background(filter));
    await page.keyboard.press("Escape");
    await closed();
    await page.waitForFunction(() => document.activeElement?.textContent.includes("/api/session"));

    await row("/api/config").click();
    await waitForDrawer();
    assert.equal((await drawer.boundingBox()).width, preferred);
    await click("关闭请求详情");
    await closed();
    await page.setViewportSize({ width: 820, height: 560 });
    await row("/api/profile").click();
    await drawer.getByText("请求网址").waitFor();
    await waitForDrawer();
    await drag(resize, 24);
    assert.equal((await drawer.boundingBox()).width, Number(await resize.getAttribute("aria-valuemax")) - 24);
    await click("关闭请求详情");
    await closed();
    await click("图片");
    await row("hero.webp").click();
    await click("预览");
    assert.match(await drawer.innerText(), /image\/webp/);
    // Use the desktop file commands' response shapes without accessing host files.
    await page.evaluate(() => {
      const root = "/demo";
      const text = "class MobileScreen {}";
      const folder = { path: "/demo/app", rel_path: "app", name: "app", is_dir: true, ext: "", size_bytes: null };
      const file = { path: "/demo/app/Screen.kt", rel_path: "app/Screen.kt", name: "Screen.kt", is_dir: false, ext: "kt", size_bytes: text.length };
      window.__readFixture = (command, args) => {
        if (command === "list_project_files" && args.projectPath === root) {
          return { root_path: root, entries: args.path === folder.path ? [file] : [folder] };
        }
        if (command === "preview_open_file" && args.path === file.path) {
          return { metadata: { ...file, kind: "text" }, text, truncated: false };
        }
        throw new Error(command);
      };
    });
    await click("文件树");
    const files = page.locator("[data-mobile-project-files]");
    const emptyFiles = page.locator('[data-mobile-project-files][role="status"]');
    await emptyFiles.waitFor();
    assert.deepEqual(await page.evaluate(() => window.__fileReads), []);
    await page.evaluate(() => window.__emitDebug("mobile-debug:snapshot", { projectPath: "/demo", logs: "" }));
    await files.getByRole("treeitem", { name: "app", exact: true }).click();
    await files.getByRole("treeitem", { name: "Screen.kt" }).click();
    await files.locator("[data-file-code]").filter({ hasText: "MobileScreen" }).waitFor();
    const tree = files.getByRole("tree", { name: "项目文件树" });
    const preview = files.locator("[data-file-preview]");
    assert.ok((await tree.boundingBox()).x < (await preview.boundingBox()).x);
    assert.equal(await files.locator('button:not([role="treeitem"]), input, nav, [data-files-workspace]').count(), 0);
    await files.getByRole("treeitem", { name: "app", exact: true }).click();
    await files.getByRole("treeitem", { name: "Screen.kt" }).waitFor({ state: "hidden" });
    assert.match(await preview.innerText(), /MobileScreen/);
    const reads = await page.evaluate(() => window.__fileReads);
    await page.evaluate(() => window.__emitDebug("mobile-debug:project", null));
    await emptyFiles.waitFor();
    assert.equal(await files.locator('[role="tree"], [data-file-preview]').count(), 0);
    assert.deepEqual(await page.evaluate(() => window.__fileReads), reads);
    await click("网络");
    await closed();
    await click("全部");
    await page.getByLabel("过滤请求").fill("POST");
    assert.match(await panel.innerText(), /418 B/);
    await click("清空请求");
    await click("恢复示例请求");
    await closed();
    assert.equal(await session.count(), 1);
    await page.getByRole("combobox").click();
    await page.getByRole("option", { name: /Galaxy S24/ }).click();
    assert.match(await page.locator("footer").innerText(), /360 × 780/);
    await page.evaluate(() => window.__emitDebug("mobile-debug:snapshot", { connectionMode: "adb", logs: "" }));
    const { t } = require("./test-i18n.cjs");
    await page.getByText(t("mobileDebug.deviceConnected"), { exact: true }).waitFor();
    assert.equal(await page.getByText(t("mobileDebug.connected"), { exact: true }).count(), 2);
    await page.evaluate(() => window.__emitDebug("mobile-debug:snapshot", { connectionMode: "adb", deviceLabel: "Demo tablet", logs: "" }));
    await page.getByText("Demo tablet", { exact: true }).first().waitFor();
    assert.equal(await page.getByText("Demo tablet", { exact: true }).count(), 2);
    assert.deepEqual(errors, []);
    console.log("Mobile debug drawer, theme sync, file workspace, filtering and device switching passed.");
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
