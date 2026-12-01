const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const Module = require("node:module");
const test = require("node:test");
const ts = require("typescript");
const filename = path.resolve(__dirname, "../src/components/settings/ComputerSettings.tsx");

test("computer resource installation uses the backend's stable registry identity", () => {
  const component = fs.readFileSync(filename, "utf8");
  const resource = fs.readFileSync(path.resolve(__dirname,
    "../../../crates/deepagent-app-core/src/computer_control/resource.rs"), "utf8");
  const frontend = component.match(/const DRIVER = "([^"]+)"/);
  const backend = resource.match(/pub const ID: &str = "([^"]+)"/);
  assert.ok(frontend && backend, "both resource consumers must expose their registry identity");
  assert.equal(frontend[1], backend[1]);
});

async function mount() {
  const cells = [], effects = [], calls = [];
  let cursor = 0, first = true, tree, changed, approve, finish;
  let status = { supported: true, plugin_enabled: true, policy_allowed: true, driver_verified: true,
    driver_version: "0.69.0", grant: null, stopped: false, active_runs: [], error: null };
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
    if (id === "react-i18next") return { useTranslation: () => ({ t: key => key }) };
    if (id.startsWith("../shadcn/")) return new Proxy({}, { get: (_, key) => String(key) });
    if (id === "../ApprovalDialog") return { ApprovalDialog: "ApprovalDialog" };
    if (id === "../../api") return {
      computerStatus: async active => { calls.push(["status", active]); return status; },
      computerSubscribe: async (callback, approval) => { changed = callback; approve = approval; return () => {}; },
      setPluginEnabled: async (...args) => calls.push(["plugin", ...args]),
      computerAuthorize: (executable, control) => { calls.push(["authorize", executable, control]); approve({ call_id: "resource", scopes: ["single_call"] }); return new Promise(resolve => { finish = resolve; }); },
      resolveApproval: async (...args) => { calls.push(["answer", ...args]); finish(); return true; },
      computerRevoke: async () => { calls.push(["revoke"]); status = { ...status, grant: null, stopped: true }; },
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

test("authorization uses the unified approval card and stop remains available", async () => {
  const ui = await mount();
  ui.nodes().find(n => n.props.id === "computer-executable").props.onChange({target:{value:"C:\\synthetic\\editor.exe"}}); ui.render();
  ui.button("settings.computer.authorize").onClick(); await new Promise(setImmediate); ui.render();
  assert.equal(ui.calls.find(call => call[0] === "authorize")[2], false);
  const approval = ui.nodes().find(n => n.type === "ApprovalDialog"); assert.ok(approval);
  approval.props.onApprove(); await new Promise(setImmediate); ui.render();
  assert.deepEqual(ui.calls.find(call => call[0] === "answer"), ["answer", "resource", true, "single_call"]);
  ui.button("settings.computer.stopAll").onClick(); await new Promise(setImmediate); ui.render();
  assert.ok(ui.calls.some(call => call[0] === "revoke"));
  ui.setStatus({policy_allowed:false}); await new Promise(setImmediate); ui.render();
  assert.equal(ui.button("settings.computer.authorize").disabled,true);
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
