// Exercise the real desktop routes with isolated IPC data and browser layout measurements.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

async function checkSelectedRow(row) {
  const retained = await row.evaluate(item => {
    const active = item.parentElement.querySelector(".ui-active-highlight");
    const hover = item.parentElement.querySelector(".ui-hover-highlight");
    if (!active || !hover || getComputedStyle(active).backgroundColor === getComputedStyle(hover).backgroundColor) return false;
    const selected = active.getBoundingClientRect();
    const current = item.getBoundingClientRect();
    return selected.height > 0 && Math.abs(selected.top - current.top) < 1 &&
      Math.abs(selected.height - current.height) < 1;
  });
  assert.ok(retained, "Hover and keyboard focus leave the stronger highlight on the selected row");
}

async function checkToolbar(page) {
  const target = (group, button) => ({group, button});
  const icons = page.locator([
    ".app-titlebar button > svg", ".app-navigation-rail .app-navigation-button > svg",
    ".app-conversation-sidebar .sidebar-main-icon", ".sidebar-project-row > svg.lucide",
    ".studio-workbench-actions button > svg", ".composer-toolbar button > svg.lucide",
    ".studio-start-tray [data-toolbar-menu-trigger] svg", ".studio-start-tray [data-balance-trigger] > svg",
  ].join(", ")).filter({ visible: true });
  const mismatched = await icons.evaluateAll(nodes => nodes.flatMap(icon => {
    const { width, height } = icon.getBoundingClientRect();
    const size = icon.classList.contains("lucide-chevron-down") ? 14 : 16;
    return width === size && height === size ? [] : [[icon.getAttribute("class"), width, height]];
  }));
  assert.deepEqual(mismatched, [], "desktop actions use 16px icons and 14px disclosure arrows");
  const strokes = await page.locator("svg.lucide:visible, svg[data-line-icon]:visible").evaluateAll(nodes =>
    nodes.flatMap(icon => Array.from(icon.querySelectorAll("path, circle, rect, line, polyline, polygon, ellipse"))
      .filter(shape => !shape.closest("mask") && getComputedStyle(shape).stroke !== "none")
      .map(shape => {
        const style = getComputedStyle(shape);
        const matrix = shape.getScreenCTM();
        const scale = style.vectorEffect === "non-scaling-stroke" ? 1 : Math.hypot(matrix.a, matrix.b);
        return { name: icon.getAttribute("class"), size: icon.getBoundingClientRect().width,
          weight: parseFloat(style.strokeWidth) * scale };
      })));
  for (const size of [14, 16]) assert.ok(strokes.some(s => s.size === size), "missing " + size + "px sample");
  assert.deepEqual(strokes.filter(s => Math.abs(s.weight - 1.2) > 0.001), [], "line icons keep a 1.2px stroke");
  const controls = [
    target(".app-titlebar-navigation", ".app-titlebar-button"),
    target(".app-titlebar-navigation", ".app-titlebar-stars"),
    target(".app-navigation-items", '[data-nav="search"]'),
    target(".app-navigation-bottom", "[data-feedback-open]"),
    target(".app-navigation-bottom", "button[aria-expanded]"),
  ];
  for (const control of controls) {
    const region = page.locator(control.group);
    const button = region.locator(control.button).first();
    await button.hover();
    await page.waitForFunction(({group, button}) => {
      const region = document.querySelector(group);
      const bounds = region.querySelector(button).getBoundingClientRect();
      const highlight = region.querySelector(".ui-hover-highlight");
      const rect = highlight.getBoundingClientRect();
      return Number(getComputedStyle(highlight).opacity) === 1 &&
        ["left", "top", "width", "height"].every(key => Math.abs(bounds[key] - rect[key]) < 1);
    }, control);
    if (control.group === ".app-navigation-items") await checkSelectedRow(region.locator('[aria-current="page"]'));
    const icon = await button.locator("svg").first().boundingBox();
    assert.deepEqual([icon.width, icon.height], [16, 16], control.button);
    const highlight = region.locator(".ui-hover-highlight");
    assert.equal(await highlight.evaluate(node => getComputedStyle(node).borderRadius), "12px", control.button);
    assert.equal(await highlight.evaluate(node => getComputedStyle(node).transform), "none");
    const before = await button.boundingBox();
    await page.mouse.down();
    try {
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      assert.deepEqual(await button.boundingBox(), before, control.button + " stays in place while pressed");
      assert.equal(await button.evaluate(node => getComputedStyle(node).scale), "none");
      assert.equal(await button.evaluate(node => getComputedStyle(node).transform), "none");
    } finally {
      // Releasing away from the trigger avoids invoking a native command.
      await page.mouse.move(500, 450);
      await page.mouse.up();
      await page.keyboard.press("Escape");
    }
  }
  await page.mouse.move(500, 450);
  await page.waitForFunction(() =>
    getComputedStyle(document.querySelector(".app-navigation-bottom .ui-hover-highlight")).opacity === "0");
}

