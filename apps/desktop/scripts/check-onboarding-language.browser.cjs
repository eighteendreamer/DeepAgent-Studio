const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || "playwright");

async function checkBannerMotion(page, reduced) {
  const banner = page.locator(".onboarding-story");
  const composer = banner.locator('[data-scene="composer"]');
  const map = banner.locator('[data-scene="map"]');
  await composer.waitFor();
  const { x, y, width, height } = await banner.boundingBox();
  const controls = banner.locator(".onboarding-banner-controls");
  const origin = await controls.boundingBox();
  const drag = async direction => {
    await page.mouse.move(x + width / 2, y + height / 2);
    await page.mouse.down();
    await page.mouse.move(x + width * (.5 + direction * .26), y + height / 2, { steps: 5 });
  };
  await drag(-1);
  const [background, caption, card] = await composer.evaluate(figure => {
    const shift = (selector, pseudo) =>
      new DOMMatrixReadOnly(getComputedStyle(figure.querySelector(selector), pseudo).transform).m41;
    return [shift(".onboarding-gradient", "::before"), shift("figcaption"), shift(".onboarding-demo")];
  });
  if (reduced) {
    assert.deepEqual([background, caption, card], [0, 0, 0]);
  } else {
    assert.ok(card < background && card < caption && background < 0 && caption < 0,
      "the example should slide faster than its title and background");
    const mix = await map.locator(".onboarding-gradient").evaluate(el => Number(getComputedStyle(el).opacity));
    assert.ok(mix > 0 && mix < 1, "the next background should blend in during the drag");
  }
  assert.deepEqual(await controls.boundingBox(), origin, "navigation should not move with the examples");
  await page.mouse.up();
  await composer.waitFor({ state: "hidden" });
  await map.waitFor();
  await drag(1);
  await page.mouse.up();
  await map.waitFor({ state: "hidden" });
  await composer.waitFor();
}

async function checkRadius(locator, radius) {
  const actual = await locator.first().evaluate(el => getComputedStyle(el).borderRadius);
  assert.equal(actual, radius + "px", locator.toString());
}

// Entry animations scale the whole popup. Compare hover bounds at its resting size.
async function waitForPopupEntry(popup) {
  await popup.evaluate(el => Promise.all(el.getAnimations().map(animation => animation.finished)));
}

async function checkMenuHighlight(page) {
  await page.locator(".onboarding-provider-link").click();
  const menu = page.locator(".onboarding-field-menu");
  const items = menu.getByRole("menuitem");
  const sheet = page.locator(".onboarding-provider-sheet");
  await checkRadius(sheet, 24);
  await waitForPopupEntry(sheet);
  const actions = await sheet.locator(".onboarding-provider-footer button").evaluateAll(buttons =>
    buttons.map(button => button.getBoundingClientRect().height),
  );
  assert.deepEqual(actions, [40, 40], "供应商设置的取消和确认操作应等高");
  for (const button of [sheet.locator(".onboarding-provider-close"), sheet.locator(".onboarding-provider-key > button[aria-pressed]")]) {
    await button.waitFor();
    const before = await button.boundingBox();
    await button.hover();
    await page.waitForTimeout(130);
    assert.deepEqual(await button.boundingBox(), before);
    assert.deepEqual([before.width, before.height], [32, 32]);
    await checkRadius(button, 10);
  }
  for (const name of ["供应商", "协议"]) {
    await page.getByRole("button", { name, exact: true }).click();
    await items.first().waitFor();
    await waitForPopupEntry(menu);
    const positions = () => items.evaluateAll(rows => rows.map(row => row.getBoundingClientRect().toJSON()));
    const initial = await positions();
    for (const index of [0, 2, 1]) {
      await items.nth(index).hover();
      await page.waitForTimeout(140);
      assert.deepEqual(await positions(), initial, "menu rows must stay in place");
      const colors = await items.evaluateAll(rows => rows.map(row => getComputedStyle(row).backgroundColor));
      assert.notEqual(colors[index], colors[(index + 1) % 3], "only the hovered row should highlight");
      assert.equal(await menu.locator('[role="menuitem"][data-highlighted]').count(), 1);
      assert.equal(await items.nth(index).getAttribute("data-highlighted"), "");
    }
    await page.keyboard.press("ArrowUp");
    await menu.locator('[role="menuitem"]:first-of-type:focus').waitFor({timeout: 1500});
    assert.ok(await items.first().evaluate(el => el === document.activeElement));
    await page.keyboard.press("Escape");
    await menu.waitFor({ state: "hidden" });
  }
  await page.getByRole("button", {name:"取消", exact:true}).click();
}

