// Exercise the real desktop routes with isolated IPC data and browser layout measurements.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

async function checkSelectedRow(row) {
  const retained = await row.evaluate(item => {
    const hover = item.closest("nav").querySelector(".app-navigation-button:hover");
    const selected = getComputedStyle(item, "::before");
    return item.getAttribute("aria-current") === "page" && getComputedStyle(item).backgroundColor === "rgba(0, 0, 0, 0)" &&
      selected.width === "34px" && selected.height === "34px" && selected.borderRadius === "8px" &&
      selected.backgroundColor !== "rgba(0, 0, 0, 0)" && hover && selected.backgroundColor !== getComputedStyle(hover, "::before").backgroundColor;
  });
  assert.ok(retained, "Hover and keyboard focus leave the stronger highlight on the selected row");
}

async function checkSidebarAlignment(page) {
  const header = page.locator(".app-conversation-sidebar-header");
  const draft = page.locator(".sidebar-create-button");
  const session = page.locator('[data-session-id="layout-session"]').first();
  const center = async locator => {
    const { y, height } = await locator.boundingBox();
    return y + height / 2;
  };
  const home = await center(page.locator('[data-nav="start"]'));
  const pitches = group => page.locator(group + " .app-navigation-button").evaluateAll(buttons => {
    const centers = buttons.map(button => {
      const { y, height } = button.getBoundingClientRect();
      return y + height / 2;
    });
    return centers.slice(1).map((y, index) => y - centers[index]);
  });
  assert.deepEqual(await pitches(".app-navigation-items"), [40, 40, 53, 40, 40],
    "Only the separator adds space between the 40px navigation targets");
  assert.deepEqual(await pitches(".app-navigation-bottom"), [40], "Feedback and Settings share the same spacing");
  assert.equal(await center(header.locator("strong")), home, "DeepAgent aligns with Home");
  assert.equal(await center(header.locator("button")), home, "Collapse aligns with Home");
  assert.equal(await center(draft), await center(page.locator('[data-nav="new-chat"]')));
  assert.equal(await center(page.locator(".sidebar-section-heading").first()), await center(page.locator('[data-nav="search"]')));
  const highlight = async locator => {
    await locator.hover();
    return locator.evaluate(async el => {
      await Promise.all(el.getAnimations().map(animation => animation.finished));
      const { x, width, height } = el.getBoundingClientRect();
      const { borderRadius, backgroundColor } = getComputedStyle(el);
      return { x, width, height, borderRadius, backgroundColor };
    });
  };
  const row = await highlight(session);
  assert.equal(row.height, 34);
  assert.notEqual(row.backgroundColor, "rgba(0, 0, 0, 0)");
  assert.deepEqual(await highlight(draft), row, "New chat and conversation highlights match");
  const railSizes = await page.locator(".app-navigation-rail .app-navigation-button").evaluateAll(buttons =>
    buttons.map(button => {
      const style = getComputedStyle(button, "::before");
      return [parseFloat(style.width), parseFloat(style.height)];
    }));
  assert.deepEqual(railSizes, railSizes.map(() => [row.height, row.height]),
    "Every navigation highlight matches the height of New chat and conversation rows");
}

async function checkSessionTitleHover(page) {
  const title = page.locator(".app-chat-header").getByRole("button", { name: "Layout session", exact: true });
  await title.hover();
  const { left, top, radius, outerRadius, textLeft } = await title.evaluate(button => {
    const frame = button.closest(".app-main-surface");
    const outer = frame.getBoundingClientRect(), inner = button.getBoundingClientRect();
    return {
      left: inner.left - outer.left, top: inner.top - outer.top,
      radius: parseFloat(getComputedStyle(button).borderTopLeftRadius),
      outerRadius: parseFloat(getComputedStyle(frame).borderTopLeftRadius),
      textLeft: button.querySelector(".truncate").getBoundingClientRect().left - inner.left,
    };
  });
  assert.equal(left, top, "The session hover has equal top and left insets");
  assert.equal(left + radius, outerRadius, "The two top-left corners are concentric");
  assert.ok(textLeft >= 12, "The title has room inside the hover background");
}

