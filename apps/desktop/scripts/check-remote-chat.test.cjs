const assert = require('node:assert/strict');
const test = require('node:test');
const fs = require('node:fs');
const path = require('node:path');
const Module = require('node:module');
const ts = require('typescript');
const settle = () => new Promise(setImmediate);

async function mount({ startError, prepareError } = {}) {
  const cells = [], effects = [], calls = [], listeners = new Map();
  let cursor = 0, first = true, tree;
  let returns = 0;
  const binding = { version: 2, session: { sessionId: 'ssh:connection:visible', runId: 'ui-owner', backend: 'ssh', connectionGeneration: 3 }, lease: { leaseId: 'transient', holder: 'runtime' }, bracketedPaste: true, context: 'visible output' };
  const terminal = { prepareForAi: async () => { if (prepareError) throw prepareError; return binding; }, returnControl: async () => { returns++; } };
  const useState = initial => {
    const index = cursor++;
    if (!(index in cells)) cells[index] = typeof initial === 'function' ? initial() : initial;
    return [cells[index], value => { cells[index] = typeof value === 'function' ? value(cells[index]) : value; }];
  };
  const filename = path.resolve(__dirname, '../src/components/remote/RemoteChatPanel.tsx');
  const loaded = new Module(filename, module);
  loaded.filename = filename; loaded.paths = Module._nodeModulePaths(path.dirname(filename));
  const native = loaded.require.bind(loaded);
  loaded.require = id => {
    if (id === 'react') return { useState, useRef: initial => useState(() => ({ current: initial }))[0], useEffect: fn => { if (first) effects.push(fn); } };
    if (id === 'react-i18next') return {
      useTranslation: () => ({
        t: key => ({
          'remoteChat.title': '远程 AI 助手',
          'remoteChat.collapse': '收起远程助手',
          'remoteChat.history': '远程对话记录',
          'remoteChat.empty': '暂无远程对话',
          'remoteChat.placeholder': '向远程 AI 助手提问…',
          'remoteChat.waiting': '等待远程响应…',
          'remoteChat.openTerminalFirst': '请先打开远程终端',
          'remoteChat.stopped': '远程任务已停止',
          'remoteChat.runFailed': '远程任务失败',
          'remoteChat.timeout': '远程任务超时',
          'remoteChat.viewAttachment': '请查看附件',
          'remoteChat.noResponse': '远程助手没有返回内容',
        }[key] ?? key),
      }),
    };
    if (id === '../../api') return {
      startChatV2: async (...args) => { calls.push(args); if (startError) throw startError; return { run_id: args[1].runId, session_id: 'remote-session' }; },
      sshPtyWrite: async () => { throw new Error('rendering tool events must never execute shell commands'); },
    };
    if (id === '@tauri-apps/api/event') return { listen: async (name, fn) => { listeners.set(name, fn); return () => listeners.delete(name); } };
    if (id === '../MarkdownText') return { MarkdownText: 'MarkdownText' };
    if (id === '../Composer') return { Composer: 'Composer' };
    if (id === '../ImagePreviewTrigger') return { ImagePreviewTrigger: 'ImagePreviewTrigger' };
    if (id === '../chat-timeline/ProcessToolRow') return { ProcessToolRow: 'ProcessToolRow' };
    if (id === '../chat-timeline/ProcessDisclosureContext') return { ProcessStoreContext: { Provider: 'Provider' } };
    if (id === '../chat-timeline/processDisclosure') return { ProcessDisclosureStore: class {} };
    if (id === './remoteTranscript') {
      const file = path.resolve(__dirname, '../src/components/remote/remoteTranscript.ts');
      const child = new Module(file, loaded); child.filename = file; child.paths = loaded.paths;
      child.require = specifier => {
        if (specifier.includes('orderedToolParts')) {
          const source = fs.readFileSync(path.resolve(__dirname, '../src/components/chat-timeline/orderedToolParts.ts'), 'utf8');
          const dependency = new Module(file, module);
          dependency._compile(ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText, file);
          return dependency.exports;
        }
        return native(specifier);
      };
      child._compile(ts.transpileModule(fs.readFileSync(file, 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText, file);
      return child.exports;
    }
    if (id.startsWith('../shadcn/')) return new Proxy({}, { get: (_, key) => String(key) });
    if (id === '../ui/HoverInfo') return { HoverInfo: 'HoverInfo' };
    return native(id);
  };
  loaded._compile(ts.transpileModule(fs.readFileSync(filename, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
  }).outputText, filename);
  function render() { cursor = 0; tree = loaded.exports.RemoteChatPanel({ connectionId: 'connection', connected: true, terminal, onClose() {} }); first = false; }
  function nodes() {
    const all = [];
    function visit(node) {
      if (Array.isArray(node)) return node.forEach(visit);
      if (!node?.props) return;
      all.push(node);
      if (typeof node.type === 'function' && node.type.name === 'MessageBubble') visit(node.type(node.props));
      else visit(node.props.children);
    }
    visit(tree); return all;
  }
  render(); effects.forEach(effect => effect());
  return { calls, render, nodes, binding, get returns() { return returns; },
    async send(attachments = [], text = 'inspect remotely') {
      nodes().find(node => node.type === 'Composer').props.onChange(text); render();
      nodes().find(node => node.type === 'Composer').props.onSubmit(attachments);
      await settle(); render();
    },
    event(payload, runId = calls[0][1].runId) { listeners.get('chat://event')({ payload: { run_id: runId, payload } }); render(); },
    async complete() { listeners.get('session://completed')({ payload: { run_id: calls[0][1].runId, status: 'completed' } }); await new Promise(resolve => setTimeout(resolve, 220)); render(); },
  };
}

test('the assistant is an in-flow panel with an accessible multiline composer', async () => {
  const ui = await mount();
  const nodes = ui.nodes();
  assert.ok(nodes.some(node => node.props['aria-label'] === '远程 AI 助手'));
  assert.ok(nodes.some(node => node.type === 'Composer' && node.props.controls === 'remote'));
  assert.ok(nodes.every(node => !/\bfixed\b|bg-black\/20/.test(node.props.className ?? '')));
});

test('remote turns carry persisted images to the model and retain a user preview, including image-only input', async () => {
  const ui = await mount();
  const image = { id: 'paste-image', kind: 'image', name: 'screenshot.png', mime: 'image/png', size: 42,
    status: 'ready', source: 'paste', originalPath: 'C:/fixture/screenshot.png', dataUrl: 'data:image/png;base64,fixture', sha256: 'fixture-hash' };
  await ui.send([image], '');
  assert.equal(ui.calls.length, 1);
  assert.deepEqual(ui.calls[0][1].attachments, [{ type: 'image', id: image.id, path: image.originalPath, media_type: image.mime, sha256: image.sha256 }]);
  assert.ok(ui.nodes().some(node => node.type === 'ImagePreviewTrigger' && node.props.src === image.dataUrl));
  await ui.complete();
});

test('streamed and settled replies share the full Markdown renderer and remote routing', async () => {
  const ui = await mount(); await ui.send();
  assert.equal(ui.calls[0][1].envMode, 'remote');
  assert.equal(ui.calls[0][1].connectionId, 'connection');
  assert.equal(ui.calls[0][1].remoteTerminal, ui.binding);
  const text = '# Report\n\n| CPU | RAM |\n| --- | --- |\n| 4 | 8 |\n\n```mermaid\ngraph TD; A-->B\n```\n\n```echarts\n{"series":[]}\n```\n\n```bash\nls -la\n```';
  ui.event({ type: 'content_delta', text: 'wrong run' }, 'another-run');
  assert.equal(ui.nodes().filter(node => node.type === 'MarkdownText').length, 0);
  ui.event({ type: 'content_delta', text });
  assert.equal(ui.nodes().find(node => node.type === 'MarkdownText').props.text, text);
  ui.event({ type: 'tool_started', call_id: 'call', name: 'bash', input: { command: 'echo test' } });
  ui.event({ type: 'tool_completed', call_id: 'call', ok: false });
  await ui.complete();
  const replies = ui.nodes().filter(node => node.type === 'MarkdownText');
  assert.equal(replies.length, 1);
  assert.equal(replies[0].props.text, text);
  assert.ok(ui.nodes().some(node => node.type === 'ProcessToolRow' && node.props.tool.status === 'error'));
});

test('an unavailable terminal never falls back to independent SSH execution', async () => {
  const ui = await mount({ prepareError: new Error('terminal busy') });
  await ui.send();
  assert.equal(ui.calls.length, 0);
  assert.equal(ui.returns, 0);
  assert.ok(ui.nodes().some(node => node.type === 'MarkdownText' && /terminal busy/.test(node.props.text)));
});

test('narration, tool calls and results stay interleaved during streaming and completion', async () => {
  const ui = await mount(); await ui.send();
  ui.event({ type: 'content_delta', text: '先检查。' });
  ui.event({ type: 'tool_started', call_id: 'a', name: 'bash', input: { command: 'pwd' } });
  ui.event({ type: 'tool_completed', call_id: 'a', ok: true, output: { stdout: '/root' } });
  ui.event({ type: 'content_delta', text: '找到现有入口。' });
  ui.event({ type: 'tool_started', call_id: 'b', name: 'bash', input: { command: 'up' } });
  ui.event({ type: 'content_delta', text: '已完成。' });
  const order = () => ui.nodes().filter(node => ['MarkdownText', 'ProcessToolRow'].includes(node.type))
    .map(node => node.type === 'MarkdownText' ? node.props.text : node.props.tool.call_id);
  assert.deepEqual(order(), ['先检查。', 'a', '找到现有入口。', 'b', '已完成。']);
  await ui.complete();
  assert.deepEqual(order(), ['先检查。', 'a', '找到现有入口。', 'b', '已完成。']);
  assert.equal(ui.nodes().find(node => node.type === 'ProcessToolRow').props.tool.output.stdout, '/root');
});

test('a rejected run remains visible as an error and re-enables the shared composer', async () => {
  const ui = await mount({ startError: new Error('SSH disconnected') });
  await ui.send();
  assert.ok(ui.nodes().some(node => node.type === 'MarkdownText' && /SSH disconnected/.test(node.props.text)));
  assert.equal(ui.nodes().find(node => node.type === 'Composer').props.busy, false);
});

test('Markdown dispatch renders Mermaid as a lazy diagram and keeps tables scrollable', () => {
  const file = path.resolve(__dirname, '../src/components/MarkdownText.shared.tsx');
  const loaded = new Module(file, module); loaded.filename = file; loaded.paths = Module._nodeModulePaths(path.dirname(file));
  const native = loaded.require.bind(loaded);
  loaded.require = id => {
    if (id === 'react') return { useMemo: fn => fn(), lazy: load => ({ load }), Suspense: 'Suspense' };
    if (id === './messageTargets') return { isFileReference: () => false };
    if (id === './MarkdownTable') return { MarkdownTable: 'MarkdownTable' };
    if (id.startsWith('./')) return {};
    return native(id);
  };
  loaded._compile(ts.transpileModule(fs.readFileSync(file, 'utf8'), { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX } }).outputText, file);
  const handlers = loaded.exports.useMarkdownComponents();
  const diagram = handlers.code({ className: 'language-mermaid', children: 'graph TD; A-->B\n' });
  assert.equal(diagram.type, 'Suspense');
  assert.equal(diagram.props.children.props.content, 'graph TD; A-->B');
  assert.equal(handlers.table({ children: 'cells' }).type, 'MarkdownTable');
});