async function checkSetupProgress(page, step, total = 6) {
  const panel = page.locator('.onboarding-panel:not([aria-hidden="true"])');
  const progress = panel.locator(".onboarding-steps");
  assert.equal(await progress.getAttribute("aria-valuenow"), String(step));
  assert.equal(await progress.innerText(), "");
  assert.equal(await progress.locator("span").count(), total);
  assert.equal(await progress.locator('[data-filled="true"]').count(), step);
  const [bars, heading, form] = await Promise.all([
    progress.boundingBox(), panel.locator("h1").boundingBox(), panel.boundingBox(),
  ]);
  assert.ok(Math.abs(bars.y + bars.height / 2 - heading.y - heading.height / 2) < 1,
    "setup progress should be centered on the step title");
  assert.ok(Math.abs(bars.x + bars.width - form.x - form.width) < 1,
    "setup progress should align with the right edge of the form");
}

async function checkSlideshow(page) {
  const story = page.locator(".onboarding-story");
  const scene = id => story.locator(`[data-top] [data-scene="${id}"]`);
  const progress = page.locator(".onboarding-steps");
  const controls = story.locator(".onboarding-banner-controls > button:not([data-rotation])");
  const outside = () => page.mouse.move(20, 80);
  await scene("composer").waitFor();
  await outside();
  await page.clock.fastForward(2400);
  await story.hover();
  await page.clock.fastForward(8000);
  assert.ok(await scene("composer").isVisible(), "hover should suspend autoplay");
  await outside();
  await page.clock.fastForward(4100);
  await scene("map").waitFor({ timeout: 1200 });
  await checkSetupProgress(page, 1);
  await story.getByRole("button", {name: "暂停轮播"}).click();
  await outside();
  await page.clock.fastForward(8000);
  assert.ok(await scene("map").isVisible());
  await story.getByRole("button", {name: "继续轮播"}).click();
  await outside();
  await page.clock.fastForward(6200);
  await scene("history").waitFor({ timeout: 1200 });
  await controls.last().click();
  await controls.last().click();
  const link = story.getByRole("link", {name: "打开 Layso 官网"});
  const opens = page.locator("#opened-urls span");
  await link.waitFor();
  await story.locator('[data-scene="approval"]').waitFor({ state: "hidden" });
  const { x, y, width, height } = await link.boundingBox();
  await page.mouse.move(x + width * .65, y + height / 2);
  await page.mouse.down();
  await page.mouse.move(x + width * .35, y + height / 2, {steps: 5});
  await page.mouse.up();
  await scene("composer").waitFor();
  assert.equal(await opens.count(), 0, "dragging an ad must not open a website");
  await story.getByRole("button", {name: /LaySoAI/}).click();
  await story.locator('[data-scene="composer"]').waitFor({ state: "hidden" });
  await page.mouse.move(x + width / 2, y + height / 2);
  await page.mouse.down();
  await page.mouse.move(x + width / 2 - 12, y + height / 2);
  await page.mouse.up();
  await story.locator('[data-scene="composer"]').waitFor({ state: "hidden" });
  assert.equal(await opens.count(), 0, "a short drag must not activate the link");
  await link.click();
  assert.equal(await opens.first().textContent(), "https://layso.ai/");
  await link.press("Enter");
  await opens.nth(1).waitFor({state: "attached"});
  assert.deepEqual(await opens.allTextContents(), ["https://layso.ai/", "https://layso.ai/"]);
  assert.equal(await progress.getAttribute("aria-valuenow"), "1");
}