async function checkPickerSpacing(first, second, label) {
  const upper = await first.boundingBox(), lower = await second.boundingBox();
  assert.ok(Math.abs(lower.y - upper.y - upper.height - 4) < 1, label + " stay 4px apart");
}

async function checkProjectMenu(page, viewport) {
  const tray = page.locator('.studio-start-tray');
  const trigger = tray.locator('[data-toolbar-menu-trigger]').first();
  const panel = tray.locator('.studio-project-picker');
  const add = panel.locator('[data-menu-item="__add__"]');
  const none = panel.locator('[data-menu-item="__none__"]');
  const current = panel.locator('[data-menu-item="D:/fixture/project"]');
  const background = row => row.evaluate(async button => {
    await Promise.all(button.getAnimations().map(animation => animation.finished));
    return getComputedStyle(button).backgroundColor;
  });
  for (const width of [1440, 768, 375]) {
    await viewport(width);
    await trigger.waitFor();
    await tray.locator('[data-balance-trigger]').waitFor();
    assert.ok(await tray.evaluate(node => {
      const bounds = node.getBoundingClientRect();
      return node.scrollWidth <= node.clientWidth + 1 &&
        [...node.querySelectorAll('[data-toolbar-menu-trigger], [data-balance-trigger]')].every(button => {
          const rect = button.getBoundingClientRect();
          return rect.width > 0 && rect.left >= bounds.left - 1 && rect.right <= bounds.right + 1;
        });
    }), "project, environment and balance stay inside the tray at " + width);
    const before = await trigger.boundingBox();
    const padding = await trigger.evaluate(node => {
      const style = getComputedStyle(node);
      return [style.paddingInlineStart, style.paddingInlineEnd].map(parseFloat);
    });
    assert.ok(padding[0] >= 8 && padding[0] === padding[1], "project control has room on both sides");
    await trigger.click();
    const search = panel.locator('input');
    await current.waitFor();
    await none.hover();
    assert.equal(await current.getAttribute("aria-pressed"), "true", "hover never selects another project");
    await checkPickerSpacing(add, none, "project actions at " + width);
    await search.fill("unknown-folder");
    await panel.getByRole("status").waitFor();
    assert.equal(await panel.getByRole("separator").count(), 1);
    await search.fill("d:/fixture");
    await search.press("ArrowDown");
    await panel.locator('[data-menu-item="D:/fixture/project"]:focus').waitFor();
    await page.keyboard.press("Escape");
    await panel.waitFor({ state: "detached" });
    assert.ok(await trigger.evaluate(node => document.activeElement === node), "Esc restores project focus");
    assert.deepEqual(await trigger.boundingBox(), before, "project trigger does not shift");
  }

  await trigger.click();
  await none.click();
  await panel.waitFor({ state: "detached" });
  await trigger.click();
  await none.locator(".lucide-check").waitFor();
  await page.mouse.move(0, 0);
  const selected = await background(none), idle = await background(add);
  await none.hover();
  const selectedHover = await background(none);
  assert.notEqual(selectedHover, selected, "the selected no-project row responds to hover");
  await add.hover();
  const hovered = await background(add);
  assert.notEqual(hovered, idle, "add project responds to hover");
  assert.equal(hovered, selectedHover, "project choices share hover feedback");
  assert.equal(await background(none), selected, "the no-project row returns to its resting color");
  assert.ok(await none.locator(".lucide-check").isVisible());
  assert.equal(await none.getAttribute("aria-pressed"), "true");
  await current.click();
  await panel.waitFor({ state: "detached" });
}

