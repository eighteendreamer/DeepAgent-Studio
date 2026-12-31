const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const Module = require("node:module");
const test = require("node:test");
const ts = require("typescript");
const filename = path.resolve(__dirname, "../src/components/settings/ComputerSettings.tsx");

test("desktop startup registers plugin resources before checking the computer driver", () => {
  const shell = fs.readFileSync(path.resolve(__dirname, "../src-tauri/src/lib.rs"), "utf8");
  const startup = shell.slice(shell.indexOf("let deferred_tasks = StartupDeferrals::new"),
    shell.indexOf("app.manage(deferred_tasks)"));
  const warmup = startup.match(/let (\w+) = \{[^}]*?spawn_blocking\(move \|\| \{[^}]*?runtime\.sync_plugin_resources/);
  assert.ok(warmup, "plugin resource registration must expose its completion");
  const wait = startup.indexOf(warmup[1] + ".await");
  assert.ok(wait > warmup.index && wait < startup.indexOf("computer.refresh().await"),
    "the first driver lookup must wait for the resource catalog");
});

test("computer resource installation uses the backend's stable registry identity", () => {
  const component = fs.readFileSync(filename, "utf8");
  const resource = fs.readFileSync(path.resolve(__dirname,
    "../../../crates/deepagent-app-core/src/platform/computer_control/resource.rs"), "utf8");
  const frontend = component.match(/const DRIVER = "([^"]+)"/);
  const backend = resource.match(/pub const ID: &str = "([^"]+)"/);
  assert.ok(frontend && backend, "both resource consumers must expose their registry identity");
  assert.equal(frontend[1], backend[1]);
});

test("computer authorization requests use a non-dismissible confirmation modal", () => {
  const approval = fs.readFileSync(path.resolve(__dirname, "../src/components/ApprovalDialog.tsx"), "utf8");
  const component = fs.readFileSync(filename, "utf8");
  assert.match(component, /<ApprovalDialog presentation="modal"/);
  assert.match(approval, /presentation === "modal"/);
  assert.match(approval, /closeOnBackdrop=\{false\}[\s\S]*?closeOnEscape=\{false\}/);
  assert.match(approval, /<DialogHeader className="flex-col items-stretch justify-start gap-2">/);
  assert.match(approval, /t\("approvalDialog\.authorizationAllApps"\)/);
  assert.match(approval, /isComputerAuthorization \? t\("approvalDialog\.confirmAuthorization"\)/);
});

