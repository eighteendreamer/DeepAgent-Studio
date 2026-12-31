// Run with CONVERSATION_RAIL_PLAYWRIGHT pointing at an external Playwright package if needed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.CONVERSATION_RAIL_PLAYWRIGHT || "playwright");
delete process.env.NODE_PATH;

async function main() {
  const root = path.resolve(__dirname, "..");
  const output = path.join(root, "target/conversation-rail");
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, "index.html"), '<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="../../scripts/conversation-rail-verification.tsx"></script></body></html>');
  const { createServer } = await import("vite");
  const server = await createServer({ root, cacheDir: path.join(output, "vite-cache"),
    optimizeDeps: { entries: [path.join(output, "index.html")] },
    server: { host: "127.0.0.1", port: 1437, strictPort: true } });
  await server.listen();
  let browser;
  let page;
  const errors = [], results = [];
  try {
    const executablePath = [process.env["ProgramFiles(x86)"], process.env.ProgramFiles].filter(Boolean)
      .map(dir => path.join(dir, "Microsoft/Edge/Application/msedge.exe")).find(file => fs.existsSync(file));
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
    page.on("pageerror", error => errors.push(error.message));
    await page.addInitScript(() => {
      window.__railLongTasks = [];
      new PerformanceObserver(list => window.__railLongTasks.push(...list.getEntries().map(entry => entry.duration)))
        .observe({ type: "longtask", buffered: true });
      document.addEventListener("click", event => {
        if (event.target.closest("[data-rail-index]")) window.__railClickAt = performance.now();
      }, true);
    });
    await page.goto("http://127.0.0.1:1437/target/conversation-rail/index.html", { waitUntil: "networkidle", timeout: 120000 });
    const state = () => page.locator("[data-fixture-state]").evaluate(node => ({ session: Number(node.dataset.session), count: Number(node.dataset.count) }));
    const settle = () => page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const checkTick = async (tick, mode) => {
      const style = await tick.evaluate(node => {
        const css = getComputedStyle(node);
        const line = getComputedStyle(node.firstElementChild);
        const shadowVisible = css.boxShadow !== "none" && css.boxShadow.split(/,\s*(?=rgba?\()/).some(shadow => {
          if (shadow.startsWith("rgba(0, 0, 0, 0) ")) return false;
          const lengths = shadow.replace(/rgba?\([^)]*\)|\binset\b/g, "").trim().split(/\s+/);
          return !lengths.every(length => Number.parseFloat(length) === 0);
        });
        return { background: css.backgroundColor, border: css.borderWidth, shadow: css.boxShadow, shadowVisible,
          outlineVisible: css.outlineStyle !== "none" && css.outlineWidth !== "0px" && css.outlineColor !== "rgba(0, 0, 0, 0)",
          children: node.children.length, lineHeight: line.height,
          lineWidth: node.firstElementChild.getBoundingClientRect().width, opacity: line.opacity };
      });
      assert.equal(style.background, "rgba(0, 0, 0, 0)", `${mode}: ${JSON.stringify(style)}`);
      assert.equal(style.border, "0px", mode);
      assert.equal(style.shadowVisible, false, `${mode}: ${JSON.stringify(style)}`);
      assert.equal(style.outlineVisible, false, mode);
      assert.equal(style.children, 1, "each tick contains only one line");
      assert.equal(style.lineHeight, "2px", mode);
      if (mode === "keyboard") {
        assert.equal(style.lineWidth, 32, "keyboard focus extends the line instead of drawing a box");
        assert.equal(style.opacity, "1", mode);
      }
      results.push({ tickStyle: mode, ...style });
    };
    const checkPreview = async () => {
      const preview = page.locator('[data-slot="hover-card-content"]');
      await page.waitForFunction(() => {
        const node = document.querySelector('[data-slot="hover-card-content"]');
        return node && getComputedStyle(node).opacity === "1";
      });
      const shape = await preview.evaluate(node => {
        const user = node.querySelector("[data-rail-preview-user]");
        const answer = node.querySelector("[data-rail-preview-answer]");
        const css = answer && getComputedStyle(answer);
        return { children: user?.parentElement.children.length, userBubble: !!user && getComputedStyle(user).borderRadius !== "0px",
          userText: user?.textContent, answerText: answer?.textContent,
          lines: css?.webkitLineClamp, answerHeight: answer?.clientHeight, lineHeight: Number.parseFloat(css?.lineHeight),
          scrollHeight: node.scrollHeight, height: node.clientHeight, width: node.clientWidth };
      });
      assert.equal(shape.children, 2, "preview contains only the user bubble and final reply excerpt");
      assert.ok(shape.userBubble && shape.userText.includes("问题 501"), JSON.stringify(shape));
      assert.ok(shape.answerText.startsWith("第 501 轮回答") && !shape.answerText.includes("用于检查展开"), JSON.stringify(shape));
      assert.equal(shape.lines, "3", JSON.stringify(shape));
      assert.ok(shape.answerHeight <= shape.lineHeight * 3, JSON.stringify(shape));
      assert.equal(shape.scrollHeight, shape.height, "preview has no oversized scroll area");
      assert.ok(shape.width <= 320, JSON.stringify(shape));
      results.push({ preview: shape });
    };
    const jump = async index => {
      const { session } = await state();
      const key = `s${session}-t${index}`;
      const wasMounted = await page.locator(`[data-timeline-turn="${key}"]`).count() > 0;
      // The rail already pads both ends to center the first and last ticks.
      await page.locator("[data-rail-scroll]").evaluate((rail, index) => { rail.scrollTop = index * 14; }, index);
      const tick = page.locator(`[data-rail-index="${index}"]`);
      await tick.waitFor();
      await tick.click();
      await page.waitForFunction(key => {
        const container = document.querySelector("[data-chat-scroll]");
        const row = document.querySelector(`[data-timeline-turn="${key}"]`);
        if (!row) return false;
        const offset = row.getBoundingClientRect().top - container.getBoundingClientRect().top;
        const clamped = container.scrollHeight - container.clientHeight - container.scrollTop <= 1;
        return Math.abs(offset - 16) <= 1 || (clamped && offset >= 16 && offset < container.clientHeight);
      }, key);
      await settle();
      const result = await page.evaluate(({ key, wasMounted }) => {
        const container = document.querySelector("[data-chat-scroll]");
        const row = document.querySelector(`[data-timeline-turn="${key}"]`);
        return { key, wasMounted, offset: row.getBoundingClientRect().top - container.getBoundingClientRect().top,
          latencyMs: performance.now() - window.__railClickAt,
          mountedTurns: document.querySelectorAll("[data-timeline-turn]").length,
          mountedTicks: document.querySelectorAll("[data-rail-index]").length };
      }, { key, wasMounted });
      assert.ok(Math.abs(result.offset - 16) <= 1 || index === (await state()).count - 1, JSON.stringify(result));
      results.push(result);
      return key;
    };

    const { browserLanguages, testI18n } = require("./test-i18n.cjs");
    await page.locator('[data-fixture-count="2"]').click();
    for (const language of browserLanguages) {
      const { t } = testI18n(language);
      await page.evaluate(async lng => {
        const { default: i18n } = await import("/src/i18n.ts");
        await i18n.changeLanguage(lng);
      }, language);
      const nav = page.getByRole("navigation", { name: t("conversationRail.label"), exact: true });
      await nav.waitFor();
      await page.locator("[data-process-toggle]").first().getByText(t("chatTimeline.deepExplore"), { exact: true }).waitFor();
      assert.equal(await nav.locator('[data-rail-index="0"]').getAttribute("aria-label"),
        t("conversationRail.turn", { count: 1, prompt: "问题 1：如何精确跳转到对应轮次？" }), language);
    }
    process.stdout.write(`${browserLanguages.length} locales verified\n`);

    for (const count of [2, 48, 49, 200, 1000]) {
      process.stdout.write(`Checking ${count} turns\n`);
      await page.locator(`[data-fixture-count="${count}"]`).click();
      await page.locator("[data-conversation-rail]").waitFor();
      await jump(0);
      await jump(Math.floor(count / 2));
      await jump(count - 1);
      if (count > 48) {
        const last = results.at(-1);
        assert.ok(last.mountedTurns < 25, JSON.stringify(last));
        assert.ok(last.mountedTicks < 100, JSON.stringify(last));
      }
    }

    const key = await jump(500);
    const readOffset = () => page.locator(`[data-timeline-turn="${key}"]`).evaluate(node => node.getBoundingClientRect().top - document.querySelector("[data-chat-scroll]").getBoundingClientRect().top);
    await page.locator("[data-fixture-append]").click();
    await settle();
    assert.ok(Math.abs(await readOffset() - 16) <= 1, "streaming moved the navigation anchor");
    // Expanding the preceding measured row changes the target's prefix.
    await page.locator(`[data-timeline-turn="${key}"]`).getByText("深度探索", { exact: false }).first().click();
    await settle();
    assert.ok(Math.abs(await readOffset() - 16) <= 1, "process expansion moved the anchor");
    const previousKey = key.replace(/t500$/, "t499");
    // Simulate a preceding mounted row changing size without scrolling it into view.
    const previousToggle = page.locator(`[data-timeline-turn="${previousKey}"] [data-process-toggle]`);
    await previousToggle.evaluate(button => button.click());
    await settle();
    assert.ok(Math.abs(await readOffset() - 16) <= 1, "preceding row expansion moved the anchor");
    // Existing message-edit / process animations are independent of rail hover.
    // Wait for their actual completion markers before measuring this interaction.
    await page.waitForFunction(() => !document.querySelector('[data-timeline-root] [data-edit-animating="true"]')
      && Array.from(document.querySelectorAll('[data-spring-disclosure="height"][aria-hidden="false"]'))
        .every(node => node.style.height === "auto"));
    await settle();

    // Pointer animation must not mutate or remount the transcript.
    await page.mouse.move(700, 200);
    await page.evaluate(() => {
      window.__railTranscriptMutations = 0;
      window.__railMutationSamples = [];
      window.__railMutationObserver = new MutationObserver(records => {
        window.__railTranscriptMutations += records.length;
        for (const record of records) if (window.__railMutationSamples.length < 15) window.__railMutationSamples.push({
          type: record.type, attribute: record.attributeName, target: record.target.outerHTML?.slice(0, 300),
        });
      });
      window.__railMutationObserver.observe(document.querySelector("[data-timeline-root]"), { subtree: true, childList: true, characterData: true, attributes: true });
      window.__railLongTasks = [];
    });
    const box = await page.locator("[data-rail-scroll]").boundingBox();
    for (let step = 0; step < 60; step++) await page.mouse.move(box.x + 10, box.y + 20 + (step * 7) % (box.height - 40));
    await settle();
    const hover = await page.evaluate(() => {
      window.__railMutationObserver.disconnect();
      return { transcriptMutations: window.__railTranscriptMutations, samples: window.__railMutationSamples, longTasks: window.__railLongTasks };
    });
    assert.equal(hover.transcriptMutations, 0, JSON.stringify(hover));
    results.push({ hover });
    const tick = page.locator(`[data-rail-index="500"]`);
    await page.mouse.move(700, 200);
    await page.locator("[data-rail-scroll]").evaluate(rail => { rail.scrollTop = 500 * 14; });
    await settle();
    await tick.hover();
    await page.locator('[data-slot="hover-card-content"]').waitFor();
    await checkTick(tick, "light hover");
    await checkPreview();
    await page.screenshot({ path: path.join(output, "rail-compact-light.png") });
    await page.locator("[data-fixture-theme]").click();
    await page.locator('[data-slot="hover-card-content"]').waitFor({ state: "detached" });
    await page.waitForFunction(() => !document.documentElement.classList.contains("theme-color-transition"));
    await tick.hover();
    await page.locator('[data-slot="hover-card-content"]').waitFor();
    await checkTick(tick, "dark hover");
    await checkPreview();
    await page.screenshot({ path: path.join(output, "rail-compact-dark.png") });

    const transcriptTop = await page.locator("[data-chat-scroll]").evaluate(node => node.scrollTop);
    const preview = page.locator('[data-slot="hover-card-content"]');
    await preview.hover();
    await page.mouse.wheel(0, 400);
    await settle();
    assert.equal(await page.locator("[data-chat-scroll]").evaluate(node => node.scrollTop), transcriptTop,
      "preview wheel leaked into the transcript");
    await page.mouse.move(700, 200);
    await page.setViewportSize({ width: 1440, height: 600 });
    await page.waitForFunction(() => {
      const rail = document.querySelector("[data-rail-scroll]");
      const tick = document.querySelector('[data-rail-index][aria-current="location"]');
      return rail && tick && tick.getBoundingClientRect().top >= rail.getBoundingClientRect().top
        && tick.getBoundingClientRect().bottom <= rail.getBoundingClientRect().bottom;
    });
    await page.setViewportSize({ width: 1440, height: 1000 });

    await page.mouse.move(700, 200);
    await tick.focus();
    await page.keyboard.press("Home");
    await page.locator('[data-rail-index="0"]:focus-visible').waitFor();
    await settle();
    await page.locator('[data-rail-index="0"]').evaluate(async node => {
      await Promise.all(node.getAnimations({ subtree: true }).map(animation => animation.finished));
    });
    await checkTick(page.locator('[data-rail-index="0"]'), "keyboard");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.querySelector('[data-rail-index="0"]')?.getAttribute("aria-current") === "location");
    await checkTick(page.locator('[data-rail-index="0"]'), "clicked");
    await page.keyboard.press("End");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.querySelector('[data-rail-index="999"]')?.getAttribute("aria-current") === "location");

    await page.locator("[data-chat-scroll]").hover();
    await page.mouse.wheel(0, 1000000);
    await page.waitForFunction(() => {
      const c = document.querySelector("[data-chat-scroll]");
      return c.scrollHeight - c.clientHeight - c.scrollTop <= 1;
    });
    await page.locator("[data-fixture-append]").click();
    await settle();
    await page.waitForFunction(() => {
      const c = document.querySelector("[data-chat-scroll]");
      return c.scrollHeight - c.clientHeight - c.scrollTop <= 1;
    });

    await page.locator("[data-fixture-narrow]").click();
    await page.locator("[data-conversation-rail]").waitFor({ state: "detached" });
    await page.locator("[data-fixture-narrow]").click();
    await page.locator("[data-conversation-rail]").waitFor();
    await jump(300);
    await page.locator("[data-fixture-session]").click();
    await page.waitForFunction(() => {
      const c = document.querySelector("[data-chat-scroll]");
      return c.scrollHeight - c.clientHeight - c.scrollTop <= 1;
    });

    // Crossing the virtualization boundary must preserve an explicit navigation target.
    await page.locator('[data-fixture-count="48"]').click();
    const boundaryKey = await jump(20);
    await page.locator("[data-fixture-add-turn]").click();
    await page.waitForFunction(key => {
      const row = document.querySelector(`[data-timeline-turn="${key}"]`);
      const c = document.querySelector("[data-chat-scroll]");
      return row && Math.abs(row.getBoundingClientRect().top - c.getBoundingClientRect().top - 16) <= 1;
    }, boundaryKey);
    await page.locator('[data-fixture-count="1"]').click();
    await page.locator("[data-conversation-rail]").waitFor({ state: "detached" });

    assert.deepEqual(errors, [], errors.join("\n"));
    fs.writeFileSync(path.join(output, "results.json"), JSON.stringify({ results, errors }, null, 2));
    process.stdout.write(JSON.stringify({ passed: true, output, results }, null, 2) + "\n");
  } catch (error) {
    if (page) {
      await page.screenshot({ path: path.join(output, "failure.png") }).catch(() => {});
      const state = await page.evaluate(() => ({ text: document.body.innerText.slice(0, 1000),
        scroll: Array.from(document.querySelectorAll("[data-chat-scroll], [data-conversation-rail]"), node => ({
          tag: node.outerHTML.slice(0, 250), height: node.clientHeight, scrollHeight: node.scrollHeight, top: node.scrollTop,
        })) })).catch(() => null);
      fs.writeFileSync(path.join(output, "failure.json"), JSON.stringify({ error: error.message, errors, results, state }, null, 2));
    }
    throw error;
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(error => { process.stderr.write(error.stack + "\n"); process.exitCode = 1; });