async function checkComposerTools(page, viewport) {
  const composer = page.locator('.studio-start .composer-frame');
  const input = composer.locator('.composer-textarea');
  const trigger = composer.locator('[data-composer-tools-trigger]');
  const root = page.locator('[data-composer-tools="root"]');
  const draft = "保留这段未发送的草稿";
  await input.fill(draft);
  for (const width of [1440, 768, 375]) {
    await viewport(width);
    await trigger.click();
    await root.waitFor();
    const frame = await composer.boundingBox();
    const menu = await root.boundingBox();
    assert.ok(Math.abs(menu.x - frame.x) <= 1 && Math.abs(menu.width - frame.width) <= 1,
      "tools align with the composer at " + width);
    await checkPickerSpacing(root.locator('[data-tool-action="slash"]'), root.locator('[data-tool-action="web"]'), "tool choices");
    for (const branch of ["mention", "slash"]) {
      const child = page.locator('[data-composer-tools="' + branch + '"]');
      await root.locator('[data-tool-action="' + branch + '"]').click();
      await child.waitFor();
      assert.equal(await input.inputValue(), draft, "opening " + branch + " preserves the draft");
      await page.keyboard.press("Escape");
      await child.waitFor({state: "hidden"});
      await root.waitFor();
    }
    await page.keyboard.press("Escape");
    await root.waitFor({state: "hidden"});
    assert.equal(await input.inputValue(), draft, "dismissing tools never inserts a token");
  }
  await input.fill("");
}

