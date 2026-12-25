// Run with the debug Tauri binary and Vite. Use an isolated data root and a local model fixture.
const { desktopMainPage } = require('./desktop-main-page.cjs');
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { once } = require("node:events");
const { spawn } = require("node:child_process");
const { setTimeout: delay } = require("node:timers/promises");
const { chromium } = require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || "playwright");
const exe = path.resolve(process.argv[2]);
const system = process.argv.includes("--system");
const versions = process.argv.includes("--runtime-versions");
assert(!(system && versions), "choose one test mode");
const category = versions ? "resources" : system ? "system" : "config";
const output = path.resolve(__dirname, versions ? "../target/runtime-versions" : system ? "../target/system-management/native" : "../target/workspace-tools");
fs.mkdirSync(output, {recursive: true});
const data = fs.mkdtempSync(path.join(output, "isolated-"));
const project = path.join(data, "test-project");
fs.mkdirSync(project);
const evidence = [];
function record(step, details = {}) {
  evidence.push({time: new Date().toISOString(), step, ...details});
  fs.writeFileSync(path.join(output, "results.json"), JSON.stringify(evidence, null, 2));
}
function verifyPreference(expected) {
  const { DatabaseSync } = require("node:sqlite");
  const db = new DatabaseSync(path.join(data,"deepagent.db"), {readOnly:true});
  try {
    const row = db.prepare("SELECT json_extract(body, '$.workspace_tools_enabled') AS enabled FROM documents WHERE collection='settings' AND id='app'").get();
    assert.equal(row?.enabled, Number(expected));
    record("sqlite_preference", {enabled:expected});
  } finally { db.close(); }
}
const server = require("node:http").createServer((req, res) => {
  res.writeHead(200, {"Content-Type":"application/json"});
  res.end(JSON.stringify({object:"list",data:[{id:"test-model",object:"model"}]}));
});

