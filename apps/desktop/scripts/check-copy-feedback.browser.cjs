const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || "playwright");

const root = path.resolve(__dirname, "..");
const output = path.join(root, "target/copy-feedback");
fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, "index.html"), '<!doctype html><html><head><meta charset="utf-8"></head><body class="bg-bg-base text-text-base"><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
fs.writeFileSync(path.join(output, "fixture.tsx"), `
  import React from "react";
  import { createRoot } from "react-dom/client";
  import { ProjectMapDebugView } from "/src/components/project-map/ProjectMapDebugView";
  import { TurnFooter } from "/src/components/chat-timeline/TurnFooter";
  import { UserTurn } from "/src/components/ChatView";
  import { ExternalEditorPanel } from "/src/components/remote/ExternalEditorPanel";
  import { FileWorkspace } from "/src/components/remote/FileWorkspace";
  import { AppContextMenu } from "/src/components/AppContextMenu";
  import { CodeBlockCopyButton } from "/src/components/shadcn/code-block";
  import { MarkdownTable, MarkdownTableSource } from "/src/components/MarkdownTable";
  import { ThemeProvider } from "/src/theme/ThemeProvider";
  import { AppearanceThemeSection } from "/src/components/settings/AppearanceThemeSection";
  import { initializeInteractionPreferences, setInteractionPreferences } from "/src/components/settings/interactionPreferences";
  import i18n from "/src/i18n";
  import "/src/styles.css";
  import "/src/components/settings/SettingsSurface.css";

  initializeInteractionPreferences();
  window.setMotion = setInteractionPreferences;
  window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
    if (command === "file_editor_list") return ["a", "b"].map(id => ({
      id, state: "watching", localPath: id + ".txt", remotePath: "/demo/" + id + ".txt"
    }));
    if (command === "file_panel_list") return { endpoint: args.endpoint, path: "/demo", parent: null,
      entries: [{ name: "file.txt", path: "/demo/file.txt", isDir: false, isSymlink: false }] };
    if (command === "project_map_overview") return {};
    if (command === "terminal_cwd") return "/demo";
    return [];
  }};
  const markdown = "|a|\\n|---|\\n|1|";
  i18n.changeLanguage("zh").then(() => createRoot(document.getElementById("root")).render(
    <ThemeProvider>
      <main style={{ padding: 16, maxWidth: 1000 }}>
        <AppContextMenu />
        <span id="selectable" style={{ userSelect: "text" }}>选中这段文字</span>
        <div id="reply" className="message-action-region flex flex-col">
          <TurnFooter answer="answer" onFork={() => {}} feedbackRunId="fixture" totalMs={21900}
            usage={{totalTokens:134802, promptTokens:134400, completionTokens:402,
              cacheHitTokens:110400, cacheMissTokens:24000, costUsd:0.000043}} />
        </div>
        <div id="user"><UserTurn message={{ content: "user" }} busy={false} /></div>
        <div id="code"><CodeBlockCopyButton value="code" /></div>
        <div id="table"><MarkdownTableSource.Provider value={markdown}>
          <MarkdownTable sourceStart={0} sourceEnd={markdown.length}><tbody><tr><td>1</td></tr></tbody></MarkdownTable>
        </MarkdownTableSource.Provider></div>
        <div id="editor"><ExternalEditorPanel /></div>
        <div id="files" style={{ height: 270 }}><FileWorkspace active={false} connection={{
          name: "fixture", host: "example.invalid", id: "fixture", username: "user", port: 22, status: "connected"
        }} /></div>
        <div id="map"><ProjectMapDebugView /></div>
        <div id="theme" className="settings-section" data-settings-category="appearance"><AppearanceThemeSection /></div>
        <div id="office"><UserTurn message={{ content: "<office-context>类型: 录音转写 文件类型: WAV 路径: /demo/voice.wav 已导出: voice.txt</office-context>保留原文" }} busy={false} /></div>
      </main>
    </ThemeProvider>
  ));
`);

