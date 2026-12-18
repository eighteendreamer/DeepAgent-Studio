// Exercise real appearance controls and timeline with synthetic, in-memory events.
const assert = require("node:assert/strict");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

async function main() {
  const base = process.env.PROJECT_MAP_TEST_URL || "http://localhost:1420";
  const source = await (await fetch(`${base}/src/main.tsx`)).text();
  const react = /from "([^"]+\/react\.js[^"]*)"/.exec(source)?.[1];
  const dom = /from "([^"]+\/react-dom_client\.js[^"]*)"/.exec(source)?.[1];
  const settings = await (await fetch(`${base}/src/components/settings/AppearanceThemeSection.tsx`)).text();
  const theme = /from "([^"]+\/ThemeProvider\.tsx[^"]*)"/.exec(settings)?.[1];
  assert.ok(react && dom && theme);
  const browser = await chromium.launch({ channel: process.platform === "win32" ? "msedge" : undefined });
  try {
    const page = await browser.newPage({ viewport: {width: 930, height: 780} });
    page.setDefaultTimeout(12000);
    const errors = [];
    page.on("pageerror", error => { errors.push(error.message); console.error(error); });
    await page.route("**/__timeline-modes", route => route.fulfill({
      contentType: "text/html; charset=utf-8", body: `<!doctype html><div id="root"></div>
      <script type="module">
        import runtime from "/@react-refresh";
        runtime.injectIntoGlobalHook(window);
        window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => type => type;
        window.__vite_plugin_react_preamble_installed__ = true;
      </script><script type="module">
        import React from ${JSON.stringify(react)};
        import ReactDOM from ${JSON.stringify(dom)};
        import "/src/styles.css"; import "/src/i18n.ts"; import "/src/icons.ts";
        import {ThemeProvider} from ${JSON.stringify(theme)};
        import {AppearanceThemeSection} from "/src/components/settings/AppearanceThemeSection.tsx";
        import {ChatTimeline} from "/src/components/chat-timeline/ChatTimeline.tsx";
        import {createTranscriptFrame} from "/src/components/chat-timeline/transcriptFrame.ts";
        const h = React.createElement;
        const thought = {kind:"reasoning",text:"**Checking files**\\n\\n" + "sample ".repeat(1200)};
        const tool = {name:"shell",call_id:"cmd",args:'{"command":"demo"}',status:"ok",output:{
          command:"demo",stdout:"test output\\n".repeat(2000),stderr:"end of command"}};
        function rows(phase,parts) {
          const turn={id:"run",phase,generation:0};
          return [{role:"user",id:"u",content:"Synthetic run",turn},
            {role:"assistant",id:"a",content:"",turn,parts}];
        }
        const frame=createTranscriptFrame(rows("working",[thought]));
        window.updates=0;
        frame.subscribe(()=>window.updates++);
        window.burst=()=>{for(let i=1;i<=100;i++) frame.publishText(rows("working",[
          {...thought,text:thought.text+"x".repeat(i)+"\\nCompleted "+i+"\\n"}]));};
        function Fixture(){
          const [phase,setPhase]=React.useState("working");
          window.phase=setPhase;
          const messages=phase==="working"?frame.initial:rows(phase,[frame.read()[1].parts[0],
            {kind:"text",text:"Before command"},{kind:"tool",tool},{kind:"text",text:"Final answer"}]);
          return h(React.Fragment,{},h(ChatTimeline,{messages,onResend(){},busy:phase!=="settled",
            transcriptFrame:phase==="working"?frame:undefined}),h(AppearanceThemeSection));
        }
        ReactDOM.createRoot(document.getElementById("root")).render(h(ThemeProvider,{},h(Fixture)));
      </script>`,
    }));
    await page.goto(`${base}/__timeline-modes`);
    const timeline = page.locator("[data-timeline-root]");
    const preview = timeline.locator("[data-reasoning-preview]");
    const markdown = timeline.locator(".markdown-body");
    const mode = name => page.getByRole("button", { name, exact: true });
    await preview.waitFor();
    const baseline = await markdown.count();
    await page.evaluate(() => window.burst());
    await page.waitForFunction(() => document.querySelector("[data-reasoning-preview]")?.textContent === "Completed 100");
    assert.equal(await page.evaluate(() => window.updates), 1);
    await mode(/紧凑|Compact/).click();
    assert.equal(await preview.count(), 0);
    await mode(/详细|Detailed/).click();
    assert.equal(await markdown.count(), baseline + 1);
    await page.reload();
    await timeline.getByText(/Completed 100|sample sample/).first().waitFor();
    await mode(/标准|Standard/).click();
    assert.equal(await markdown.count(), baseline);
    await page.evaluate(() => window.phase("answering"));
    const command = timeline.getByRole("button", { name: /运行命令/ });
    await command.waitFor();
    assert.match(await timeline.innerText(), /Before command[\s\S]*运行命令[\s\S]*Final answer/);
    assert.equal(await timeline.getByLabel("标准输出").count(), 0);
    await command.click();
    await timeline.getByLabel("标准输出").waitFor();
    await page.evaluate(() => window.phase("settled"));
    await timeline.locator('[data-process-toggle][aria-expanded="false"]').waitFor();
    assert.equal(await timeline.getByLabel("标准输出").count(), 0);
    await timeline.locator("[data-process-toggle]").click();
    await preview.click();
    await timeline.getByText(/sample sample/).first().waitFor();
    assert.deepEqual(errors, []);
    console.log("Modes, persistence, 100:1 burst, order, lazy command and restored details passed");
  } finally { await browser.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