// Opt in with --runtime-versions. This mode downloads two Python distributions and Pyright.
async function checkVersions({ page, area, first, invoke, shot }) {
  const search = area.getByRole("searchbox");
  await search.fill("Python");
  const list = await invoke("runtime_list");
  const python = list.filter(item => item.capability === "python");
  assert.equal(python.filter(item => item.is_default).length, 1);
  const pair = python.filter(item => item.available_for_platform)
    .sort((a, b) => a.version.localeCompare(b.version, "en", {numeric:true})).slice(-2);
  const pyright = list.find(item => item.id.startsWith("lsp-python@") && item.available_for_platform);
  assert.ok(pyright);
  assert.equal(pair.length, 2);
  const select = async version => {
    const picker = area.getByText(/^下载版本 3\./).first();
    if ((await picker.innerText()).includes(version)) return;
    await picker.click();
    await page.getByRole("menuitem").filter({hasText:version}).click();
    await area.getByText("下载版本 " + version, {exact:true}).waitFor();
  };
  const verify = async (step, id) => {
    const status = await invoke("runtime_status", {id});
    const tools = await invoke("workspace_tools_status");
    const config = JSON.parse(fs.readFileSync(path.join(data, "runtime-selections.json"), "utf8"));
    const workspace = tools.tools.find(tool => tool.name === "Python").id;
    record(step, {id, workspace, disk:config.python, isDefault:status.is_default});
    assert.equal(config.python, id);
    assert.equal(workspace, id);
    assert.equal(status.is_default, true);
    assert.equal((await invoke("runtime_list")).filter(item => item.capability === "python" && item.is_default).length, 1);
  };
  if (first) {
    const servers = area.locator('section[aria-label="语言服务"]');
    await servers.getByText(/^下载版本 /).first().click();
    await page.getByRole("menuitem").filter({hasText:pyright.version}).click();
    await servers.getByRole("button", {name:"下载", exact:true}).first().click();
    await servers.getByText("托管 " + pyright.version, {exact:true}).waitFor({timeout:120000});
    record("downloaded", {id:pyright.id, version:pyright.version});
    for (const {id, version} of pair) {
      await select(version);
      await area.getByRole("button", {name:"下载", exact:true}).first().click();
      await area.getByText("托管 " + version, {exact:true}).waitFor({timeout:120000});
      const status = await invoke("runtime_status", {id});
      assert.equal(status.install_source, "active");
      assert.equal(status.installed_version, version);
      assert.ok(fs.existsSync(status.install_path));
      record("downloaded", {id, version});
      await shot("installed-" + id);
    }
  } else {
    await verify("restart", pair[1].id);
    await shot("restored");
  }

  const next = pair[Number(first)];
  await select(next.version);
  await area.getByRole("button", {name:"Python 的更多操作"}).click();
  await page.getByRole("menuitem").filter({hasText:"设为默认版本"}).click();
  await area.locator('section[aria-label="运行环境"]').getByText("默认版本", {exact:true}).waitFor();
  await verify("changed", next.id);
  await assert.rejects(invoke("runtime_set_default", {id:"missing-sdk"}), /unknown runtime resource/);
  await verify("invalid_selection_preserved", next.id);
  await shot("default-" + next.id);

  const missing = python.find(item => !pair.some(other => other.id === item.id));
  await select(missing.version);
  const filters = area.getByRole("group", {name:"按安装状态筛选"});
  const counts = (await filters.innerText()).match(/\d+/g).map(Number);
  const all = await invoke("runtime_list", {force:true});
  const managed = all.filter(item => item.managed_installed);
  const expected = [...pair, pyright];
  assert.deepEqual(managed.map(item => item.id).sort(), expected.map(item => item.id).sort());
  const ledger = JSON.parse(fs.readFileSync(path.join(data, "install-ledger.json"), "utf8"));
  for (const item of managed) {
    const row = ledger.entries.find(entry => entry.id === item.id && entry.kind === "runtime");
    assert.equal(row.version, item.version);
    assert.equal(path.resolve(data, row.path), path.resolve(item.install_path));
    record("ledger", {id:row.id, version:row.version, bytes:item.actual_size_bytes});
  }
  const bytes = managed.reduce((sum, item) => sum + item.actual_size_bytes, 0);
  const diskBytes = managed.reduce((sum, item) => {
    const files = fs.readdirSync(item.install_path, {recursive:true, withFileTypes:true});
    return sum + files.filter(file => file.isFile())
      .reduce((total, file) => total + fs.statSync(path.join(file.parentPath, file.name)).size, 0);
  }, 0);
  assert.equal(bytes, diskBytes);
  const size = (bytes / (1024 * 1024)).toFixed(1) + " MB";
  record("statistics", {counts, bytes, diskBytes, size, versions:managed.map(item => item.id)});
  assert.equal(counts[0], counts[1] + counts[2]);
  assert.equal(counts[1], new Set(managed.map(item => item.family)).size);
  await area.getByText(size, {exact:true}).waitFor();
  await shot("totals-" + next.id);
  await filters.getByRole("button", {name:/^已安装/}).click();
  await area.getByText(/^托管 3\./).waitFor();
  await area.getByText("托管 " + pyright.version, {exact:true}).waitFor();
  await shot("managed-" + next.id);
  await filters.getByRole("button", {name:/^未安装/}).click();
  await area.getByText("Python", {exact:true}).waitFor({state:"hidden"});
  await area.getByText("未找到匹配的资源", {exact:true}).waitFor();
  await shot("missing-" + next.id);
  const trace = await invoke("runtime_logs_recent", {limit:500});
  const saved = trace.filter(row => row.event === "runtime_default_saved");
  record("backend", {
    saved: saved.map(row => ({logId:row.id, ts:row.ts_ms, runtime:row.data?.runtime_id})),
    events: trace.map(({id, ts_ms, category, event, level}) => ({id, ts_ms, category, event, level})),
  });
  assert.equal(saved.length, first ? 1 : 2);
  assert.ok(saved.some(row => row.data?.runtime_id === next.id));
  record("passed", {first, category});
}

