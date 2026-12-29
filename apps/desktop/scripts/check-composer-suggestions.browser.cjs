// Run against the desktop Vite server. Use the browser's sample catalog and no model calls.
const assert = require("node:assert/strict");
const { chromium } = require("playwright");

(async () => {
  const browser = await chromium.launch(process.env.UI_AUDIT_BROWSER
    ? { executablePath: process.env.UI_AUDIT_BROWSER }
    : { channel: process.platform === "win32" ? "msedge" : undefined });
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.addInitScript(() => {
      localStorage.setItem("onboarding_complete", "1");
      localStorage.setItem("i18nextLng", "zh");
    });
    await page.route("**/src/harnessModelsApi.ts*", async route => {
      const response = await route.fetch();
      const body = (await response.text()).replace('return invoke("harness_providers_list");',
        'return Promise.resolve([{id:"fixture",enabled:true,hasApiKey:true}]);');
      await route.fulfill({ response, body });
    });
    await page.route("**/src/api.ts*", async route => {
      const response = await route.fetch();
      const body = (await response.text()).replace("return mockSkills();",
        'return [{id:"long-hint",name:"Long hint",description:"Long description ".repeat(100)}, ...mockSkills()];');
      await route.fulfill({ response, body });
    });
    await page.goto(process.env.COMPOSER_UI_TEST_URL || "http://localhost:1420");
    const input = page.locator(".composer-textarea:visible").first();
    const list = page.locator(".composer-suggest-scroll");
    const row = title => list.getByRole("option").filter({ has: page.getByText(title, { exact: true }) });
    const hint = page.locator('[data-slot="hover-card-content"]:visible');
    await input.fill("/");
    await row("/doctor").hover();
    await hint.getByText("/doctor", { exact: true }).waitFor();
    const first = await hint.elementHandle();
    const step = Math.round((await row("/doctor").boundingBox()).height * 2);
    for (const direction of [1, -1, 1]) {
      await page.mouse.wheel(0, direction * step);
      const title = direction > 0 ? "/status" : "/doctor";
      await list.locator('[aria-selected="true"]').getByText(title, { exact: true }).waitFor({ timeout: 1500 });
      assert.equal(await first.evaluate(el => el.isConnected && el.firstElementChild.textContent), title,
        "the open hint should follow selection without closing and starting another hover delay");
      assert.equal(await hint.count(), 1);
    }

    await input.press("ArrowDown");
    await row("/settings").and(list.locator('[aria-selected="true"]')).waitFor();
    await hint.waitFor({ state: "hidden" });
    await page.mouse.move(0, 0);
    await row("/long-hint").evaluate(el => el.scrollIntoView({ block: "center" }));
    await row("/long-hint").hover();
    await hint.getByText("/long-hint", { exact: true }).waitFor();
    const box = await hint.boundingBox();
    assert.ok(box.height < 160, "long descriptions should leave the list readable");
    const x = box.x + box.width / 2, y = box.y + 14;
    assert.ok(await list.evaluate((el, [x, y]) => el.contains(document.elementFromPoint(x, y)), [x, y]),
      "a point covered by the hint must still hit the list");
    const before = await list.evaluate(el => el.scrollTop);
    await page.mouse.move(x, y);
    await page.mouse.wheel(0, -step);
    await page.waitForFunction(top => document.querySelector(".composer-suggest-scroll").scrollTop < top, before);
    const heading = list.getByText("技能", { exact: true });
    await row("/agent-browser").hover();
    await hint.getByText("/agent-browser", { exact: true }).waitFor();
    await heading.hover();
    await hint.waitFor({ state: "hidden" });
    await row("/agent-browser").hover();
    await hint.waitFor();
    const bounds = await list.boundingBox();
    await page.mouse.move(bounds.x - 3, bounds.y + 60);
    await hint.waitFor({ state: "hidden" });
    await row("/agent-browser").hover();
    await hint.waitFor();
    await input.press("Escape");
    await list.waitFor({ state: "hidden" });
    await hint.waitFor({ state: "hidden" });
    await input.fill("@");
    await list.getByRole("option").first().hover();
    assert.equal(await list.locator('[data-slot="hover-card-trigger"]').count(), 0);
    await input.press("ArrowDown");
    assert.equal(await list.getByRole("option").nth(1).getAttribute("aria-selected"), "true");
    await input.press("Escape");
    await list.waitFor({ state: "hidden" });

    await input.fill("保留草稿");
    await page.emulateMedia({ reducedMotion: "no-preference" });
    const trigger = page.locator("[data-composer-tools-trigger]:visible").first();
    const menu = page.locator("[data-composer-tools]:visible").first();
    const slide = () => menu.evaluate(async el => {
      await new Promise(done => requestAnimationFrame(done));
      const surface = el.lastElementChild;
      const effect = surface.getAnimations().find(a => a.effect.getKeyframes()[0].transform)?.effect;
      return effect && [effect.getTiming().duration, effect.getTiming().easing, surface.dataset.side,
        effect.getKeyframes()[0].transform === "scale(0.98)"];
    });
    await trigger.click();
    assert.equal(await slide(), undefined, "opening the menu is not a page transition");
    await menu.locator('[data-tool-action="slash"]').click();
    assert.deepEqual(await slide(), [100, "ease-out", "right", true]);
    assert.ok(await menu.locator("input").evaluate(el => el === document.activeElement));
    await menu.locator("[data-tool-action]").first().waitFor();
    const heights = await menu.evaluate(el => {
      const resize = el.getAnimations().find(a => a.effect.getKeyframes()[0].height);
      const target = parseFloat(resize.effect.getKeyframes().at(-1).height);
      resize.finish();
      return [target, el.getBoundingClientRect().height];
    });
    assert.ok(Math.abs(heights[0] - heights[1]) < 1, "the menu should settle at the populated list height");
    await page.keyboard.press("Escape");
    assert.deepEqual(await slide(), [100, "ease-out", "left", true]);
    assert.equal(await menu.locator(":focus").getAttribute("data-tool-action"), "slash");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.type("d");
    assert.equal(await slide(), undefined, "typing takes over without sliding filtered results");
    await page.keyboard.press("Escape");
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.waitForFunction(() => document.documentElement.dataset.reduceMotion === "true");
    assert.equal(await slide(), undefined, "reducing motion interrupts the return transition");
    await menu.locator('[data-tool-action="mention"]').click();
    assert.equal(await slide(), undefined);
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    await menu.waitFor({ state: "hidden" });
    assert.equal(await input.inputValue(), "保留草稿");
    assert.ok(await trigger.evaluate(el => el === document.activeElement));
    assert.deepEqual(errors, []);
    console.log("PASS composer hints, wheel hit testing, @ navigation and tools menu transitions");
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
