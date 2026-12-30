const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const Module = require("node:module");
const { pathToFileURL } = require("node:url");
const test = require("node:test");
const ts = require("typescript");

const settle = () => new Promise(resolve => setImmediate(resolve));
function deferred() {
  let resolve, reject;
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}
function resource(id = "java") {
  return { id, name: id === "java" ? "Eclipse Temurin JDK" : "Node.js", capability: id,
    version: "test", size_bytes: 1024, installed: false, available_for_platform: true,
    checksum_pinned: true, install_path: null, install_source: null };
}

// Render the real component and drive its production callbacks with controlled IPC.
// No runtime files are installed or removed by these tests.
async function mount(overrides = {}, language = "zh") {
  const cells = [], effects = [], notices = [], listeners = [];
  let cursor = 0, first = true, tree;
  let resources = [resource(), resource("node")];
  const api = {
    peekRuntimeList: () => undefined,
    runtimeSnapshot: async () => null,
    runtimeCatalog: async () => structuredClone(resources),
    runtimeList: async () => structuredClone(resources),
    runtimeRoots: async () => ({ active_root: "test/resources", fallback_roots: [] }),
    runtimeInstall: async id => {
      const installed = { ...resources.find(item => item.id === id), installed: true,
        install_path: "test/resources/java", install_source: "active" };
      resources = resources.map(item => item.id === id ? installed : item);
      return installed;
    },
    runtimeUninstall: async id => {
      resources = resources.map(item => item.id === id ? resource(id) : item);
      return true;
    },
    runtimeProgressSubscribe: async (id, callback) => { listeners.push({ id, callback }); return () => {}; },
    runtimeCancel: async () => true,
    ...overrides,
  };
  function useState(initial) {
    const index = cursor++;
    if (!(index in cells)) cells[index] = typeof initial === "function" ? initial() : initial;
    return [cells[index], value => { cells[index] = typeof value === "function" ? value(cells[index]) : value; }];
  }
  const filename = path.resolve(__dirname, "../src/components/settings/RuntimeResourceSettings.tsx");
  const source = fs.readFileSync(filename, "utf8").replaceAll("import.meta.url", JSON.stringify(pathToFileURL(filename).href));
  const compiled = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
  });
  const loaded = new Module(filename, module);
  loaded.filename = filename; loaded.paths = Module._nodeModulePaths(path.dirname(filename));
  const native = loaded.require.bind(loaded);
  loaded.require = id => {
    if (id === "react") return { useState, useRef: value => useState(() => ({ current: value }))[0], useEffect: effect => { if (first) effects.push(effect); }, useMemo: factory => factory() };
    if (id === "react-i18next") return require("./test-i18n.cjs").testI18n(language);
    if (id === "../../api") return api;
    if (id === "../message") return { message: Object.fromEntries(["success", "error", "info"].map(kind => [kind, value => notices.push({ kind, value })])) };
    if (id.startsWith("../shadcn/")) return new Proxy({}, { get: (_, key) => String(key) });
    if (id === "@tauri-apps/plugin-opener") return { revealItemInDir: async () => {} };
    return native(id);
  };
  loaded._compile(compiled.outputText, filename);
  function render() { cursor = 0; tree = loaded.exports.RuntimeResourceSettings(); first = false; }
  function nodes(root = tree) {
    const result = [];
    function visit(node) {
      if (Array.isArray(node)) return node.forEach(visit);
      if (!node?.props) return;
      result.push(node); visit(node.props.children);
    }
    visit(root); return result;
  }
  function text(root) {
    if (Array.isArray(root)) return root.map(text).join("");
    if (root?.props) return text(root.props.children);
    return typeof root === "string" || typeof root === "number" ? String(root) : "";
  }
  function card(id) { return nodes().find(node => node.type === "Item" && node.key === id); }
  function button(label, root) {
    const match = nodes(root).find(node => node.type === "Button" && text(node) === label);
    assert.ok(match, `button ${label}`); return match.props;
  }
  render(); effects.forEach(effect => effect()); await settle(); render();
  return { api, notices, listeners, render, button,
    text: () => text(tree),
    setResources(value) { resources = value; },
    cardText(id) { return text(card(id)); },
    install(id = "java") { return nodes(card(id)).find(node => node.type === "Button" && ["下载", "重试"].includes(text(node))).props.onClick(); },
    async uninstall(id = "java") {
      nodes(card(id)).find(node => node.type === "DropdownMenuItem").props.onSelect(); render();
      button("卸载").onClick(); await settle(); render();
    },
    async refresh() { button("刷新").onClick(); await settle(); render(); },
  };
}