async function mount({ refreshStatus, language = "zh" } = {}) {
  const cells = [], effects = [], calls = [];
  let cursor = 0, first = true, tree, changed, approve, finish;
  let status = { supported: true, plugin_enabled: true, policy_allowed: true, driver_verified: true,
    driver_version: "0.69.0", grant: null, browser_grant: null, stopped: false, active_runs: [], error: null };
  const compiled = ts.transpileModule(fs.readFileSync(filename, "utf8"), {
    compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX },
  });
  const loaded = new Module(filename, module); loaded.filename = filename; loaded.paths = Module._nodeModulePaths(path.dirname(filename));
  const native = loaded.require.bind(loaded);
  loaded.require = id => {
    if (id === "react") return {
      useState(initial) { const index = cursor++; if (!(index in cells)) cells[index] = typeof initial === "function" ? initial() : initial; return [cells[index], value => { cells[index] = typeof value === "function" ? value(cells[index]) : value; }]; },
      useRef(initial) { const index = cursor++; if (!(index in cells)) cells[index] = { current: initial }; return cells[index]; },
      useEffect(effect) { if (first) effects.push(effect); },
    };
    if (id === "react-i18next") return { useTranslation: () => ({ t: key => key, i18n: { language } }) };
    if (id.startsWith("../shadcn/")) return new Proxy({}, { get: (_, key) => String(key) });
    if (id === "../ApprovalDialog") return { ApprovalDialog: "ApprovalDialog" };
    if (id === "../../api") return {
      computerStatus: async active => { calls.push(["status", active]); return active && refreshStatus ? refreshStatus() : status; },
      computerSubscribe: async (callback, approval) => { changed = callback; approve = approval; return () => {}; },
      setPluginEnabled: async (...args) => calls.push(["plugin", ...args]),
      computerAuthorize: (executable, control, origins, scope) => { calls.push(["authorize", executable, control, origins, ...(scope ? [scope] : [])]); approve({ call_id: "resource", tool: "computer_control_authorize", scopes: ["single_call"] }); return new Promise((resolve, reject) => { finish = approved => approved ? resolve() : reject(new Error("invalid input: computer resource authorization declined, expired or invalidated")); }); },
      resolveApproval: async (...args) => { calls.push(["answer", ...args]); finish(args[1]); return true; },
      computerRevoke: async scope => { calls.push(["revoke", scope]); status = { ...status, grant: scope === "browser" ? status.grant : null, browser_grant: scope === "desktop" ? status.browser_grant : null, stopped: true }; },
      runtimeProgressSubscribe: async () => () => {}, runtimeInstall: async () => {}, runtimeCancel: async () => {},
    };
    return native(id);
  };
  loaded._compile(compiled.outputText, filename);
  function render() { cursor = 0; tree = loaded.exports.ComputerSettings(); first = false; }
  function nodes() {
    const all = [];
    function visit(node) { if (Array.isArray(node)) return node.forEach(visit); if (!node?.props) return; all.push(node); visit(node.props.children); }
    visit(tree); return all;
  }
  function button(key) { const n = nodes().find(n => n.type === "Button" && (n.props.children === key || Array.isArray(n.props.children) && n.props.children.includes(key))); assert.ok(n,key); return n.props; }
  render(); effects.forEach(effect => effect()); await new Promise(setImmediate); render();
  return { calls, nodes, render, button, changed, setStatus(value) { status = { ...status, ...value }; changed(); } };
}

test("opening computer settings reads published state without probing or installing", async () => {
  const ui = await mount();
  assert.ok(ui.calls.every(call => call[0] === "status" && call[1] === false));
  ui.button("settings.computer.refresh").onClick(); await new Promise(setImmediate); ui.render();
  assert.equal(ui.calls.filter(call => call[0] === "status" && call[1] === true).length, 1);
});

test("manual refresh keeps the form usable, retains drafts and coalesces repeated clicks", async () => {
  let finish;
  const ui = await mount({ refreshStatus: () => new Promise(resolve => { finish = resolve; }) });
  ui.nodes().find(n => n.props.id === "computer-browser-executable").props.onChange({target:{value:"C:\\synthetic\\editor.exe"}});
  ui.render();
  const cachedReads = ui.calls.filter(call => call[0] === "status" && !call[1]).length;
  const refresh = ui.button("settings.computer.refresh");
  refresh.onClick();
  ui.render();
  assert.equal(ui.nodes().find(n => n.props.id === "computer-browser-executable").props.disabled, false,
    "refresh must not fade and disable the entire form");
  assert.equal(ui.button("settings.computer.refresh")["aria-busy"], true);
  assert.equal(ui.button("settings.computer.authorize").disabled, false);
  assert.equal(ui.button("settings.computer.disablePlugin").disabled, false);
  assert.equal(ui.nodes().find(n => n.props.id === "computer-browser-executable").props.value, "C:\\synthetic\\editor.exe");
  refresh.onClick();
  assert.equal(ui.calls.filter(call => call[0] === "status" && call[1]).length, 1);
  finish({supported:true,plugin_enabled:true,policy_allowed:true,driver_verified:false,
    driver_version:"refreshed",grant:null,browser_grant:null,stopped:false,active_runs:[],error:null});
  await new Promise(setImmediate); ui.render();
  assert.equal(ui.button("settings.computer.refresh")["aria-busy"], false);
  assert.equal(ui.calls.filter(call => call[0] === "status" && !call[1]).length, cachedReads,
    "the active refresh response must not trigger another redundant cached read");
  assert.equal(ui.button("settings.computer.authorize").disabled, true, "apply the refreshed resource state");
  assert.equal(ui.nodes().find(n => n.props.id === "computer-browser-executable").props.value, "C:\\synthetic\\editor.exe");
});

