// Render production settings and API serializers; only native IPC/hardware is stubbed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || "playwright");

async function main() {
  const root = path.resolve(__dirname, "..");
  const output = path.join(root, "target/desktop-settings-audit");
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, "index.html"), '<!doctype html><html><head><meta charset="UTF-8"></head><body style="margin:0"><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output, "fixture.tsx"), `
    import React, { useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css'; import '/src/icons'; import i18n from '/src/i18n';
    import { ThemeProvider } from '/src/theme/ThemeProvider';
    import { DictationSettingsSection } from '/src/components/settings/DictationSettingsSection';
    import { NotificationSettingsSection } from '/src/components/settings/NotificationSettingsSection';
    import { GitSettings } from '/src/components/settings/GitSettings';
    import { ConnectionsSettings } from '/src/components/settings/ConnectionsSettings';
    import { GitChangesPanel } from '/src/components/git/GitChangesPanel';
    import { GitPushPanel } from '/src/components/git/GitPushPanel';
    i18n.changeLanguage('zh');
    function Fixture() {
      const [pane, setPane] = useState('general'); const [openSshCreateRequest, setOpenSshCreateRequest] = useState(0);
      window.__setPane = setPane; window.__openSshCreate = () => setOpenSshCreateRequest(value => value + 1);
      return <ThemeProvider><main className="settings-section" style={{ padding: 40, maxWidth: 1100, margin: '0 auto' }}>
        {pane === 'general' ? <><DictationSettingsSection /><NotificationSettingsSection /></> : pane === 'git' ? <GitSettings /> : pane === 'connections' ? <ConnectionsSettings openSshCreateRequest={openSshCreateRequest} /> : pane === 'push' ? <div style={{height: 700}}><GitPushPanel projectPath="D:/fixture/repo" /></div> : <div style={{height: 700}}><GitChangesPanel projectPath="D:/fixture/repo" changes={{project_path:'D:/fixture/repo',repo_root:'D:/fixture/repo',is_repo:true,additions:1,deletions:0,files:[{path:'src/settings.ts',old_path:null,status:'M ',category:'staged',additions:1,deletions:0,line_stats_available:true}]}} /></div>}
      </main></ThemeProvider>;
    }
    createRoot(document.getElementById('root')!).render(<Fixture />);
  `);
  const { createServer } = await import("vite");
  const { default: react } = await import("@vitejs/plugin-react");
  const server = await createServer({ root, configFile: false, cacheDir: path.join(output, "vite-cache"), plugins: [react()],
    optimizeDeps: { entries: [path.join(output, "index.html")] }, server: { host: "127.0.0.1", port: Number(process.env.SETTINGS_TEST_PORT || 0), watch: null } });
  let browser;
  const errors = [];
  try {
    await server.listen();
    const executablePath = [process.env["ProgramFiles(x86)"], process.env.ProgramFiles].filter(Boolean)
      .map(dir => path.join(dir, "Microsoft/Edge/Application/msedge.exe")).find(fs.existsSync);
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    const page = await browser.newPage({ viewport: { width: 1200, height: 1000 } });
    page.on("pageerror", error => errors.push(error.message));
    await page.addInitScript(() => {
      const callbacks = new Map(), listeners = new Map(); let sequence = 0;
      window.__calls = [];
      const read = (key, fallback) => JSON.parse(localStorage.getItem("fixture:" + key) || JSON.stringify(fallback));
      const write = (key, value) => localStorage.setItem("fixture:" + key, JSON.stringify(value));
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
        transformCallback: callback => { callbacks.set(++sequence, callback); return sequence; }, unregisterCallback: id => callbacks.delete(id),
        invoke: async (command, args = {}) => {
          window.__calls.push({ command, args });
          if (command === "git_preferences") return read("git", null);
          if (command === "git_preferences_save") { write("git", args.preferences); return args.preferences; }
          if (command === "plugin:event|listen") { listeners.set(++sequence, args); return sequence; }
          if (command === "plugin:event|unlisten") { listeners.delete(args.eventId); return; }
          if (command === "desktop_notification_settings") return read("notifications", { completion: "unfocused", permission: true, issue: true });
          if (command === "desktop_notification_save") { write("notifications", args.settings); return args.settings; }
          if (command === "dictation_snapshot") return { supported: true, settings: read("dictation", { hold: null, toggle: null, dictionary: [] }), status: { phase: "idle", error: null }, history: read("history", [{ id: "fixture", created_at: 1700000000000, text: "可找回的听写内容", inserted: false }]) };
          if (command === "dictation_save") { write("dictation", args.settings); return window.__TAURI_INTERNALS__.invoke("dictation_snapshot"); }
          if (command === "dictation_clear_history") { write("history", []); return; }
          if (command === "dictation_shortcut_capture" || command === "set_window_translucent") return;
          if (command === "ssh_list_connections") return [{ id: "fixture-ssh", name: "测试连接", host: "localhost", port: 2222, username: "fixture", auth_type: "agent", status: "connected", host_key_policy: "strict", known_hosts_path: "", last_error: null }];
          if (command === "ssh_list_host_keys") return [];
          if (command === "git_commit_message_draft") return { title: "【fix】修复设置", body: "- 按偏好生成", files: [], source: "staged", blocked_reason: null };
          if (command === "git_push_preview") return { is_repo: true, project_path: "D:/fixture/repo", current_branch: "fixture", remote: "origin", remote_branch: "fixture", ahead: 1, behind: 0, commits: [], files: [], blocked_reason: null };
          if (command === "git_push_risk_scan") return { risks: [], blocked_reason: null };
          if (command === "git_push") return { ok: true, stdout: "fixture pushed", stderr: "" };
          if (command === "git_diff") return { path: "src/settings.ts", diff: "", hunks: [], is_binary: false };
          if (command.startsWith("plugin:")) return null;
          throw new Error("Unhandled fixture IPC: " + command);
        },
      };
    });
    await page.goto(server.resolvedUrls.local[0] + "target/desktop-settings-audit/index.html", { waitUntil: "domcontentloaded", timeout: 120000 });
    const notifications = page.getByRole("region", { name: "通知", exact: true });
    const permission = notifications.getByRole("switch").nth(0);
    await permission.waitFor({ timeout: 60000 });
    await page.waitForFunction(() => !document.querySelector('[role="switch"]').disabled);
    await permission.click();
    await page.waitForFunction(() => JSON.parse(localStorage.getItem("fixture:notifications")).permission === false);
    await notifications.getByRole("button").first().click();
    await page.getByRole("menuitem", { name: "从不", exact: true }).click();
    await page.waitForFunction(() => JSON.parse(localStorage.getItem("fixture:notifications")).completion === "never");
    await page.reload();
    await page.waitForFunction(() => document.querySelector('[role="switch"][aria-checked="false"]'));
    assert.match(await notifications.innerText(), /从不/);
    const dictation = page.getByRole("region", { name: "听写", exact: true });
    await dictation.getByRole("button", { name: "设置", exact: true }).first().click();
    const dialog = page.getByRole("dialog");
    await dialog.waitFor();
    await page.screenshot({ path: path.join(output, "dictation-shortcut-dialog.png") });
    const recorder = dialog.getByRole("button").filter({ hasText: /设置快捷键|未分配|录入|点击/ });
    // The real shortcut recorder exposes the recorded field as its label.
    const recordButton = dialog.getByRole("button", { name: /听写快捷键/ }).first();
    if (await recordButton.count()) await recordButton.click(); else await recorder.first().click();
    await page.keyboard.press("Control+Shift+D");
    await dialog.getByRole("button", { name: "保存", exact: true }).click();
    await page.waitForFunction(() => JSON.parse(localStorage.getItem("fixture:dictation") || '{}').hold === "mod+shift+d");
    await dictation.getByRole("button", { name: "听写词典", exact: true }).click();
    await dialog.getByRole("textbox", { name: "听写词典" }).fill("DeepAgent\nEighteen");
    await dialog.getByRole("button", { name: "保存", exact: true }).click();
    await page.waitForFunction(() => JSON.parse(localStorage.getItem("fixture:dictation")).dictionary.length === 2);
    await dictation.getByRole("button", { name: "查看记录" }).click();
    assert.match(await dictation.innerText(), /可找回的听写内容/);
    await page.screenshot({ path: path.join(output, "general-settings.png") });
    await dictation.getByRole("button", { name: "清空记录" }).click();
    await page.waitForFunction(() => JSON.parse(localStorage.getItem("fixture:history")).length === 0);
    await page.evaluate(() => window.__setPane("git"));
    await page.getByRole("textbox", { name: "分支前缀" }).fill("feature");
    await page.getByRole("textbox", { name: "提交说明偏好", exact: true }).fill("提交信息使用中文");
    await page.getByRole("switch", { name: "批量提交自动暂存" }).click();
    await page.getByRole("button", { name: "保存偏好", exact: true }).click();
    await page.waitForFunction(() => JSON.parse(localStorage.getItem("deepagent.git.settings.v1")).branchPrefix === "feature/");
    await page.screenshot({ path: path.join(output, "git-settings.png") });
    await page.evaluate(() => window.__setPane("changes"));
    await page.getByRole("button", { name: "生成信息", exact: true }).click();
    await page.waitForFunction(() => window.__calls.some(call => call.command === "git_commit_message_draft" && call.args.instructions === "提交信息使用中文"));
    assert.match(await page.getByRole("textbox").last().inputValue(), /修复设置/);
    await page.evaluate(() => window.__setPane("push"));
    await page.getByRole("button", { name: /上传.*1|推送.*1/ }).waitFor();
    await page.getByRole("button", { name: /上传.*1|推送.*1/ }).click();
    await page.getByRole("dialog").waitFor();
    assert.equal(await page.evaluate(() => window.__calls.filter(call => call.command === "git_push").length), 0);
    await page.getByRole("dialog").getByRole("button", { name: "取消", exact: true }).click();
    assert.equal(await page.evaluate(() => window.__calls.filter(call => call.command === "git_push").length), 0);
    await page.evaluate(() => {
      const settings = JSON.parse(localStorage.getItem("deepagent.git.settings.v1")); settings.confirmBeforePush = false;
      localStorage.setItem("deepagent.git.settings.v1", JSON.stringify(settings));
      window.dispatchEvent(new StorageEvent("storage", { key: "deepagent.git.settings.v1" }));
    });
    await page.getByRole("button", { name: /上传.*1|推送.*1/ }).click();
    await page.waitForFunction(() => window.__calls.filter(call => call.command === "git_push").length === 1);
    assert.equal(await page.getByRole("dialog").count(), 0);
    await page.evaluate(() => window.__setPane("connections"));
    await page.getByText("测试连接", { exact: true }).waitFor();
    await page.evaluate(() => window.__openSshCreate());
    const sshCreateDialog = page.getByRole("dialog", { name: "新建 SSH 连接" });
    await sshCreateDialog.waitFor();
    await sshCreateDialog.getByRole("button", { name: "取消", exact: true }).click();
    assert.equal(await page.getByRole("dialog").count(), 0, "settings route opens and closes the existing SSH create form");
    const trust = page.getByRole("button", { name: "主机信任", exact: true });
    const testButton = page.getByRole("button", { name: "测试", exact: true });
    const trustBounds = await trust.boundingBox(), testBounds = await testButton.boundingBox();
    assert.ok(Math.abs(trustBounds.y - testBounds.y) < 2, "host trust shares the action row");
    const create = page.getByRole("button", { name: "新建 SSH 连接", exact: true });
    const createBounds = await create.boundingBox();
    const importBounds = await page.getByRole("button", { name: "导入 OpenSSH 配置", exact: true }).boundingBox();
    assert.ok(createBounds.y < trustBounds.y, "creation/import moved above connection cards");
    assert.deepEqual([createBounds.height, importBounds.height], [36, 36], "SSH toolbar actions use matching heights");
    assert.equal(createBounds.y, importBounds.y, "SSH toolbar actions align");
    await page.screenshot({ path: path.join(output, "connections.png") });
    assert.deepEqual(errors, []);
    console.log(JSON.stringify({ passed: ["notification persistence and controls", "shortcut dialog/capture", "dictionary and recoverable history", "Git settings and draft instruction consumption", "connection toolbar layout"], screenshots: output }, null, 2));
  } finally { await browser?.close(); await server.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
