// Run with node scripts/check-popup-motion.browser.cjs. Only the desktop IPC transport is replaced.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || "playwright");

async function main() {
  const root = path.resolve(__dirname, "..");
  const output = path.join(root, "target/popup-motion");
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, "index.html"), '<!doctype html><meta charset="utf-8"><div id="root"></div><script type="module" src="./fixture.tsx"></script>');
  fs.writeFileSync(path.join(output, "fixture.tsx"), `
    import React, { useState } from "react";
    import { createRoot } from "react-dom/client";
    import "/src/styles.css";
    import i18n from "/src/i18n";
    import "/src/icons";
    import { ThemeProvider, useThemeContext } from "/src/theme/ThemeProvider";
    import { AskUserQuestionCard } from "/src/components/AskUserQuestionCard";
    import { ComposerGoalBar } from "/src/components/ConversationModeCards";
    import { SidebarSectionGroup } from "/src/components/SidebarSectionGroup";
    import { ComposerActivityBar } from "/src/components/ComposerActivityBar";
    import { ChatSessionMenu } from "/src/components/ChatSessionMenu";
    import { NotificationSettingsSection } from "/src/components/settings/NotificationSettingsSection";
    import { initializeInteractionPreferences, setInteractionPreferences } from "/src/components/settings/interactionPreferences";
    i18n.changeLanguage("zh");
    initializeInteractionPreferences();
    window.setPrefs = setInteractionPreferences;
    window.saves = [];
    window.__TAURI_INTERNALS__ = { async invoke(command, args) {
      if (command === "set_window_translucent") return;
      if (command === "desktop_notification_settings") return {completion:"unfocused",permission:false,issue:false};
      if (command !== "desktop_notification_save") throw Error(command);
      window.saves.push(args.settings);
      return args.settings;
    }};
    function Controls() {
      const [objective, setObjective] = useState("检查侧栏");
      const [collapsed, setCollapsed] = useState(false);
      const ignore = () => {};
      return <main style={{maxWidth:560,margin:"auto",padding:24}}>
        <AskUserQuestionCard request={{question_id:"q",questions:[{question:"范围",multi_select:true,
          options:[{label:"对话区"},{label:"侧栏"}]}]}} onAnswer={ignore} onDecline={ignore}/>
        <SidebarSectionGroup section={{id:"sample",name:"设计"}} collapsed={collapsed} sessionCount={1}
          onToggle={() => setCollapsed(!collapsed)} onAddSection={ignore}>
          <button>检查菜单</button>
        </SidebarSectionGroup>
        <ComposerGoalBar goal={{objective,status:"paused",resumedAt:null,elapsedMs:0}}
          onEdit={setObjective} onToggle={ignore} onRemove={ignore}/>
        <NotificationSettingsSection/>
      </main>;
    }
    function Example() {
      window.setTheme = useThemeContext().setMode;
      const [open, toggle] = useState(false);
      const [position, move] = useState();
      const [pinned, pin] = useState(false);
      return <main style={{maxWidth:740,margin:"auto",padding:18}}>
        <ChatSessionMenu open={open} onOpenChange={v=>{toggle(v); if(!v) move(undefined)}}
          title="交互走查" pinned={pinned} onPin={()=>pin(!pinned)} contextMenuPosition={position}/>
        <div data-context onContextMenu={e=>{e.preventDefault();move({left:e.clientX, top:e.clientY});toggle(true)}}>右键会话</div>
        <NotificationSettingsSection/>
        <div style={{position:"fixed",bottom:20,left:0,right:0}}>
          <ComposerActivityBar runActive todos={["检查依赖","核对设置项","整理变更记录"].map((text,i)=>({id:String(i),text,status:i?"pending":"completed"}))}
            changes={[{path:"README.md", additions:1, deletions:0}]} />
        </div>
      </main>;
    }
    createRoot(document.querySelector("#root")).render(
      <ThemeProvider>{location.search ? <Controls/> : <Example/>}</ThemeProvider>
    );
  `);
  const { createServer } = await import("vite");
  const { default: react } = await import("@vitejs/plugin-react");
  const server = await createServer({
    root, configFile: false, cacheDir: "node_modules/.vite-popup-motion",
    optimizeDeps: { entries: [path.join(output, "index.html")] },
    plugins: [react()], server: { host: "127.0.0.1", port: Number(process.env.POPUP_TEST_PORT || 42189), watch: null },
  });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({headless:true, channel: process.env.UI_AUDIT_CHANNEL || "msedge"});
    const page = await browser.newPage({viewport:{width:1440,height:900}, reducedMotion:"no-preference"});
    const errors = [];
    page.on("pageerror", e => { errors.push(e.message); console.error(e.message); });
    page.setDefaultTimeout(3500);
    await page.goto(server.resolvedUrls.local[0] + "target/popup-motion/index.html", {waitUntil:"domcontentloaded", timeout:60000});
    const trigger = page.locator(".notification-trigger");
    await trigger.waitFor({timeout:30000});
    const panel = page.locator(".spring-surface").first();
    const enter = 305, exit = enter * .62;
    const expectMotion = async (ms, reversing = false) => {
      await page.waitForFunction(({ duration, reversing, opening }) => {
        const el = document.querySelector(".spring-surface");
        return el?.getAnimations().some(a => {
          const { duration: actual, easing } = a.effect.getTiming();
          const frames = a.effect.getKeyframes();
          const matches = reversing ? actual >= duration * .35 - .01 && actual <= duration + .01
            : Math.abs(actual - duration) < .01;
          return matches && easing === "cubic-bezier(0.378, 0.66, 0.21, 1)" &&
            frames.every(f => f.transform && !f.clipPath) && Number(frames.at(-1).opacity) === Number(opening);
        });
      }, { duration: ms, reversing, opening: ms === enter });
    };
    const settle = () => panel.evaluate(el => Promise.all(el.getAnimations({subtree:true}).map(a=>a.finished.catch(()=>{}))).then(()=>true));
    const close = async () => {
      await settle();
      await page.keyboard.press("Escape");
      await expectMotion(exit);
      await panel.waitFor({state:"detached"});
    };
    await trigger.click();
    await expectMotion(enter);
    await settle();
    const first = page.getByRole("menuitem").first();
    await first.hover();
    await page.waitForFunction(() => document.querySelector(".notification-highlight")?.style.transform === "translateY(0px)");
    await page.keyboard.press("ArrowDown");
    await page.waitForFunction(() => document.querySelector(".notification-highlight")?.style.transform !== "translateY(0px)");
    await close();
    await trigger.click();
    await expectMotion(enter);
    await page.keyboard.press("Escape");
    await expectMotion(exit, true);
    await trigger.click();
    await expectMotion(enter, true);
    await settle();
    assert.equal(await page.locator(".spring-surface").count(), 1);
    assert.equal(await panel.evaluate(el => el.inert), false);
    await page.keyboard.press("ArrowDown");
    await page.waitForFunction(() => document.activeElement?.getAttribute("role") === "menuitem");
    await close();
    assert.deepEqual(await page.evaluate(()=>window.saves), []);
    await page.mouse.move(2, 2);
    await trigger.press("Enter");
    await expectMotion(enter);
    await page.keyboard.press("End");
    await page.waitForFunction(()=>document.activeElement === document.querySelectorAll('[role="menuitem"]')[2]);
    await page.keyboard.press("Enter");
    await panel.waitFor({state:"detached"});
    assert.equal(await page.evaluate(()=>window.saves.at(-1).completion), "never");
    const todos = page.getByRole("button", {name:/^待办/});
    await todos.click();
    await expectMotion(enter);
    assert.equal(await panel.locator('[data-slot="item"]').count(), 3);
    // The list moves as one block. Its trigger and individual rows stay still.
    assert.ok(await panel.locator('[data-slot="item-group"]').evaluate(el => el.getAnimations().some(a =>
      a.effect.getTiming().duration === 305 && a.effect.getKeyframes()[0].transform === "translateY(19.75px)")));
    for (const target of [todos, panel.locator('[data-slot="item"]').first()]) {
      assert.equal(await target.evaluate(el => el.getAnimations().some(a =>
        a.effect.getKeyframes().some(f => f.transform))), false);
    }
    await close();
    await todos.click();
    await expectMotion(enter);
    await settle();
    await page.screenshot({path:path.join(output,"todos.png")});
    await page.mouse.click(10,10);
    await panel.waitFor({state:"detached"});
    const session = page.getByRole("button", {name:"交互走查"});
    await session.click();
    await expectMotion(enter);
    await settle();
    assert.equal(await page.getByRole("menuitem",{name:"分享"}).getAttribute("aria-disabled"),"true");
    await page.getByRole("menuitem",{name:"置顶",exact:true}).click();
    await expectMotion(exit);
    await panel.waitFor({state:"detached"});
    await page.locator("[data-context]").click({button:"right"});
    await expectMotion(enter);
    assert.equal(await page.getByRole("menuitem",{name:"取消置顶"}).count(),1);
    await close();
    for (const width of [768, 375]) {
      await page.setViewportSize({width, height:810});
      await page.evaluate(mode => window.setTheme(mode), width === 768 ? "dark" : "light");
      for (const [control, name] of [[session,"session"], [trigger,"notification"], [todos,"todos"]]) {
        await control.click();
        await expectMotion(enter);
        await settle();
        const box = await panel.boundingBox();
        assert.ok(box.x >= -1 && box.x + box.width <= width + 1, JSON.stringify(box));
        await page.screenshot({path:path.join(output, "panel-" + width + "-" + name + ".png")});
        await page.keyboard.press("Escape");
        await panel.waitFor({state:"detached"});
      }
    }
    // A submenu stays in its own portal during exit, without keeping focus or clipping the right edge.
    await session.press("Enter");
    await expectMotion(enter);
    await settle();
    for (const name of ["项目", "复制", "打开方式"]) {
      const owner = page.getByRole("menuitem", { name, exact: true });
      await owner.press("ArrowRight");
      const sub = page.locator('[role="menu"][data-side="right"], [role="menu"][data-side="left"]');
      await sub.waitFor();
      await page.waitForFunction(duration => Array.from(document.querySelectorAll('[role="menu"]')).some(el =>
        el.getAnimations().some(a => a.effect.getTiming().duration === duration)), enter);
      await sub.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)).then(() => true));
      const bounds = await sub.boundingBox();
      assert.ok(bounds.x >= 0 && bounds.x + bounds.width <= 375, JSON.stringify(bounds));
      await page.keyboard.press("ArrowLeft");
      await page.waitForFunction(() => document.querySelector('[role="menu"][data-state="closed"]')?.inert);
      await sub.waitFor({state:"detached"});
      assert.ok(await owner.evaluate(el => el === document.activeElement));
    }
    await close();
    await page.evaluate(()=>window.setPrefs({reduceMotion:"on"}));
    for (const control of [todos,trigger,session]) {
      await control.click();
      await panel.waitFor();
      assert.equal(await panel.evaluate(el=>el.getAnimations().length),0);
      await page.keyboard.press("Escape");
      await panel.waitFor({state:"detached"});
    }
    // The app persists this preference across fixture navigation.
    await page.evaluate(() => window.setPrefs({reduceMotion:"system"}));
    await page.setViewportSize({width:768, height:900});
    await page.goto(server.resolvedUrls.local[0] + "target/popup-motion/index.html?controls");
    const check = page.locator("[data-question-card] button[aria-pressed]").first();
    await check.press("Space");
    await page.waitForFunction(() => document.querySelector("[aria-pressed=true] path")?.getAnimations()
      .some(a => a.effect.getTiming().duration === 265 && a.effect.getKeyframes()[0].strokeDashoffset));
    await check.press("Space");
    assert.equal(await check.getAttribute("aria-pressed"), "false");

    const fold = page.locator(".sidebar-section-trigger");
    await fold.click();
    await page.waitForFunction(() => document.querySelector(".sidebar-section-content[inert]")?.getAnimations()
      .some(a => a.transitionProperty === "height" && a.effect.getTiming().duration === 345));
    await fold.click();
    await page.getByRole("button", {name:"检查菜单"}).waitFor();

    const pencil = page.locator("[data-composer-goal] button").last();
    const editor = page.getByRole("dialog").getByRole("textbox");
    await pencil.press("Enter");
    await page.waitForFunction(() => document.querySelector("[role=dialog]")?.getAnimations()
      .some(a => a.effect.getTiming().duration === 280));
    await editor.fill("临时草稿");
    await page.keyboard.press("Escape");
    assert.ok(await pencil.evaluate(el => el === document.activeElement));
    await page.keyboard.press("Enter");
    assert.equal(await editor.inputValue(), "检查侧栏");
    await editor.fill("目标已更新");
    await page.getByRole("button", { name:"保存" }).click();
    await page.locator("[role=dialog]").waitFor({state:"detached"});
    assert.match(await page.locator("[data-composer-goal]").innerText(), /目标已更新/);
    assert.ok(await pencil.evaluate(el => el === document.activeElement));

    const toggle = page.getByRole("switch").first();
    await toggle.click();
    await page.waitForFunction(() => document.querySelector("[role=switch] span")?.getAnimations()
      .some(a => a.effect.getTiming().duration === 310));
    assert.equal(await page.evaluate(() => window.saves.at(-1).permission), true);
    assert.deepEqual(errors, []);
    console.log("Menu, todo, multi-select, section, goal and notification motion checks passed");
  } catch (error) {
    console.error(error);
    process.exitCode=1;
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(e => {console.error(e);process.exitCode=1});
