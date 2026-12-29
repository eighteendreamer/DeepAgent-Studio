const test = require('node:test');
const assert = require('node:assert/strict');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');

const tick = () => new Promise(setImmediate);

test('web and loopback links use independent destinations, keeping query, port and fragment', () => {
  const { browserLinkTarget, resolveMessageTarget } = loadTypeScript('../src/components/messageTargets.ts');
  const prefs = { enabled:true, policy:{ web_links:'system',local_links:'builtin' } };
  const route = value => browserLinkTarget(value, 'http://localhost:1420', prefs);
  for(const host of ['localhost','example.localhost','127.2.3.4','[::1]','[::ffff:127.0.0.1]']){
    const target = resolveMessageTarget(`http://${host}:3100/app?q=abc#test`);
    assert.equal(route(target.url),'builtin');
    assert.ok(target.url.endsWith(':3100/app?q=abc#test'));
  }
  for(const url of ['https://example.com','https://localhost.example.org','https://127.0.0.1.example.org']) assert.equal(route(url),'system');
  for(const url of ['https://tauri.localhost','http://localhost:1420/home','file:///test','https://user@example.com']) assert.equal(route(url),'invalid');
  prefs.enabled=false;
  assert.equal(route('http://localhost:3010'),'confirm');
  assert.equal(route('https://example.org'),'system');
});

test('the sidebar waits for plugin data, then removes revoked Browser tabs without closing other tools', () => {
  const closed = [], rendered = [], effects = [];
  let loaded = false;
  const jsx = (type, props) => ({ type, props });
  const { RightSidebarWorkbench } = loadTypeScript('../src/components/RightSidebarWorkbench.tsx', {
    react: { useId: () => 'test', useRef: current => ({current}), useState: value => [value, () => {}], useMemo: fn => fn(), useEffect: fn => effects.push(fn) },
    '../keyboardShortcuts': { useAppKeyboardShortcuts() {} },
    'react-i18next': { useTranslation: () => ({ t: key => key }) },
    'react/jsx-runtime': { jsx, jsxs: jsx },
    './ui/HoverInfo': { HoverInfo: 'HoverInfo' },
    './shadcn/button': { Button: 'Button' },
    './SidebarPluginHeader': { SidebarPluginHeader: 'Header' },
    './ToolLauncherPanel': { ToolLauncherPanel: 'Launcher' },
    './arc/resizable-panels/resizable-panels': { ResizablePanel: 'Panel', ResizablePanels: 'Panels' },
    './plugins/usePluginAppCards': { usePluginAppCards: () => [[], () => {}, loaded] },
    './plugins/pluginRegistry': {
      getPluginDefinition: () => ({}),
      renderPluginTab: tab => { rendered.push(tab.id); return jsx('Tab', { id: tab.id }); },
    },
    '../api': {}, './message': {},
  });
  const props = {
    open: true, tabs: [{ id: 'browser-old', type: 'browser' }, { id: 'files-stay', type: 'files' }],
    activeTabId: 'browser-old', onCloseTab: id => closed.push(id),
  };
  RightSidebarWorkbench(props); effects.splice(0).forEach(fn => fn());
  assert.deepEqual(closed, [], 'a pending query is not evidence that the plugin is disabled');
  loaded = true;
  RightSidebarWorkbench(props); effects.splice(0).forEach(fn => fn());
  assert.deepEqual(closed, ['browser-old']);
  assert.deepEqual(rendered, [], 'a revoked Browser must not remain mounted');
});

