const assert = require('node:assert/strict');
const test = require('node:test');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');
const jsx = require('react/jsx-runtime');
const settle = () => new Promise(setImmediate);
function deferred() {
  let resolve, reject;
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}
function load(file, imports, globals = {}) {
  const module = { exports: {} };
  vm.runInNewContext(ts.transpileModule(fs.readFileSync(path.resolve(__dirname, '../src/components', file), 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
  }).outputText, { module, exports: module.exports, require: id => id === 'react/jsx-runtime' ? jsx : imports(id),
    setTimeout, clearTimeout, console, ...globals });
  return module.exports;
}

function mermaidFixture(renderDiagram) {
  const cells = [], effects = [], configs = [], timers = new Map(), staging = [];
  let cursor = 0;
  const hooks = {
    useState(initial) {
      const index = cursor++;
      if (!(index in cells)) cells[index] = initial;
      return [cells[index], value => { cells[index] = typeof value === 'function' ? value(cells[index]) : value; }];
    },
    useId: () => 'fixture:diagram',
    useEffect(effect, deps) {
      const index = cursor++;
      if (!cells[index] || deps.some((dep, i) => cells[index].deps[i] !== dep)) {
        cells[index]?.cleanup?.();
        effects.push(() => { cells[index] = { deps, cleanup: effect() }; });
      }
    },
  };
  const { MermaidBlock } = load('MermaidBlock.tsx', id => {
    if (id === 'react') return hooks;
    if (id === 'react-i18next') return { useTranslation: () => ({ t: key => key }) };
    return {
      default: { initialize: config => configs.push(config), render: renderDiagram },
    };
  }, {
    setTimeout(fn) { const key = Symbol(); timers.set(key, fn); return key; },
    clearTimeout(key) { timers.delete(key); },
    document: { createElement() { const node = { style: {}, setAttribute() {}, remove() { staging.splice(staging.indexOf(node), 1); } }; staging.push(node); return node; }, body: { appendChild() {} } },
  });
  let tree;
  return {
    configs, staging,
    render(content) { cursor = 0; tree = MermaidBlock({ content }); effects.splice(0).forEach(fn => fn()); return tree; },
    async tick() { for (const [key, fn] of timers) { timers.delete(key); fn(); } await settle(); },
    unmount() { cells.forEach(cell => cell?.cleanup?.()); },
    get state() { return cells; },
  };
}

test('Mermaid locks strict rendering and keeps invalid input as readable source', async () => {
  const f = mermaidFixture(async () => { throw new Error('parse failure'); });
  f.render('invalid graph'); await f.tick();
  const config = f.configs[0];
  assert.equal(config.securityLevel, 'strict');
  assert.equal(config.startOnLoad, false);
  assert.equal(config.suppressErrorRendering, true);
  assert.ok(config.secure.includes('securityLevel'));
  assert.ok(config.secure.includes('secure'));
  const tree = f.render('invalid graph');
  assert.match(JSON.stringify(tree), /invalid graph/);
  assert.equal(f.staging.length, 0);
});

test('late Mermaid output cannot replace a newer source or update an unmounted diagram', async () => {
  const a = deferred(), b = deferred(); let count = 0;
  const f = mermaidFixture(() => ++count === 1 ? a.promise : b.promise);
  f.render('graph TD; A-->B'); await f.tick();
  f.render('graph TD; B-->C'); await f.tick();
  b.resolve({ svg: '<svg>new diagram</svg>' }); await settle();
  a.resolve({ svg: '<svg>stale diagram</svg>' }); await settle();
  const tree = f.render('graph TD; B-->C');
  assert.match(JSON.stringify(tree), /new diagram/);
  assert.doesNotMatch(JSON.stringify(tree), /stale diagram/);
  assert.equal(f.staging.length, 0);
  f.render('graph TD; C-->D'); f.unmount();
  const before = JSON.stringify(f.state);
  await f.tick();
  assert.equal(JSON.stringify(f.state), before);
});

test('ECharts follows its panel container resize and releases the observer', async () => {
  const effects = [], observed = [], disconnected = [], resized = [];
  const element = {};
  let state = 0, ref = 0, onResize;
  const chart = { setOption() {}, resize: () => resized.push(true), dispose() {} };
  const { EChartsBlock } = load('EChartsBlock.tsx', id => {
    if (id === 'react') return {
      useRef: () => ({ current: ref++ === 0 ? element : null }),
      useState: () => [state++ === 1 ? { series: [] } : null, () => {}],
      useEffect: fn => effects.push(fn),
    };
    if (id === 'echarts/core') return { init: () => chart, use() {} };
    return { install() {} };
  }, {
    ResizeObserver: class { constructor(callback) { onResize = callback; } observe(node) { observed.push(node); } disconnect() { disconnected.push(true); } },
    window: { addEventListener() {}, removeEventListener() {} },
  });
  EChartsBlock({ content: '{"series":[]}' });
  const cleanups = effects.map(fn => fn()); await settle();
  assert.deepEqual(observed, [element]);
  onResize(); assert.equal(resized.length, 1);
  cleanups.forEach(fn => fn?.());
  assert.equal(disconnected.length, 1);
});