async function main() {
  const root = path.resolve(__dirname, "..");
  const { createServer } = await import("vite");
  const server = await createServer({ root, configFile: false, esbuild: { jsx: "automatic" },
    cacheDir: "target/onboarding-language/.vite", optimizeDeps: { entries: ["scripts/onboarding-verification.html"] },
    server: { host: "127.0.0.1", port: 16528, watch: null } });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({ headless: true, channel: process.platform === "win32" ? "msedge" : undefined });
    const page = await browser.newPage({ viewport: { width: 1360, height: 900 }, reducedMotion: "reduce" });
    page.setDefaultTimeout(9000);
    page.on("pageerror", e => console.error(e.message));
    const fixture = server.resolvedUrls.local[0] + "scripts/onboarding-verification.html";
    const motion = await browser.newPage({ viewport: { width: 1280, height: 800 }, reducedMotion: "no-preference" });
    await motion.clock.install();
    await motion.goto(fixture, {timeout:60000});
    await checkBannerMotion(motion, false);
    await checkSlideshow(motion);
    await checkMenuHighlight(motion);
    await motion.locator(".onboarding-provider-sheet").waitFor({ state: "hidden" });
    const eye = motion.locator(".onboarding-provider-key > button[aria-pressed]");
    await checkRadius(eye, 10);
    await checkRadius(motion.locator(".onboarding-story"), 16);
    await checkRadius(motion.locator(".onboarding-demo"), 24);
    await motion.locator("select").selectOption("pending");
    await motion.locator("#onboarding-api-key").fill("fixture");
    const connect = motion.locator("[data-connect-state]");
    const original = await connect.boundingBox();
    await connect.click();
    await motion.locator('[data-connect-state="connecting"]').waitFor();
    await motion.waitForTimeout(320);
    assert.ok(await connect.isDisabled());
    assert.deepEqual(await connect.boundingBox(), original, "validation should preserve the button bounds");
    await motion.getByRole("button", { name: "完成挂起请求" }).click();
    await motion.locator('[data-connect-state="success"]').waitFor();
    assert.deepEqual(await connect.boundingBox(), original, "success should preserve the button bounds");
    await motion.getByRole("button", { name: "下一步", exact: true }).waitFor();
    await motion.close();
    await page.goto(fixture + "?selected=layso", {timeout:60000});
    await page.locator(".onboarding-provider-link", { hasText: "Layso" }).waitFor();
    await page.locator("select").selectOption("success");
    await page.locator("#onboarding-api-key").fill("fixture");
    await page.locator("[data-connect-state]").click();
    await page.locator("#connected-provider", { hasText: "layso" }).waitFor();
    await page.getByRole("button", { name: "上一步", exact: true }).click();
    await page.locator("#onboarding-api-key").waitFor();
    await page.setViewportSize({ width: 375, height: 812 });
    await checkSetupProgress(page, 1);
    assert.ok(await page.locator(".onboarding-content").evaluate(panel => panel.scrollWidth === panel.clientWidth));
    await page.setViewportSize({ width: 1360, height: 900 });
    for (const selected of ["missing", "unavailable"]) {
      await page.goto(fixture + "?selected=" + selected, {timeout:60000});
      await page.locator("#onboarding-api-key").fill("fixture");
      await page.locator(".onboarding-provider-link", { hasText: "选择供应商" }).waitFor();
      assert.ok(await page.locator("[data-connect-state]").isDisabled());
    }
    await page.goto(fixture, {timeout:60000});
    await page.locator(".onboarding-provider-link", { hasText: "DeepSeek" }).waitFor();
    await page.evaluate(() => document.fonts.ready);
    await checkBannerMotion(page, true);
    const leftEdges = await page.locator(".onboarding-wordmark, .onboarding-panel h1, .onboarding-provider-link, #onboarding-api-key, [data-connect-state]")
      .evaluateAll(elements => elements.map(element => element.getBoundingClientRect().left));
    assert.equal(leftEdges.length, 5);
    assert.ok(Math.max(...leftEdges) - Math.min(...leftEdges) < 1, "the setup form and brand should share a left edge");
    const activeCard = page.locator(".onboarding-story [data-top]");
    const controls = page.locator(".onboarding-banner-controls > button");
    assert.equal(await controls.count(), 2, "reduced motion disables autoplay");
    const dots = page.locator(".onboarding-pagination button");
    assert.equal(await dots.count(), 5);
    await dots.nth(2).click();
    await activeCard.locator('[data-scene="history"]').waitFor();
    assert.equal(await dots.nth(2).getAttribute("aria-current"), "true");
    await dots.first().click();
    await activeCard.locator('[data-scene="composer"]').waitFor();
    const copy = require("../src/locales/zh.json").onboarding;
    const examples = {
      composer: copy.composer.prompt,
      map: "App.tsx",
      history: "ThemeToggle.tsx",
      approval: "pnpm test",
    };
    for (const [feature, example] of Object.entries(examples)) {
      const preview = activeCard.locator("figure");
      await preview.getByText(copy[feature].title, {exact: true}).waitFor();
      const background = await preview.locator(".onboarding-gradient").evaluate(el =>
        getComputedStyle(el, "::before").backgroundImage);
      assert.ok(background.includes(`/onboarding/${feature}.webp`), `wrong background for ${feature}`);
      assert.ok((await preview.locator(".onboarding-demo").innerText()).includes(example));
      assert.equal(await preview.locator("img, button, input, [tabindex]").count(), 0);
      await page.setViewportSize({ width: 375, height: 667 });
      const sample = await preview.locator(".onboarding-demo").boundingBox();
      const next = await controls.last().boundingBox();
      assert.ok(sample.y + sample.height + 6 <= next.y, feature + " must leave room for navigation");
      await page.setViewportSize({ width: 1360, height: 900 });
      await controls.last().click();
    }
    const sponsor = activeCard.getByRole("img", { name: "LaySoAI" });
    assert.equal(await sponsor.getAttribute("src"), "/onboarding/layso.png");
    await sponsor.evaluate(image => image.decode());
    await controls.first().click();
    await activeCard.locator("[data-scene]").waitFor();
    await dots.first().click();
    await activeCard.locator('[data-scene="composer"]').waitFor();
    const shot = name => page.screenshot({path:path.join(root, "target/onboarding-language",name+".png")});
    for (const [width, height] of [[375, 812], [768, 1024], [1440, 900]]) {
      await page.setViewportSize({ width, height });
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const bounds = await page.locator(".onboarding-panel").boundingBox();
      assert.ok(bounds && bounds.x >= 0 && bounds.x + bounds.width <= width, `引导面板不应在 ${width}px 宽度溢出`);
      await shot(`connect-${width}`);
    }
    await page.setViewportSize({width:1360,height:900});
    await dots.nth(3).click();
    await activeCard.locator('[data-scene="approval"]').waitFor();
    await page.locator("select").selectOption("success");
    const key = page.locator("#onboarding-api-key");
    await key.pressSequentially("fixture");
    const toggle = async (field, name) => {
      const reveal = page.getByRole("button", { name, exact:true });
      assert.equal(await reveal.count(), 1);
      await reveal.click();
      assert.equal(await field.getAttribute("type"), "text");
      await page.getByRole("button", { name: name.replace("显示","隐藏"), exact:true }).click();
      assert.equal(await field.getAttribute("type"), "password");
    };
    await toggle(key,"显示密钥");
    await page.locator(".onboarding-provider-link").click();
    const sheet = page.locator("#onboarding-provider-key");
    await sheet.fill("");
    await sheet.pressSequentially("fixture");
    await shot("provider");
    await toggle(sheet,"显示配置密钥");
    await page.getByRole("button",{name:"取消",exact:true}).click();
    await page.locator("[data-connect-state]").click();
    await page.getByRole("button",{name:"下一步",exact:true}).waitFor();
    await checkSetupProgress(page, 2);
    await checkRadius(page.locator(".onboarding-choice"), 16);
    await page.getByRole("button",{name:"下一步",exact:true}).click();
    await page.locator(".onboarding-field-trigger").click();
    await checkSetupProgress(page, 3);
    await page.getByText("English",{exact:true}).last().click();
    await page.locator(".onboarding-field-trigger").getByText("English",{exact:true}).last().waitFor();
    await shot("language");
    assert.match(await page.locator(".onboarding-panel").last().innerText(), /Choose (your )?language/i);
    for (const locale of ["zh","zh-TW","zh-HK","sq","is","ka","mk","mn","my","so","hy","ja","en"]) {
      const labels = require("../src/locales/" + locale + ".json").onboarding;
      await page.evaluate(async code => (await import("/src/i18n.ts")).default.changeLanguage(code).then(()=>{}),locale);
      await page.getByText(labels.language,{exact:true}).first().waitFor();
      await page.getByRole("button",{name:labels.next,exact:true}).waitFor();
      const approval = labels.approval || require("../src/locales/en.json").onboarding.approval;
      await activeCard.getByText(approval.title, {exact:true}).waitFor();
    }
    await page.evaluate(async () => {
      const i18n = (await import("/src/i18n.ts")).default;
      await Promise.all([i18n.changeLanguage("zh"),i18n.changeLanguage("ja"),i18n.changeLanguage("en")]);
    });
    await page.getByRole("button",{name:"Next",exact:true}).click();
    await page.getByText(require("../src/locales/en.json").onboarding.resourceInit,{exact:true}).waitFor();
    await checkSetupProgress(page, 4);
    await checkRadius(page.locator(".onboarding-sandbox-card"), 20);
    await page.getByText("Fixture plugin", { exact: true }).waitFor();
    assert.equal(await page.locator(".onboarding-sandbox-card [role=progressbar]").getAttribute("aria-valuenow"), "30");
    assert.equal(await page.locator(".onboarding-resource-timeline [data-status=pending]").count(), 4);
    await shot("resources");
    await page.getByRole("button",{name:"Skip for now", exact:true}).click();
    await page.getByText("Sandbox permissions",{exact:true}).waitFor();
    await checkSetupProgress(page, 5);
    await page.getByRole("button",{name:"Next",exact:true}).click();
    await page.getByText("Work mode",{exact:true}).waitFor();
    await checkSetupProgress(page, 6);
    await page.reload();
    assert.equal(await page.evaluate(()=>localStorage.getItem("appLanguage")), "en");
    await page.locator('[data-connect-state][aria-label="Connect"]').waitFor({timeout:2500}).catch(async e=>{
      console.log(await page.locator(".onboarding-panel").innerText());
      throw e;
    });
    await page.locator(".onboarding-provider-link").click();
    await page.getByText("API connection settings",{exact:true}).waitFor();
    await shot("provider-en");
    await page.goto(fixture + "?ready");
    await page.locator("select").selectOption("success");
    await page.locator("#onboarding-api-key").fill("fixture");
    await page.locator("[data-connect-state]").click();
    const next = page.getByRole("button", { name: "Next", exact: true });
    await next.click();
    await page.locator(".onboarding-field-trigger").waitFor();
    await next.click();
    await page.getByText("Sandbox permissions", { exact: true }).waitFor();
    await checkSetupProgress(page, 4, 5);
    await page.locator(".onboarding-back").click();
    await page.locator(".onboarding-field-trigger").waitFor();
    await checkSetupProgress(page, 3, 5);
    await page.goto(fixture + "?plugin-only");
    await page.locator("#onboarding-api-key").fill("fixture");
    await page.locator("[data-connect-state]").click();
    await page.locator('[data-connect-state="error"]').waitFor();
    await shot("connection-failure");
    await page.locator("[data-connect-state]").click();
    await next.click();
    await page.locator(".onboarding-field-trigger").waitFor();
    await next.click();
    const timeline = page.locator(".onboarding-resource-timeline");
    const install = page.locator(".onboarding-sandbox-step .onboarding-primary");
    await timeline.locator('[data-status="pending"]').waitFor();
    await page.getByLabel("模拟保存失败").check();
    await install.click();
    await timeline.locator('[data-status="installing"]').waitFor();
    assert.ok(await install.isDisabled());
    await shot("installation");
    await timeline.locator('[data-status="error"]').waitFor();
    await shot("installation-failure");
    await page.getByLabel("模拟保存失败").uncheck();
    await install.click();
    await timeline.locator('[data-status="ready"]').waitFor();
    assert.equal(await page.locator(".onboarding-sandbox-card [role=progressbar]").getAttribute("aria-valuenow"), "100");
    await shot("installation-ready");
    await install.click();
    await checkSetupProgress(page, 5);
    console.log("PASS onboarding motion, reduced motion, resource setup and locale");
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(e => { console.error(e); process.exitCode = 1; });