async function main() {
  const { createServer } = await import("vite");
  const server = await createServer({ root, configFile: false, cacheDir: path.join(output, ".vite"),
    optimizeDeps: { entries: [path.join(output, "index.html")] }, server: { host: "127.0.0.1", port: 0, watch: null } });
  let browser;
  try {
    await server.listen();
    const edge = [process.env["ProgramFiles(x86)"], process.env.ProgramFiles].filter(Boolean)
      .map(dir => path.join(dir, "Microsoft/Edge/Application/msedge.exe")).find(fs.existsSync);
    browser = await chromium.launch({ headless: true, executablePath: edge });
    const page = await browser.newPage({ viewport: { width: 1140, height: 860 } });
    const errors = [];
    page.on("pageerror", error => { errors.push(error.message); console.error(error.message); });
    page.setDefaultTimeout(12000);
    await page.route(/^https?:\/\/(?!127\.0\.0\.1:)/, route => route.abort());
    await page.addInitScript(() => {
      window.writes = [];
      Object.defineProperty(navigator, "clipboard", { value: {
        async writeText(value) {
          if (window.mode === "fail") throw Error("denied");
          if (window.mode === "slow") await new Promise((resolve, reject) => { window.rejectOld = reject; });
          window.writes.push(value);
        },
        async write(items) {
          if (window.mode === "fail") throw Error("denied");
          window.writes.push(await (await items[0].getType("text/plain")).text());
        }
      } });
      document.execCommand = action => {
        if (action !== "copy" || window.mode === "fail") return false;
        window.writes.push(window.getSelection().toString());
        return true;
      };
      window.prompt = () => { window.manual = true; return null; };
    });
    await page.goto(server.resolvedUrls.local[0] + "target/copy-feedback/index.html", { timeout: 60000 });
    const mode = value => page.evaluate(m => { window.mode = m; }, value);
    const last = () => page.evaluate(() => window.writes.at(-1));
    const button = id => page.locator("#" + id + " button:has([data-copy-state])").first();
    const state = (id, value) => button(id).locator('[data-copy-state="' + value + '"]').waitFor();
    const bounds = locator => locator.evaluate(el => {
      const rect = el.getBoundingClientRect();
      const face = el.querySelector('[data-visible="true"]').getBoundingClientRect();
      return { width: el.offsetWidth, height: el.offsetHeight,
        x: face.left + face.width / 2 - rect.left - rect.width / 2,
        y: face.top + face.height / 2 - rect.top - rect.height / 2 };
    });
    await button("reply").waitFor({ timeout: 60000 });
    const office = page.locator("#office");
    for (const language of require("./test-i18n.cjs").browserLanguages) {
      const messages = require(`../src/locales/${language}.json`);
      await page.evaluate(async lng => (await import("/src/i18n.ts")).default.changeLanguage(lng), language);
      await office.getByText(messages.plugins.recording.transcriptTab, { exact: true }).waitFor();
      for (const text of [...Object.values(messages.chatView.office), "WAV", "/demo/voice.wav", "voice.txt", "保留原文"]) {
        assert.ok(await office.getByText(text, { exact: true }).isVisible(), `${language} ${text}`);
      }
    }
    for (const colorScheme of ["dark", "light"]) {
      await page.emulateMedia({ colorScheme });
      await page.waitForFunction(dark => document.documentElement.classList.contains("dark") === dark, colorScheme === "dark");
      // Opening a workbench changes the reply width without resizing the window.
      const reply = page.locator("#reply");
      for (const width of [680, 520, 360, 280, 960]) {
        const layout = await reply.evaluate((el, width) => {
          el.style.width = width + "px";
          const row = el.querySelector(".turn-footer-metrics");
          const actions = el.querySelector(".turn-footer-actions").getBoundingClientRect();
          const total = row.querySelector(".turn-footer-metric");
          const first = total.getBoundingClientRect();
          return { fits: row.scrollWidth <= row.clientWidth && first.left >= actions.right &&
              el.querySelector(".turn-footer").offsetHeight === 30,
            total: total.textContent.trim(),
            labels: [...row.querySelectorAll(".turn-footer-label")].filter(label => label.offsetWidth > 1).length };
        }, width);
        assert.ok(layout.fits, "reply metrics collided with actions or wrapped at " + width);
        assert.equal(layout.total, "134.8k tokens");
        assert.equal(layout.labels, width === 960 ? 6 : 0);
        if (width === 280) {
          await reply.locator(".turn-footer-metric").first().hover();
          const detail = page.locator('[data-slot="hover-card-content"]').filter({ hasText: "缓存未命中 24k" });
          await detail.waitFor();
          assert.equal(await detail.locator(".turn-footer-metric").count(), 7);
          await page.mouse.move(0, 0);
          await detail.waitFor({ state: "hidden" });
        }
      }
      const hover = colorScheme === "dark" ? "rgba(252, 252, 252, 0.12)" : "rgba(24, 24, 27, 0.07)";
      for (const [control, hit, size, radius] of [
        [button("reply"), 30, "28px", "6px"],
        [button("user"), 28, "28px", "6px"],
        [page.getByRole("button", { name: "下一张主题预览" }), 32, "24px", "4px"],
      ]) {
        await control.hover({ position: { x: 1, y: hit / 2 } });
        const feedback = await control.evaluate(async el => {
          await Promise.all(el.getAnimations({ subtree: true }).filter(a => a.transitionProperty === "background-color").map(a => a.finished));
          const bg = getComputedStyle(el, "::before");
          return [el.offsetWidth, el.offsetHeight, getComputedStyle(el).backgroundColor,
            bg.width, bg.height, bg.borderRadius, bg.backgroundColor];
        });
        assert.deepEqual(feedback, [hit, hit, "rgba(0, 0, 0, 0)", size, size, radius, hover], colorScheme + " " + control);
      }
    }
    for (const id of ["editor", "map", "theme"]) {
      assert.deepEqual(await button(id).evaluate(el => [el.offsetHeight, getComputedStyle(el).borderRadius]), [32, "8px"], id);
    }
    for (const [id, value] of Object.entries({ reply: "answer", user: "user", code: "code",
      table: "|a|\n|---|\n|1|", editor: "a.txt", map: /"projectPath"/, theme: /.+/ })) {
      const control = button(id);
      await control.scrollIntoViewIfNeeded();
      const before = await bounds(control);
      await mode("fail");
      await control.click();
      await state(id, "failed");
      await mode("ok");
      await control.click();
      await state(id, "copied");
      if (typeof value === "string") assert.equal(await last(), value);
      else assert.match(await last(), value);
      const after = await bounds(control);
      assert.equal(after.width, before.width, id);
      assert.equal(after.height, before.height, id);
      for (const {x, y} of [before, after]) assert.ok(Math.max(Math.abs(x), Math.abs(y)) <= 0.51, id + " " + JSON.stringify({x, y}));
      const [duration, curve] = await control.locator(".copy-success").evaluate(e => {
        const css = getComputedStyle(e); return [css.transitionDuration, css.transitionTimingFunction];
      });
      assert.match(duration, /0\.265s/);
      assert.ok(curve.includes("cubic-bezier(0.32, 0.05, 0.18, 1)"));
      assert.deepEqual(await control.locator(".copy-success svg").evaluate(svg => [
        svg.clientWidth, svg.clientHeight, getComputedStyle(svg.querySelector("path")).strokeWidth,
      ]), [16, 16, "1.2px"], id);
      if (id === "editor") assert.equal(await page.locator("#editor [data-copy-state=idle]").count(), 1);
      console.log(id, "PASS", after);
    }
    assert.ok(await page.evaluate(() => window.manual));
    await mode("slow");
    await button("code").click();
    await state("code", "pending");
    await mode("ok");
    await button("code").click();
    await state("code", "copied");
    await page.evaluate(() => window.rejectOld(Error("late rejection")));
    await page.waitForTimeout(1100);
    await button("code").click();
    await page.waitForTimeout(900);
    assert.equal(await button("code").locator("[data-copy-state=copied]").count(), 1);
    await state("code", "idle");

    const notice = page.locator(".copy-notice");
    const fileCopy = async name => {
      await page.locator("#files [data-file-path]").last().click({ button: "right" });
      await page.getByRole("menuitem", { name, exact: true }).click();
    };
    await fileCopy("复制名称");
    await notice.filter({ hasText: "文件名已复制" }).waitFor();
    assert.equal(await last(), "file.txt");
    assert.equal(await notice.evaluate(el => getComputedStyle(el).animationDuration), "0.265s");
    await fileCopy("复制路径");
    await notice.filter({ hasText: "路径已复制" }).waitFor();
    assert.equal(await last(), "/demo/file.txt");
    const selection = page.locator("#selectable");
    const copySelection = async () => {
      await selection.selectText();
      await selection.click({ button: "right" });
      await page.getByRole("menuitem", { name: /^复制/ }).click();
    };
    await mode("fail");
    await copySelection();
    await notice.filter({ hasText: "复制失败" }).waitFor();
    await mode("ok");
    await copySelection();
    await notice.filter({ hasText: "文本已复制" }).waitFor();
    assert.equal(await last(), "选中这段文字");
    assert.equal(await notice.count(), 1);
    await page.waitForTimeout(340);
    const position = await notice.boundingBox();
    assert.ok(Math.abs(position.x + position.width / 2 - 570) < 1);
    assert.equal(Math.round(860 - position.y - position.height), 24);
    await page.screenshot({ path: path.join(output, "notice.png") });
    await notice.waitFor({ state: "detached", timeout: 2200 });

    for (const system of [true, false]) {
      await page.evaluate(sys => {
        window.setMotion({ reduceMotion: sys ? "system" : "on" });
      }, system);
      await page.emulateMedia({
        reducedMotion: system ? "reduce" : "no-preference",
        colorScheme: system ? "light" : "dark",
      });
      await page.waitForFunction(dark => document.documentElement.classList.contains("dark") === dark, !system);
      await page.waitForFunction(() => document.documentElement.dataset.reduceMotion === "true");
      await button("reply").click();
      await state("reply", "copied");
      const motion = e => e.getAnimations({ subtree: true }).map(a => [
        a.animationName || a.transitionProperty, a.effect.getTiming().duration,
        a.effect.target.getAttribute("class"), document.documentElement.dataset.reduceMotion
      ]);
      assert.deepEqual(await button("reply").locator(".copy-indicator").evaluate(motion), []);
      await fileCopy("复制名称");
      await notice.waitFor();
      assert.deepEqual(await notice.evaluate(motion), []);
      await page.screenshot({ path: path.join(output, system ? "os-reduced.png" : "app-reduced.png") });
    }
    assert.deepEqual(errors, []);
    console.log("PASS: retry, delayed failure, repeat, file and selection menus, both motion preferences");
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
