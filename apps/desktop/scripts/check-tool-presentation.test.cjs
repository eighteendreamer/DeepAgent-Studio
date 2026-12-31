const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");
const filename = path.resolve(__dirname, "../src/components/chat-timeline/toolPresentation.ts");
const moduleUnderTest = { exports: {} };
vm.runInNewContext(ts.transpileModule(fs.readFileSync(filename, "utf8"), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
}).outputText, { module: moduleUnderTest, exports: moduleUnderTest.exports, require: name => name === "../../i18n" ? require("./test-i18n.cjs") : require(name) });
const { presentTool } = moduleUnderTest.exports;
const tool = (fields) => ({ call_id: "one", name: "skill", args: "{}", status: "ok", ...fields });

test("collapsed tool headers never format results or scan command, directory and file bodies", () => {
  const output = { get stdout() { throw Error("stdout"); }, get content() { throw Error("content"); },
    get entries() { throw Error("entries"); }, get body() { throw Error("body"); } };
  for (const name of ["bash", "read_file", "list_dir", "skill", "custom"]) {
    const header = presentTool(tool({ name, args: '{"command":"pwd","path":"src","name":"demo"}', output }), false);
    assert.equal(header.raw, "");
    assert.equal(header.target, name === "bash" ? "pwd" : name === "skill" ? "demo" : "src");
  }
});

test("remote environment tools retain their names and structured requests even in old command categories", () => {
  const check = presentTool(tool({ name: "remote_require", toolKind: "command_execution",
    args: JSON.stringify({ commands: ["antiword", "libreoffice"] }),
    output: { missing_commands: ["antiword"], install_commands: ["apt-get install -y antiword"] } }));
  assert.equal(check.label, "remote_require");
  assert.equal(check.kind, "remote");
  assert.match(check.target, /antiword.*libreoffice/);
  assert.match(check.description, /远程.*SSH/);
  assert.equal(check.command, undefined, "suggested installs are not executed shell commands");
  for (const name of ["remote_install", "remote_probe"]) {
    const result = presentTool(tool({ name, toolKind: "command_execution", args: '{"packages":["antiword"]}',
      status: "error", output: { error: "SSH install: Unable to locate package antiword" } }));
    assert.equal(result.label, name);
    assert.equal(result.command, undefined);
    assert.match(result.raw, /Unable to locate package/);
  }
});

test("a command category without a command retains generic details instead of an empty terminal", () => {
  const result = presentTool(tool({ name: "custom_exec", toolKind: "command_execution", args: '{"task":"check"}', output: { checked: true } }));
  assert.equal(result.command, undefined);
  assert.equal(result.label, "custom_exec");
  assert.match(result.raw, /checked/);
});

test("terminal cards hide ANSI protocol in persisted output and preserve multilingual text", () => {
  const raw = "\x1b[7msu - postgres\x1b[27m\x1b[A\x1b[C\x1b[?2004l\r\n\x1b]0;private-title\x07服务已停止🙂\r\n";
  const result = presentTool(tool({ name: "bash", args: JSON.stringify({ command: "down" }), output: { stdout: raw } }));
  assert.equal(result.command.stdout, "su - postgres\n服务已停止🙂\n");
  assert.equal(raw.includes("\x1b"), true);
});

test("a successful patch renders its committed change receipt", () => {
  const result = presentTool(tool({ name: "apply_patch", toolKind: "file_change",
    args: JSON.stringify({ path: "a.ts", patch: "unified diff is not display evidence" }),
    meta: { client_metadata: { file_change: { version: 1, before: "old\n", after: "new\n", start_line: 8 } } } }));
  assert.equal(result.kind, "change");
  assert.equal(result.label, "修改文件");
  assert.equal(result.changes[0].before, "old\n");
  assert.equal(result.changes[0].after, "new\n");
  assert.equal(result.changes[0].startLine, 8);
  const byKind = presentTool(tool({ name: "future_file_mutator", toolKind: "file_change",
    meta: { client_metadata: { file_change: { version: 1, before: "before", after: "after" } } } }));
  assert.equal(byKind.kind, "change");
  assert.equal(byKind.changes[0].after, "after");
});