async function iconPaint(button) {
  return button.evaluate(async el => {
    await Promise.all(el.getAnimations({ subtree: true }).map(animation => animation.finished));
    const outer = getComputedStyle(el), inner = getComputedStyle(el, "::before");
    const icon = el.querySelector("svg");
    const rect = icon?.getBoundingClientRect();
    return {hit: [el.offsetWidth, el.offsetHeight], outer: outer.backgroundColor,
      position: [inner.translate, inner.transform, rect?.x, rect?.y, icon && getComputedStyle(icon).transform],
      inner: [inner.width, inner.height, inner.borderRadius, inner.backgroundColor]};
  });
}

async function openIconMenu(page, button, hit = 32) {
  await button.hover();
  const dark = await page.locator("html").evaluate(el => el.classList.contains("dark"));
  const hover = await iconPaint(button);
  assert.deepEqual(hover.hit, [hit, hit]);
  assert.equal(hover.outer, "rgba(0, 0, 0, 0)");
  assert.deepEqual(hover.inner, ["28px", "28px", "6px", dark ? "rgba(252, 252, 252, 0.12)" : "rgba(24, 24, 27, 0.07)"]);
  await page.mouse.down();
  try {
    const pressed = await iconPaint(button);
    const pressedColor = dark ? "rgb(46, 46, 49)" : "rgb(225, 225, 226)";
    assert.deepEqual(pressed, { ...hover, inner: [...hover.inner.slice(0, 3), pressedColor] },
      "Press changes only the icon feedback color, even when the menu opens on pointerdown");
  } finally {
    await page.mouse.up();
  }
  await button.and(page.locator('[aria-expanded="true"]')).waitFor({state:"attached"});
  if (process.env.UI_AUDIT_ANIMATE) await page.locator('.spring-surface[data-liquid-motion="opening"]').first().waitFor({state:"attached"});
  assert.deepEqual(await iconPaint(button), hover, "The open trigger keeps one inset highlight");
  await page.mouse.move(0, 0);
  assert.deepEqual(await iconPaint(button), hover, "Moving off the trigger keeps the same highlight");
}

async function checkToolbar(page) {
  // Measure after the initial balance query replaces the rotating progress icon.
  await page.locator(".studio-start-tray [data-balance-trigger] > svg.lucide-wallet").waitFor();
  await checkSidebarAlignment(page);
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
    target(".app-navigation-items", '[data-nav="new-chat"]'),
    target(".app-navigation-items", '[data-nav="search"]'),
    target(".app-navigation-items", '[data-nav="knowledge"]'),
    target(".app-navigation-bottom", "[data-feedback-open]"),
    target(".app-navigation-bottom", "button[aria-expanded]"),
  ];
  for (const control of controls) {
    const region = page.locator(control.group);
    const button = region.locator(control.button).first();
    await button.hover();
    const paint = await iconPaint(button);
    const stars = control.button === ".app-titlebar-stars";
    const titlebar = control.group === ".app-titlebar-navigation";
    const hit = titlebar ? 32 : 40;
    const size = titlebar ? "28px" : "34px";
    assert.equal(paint.hit[1], hit, control.button);
    if (stars) assert.ok(paint.hit[0] >= 36 && Math.abs(parseFloat(paint.inner[0]) - paint.hit[0]) <= 0.5);
    else assert.deepEqual([paint.hit[0], paint.inner[0]], [hit, size], control.button);
    assert.equal(paint.outer, "rgba(0, 0, 0, 0)", control.button);
    assert.deepEqual(paint.inner.slice(1), [size, titlebar ? "6px" : "8px", "rgba(24, 24, 27, 0.07)"], control.button);
    if (control.group === ".app-navigation-items") await checkSelectedRow(region.locator('[aria-current="page"]'));
    const icon = await button.locator("svg").first().boundingBox();
    assert.deepEqual([icon.width, icon.height], [16, 16], control.button);
    const before = await button.boundingBox();
    await page.mouse.down();
    try {
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      assert.deepEqual(await button.boundingBox(), before, control.button + " stays in place while pressed");
      assert.equal(await button.evaluate(node => getComputedStyle(node).scale), "none");
      assert.equal(await button.evaluate(node => getComputedStyle(node).transform), "none");
      assert.equal(await button.evaluate(async node => {
        await Promise.all(node.getAnimations({ subtree: true }).map(animation => animation.finished));
        return getComputedStyle(node, "::before").backgroundColor;
      }), "rgb(225, 225, 226)", control.button);
    } finally {
      // Releasing away from the trigger avoids invoking a native command.
      await page.mouse.move(500, 450);
      await page.mouse.up();
      await page.keyboard.press("Escape");
    }
  }
  await page.mouse.move(500, 450);
  await page.waitForFunction(() =>
    [...document.querySelectorAll(".app-navigation-button")].every(button =>
      (getComputedStyle(button, "::before").backgroundColor !== "rgba(0, 0, 0, 0)") ===
      (button.getAttribute("aria-current") === "page")));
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
    await openIconMenu(page, trigger);
    await root.waitFor();
    await root.and(page.locator(':not([data-liquid-motion])')).waitFor();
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
    await panel.and(page.locator(':not([data-liquid-motion])')).waitFor();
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

