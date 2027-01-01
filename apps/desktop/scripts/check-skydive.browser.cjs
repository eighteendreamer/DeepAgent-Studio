// Run against the desktop Vite server. Real panel and IPC wrappers, synthetic media only.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");

const dir = path.resolve(__dirname, "../target/skydive-ui");
fs.mkdirSync(dir, { recursive: true });
fs.writeFileSync(path.join(dir, "index.html"), `<!DOCTYPE html><meta charset="utf-8"><div id="root"></div>
<script type="module" src="./panel.tsx?run=${Date.now()}"></script>`);
fs.writeFileSync(path.join(dir, "panel.tsx"), `
import React from "react";
import {createRoot} from "react-dom/client";
import {emit} from "@tauri-apps/api/event";
import {runChat} from "/src/api";
import {mockIPC, mockWindows} from "@tauri-apps/api/mocks";
import i18n from "/src/i18n";
import "/src/styles.css";
import {bootstrapTheme} from "/src/theme/themeBootstrap";
window.applyTheme = bootstrapTheme;
bootstrapTheme();
import {DASSkydivePanel} from "/src/components/DASSkydivePanel";
mockWindows("main");
const f = window.fixture = {calls:[], turns:[], aborted:[], text:"first", key:0};
mockIPC(async (name,args) => {
  if (name === "start_chat_v2") {
    f.admission = args;
    await new Promise(resolve => f.ack = resolve);
    return {run_id:args.runId, session_id:"synthetic"};
  }
  if (name === "cancel_run") {
    f.cancelled = args.runId;
    await emit("session://completed", {run_id:args.runId, session_id:"synthetic",status:"cancelled"});
    return {accepted:true, state:"cancelling"};
  }
  if (!name.startsWith("skydive_")) return;
  f.calls.push([name, args]);
  if (f.fail === name) throw new Error("device unavailable");
  if (f.wait === name) await new Promise(resolve => f.release = resolve);
  if (name === "skydive_open") return String(++f.key);
  if (name === "skydive_voice_stop") return f.text;
}, {shouldMockEvents:true});
f.expire = key => emit("skydive://closed", key);
const root = createRoot(document.getElementById("root"));
f.show = (open=true) => root.render(<DASSkydivePanel open={open} onClose={() => f.show(false)}
  onSubmit={async ({skydiveSession,text,signal}) => {
    f.turns.push([skydiveSession,text]);
    signal.addEventListener("abort", () => f.aborted.push(skydiveSession));
    if (f.wait === "admission") {
      try {
        await runChat(text, () => {}, undefined, null, "voice-only", "local", null, [], null,
          false, [], undefined, signal, undefined, undefined, skydiveSession);
      } catch (error) { f.terminal = error.status || String(error); }
    }
    if (f.wait === "submit") await new Promise(resolve => f.release = resolve);
    return true;
  }} />);
i18n.changeLanguage("zh").then(()=>f.show());
`);