test("the reported skill result produces a name, never a JSON or instruction title", () => {
  const result = presentTool(tool({ output: { id: "using-superpowers", name: "using-superpowers", body: "<SUBAGENT-STOP>private instructions</SUBAGENT-STOP>" }, detail: '{"body":"private instructions"}' }));
  assert.equal(result.kind, "skill");
  assert.equal(result.target, "using-superpowers");
  assert.equal(result.description.includes("private instructions"), false);
  assert.match(result.skillBody, /private instructions/);
  assert.match(result.raw, /private instructions/);
});

test("read_file preserves its actual offset and strips only real line prefixes", () => {
  const result = presentTool(tool({ name: "read_file", args: '{"path":"src/main.ts","offset":118}', output: { path: "src/main.ts", content: "   118\tconst a = 1;\n   119\t\treturn a;", offset: 118, returned_lines: 2, truncated: true, next_offset: 120 } }));
  assert.equal(result.read.startLine, 118);
  assert.equal(result.read.text, "const a = 1;\n\treturn a;");
  assert.equal(result.read.truncated, true);
  assert.match(result.description, /118–119/);
  const cached = presentTool(tool({ name: "read_file", output: { content: "FILE_UNCHANGED", unchanged_stub: true } }));
  assert.equal(cached.read, undefined);
  assert.match(cached.description, /未变化/);
});

test("stringified command results preserve stderr and nonzero exit codes", () => {
  const result = presentTool(tool({ name: "bash", status: "error", args: '{"command":"pnpm build"}', output: JSON.stringify({ exit_code: 2, stdout: "building", stderr: "type error", shell: "powershell" }) }));
  assert.equal(result.command.command, "pnpm build");
  assert.equal(result.command.exitCode, 2);
  assert.equal(result.command.stderr, "type error");
});

test("run_process renders only the final process result instead of its request envelope", () => {
  const result = presentTool(tool({ name: "run_process", toolKind: "command_execution",
    args: JSON.stringify({ program: "npm", args: ["install", "-g", "@google/gemini-cli"], cwd: "M:\\Code\\test" }),
    output: { program: "npm", args: ["install", "-g", "@google/gemini-cli"], cwd: "M:\\Code\\test", environment: { CI: "1" }, exit_code: 0, stdout: "11.19.1\\n", stderr: "", missing_outputs: [], cancelled: false, timed_out: false } }));
  assert.equal(result.kind, "command");
  assert.equal(result.finalOnly, true);
  assert.equal(result.command.command, "npm install -g @google/gemini-cli");
  assert.equal(result.command.stdout, "11.19.1\\n");
});

test("successful mutation metadata owns the diff, never a live workspace Git diff", () => {
  const result = presentTool(tool({ name: "edit_file", args: '{"old":"wrong","new":"wrong"}', meta: { client_metadata: { file_change: { version: 1, before: "before\n", after: "after\n", start_line: 42 } } } }));
  assert.equal(result.changes[0].before, "before\n");
  assert.equal(result.changes[0].startLine, 42);
  assert.equal(result.changes[0].scope, "本次修改");
  const old = presentTool(tool({ name: "edit_file", args: '{"path":"a.ts","old":"a","new":"b"}' }));
  assert.equal(old.changes[0].scope, "替换片段");
  assert.equal(old.changes[0].startLine, undefined);
  const failed = presentTool(tool({ name: "edit_file", status: "error", args: '{"old":"a","new":"b"}', output: { error: "stale read" } }));
  assert.equal(failed.changes.length, 0);
});

test("directory reads and unknown or failed tools retain usable details", () => {
  const directory = presentTool(tool({ name: "list_dir", toolKind: "file_read", output: { path: "src", entries: [{ name: "a.ts" }] } }));
  assert.equal(directory.read, undefined);
  assert.equal(directory.entries[0].name, "a.ts");
  assert.match(directory.raw, /a.ts/);
  const fallback = presentTool(tool({ name: "custom_tool", detail: '{"error":"denied"}' }));
  assert.equal(fallback.target.includes("{"), false);
  assert.match(fallback.raw, /denied/);
});