async function checkNestedControls(page) {
  const dialog = page.getByRole("dialog").last();
  const click = (root, name) => root.getByRole("button", { name, exact: true }).click();
  const category = id => page.locator(`[data-cat="${id}"]`).click();
  const centered = node => {
    const rect = node.getBoundingClientRect();
    const icon = node.querySelector("svg").getBoundingClientRect();
    return Math.abs(icon.x + icon.width / 2 - rect.x - rect.width / 2) < 0.1
      && Math.abs(icon.y + icon.height / 2 - rect.y - rect.height / 2) < 0.1;
  };
  await category("models");
  await click(page, "编辑 layout-model");
  await dialog.locator("#model-name").waitFor();
  const protocol = dialog.locator('button[aria-haspopup="menu"]').first();
  await protocol.click();
  await page.getByRole("menuitem", { name: "继承供应商" }).click();
  assert.equal(await protocol.innerText(), "继承供应商");
  await click(dialog, "取消");
  await dialog.waitFor({ state: "hidden" });

  await category("mcp");
  const mcp = page.locator('[data-settings-category="mcp"]');
  await click(mcp, "添加服务器");
  await click(mcp, "添加参数");
  await click(mcp, "添加环境变量");
  for (const label of ["删除 参数 1", "删除 环境变量 1"]) {
    const remove = mcp.getByRole("button", { name: label });
    assert.ok(await remove.evaluate(centered), label);
    await remove.click();
  }

  await category("connections");
  await click(page, "新建 SSH 连接");
  const section = id => dialog.locator(`[data-ssh-section="${id}"]`).click();
  const tab = name => dialog.getByRole("tab", { name, exact: true }).click();
  const password = async () => {
    const field = dialog.locator("input[type=password]").first();
    await field.waitFor();
    const shape = await field.evaluate(input => {
      const shell = input.parentElement;
      const eye = shell.querySelector("button");
      const box = shell.getBoundingClientRect();
      const icon = eye.getBoundingClientRect();
      return [box.height, getComputedStyle(input).backgroundColor, icon.y + icon.height / 2 - box.y - box.height / 2];
    });
    assert.deepEqual(shape, [40, "rgba(0, 0, 0, 0)", 0], "one field surface, with the eye centered inside it");
    assert.ok(await dialog.getByRole("button", { name: "显示密码" }).first().evaluate(centered));
  };
  await password();
  assert.equal(await dialog.getByPlaceholder("输入密码").count(), 1);
  assert.equal((await dialog.getByRole("tablist").boundingBox()).height, 40);
  assert.equal((await dialog.getByRole("tab", { name: "密码" }).boundingBox()).height, 32);
  await click(dialog, "显示密码");
  await click(dialog, "隐藏密码");
  await tab("私钥");
  assert.equal(await dialog.locator('button[aria-haspopup="menu"]').first().innerText(), "密钥文件");
  await password();
  await section("authentication");
  await tab("密码");
  await password();
  await section("identities");
  assert.match(await dialog.locator('button[aria-haspopup="menu"]').first().innerText(), /自动检测/);
  await password();
  await section("network");
  await tab("SOCKS5");
  await password();
  await page.setViewportSize({ width: 375, height: 850 });
  assert.ok(await dialog.getByRole("tab").evaluateAll(tabs => tabs.every(tab => tab.scrollWidth <= tab.clientWidth + 1)),
    "network method labels fit their own tabs");
}