test("manual refresh failure stays visible and permits retry without losing cached fields", async () => {
  let attempts = 0;
  const ui = await mount({ refreshStatus: async () => {
    if (++attempts === 1) throw new Error("synthetic refresh failure");
    return {supported:true,plugin_enabled:true,policy_allowed:true,driver_verified:true,
      driver_version:"recovered",grant:null,browser_grant:null,stopped:false,active_runs:[],error:null};
  } });
  ui.button("settings.computer.refresh").onClick();
  await new Promise(setImmediate); ui.render();
  assert.match(ui.nodes().find(n => n.props.role === "alert")?.props.children ?? "", /synthetic refresh failure/);
  assert.equal(ui.button("settings.computer.refresh").disabled, false);
  assert.equal(ui.nodes().find(n => n.props.id === "computer-browser-executable").props.disabled, false);
  ui.button("settings.computer.refresh").onClick();
  await new Promise(setImmediate); ui.render();
  assert.equal(attempts, 2);
  assert.equal(ui.nodes().some(n => n.props.role === "alert"), false);
});

test("authorization uses the unified approval card and stop remains available", async () => {
  const ui = await mount();
  assert.equal(ui.nodes().some(n => n.props.id === "computer-executable"),false,"all-app authorization must not require a path");
  assert.equal(ui.nodes().some(n => n.props.id === "computer-access"), false, "desktop grant has no lower-permission option");
  assert.equal(ui.button("settings.computer.authorize").disabled,false);
  ui.button("settings.computer.authorize").onClick(); await new Promise(setImmediate); ui.render();
  assert.deepEqual(ui.calls.find(call => call[0] === "authorize").slice(1),["",true,undefined,"all_applications"]);
  const approval = ui.nodes().find(n => n.type === "ApprovalDialog"); assert.ok(approval);
  assert.equal(approval.props.presentation, "modal");
  approval.props.onApprove(); await new Promise(setImmediate); ui.render();
  assert.deepEqual(ui.calls.find(call => call[0] === "answer"), ["answer", "resource", true, "single_call"]);
  ui.button("settings.computer.stopAll").onClick(); await new Promise(setImmediate); ui.render();
  assert.ok(ui.calls.some(call => call[0] === "revoke"));
  ui.setStatus({policy_allowed:false}); await new Promise(setImmediate); ui.render();
  assert.equal(ui.button("settings.computer.authorize").disabled,true);
});

test("rejecting computer authorization closes the modal without showing an error", async () => {
  const ui = await mount();
  ui.button("settings.computer.authorize").onClick();
  await new Promise(setImmediate); ui.render();
  const approval = ui.nodes().find(n => n.type === "ApprovalDialog");
  assert.ok(approval);
  approval.props.onReject();
  await new Promise(setImmediate); ui.render();
  assert.equal(ui.nodes().some(n => n.props.role === "alert"), false);
  assert.deepEqual(ui.calls.find(call => call[0] === "answer"), ["answer", "resource", false, "single_call"]);
});

test("published startup or refresh failures remain visible after cached status reads", async () => {
  const ui = await mount();
  ui.setStatus({ error: "Driver integrity mismatch; repair the resource" });
  await new Promise(setImmediate); ui.render();
  ui.button("settings.computer.refresh").onClick();
  await new Promise(setImmediate); ui.render();
  assert.equal(ui.nodes().find(node => node.props.role === "alert")?.props.children,
    "Driver integrity mismatch; repair the resource");
});