// Exercise the production section and tool callbacks together: the reported
// regression only appears when a tool is wrapped by its containing section.
function timelineFixture(tools) {
  const state = new Map();
  const cache = new Map();
  const slots = ["CodeBlock", "CodeBlockContent", "CodeBlockHeader", "CodeBlockTitle",
    "CodeBlockActions", "CodeBlockCopyButton"];
  const dependencies = {
    react: { useMemo: fn => fn(), memo: fn => fn },
    "./processViewMode": { useProcessViewMode: () => "standard" },
    "@tauri-apps/api/core": { convertFileSrc: value => `asset:${value}` },
    "react-i18next": { useTranslation: () => ({ t: (key, options) =>
      key.endsWith(".viewedImages") ? `Viewed ${options.count} image` : key.endsWith(".captureScreenshot") ? "Capture screenshot" : require("./test-i18n.cjs").t(key, options),
    }) },
    "../ImagePreviewTrigger": { ImagePreviewTrigger: "image-preview" },
    "lucide-react": new Proxy({}, { get: (_, key) => `icon-${key}` }),
    "../shadcn/button": { Button: "button" },
    "../ui/HoverInfo": { HoverInfo: ({ children }) => children },
    "../shadcn/code-block": Object.fromEntries(slots.map(slot => [slot, slot])),
    "../MarkdownText": { MarkdownText: ({ text }) => text },
    "./CollapseBlurPanel": { CollapseBlurPanel: ({ open, children }) => open ? children : null,
      CollapseChevron: "chevron" },
    "./ProcessDisclosureContext": { useProcessDetail: (id, defaultOpen = false) => [
      state.get(id) ?? defaultOpen, () => state.set(id, !(state.get(id) ?? defaultOpen)),
    ] },
    "./DagExecutionRow": { DagExecutionRow: "dag" },
    "./FileChangeBlock": { FileChangeBlock: ({ change }) => change.before + change.after },
    "./toolPresentation": { presentTool },
    "./format": { formatMs: value => `${value}ms` },
  };
  function load(name) {
    if (dependencies[name]) return dependencies[name];
    if (name !== "./ProcessToolRow" && name !== "./ProcessSectionRow") return require(name);
    if (cache.has(name)) return cache.get(name);
    const module = { exports: {} };
    const filename = path.resolve(__dirname, "../src/components/chat-timeline", name + ".tsx");
    vm.runInNewContext(ts.transpileModule(fs.readFileSync(filename, "utf8"), {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
    }).outputText, { module, exports: module.exports, require: load });
    cache.set(name, module.exports);
    return module.exports;
  }
  function render(node) {
    if (Array.isArray(node)) return node.map(render);
    if (!node || typeof node !== "object") return node;
    if (typeof node.type === "function") return render(node.type(node.props));
    return { ...node, props: { ...node.props, children: render(node.props.children) } };
  }
  const { ProcessSectionRow } = load("./ProcessSectionRow");
  return () => render(ProcessSectionRow({ processing: false, section: {
    id: "execution-one", kind: "execution",
    blocks: tools.map(tool => ({ kind: "tool", id: tool.call_id, tool })),
  } }));
}
function nodes(tree) {
  if (Array.isArray(tree)) return tree.flatMap(nodes);
  if (!tree || typeof tree !== "object") return [];
  return [tree, ...nodes(tree.props.children)];
}
function text(tree) {
  if (Array.isArray(tree)) return tree.map(text).join("");
  if (tree == null || typeof tree === "boolean") return "";
  if (typeof tree !== "object") return String(tree);
  return text(tree.props.children);
}

test("remote rows expose the real tool, arguments and failure without a fabricated shell prompt", () => {
  for (const fields of [
    { name: "remote_require", args: '{"commands":["antiword","libreoffice"]}', output: { missing_commands: ["antiword"] } },
    { name: "remote_install", status: "error", args: '{"packages":["antiword"]}', output: { error: "Unable to locate package antiword" } },
    { name: "remote_probe", args: "{}", output: { os: "Linux", package_managers: ["apt"] } },
  ]) {
    const draw = timelineFixture([tool({ toolKind: "command_execution", ...fields })]);
    assert.match(text(draw()), new RegExp(fields.name));
    nodes(draw()).find(node => node.type === "button").props.onClick();
    const shown = text(draw());
    assert.match(shown, /请求参数/);
    assert.match(shown, /返回结果/);
    assert.doesNotMatch(shown, /\$ /);
    if (fields.status === "error") assert.match(shown, /Unable to locate package antiword/);
  }
  const shell = timelineFixture([tool({ name: "bash", args: '{"command":"pwd"}', output: { stdout: "/tmp" } })]);
  assert.match(text(shell()), /bash/);
  nodes(shell()).find(node => node.type === "button").props.onClick();
  assert.match(text(shell()), /pwd.*\/tmp/);
  assert.doesNotMatch(text(shell()), /\$ /);
});

