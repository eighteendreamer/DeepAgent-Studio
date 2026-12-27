// Run against the desktop dev server, or set DEEPAGENT_PREVIEW_URL to a built preview.
const assert = require("node:assert/strict");
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || "playwright");

async function check(browser, reducedMotion) {
  const page = await browser.newPage({ viewport: { width: 960, height: 240 }, reducedMotion });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  // Control elapsed time and leave the window open as if main were still loading.
  const start = new Date("2026-01-01T00:00:00Z");
  await page.clock.install({ time: start });
  await page.clock.pauseAt(new Date(+start + 1000));
  await page.addInitScript(() => {
    window.signals = [];
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => window.signals.push([command, args.kind]),
    };
  });
  await page.goto(new URL("splash.html", process.env.DEEPAGENT_PREVIEW_URL || "http://127.0.0.1:1420/").href);
  const mark = page.locator(".splash-mark");
  const word = page.locator(".splash-word");
  await mark.waitFor({ timeout: 8000 });
  const signals = () => page.evaluate(() => window.signals);
  const expected = [["splash_signal", "animation"]];
  const reduced = reducedMotion === "reduce";
  assert.equal(await word.textContent(), "DeepAgent Studio");
  assert.equal(await page.locator("progress, [role=progressbar]").count(), 0);
  if (reduced) {
    assert.deepEqual(await signals(), expected, "skip the minimum duration for reduced motion");
    await page.clock.runFor(2100);
  } else {
    const initial = await mark.boundingBox();
    assert.ok(initial.width > 150 && Math.abs(initial.x + initial.width / 2 - 480) < 1);
    await page.clock.runFor(700);
    assert.equal((await mark.boundingBox()).width, 56);
    await page.clock.runFor(800);
    const opacity = await word.locator("span").evaluateAll(nodes => nodes.map(n => +getComputedStyle(n).opacity));
    assert.equal(opacity[0], 1);
    assert.equal(opacity.at(-1), 0);
    assert.ok(opacity.some(t => t > 0 && t < 1));
    await page.clock.runFor(525);
    assert.deepEqual(await signals(), []);
    await page.clock.runFor(75);
  }
  assert.deepEqual(await signals(), expected);
  assert.equal(await page.locator(".waiting").count(), 0);
  const settled = await mark.boundingBox();
  const title = await word.boundingBox();
  assert.ok(Math.abs(title.x - settled.x - settled.width - 14) < 1);
  assert.ok(Math.abs(settled.x + title.x + title.width - 960) < 1);
  await page.clock.runFor(500);
  assert.equal(await page.locator(".splash-status").isVisible(), reduced);
  const animations = await page.evaluate(() =>
    document.getAnimations().filter(a => a instanceof CSSAnimation).map(a => a.animationName).sort());
  assert.deepEqual(animations, reduced ? [] : ["lightwave", "ripple", "shine"]);
  await page.clock.runFor(2000);
  assert.deepEqual(await mark.boundingBox(), settled);
  assert.deepEqual(await word.boundingBox(), title);
  assert.deepEqual(await signals(), expected, "the glimmer must not restart the intro or signal twice");
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const browser = await chromium.launch({ channel: process.platform === "win32" ? "msedge" : undefined });
  try {
    await check(browser, "no-preference");
    await check(browser, "reduce");
    console.log("PASS splash handoff, glimmer and reduced motion");
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
