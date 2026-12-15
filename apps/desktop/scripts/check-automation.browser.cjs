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
    const sidebarLayout = async (title, action, list) => {
      const rect = async selector => page.locator(selector).first().boundingBox();
      const heading = await rect(title);
      const button = await rect(action);
      return [heading.x, heading.y + heading.height / 2, button.y, button.height, (await rect(list)).y];
    };
    await page.locator(".app-conversation-sidebar-header").waitFor({timeout:40000});
    const home = await sidebarLayout(".app-conversation-sidebar-header strong",
      ".app-conversation-sidebar-header + div button", ".app-conversation-sidebar .stable-scrollbar-gutter");
    await page.locator('[data-nav="other"]').click({timeout:40000});
    await page.locator('[data-nav-surface="automation"]').click();
    await page.locator(".au-directory").waitFor();
    const automation = await sidebarLayout(".au-directory h1", ".au-new button", ".au-directory .au-scroll");
    assert.deepEqual(automation, home, "Align the title, new action and list with the home sidebar");
    const sidebar = await page.locator(".au-directory").boundingBox();
    await page.screenshot({path:path.resolve(__dirname,"../target/automation-ui/sidebar.png"),
      clip:{...sidebar,height:200}});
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
    const thread = page.locator(".au-thread");
    const composer = thread.locator(".composer-textarea");
    await thread.locator("[data-user-message-layout]").waitFor();
    await composer.waitFor();
    const actions = await thread.locator("[data-workbench-sidebar-toggle]").boundingBox();
    const bubble = await thread.locator("[data-user-message-layout]").first().boundingBox();
    assert.ok(actions.y + actions.height <= bubble.y, "Workbench controls stay above the timeline");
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
    await composer.fill("本周有哪些变化？");
    await click("任务菜单");
    await item("复制").hover();
    for (const label of ["复制深度链接","复制为 Markdown","复制工作目录"]) await item(label).waitFor();
    await page.waitForTimeout(300);
    await shot("chat-copy");
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    await page.locator(".app-navigation-home").click();
    await page.locator("[data-recent-task]").first().click();
    await composer.waitFor();
    assert.equal(await composer.inputValue(),"本周有哪些变化？");
    await click("任务信息");
    await page.locator(".au-panel").getByText("文档",{exact:true}).waitFor();
    await click("任务菜单");
    await item("分叉").click();
    await page.locator(".au-task").nth(1).waitFor();
    assert.equal(await composer.inputValue(), "");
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