test("a screenshot step opens one preview for the stored image", () => {
  const draw = timelineFixture([tool({ name: "screen_capture", output: { window_title: "Test window" },
    images: [{ kind: "image", id: "screen_1", path: "fixture/capture.png" }],
  })]);
  const step = nodes(draw()).find(node => node.type === "button");
  assert.match(text(step), /Viewed 1 image.*Test window/);
  assert.equal(nodes(draw()).filter(node => node.type === "image-preview").length, 0);
  step.props.onClick();
  const previews = nodes(draw()).filter(node => node.type === "image-preview");
  assert.equal(previews.length, 1);
  assert.equal(previews[0].props.src, "asset:fixture/capture.png");
});

test("one click on a singleton skill, file, directory or command reveals its content", () => {
  for (const [fields, expected] of [
    [{ output: { name: "example-skill", body: "Skill instructions" } }, "Skill instructions"],
    [{ name: "read_file", output: { path: "src/a.ts", offset: 118, content: "   118\tconst a = 1;" } }, "const a = 1;"],
    [{ name: "list_dir", output: { path: "src", entries: [{ name: "nested", dir: true }, { name: "a.ts" }] } }, "nested/\na.ts"],
    [{ name: "bash", args: '{"command":"build"}', output: { stdout: "build passed", exit_code: 0 } }, "build passed"],
    [{ name: "edit_file", args: '{"old":"old value","new":"new value"}' }, "old valuenew value"],
  ]) {
    const draw = timelineFixture([tool(fields)]);
    let tree = draw();
    assert.equal(nodes(tree).filter(node => node.type === "button").length, 1);
    assert.equal(text(tree).includes(expected), false);
    nodes(tree).find(node => node.type === "button").props.onClick();
    tree = draw();
    assert.ok(text(tree).includes(expected));
    assert.doesNotMatch(text(tree), /查看详情|原始结果|退出码|操作失败|已加载/);
    nodes(tree).find(node => node.type === "button").props.onClick();
    assert.equal(text(draw()).includes(expected), false);
  }
});

test("file line ranges stay in the only clickable title and errors retain stderr", () => {
  const draw = timelineFixture([tool({ name: "read_file", output: { path: "a.ts", offset: 118, content: "   118\tfirst\n   119\tsecond" } })]);
  let tree = draw();
  assert.match(text(nodes(tree).find(node => node.type === "button")), /读取文件.*118–119/);
  nodes(tree).find(node => node.type === "button").props.onClick();
  tree = draw();
  assert.equal(text(tree).match(/118–119/g).length, 1);
  const failure = timelineFixture([tool({ name: "bash", status: "error", args: '{"command":"build"}', output: { stderr: "actual error", exit_code: 2 } })]);
  nodes(failure()).find(node => node.type === "button").props.onClick();
  assert.match(text(failure()), /失败.*actual error/);
  assert.doesNotMatch(text(failure()), /退出码|操作失败/);
});

test("grouped tools retain their container and each row opens its own details once", () => {
  const draw = timelineFixture([
    tool({ call_id: "skill", output: { name: "one", body: "skill body" } }),
    tool({ call_id: "dir", name: "list_dir", output: { entries: [{ name: "a.ts" }] } }),
  ]);
  nodes(draw()).find(node => node.type === "button").props.onClick();
  const skill = nodes(draw()).find(node => node.type === "button" && text(node).includes("使用技能"));
  skill.props.onClick();
  assert.match(text(draw()), /skill body/);
  const directory = nodes(draw()).find(node => node.type === "button" && text(node).includes("查看目录"));
  directory.props.onClick();
  assert.match(text(draw()), /a\.ts/);
  assert.doesNotMatch(text(draw()), /查看详情|原始结果/);
});
