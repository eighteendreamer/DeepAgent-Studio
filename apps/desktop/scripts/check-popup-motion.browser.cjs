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
    import "/src/components/settings/SettingsSurface.css";
    import i18n from "/src/i18n";
    import "/src/icons";
    import { ThemeProvider, useThemeContext } from "/src/theme/ThemeProvider";
    import { AskUserQuestionCard } from "/src/components/AskUserQuestionCard";
    import { ComposerGoalBar } from "/src/components/ConversationModeCards";
    import { SidebarSectionGroup } from "/src/components/SidebarSectionGroup";
    import { ComposerActivityBar } from "/src/components/ComposerActivityBar";
    import { ChatSessionMenu } from "/src/components/ChatSessionMenu";
    import { EnvironmentInfoMenu } from "/src/components/EnvironmentInfoMenu";
    import { SlidersHorizontal } from "lucide-react";
    import { ContextCapacityIndicator } from "/src/components/ContextCapacityIndicator";
    import { DropdownMenu as ArcMenu } from "/src/components/arc/dropdown-menu/dropdown-menu";
    import { NodeFloatingToolbar } from "/src/canvas/workflow/components/NodeFloatingToolbar";
    import { SidebarSettingsMenu } from "/src/components/SidebarSettingsMenu";
    import { NotificationSettingsSection } from "/src/components/settings/NotificationSettingsSection";
    import { initializeInteractionPreferences, setInteractionPreferences } from "/src/components/settings/interactionPreferences";
    i18n.changeLanguage("zh");
    initializeInteractionPreferences();
    window.setPrefs = setInteractionPreferences;
    window.saves = [];
    window.__TAURI_INTERNALS__ = { async invoke(command, args) {
      if (command === "set_window_translucent") return;
      if (command === "ssh_list_connections") return [];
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
        <div className="settings-section"><NotificationSettingsSection/></div>
        <SidebarSettingsMenu compact onOpenSettings={()=>{}} onLogout={()=>window.loggedOut=true}/>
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
    function NestedMenus() {
      return <main style={{padding:80}}>
        <EnvironmentInfoMenu envMode="local" messages={[]} gitStatus={null} selectedConnectionId={null}>
          <button className="ui-icon-button" aria-label="环境信息" style={{position:"absolute",right:88,top:50,width:32,height:32}}><SlidersHorizontal size={16}/></button>
        </EnvironmentInfoMenu>
        <ArcMenu label="任务操作" items={[{label:"移至项目",children:[{label:"跟随当前项目"}]}]}/>
        <div style={{position:"absolute",bottom:60,left:400,display:"flex",gap:40}}>
          <ContextCapacityIndicator contextWindow={100000}/>
          <ContextCapacityIndicator snapshot={{context_window:100000,projected_request_tokens:25000,
            estimated_prompt_tokens:25000,last_request_prompt_tokens:23000,used_ratio:0.25,blocks:[]}}/>
        </div>
        <NodeFloatingToolbar kind="image-gen"/>
      </main>;
    }
    createRoot(document.querySelector("#root")).render(
      <ThemeProvider>{location.search === "?nested" ? <NestedMenus/> : location.search ? <Controls/> : <Example/>}</ThemeProvider>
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
    const enter = 100;
    const expectMotion = async (opening, reversing = false) => {
      await page.waitForFunction(({ duration, reversing, opening }) => {
        const el = document.querySelector(".spring-surface");
        return el?.getAnimations().some(a => {
          const { duration: actual, easing } = a.effect.getTiming();
          const frames = a.effect.getKeyframes();
          return actual === duration && easing === "ease-out" && frames.length === 2 &&
            (reversing || frames[0].transform === (opening ? "scale(0.98)" : "scale(1)")) &&
            frames[1].transform === (opening ? "scale(1)" : "scale(0.98)") &&
            Number(frames[1].opacity) === Number(opening);
        });
      }, { duration: enter, reversing, opening });
    };
    const settle = () => panel.evaluate(el => Promise.all(el.getAnimations({subtree:true}).map(a=>a.finished.catch(()=>{}))).then(()=>true));
    const expectLiquid = opening => page.waitForFunction(opening => {
      const node = document.querySelector(".spring-surface");
      return node?.dataset.liquidMotion === (opening ? "opening" : "closing") &&
        node.inert === !opening && node.getAnimations().some(a => {
          const frames = a.effect.getKeyframes();
          return a.effect.getTiming().duration === (opening ? 470 : 175) &&
            frames.some(f => /rotateX\(-?48deg\)/.test(f.transform)) &&
            Number(frames.at(-1).opacity) === Number(opening);
        });
    }, opening);
    const close = async (expect = expectMotion) => {
      await settle();
      await page.keyboard.press("Escape");
      await expect(false);
      await panel.waitFor({state:"detached"});
    };
    await trigger.click();
    await expectMotion(true);
    await settle();
    const first = page.getByRole("menuitem").first();
    await first.hover();
    await page.waitForFunction(() => document.querySelector('[role="menuitem"]')?.hasAttribute("data-highlighted"));
    assert.equal(await panel.locator(".notification-highlight").count(), 0, "hover stays on the item without a sliding layer");
    const selected = page.getByRole("menuitem").nth(1);
    assert.equal(await selected.getAttribute("aria-current"), "true");
    await page.keyboard.press("ArrowDown");
    await page.waitForFunction(() => document.querySelector('[role="menuitem"][aria-current]')?.hasAttribute("data-highlighted"));
    assert.equal(await selected.evaluate(el => getComputedStyle(el).transform), "none");
    await close();
    await trigger.click();
    await expectMotion(true);
    await page.keyboard.press("Escape");
    await expectMotion(false, true);
    await trigger.click();
    await expectMotion(true, true);
    await settle();
    assert.equal(await page.locator(".spring-surface").count(), 1);
    assert.equal(await panel.evaluate(el => el.inert), false);
    await page.keyboard.press("ArrowDown");
    await page.waitForFunction(() => document.activeElement?.getAttribute("role") === "menuitem");
    await close();
    assert.deepEqual(await page.evaluate(()=>window.saves), []);
    await page.mouse.move(2, 2);
    await trigger.press("Enter");
    await expectMotion(true);
    await page.keyboard.press("End");
    await page.waitForFunction(()=>document.activeElement === document.querySelectorAll('[role="menuitem"]')[2]);
    await page.keyboard.press("Enter");
    await panel.waitFor({state:"detached"});
    assert.equal(await page.evaluate(()=>window.saves.at(-1).completion), "never");
    const todos = page.getByRole("button", {name:/^待办/});
    await todos.click();
    await expectLiquid(true);
    assert.equal(await panel.locator('[data-slot="item"]').count(), 3);
    // The surface moves as one unit, without a second animation on the rows.
    for (const target of [todos, panel.locator('[data-slot="item-group"]'), panel.locator('[data-slot="item"]').first()]) {
      assert.equal(await target.evaluate(el => el.getAnimations().some(a =>
        a.effect.getKeyframes().some(f => f.transform))), false);
    }
    await close(expectLiquid);
    await todos.click();
    await expectLiquid(true);
    await settle();
    await page.screenshot({path:path.join(output,"todos.png")});
    await page.mouse.click(10,10);
    await panel.waitFor({state:"detached"});
    const session = page.getByRole("button", {name:"交互走查"});
    await session.click();
    // The pull briefly connects the control and the menu before the fold.
    await page.waitForFunction(() => {
      const enter = document.querySelector(".spring-surface")?.getAnimations()
        .find(a => a.effect.getTiming().duration === 470);
      if (!enter) return false;
      enter.pause();
      enter.currentTime = 75;
      return true;
    });
    await expectLiquid(true);
    const pull = page.locator(".liquid-menu-pull");
    await pull.locator("path").waitFor({state:"attached"});
    assert.ok(await pull.evaluate(svg => getComputedStyle(svg).pointerEvents === "none" &&
      svg.querySelector("path").getBBox().height > 20 && Number(getComputedStyle(svg).opacity) > .8));
    await panel.evaluate(el => { el.getAnimations().find(a=>a.effect.getTiming().duration===470).currentTime = 115; });
    await pull.waitFor({state:"detached"});
    // The actual labels travel with the tilted surface without a second fade.
    assert.ok(await panel.evaluate(el => {
      const style = getComputedStyle(el);
      const label = getComputedStyle(el.querySelector('[role="menuitem"]'));
      return el.getBoundingClientRect().width < el.offsetWidth && style.opacity === "1" &&
        label.filter === "none" && label.opacity === "1";
    }));
    await page.keyboard.press("Escape");
    await session.press("Enter");
    await expectLiquid(true);
    await settle();
    assert.equal(await page.locator(".spring-surface").count(), 1);
    assert.equal(await page.getByRole("menuitem",{name:"分享"}).getAttribute("aria-disabled"),"true");
    await page.getByRole("menuitem",{name:"置顶",exact:true}).click();
    await expectLiquid(false);
    await panel.waitFor({state:"detached"});
    await page.locator("[data-context]").click({button:"right"});
    await expectMotion(true);
    assert.equal(await page.getByRole("menuitem",{name:"取消置顶"}).count(),1);
    await close();
    for (const width of [768, 375]) {
      await page.setViewportSize({width, height:810});
      const theme = width === 768 ? "dark" : "light";
      await page.evaluate(mode => window.setTheme(mode), theme);
      for (const [control, name] of [[session,"session"], [trigger,"notification"], [todos,"todos"]]) {
        await control.click();
        await (control === trigger ? expectMotion : expectLiquid)(true);
        await settle();
        const surface = await panel.evaluate(el => {
          const style = getComputedStyle(el);
          return {
            shadow: style.boxShadow,
            border: style.borderTopWidth !== "0px" && style.borderTopColor !== "rgba(0, 0, 0, 0)",
            outline: style.outlineStyle !== "none" && style.outlineColor !== "rgba(0, 0, 0, 0)",
          };
        });
        if (theme === "light") {
          assert.deepEqual(surface, {
            shadow: [
              "rgba(0, 0, 0, 0.06) 0px 2px 8px 0px",
              "rgba(0, 0, 0, 0.03) 0px -6px 12px 0px",
              "rgba(0, 0, 0, 0.08) 0px 14px 28px 0px",
            ].join(", "),
            border: false,
            outline: false,
          }, name);
        } else if (control === session) {
          assert.equal(surface.shadow, "rgba(0, 0, 0, 0.24) 0px 4px 16px -3px");
        }
        const box = await panel.boundingBox();
        assert.ok(box.x >= -1 && box.x + box.width <= width + 1, JSON.stringify(box));
        await page.screenshot({path:path.join(output, "panel-" + width + "-" + name + ".png")});
        await page.keyboard.press("Escape");
        await panel.waitFor({state:"detached"});
      }
    }
    // A submenu stays in its own portal during exit, without keeping focus or clipping the right edge.
    await session.press("Enter");
    await expectLiquid(true);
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
    await close(expectLiquid);
    await todos.click();
    await expectLiquid(true);
    assert.equal(await panel.evaluate(el => {
      window.setPrefs({reduceMotion:"on"});
      return el.getAnimations({subtree:true}).filter(a => a.effect.getKeyframes().some(f => f.transform)).length;
    }), 0, "a preference change stops the entire panel");
    await page.keyboard.press("Escape");
    await panel.waitFor({state:"detached"});
    for (const control of [todos,trigger,session]) {
      await control.click();
      await panel.waitFor();
      assert.equal(await panel.evaluate(el=>el.getAnimations().length),0);
      await page.keyboard.press("Escape");
      await panel.waitFor({state:"detached"});
    }
    // The app persists this preference across fixture navigation.
    await page.evaluate(() => window.setPrefs({reduceMotion:"system"}));
    await todos.click();
    await expectLiquid(true);
    await settle();
    await page.keyboard.press("Escape");
    await expectLiquid(false);
    await page.emulateMedia({reducedMotion:"reduce"});
    await panel.waitFor({state:"detached"});
    await todos.click();
    await panel.waitFor();
    assert.equal(await panel.evaluate(el => el.getAnimations().length), 0);
    await page.keyboard.press("Escape");
    await panel.waitFor({state:"detached"});
    await page.emulateMedia({reducedMotion:"no-preference"});
    await page.setViewportSize({width:768, height:900});
    await page.goto(server.resolvedUrls.local[0] + "target/popup-motion/index.html?controls");
    const settings = page.locator('[data-motion-id^="sidebar-settings"] button[aria-expanded]');
    const logout = page.getByRole("dialog", {name:"退出登录"});
    const cancel = logout.getByRole("button", {name:"取消", exact:true});
    const cssPopup = locator => locator.evaluate(el => {
      const style = getComputedStyle(el);
      return [style.transitionProperty, style.transitionDuration, style.transitionTimingFunction,
        style.getPropertyValue("--ui-popup-scale").trim()];
    });
    const assertFocused = locator => locator.and(page.locator(":focus")).waitFor();
    for (const reducedMotion of ["no-preference", "reduce"]) {
      await page.emulateMedia({reducedMotion});
      await settings.press("Enter");
      await page.keyboard.press("Escape");
      await page.keyboard.press("Enter");
      const reopened = page.locator("[data-morph-panel][data-state=open]");
      await assertFocused(reopened);
      for (const detail of [{isComposing:true}, {repeat:true}]) {
        await reopened.dispatchEvent("keydown", {key:"Escape", bubbles:true, cancelable:true, ...detail});
        assert.equal(await settings.getAttribute("aria-expanded"), "true");
        await assertFocused(reopened);
      }
      await page.keyboard.press("ArrowDown");
      await assertFocused(page.locator('[data-menu-item="settings"]'));
      await page.keyboard.press("ArrowUp");
      await assertFocused(page.locator('[data-menu-item="logout"]'));
      await page.keyboard.press("Enter");
      await assertFocused(cancel);
      const style = await cssPopup(logout);
      if (reducedMotion === "reduce") assert.equal(style[1], "0s");
      else assert.deepEqual(style, ["opacity, scale", "0.1s", "ease-out", ".98"]);
      await page.keyboard.press("Shift+Tab");
      await assertFocused(logout.getByRole("button").last());
      await page.keyboard.press("Tab");
      await assertFocused(cancel);
      if (reducedMotion === "reduce") await cancel.click();
      else await page.keyboard.press("Escape");
      await assertFocused(settings);
      assert.ok(!await page.evaluate(() => window.loggedOut));
    }
    await page.emulateMedia({reducedMotion:"no-preference"});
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
      .some(a => a.effect.getTiming().duration === 100 && a.effect.getKeyframes()[0].transform === "scale(0.98)"));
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
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(server.resolvedUrls.local[0] + "target/popup-motion/index.html?nested");
    const expectSubmenu = async (popup, axis = "X") => {
      await popup.waitFor();
      await page.waitForFunction(({el, axis, enter}) => el.getAnimations().some(animation => {
        const timing = animation.effect.getTiming(), frames = animation.effect.getKeyframes();
        return timing.duration === enter && timing.easing === "ease-out" &&
          frames[0].transform === "scale(0.98)" && frames.at(-1).transform === "scale(1)" &&
          (axis === "X" ? ["left","right"] : ["top","bottom"]).includes(el.dataset.side) && Number(frames.at(-1).opacity) === 1;
      }), { el: await popup.elementHandle(), axis, enter });
      await popup.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)).then(() => true));
    };
    const button = name => page.getByRole("button", {name, exact:true});
    const menus = page.locator('[role="menu"][data-state="open"]');
    for (const [index, slot] of ["hover-card-content", "popover-content"].entries()) {
      const ring = page.locator('button[aria-label^="Context "]').nth(index);
      await ring.hover();
      await expectLiquid(true);
      await settle();
      assert.equal(await panel.getAttribute("data-slot"), slot);
      assert.equal(await panel.getAttribute("data-side"), "top");
      if (index === 1) {
        await panel.getByRole("button", {name:/明细/}).click();
        await panel.getByText("上次实际输入").waitFor();
        await close(expectLiquid);
      } else {
        await page.mouse.move(10, 10);
        await expectLiquid(false);
        await panel.waitFor({state:"detached"});
      }
      assert.equal(await page.locator(".liquid-menu-pull").count(), 0);
    }
    console.log("Compact and detailed context meter pull-outs passed");
    // Unlike the seek above, also exercise a first opening at normal speed.
    const env = button("环境信息");
    await env.hover();
    const fixedIcon = await env.locator("svg").boundingBox();
    const fixedLayer = await env.evaluate(el => getComputedStyle(el, "::before").translate);
    const sawPull = page.waitForFunction(el => {
      const pull = document.querySelector(".liquid-menu-pull");
      if (!pull || Number(pull.style.opacity) <= .5) return false;
      const { x, y, width, height } = el.querySelector("svg").getBoundingClientRect();
      return { icon: { x, y, width, height }, layer: getComputedStyle(el, "::before").translate };
    }, await env.elementHandle());
    await env.click();
    await expectLiquid(true);
    assert.deepEqual(await (await sawPull).jsonValue(), { icon: fixedIcon, layer: fixedLayer },
      "The pull must leave the actual trigger glyph and its hover surface fixed");
    await settle();
    const envButton = await button("环境信息").boundingBox();
    const envPanel = await menus.first().boundingBox();
    assert.ok(Math.abs(envPanel.x + envPanel.width - envButton.x - envButton.width) < 1,
      "environment panel aligns with the trigger, leaving the toolbar gutter visible");
    await menus.first().locator('button[aria-haspopup="menu"]').first().click();
    await expectSubmenu(menus.nth(1));
    await menus.nth(1).locator('button[aria-haspopup="menu"]').click();
    await expectSubmenu(menus.nth(2));
    for (const index of [2, 1, 0]) {
      await page.keyboard.press("Escape");
      await menus.nth(index).waitFor({state:"detached"});
      assert.equal(await menus.count(), index);
    }
    await button("任务操作").click();
    const arcRoot = menus.first();
    assert.deepEqual(await arcRoot.evaluate(el => {
      const style = getComputedStyle(el);
      return [style.animationName, style.animationDuration, style.animationTimingFunction];
    }), ["ui-popup-in", "0.1s", "ease-out"]);
    await page.getByRole("menuitem", {name:"移至项目"}).press("ArrowRight");
    await expectSubmenu(menus.nth(1));
    await page.keyboard.press("Escape");
    await menus.first().waitFor({state:"detached"});
    await button("存入资产").click();
    await page.getByRole("menuitem", {name:"环境设计"}).press("ArrowRight");
    await expectSubmenu(menus.nth(1));
    await page.getByRole("menuitem", {name:"效果渲染"}).press("ArrowRight");
    await expectSubmenu(menus.nth(2));
    await page.keyboard.press("ArrowLeft");
    await menus.nth(2).waitFor({state:"detached"});
    await page.keyboard.press("Escape");
    await menus.first().waitFor({state:"detached"});
    await button("分镜大师").click();
    const panels = page.locator("[data-wf-popover]");
    await expectSubmenu(panels.first(), "Y");
    await button("运镜控制").hover();
    await expectSubmenu(panels.nth(1));
    await page.keyboard.press("Escape");
    assert.equal(await panels.count(), 1);
    await page.emulateMedia({reducedMotion:"reduce"});
    await page.waitForFunction(() => document.documentElement.dataset.reduceMotion === "true");
    await button("电影光影").hover();
    await panels.nth(1).waitFor();
    assert.equal(await panels.nth(1).evaluate(el => el.getAnimations().length), 0);
    console.log("Nested environment, category and storyboard menus passed");
    assert.deepEqual(errors, []);
    console.log("Menu, settings dialog, motion preferences, todo, multi-select, section, goal and notification checks passed");
  } catch (error) {
    console.error(error);
    process.exitCode=1;
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(e => {console.error(e);process.exitCode=1});
