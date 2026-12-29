const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');

function host() {
  const effects = [], timers = [], roots = [], notices = [];
  const module = { exports: {} };
  const filename = path.resolve(__dirname, '../src/components/message.tsx');
  const code = ts.transpileModule(fs.readFileSync(filename, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports,
    document: { createElement: () => ({}), body: { appendChild() {} } },
    setTimeout: fn => timers.push(fn), window: { setTimeout() {} },
    require(name) {
      if (name === 'react-dom/client') return { createRoot: () => {
        const root = { render(node) { roots.push(node); } }; return root;
      } };
      if (name === 'react') return {
        useState: () => [notices, next => { notices.splice(0, notices.length, ...next(notices)); }],
        useEffect: effect => effects.push(effect),
      };
      if (name === 'react/jsx-runtime') return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
      if (name === 'lucide-react') return require(name);
      return {};
    },
  }, { filename });
  return { message: module.exports.message, notices,
    beforeHostEffect() { timers.splice(0).forEach(fn => fn()); },
    mount() { roots[0].type(); effects.splice(0).forEach(fn => fn()); },
    roots,
  };
}

test('the first notification survives timers firing before the lazy host effect', () => {
  const h = host();
  h.message.success('首次 Star 刷新');
  h.beforeHostEffect();
  assert.equal(h.notices.length, 0);
  h.mount();
  assert.equal(h.notices.length, 1);
  assert.equal(h.notices[0].text, '首次 Star 刷新');
  assert.equal(h.notices[0].type, 'success');
});

test('startup notifications retain order and later notifications reuse the host', () => {
  const h = host();
  h.message.info('first'); h.message.error('second', 5000);
  h.beforeHostEffect(); h.mount(); h.message.warning('third');
  assert.deepEqual(Array.from(h.notices, notice => notice.text), ['first', 'second', 'third']);
  assert.equal(h.notices[1].duration, 5000);
  assert.equal(h.roots.length, 1);
});