async function checkMovingSwitch(page, control) {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  // Keep a real transform transition running near mid-travel during capture.
  // A paused animation can lose its compositor layer and hide the 125% rounding bug.
  const style = await page.addStyleTag({ content:
    ".ui-switch-thumb { transition-duration: 30s !important; transition-delay: -6s !important; }" });
  try {
    await control.click();
    const thumb = control.locator(".ui-switch-thumb");
    assert.ok(await thumb.evaluate(el => el.getAnimations().some(a => a.playState === "running")));
    // Crop only after capture. Element screenshots can resample fractional
    // CSS bounds, losing the half-pixel antialiasing we want to measure.
    // Keep the switch clear of the settings viewport's top fade.
    await control.evaluate(el => el.scrollIntoView({ block: "center", behavior: "instant" }));
    const box = await control.boundingBox();
    const png = await page.screenshot({ animations: "allow" });
    const pixels = await page.evaluate(async ({ data, box }) => {
      const image = new Image();
      image.src = "data:image/png;base64," + data;
      await image.decode();
      const ctx = document.createElement("canvas").getContext("2d");
      const x = Math.round(box.x * devicePixelRatio), y = Math.round(box.y * devicePixelRatio);
      ctx.drawImage(image, -x, 2 - y);
      const red = (col, row) => ctx.getImageData(col, row, 1, 1).data[0];
      const track = Math.min(red(5, 14), red(44, 14));
      const rows = Array.from({ length: 29 }, (_, i) => i).filter(i =>
        Math.min(red(18, i), red(25, i), red(32, i), red(5, i), red(44, i)) < (255 + track) / 2);
      return [rows.at(-1) - rows[0] + 1, red(25, 14), red(25, rows[0] + 2), red(25, rows.at(-1) - 2), track];
    }, { data: png.toString("base64"), box });
    const [height, white, above, below, track] = pixels;
    assert.equal(height, 25, "track and painted samples at 125%: " + pixels);
    assert.ok(white > 250 && track < 247 && Math.abs(above - below) < 6 &&
      Math.abs((above + below) - (white + track)) < 6, "moving thumb keeps two 2.5px insets: " + pixels);
  } finally {
    await style.evaluate(el => el.remove());
    await page.emulateMedia({ reducedMotion: "reduce" });
    await control.click();
  }
}

async function checkBrowserSave(page) {
  await page.locator('[data-cat="browser"]').click();
  const root = page.locator(".browser-preferences");
  const toggle = root.getByRole("switch", { name: "显示完整 URL" });
  await toggle.waitFor();
  const peer = root.getByRole("switch", { name: "允许 DeepAgent 控制内置浏览器" });
  const unavailable = root.getByRole("switch", { name: "浏览器开发者模式" });
  const opacity = control => control.evaluate(el => getComputedStyle(el).opacity);
  const disabledOpacity = await opacity(unavailable);
  await toggle.click();
  await page.waitForFunction(() => !!window.finishBrowserSave);
  assert.ok(await peer.isDisabled(), "pending save locks concurrent updates");
  assert.equal(await opacity(peer), "1", "unrelated switches must not fade");
  assert.equal(await opacity(root.getByRole("button", { name: "网页 URL 和链接打开位置" })), "1", "menu triggers must not fade");
  assert.equal(await opacity(unavailable), disabledOpacity);
  await page.evaluate(() => window.finishBrowserSave());
  await page.waitForFunction(() => !document.querySelector(".browser-preferences [aria-busy=true]"));
  assert.equal(await toggle.getAttribute("aria-checked"), "false");
  assert.ok(await peer.isEnabled());
  assert.ok(await unavailable.isDisabled());
}