test('Browser observes plugin revocation independently of browser settings and releases its native tab', async () => {
  const cells = [], effects = [], listeners = new Map(), calls = [];
  let cursor = 0, installed = false, nextApps, shortcuts, active = true;
  const browserApp = { plugin_id: 'browser@builtin', component: 'builtin:browser' };
  const hooks = {
    useState(initial) {
      const i = cursor++;
      if (!(i in cells)) cells[i] = typeof initial === 'function' ? initial() : initial;
      return [cells[i], next => { cells[i] = typeof next === 'function' ? next(cells[i]) : next; }];
    },
    useRef(initial) { return hooks.useState(() => ({ current: initial }))[0]; },
    useMemo(fn) { return fn(); },
    useEffect(fn, deps) {
      const [prev, set] = hooks.useState(null);
      if (!prev || deps.some((dep, i) => dep !== prev.deps[i])) {
        prev?.cleanup?.(); effects.push(() => set({ deps, cleanup: fn() }));
      }
    },
  };
  const previous = global.window;
  global.window = { __TAURI_INTERNALS__: {}, addEventListener() {}, removeEventListener() {} };
  const jsx = (type, props) => {
    if (props.ref) props.ref.current = { getBoundingClientRect: () => ({ x: 0, y: 0, width: 500, height: 400 }) };
    return { type, props };
  };
  const listen = async (name, fn) => { listeners.set(name, fn); return () => listeners.delete(name); };
  const originalGlobals = { ResizeObserver: global.ResizeObserver, requestAnimationFrame: global.requestAnimationFrame, cancelAnimationFrame: global.cancelAnimationFrame };
  global.ResizeObserver = class { observe() {} disconnect() {} };
  global.requestAnimationFrame = fn => { fn(); return 1; };
  global.cancelAnimationFrame = () => {};
  const { BrowserPlugin } = loadTypeScript('../src/components/plugins/BrowserPlugin.tsx', {
    './BrowserAnnotation': { BrowserAnnotation: 'BrowserAnnotation' },
    react: { ...hooks, useLayoutEffect: hooks.useEffect },
    'react/jsx-runtime': { jsx, jsxs: jsx },
    'react-i18next': { useTranslation: () => ({ t: value => value }) },
    '../../keyboardShortcuts': { useAppKeyboardShortcuts(actions, enabled) { shortcuts = enabled ? actions : null; } },
    '../ui/HoverInfo': { HoverInfo: 'HoverInfo' },
    '@tauri-apps/api/core': { invoke: async (name, args) => { calls.push({ name, args }); return 'test-tab'; } },
    '@tauri-apps/api/event': { listen },
    '../../api': {
      BROWSER_SETTINGS_CHANGED_EVENT: 'workspace-browser://settings-changed',
      BROWSER_ACCESS_CHANGED_EVENT: 'workspace-browser://access-changed',
      PLUGINS_CHANGED_EVENT: 'deepagent:plugins-changed',
      getBrowserSettings: async () => ({ enabled: true }),
      listPluginApps: async () => {
        const pending = nextApps; nextApps = undefined;
        return pending ?? (installed ? [browserApp] : []);
      },
    },
  });
  const render = () => { cursor = 0; const tree = BrowserPlugin({ active }); effects.splice(0).forEach(fn => fn()); return tree; };
  const settle = async () => { await tick(); render(); await tick(); render(); await tick(); };
  try {
    render(); await settle();
    assert.equal(calls.filter(call => call.name === 'browser_tab_open').length, 0, 'disabled plugin must prevent native tab creation even with browser settings enabled');
    installed = true;
    await listeners.get('workspace-browser://access-changed')?.({ payload: true });
    await settle();
    assert.equal(calls.filter(call => call.name === 'browser_tab_open').length, 1);
    listeners.get('workspace-browser://location')({payload:{id:'test-tab',url:'https://example.org/'}});
    render();
    active = false;
    render();
    await tick();
    assert.deepEqual(calls.filter(call => call.name === 'browser_tab_visibility').at(-1)?.args,
      { id: 'test-tab', visible: false }, 'closing the sidebar must hide the native webview immediately');
    active = true;
    render();
    await tick();
    assert.deepEqual(calls.filter(call => call.name === 'browser_tab_visibility').at(-1)?.args,
      { id: 'test-tab', visible: true }, 'reopening the sidebar must re-arm the native webview');
    shortcuts.reloadBrowserPage();
    shortcuts.forceReloadBrowserPage();
    assert.deepEqual(calls.filter(call => call.name === 'browser_tab_navigate').map(c => c.args), [
      {id:'test-tab',url:null,ignoreCache:false}, {id:'test-tab',url:null,ignoreCache:true},
    ]);
    let resolveOldQuery;
    nextApps = new Promise(resolve => { resolveOldQuery = resolve; });
    await listeners.get('workspace-browser://settings-changed')?.({});
    installed = false;
    await listeners.get('workspace-browser://access-changed')?.({ payload: false });
    await settle();
    assert.equal(calls.filter(call => call.name === 'browser_tab_close').length, 1, 'revocation must release the native WebView');
    resolveOldQuery([browserApp]);
    await settle();
    assert.equal(calls.filter(call => call.name === 'browser_tab_open').length, 1, 'an older enabled response must not resurrect a revoked tab');
    assert.equal(render().props.children, 'settings.browser.pluginDisabled');
  } finally {
    cells.filter(cell => cell?.cleanup).forEach(cell => cell.cleanup());
    global.window = previous;
    Object.assign(global, originalGlobals);
  }
});