(async () => {
  const browser = await chromium.launch({ headless: true, channel: "msedge" });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(6000);
    page.on("pageerror", error => console.error(error.message));
    await page.goto(pathToFileURL(path.resolve(__dirname, "../../../docs/design/DESIGN.html")).href);
    assert.ok(await page.locator("body").innerText());
    await page.goto((process.env.DESKTOP_UI_URL || "http://localhost:1420") + "/target/skydive-ui/index.html");
    const dialog = page.locator("[data-skydive-permissions]");
    const island = page.locator("[data-skydive-panel]");
    const allow = dialog.locator("button").last();
    const mic = island.locator("button").first();
    const close = island.locator("button").last();
    const show = async (wait, fail) => {
      await page.evaluate(([wait, fail]) => {
        Object.assign(window.fixture, {wait, fail, release: undefined});
        window.fixture.show();
      }, [wait, fail]);
      await dialog.waitFor();
    };
    const release = async () => {
      await page.evaluate(() => window.fixture.release());
      await page.waitForTimeout(80);
    };
    await dialog.waitFor();
    assert.deepEqual(await page.evaluate(() => window.fixture.calls), []);
    for (const colorScheme of ["dark", "light"]) {
      await page.emulateMedia({ colorScheme });
      await page.evaluate(() => window.applyTheme());
      assert.equal(await page.locator("html").evaluate(el => el.classList.contains("dark")), colorScheme === "dark");
      await page.screenshot({path: path.join(dir,"permission-" + colorScheme + ".png"), animations: "disabled"});
    }
    await dialog.locator("label").last().click();
    assert.ok(await allow.isDisabled());
    await dialog.locator("label").last().click();
    await dialog.locator("label").first().click();
    await allow.click();
    await island.waitFor();
    await page.evaluate(() => window.fixture.show());
    await mic.click();
    await island.getByText("first").waitFor();
    await page.evaluate(() => {window.fixture.text = "second"; window.fixture.wait = "submit";});
    await mic.click();
    await mic.click();
    await page.waitForFunction(() => window.fixture.turns.length === 2);
    assert.ok(await mic.isDisabled());
    await page.screenshot({ path: path.join(dir,"voice.png") });
    await close.click();
    await island.waitFor({ state: "hidden" });
    await release();
    const { calls, turns, aborted } = await page.evaluate(() => window.fixture);
    assert.deepEqual(calls[0], ["skydive_open", {screen:false, microphone:true}]);
    assert.deepEqual(calls.map(([name]) => name), ["skydive_open","skydive_voice_start","skydive_voice_stop","skydive_voice_start","skydive_voice_stop","skydive_close"]);
    assert.deepEqual(turns, [["1","[DAS-Skydive] first"],["1","[DAS-Skydive] second"]]);
    assert.ok(aborted.includes("1"));

    for (const wait of ["skydive_open","skydive_voice_start","skydive_voice_stop"]) {
      await show(wait);
      await allow.click();
      if (wait === "skydive_voice_stop") await mic.click();
      await page.waitForFunction(() => !!window.fixture.release);
      await page.keyboard.press("Escape");
      await release();
      assert.equal(await island.count(), 0);
      assert.equal(await page.evaluate(() => window.fixture.turns.length), 2);
      assert.equal(await page.evaluate(() => window.fixture.calls.at(-1)[0]), "skydive_close");
    }
    await show(null, "skydive_voice_start");
    await allow.click();
    await dialog.getByText(/device unavailable/).waitFor();
    assert.equal(await page.evaluate(() => window.fixture.calls.at(-1)[0]), "skydive_close");
    await dialog.locator("button").first().click();
    await show();
    await allow.click();
    await island.waitFor();
    await page.evaluate(() => window.dispatchEvent(new Event("pagehide")));
    await island.waitFor({state:"hidden"});
    assert.equal(await page.evaluate(() => window.fixture.calls.at(-1)[0]), "skydive_close");
    await show();
    await allow.click();
    await island.waitFor();
    await page.evaluate(() => window.fixture.expire("old-window-session"));
    assert.equal(await island.count(), 1);
    await page.evaluate(() => window.fixture.expire(String(window.fixture.key)));
    await island.waitFor({state:"hidden"});

    await show("admission");
    await allow.click();
    await mic.click();
    await page.waitForFunction(() => !!window.fixture.ack || !!window.fixture.terminal);
    assert.equal(await page.evaluate(() => window.fixture.terminal), undefined);
    const admission = await page.evaluate(() => window.fixture.admission);
    assert.equal(admission.skydiveSession, await page.evaluate(() => String(window.fixture.key)));
    assert.deepEqual(admission.attachments, []);
    await close.click();
    await page.evaluate(() => window.fixture.ack());
    await page.waitForFunction(() => window.fixture.terminal === "cancelled");
    assert.equal(await page.evaluate(() => window.fixture.cancelled), "voice-only");
    console.log("Skydive pre-ACK cancellation, permissions, re-render, two turns, abort, late responses, startup failure, pagehide passed");
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
