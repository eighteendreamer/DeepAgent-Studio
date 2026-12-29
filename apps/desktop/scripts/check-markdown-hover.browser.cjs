const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");

// Run against the desktop Vite server. Keep the clipboard and link destination in the fixture.
async function main() {
  const base = process.env.DESKTOP_UI_URL || "http://127.0.0.1:1420";
  const dir = path.resolve(__dirname, "../target/markdown-hover");
  fs.mkdirSync(dir, {recursive: true});
  const file = "D:/project/" + "long".repeat(32) + "/main.ts:12";
  const url = "https://example.org/docs";
  const text = "[源文件](" + file + ") · [项目文档](" + url + ")\n\n```ts\nconst demo = 1;\n```";
  fs.writeFileSync(path.join(dir, "fixture.html"), '<!doctype html><meta charset="utf-8"><body class="bg-bg-base text-text-base"><main id="root" style="padding:64px"></main><script type="module" src="./fixture.tsx?run=' + Date.now() + '"></script></body>');
  fs.writeFileSync(path.join(dir, "fixture.tsx"), `
    import React from "react";
    import { createRoot } from "react-dom/client";
    import "/src/i18n.ts";
    import "/src/styles.css";
    import { bootstrapTheme } from "/src/theme/themeBootstrap";
    import { ThemeProvider } from "/src/theme/ThemeProvider";
    import UserMarkdownBody from "/src/components/UserMarkdownBody";
    bootstrapTheme();
    window.links = [];
    Object.defineProperty(navigator, "clipboard", {value: {writeText: async text => { window.copied = text; }}});
    createRoot(document.querySelector("#root")).render(
      <ThemeProvider><UserMarkdownBody inline={false} text={${JSON.stringify(text)}} onOpenUrl={value => window.links.push(value)}/></ThemeProvider>
    );
  `);
  const browser = await chromium.launch({channel: process.env.BROWSER_CHANNEL || "msedge", headless: true});
  try {
    for (const colorScheme of ["light", "dark"]) {
      const page = await browser.newPage({colorScheme, viewport: {width: 760, height: 420}});
      const errors = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.goto(base + "/target/markdown-hover/fixture.html");
      const source = page.getByRole("button", {name: file, exact: true}).filter({hasText: "源文件"});
      const docs = page.getByRole("link", {name: "项目文档", exact: true});
      const copy = page.getByRole("button", {name: "复制代码", exact: true});
      await source.waitFor();
      assert.equal(await page.locator("html").evaluate(el => el.classList.contains("dark")), colorScheme === "dark");
      for (const [trigger, expected] of [[source, file], [docs, url], [copy, "复制代码"]]) {
        assert.equal(await trigger.getAttribute("title"), null);
        await trigger.hover();
        const hint = page.locator('[data-slot="hover-card-content"]').filter({hasText: expected});
        await hint.waitFor();
        assert.equal(await hint.textContent(), expected);
        assert.ok(await hint.evaluate(el => el.scrollWidth <= el.clientWidth));
        if (trigger === source) await page.screenshot({path: path.join(dir, colorScheme + ".png")});
        await page.mouse.move(16, 16, {steps: 10});
        await hint.waitFor({state: "hidden", timeout: 3000});
      }
      for (const trigger of [source, docs, copy]) {
        await page.keyboard.press("Tab");
        assert.ok(await trigger.evaluate(el => el === document.activeElement));
        await page.keyboard.press("Enter");
      }
      assert.deepEqual(await page.evaluate(() => window.links), [file, url]);
      assert.equal(await page.evaluate(() => window.copied), "const demo = 1;");
      await copy.locator('[data-copy-state="copied"]').waitFor();
      assert.ok(await copy.evaluate(el => el === document.activeElement));
      assert.deepEqual(errors, []);
      await page.close();
      console.log(colorScheme, "Markdown hover, link actions, focus order and copy passed");
    }
  } finally {
    await browser.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