test("speech catalog labels follow the UI language and preserve other products", async () => {
  const speech = { ...resource(), id: "speech-sherpa-onnx", capability: "speech-engine", name: "Sherpa-ONNX 本地语音引擎" };
  const ui = await mount({ runtimeSnapshot: async () => [speech, resource()] }, "ka");
  assert.ok(ui.text().includes(require("../src/locales/ka.json").settings.resources.names[speech.id]));
  assert.ok(ui.text().includes("Eclipse Temurin JDK"));
  assert.ok(!ui.text().includes(speech.name));
});

test("filters count each family once, but disk usage includes every managed version", async () => {
  const managed = { ...resource(), installed: true, managed_installed: true, install_source: "active" };
  const ui = await mount({
    runtimeSnapshot: async () => [
      { ...resource(), id: "jdk-25", version: "25", is_default: true },
      { ...managed, id: "jdk-21", version: "21", actual_size_bytes: 2048 },
      { ...managed, id: "jdk-17", version: "17", actual_size_bytes: null },
      { ...managed, id: "jdk-11", version: "11", actual_size_bytes: 0 },
      { ...resource("node"), installed: true, install_source: "system", actual_size_bytes: 8192 },
    ],
  });
  assert.match(ui.text(), /全部2已安装1未安装1下载中0/);
  assert.match(ui.text(), /3\.0 KB/);
  assert.match(ui.cardText("java"), /下载版本 25/);
  ui.button("已安装1").onClick(); ui.render();
  assert.match(ui.cardText("java"), /托管 21/);
  assert.equal(ui.cardText("node"), "");
  ui.button("未安装1").onClick(); ui.render();
  assert.equal(ui.cardText("java"), "");
  assert.match(ui.cardText("node"), /系统可用/);
  ui.button("全部2").onClick(); ui.render();
  assert.match(ui.cardText("java"), /下载版本 25/);
});

test("a persisted list restores actions without requesting the catalog or a scan", async () => {
  let scans = 0, catalogs = 0;
  const ui = await mount({
    runtimeSnapshot: async () => [resource(), { ...resource("node"), installed: true, install_source: "active" }],
    runtimeCatalog: async () => { catalogs++; return []; },
    runtimeList: async force => { scans++; assert.equal(force, true); return [resource()]; },
  });
  assert.match(ui.cardText("java"), /下载/);
  assert.match(ui.cardText("node"), /托管已安装/);
  assert.equal(scans + catalogs, 0);
  await ui.refresh();
  assert.equal(scans, 1);
});

test("returning to resources reuses memory and failed refresh keeps actions", async () => {
  let reads = 0;
  const ui = await mount({
    peekRuntimeList: () => [resource()],
    runtimeSnapshot: async () => { reads++; return null; },
    runtimeList: async () => { reads++; throw Error("synthetic failure"); },
  });
  assert.equal(reads, 0);
  assert.match(ui.cardText("java"), /下载/);
  await ui.refresh();
  assert.equal(reads, 1);
  assert.match(ui.cardText("java"), /下载/);
  assert.doesNotMatch(ui.cardText("java"), /状态待确认|检测中/);
});

test("snapshot transport failure falls back to a regular read", async () => {
  const ui = await mount({ runtimeSnapshot: async () => { throw Error("snapshot unavailable"); } });
  assert.match(ui.cardText("java"), /下载/);
  assert.equal(ui.notices.length, 0);
});

test("catalog is searchable before probes settle and failed probes leave pending rows", async () => {
  const scan = deferred();
  const ui = await mount({ runtimeList: () => scan.promise });
  assert.match(ui.cardText("java"), /Eclipse Temurin JDK.*检测中/);
  assert.doesNotMatch(ui.cardText("java"), /下载|卸载/);
  scan.reject("synthetic scan failure");
  await settle(); ui.render();
  assert.match(ui.cardText("java"), /状态待确认/);
  ui.api.runtimeList = async () => [resource()];
  await ui.refresh();
  assert.match(ui.cardText("java"), /下载/);
});

test("a failed install reconciled as installed must not reappear as failure after uninstall", async () => {
  const ui = await mount({ runtimeInstall: async () => { throw "synthetic failed install"; } });
  await ui.install(); ui.render();
  assert.match(ui.cardText("java"), /安装失败.*重试/);
  ui.setResources([{ ...resource(), installed: true, install_source: "active" }, resource("node")]);
  await ui.refresh();
  await ui.uninstall();
  assert.ok(ui.notices.some(item => item.kind === "success" && item.value.endsWith("已卸载")));
  assert.doesNotMatch(ui.cardText("java"), /安装失败|重试/);
  assert.match(ui.cardText("java"), /下载/);
});

