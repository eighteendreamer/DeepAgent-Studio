// Run against the desktop dev server, or set DEEPAGENT_PREVIEW_URL to a built preview.
const assert = require("node:assert/strict");
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || "playwright");
const base = process.env.DEEPAGENT_PREVIEW_URL || "http://127.0.0.1:1420/";

async function checkSplash(browser, reduced) {
  const display = { width: 2048, height: 1152 };
  const workArea = reduced ? { width: 2000, height: 1152 } : { width: 2048, height: 1104 };
  const page = await browser.newPage({
    screen: display,
    viewport: reduced ? workArea : { width: 960, height: 240 },
    deviceScaleFactor: 1.25,
    colorScheme: reduced ? "dark" : "light",
    reducedMotion: reduced ? "reduce" : "no-preference",
  });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  const language = reduced ? "ka" : "zh-HK";
  await page.addInitScript(lng => localStorage.setItem("appLanguage", lng), language);
  // Keep the standalone WebView alive after the native gate would close it.
  await page.addInitScript(area => {
    Object.defineProperties(screen, { availWidth: { value: area.width }, availHeight: { value: area.height } });
    window.signals = [];
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => window.signals.push([command, args.kind]),
    };
  }, workArea);
  await page.goto(new URL("splash.html", base).href);
  const paper = page.locator(".opening-paper");
  if (!reduced) {
    // Reproduce WebView2 reporting the legacy client size before its first resize.
    assert.equal(await paper.count(), 0, "the intro must wait for the work area");
    assert.deepEqual(await page.evaluate(() => window.signals), []);
    await page.setViewportSize(workArea);
  }
  await paper.waitFor();
  const viewport = page.viewportSize();
  assert.deepEqual(await paper.boundingBox(), { x: 0, y: 0, ...viewport });
  const board = page.locator(".opening-board");
  const initial = await board.boundingBox();
  assert.ok(initial.width >= viewport.width * 0.8);
  if (reduced) {
    // Check the same stage on rotation and on an ultrawide display.
    for (const size of [{ width: 900, height: 1440 }, { width: 3440, height: 1440 }, viewport]) {
      await page.setViewportSize(size);
      assert.deepEqual(await paper.boundingBox(), { x: 0, y: 0, ...size });
      const rect = await board.boundingBox();
      assert.ok(Math.abs(rect.x * 2 + rect.width - size.width) < 1);
      assert.ok(Math.abs(rect.y * 2 + rect.height - size.height) < 1);
      assert.ok(rect.width >= size.width * 0.6 && rect.width <= size.width * 0.85);
      assert.ok(rect.height < size.height * 0.25);
    }
  }
  assert.equal(await paper.evaluate(el => getComputedStyle(el).backgroundColor),
    reduced ? "rgb(18, 20, 27)" : "rgb(250, 251, 254)");
  assert.equal(await page.locator(".opening-type-ink").textContent(), "DeepAgent Studio");
  if (!reduced) {
    await page.locator(".whale-outline").waitFor({ state: "attached" });
    assert.deepEqual(await page.evaluate(() => window.signals), []);
    assert.equal(await paper.evaluate(el => getComputedStyle(el, "::before").backgroundImage), "none");
    assert.deepEqual(await page.locator(".opening-board svg").evaluateAll(elements =>
      elements.map(el => el.getAttribute("class"))), ["opening-whale", "opening-word"],
      "only the logo and wordmark are drawn on the plain background");
    assert.ok(await page.locator(".op-guide").count() > 0);
    assert.ok(await page.locator(".op-edge").count() > 0);
    assert.equal(await page.locator(".type-glyph").evaluateAll(letters =>
      letters.map(el => el.dataset.char).join("")), "DeepAgentStudio");
    const widths = await page.locator(".whale-outline > *, .opening-type-lines path, .op-guide, .op-edge").evaluateAll(paths =>
      paths.map(path => parseFloat(getComputedStyle(path).strokeWidth) * path.getScreenCTM().a * devicePixelRatio));
    assert.ok(widths.length > 15 && widths.every(w => Math.abs(w - 1) < .01),
      "each stroke should occupy one physical pixel on the desktop");
    await page.waitForFunction(() => {
      const offset = selector => parseFloat(getComputedStyle(document.querySelector(selector)).strokeDashoffset);
      return offset(".type-outer") < .95 && offset(".type-counter") >= 1 &&
        offset(".type-glyph:last-child .type-outer") >= 1;
    }, null, { timeout: 3000 });
    await page.waitForFunction(() => {
      const clip = getComputedStyle(document.querySelector(".opening-mark")).clipPath;
      const percent = parseFloat(clip.slice("inset(".length));
      return percent > 25 && percent < 75;
    }, null, { timeout: 5000 });
    const pour = await page.evaluate(() => {
      const mark = getComputedStyle(document.querySelector(".opening-mark"));
      const ink = getComputedStyle(document.querySelector(".opening-type-ink"));
      const levels = [...document.querySelectorAll(".op-level")].map(el =>
        new DOMMatrix(getComputedStyle(el).transform).f / el.ownerSVGElement.viewBox.baseVal.height);
      return { clip: mark.clipPath, opaque: mark.opacity === "1" && ink.opacity === "1", levels };
    });
    assert.ok(pour.opaque, "the colours rise from the bottom without fading in");
    assert.ok(pour.levels.length === 3 && pour.levels.every(level =>
      Math.abs(level - parseFloat(pour.clip.slice("inset(".length)) / 100) < .01),
      "the whale and both lettering masks must share a horizontal fill level");
    assert.ok(await page.locator(".op-guide").evaluateAll(paths =>
      paths.every(el => parseFloat(getComputedStyle(el).strokeDashoffset) <= -1)),
      "the construction lines retract before the colour arrives");
    assert.ok(await page.locator(".whale-outline > *, .opening-type-lines path, .op-edge").evaluateAll(paths =>
      paths.every(el => Math.abs(parseFloat(getComputedStyle(el).strokeDashoffset)) < 1e-6)),
      "all contours should close before the fill settles");
    assert.deepEqual(await page.evaluate(() => window.signals), []);
  } else {
    assert.equal(await page.evaluate(() => document.getAnimations().length), 0);
  }
  await page.waitForFunction(() => window.signals.length === 1, null, { timeout: reduced ? 1000 : 5000 });
  assert.equal(await page.locator(".opening-whale").count(), 0);
  const resting = await page.locator(".opening-mark").boundingBox();
  await page.locator(".opening-status").waitFor();
  await page.waitForFunction(({ language, text }) => {
    const status = document.querySelector(".opening-status");
    return status?.lang === language && status.textContent === text;
  }, { language, text: require(`../src/locales/${language}.json`).splash.starting });
  assert.deepEqual(await page.locator(".opening-mark").boundingBox(), resting);
  assert.deepEqual(await page.evaluate(() => window.signals), [["splash_signal", "animation"]]);
  assert.deepEqual(errors, []);
  await page.close();
}

