// Run with the debug Tauri binary and Vite. Use an isolated data root and a local model fixture.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { once } = require("node:events");
const { spawn } = require("node:child_process");
const { setTimeout: delay } = require("node:timers/promises");
const { chromium } = require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || "playwright");
const exe = path.resolve(process.argv[2]);
const output = path.resolve(__dirname, "../target/workspace-tools");
fs.mkdirSync(output, {recursive: true});
const data = fs.mkdtempSync(path.join(output, "isolated-"));
const server = require("node:http").createServer((req, res) => {
  res.writeHead(200, {"Content-Type":"application/json"});
  res.end(JSON.stringify({object:"list",data:[{id:"test-model",object:"model"}]}));
});

async function launch(first) {
  const port = Number(process.env.DEEPAGENT_TEST_CDP_PORT || 16790) + Number(first);
  const endpoint = `http://127.0.0.1:${port}`;
  assert(!await fetch(endpoint+"/json/version").then(() => true, () => false));
  const app = spawn(exe, [], {cwd:data, windowsHide:true, stdio:"ignore", env:{
    ...process.env, DEEPAGENT_DATA_ROOT:data, DEEPAGENT_MANAGED_SETTINGS_DIR:data,
    LOCALAPPDATA:path.join(data,"local"), APPDATA:path.join(data,"roaming"),
    WEBVIEW2_USER_DATA_FOLDER:path.join(data,"webview"),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port}`,
  }});
  let browser, page;
  try {
    for (let n=0; n<300; n++) {
      assert.equal(app.exitCode,null);
      if (await fetch(endpoint+"/json/version").then(r=>r.ok,()=>false)) break;
      await delay(200);
    }
    browser = await chromium.connectOverCDP(endpoint);
    for (let n=0; n<300 && !page; n++) {
      page = browser.contexts().flatMap(c=>c.pages()).find(p=>p.url().includes(":1420/") && !/pet|splash/.test(p.url()));
      if (!page) await delay(200);
    }
    assert.ok(page);
    await page.waitForFunction(()=>!!window.__TAURI_INTERNALS__?.invoke);
    const invoke = (cmd,args) => page.evaluate(([cmd,args])=>window.__TAURI_INTERNALS__.invoke(cmd,args),[cmd,args]);
    if (first) {
      const p = await invoke("harness_provider_save",{provider:{channel:"test",logo:"",modelUrl:`http://127.0.0.1:${server.address().port}/v1`,protocol:"responses",balanceKind:"none",enabled:true,apiKey:"fixture-key"}});
      await invoke("harness_models_fetch",{providerId:p.id});
      const key = {providerId:p.id,modelName:"test-model"};
      await invoke("harness_model_set_active",{...key,active:true});
      await invoke("harness_model_select",key);
      await page.evaluate(()=>{
        localStorage.setItem("onboarding_complete","1");
        localStorage.setItem("deepagent:left-sidebar-open","true");
        localStorage.setItem("i18nextLng","zh");
      });
      await page.reload();
    }
    const initial = await invoke("workspace_tools_status");
    assert.equal(initial.enabled,first);
    assert.deepEqual(initial.tools.map(t=>t.name),["Node.js","Python"]);
    await assert.rejects(invoke("workspace_tools_reinstall",{id:"jdk-17"}));
    await page.emulateMedia({colorScheme:first?"dark":"light"});
    await page.locator(".app-navigation-button[aria-label='设置']").click();
    await page.locator('[data-menu-item="settings"]').click();
    await page.locator('[data-cat="config"]').click();
    const section = page.locator("[data-workspace-tools]");
    const toggle = section.getByRole("switch");
    const button = (name, parent=page) => parent.getByRole("button",{name,exact:true});
    const shot = name => page.screenshot({path:path.join(output,name+".png")});
    await section.locator("[role=switch]:enabled").waitFor();
    for (const item of initial.tools) {
      assert.equal(await section.getByText(item.name,{exact:true}).count(),0);
    }
    assert.equal(await button("管理更多运行环境",section).count(),0);
    assert.equal(await toggle.getAttribute("aria-checked"),String(first));
    await toggle.click();
    await section.locator(`[role=switch][aria-checked="${!first}"]:enabled`).waitFor();
    assert.equal((await invoke("workspace_tools_status")).enabled,!first);
    if (first) {
      assert.ok(await button("重新安装",section).isDisabled());
      await assert.rejects(invoke("workspace_tools_repair",{id:"node-24"}));
      await shot("disabled");
      return;
    }
    await section.scrollIntoViewIfNeeded();
    await shot("settings");
    await button("诊断",section).click();
    const dialog = page.getByRole("dialog");
    await dialog.getByText("npx",{exact:true}).waitFor();
    for (const item of initial.tools) {
      await dialog.getByText(`${item.name} ${item.requirement}`,{exact:true}).waitFor();
    }
    const report = await invoke("workspace_tools_diagnose");
    assert.equal(typeof report.writable,"boolean");
    assert(!JSON.stringify(report.tools).includes(data));
    await page.evaluate(()=>Object.defineProperty(navigator,"clipboard",{
      configurable:true, value:{writeText:async value=>{window.toolCopy=value;}},
    }) && true);
    await button("复制报告",dialog).click();
    await page.waitForFunction(()=>!!window.toolCopy);
    const copy = await page.evaluate(()=>JSON.parse(window.toolCopy));
    assert.ok(!("dependents" in copy));
    assert(!JSON.stringify(copy).includes(data));
    for (const [group,names] of Object.entries(report.dependents || {})) {
      assert.equal(copy.dependent_counts[group],names.length);
      for (const name of names) assert.ok(!JSON.stringify(copy).includes(JSON.stringify(name)));
    }
    console.log("Redacted copy passed");
    console.log(report.tools.map(t=>[t.name,t.version,t.source,t.managed]));
    await delay(350);
    await shot("diagnose");
    if (report.tools.some(t=>t.available && t.managed!=="installed")) {
      await button("修复工具",dialog).click();
      await dialog.getByText(/预计下载/).waitFor();
      await button("取消",dialog).click();
    } else await button("关闭",dialog).click();
    await dialog.waitFor({state:"hidden"});
    await button("重新安装",section).click();
    await dialog.getByText(/预计下载/).waitFor();
    await delay(350);
    await shot("confirm");
    if (process.env.WORKSPACE_TOOLS_CANCEL === "1") {
      await button("重新安装",dialog).click();
      await button("取消下载",dialog).click();
      await dialog.getByText("npx",{exact:true}).waitFor();
      const cancelled = await invoke("workspace_tools_status");
      assert.ok(cancelled.tools.every(t=>!t.busy));
      assert.deepEqual(cancelled.tools.map(t=>t.managed),initial.tools.map(t=>t.managed));
      await button("关闭",dialog).click();
      console.log("Download cancellation passed");
    } else if (process.env.WORKSPACE_TOOLS_DOWNLOAD === "1") {
      await button("重新安装",dialog).click();
      await dialog.getByText("npx",{exact:true}).waitFor({timeout:240000});
      const after = await invoke("workspace_tools_diagnose");
      console.log("after",after.tools.map(t=>[t.name,t.managed]));
      assert.ok(after.tools.every(t=>!t.available || t.managed==="installed"));
      await shot("verified");
      if (after.tools.find(t=>t.name==="Python")?.available) {
        const roots = await invoke("runtime_roots");
        const license = fs.realpathSync(path.join(roots.active_root,"sdk","python-3.11","LICENSE.txt"));
        assert.ok(license.startsWith(fs.realpathSync(data)+path.sep));
        const original = fs.readFileSync(license);
        fs.appendFileSync(license,"\nfixture");
        await button("重新检查",dialog).click();
        await dialog.getByText(/托管包异常/).waitFor({timeout:60000});
        await button("修复工具",dialog).click();
        assert.match(await dialog.innerText(), /Python/);
        assert.doesNotMatch(await dialog.innerText(), /Node\.js/);
        await button("修复工具",dialog).click();
        await dialog.getByText("npx",{exact:true}).waitFor({timeout:120000});
        assert.deepEqual(fs.readFileSync(license),original);
        console.log("Selective Python repair passed");
      }
      await button("关闭",dialog).click();
    } else await button("取消",dialog).click();
    await dialog.waitFor({state:"hidden"});
    await button("诊断",section).click();
    await button("管理更多运行环境",dialog).click();
    await dialog.waitFor({state:"hidden"});
    await page.locator('[data-settings-category="resources"]:visible').waitFor();
    console.log("Workspace tools UI and restart passed");
  } catch (e) {
    await page?.screenshot({path:path.join(output,"failed.png")}).catch(()=>{});
    throw e;
  } finally {
    await browser?.close();
    if (app.exitCode===null) {
      const done=once(app,"exit");
      app.kill();
      await done;
    }
  }
}
(async()=>{
  server.listen(0,"127.0.0.1");
  await once(server,"listening");
  await launch(true);
  await launch(false);
})().catch(e=>{console.error(e);process.exitCode=1;}).finally(()=>{server.closeAllConnections();server.close();});
