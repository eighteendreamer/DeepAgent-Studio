const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const Module = require("node:module");
const test = require("node:test");
const ts = require("typescript");

const filename = path.resolve(__dirname, "../src/components/settings/MCPSettings.tsx");
function load(file, mocks = {}) {
  const compiled = ts.transpileModule(fs.readFileSync(file, "utf8"), {
    compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX },
  });
  const loaded = new Module(file, module);
  loaded.filename = file;
  loaded.paths = Module._nodeModulePaths(path.dirname(file));
  const nativeRequire = loaded.require.bind(loaded);
  loaded.require = specifier => {
    if (specifier in mocks) return mocks[specifier];
    if (specifier === "./mcpConfigImport") return importer;
    return nativeRequire(specifier);
  };
  loaded._compile(compiled.outputText, file);
  return loaded.exports;
}
const importer = load(path.join(path.dirname(filename), "mcpConfigImport.ts"));
const parse = importer.parseMcpConfigImport;
const mysql = {
  type: "stdio", command: "cmd.exe", args: ["/d", "/c", "npx", "-y", "mysql-server", ""],
  env: { MYSQL_HOST: "127.0.0.1", MYSQL_PASS: "synthetic-password", ALLOW_INSERT_OPERATION: "false" },
  cwd: "C:\\synthetic folder", response_limit_bytes: 4096,
};

test("pasted MySQL configuration retains arguments, credentials, cwd and budget without execution", () => {
  const [server] = parse(JSON.stringify({ mcpServers: { mysql } }));
  assert.equal(server.name, "mysql");
  assert.equal(server.transport, "stdio");
  for (const key of ["command", "args", "env", "cwd", "response_limit_bytes"]) assert.deepEqual(server[key], mysql[key]);
  assert.equal(server.source, "user");
  assert.equal(server.read_only, false);
});

test("named maps, single connections, HTTP headers, SSE and disabled entries project to user DTOs", () => {
  const [server] = parse(JSON.stringify({ remote: { url: "https://example.invalid/mcp", headers: { Authorization: "Bearer synthetic" }, enabled: false } }));
  assert.equal(server.transport, "http");
  assert.equal(server.enabled, false);
  assert.deepEqual(server.headers, { Authorization: "Bearer synthetic" });
  assert.equal(parse('{"type":"sse","url":"https://example.invalid/mcp"}', "current-name")[0].name, "current-name");
  assert.equal(parse('{"name":"one","command":"node"}')[0].name, "one");
  assert.deepEqual(parse(JSON.stringify({ mcpServers: { mysql, remote: { url: "https://example.invalid" } } })).map(s => s.name), ["mysql", "remote"]);
});

test("form-to-JSON projection roundtrips editable fields without leaking plugin ownership metadata", () => {
  for (const server of [parse(JSON.stringify({mcpServers:{mysql}}))[0],parse(JSON.stringify({name:"web",type:"sse",url:"https://example.invalid/mcp",headers:{Authorization:"synthetic"},env:{KEY:"value"},enabled:false}))[0]]) {
    const text=importer.serializeMcpConfigDraft({...server,source:"plugin",source_path:"private-plugin-path",read_only:true});
    const [restored]=parse(text);
    for(const key of ["name","transport","enabled","args","env","headers","cwd","response_limit_bytes"]) assert.deepEqual(restored[key],server[key]);
    assert.equal(text.includes("private-plugin-path"),false);
    assert.equal(restored.source,"user");
  }
});

test("invalid paste rejects unsupported or lossy configurations without quoting input secrets", () => {
  const invalid = [
    '{"secret":"DO_NOT_ECHO",', "null", "[]", "{}", '{"mcpServers":[]}',
    '{"mcpServers":{}}', '{"mcpServers":{},"command":"node"}',
    '{"one":{"command":"node"}," one ":{"command":"node"}}',
    ...[
      { command: "node", args: [42] }, { command: "node", env: { PASSWORD: 123 } },
      { url: "https://example.invalid", headers: [] }, { command: "node", enabled: "false" },
      { type: "ws", url: "wss://example.invalid" }, { type: "stdio", url: "https://example.invalid" },
      { type: "http", transport: "stdio", command: "node" }, { command: "node", cwd: 42 },
      { command: "node", response_limit_bytes: 0 }, { command: "node", response_limit_bytes: 67108865 },
      { command: "node", response_limit_bytes: 1.5 }, { command: "node", source: "plugin" },
    ].map(value => JSON.stringify({ one: value })),
  ];
  for (const value of invalid) {
    assert.throws(() => parse(value), error => error instanceof importer.McpConfigImportError && !error.message.includes("DO_NOT_ECHO"));
  }
  assert.deepEqual(parse('{"command":"node","env":{"__proto__":"safe"}}')[0].env, JSON.parse('{"__proto__":"safe"}'));
});