test("resolved install without a usable resource cannot emit an installed success", async () => {
  const ui = await mount({ runtimeInstall: async () => resource() });
  await ui.install(); ui.render();
  assert.equal(ui.notices.filter(item => item.kind === "success").length, 0);
  assert.match(ui.cardText("java"), /安装失败.*重试/);
  assert.ok(ui.notices.some(item => item.kind === "error" && /安装后未检测到可用资源/.test(item.value)));
  assert.doesNotMatch(ui.cardText("node"), /安装失败/);
});

test("successful install clears retry state and refresh errors remain read errors", async () => {
  const ui = await mount({ runtimeInstall: async () => { throw "first attempt failed"; } });
  await ui.install(); ui.render();
  ui.api.runtimeInstall = async () => ({ ...resource(), installed: true });
  ui.api.runtimeList = async () => { throw "synthetic list unavailable"; };
  await ui.install(); await settle(); ui.render();
  assert.match(ui.cardText("java"), /已安装/);
  assert.equal(ui.notices.filter(item => item.kind === "success").length, 1);
  assert.equal(ui.notices.at(-1).value, "资源列表加载失败");
});

test("uninstall preserves the authoritative system fallback", async () => {
  const ui = await mount();
  ui.setResources([{ ...resource(), installed: true, install_source: "active" }]);
  await ui.refresh();
  ui.api.runtimeUninstall = async () => true;
  ui.setResources([{ ...resource(), installed: true, install_source: "system" }]);
  await ui.uninstall();
  assert.match(ui.cardText("java"), /已安装/);
});

test("a failed post-uninstall refresh does not report the successful uninstall as failed", async () => {
  const ui = await mount();
  ui.setResources([{ ...resource(), installed: true, install_source: "active" }]);
  await ui.refresh();
  ui.api.runtimeList = async () => { throw "synthetic read failure"; };
  await ui.uninstall();
  assert.ok(ui.notices.some(item => item.kind === "success" && /已卸载/.test(item.value)));
  assert.equal(ui.notices.at(-1).value, "资源列表加载失败");
  assert.equal(ui.notices.filter(item => /卸载失败/.test(item.value)).length, 0);
  assert.doesNotMatch(ui.cardText("java"), /托管已安装|定位文件/);
});

test("an install response for another resource is rejected without altering either card", async () => {
  const ui = await mount({ runtimeInstall: async () => ({ ...resource("node"), installed: true }) });
  await ui.install(); ui.render();
  assert.match(ui.cardText("java"), /安装失败/);
  assert.doesNotMatch(ui.cardText("node"), /已安装|安装失败/);
  assert.equal(ui.notices.filter(item => item.kind === "success").length, 0);
});

test("a list read started before installation cannot overwrite its completed result", async () => {
  const ui = await mount();
  const oldRead = deferred();
  ui.api.runtimeList = () => oldRead.promise;
  ui.button("刷新").onClick();
  ui.api.runtimeList = async () => [{ ...resource(), installed: true }, resource("node")];
  await ui.install(); ui.render();
  oldRead.resolve([resource(), resource("node")]); await settle(); ui.render();
  assert.match(ui.cardText("java"), /已安装/);
});

test("late progress from a completed transfer cannot update its replacement", async () => {
  const first = deferred(), second = deferred();
  const ui = await mount({ runtimeInstall: () => first.promise });
  const firstTask = ui.install(); await settle();
  first.reject("synthetic first attempt failed"); await firstTask; ui.render();
  ui.api.runtimeInstall = () => second.promise;
  const secondTask = ui.install(); await settle(); ui.render();
  ui.listeners[0].callback({ id: "java", downloaded: 90, total: 100, phase: "downloading" }); ui.render();
  assert.doesNotMatch(ui.cardText("java"), /90%/);
  second.reject("download cancelled"); await secondTask;
});

test("cancellation uses an informational result for string and Error rejections", async () => {
  for (const reason of ["download cancelled", new Error("download cancelled")]) {
    const ui = await mount({ runtimeInstall: async () => { throw reason; } });
    await ui.install(); ui.render();
    assert.equal(ui.notices.at(-1).kind, "info");
    assert.doesNotMatch(ui.cardText("java"), /安装失败|重试/);
  }
});