async function checkPacing(browser) {
  const display = { width: 1440, height: 900 };
  const page = await browser.newPage({ viewport: display, screen: display, reducedMotion: "no-preference" });
  await page.addInitScript(() => { window.__TAURI_INTERNALS__ = { invoke: async () => {} }; });
  await page.goto(new URL("splash.html", base).href);
  await page.locator(".is-drawing").waitFor();
  const { strokes, fill } = await page.evaluate(() => {
    const animations = document.getAnimations();
    for (const animation of animations) {
      animation.pause();
      animation.currentTime = 0;
    }
    const strokes = animations.filter(a => a.animationName === "opening-trace").map(a => {
      const { delay, duration } = a.effect.getTiming();
      return [0, .25, .5, .75, 1].map(t => {
        a.currentTime = delay + duration * t;
        return parseFloat(getComputedStyle(a.effect.target).strokeDashoffset);
      });
    });
    const mark = animations.find(a => a.animationName === "opening-pour-mark");
    const fill = Array.from({ length: 8 }, (_, i) => {
      mark.currentTime = mark.effect.getTiming().delay + i * 180;
      return parseFloat(getComputedStyle(mark.effect.target).clipPath.slice("inset(".length));
    });
    return { strokes, fill };
  });
  const steps = samples => samples.slice(1).map((x, i) => samples[i] - x);
  assert.ok(strokes.length > 25 && strokes.every(samples => {
    const speeds = steps(samples);
    return Math.max(...speeds) > 2 * Math.min(...speeds);
  }), "each stroke should visibly change speed");
  assert.ok(new Set(strokes.map(s => s[1].toFixed(2))).size >= 3, "strokes should have distinct rhythms");
  const rise = steps(fill);
  assert.ok(rise.every(speed => speed > 0) &&
    Math.max(...rise.slice(2, 5)) > 2 * Math.max(rise[0], rise.at(-1)),
    "the colour should accelerate through the letters, then slow down");
  await page.close();
}

