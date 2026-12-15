// Run against the Vite dev server. This test only creates in-memory previews.
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");
const assert = require("node:assert/strict");
const path = require("node:path");

async function main() {
  const browser = await chromium.launch({ channel: process.env.UI_AUDIT_CHANNEL || "msedge" });
  const page = await browser.newPage({ viewport: {width:1400,height:880} });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  const shot = name => page.screenshot({path:path.resolve(__dirname,"../target/automation-ui",name+".png")});
  const item = name => page.getByRole("menuitem",{name,exact:true});
  const click = name => page.getByRole("button",{name,exact:true}).click();
  page.setDefaultTimeout(8000);
  try {
    await page.addInitScript(()=>{
      localStorage.setItem("onboarding_complete","true");
      localStorage.setItem("deepagent:left-sidebar-open","true");
    });
    await page.goto(process.env.UI_AUDIT_URL || "http://localhost:1420/");
    await page.locator('[data-nav="other"]').click({timeout:40000});
    await page.locator('[data-nav-surface="automation"]').click();
    await page.locator(".au-directory").waitFor();
    await shot("empty");
    await page.locator(".au-empty button").click();
    await page.getByLabel("任务说明").fill("整理每周进展");
    await click("重复周期");
    await item("每周五").click();
    await page.locator(".au-dialog summary").click();
    await page.getByRole("switch").click();
    await page.waitForTimeout(550);
    await shot("advanced");
    await click("创建预览");
    await page.locator(".au-bubble").waitFor();
    await click("整理每周进展 的操作");
    await item("暂停").waitFor();
    await page.waitForTimeout(300);
    await shot("menu");
    await item("暂停").click();
    await page.locator(".au-directory h2").getByText("已暂停").waitFor();
    await page.waitForTimeout(350);
    await shot("paused");
    await click("任务信息");
    await click("添加输出内容");
    await item("创建文档").click();
    await click("添加来源");
    await item("使用插件").waitFor();
    await page.waitForTimeout(300);
    await shot("sources");
    await page.keyboard.press("Escape");
    await page.locator(".au-composer textarea").fill("本周有哪些变化？");
    await click("发送预览");
    assert.equal(await page.locator(".au-bubble").count(),2);
    await page.locator(".app-navigation-home").click();
    await page.locator("[data-recent-task]").first().click();
    await page.locator(".au-panel").getByText("文档",{exact:true}).waitFor();
    await click("任务菜单");
    await item("分叉").click();
    await page.locator(".au-task").nth(1).waitFor();
    await page.setViewportSize({width:900,height:660});
    await shot("compact");
    await click("任务菜单");
    await item("删除").click();
    await click("删除");
    await page.locator(".au-task").nth(1).waitFor({state:"detached"});
    assert.deepEqual(errors,[]);
    console.log("Automation UI passed");
  } catch (error) {
    await shot("failed");
    console.error(errors.slice(0,4));
    throw error;
  } finally { await browser.close(); }
}
main().catch(error=>{console.error(error);process.exitCode=1;});
