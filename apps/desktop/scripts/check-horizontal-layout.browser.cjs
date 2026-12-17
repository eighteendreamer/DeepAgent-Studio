// Exercise the real desktop routes with isolated IPC data and browser layout measurements.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

async function main() {
  const root = path.resolve(__dirname, "..");
  const output = path.join(root, "target/horizontal-layout");
  fs.mkdirSync(output, { recursive: true });
  const index = path.join(output, "index.html");
  fs.writeFileSync(index, '<!doctype html><html lang="zh"><meta charset="utf-8"><link rel="icon" href="data:,"><div id="root"></div><script type="module" src="./fixture.tsx"></script></html>');
  fs.writeFileSync(path.join(output, "fixture.tsx"), `
    import React from "react";
    import { createRoot } from "react-dom/client";
    import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
    import "/src/i18n";
    import "/src/icons";
    import "/src/styles.css";
    import { ThemeProvider } from "/src/theme/ThemeProvider";
    import { App } from "/src/App";

    localStorage.setItem("onboarding_complete", "true");
    localStorage.setItem("i18nextLng", "zh");
    mockWindows("main");
    const project = { name: "LongProjectName_".repeat(7), path: "D:/fixture/project", pinned: true, session_count: 1 };
    const summary = { id: "layout-session", project: project.name, title: "Layout session", mode: "normal",
      created_at: 1, updated_at: 1, ended: true, pinned: true };
    const provider = { id: "fixture", channel: "Fixture", logo: "", websiteUrl: "", modelUrl: "https://fixture.invalid",
      protocol: "responses", balanceKind: "none", enabled: true, hasApiKey: true, revision: 1 };
    const model = { providerId: provider.id, providerChannel: provider.channel, providerLogo: "", modelUrl: provider.modelUrl,
      modelName: "layout-model", displayName: "LongModelDisplayName_".repeat(6), protocol: "responses",
      contextWindow: 128000, effectiveContextWindow: 128000, outputLimit: 8192, active: true,
      thinkingLevels: ["off", "low", "high"], thinkingDistinct: ["off", "low", "high"],
      thinkingDisable: true, reasoningEffort: "high", effectiveReasoningEfforts: { high: "high" } };
    const plugin = { id: "layout-plugin", name: "layout-plugin", display_name: "Layout plugin", description: "Fixture",
      origin: "local", keywords: [], capabilities: [], installed: true, enabled: true, available: true,
      skill_count: 0, mcp_server_count: 0, hook_count: 0, output_style_count: 0, required_by: [] };
    const tableRow = cell => "| " + Array(18).fill(cell).join(" | ") + " |";
    const fence = String.fromCharCode(96).repeat(3);
    const answer = [
      "https://example.test/" + "a".repeat(450),
      [tableRow("Header"), tableRow("---"), tableRow("Value")].join("\\n"),
      [fence + "text", "b".repeat(450), fence].join("\\n"),
    ].join("\\n\\n");
    mockIPC(command => {
      switch (command) {
        case "get_settings": return { configured: true, sandbox_mode: "none" };
        case "active_project": return project.path;
        case "list_projects": return [project];
        case "list_sessions": return [summary];
        case "session_detail": return {
          summary, project_path: project.path, timeline: [],
          stats: { event_count: 0, messages: 2, tool_calls: 0, tool_successes: 0, tool_failures: 0, duration_ms: 0 },
          conversation: [{ role: "user", content: "Layout check", parts: [] },
            { role: "assistant", content: answer, parts: [{ kind: "text", text: answer }] }],
        };
        case "ssh_list_connections": return [{ id: "layout-ssh", name: "Fixture SSH", host: "audit.invalid",
          port: 22, username: "fixture", auth_type: "key", status: "connected" }];
        case "list_plugins": return [plugin, { ...plugin, id: "layout-plugin-2", display_name: "Second layout plugin" }];
        case "harness_providers_list": return [provider];
        case "harness_active_models": case "harness_models_list": return [model];
        case "harness_model_selection": return model;
        case "get_active_permission_preset": return "full_access";
        case "get_permission_preset_visibility": return { default_enabled: true, auto_review_enabled: true, full_access_enabled: true };
        case "composer_initialize": return { protocol_version: 1,
          preferences: { revision: 1, follow_up_behavior: "queue", long_text_protection: false } };
        case "get_usage_statistics": return [];
        case "get_sidebar_preferences": return { version: 1, revision: 0, sections: [], unread: {},
          session_sections: {}, default_open_target: "start" };
        default: return /^(list_|kb_)/.test(command) ? [] : null;
      }
    }, { shouldMockEvents: true });
    createRoot(document.getElementById("root")!).render(<ThemeProvider><App /></ThemeProvider>);
  `);

  const { build, preview } = await import("vite");
  const outDir = path.join(output, "dist");
  if (!process.argv.includes("--reuse-build")) {
    await build({ root, configFile: false, base: "./", logLevel: "error",
      build: { outDir, copyPublicDir: false, reportCompressedSize: false, rollupOptions: { input: index } } });
  }
  const server = await preview({ root, configFile: false, build: { outDir },
    preview: { host: "127.0.0.1", port: 0 } });
  let browser, page;
  try {
    browser = await chromium.launch({ headless: true, ...(process.env.UI_AUDIT_BROWSER
      ? { executablePath: process.env.UI_AUDIT_BROWSER }
      : { channel: process.platform === "win32" ? "msedge" : undefined }) });
    page = await browser.newPage({ viewport: { width: 1150, height: 850 },
      reducedMotion: process.env.UI_AUDIT_ANIMATE ? "no-preference" : "reduce" });
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    const origin = server.resolvedUrls.local[0];
    await page.route("**/*", route => route.request().url().startsWith(origin) ? route.continue() : route.abort());
    await page.goto(origin + "target/horizontal-layout/index.html");
    const viewport = width => page.setViewportSize({ width, height: 850 });
    const widthFits = locator => locator.evaluate(node => node.scrollWidth <= node.clientWidth + 1);
    const layoutSettled = condition => page.waitForFunction(condition);
    if (process.argv.includes("--customize-only")) {
      await checkCustomize(page, viewport);
      assert.deepEqual(errors, []);
      console.log("PASS: customize navigation, history, collapsed and compact layouts");
      return;
    }
    const title = page.locator('[data-surface="start"] h1');
    const sidebarToggle = page.locator("[data-workbench-sidebar-toggle]");
    const paneSelector = '.workbench-panel-split > [id$="-conversation"]';
    await layoutSettled(() => document.querySelector('[data-surface="start"] h1')?.textContent.includes("LongProjectName_"));
    await sidebarToggle.click();
    await layoutSettled(() => document.querySelector('.workbench-panel-split > [id$="-workspace"]').getBoundingClientRect().width >= 279);

    assert.ok(await title.evaluate(h => h.offsetWidth <= h.parentElement.clientWidth), "project title fits its column");
    const toolbar = page.locator(".composer-toolbar");
    assert.equal(await toolbar.evaluate(node => getComputedStyle(node).flexWrap), "wrap", "toolbar uses the pane width");
    assert.ok(await widthFits(toolbar), "composer controls fit with both side panels open");

    const footer = page.locator('[data-app-surface="composer-footer"]');
    await footer.getByRole("button", { name: "本地模式", exact: true }).click();
    const remote = footer.getByRole("button", { name: "远程模式", exact: true });
    const selectedMode = footer.getByRole("button", { name: /Fixture SSH/ });
    const connectionRow = page.locator('[data-menu-item="layout-ssh"]');
    await remote.hover();
    await connectionRow.waitFor();
    assert.equal(await remote.locator(".lucide-component").count(), 1);
    assert.notEqual(await page.evaluate(() => localStorage.getItem("envMode")), "remote", "hover only previews connections");
    await connectionRow.hover();
    await footer.getByRole("button", { name: "本地模式", exact: true }).hover();
    await connectionRow.waitFor({ state: "hidden" });
    await page.mouse.move(0, 0);
    await remote.focus();
    await remote.press("Enter");
    await connectionRow.waitFor();
    await page.waitForFunction(() => document.activeElement?.matches('[data-menu-item="layout-ssh"]'));
    await page.keyboard.press("Enter");
    assert.equal(await page.evaluate(() => localStorage.getItem("ssh_connection_id")), "layout-ssh");
    await selectedMode.locator(".lucide-component").waitFor();
    await selectedMode.click();
    await remote.click();
    await connectionRow.hover();
    await page.waitForFunction(selector => {
      const pane = document.querySelector(selector)?.getBoundingClientRect();
      const popup = document.querySelector('[data-app-surface="composer-footer"] [data-morph-panel]')?.getBoundingClientRect();
      const item = document.querySelector('[data-menu-item="layout-ssh"]');
      const rect = item?.getBoundingClientRect();
      const remoteRow = document.querySelector('[data-menu-item="remote"]')?.getBoundingClientRect();
      return pane && popup && rect && remoteRow && popup.left >= pane.left && popup.right <= pane.right
        && rect.left > popup.right && rect.right <= window.innerWidth && rect.bottom <= window.innerHeight
        && rect.top >= remoteRow.top && rect.top <= remoteRow.bottom + 8
        && item.contains(document.elementFromPoint((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2));
    }, paneSelector);
    await page.screenshot({ path: path.join(output, "start.png") });
    await connectionRow.click();
    await connectionRow.waitFor({ state: "hidden" });

    await page.locator('[data-session-id="layout-session"] .sidebar-session-trigger').first().click();
    const chat = page.locator("[data-chat-scroll]");
    await chat.locator('a[href^="https://example.test/"]').waitFor();
    await page.getByRole("button", { name: "环境信息", exact: true }).click();
    const chatMode = page.getByRole("button", { name: /远程模式.*Fixture SSH/ });
    await chatMode.click();
    const chatRemote = page.getByRole("button", { name: "远程模式", exact: true });
    await chatRemote.click();
    await page.getByRole("menuitem", { name: /Fixture SSH/ }).waitFor();
    await page.screenshot({ path: path.join(output, "chat-environment.png") });
    assert.equal(await page.getByText("已有 SSH 连接", { exact: true }).count(), 0);
    assert.equal(await chatMode.locator(".lucide-component").count(), 1);
    assert.equal(await chatRemote.locator(".lucide-component").count(), 1);
    await chat.click();
    assert.ok(await widthFits(chat), "a long Markdown URL fits the conversation scroll area");
    assert.ok(await chat.locator("[data-markdown-table] table").evaluate(table => {
      const scroll = table.parentElement;
      return scroll.scrollWidth > scroll.clientWidth;
    }), "wide Markdown tables scroll inside their own surface");
    const code = chat.locator(".markdown-code-surface code");
    await code.waitFor();
    assert.ok(await code.evaluate(block => {
      for (let node = block; node && !node.classList.contains("markdown-code-surface"); node = node.parentElement) {
        if (node.scrollWidth > node.clientWidth && getComputedStyle(node).overflowX === "auto") return true;
      }
      return false;
    }), "long code lines scroll within the code block");
    await sidebarToggle.click();
    await layoutSettled(() => document.querySelector('.workbench-panel-split > [id$="-workspace"]').getBoundingClientRect().width >= 279);
    assert.ok(await widthFits(chat), "the conversation still fits after opening the right sidebar");
    assert.ok(await widthFits(toolbar), "chat composer actions fit after opening the right sidebar");

    const divider = page.locator('#app-directory-panel + [role="separator"]');
    await divider.press("End");
    await layoutSettled(() => document.querySelector("#app-directory-panel").getBoundingClientRect().width > 355);
    await page.locator('.app-navigation-bottom button[aria-label="设置"]').click();
    await page.locator('[data-menu-item="settings"]').click();
    await page.locator('[data-cat="models"]').click();
    const model = page.locator('[data-model-name="layout-model"]');
    await model.waitFor();
    for (const width of [951, 900, 1150]) {
      await viewport(width);
      assert.ok(await model.evaluate(row => row.scrollWidth <= row.clientWidth + 1 && row.firstElementChild.clientWidth >= 64),
        `model name and actions fit at viewport ${width}`);
      assert.ok(await page.locator(".models-table-header").evaluate(header => {
        const row = header.parentElement.querySelector("[data-model-name]");
        return Array.from(header.children).every((cell, index) => {
          const other = row.children[index];
          return Math.abs(cell.getBoundingClientRect().x - other.getBoundingClientRect().x) <= 1;
        });
      }), `model header and rows align at viewport ${width}`);
    }
    await page.screenshot({ path: path.join(output, "models.png") });

    await viewport(951);
    await page.locator('[data-nav="other"]').click();
    await page.locator('[data-nav-surface="automation"]').waitFor();
    await page.keyboard.press("Escape");
    await page.locator('[data-nav="customize"]').click();
    const list = page.locator(".plugin-list-grid").first();
    await list.getByText("Layout plugin", { exact: true }).waitFor();
    const columns = () => list.evaluate(grid => getComputedStyle(grid).gridTemplateColumns.split(" ").length);
    assert.equal(await columns(), 1);
    await viewport(1280);
    assert.equal(await columns(), 2);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 1280);
    await checkCustomize(page, viewport);
    assert.deepEqual(errors, []);
    console.log("PASS: pane bounds, composer wrapping, SSH flyout placement and selection, Markdown scrolling, model columns and plugin grid");
  } catch (error) {
    await page?.screenshot({ path: path.join(output, "failure.png") });
    throw error;
  } finally {
    await browser?.close();
    await new Promise((resolve, reject) => server.httpServer.close(error => error ? reject(error) : resolve()));
  }
}