async function checkControlAlignment(page) {
  await page.setViewportSize({ width: 1440, height: 850 });
  await page.locator("[data-workbench-sidebar-toggle]").click();
  const sidebar = page.locator(".right-sidebar-workbench");
  await sidebar.getByText("文件", { exact: true }).first().click();
  await sidebar.locator('[data-workbench-tab="files"]').waitFor();
  const tools = page.locator(".right-sidebar-workbench .studio-workbench-tabs button:visible, .studio-workbench-actions button:visible");
  const centers = await tools.evaluateAll(buttons => buttons.map(button => {
    const rect = button.getBoundingClientRect();
    const icon = button.querySelector("svg").getBoundingClientRect();
    return [rect.y + rect.height / 2, icon.y + icon.height / 2];
  }).flat());
  assert.equal(centers.length, 12, "file tab, close, add, maximize and both pane buttons");
  assert.ok(Math.max(...centers) - Math.min(...centers) < 0.1, "all tools share a center line");

  await page.locator('.app-navigation-bottom button[aria-label="设置"]').click();
  await page.locator('[data-menu-item="settings"]').click();
  await page.locator('[data-cat="general"]').click();
  const general = page.locator('[data-settings-category="general"]');
  await general.locator(".notification-trigger").waitFor();
  const switches = general.getByRole("switch");
  assert.ok(await switches.count() >= 10);
  const offsets = await switches.evaluateAll(nodes => nodes.map(node => {
    const track = node.getBoundingClientRect();
    const thumb = node.querySelector("span").getBoundingClientRect();
    const label = node.closest(".preference-row").firstElementChild.getBoundingClientRect();
    const center = rect => rect.y + rect.height / 2;
    return [track.width, track.height, thumb.width, thumb.height, center(thumb) - center(track),
      center(track) - center(label), track.right];
  }));
  for (const sample of offsets) {
    // The moving layer spans the track. The 16px painted pill is checked in check-settings-controls.
    assert.deepEqual(sample.slice(0, 5), [40, 20, 22, 20, 0]);
    assert.ok(Math.abs(sample[5]) < 0.1 && sample[6] === offsets[0][6], "switches center on the text block and share a right edge");
  }
  const fields = general.locator(".preference-field");
  assert.equal(await fields.count(), 5);
  assert.ok(await fields.evaluateAll(nodes => nodes.every(node => {
    const box = node.getBoundingClientRect();
    const arrow = node.querySelector(".lucide-chevron-down").getBoundingClientRect();
    return box.width === 196 && box.height === 40 && arrow.width === 14 && arrow.y + 7 === box.y + 20;
  })), "general preferences and notifications share the same centered disclosure arrow");
  await checkMovingSwitch(page, general.getByRole("switch", { name: "自动审核", exact: true }));
  await checkBrowserSave(page);
  await page.locator('[data-cat="appearance"]').click();
  const mode = page.locator("[data-sweep-keep]");
  await mode.waitFor();
  assert.equal((await mode.boundingBox()).height, 38);
  assert.deepEqual(await mode.getByRole("button").evaluateAll(nodes => nodes.map(node => node.offsetHeight)), [30, 30, 30]);

  const advanced = page.locator("[data-appearance-advanced]");
  const edge = element => element.getBoundingClientRect().right;
  const fontEdge = await page.getByRole("button", { name: "界面字体", exact: true }).evaluate(edge);
  const switchEdges = await advanced.getByRole("switch").evaluateAll(nodes =>
    nodes.map(node => node.getBoundingClientRect().right));
  assert.ok(switchEdges.length >= 5 && switchEdges.every(right => Math.abs(right - fontEdge) < 0.1),
    "advanced switches share the right edge of the font control");

  await page.emulateMedia({ reducedMotion: "no-preference", colorScheme: "light" });
  const pane = page.locator("[data-settings-viewport]");
  await mode.getByRole("button", { name: "深色" }).click();
  const sweepPosition = () => document.getAnimations().find(a => a.effect?.pseudoElement === "::view-transition-old(root)")?.currentTime;
  await page.waitForFunction(sweepPosition);
  const start = await page.evaluate(sweepPosition);
  const scrollTop = await pane.evaluate(el => el.scrollTop);
  await page.mouse.wheel(0, 120);
  await page.waitForFunction(top => document.querySelector("[data-settings-viewport]").scrollTop > top, scrollTop);
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.equal(await pane.evaluate(el => el.scrollTop), scrollTop + 120, "one wheel event scrolls the pane once");
  assert.ok(await page.evaluate(sweepPosition) > start, "wheel scroll keeps the theme transition moving");
  await page.waitForFunction(() => !document.documentElement.hasAttribute("data-sweep") && !document.querySelector("[data-sweep-keep]").inert);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await mode.getByRole("button", { name: "浅色" }).click();
  assert.ok(await page.evaluate(() => !document.documentElement.matches(".dark, [data-sweep]")), "reduced motion applies the theme immediately");
  await checkNestedControls(page);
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
    const browserSettings = { enabled: true, blocked_domains: [], allowed_domains: [],
      policy: { revision: 1, ai_enabled: true, web_links: "builtin", local_links: "builtin", show_full_url: true,
        origins: {}, downloads: {}, webmcp_sites: {}, history_access: "ask", default_access: "ask" } };
    mockIPC((command, args) => {
      switch (command) {
        case "get_browser_settings": return browserSettings;
        case "set_browser_settings": return new Promise(resolve => {
          window.finishBrowserSave = () => resolve(args.settings);
        });
        case "browser_records": return { rows: [], directory: "", clearProfile: false };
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
        case "list_plugin_apps": return [{ id: "files", plugin_id: "files@builtin", component: "files", placement: "right-sidebar", title: "文件", description: "" }];
        case "list_plugins": return [plugin, { ...plugin, id: "layout-plugin-2", display_name: "Second layout plugin" }];
        case "harness_providers_list": return [provider];
        case "harness_model_catalog_search": return [];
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
      deviceScaleFactor: process.argv.includes("--controls-only") ? 1.25 : 1,
      reducedMotion: process.env.UI_AUDIT_ANIMATE ? "no-preference" : "reduce" });
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    const origin = server.resolvedUrls.local[0];
    await page.route("**/*", route => {
      const url = route.request().url();
      if (url.startsWith(origin)) return route.continue();
      if (url.includes("api.github.com/repos/")) return route.fulfill({json: {stargazers_count: 10}});
      return route.abort();
    });
    await page.goto(origin + "target/horizontal-layout/index.html");
    const viewport = width => page.setViewportSize({ width, height: 850 });
    const widthFits = locator => locator.evaluate(node => node.scrollWidth <= node.clientWidth + 1);
    const layoutSettled = condition => page.waitForFunction(condition);
    await checkToolbar(page);
    if (process.argv.includes("--controls-only")) {
      await checkControlAlignment(page);
      assert.deepEqual(errors, []);
      console.log("PASS: workbench, settings, model, MCP and SSH controls, theme scrolling and reduced motion");
      return;
    }
    if (process.argv.includes("--menus-only")) {
      await viewport(1440);
      // The dark sidebar row tint has higher specificity than a plain hover utility.
      const projectOptions = page.locator('.sidebar-project-row button[aria-label="项目选项"]').first();
      await page.evaluate(() => document.documentElement.classList.add("dark"));
      try {
        await openIconMenu(page, projectOptions, 28);
        await page.keyboard.press("Escape");
        await projectOptions.and(page.locator('[aria-expanded="false"]')).waitFor({ state: "attached" });
      } finally {
        await page.evaluate(() => document.documentElement.classList.remove("dark"));
      }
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
      const env = page.locator('.studio-start-tray [data-toolbar-menu-trigger]').nth(1);
      await env.click();
      const remote = page.locator('.studio-start-tray [data-menu-item="remote"]');
      const connections = page.locator('[data-start-connections]');
      await remote.press("ArrowRight");
      await connections.waitFor();
      if (process.env.UI_AUDIT_ANIMATE) {
        await page.waitForFunction(() => document.querySelector("[data-start-connections]")?.getAnimations().some(a =>
          a.effect.getTiming().duration === 100 && a.effect.getTiming().easing === "ease-out" &&
          a.effect.getKeyframes()[0].transform === "scale(0.98)"));
      } else {
        assert.equal(await connections.evaluate(el => el.getAnimations().length), 0);
      }
      await page.keyboard.press("Escape");
      await connections.waitFor({state: "hidden"});
      assert.equal(await env.getAttribute("aria-expanded"), "true", "Esc leaves the environment menu open");
      await page.keyboard.press("Escape");
      await remote.waitFor({state: "hidden"});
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
    const chatWidth = page.viewportSize().width;
    await viewport(1920);
    const timeline = await chat.locator("[data-timeline-root]").boundingBox();
    const composer = await page.locator(".composer-shell .composer-frame").boundingBox();
    assert.ok(Math.abs(composer.width - timeline.width) <= 1,
      "the main chat composer matches the message column on wide screens");
    await viewport(chatWidth);
    await checkSessionTitleHover(page);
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
  // Modal menus hide their trigger from the accessibility tree while open.
  await openIconMenu(page, page.locator('button[aria-label="添加插件"]'));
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