test("isolated browser authorization uses exact origins and the same approval surface", async () => {
  const ui = await mount();
  ui.nodes().find(n => n.props.id === "computer-browser-executable").props.onChange({target:{value:"C:\\synthetic\\msedge.exe"}});
  ui.nodes().find(n => n.props.id === "computer-browser-origins").props.onChange({target:{value:"https://example.com\nhttp://localhost:8023"}});
  ui.render();
  assert.equal(ui.button("settings.computer.authorizeBrowser").disabled, false);
  ui.button("settings.computer.authorizeBrowser").onClick(); await new Promise(setImmediate); ui.render();
  assert.deepEqual(ui.calls.find(c => c[0] === "authorize").slice(1), ["C:\\synthetic\\msedge.exe", false, ["https://example.com", "http://localhost:8023"]]);
  const approval = ui.nodes().filter(n => n.type === "ApprovalDialog"); assert.equal(approval.length, 1);
  assert.equal(approval[0].props.presentation, "modal");
  approval[0].props.onApprove(); await new Promise(setImmediate); ui.render();
  assert.deepEqual(ui.calls.find(c => c[0] === "answer"), ["answer", "resource", true, "single_call"]);
  ui.setStatus({policy_allowed:false}); await new Promise(setImmediate); ui.render();
  assert.equal(ui.button("settings.computer.authorizeBrowser").disabled, true);
  assert.ok(ui.calls.filter(c => c[0] === "status").every(c => c[1] === false), "authorization reuses cached status reads");
});

test("browser scope and expiry are cached and revocation does not clear the native grant", async () => {
  const ui = await mount({ language: "my" });
  const expires_at = Date.now() + 60000;
  ui.setStatus({grant:{executable:"native.exe",control:false,expires_at}, browser_grant:{executable:"msedge.exe",profile:"isolated_new",control:true,origins:["https://example.com"],expires_at}});
  await new Promise(setImmediate); ui.render();
  assert.ok(ui.nodes().some(n => Array.isArray(n.props.children) && n.props.children.includes(new Date(expires_at).toLocaleString("my"))));
  assert.ok(ui.nodes().some(n => n.props.children === "https://example.com"));
  ui.button("settings.computer.revokeBrowser").onClick(); await new Promise(setImmediate); ui.render();
  assert.deepEqual(ui.calls.find(c => c[0] === "revoke"), ["revoke", "browser"]);
  assert.ok(ui.nodes().some(n => n.props.children === "native.exe"));
  assert.ok(ui.calls.filter(c => c[0] === "status").every(c => c[1] === false));
});

test("permanent desktop authorization is ready, has no expiry date and can be revoked", async () => {
  const ui = await mount();
  ui.setStatus({ grant: { all_applications: true, control: true, expires_at: null }, stopped: false });
  await new Promise(setImmediate); ui.render();
  assert.ok(ui.nodes().some(n => n.props.role === "status" && n.props.children === "settings.computer.ready"));
  assert.ok(ui.nodes().some(n => Array.isArray(n.props.children) && n.props.children.includes("settings.computer.untilRevoked")));
  assert.ok(!ui.nodes().some(n => Array.isArray(n.props.children) && n.props.children.includes("settings.computer.expires")));
  ui.button("settings.computer.revoke").onClick();
  await new Promise(setImmediate); ui.render();
  assert.deepEqual(ui.calls.find(c => c[0] === "revoke"), ["revoke", "desktop"]);
});

test("foreground collaboration requires explicit selection and fresh approval", async () => {
  const ui = await mount();
  const delivery = () => ui.nodes().find(n => n.type === "Select" && n.props.value !== "observe").props;
  assert.equal(ui.nodes().find(n => n.props.id === "computer-delivery").props.disabled, true);
  ui.setStatus({ capabilities: { foreground_input: true } });
  await new Promise(setImmediate); ui.render();
  assert.equal(delivery().value, "background");
  delivery().onValueChange("foreground"); ui.render();
  assert.ok(ui.nodes().some(n => n.props.children === "settings.computer.foregroundInfo"));
  assert.ok(!ui.calls.some(c => c[0] === "authorize"));
  ui.button("settings.computer.authorize").onClick(); await new Promise(setImmediate); ui.render();
  assert.deepEqual(ui.calls.find(c => c[0] === "authorize").slice(1), ["", true, undefined, "all_applications_foreground"]);
  ui.nodes().find(n => n.type === "ApprovalDialog").props.onReject();
  await new Promise(setImmediate); ui.render();
  assert.equal(ui.nodes().some(n => n.props.role === "alert"), false);
  ui.setStatus({ capabilities: { foreground_input: false } });
  await new Promise(setImmediate); ui.render();
  assert.equal(delivery().value, "background");
});
