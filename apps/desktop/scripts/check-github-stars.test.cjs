const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');

const settle = () => new Promise(resolve => setImmediate(resolve));
const response = count => ({ ok: true, json: async () => ({ stargazers_count: count }) });
function host(fetcher, opener = async () => {}) {
  const cells = [], effects = [], requests = [], notices = [], opened = [], timers = new Map();
  let cursor = 0, first = true, cleanup, timerId = 0;
  const useState = initial => {
    const index = cursor++;
    if (!(index in cells)) cells[index] = typeof initial === 'function' ? initial() : initial;
    return [cells[index], next => { cells[index] = next; }];
  };
  const module = { exports: {} };
  const filename = path.resolve(__dirname, '../src/components/GitHubStarBadge.tsx');
  const code = ts.transpileModule(fs.readFileSync(filename, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports, AbortController,
    fetch: async (url, options) => { requests.push({ url, options }); return fetcher(url, options, requests.length); },
    setTimeout: fn => { const id = ++timerId; timers.set(id, fn); return id; }, clearTimeout: id => timers.delete(id),
    require(name) {
      if (name === 'react') return { useState, useRef: value => useState(() => ({ current: value }))[0],
        useCallback: fn => fn, useEffect: fn => { if (first) effects.push(fn); },
      };
      if (name === 'react/jsx-runtime') return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
      if (name === './message') return { message: {
        success: text => notices.push(['success', text]), error: text => notices.push(['error', text]),
      } };
      if (name === '../api') return { openExternalUrl: async url => { opened.push(url); await opener(url); } };
      if (name === 'react-i18next') return { useTranslation: () => ({ t: (key, values = {}) => ({
        'githubStar.updated': `GitHub Star updated: ${values.count ?? ''}`,
        'githubStar.readFailed': `Unable to read GitHub Star: ${values.error ?? ''}`,
        'githubStar.openRepository': '打开 GitHub 代码仓库',
        'githubStar.openFailed': `Failed to open GitHub repository: ${values.error ?? ''}`,
        'githubStar.refreshStars': 'Refresh star count',
        'githubStar.refreshStarsWithCount': `GitHub Star ${values.count ?? ''}, refresh`,
      }[key] ?? key) }) };
      return new Proxy({}, { get: (_, name) => String(name) });
    },
  }, { filename });
  const render = () => {
    cursor = 0; const tree = module.exports.GitHubStarBadge(); first = false;
    effects.splice(0).forEach(fn => { cleanup = fn(); }); return tree;
  };
  render();
  const findButton = (node, match) => {
    if (!node || typeof node !== 'object') return undefined;
    if (node.props?.['aria-label']?.match(match)) return node.props;
    for (const child of [node.props?.children].flat()) {
      const found = findButton(child, match); if (found) return found;
    }
  };
  return { render, requests, notices, opened, timers, dispose: () => cleanup?.(),
    button: () => findButton(render(), /^GitHub Star/), repository: () => findButton(render(), /打开 GitHub 代码仓库/) };
}

test('startup tries the mirror and falls back to the official API without credentials', async () => {
  const h = host(async (_url, _options, attempt) => {
    if (attempt === 1) throw new Error('mirror offline'); return response(1201);
  });
  await settle();
  assert.equal(h.requests.length, 2);
  assert.match(h.requests[0].url, /^https:\/\/gh-proxy.com\//);
  assert.match(h.requests[1].url, /^https:\/\/api.github.com\//);
  assert.equal(h.requests[0].options.credentials, 'omit');
  assert.match(h.button()['aria-label'], /1,201/);
  assert.equal(h.notices.length, 0); assert.equal(h.timers.size, 0);
  h.dispose();
});

test('failed startup hides the entry; zero is a valid star count', async () => {
  for (const count of [-1, '9', null, 0]) {
    const h = host(async () => response(count)); await settle();
    assert.equal(h.render() === null, count !== 0);
    assert.equal(h.notices.length, 0); h.dispose();
  }
});

test('click refresh reloads and reports the updated count through messages', async () => {
  const h = host(async (_url, _options, attempt) => response(attempt === 1 ? 9 : 10)); await settle();
  h.button().onClick(); assert.equal(h.button().disabled, true); await settle();
  assert.match(h.button()['aria-label'], /10/);
  assert.equal(h.notices[0][0], 'success'); h.dispose();
});

test('GitHub opens the repository without refreshing stars; Star only refreshes', async () => {
  const h = host(async () => response(9)); await settle();
  h.repository().onClick(); await settle();
  assert.deepEqual(h.opened, ['https://github.com/eighteendreamer/DeepAgent-Studio']);
  assert.equal(h.requests.length, 1);
  h.button().onClick(); await settle();
  assert.equal(h.requests.length, 2); assert.equal(h.opened.length, 1);
  h.dispose();
});

test('opening a failed repository link reports through messages and keeps the star count', async () => {
  const h = host(async () => response(9), async () => { throw new Error('opener failed'); }); await settle();
  h.repository().onClick(); await settle();
  assert.match(h.notices[0][1], /opener failed/);
  assert.match(h.button()['aria-label'], /9/); assert.equal(h.requests.length, 1);
  h.dispose();
});

test('failed manual refresh hides the entry and reports an error', async () => {
  const h = host(async (_url, _options, attempt) => attempt === 1 ? response(9) : { ok: false, status: 503 });
  await settle(); h.button().onClick(); await settle();
  assert.equal(h.render(), null); assert.equal(h.notices[0][0], 'error'); h.dispose();
});

test('mirror timeout advances to direct access, while unmount cancels without fallback', async () => {
  for (const unmount of [false, true]) {
    const h = host((_url, options, attempt) => attempt > 1 ? response(9) : new Promise((_ok, fail) => {
      options.signal.addEventListener('abort', () => fail(new Error('aborted')), { once: true });
    }));
    if (unmount) h.dispose(); else [...h.timers.values()][0]();
    await settle();
    assert.equal(h.requests.length, unmount ? 1 : 2);
    assert.equal(h.render() === null, unmount);
    assert.equal(h.timers.size, 0); assert.equal(h.notices.length, 0); h.dispose();
  }
});
