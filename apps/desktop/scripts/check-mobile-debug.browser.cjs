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
    const url = new URL("/#window=mobile-debug", process.env.MOBILE_DEBUG_URL || "http://127.0.0.1:1420");
    await page.goto(url.href);
    const click = name => page.getByRole("button", { name, exact: true }).click();
    const drawer = page.locator('[data-slot="arc-drawer"][data-side="right"]');
    const panel = page.locator("aside");
    const row = path => panel.getByRole("button").filter({ hasText: path });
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

    await page.setViewportSize({ width: 820, height: 560 });
    await row("/api/profile").click();
    await drawer.getByText("请求网址").waitFor();
    await page.waitForFunction(() => {
      const bounds = document.querySelector("aside").getBoundingClientRect();
      const details = document.querySelector('[data-slot="arc-drawer"]').getBoundingClientRect();
      return details.left >= bounds.left - 0.5 && Math.abs(details.right - bounds.right) < 0.5;
    });
    await click("关闭请求详情");
    await closed();
    await click("图片");
    await row("hero.webp").click();
    await click("预览");
    assert.match(await drawer.innerText(), /image\/webp/);
    await click("文件树");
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
    assert.deepEqual(errors, []);
    console.log("Mobile debug drawer, theme sync, filtering and device switching passed.");
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
