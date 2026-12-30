const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || "playwright");

// Exercise the real plugin, bridge, Channel and Markdown renderer. Only native
// commands are simulated, so the test needs no microphone, credentials or DB.
async function main() {
  const root = path.resolve(__dirname, "..");
  const output = path.join(root, "target/meeting-minutes");
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, "index.html"), `
    <!doctype html><meta charset="utf-8"><div id="root" style="height:100vh"></div>
    <script type="module" src="./fixture.tsx"></script>`);
  fs.writeFileSync(path.join(output, "fixture.tsx"), `
    import React from "react";
    import { createRoot } from "react-dom/client";
    import "/src/styles.css";
    import i18n from "/src/i18n";
    window.setLanguage = language => i18n.changeLanguage(language).then(() => {});
    import { bootstrapTheme } from "/src/theme/themeBootstrap";
    import { RecordingPlugin } from "/src/components/plugins/RecordingPlugin";
    window.applyTheme = bootstrapTheme;
    bootstrapTheme();
    createRoot(document.getElementById("root")).render(<RecordingPlugin />);
  `);
  const { createServer } = await import("vite");
  const server = await createServer({
    root, configFile: false, cacheDir: path.join(output, ".vite"),
    resolve: { alias: { "@": path.join(root, "src") } },
    optimizeDeps: {
      entries: [path.join(output, "index.html")],
      include: ["react-markdown", "remark-gfm", "react-dom"],
    },
    server: { host: "127.0.0.1", port: 0, watch: null },
  });
  let browser;
  try {
    await server.listen();
    const executablePath = [process.env["ProgramFiles(x86)"], process.env.ProgramFiles]
      .filter(Boolean).map(dir => path.join(dir, "Microsoft/Edge/Application/msedge.exe")).find(fs.existsSync);
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    const page = await browser.newPage({ viewport: { width: 480, height: 640 } });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.addInitScript(() => {
      const callbacks = new Map();
      let id = 0;
      window.saved = [];
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
      window.__TAURI_INTERNALS__ = {
        transformCallback(fn) { callbacks.set(++id, fn); return id; },
        unregisterCallback(key) { callbacks.delete(key); },
        async invoke(cmd, args) {
          if (cmd.endsWith("_installed")) return true;
          if (cmd.startsWith("plugin:event|")) return 1;
          if (cmd === "audio_start_recording") return { id: "test", status: "recording" };
          if (cmd === "audio_stop_recording") return { status: "done", duration_ms: 7000, audio_path: "test.wav" };
          if (cmd === "speech_transcribe_file") return ["第一段原文", "第二段原文"].map(text => ({ start_ms: 0, text }));
          if (cmd === "speech_generate_meeting_minutes") {
            const send = callbacks.get(args.onDelta.id);
            send({ index: 0, message: "## 会议摘要\n\n**讨论进度**\n\n" });
            return new Promise((resolve, reject) => {
              window.finish = ok => {
                send({ index: 1, message: "- 后续安排" });
                send({ index: 2, end: true });
                if (ok) resolve("## 会议摘要\n\n**讨论进度**\n\n- 最终安排");
                else reject("生成中断");
              };
            });
          }
          if (cmd === "speech_save_meeting_minutes") return window.saved.push(args);
        },
      };
    });
    await page.goto(server.resolvedUrls.local[0] + "target/meeting-minutes/index.html");
    const button = name => page.getByRole("button", { name, exact: true });
    const nav = page.getByRole("navigation", { name: "会议记录页面" });
    const current = nav.locator("[aria-current=page]");
    await button("开始录音").click();
    for (const lang of require("./test-i18n.cjs").browserLanguages) {
      await page.evaluate(lang => window.setLanguage(lang), lang);
      const labels = require(`../src/locales/${lang}.json`).plugins.recording;
      await button(labels.end).waitFor();
      await page.getByText(labels.live, { exact: true }).waitFor();
    }
    await button("停止录音").click();
    await button("生成会议纪要").click();
    await page.locator("[data-streaming-markdown] h2").waitFor();
    assert.ok(await page.locator("h2").evaluate(el => Number(getComputedStyle(el).fontWeight) >= 600));
    assert.equal(await current.innerText(), "会议纪要");
    assert.equal(await page.locator("strong").innerText(), "讨论进度");
    assert.equal(await page.getByText("第一段原文").count(), 0);
    assert.equal(await button("导出").count(), 0);
    assert.equal(await page.evaluate(() => window.saved.length), 0);
    await button("录音转写").click();
    await page.getByText("第二段原文").waitFor();
    assert.equal(await current.innerText(), "录音转写");
    await button("会议纪要").click();
    await page.evaluate(() => window.finish(true));
    await page.locator("ul > li").filter({ hasText: "最终安排" }).waitFor();
    assert.equal(await page.locator(".markdown-body ul").evaluate(el => getComputedStyle(el).listStyleType), "disc");
    assert.deepEqual(await page.evaluate(() => window.saved), [{
      recordingPath: "test.wav", transcript: "第一段原文\n第二段原文",
      markdown: "## 会议摘要\n\n**讨论进度**\n\n- 最终安排",
    }]);
    await button("导出").click();
    await page.getByText("导出 Word").waitFor();
    await page.getByText("导出 Markdown").waitFor();
    await page.keyboard.press("Escape");
    await button("录音转写").click();
    await button("会议纪要").click();
    await button("重新生成会议纪要").click();
    await page.locator("[data-streaming-markdown] h2").waitFor();
    await page.evaluate(() => window.finish(false));
    await page.locator("ul > li").filter({ hasText: "最终安排" }).waitFor();
    assert.equal(await page.evaluate(() => window.saved.length), 1);
    await page.locator("#message-root").getByText("生成中断").waitFor({ state: "hidden" });
    for (const colorScheme of ["light", "dark"]) {
      await page.emulateMedia({ colorScheme });
      await page.evaluate(() => window.applyTheme());
      assert.equal(await page.locator("html").evaluate(el => el.classList.contains("dark")), colorScheme === "dark");
      assert.equal(await nav.evaluate(el => el.scrollWidth <= el.clientWidth), true);
      await page.locator("#root").screenshot({ path: path.join(output, colorScheme + ".png") });
    }
    assert.deepEqual(errors, []);
    console.log("Meeting minutes streaming, navigation, Markdown, save, export menu and retry recovery passed.");
  } finally {
    await browser?.close();
    await server.close();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
