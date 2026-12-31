// Exercise the Codex-style output projection through the real browser UI.
const assert = require("node:assert/strict");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

async function main() {
  const base = process.env.PROJECT_MAP_TEST_URL || "http://localhost:1420";
  const source = await (await fetch(`${base}/src/main.tsx`)).text();
  const react = /from "([^"\n]+\/react\.js[^"\n]*)"/.exec(source)?.[1];
  const dom = /from "([^"\n]+\/react-dom_client\.js[^"\n]*)"/.exec(source)?.[1];
  const settings = await (await fetch(`${base}/src/components/settings/AppearanceThemeSection.tsx`)).text();
  const theme = /from "([^"\n]+\/ThemeProvider\.tsx[^"\n]*)"/.exec(settings)?.[1];
  assert.ok(react && dom && theme);

  const browser = await chromium.launch({ channel: process.platform === "win32" ? "msedge" : undefined });
  try {
    const page = await browser.newPage({ viewport: { width: 930, height: 780 } });
    page.setDefaultTimeout(12000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("**/__codex-output", route => route.fulfill({
      contentType: "text/html; charset=utf-8",
      body: `<!doctype html><div id="root"></div>
      <script type="module">
        import runtime from "/@react-refresh";
        runtime.injectIntoGlobalHook(window);
        window.$RefreshReg$ = () => {};
        window.$RefreshSig$ = () => type => type;
        window.__vite_plugin_react_preamble_installed__ = true;
      </script><script type="module">
        import React from ${JSON.stringify(react)};
        import ReactDOM from ${JSON.stringify(dom)};
        import "/src/styles.css"; import "/src/i18n.ts"; import "/src/icons.ts";
        import {ThemeProvider} from ${JSON.stringify(theme)};
        import {ChatTimeline} from "/src/components/chat-timeline/ChatTimeline.tsx";
        import {MarkdownText} from "/src/components/MarkdownText.tsx";
        const h = React.createElement;
        const user = {role:"user", id:"u", content:"检查输出结构"};
        const typed = [
          {kind:"reasoning", text:"先检查项目结构"},
          {kind:"text", text:"我正在读取相关文件。"},
          {kind:"tool", timelineId:"tool-1", tool:{name:"read_file", call_id:"tool-1", args:'{"path":"src/App.tsx"}', status:"ok", output:"export default App"}},
          {kind:"text", text:"检查完成，下面是结果。", phase:"final"}
        ];
        const legacy = [
          {kind:"reasoning", text:"旧消息的思考记录"},
          {kind:"text", text:"旧消息最终回答"}
        ];
        function rows(mode) {
          const turn = {id: mode, phase:"settled", generation:0};
          return [user, {role:"assistant", id:mode, content: mode === "legacy" ? "旧消息最终回答" : "", parts:mode === "legacy" ? legacy : typed, turn}];
        }
        function Fixture() {
          const [mode, setMode] = React.useState("typed");
          window.setMode = setMode;
          if (typeof mode === "object") return h(MarkdownText, mode);
          return h(ChatTimeline, {messages:rows(mode), onResend(){}, busy:false});
        }
        ReactDOM.createRoot(document.getElementById("root")).render(h(ThemeProvider, {}, h(Fixture)));
      </script>`,
    }));

    await page.goto(`${base}/__codex-output`);
    const timeline = page.locator("[data-timeline-root]");
    await timeline.locator('[data-codex-item="agentMessage"][data-codex-phase="final"]').waitFor();

    const finalItem = timeline.locator('[data-codex-item="agentMessage"][data-codex-phase="final"]');
    assert.equal(await finalItem.count(), 1, "typed final answer should be a single final item");
    assert.match(await timeline.innerText(), /检查完成，下面是结果/);

    const processToggle = timeline.locator("[data-process-toggle]");
    await processToggle.waitFor();
    assert.equal(await processToggle.getAttribute("aria-expanded"), "false", "settled work should start collapsed");
    await processToggle.click();
    assert.equal(await processToggle.getAttribute("aria-expanded"), "true", "work summary should expand the process");
    assert.equal(await timeline.locator('[data-codex-item="tool"]').count(), 1, "tool should keep its own item type");
    assert.equal(await timeline.locator('[data-codex-item="reasoning"]').count(), 1, "reasoning should keep its own item type");
    await timeline.locator('[data-codex-item="tool"] button').waitFor();

    const copyButton = timeline.locator(".turn-footer-actions").getByRole("button", { name: /复制回答|Copy answer/ });
    assert.equal(await copyButton.count(), 1, "final answer should expose the footer copy action");

    await page.evaluate(() => window.setMode("legacy"));
    await timeline.getByText("旧消息最终回答", { exact: true }).waitFor();
    const legacyFinal = timeline.locator('[data-codex-item="agentMessage"][data-codex-phase="final"]');
    await legacyFinal.filter({ hasText: "旧消息最终回答" }).waitFor();
    assert.equal(await legacyFinal.count(), 1, "legacy parts without phase should infer the final answer");
    assert.equal(await timeline.locator('[data-codex-item="agentMessage"][data-codex-phase="commentary"]').count(), 0, "legacy final should not remain commentary");

    // A semantic DOM alone does not catch Tailwind resetting lists, headings and quotes.
    const text = [
      "### 文件清单", "已整理以下文件。", "- 文档\n  - 子目录\n- 图片",
      "1. 打开文件\n2. 保存副本", "> 请保留原文件。", "---",
      "### 结果", "**完成**，*请检查*，~~旧版~~", "- [x] 已验证",
    ].join("\n\n");
    for (const scheme of ["dark", "light"]) {
      await page.emulateMedia({ colorScheme: scheme });
      await page.waitForFunction(dark => document.documentElement.classList.contains("dark") === dark, scheme === "dark");
      for (const streaming of [true, false]) {
        await page.evaluate(props => window.setMode(props), { text, streaming });
        const body = page.locator(streaming ? ".markdown-body[data-streaming-markdown]" : ".markdown-body:not([data-streaming-markdown])");
        await body.locator("h3").first().waitFor();
        const style = (tag, property) => body.locator(tag).first().evaluate((node, key) => getComputedStyle(node)[key], property);
        assert.ok(parseFloat(await style("h3", "fontSize")) > parseFloat(await style("p", "fontSize")));
        assert.ok(Number(await style("h3", "fontWeight")) >= 600);
        assert.equal(await style("h3", "marginTop"), "0px");
        assert.ok(parseFloat(await style("p", "marginBottom")) > 0);
        assert.equal(await style("ul > li", "listStyleType"), "disc");
        assert.equal(await style("ul ul > li", "listStyleType"), "circle");
        assert.equal(await style("ol > li", "listStyleType"), "decimal");
        assert.ok(parseFloat(await style("ul", "paddingInlineStart")) > 0);
        assert.ok(parseFloat(await style("blockquote", "borderInlineStartWidth")) > 0);
        assert.equal(await style("li.task-list-item", "listStyleType"), "none");
        assert.ok(Number(await style("strong", "fontWeight")) >= 600);
        assert.equal(await style("em", "fontStyle"), "italic");
        assert.equal(await style("del", "textDecorationLine"), "line-through");
      }
    }
    for (const [source, tag, expected] of [
      ["1) 第一项\n2) 第二项", "ol", "第一项"],
      ["前文\n\n---\n\n后文", "hr", "后文"],
      [">引用内容", "blockquote", "引用内容"],
    ]) {
      await page.evaluate(text => window.setMode({ text }), source);
      await page.locator(".markdown-body").filter({ hasText: expected }).locator(tag).waitFor();
    }
    assert.deepEqual(errors, []);
    console.log("Codex output items, disclosure, copy action, legacy inference and Markdown typography passed");
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
