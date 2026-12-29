// Run with the desktop Vite server. Tauri calls and review events are simulated.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright");

const output = path.resolve(__dirname, "../target/skill-review-ui");
fs.mkdirSync(output, { recursive: true });
fs.writeFileSync(path.join(output, "fixture.html"), `<!doctype html><html><head><meta charset="utf-8"></head>
<body><div id="root"></div><script type="module" src="./entry.tsx?run=${Date.now()}"></script></body></html>`);
fs.writeFileSync(path.join(output, "entry.tsx"), `
import React from "react";
import {createRoot} from "react-dom/client";
import {mockIPC, mockWindows} from "@tauri-apps/api/mocks";
import {emit} from "@tauri-apps/api/event";
import "/src/i18n";
import "/src/icons";
import "/src/styles.css";
import {bootstrapTheme} from "/src/theme/themeBootstrap";
import {SkillInstallDialog} from "/src/components/skills/SkillInstallDialog";
bootstrapTheme();
mockWindows("main");
const mode = location.search.slice(1);
const report = {name:"skill-creator", files:[{name:"SKILL.md",size:42,type:".md"}], risks:[], skill_md_content:"# Skill creator"};
const source = {githubUrl:"https://github.com/example/repo/tree/main/skills/skill-creator",skill:{name:report.name}};
const error = "invalid input: does not support reasoning effort 'off'";
mockIPC(async command => {
  if (command === "skill_market_scan") return {temp_id:"review",report};
  if (command === "skill_market_cancel") return;
  if (command !== "skill_market_ai_review") throw Error(command);
  if (mode === "start") throw Error("model unavailable");
  const result = mode === "failed" || mode === "passed"
    ? {passed:mode === "passed",raw_text:"",failure_reason:mode === "failed" ? "risk" : null}
    : null;
  const done = () => emit("skill-ai-review-done",{temp_id:"review",error:result ? null : error,result});
  await done();
  await done();
},{shouldMockEvents:true});
const root = createRoot(document.getElementById("root"));
root.render(<SkillInstallDialog source={source} aiReviewEnabled onClose={()=>root.unmount()} />);
`);

async function main() {
  const browser = await chromium.launch({ channel: process.env.BROWSER_CHANNEL || "msedge" });
  try {
    const page = await browser.newPage({ viewport: { width: 980, height: 720 } });
    page.setDefaultTimeout(8000);
    const url = (process.env.DESKTOP_UI_URL || "http://localhost:1420") + "/target/skill-review-ui/fixture.html";
    for (const mode of ["event", "start", "failed", "passed"]) {
      await page.emulateMedia({ colorScheme: mode === "start" ? "dark" : "light" });
      await page.goto(url + "?" + mode, { waitUntil: "domcontentloaded", timeout: 45000 });
      const alert = page.locator("#message-root [role=alert]");
      const install = page.getByRole("button", { name: mode === "passed" ? "安全安装" : "安装", exact: true });
      await install.waitFor();
      assert.ok(await install.isEnabled());
      if (mode === "failed" || mode === "passed") {
        await page.getByText(mode === "failed" ? "未通过" : "通过", { exact: true }).waitFor();
        assert.equal(await alert.count(), 0);
        continue;
      }
      await alert.waitFor();
      assert.equal(await alert.count(), 1);
      assert.match(await alert.innerText(), mode === "event" ? /不支持关闭推理/ : /model unavailable/);
      assert.doesNotMatch(await page.locator(".app-modal-layer").innerText(), /invalid input|model unavailable|AI 审查失败/);
      await page.getByText("未完成", { exact: true }).waitFor();
      await page.getByText("未检测到风险。", { exact: true }).waitFor();
      await page.screenshot({ path: path.join(output, mode + ".png"), animations: "disabled" });
      await alert.waitFor({ state: "detached" });
      assert.ok(await page.getByText("未完成", { exact: true }).isVisible());
      await page.getByText("未完成", { exact: true }).hover();
      await page.getByText(mode === "event" ? /不支持关闭推理/ : /model unavailable/).first().waitFor();
      await page.getByText("取消", { exact: true }).click();
      await page.locator(".app-modal-layer").waitFor({state:"detached"});
    }
  } finally { await browser.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