async function mount(options = {}) {
  const cells = [], effects = [], saves = [], probes = [], notices = [];
  let cursor = 0, first = true, tree;
  const api = {
    listMcpServers: async () => [], mcpConnectionStatus: async () => [],
      mcpStatusCheckedSubscribe: async () => () => {}, ...options.api,
    saveMcpServer: async value => { saves.push(value); },
    testMcpServer: async value => { probes.push(value); return options.testMcpServer ? options.testMcpServer(value) : { name: value.name, status: "connected", tools: [] }; },
  };
  const { MCPSettings } = load(filename, {
    react: {
      useState(initial) { const index = cursor++; if (!(index in cells)) cells[index] = typeof initial === "function" ? initial() : initial; return [cells[index], value => { cells[index] = typeof value === "function" ? value(cells[index]) : value; }]; },
      useRef(initial) { const index = cursor++; if (!(index in cells)) cells[index] = { current: initial }; return cells[index]; },
      useEffect(effect) { if (first) effects.push(effect); },
    },
    "react-i18next": { useTranslation: () => ({ t: (key, values) => values ? `${key}:${values.count}` : key }) },
    "../ui/ToggleSwitch": { ToggleSwitch: "ToggleSwitch" },
    "../ui/HoverInfo": { HoverInfo: "HoverInfo" },
    "../message": { message: { success: (...args) => notices.push(["success", ...args]), error: (...args) => notices.push(["error", ...args]) } },
    "../shadcn/button": { Button: "Button" },
    "./SegmentedControl": { SegmentedControl: "SegmentedControl" },
    "./NumberedTextarea": { NumberedTextarea: "Textarea" },
    "../shadcn/input": { Input: "Input" },
    "../shadcn/arc/tabs": { Tabs: "Tabs", TabsList: "TabsList", TabsTrigger: "TabsTrigger", TabsContent: "TabsContent" },
    "../../api": api,
  });
  function render() { cursor = 0; tree = MCPSettings(); first = false; }
  function nodes() { const all = []; function visit(node) { if (Array.isArray(node)) return node.forEach(visit); if (!node?.props) return; all.push(node); visit(node.props.children); } visit(tree); return all; }
  const button = label => {
    const node = nodes().find(n => ["button", "Button"].includes(n.type) && (n.props.children === label || (Array.isArray(n.props.children) && n.props.children.includes(label))));
    assert.ok(node, label); return node.props;
  };
  render(); effects.forEach(effect => effect()); await new Promise(resolve => setImmediate(resolve)); render();
  if (options.openAdd !== false) { button("settings.mcp.addServer").onClick(); render(); }
  return {
    saves, probes, notices, render, button, nodes,
    tab(mode) { nodes().find(n => n.type === "Tabs").props.onValueChange(mode); render(); },
    paste(text) { this.tab("json"); this.change(text); },
    change(text) { nodes().find(n => n.props.id === "mcp-import-json").props.onChange({ target: { value: text } }); render(); },
  };
}

test("JSON tab automatically fills the shared draft and directly tests and saves without an apply step", async () => {
  const ui = await mount();
  ui.paste(JSON.stringify({ mcpServers: { mysql } }));
  assert.ok(!ui.nodes().some(n => n.props.children === "settings.mcp.applyJson"));
  assert.equal(ui.saves.length, 0); assert.equal(ui.probes.length, 0);
  assert.equal(ui.button("settings.mcp.save").disabled, false);
  assert.equal(ui.nodes().find(n => n.props.placeholder === "MCP server name").props.value, "mysql");
  await ui.button("settings.mcp.testConnection").onClick(); ui.render();
  await ui.button("settings.mcp.save").onClick(); ui.render();
  assert.deepEqual(ui.probes[0], ui.saves[0]);
  assert.deepEqual(ui.saves[0].args, mysql.args);
  assert.deepEqual(ui.saves[0].env, mysql.env);
  assert.equal(ui.saves[0].cwd, mysql.cwd); assert.equal(ui.saves[0].response_limit_bytes, 4096);
});

test("multi-server paste requires selection, HTTP headers survive, and edited paste invalidates candidates", async () => {
  const ui = await mount();
  ui.paste(JSON.stringify({ mcpServers: { mysql, remote: { url: "https://example.invalid", headers: { Authorization: "synthetic" } } } }));
  assert.equal(ui.button("settings.mcp.save").disabled, true);
  assert.equal(ui.probes.length + ui.saves.length, 0);
  ui.change("{invalid");
  assert.equal(ui.nodes().filter(n => n.props.role === "alert").length, 1);
  assert.equal(ui.nodes().filter(n => n.props.children === "remote").length, 0);
  ui.change(JSON.stringify({ mcpServers: { mysql, remote: { url: "https://example.invalid", headers: { Authorization: "synthetic" } } } }));
  ui.button("remote").onClick(); ui.render();
  await ui.button("settings.mcp.save").onClick();
  assert.equal(ui.saves[0].name, "remote");
  assert.deepEqual(ui.saves[0].headers, { Authorization: "synthetic" });
});