async function checkCustomize(page, viewport) {
  const customize = page.locator('.app-navigation-rail [data-nav="customize"]');
  const routes = page.locator('#app-context-sidebar nav [data-nav]');
  const skills = page.locator('[data-surface="skills"] h1');
  const plugins = page.locator('[data-surface="plugins"] h1');
  await page.locator('[data-nav="other"]').click();
  await page.locator('[data-nav-surface="automation"]').waitFor();
  assert.equal(await page.locator('[data-nav-surface="plugins"]').count(), 0);
  await page.keyboard.press("Escape");
  await customize.click();
  await plugins.waitFor();
  const positions = () => page.locator("[data-customize-page]:visible").evaluate(root =>
    ["h1", "[role=group]", "input[type=search]", "h2"].map(selector => {
      const rect = root.querySelector(selector).getBoundingClientRect();
      return [rect.x, rect.y, rect.height];
    }));
  const pluginLayout = await positions();
  await page.getByRole("button", { name: "添加插件", exact: true }).click();
  await page.getByRole("menuitem", { name: "目录安装" }).waitFor();
  await page.getByRole("menuitem", { name: "Zip 安装" }).waitFor();
  await page.getByRole("menuitem", { name: "创建" }).waitFor();
  await page.keyboard.press("Escape");
  assert.deepEqual(await routes.allTextContents(), ["插件", "技能"]);
  assert.equal(await routes.first().getAttribute("aria-current"), "page");
  assert.equal(await page.locator('#app-context-sidebar [data-session-id]').count(), 0);
  await routes.last().click();
  await skills.waitFor();
  assert.deepEqual(await positions(), pluginLayout, "plugin and skill headers, search and section titles align");
  assert.equal(await routes.last().getAttribute("aria-current"), "page");
  assert.equal(await customize.getAttribute("aria-current"), "page");
  await page.locator('.app-titlebar button[aria-label="返回"]').click();
  await plugins.waitFor();
  await page.locator('.app-titlebar button[aria-label="前进"]').click();
  await skills.waitFor();
  await page.locator('#app-context-sidebar button[aria-label="收起侧边栏"]').click();
  await page.waitForFunction(() => document.querySelector("#app-directory-panel").getBoundingClientRect().width < 1);
  await customize.click();
  await routes.first().click();
  await plugins.waitFor();
  await viewport(700);
  await page.waitForFunction(() => window.matchMedia("(max-width: 740px)").matches);
  const compactLayout = await positions();
  await customize.click();
  await routes.last().click();
  await skills.waitFor();
  await page.waitForFunction(() => !document.querySelector(".app-main-surface").inert);
  assert.deepEqual(await positions(), compactLayout, "compact toolbars wrap at the same width");
}

main().catch(error => { console.error(error); process.exitCode = 1; });