async function checkCollapsedSidebar(browser) {
  const page = await browser.newPage({ viewport: { width: 375, height: 812 } });
  await page.addInitScript(() => {
    localStorage.setItem("onboarding_complete", "true");
    window.flew = false;
    document.addEventListener("animationstart", event => {
      if (event.animationName === "opening-land") window.flew = true;
    });
  });
  await page.goto(new URL("?opening=1", base).href);
  await page.locator(".opening-word").waitFor();
  await page.locator(".studio-opening").waitFor({ state: "detached" });
  assert.equal(await page.evaluate(() => window.flew), false, "never land on a hidden header or the home button");
  await page.close();
}

async function checkFlight(browser, onboarding) {
  const page = await browser.newPage({ viewport: onboarding ? { width: 1280, height: 800 } : { width: 2048, height: 1152 } });
  await page.addInitScript(firstLaunch => {
    if (!firstLaunch) localStorage.setItem("onboarding_complete", "true");
    window.phases = [];
    document.addEventListener("animationstart", event => {
      if (event.animationName.startsWith("opening-")) window.phases.push(event.animationName);
    });
    // Capture the last animated frame before the stage removes itself.
    document.addEventListener("animationend", event => {
      if (event.animationName !== "opening-land" || !event.target.matches(".opening-mark")) return;
      const mark = event.target;
      const target = document.querySelector("[data-opening-target]");
      const word = document.querySelector(".opening-word");
      const letters = word.querySelector(".opening-type-ink");
      const label = target.querySelector("span");
      const wordRect = word.getBoundingClientRect().toJSON();
      wordRect.width = letters.getSubStringLength(0, label.textContent.length) * wordRect.width / word.viewBox.baseVal.width;
      window.landing = {
        hidden: getComputedStyle(target).visibility,
        from: mark.getBoundingClientRect().toJSON(),
        to: target.querySelector("img").getBoundingClientRect().toJSON(),
        word: wordRect,
        label: label.getBoundingClientRect().toJSON(),
        studio: getComputedStyle(word.querySelector(".opening-studio")).opacity,
        wizard: target.matches(".onboarding-wordmark"),
      };
    }, true);
  }, onboarding);
  await page.goto(new URL("?opening=1", base).href);
  await page.waitForFunction(() => window.landing, null, { timeout: 20000 });
  const { landing, phases } = await page.evaluate(() => ({ landing: window.landing, phases: window.phases }));
  assert.equal(landing.hidden, "hidden");
  assert.equal(landing.wizard, onboarding);
  assert.equal(landing.studio, onboarding ? "1" : "0");
  assert.equal(landing.label.left - landing.to.right, onboarding ? 9 : 4);
  assert.deepEqual([...new Set(phases.filter(name =>
    ["opening-trace", "opening-retract", "opening-pour-mark", "opening-land"].includes(name)))],
    ["opening-trace", "opening-retract", "opening-pour-mark", "opening-land"]);
  for (const axis of ["x", "y", "width", "height"]) {
    assert.ok(Math.abs(landing.from[axis] - landing.to[axis]) < 1, "landing " + axis);
    assert.ok(Math.abs(landing.word[axis] - landing.label[axis]) < 1,
      "wordmark " + axis + ": " + landing.word[axis] + " vs " + landing.label[axis]);
  }
  assert.equal(await page.locator(".studio-opening, [data-opening-target]").count(), 0);
  const destination = page.locator(onboarding ? ".onboarding-wordmark img" : ".sidebar-wordmark img");
  assert.equal(await destination.isVisible(), true);
  if (!onboarding) {
    assert.equal(await page.locator(".app-navigation-home img").count(), 0);
    await page.locator('[data-nav="new-chat"]').click();
    await page.locator(".app-navigation-home").click();
    assert.equal(await page.locator(".app-navigation-home").getAttribute("aria-current"), "page");
  }
  await page.close();
}

(async () => {
  const browser = await chromium.launch({ channel: process.platform === "win32" ? "msedge" : undefined });
  try {
    await Promise.all([checkSplash(browser, false), checkSplash(browser, true), checkPacing(browser)]);
    await checkFlight(browser, false);
    await checkFlight(browser, true);
    await checkCollapsedSidebar(browser);
    console.log("PASS splash drawing, fill, gate, reduced motion, home and onboarding handoffs");
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