test("invalid JSON blocks stale saves across tabs until an explicit form edit replaces it", async () => {
  const ui = await mount();
  ui.nodes().find(n => n.props.placeholder === "MCP server name").props.onChange({ target: { value: "keep-me" } }); ui.render();
  ui.paste('{"PASSWORD":"DO_NOT_ECHO",');
  assert.equal(ui.nodes().find(n => n.props.placeholder === "MCP server name").props.value, "keep-me");
  assert.equal(ui.nodes().find(n => n.props.role === "alert").props.children, "settings.mcp.importErrors.invalidJson");
  assert.equal(ui.button("settings.mcp.save").disabled, true);
  ui.tab("form");
  assert.equal(ui.button("settings.mcp.save").disabled, true);
  ui.nodes().find(n => n.props.placeholder === "MCP server name").props.onChange({ target: { value: "updated-name" } }); ui.render();
  ui.tab("json");
  assert.ok(!ui.nodes().find(n => n.props.id === "mcp-import-json").props.value.includes("DO_NOT_ECHO"));
});

test("settings reads saved status, updates on check completion and only actively probes on manual refresh", async () => {
  let onChecked, status = "preparing", listFailure = false;
  const checks = [];
  const ui = await mount({ openAdd: false, api: {
    listMcpServers: async () => { if (listFailure) throw new Error("offline"); return [{ ...mysql, name: "mysql", transport: "stdio", enabled: true }]; },
    mcpStatusCheckedSubscribe: async callback => { onChecked = callback; return () => {}; },
    mcpConnectionStatus: async active => { checks.push(active); if (listFailure) throw new Error("offline"); if (active) status = "failed"; return [{ name: "mysql", status, error: null, tools: [] }]; },
  }});
  assert.ok(checks.length > 0);
  assert.ok(checks.every(active => active === false), "opening settings cannot initiate a connection");
  status = "connected"; onChecked(); await new Promise(resolve => setImmediate(resolve)); ui.render();
  assert.ok(ui.nodes().some(node => node.props.status === "connected"));
  await ui.button("settings.mcp.refreshStatus").onClick();
  await new Promise(resolve => setImmediate(resolve)); ui.render();
  assert.equal(checks.filter(active => active === true).length, 1);
  assert.ok(ui.nodes().some(node => node.props.status === "failed"));
  listFailure = true;
  await ui.button("settings.mcp.refreshStatus").onClick();
  await new Promise(resolve => setImmediate(resolve)); ui.render();
  assert.ok(ui.nodes().some(node => node.props.children === "mysql"), "load failure retains the configured row");
  assert.ok(ui.nodes().some(node => node.props.status === "failed"), "load failure retains the latest result");
  assert.ok(ui.nodes().some(node => node.props.role === "alert"));
});

test("completed rows update while another manual health check is still pending", async () => {
  let onChecked, complete, status = "connected";
  const pending = new Promise(resolve => { complete = resolve; });
  const ui = await mount({ openAdd: false, api: {
    listMcpServers: async () => [{ ...mysql, name: "mysql", transport: "stdio", enabled: true }],
    mcpStatusCheckedSubscribe: async callback => { onChecked = callback; return () => {}; },
    mcpConnectionStatus: async active => {
      if (active) await pending;
      return [{ name: "mysql", status, error: null, tools: [] }];
    },
  }});
  ui.button("settings.mcp.refreshStatus").onClick();
  status = "failed";
  onChecked();
  await new Promise(resolve => setImmediate(resolve)); ui.render();
  assert.ok(ui.nodes().some(node => node.props.status === "failed"));
  assert.equal(ui.button("settings.mcp.refreshStatus").disabled, true);
  complete();
  await new Promise(resolve => setImmediate(resolve)); ui.render();
  assert.equal(ui.button("settings.mcp.refreshStatus").disabled, false);
});


test("MCP test success uses one concise message and never renders tool descriptions", async () => {
  const ui = await mount({ testMcpServer: async value => ({name:value.name,status:"connected",tools:Array.from({length:8},(_,i)=>({name:"fixture-tool-"+i,description:"LONG_PRIVATE_DESCRIPTION"}))}) });
  ui.paste(JSON.stringify({mcpServers:{mysql}}));
  await ui.button("settings.mcp.testConnection").onClick(); ui.render();
  assert.deepEqual(ui.notices,[["success","settings.mcp.testConnected:8"]]);
  assert.equal(ui.nodes().some(node=>node.type === "ul" || node.props.children === "LONG_PRIVATE_DESCRIPTION"),false);
});

test("MCP test errors use the message component and edited drafts suppress late notices", async () => {
  for (const thrown of [false,true]) {
    const ui=await mount({testMcpServer:async value=>{if(thrown) throw new Error("fixture failure");return {name:value.name,status:"failed",error:"fixture failure",tools:[]}}});
    ui.paste(JSON.stringify({mcpServers:{mysql}}));
    await ui.button("settings.mcp.testConnection").onClick(); ui.render();
    assert.equal(ui.notices.length,1); assert.equal(ui.notices[0][0],"error");assert.match(ui.notices[0][1],/fixture failure/);
  }
  let resolve;
  const ui=await mount({testMcpServer:()=>new Promise(done=>{resolve=done})});
  ui.paste(JSON.stringify({mcpServers:{mysql}}));
  const testing=ui.button("settings.mcp.testConnection").onClick();
  ui.change("{invalid");resolve({name:"mysql",status:"connected",tools:[]});await testing;ui.render();
  assert.deepEqual(ui.notices,[]);
});