async function checkModelMenu(page, viewport) {
  const shell = page.locator('.morph-menu-shell').filter({ has: page.locator('[data-model-label]') });
  const button = shell.locator('.morph-menu-compact button');
  const panel = shell.locator('[data-morph-panel]');
  const picker = panel.locator('[data-model-picker]');
  const effort = panel.locator('[data-model-effort]');
  for (const width of [1440, 768, 375]) {
    await viewport(width);
    await button.waitFor();
    await button.hover();
    const before = await button.boundingBox();
    await button.click();
    await panel.waitFor();
    const samples = await panel.evaluate(async node => {
      const records = [];
      const frame = node.closest('.composer-frame');
      for (let i = 0; i < 12; i++) {
        await new Promise(resolve => requestAnimationFrame(resolve));
        const b = node.getBoundingClientRect(), boundary = frame.getBoundingClientRect();
        const style = getComputedStyle(node);
        records.push({
          x:b.x, y:b.y, width:b.width, height:b.height, transform:style.transform, radius:style.borderRadius,
          fits:b.left >= boundary.left - 1 && b.right <= boundary.right + 1 && b.top >= 0 && b.bottom <= innerHeight,
        });
      }
      return records;
    });
    assert.ok(samples.every(sample => sample.fits && sample.transform === "none" && sample.radius === "16px"));
    assert.equal(new Set(samples.map(sample => JSON.stringify(sample))).size, 1, "model popup stays still");
    assert.deepEqual(await button.boundingBox(), before, "opening keeps the trigger in its layout slot");
    assert.equal(await page.locator('[data-model-more], [data-model-submenu]').count(), 0);
    const frameWidth = await panel.evaluate(node => node.closest('.composer-frame').getBoundingClientRect().width);
    assert.ok(Math.abs(samples[0].width - Math.min(356, frameWidth, width - 24)) <= 1);
    await picker.waitFor();
    assert.equal(await picker.getByRole("group", { name: "Fixture" }).count(), 1);
    assert.equal(await picker.locator('[data-model-provider], [role="tab"], input').count(), 0,
      "a single model needs no provider headings, filter tabs or search field");
    assert.equal((await panel.boundingBox()).width, samples[0].width, "the root menu keeps the same width");
    assert.ok(await picker.evaluate(node => {
      const rect = node.getBoundingClientRect();
      return rect.left >= 0 && rect.right <= window.innerWidth && rect.top >= 0 && rect.bottom <= window.innerHeight;
    }), "the model list fits at " + width);
    const slider = effort.locator('[role="slider"]');
    await slider.focus();
    await slider.waitFor();
    assert.ok(await effort.evaluate(menu => {
      const rail = menu.querySelector('.reasoning-effort-track').getBoundingClientRect();
      const labels = [...menu.querySelectorAll('button[aria-pressed]')].map(b => b.getBoundingClientRect());
      return rail.left >= 0 && rail.right <= innerWidth && labels.length > 1 &&
        labels.every((b, i) => b.top > rail.bottom && (!i || b.left >= labels[i-1].right + 3));
    }), 'thinking stops fit below the track without overlapping at ' + width);
    const current = Number(await slider.getAttribute('aria-valuenow'));
    const step = current ? -1 : 1;
    await slider.press(step < 0 ? 'ArrowLeft' : 'ArrowRight');
    assert.equal(Number(await slider.getAttribute('aria-valuenow')), current + step);
    await page.keyboard.press('Escape');
    assert.equal(await button.getAttribute('aria-expanded'), 'false', 'one Escape closes the whole panel');
    await panel.waitFor({ state: 'detached' });
    await button.click();
    await button.click();
    await button.click();
    await panel.waitFor();
    // The composer can span almost the entire narrow pane.
    await page.mouse.click(width - 5, 150);
    await panel.waitFor({ state: 'detached' });
  }
}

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
    mockIPC((command, args) => {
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
        case "ssh_list_connections": return [
          { id: "layout-ssh", name: "Fixture SSH", host: "audit.invalid",
            port: 22, username: "fixture", auth_type: "key", status: "connected" },
          { id: "layout-second", name: "Second host", host: "second.invalid",
            port: 22, username: "fixture", auth_type: "key", status: "disconnected" },
        ];
        case "list_plugins": return [plugin, { ...plugin, id: "layout-plugin-2", display_name: "Second layout plugin" }];
        case "harness_providers_list": return [provider];
        case "harness_active_models": case "harness_models_list": return [model];
        case "harness_model_select":
          model.reasoningEffort = args.reasoningEffort;
          return model;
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
    await page.route("**/*", route => {
      const url = route.request().url();
      if (url.startsWith(origin)) return route.continue();
      if (url.includes("api.github.com/repos/")) return route.fulfill({json: {stargazers_count: 9}});
      return route.abort();
    });
    await page.goto(origin + "target/horizontal-layout/index.html");
    const viewport = width => page.setViewportSize({ width, height: 850 });
    const widthFits = locator => locator.evaluate(node => node.scrollWidth <= node.clientWidth + 1);
    const layoutSettled = condition => page.waitForFunction(condition);
    await checkToolbar(page);
    if (process.argv.includes("--menus-only")) {
      await viewport(1440);
      const draft = page.locator('.app-navigation-rail [data-nav="new-chat"]');
      const home = page.locator('.app-navigation-rail [data-nav="start"]');
      const sidebarDraft = page.locator('.app-conversation-sidebar button[aria-current="page"]').filter({ hasText: "新对话" });
      await draft.click();
      await sidebarDraft.waitFor();
      assert.equal(await draft.getAttribute("aria-current"), "page");
      assert.equal(await home.getAttribute("aria-current"), null);
      // Exercise the wallpaper stylesheet without loading a real wallpaper or changing preferences.
      await page.evaluate(() => document.documentElement.classList.add("theme-custom-background"));
      try {
        for (const target of [home, page.locator("[data-feedback-open]")]) {
          await target.hover();
          await checkSelectedRow(draft);
          assert.equal(await target.evaluate(el => getComputedStyle(el).backgroundColor),
            "rgba(0, 0, 0, 0)", "Wallpaper hover is painted only by the preview indicator");
        }
      } finally {
        await page.evaluate(() => document.documentElement.classList.remove("theme-custom-background"));
      }
      await home.click();
      await sidebarDraft.waitFor({ state: "hidden" });
      assert.equal(await home.getAttribute("aria-current"), "page");
      await checkProjectMenu(page, viewport);
      await checkComposerTools(page, viewport);
      await checkModelMenu(page, viewport);
      assert.deepEqual(errors, []);
      console.log("PASS: navigation, project search, composer tools and nested model menus at 1440 / 768 / 375");
      return;
    }
    if (process.argv.includes("--toolbar-only")) {
      assert.deepEqual(errors, []);
      console.log("PASS: toolbar icon sizes, hover geometry and exit");
      return;
    }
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

    const footer = page.locator('.studio-start-tray');
    const env = footer.locator('[data-toolbar-menu-trigger]').nth(1);
    await env.click();
    const remote = footer.locator('[data-menu-item="remote"]');
    const local = footer.locator('[data-menu-item="local"]');
    async function checkLocalSelection() {
      assert.equal(await local.getAttribute("aria-pressed"), "true");
      assert.ok(await local.locator(".lucide-check").isVisible());
      assert.equal(await remote.getAttribute("aria-pressed"), "false");
      assert.equal(await remote.locator(".lucide-check").count(), 0);
    }
    const selectedMode = env.filter({ hasText: "Fixture SSH" });
    const connectionRow = page.locator('[data-menu-item="layout-ssh"]');
    await remote.hover();
    await connectionRow.waitFor();
    await checkPickerSpacing(local, remote, "environment choices");
    await checkPickerSpacing(connectionRow, page.locator('[data-menu-item="layout-second"]'), "SSH connections");
    assert.ok(await remote.evaluate(item => item.matches(":hover")));
    await checkLocalSelection();
    assert.equal(await remote.locator(".lucide-component").count(), 1);
    assert.notEqual(await page.evaluate(() => localStorage.getItem("envMode")), "remote", "hover only previews connections");
    await connectionRow.hover();
    await local.hover();
    await connectionRow.waitFor({ state: "hidden" });
    await page.mouse.move(0, 0);
    await remote.focus();
    assert.ok(await remote.evaluate(item => item.matches(":focus")));
    await checkLocalSelection();
    await remote.press("ArrowRight");
    await connectionRow.waitFor();
    await page.keyboard.press("Escape");
    await connectionRow.waitFor({ state: "hidden" });
    assert.equal(await env.getAttribute("aria-expanded"), "true", "Escape only dismisses the SSH list");
    assert.notEqual(await page.evaluate(() => localStorage.getItem("envMode")), "remote");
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
      const popup = document.querySelector('.studio-start-tray [data-morph-panel]')?.getBoundingClientRect();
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
    // An existing local conversation is independent of the new-chat environment.
    const chatMode = page.getByRole("button", { name: "本地模式", exact: true });
    await chatMode.click();
    const chatRemote = page.getByRole("button", { name: "远程模式", exact: true });
    await chatRemote.click();
    await page.getByRole("menuitem", { name: /Fixture SSH/ }).waitFor();
    await page.screenshot({ path: path.join(output, "chat-environment.png") });
    assert.equal(await page.getByText("已有 SSH 连接", { exact: true }).count(), 0);
    assert.equal(await chatMode.locator(".lucide-laptop").count(), 1);
    assert.equal(await chatRemote.locator(".lucide-component").count(), 1);
    await page.getByRole("menuitem", { name: /Fixture SSH/ }).click();
    await page.getByRole("button", { name: /远程模式.*Fixture SSH/ }).waitFor();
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
  const positions = async () => {
    // Switching sections can resize the desktop directory panel. Compare the resting positions.
    const heading = page.locator("[data-customize-page]:visible h1");
    await heading.hover({ trial: true });
    return page.locator("[data-customize-page]:visible").evaluate(root =>
      ["h1", "[role=group]", "input[type=search]", "h2"].map(selector => {
        const rect = root.querySelector(selector).getBoundingClientRect();
        return [rect.x, rect.y, rect.height];
      }));
  };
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
