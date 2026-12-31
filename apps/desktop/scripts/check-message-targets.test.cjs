const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');
const root = path.resolve(__dirname, '..');
function load(file, requireFn = require) {
  const module = { exports: {} };
  const output = ts.transpileModule(fs.readFileSync(path.join(root, file), 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  vm.runInNewContext(output, { module, exports: module.exports, require: name => name === "../../i18n" || name === "react-i18next" ? require("./test-i18n.cjs") : requireFn(name), URL,
    fetch: async () => ({ blob: async () => ({ size: 20 }) }) });
  return module.exports;
}
test('message targets resolve local files against the actual project and keep web URLs separate', () => {
  const { resolveMessageTarget: resolve } = load('src/components/messageTargets.ts');
  assert.equal(resolve('pelican-cycling.html', 'D:\\code\\cs-test').path, 'D:/code/cs-test/pelican-cycling.html');
  assert.equal(resolve('file:///D:/code/cs-test/a%20b.html').path, 'D:/code/cs-test/a b.html');
  assert.equal(resolve('D:\\code\\cs-test\\a.html').kind, 'file');
  assert.equal(resolve('https://example.com/a?q=1').kind, 'web');
  assert.equal(resolve('https://example.com/a?q=1').url, 'https://example.com/a?q=1');
  assert.equal(resolve('//example.com/a').url, 'https://example.com/a');
  assert.equal(resolve('pelican.html'), null, 'relative files require a project root');
  assert.equal(resolve('src/lib.rs#L12', 'D:/code/project').path, 'D:/code/project/src/lib.rs');
  for (const [href, path, line] of [
    ['D:/code/Composer.tsx:1247', 'D:/code/Composer.tsx', 1247],
    ['D:\\code\\App.tsx:77:5', 'D:/code/App.tsx', 77],
    ['src/lib.rs#L12-L16', 'D:/code/project/src/lib.rs', 12],
    ['/tmp/My%20Report.md:3', '/tmp/My Report.md', 3],
    ['file:///D:/docs/%E6%B5%8B%E8%AF%95.md:3', 'D:/docs/测试.md', 3],
  ]) {
    const target = resolve(href, 'D:/code/project');
    assert.equal(target?.path, path);
    assert.equal(target?.line, line);
  }
  assert.equal(resolve('https://example.org:8443/x:42').url, 'https://example.org:8443/x:42');
  assert.equal(resolve('../other/a.txt', 'D:/code/project').path, 'D:/code/other/a.txt');
  for (const input of ['javascript:alert(1)', 'data:text/html,x', 'command:run', 'https://user:pass@example.com', 'ordinary words', 'v1.0', '\u0000a.html']) {
    assert.equal(resolve(input, 'D:/code/project'), null, input);
  }
});

function loadMarkdownLink(targets) {
  return load('src/components/MarkdownLink.tsx', id => {
    if (id === './messageTargets') return targets;
    if (id === './ui/HoverInfo') return { HoverInfo: ({ children }) => children };
    return require(id);
  });
}

test('the Markdown parser retains custom labels and Windows paths with line numbers', () => {
  const { jsx } = require('react/jsx-runtime');
  const { renderToStaticMarkup } = require('react-dom/server');
  const Markdown = require('react-markdown').default;
  const targets = load('src/components/messageTargets.ts');
  const { markdownUrlTransform, renderMarkdownLink } = loadMarkdownLink(targets);
  for (const [source, path] of [
    ['D:/code/Composer.tsx:1247', 'D:/code/Composer.tsx'],
    ['D:\\code\\Composer.tsx:1247', 'D:/code/Composer.tsx'],
    ['<D:/代码 示例/Composer.tsx:1247>', 'D:/代码 示例/Composer.tsx'],
  ]) {
    let target;
    const html = renderToStaticMarkup(jsx(Markdown, {
      children: `[Composer.tsx (line 1247)](${source})`,
      urlTransform: markdownUrlTransform,
      components: { a({href, children}) {
        target = targets.resolveMessageTarget(href);
        return renderMarkdownLink(href, children, () => {});
      } },
    }));
    assert.equal(target?.path, path);
    assert.equal(target?.line, 1247);
    assert.match(html, /data-file-reference/);
    assert.equal(html.replace(/<[^>]+>/g, ''), 'Composer.tsx (line 1247)');
  }
});

test('the empty preview opens the picker, plans stay read-only and stale file reads are ignored', async () => {
  const cells = [], effects = [], pending = []; let cursor = 0, tree;
  const selections = [null, 'A.html'];
  const hooks = {
    memo: fn => fn,
    useState(value) {
      const index = cursor++;
      if (!(index in cells)) cells[index] = typeof value === 'function' ? value() : value;
      return [cells[index], next => { cells[index] = typeof next === 'function' ? next(cells[index]) : next; }];
    },
    useRef(value) { return hooks.useState(() => ({ current: value }))[0]; },
    useCallback(fn) { return hooks.useState(() => fn)[0]; },
    useEffect(fn, deps) {
      const [previous, set] = hooks.useState(null);
      if (!previous || deps.some((dep, i) => dep !== previous.deps[i])) {
        previous?.cleanup?.(); effects.push(() => set({ deps, cleanup: fn() }));
      }
    },
  };
  const { FilePreviewPlugin } = load('src/components/plugins/FilePreviewPlugin.tsx', id => {
    if (id === 'react') return hooks;
    if (id === 'react-i18next') return { useTranslation: () => ({ t: text => text }) };
    if (id === '../../api') return {
      pickPreviewFile: async () => selections.shift(),
      previewOpenFile: path => new Promise(resolve => pending.push({ path, resolve })),
    };
    if (id === '@tauri-apps/api/core') return { convertFileSrc: value => value };
    if (id === 'react/jsx-runtime') return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
    return {};
  });
  function render(path, initialContent) {
    cursor = 0;
    tree = FilePreviewPlugin({ initialPath: path, initialContent });
    effects.splice(0).forEach(fn => fn());
    return tree;
  }
  const result = name => ({ metadata: { name, path: name, size_bytes: 20, ext: 'html', kind: 'text' } });
  const plan = JSON.stringify(render(undefined, '# 计划正文'));
  assert.match(plan, /data-plan-preview-content/);
  assert.match(plan, /计划正文/);
  assert.doesNotMatch(plan, /data-file-preview-toolbar/);
  const empty = render(undefined);
  assert.equal(empty.type, 'button');
  assert.doesNotMatch(JSON.stringify(empty), /data-file-preview-toolbar/);
  await empty.props.onClick();
  assert.equal(pending.length, 0);
  await render(undefined).props.onClick();
  assert.equal(pending[0].path, 'A.html');
  render('B.html');
  pending[1].resolve(result('B.html')); await new Promise(setImmediate);
  render('B.html'); assert.match(JSON.stringify(tree), /B.html/);
  assert.doesNotMatch(JSON.stringify(tree), /data-file-preview-toolbar|data-file-preview-controls-slot/);
  pending[0].resolve(result('A.html')); await new Promise(setImmediate);
  render('B.html'); assert.doesNotMatch(JSON.stringify(tree), /A.html/);
  render('C.html'); cells.filter(cell => cell?.cleanup).forEach(cell => cell.cleanup());
  const before = JSON.stringify(cells); pending[2].resolve(result('C.html')); await new Promise(setImmediate);
  assert.equal(JSON.stringify(cells), before);
});
test('markdown file links and inline filenames use the same click handler; code blocks remain code', () => {
  const targets = load('src/components/messageTargets.ts');
  const handlers = load('src/components/MarkdownText.shared.tsx', id => {
    if (id === 'react') return { lazy: () => 'Lazy', useMemo: fn => fn(), Suspense: 'Suspense' };
    if (id === './messageTargets') return targets;
    if (id === './MarkdownLink') return loadMarkdownLink(targets);
    if (id === './shadcn/button') return { Button: 'Button' };
    if (id === 'react/jsx-runtime') return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
    return {};
  }).useMarkdownComponents(value => opened.push(value));
  const opened = []; let prevented = 0;
  handlers.a({ href: 'pelican-cycling.html', children: 'file' }).props.children.props.onClick({ preventDefault: () => prevented++ });
  const inline = handlers.code({ inline: true, children: 'D:\\code\\a.html' });
  inline.props.onClick();
  assert.deepEqual(opened, ['pelican-cycling.html', 'D:\\code\\a.html']);
  assert.equal(prevented, 1);
  const hint = handlers.a({ href: 'D:/code/Composer.tsx:1247', children: '自定义名称' });
  assert.equal(hint.props.content, 'D:/code/Composer.tsx:1247');
  const named = hint.props.children;
  assert.equal(named.props['aria-label'], undefined);
  assert.equal(named.props.children.props.children[1], '自定义名称');
  named.props.onClick({ preventDefault() {} });
  assert.equal(opened.at(-1), 'D:/code/Composer.tsx:1247');
  const image = { type: 'element', tagName: 'img' };
  const paragraph = items => handlers.p({ node: { children: items }, children: [] });
  const gallery = paragraph([image, { type: 'text', value: '\n' }, image]).props;
  assert.equal(gallery['data-image-group'], true);
  for (const layout of ['flex', 'flex-wrap', 'items-start']) {
    assert.ok(gallery.className.split(' ').includes(layout), `image groups need ${layout} for intrinsic sizing`);
  }
  assert.equal(paragraph([image, { type: 'element', tagName: 'br' }, image]).props['data-image-group'], true);
  assert.equal(paragraph([image, { type: 'element', tagName: 'br' }]).props['data-image-group'], undefined);
  assert.equal(paragraph([image, { type: 'text', value: 'caption' }, image]).props['data-image-group'], undefined);
  assert.equal(paragraph([image]).props['data-image-group'], undefined);
  const localImage = handlers.img({ src: 'D:/test.png', alt: '截图' }).props.children;
  assert.equal(localImage.type, 'button');
  assert.equal(localImage.props.src, undefined);
  const protocolRelative = handlers.a({ href: '//example.org/docs', children: 'docs' });
  assert.equal(protocolRelative.props.content, 'https://example.org/docs');
  assert.equal(protocolRelative.props.children.props.href, 'https://example.org/docs');
  assert.equal(handlers.img({ src: '//example.org/example.png', alt: '图' }).props.src, 'https://example.org/example.png');
  assert.equal(handlers.a({href: 'javascript:invalid', children: 'label'}).props.onClick, undefined);
  const block = handlers.code({ className: 'language-html', children: '<p>code</p>\n' });
  assert.equal(block.props.onClick, undefined);
  assert.equal(handlers.code({ inline: true, children: 'some_variable' }).type, 'code');
});
test('file generation has a visible draft row and is removed when actual execution starts', () => {
  const { FileGenerationRow } = load('src/components/chat-timeline/FileGenerationRow.tsx', id => {
    if (id === 'react') return { useState: value => [value, () => {}], useRef: () => ({current: null}), useLayoutEffect: () => {} };
    if (id === 'react/jsx-runtime') return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
    return {};
  });
  const props = { processing: true, progress: { kind: 'tool_arguments', name: 'write_file', argumentChars: 2526,
    draft: { path: 'live.html', before: 'old snippet', after: '<svg>partial code', after_start_line: 1 } } };
  const row = FileGenerationRow(props);
  assert.ok(row);
  assert.match(JSON.stringify(row), /2,526/);
  assert.match(JSON.stringify(row), /partial code/);
  assert.match(JSON.stringify(row), /live.html/);
  assert.match(JSON.stringify(row), /old snippet/);
  assert.equal(FileGenerationRow({ ...props, processing: false }), null);
  assert.equal(FileGenerationRow({ ...props, progress: { kind: 'tool', name: 'write_file' } }), null);
  assert.equal(FileGenerationRow({ ...props, progress: { kind: 'tool_arguments', name: 'read_file' } }), null);
  const retry = FileGenerationRow({ ...props, progress: { ...props.progress,
    retry: { attempt: 2, maxAttempts: 3, retrying: true, reason: '连接模型服务超时' } } });
  assert.match(JSON.stringify(retry), /生成中断/);
  assert.match(JSON.stringify(retry), /第 2\/3 次重试/);
  assert.doesNotMatch(JSON.stringify(retry), /undefined/);
  const failed = FileGenerationRow({ ...props, progress: { ...props.progress,
    retry: { attempt: 3, maxAttempts: 3, retrying: false, reason: '连接模型服务超时' } } });
  assert.match(JSON.stringify(failed), /请求失败（第 3\/3 次）/);
  assert.doesNotMatch(JSON.stringify(failed), /正在第/);
  assert.match(JSON.stringify(retry), /尚未写入/);
  assert.match(JSON.stringify(retry), /连接模型服务超时/);
  assert.match(JSON.stringify(retry), /partial code/);
});

test('streamed file drafts remain visible across narration and retry, and clear on new steps or execution', () => {
  const { projectTurnProgress, advanceTurnActivity } = load('src/components/chat-timeline/processDisclosure.ts');
  let activity = { id: 'r', phase: 'working', generation: 0 };
  const event = (id, index, after) => ({ step: 2, index, call_id: id, name: 'write_file', argument_chars: 100,
    file_draft: { path: `${id}.html`, before: '', after, before_start_line: 1, after_start_line: 1, edit_index: 0, truncated: false } });
  activity = projectTurnProgress(activity, 'model_tool_progress', event('a', 0, '<h1>live'), 1);
  assert.equal(activity.fileDrafts[0].draft.after, '<h1>live');
  activity = projectTurnProgress(activity, 'content_delta', {}, 2);
  assert.equal(activity.fileDrafts.length, 1, 'narration must not hide an unfinished file');
  activity = projectTurnProgress(activity, 'model_tool_progress', event('b', 1, 'second'), 3);
  activity = projectTurnProgress(activity, 'tool_started', { call_id: 'a', name: 'write_file' }, 4);
  assert.equal(activity.fileDrafts.length, 1); assert.equal(activity.fileDrafts[0].callId, 'b');
  activity = projectTurnProgress(activity, 'model_attempt_reset', { step: 2 }, 5);
  assert.equal(activity.fileDrafts.length, 1);
  assert.equal(activity.fileDrafts[0].retry.attempt, 1);
  assert.equal(activity.fileDrafts[0].draft.after, 'second');
  activity = projectTurnProgress(activity, 'model_tool_progress', event('c', 0, 'retry'), 6);
  activity = projectTurnProgress(activity, 'model_request_started', { step: 3 }, 7);
  assert.equal(activity.fileDrafts.length, 0);
  activity = projectTurnProgress(activity, 'model_tool_progress', { ...event('d', 0, 'draft'), step: 3 }, 8);
  const settled = advanceTurnActivity(activity, 'settled');
  assert.equal(settled.fileDrafts, undefined); assert.equal(settled.progress, undefined);
  activity = projectTurnProgress(activity, 'tool_blocked', { name: 'write_file' }, 9);
  assert.equal(activity.fileDrafts.length, 0);
});

test('file preview controls can render in the existing header instead of taking a second row', () => {
  const target = {};
  const { HtmlFilePreview } = load('src/components/plugins/HtmlFilePreview.tsx', id => {
    if (id === 'react') return { useState: value => [value, () => {}] };
    if (id === 'react-dom') return { createPortal: (content, container) => ({ portal: true, container, content }) };
    if (id === 'react/jsx-runtime') return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
    return {};
  });
  const tree = HtmlFilePreview({ html: '<p>hello</p>', fileName: 'a.html', controlsTarget: target });
  assert.equal(tree.props.children[0].portal, true);
  assert.equal(tree.props.children[0].container, target);
});

test('message clicks select an internal tab, reuse it, and never resolve SSH paths on the host', async () => {
  const { resolveMessageTarget, browserLinkTarget } = load('src/components/messageTargets.ts');
  const source = fs.readFileSync(path.join(root, 'src/components/ChatView.tsx'), 'utf8');
  const ast = ts.createSourceFile('ChatView.tsx', source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let initializer;
  function visit(node) {
    if (ts.isVariableDeclaration(node) && node.name.getText(ast) === 'openMessageTarget') initializer = node.initializer.getText(ast);
    ts.forEachChild(node, visit);
  }
  visit(ast); assert.ok(initializer);
  let tabs = [], active, visible = false; const errors = [];
  const policy = { web_links: 'builtin' };
  const external = [], confirmations = [];
  const context = {
    browserLinkTarget, window: { location: { origin: 'http://localhost:1420' } },
    getBrowserSettings: async () => ({ enabled: true, policy }),
    openExternalUrl: async url => external.push(url), setExternalLink: url => confirmations.push(url),
    resolveMessageTarget, useCallback: fn => fn, activeProjectPath: 'D:/code/cs-test', envMode: 'local', selectedConnection: null, sessionId: 's', t: text => text,
    toast: { error: text => errors.push(text) },
    ensureBrowserPlugin: async () => true,
    createPluginTab: (type, _, options) => ({ type, ...options }),
    setSidebarTabs: fn => { tabs = fn(tabs); }, setActiveSidebarTabId: id => { active = id; }, setIsRightSidebarOpen: value => { visible = value; },
  };
  const open = vm.runInNewContext(ts.transpileModule(initializer, { compilerOptions: { target: ts.ScriptTarget.ES2020 } }).outputText, context);
  await open('pelican-cycling.html'); await open('pelican-cycling.html');
  assert.equal(tabs.length, 1); assert.equal(tabs[0].filePath, 'D:/code/cs-test/pelican-cycling.html');
  assert.equal(visible, true); assert.equal(active, tabs[0].id);
  await open('pelican-cycling.html:34');
  assert.equal(tabs.length, 1);
  assert.equal(tabs[0].fileLine, 34);
  await open('https://example.com'); assert.equal(tabs[1].type, 'browser'); assert.equal(tabs[1].url, 'https://example.com/');
  policy.web_links = 'system';
  await open('https://example.org');
  await open('https://example.com', true);
  assert.deepEqual(external, ['https://example.org/'], 'history stays in the built-in browser');
  assert.equal(active, tabs[1].id);
  policy.web_links = 'builtin';
  context.ensureBrowserPlugin = async () => false;
  await open('https://disabled.example.com'); assert.equal(tabs.length, 2, 'disabled Browser cannot be bypassed through a message link');
  assert.deepEqual(confirmations, ['https://disabled.example.com/']);
  context.envMode = 'remote'; await open('/home/user/private.txt'); assert.equal(tabs.length, 2); assert.equal(errors.length, 1);
});

test('HTML preview allows animation scripts without granting the parent origin', () => {
  const { HtmlFilePreview } = load('src/components/plugins/HtmlFilePreview.tsx', id => {
    if (id === 'react') return { useState: value => [value, () => {}] };
    if (id === 'react/jsx-runtime') return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
    return {};
  });
  const tree = HtmlFilePreview({ html: '<script>window.animation = 1</script>', fileName: 'animation.html' });
  const frame = tree.props.children.find(node => node?.type === 'iframe');
  assert.equal(frame.props.sandbox, 'allow-scripts');
  assert.match(frame.props.srcDoc, /Content-Security-Policy/);
  assert.match(frame.props.srcDoc, /connect-src 'none'/);
  assert.ok(frame.props.srcDoc.indexOf('Content-Security-Policy') < frame.props.srcDoc.indexOf('<script>'));
  assert.equal(frame.props.src, undefined);
});