async function launch(first) {
  const port = Number(process.env.DEEPAGENT_TEST_CDP_PORT || 16790) + Number(first);
  const endpoint = `http://127.0.0.1:${port}`;
  assert(!await fetch(endpoint+"/json/version").then(() => true, () => false));
  const app = spawn(exe, [], {cwd:project, windowsHide:true, stdio:"ignore", env:{
    ...process.env, DEEPAGENT_DATA_ROOT:data, DEEPAGENT_DB_PATH:path.join(data,"deepagent.db"),
    DEEPAGENT_MANAGED_SETTINGS_DIR:data, RUST_LOG:"info",
    LOCALAPPDATA:path.join(data,"local"), APPDATA:path.join(data,"roaming"),
    WEBVIEW2_USER_DATA_FOLDER:path.join(data,"webview"),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port}`,
  }});
  record("launch", {first, pid:app.pid, category});
  let browser, page;
  try {
    for (let n=0; n<300; n++) {
      assert.equal(app.exitCode,null);
      if (await fetch(endpoint+"/json/version").then(r=>r.ok,()=>false)) break;
      await delay(200);
    }
    browser = await chromium.connectOverCDP(endpoint);
    for (let n=0; n<300 && !page; n++) {
      page = desktopMainPage(browser);
      if (!page) await delay(200);
    }
    assert.ok(page);
    await page.waitForFunction(()=>!!window.__TAURI_INTERNALS__?.invoke);
    const invoke = (cmd,args) => page.evaluate(([cmd,args])=>window.__TAURI_INTERNALS__.invoke(cmd,args),[cmd,args]);
    const roots = await invoke("runtime_roots");
    assert.ok(path.resolve(roots.active_root).toLowerCase().startsWith(data.toLowerCase()+path.sep), "runtime root must be isolated");
    if (system) {
      const logs = await invoke("runtime_logs_recent",{limit:100});
      const boot = logs.find(e=>e.event==="runtime_log_store_opened");
      record("backend_startup", {logId:boot?.id, ts:boot?.ts_ms, isolated:true});
    }
    if (first) {
      await invoke("add_project",{path:project});
      await invoke("set_active_project",{path:project});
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
    assert.equal(initial.enabled,versions || first);
    record("workspace_tools_status", {first, enabled:initial.enabled});
    if (system && !first) verifyPreference(false);
    assert.deepEqual(initial.tools.map(t=>t.name),["Node.js","Python"]);
    await assert.rejects(invoke("workspace_tools_reinstall",{id:"jdk-17"}));
    await page.emulateMedia({colorScheme:first?"dark":"light"});
    await page.locator(".app-navigation-bottom button[aria-label='设置']").click({timeout:90000});
    await page.locator('[data-menu-item="settings"]').click();
    await page.locator(`[data-cat="${category}"]`).click();
    const area = page.locator(`[data-settings-category="${category}"]`);
    const section = area.locator("[data-workspace-tools]");
    const toggle = section.getByRole("switch");
    const button = (name, parent=page) => parent.getByRole("button",{name,exact:true});
    const shot = async name => {
      await page.screenshot({path:path.join(output,name+".png"),animations:"disabled"});
      record("screenshot", {name});
    };
    if (versions) return await checkVersions({ page, area, first, invoke, shot });
    await section.locator("[role=switch]:enabled").waitFor();
    if (system) {
      await area.getByRole("heading",{name:"系统管理",exact:true}).waitFor();
      const integrationBefore = await invoke("system_integration_status");
      for (const name of ["登录后启动","命令行工具 PATH"]) {
        const control = area.getByRole("switch",{name});
        assert.ok(await control.isEnabled());
        if (integrationBefore.supported) {
          const original = name === "登录后启动" ? integrationBefore.startup_enabled : integrationBefore.path_enabled;
          const changed = !original;
          const waitSwitch = async value => {
            for (let attempt = 0; attempt < 100; attempt++) {
              if (await control.getAttribute("aria-checked") === String(value)) return;
              await delay(50);
            }
            throw new Error(`${name} did not reach ${value}`);
          };
          await control.click();
          await waitSwitch(changed);
          await control.click();
          await waitSwitch(original);
        }
      }
      record("system_integration_ui_verified", {supported: integrationBefore.supported});
      assert.ok(await button("选择备份",area).isEnabled());
      await button("创建备份",area).click();
      await area.getByText(/\d+ 个本机恢复点/).waitFor({timeout:60000});
      record("backup_created");
      await button("选择备份",area).click();
      const backupDialog = page.getByRole("dialog").filter({hasText:"本机备份"});
      await backupDialog.getByText("全局设置与 MCP",{exact:true}).first().waitFor({timeout:60000});
      await backupDialog.getByRole("button",{name:"校验",exact:true}).first().click();
      await backupDialog.getByText(/备份校验通过/).waitFor({timeout:60000});
      record("backup_validated");
      await backupDialog.getByRole("button",{name:"恢复",exact:true}).first().click();
      const restoreDialog = page.getByRole("dialog").filter({hasText:"确认恢复备份"});
      await restoreDialog.getByRole("button",{name:"恢复",exact:true}).click();
      await restoreDialog.waitFor({state:"hidden",timeout:60000});
      record("backup_restored");
      await shot(first ? "initial" : "restarted");
    }
    for (const item of initial.tools) {
      assert.equal(await section.getByText(item.name,{exact:true}).count(),0);
    }
    assert.equal(await button("管理更多运行环境",section).count(),0);
    assert.equal(await toggle.getAttribute("aria-checked"),String(first));
    await toggle.click();
    await section.locator(`[role=switch][aria-checked="${!first}"]:enabled`).waitFor();
    assert.equal((await invoke("workspace_tools_status")).enabled,!first);
    record("toggle_verified",{enabled:!first});
    if (system) verifyPreference(!first);
    if (first) {
      assert.ok(await button("重新安装",section).isEnabled());
      await button("重新安装",section).click();
      const disabledDialog = page.getByRole("dialog");
      await disabledDialog.getByText("已关闭托管工具。",{exact:false}).waitFor();
      await button("关闭",disabledDialog).click();
      await assert.rejects(invoke("workspace_tools_repair",{id:"node-24"}));
      await shot("disabled");
      return;
    }
    await section.scrollIntoViewIfNeeded();
    await shot("settings");
    // Simulate a partial managed installation only in the new isolated root.
    const damaged = system && !process.env.WORKSPACE_TOOLS_DOWNLOAD && !process.env.WORKSPACE_TOOLS_CANCEL;
    if (damaged) fs.mkdirSync(path.join(roots.active_root,"sdk","node-24"),{recursive:true});
    await button("诊断",section).click();
    const dialog = page.getByRole("dialog");
    for (const item of initial.tools) {
      await dialog.getByText(`${item.name} ${item.requirement}`,{exact:true}).waitFor();
    }
    const report = await invoke("workspace_tools_diagnose");
    assert.equal(typeof report.writable,"boolean");
    if (damaged) {
      assert.equal(report.tools.find(item=>item.id==="node-24")?.managed,"damaged");
      await dialog.getByText(/托管包异常/).first().waitFor();
      record("damaged_fixture", {normalBadgeVisible:await area.getByText("运行正常",{exact:true}).isVisible()});
    }
    record("workspace_tools_diagnose", {writable:report.writable,tools:report.tools.map(({id,managed,source})=>({id,managed,source}))});
    assert(!JSON.stringify(report.tools).includes(data));
    await page.evaluate(()=>Object.defineProperty(navigator,"clipboard",{
      configurable:true, value:{writeText:async value=>{window.toolCopy=value;}},
    }) && true);
    await button("复制报告",dialog).click();
    await page.waitForFunction(()=>!!window.toolCopy);
    const copy = await page.evaluate(()=>JSON.parse(window.toolCopy));
    assert.ok(!("dependents" in copy));
    assert(!JSON.stringify(copy).includes(data));
    for (const names of Object.values(report.dependents || {})) {
      for (const name of names) assert.ok(!JSON.stringify(copy).includes(JSON.stringify(name)));
    }
    console.log("Redacted copy passed");
    record("redacted_copy_verified");
    console.log(report.tools.map(t=>[t.name,t.version,t.source,t.managed]));
    await delay(350);
    await shot("diagnose");
    if (report.tools.some(t=>t.available && t.managed!=="installed") && await button("修复工具",dialog).isEnabled()) {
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
    if (damaged) {
      const after = await invoke("workspace_tools_status");
      assert.ok(after.tools.every(tool=>!tool.busy));
      assert.deepEqual(after.tools.map(t=>t.managed),report.tools.map(t=>t.managed));
      record("cancel_verified");
    }
    await button("诊断",section).click();
    await button("管理更多运行环境",dialog).click();
    await dialog.waitFor({state:"hidden"});
    await page.locator('[data-settings-category="resources"]:visible').waitFor();
    if (system) {
      await page.locator('[data-cat="system"]').click();
      await button("打开资源",area).click();
      const resources=page.locator('[data-settings-category="resources"]:visible');
      const search=resources.getByRole("searchbox",{name:"搜索资源"});
      await search.fill("no-such-runtime-fixture");
      await resources.getByText("未找到匹配的资源").waitFor();
      await search.fill("node");
      await resources.getByText("Node.js",{exact:true}).first().waitFor();
      await shot("resources");
    }
    if (system) {
      const recentLogs = await invoke("runtime_logs_recent",{limit:500});
      const managementLogs = recentLogs.filter(entry => /backup|restore|diagnostic|system_integration|runtime_log_store_opened/i.test(`${entry.category} ${entry.event} ${entry.message ?? ""}`));
      const { DatabaseSync } = require("node:sqlite");
      const db = new DatabaseSync(path.join(data,"deepagent.db"), {readOnly:true});
      try {
        const eventRows = db.prepare("SELECT event_type, COUNT(*) AS count FROM run_events GROUP BY event_type ORDER BY event_type").all();
        const recoveryRows = db.prepare("SELECT id FROM documents WHERE collection='recovery_points_v1' ORDER BY updated_at").all();
        record("backend_trace_verified", {runtimeLogCount:managementLogs.length, runEventTypes:eventRows, recoveryPointCount:recoveryRows.length});
        assert.ok(managementLogs.some(entry => entry.event === "runtime_log_store_opened"));
        assert.ok(managementLogs.some(entry => entry.category === "system_integration" && entry.event === "status"));
        if (process.platform === "win32") {
          assert.ok(managementLogs.some(entry => entry.category === "system_integration" && entry.event === "set_startup"));
          assert.ok(managementLogs.some(entry => entry.category === "system_integration" && entry.event === "set_path"));
        }
        assert.ok(recoveryRows.length >= 1);
      } finally { db.close(); }
    }
    record("passed",{category});
    console.log("Workspace tools UI and restart passed");
  } catch (e) {
    try { console.error("VISIBLE_TEXT", (await page?.locator("body").innerText()).slice(-3000)); } catch {}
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
