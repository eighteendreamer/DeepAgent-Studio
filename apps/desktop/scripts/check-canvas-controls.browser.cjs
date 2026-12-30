// Exercise the actual canvas window with in-memory providers, no host or credentials.
const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || "playwright");

async function checkLanguages(page) {
  for (const language of require("./test-i18n.cjs").browserLanguages) {
    const { canvas } = require(`../src/locales/${language}.json`);
    await page.evaluate(async lng => (await import("/src/i18n.ts")).default.changeLanguage(lng), language);
    const modes = page.getByRole("group", { name: canvas.mode.label, exact: true });
    await modes.getByRole("button", { name: canvas.mode.creative, exact: true }).waitFor();
    await modes.getByRole("button", { name: canvas.mode.professional, exact: true }).click();
    await page.getByText(canvas.professionalHint, { exact: true }).waitFor();
    await modes.getByRole("button", { name: canvas.mode.creative, exact: true }).click();
    await page.getByText(canvas.creativeHint, { exact: true }).waitFor();
    assert.equal(await page.locator(".wf-empty span").textContent(), canvas.addNode.match(/<action>(.+)<\/action>/)[1]);
    assert.equal(await page.locator(".canvas-bottom-dock__tools").getAttribute("aria-label"), canvas.tools);
  }
}

async function checkSettings(page) {
  await page.evaluate(async () => {
    const { useCanvasSettingsStore } = await import("/src/canvas/workflow/store/canvasSettingsStore.ts");
    useCanvasSettingsStore.setState({
      loaded: true,
      providers: [{
        id: "fixture", name: "Demo", enabled: true, protocol: "openai",
        baseUrl: "https://example.invalid", apiKeySet: false,
        models: [{ id: "text", name: "Text", scenarios: ["text"], enabled: true }],
      }],
    });
  });

  const button = name => page.getByRole("button", { name, exact: true });
  await page.locator(".canvas-bottom-dock").hover();
  await button("设置").click();
  await page.getByText("模型", { exact: true }).click();
  const settings = page.locator(".wf-settings");
  const dialog = page.getByRole("dialog").last();
  for (const [name, width, height] of [
    ["添加 AI 服务商", 450, 388],
    ["添加模型", 460, 471],
    ["设置模型使用场景", 440, 483],
    ["删除该供应商", 400, 205],
    ["更换服务商 Logo", 380, 212],
  ]) {
    await button(name).click();
    const finish = dialog.getByRole("button", { name: name === "更换服务商 Logo" ? "完成" : "取消", exact: true });
    await finish.waitFor();
    const bounds = await dialog.boundingBox();
    assert.deepEqual([bounds.width, bounds.height], [width, height], name);
    const actions = await finish.evaluate(el => [...el.parentElement.querySelectorAll("button")].map(b => b.offsetHeight));
    assert.ok(actions.length && actions.every(h => h === 32), name + " 操作按钮高度");
    await page.keyboard.press("Escape");
    await finish.waitFor({ state: "hidden" });
    assert.ok(await settings.isVisible());
  }

  for (const width of [768, 375]) {
    await page.setViewportSize({ width, height: 800 });
    for (const tab of ["模型管理", "AI 服务商"]) {
      await button(tab).click();
      const row = settings.locator(".wf-model-row, .wf-model-columns")
        .filter({ has: button("设置模型使用场景") }).first();
      await row.waitFor();
      const visible = await row.evaluate(el => {
        const bounds = el.closest('[role="dialog"]').getBoundingClientRect();
        return [...el.querySelectorAll("button")].every(button => {
          const rect = button.getBoundingClientRect();
          return rect.left >= bounds.left && rect.right <= bounds.right;
        });
      });
      assert.ok(visible, tab + " 模型操作不应溢出");
      await button("设置模型使用场景").click();
      await button("取消").click();
    }
  }
  await page.keyboard.press("Escape");
  await settings.waitFor({ state: "hidden" });
}

async function checkPrompt(page) {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.mouse.dblclick(495, 237);
  await page.getByText("文本", { exact: true }).first().click();
  await page.getByText("自己编写内容", { exact: true }).click();
  await page.locator(".react-flow__node").first().click();
  const expand = page.getByRole("button", { name: "放大编辑", exact: true });
  await expand.hover();
  assert.deepEqual(await expand.evaluate(el => {
    const bg = getComputedStyle(el, "::before");
    return [bg.width, bg.height, bg.borderRadius, bg.backgroundColor];
  }), ["28px", "28px", "6px", "rgba(252, 252, 252, 0.12)"], "画布工具栏沿用深色悬停底");
  await expand.click();
  const dialog = page.getByRole("dialog");
  const editor = dialog.getByLabel("提示词", { exact: true });
  await editor.fill("中文输入");
  await editor.dispatchEvent("keydown", { key: "Enter", isComposing: true });
  assert.ok(await dialog.isVisible(), "确认拼音时不能执行节点");
  await editor.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  await expand.click();
  assert.equal(await editor.inputValue(), "中文输入", "收起编辑后应保留草稿");
}

(async () => {
  const { createServer } = await import("vite");
  const root = path.resolve(__dirname, "..");
  const server = await createServer({
    root, configFile: false, esbuild: { jsx: "automatic" },
    resolve: { alias: { "@": path.join(root, "src") } },
    cacheDir: "target/canvas-controls/.vite",
    optimizeDeps: { entries: ["index.html"] },
    server: { host: "127.0.0.1", port: 18925, watch: null, hmr: false },
  });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({ channel: process.platform === "win32" ? "msedge" : undefined });
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, locale: "zh-CN", reducedMotion: "reduce" });
    await page.goto(server.resolvedUrls.local[0] + "#window=canvas", { timeout: 90000 });
    await page.getByText("创作", { exact: true }).first().waitFor({ timeout: 60000 });
    page.setDefaultTimeout(6000);
    await checkLanguages(page);
    await checkSettings(page);
    await checkPrompt(page);
    console.log("PASS canvas settings and prompt editor");
  } finally {
    await browser?.close();
    await server.close();
  }
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
