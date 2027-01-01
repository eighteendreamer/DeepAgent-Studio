// Render the production component and stylesheet in a real browser, without a model or database.
// DEEPAGENT_TEST_PLAYWRIGHT points to an existing Playwright package (as for check-composer-native).
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { createRequire } = require('node:module');
const { pathToFileURL } = require('node:url');
const desktop = path.resolve(__dirname, '..');
const output = path.resolve(desktop, '../../target/follow-up-overflow');
const viteRequire = createRequire(require.resolve('vite/package.json', { paths: [desktop] }));
const { chromium } = require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || 'playwright');

async function main() {
  fs.mkdirSync(output, { recursive: true });
  const bundle = viteRequire('esbuild').buildSync({
    stdin: { resolveDir: desktop, sourcefile: 'follow-up-overflow.tsx', loader: 'tsx', contents: `
      import { createRoot } from 'react-dom/client';
      import { FollowUpPanel } from './src/components/FollowUpPanel';
      import { loadFollowUps, useFollowUps } from './src/followUpApi';
      await loadFollowUps('overflow-fixture');
      window.setQueueFixture = (state, text, count) => useFollowUps.setState({ queues: {
        'overflow-fixture': { revision: 1, paused: true, items: Array.from({ length: count }, (_, i) => ({
          request: { id: 'fixture-' + i, prompt: text, behavior: 'queue', display: { text } },
          state: i === 0 ? state : 'queued', error: null,
        })) }
      }});
      window.setQueueFixture('dispatching', 'short message', 2);
      createRoot(document.getElementById('root')).render(<div data-test-composer>
        <div data-composer-follow-ups><FollowUpPanel sessionId="overflow-fixture" /></div>
        <div className="composer-frame"><div className="studio-composer" data-test-input /></div>
      </div>);
    ` },
    outfile: 'fixture.js', bundle: true, write: false, format: 'esm', platform: 'browser', jsx: 'automatic',
    define: { 'process.env.NODE_ENV': '"production"' },
  });
  const { default: config } = await import(pathToFileURL(path.join(desktop, 'postcss.config.js')).href);
  const source = path.join(desktop, 'src/styles.css');
  const css = (await require('postcss')(config.plugins).process(fs.readFileSync(source, 'utf8').replace(/^@import[^;]+;/gm, ''), { from: source })).css;
  const js = bundle.outputFiles.find(file => file.path.endsWith('.js')).text.replace(/<\/script/gi, '<\\/script');
  const html = `<!doctype html><html><head><meta charset="utf-8"><style>
    :root { --theme-bg:#fff; --theme-fg:#26282d; --theme-text-secondary:#5b6069; --theme-hover:#f5f5f6; --theme-border:#e8e8eb; --theme-elevated:#fff; }
    #root { width:100%; padding:24px 0; font-family:'Segoe UI',sans-serif; }
    [data-test-composer] { width: min(100%, 752px); margin: 0 auto; }
    [data-test-input] { height: 96px; border: 1px solid var(--theme-border); border-radius: 24px; background: var(--theme-elevated); }
    </style><style>${css}</style></head><body><div id="root"></div><script type="module">${js}</script></body></html>`;
  fs.writeFileSync(path.join(output, 'index.html'), html);
  const browser = await chromium.launch({ channel: 'msedge', headless: true });
  const results = [], errors = [];
  try {
    const page = await browser.newPage();
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(pathToFileURL(path.join(output, 'index.html')).href);
    await page.locator('.follow-up-row').first().waitFor();
    for (const width of [360, 896]) {
      await page.setViewportSize({ width, height: 480 });
      for (const [state, kind, count] of [['dispatching', 'short', 2], ['dispatching', 'long', 2], ['queued', 'long', 8]]) {
        const text = kind === 'long' ? '这是一条非常长的排队消息'.repeat(80) + 'https://example.com/' + 'x'.repeat(2048) : 'short message';
        await page.evaluate(({ state, text, count }) => window.setQueueFixture(state, text, count), { state, text, count });
        await page.waitForFunction(count => document.querySelectorAll('.follow-up-row').length === count, count);
        // Freeze a real animation phase so the regression is deterministic.
        await page.locator('.follow-up-row .animate-spin').evaluateAll(nodes => nodes.forEach(node => { node.style.animation = 'none'; node.style.transform = 'rotate(45deg)'; }));
        const metrics = await page.locator('.follow-up-rows').evaluate(node => {
          const text = node.querySelector('.truncate'), style = getComputedStyle(text);
          return { width: node.clientWidth, scrollWidth: node.scrollWidth, height: node.clientHeight, scrollHeight: node.scrollHeight,
            overflowX: getComputedStyle(node).overflowX, rowHeight: node.firstElementChild.getBoundingClientRect().height,
            textWidth: text.clientWidth, textScrollWidth: text.scrollWidth, textOverflow: style.textOverflow, whiteSpace: style.whiteSpace };
        });
        const attachment = await page.evaluate(() => {
          const queue = document.querySelector('[data-follow-up-strip]').getBoundingClientRect();
          const input = document.querySelector('[data-test-input]').getBoundingClientRect();
          return { queueInputGap: input.top - queue.bottom, queueLeft: queue.left, inputLeft: input.left,
            queueWidth: queue.width, inputWidth: input.width, inputTopRadius: getComputedStyle(document.querySelector('[data-test-input]')).borderTopLeftRadius };
        });
        results.push({ viewport: width, state, kind, count, ...metrics, ...attachment });
        await page.locator('[data-follow-up-strip]').screenshot({ path: path.join(output, `${width}-${state}-${kind}.png`) });
        if (count === 8) {
          const list = page.locator('.follow-up-rows');
          await list.hover(); await page.mouse.wheel(0, 400);
          await page.waitForFunction(() => { const node = document.querySelector('.follow-up-rows'); return node.scrollTop >= node.scrollHeight - node.clientHeight - 1; });
        }
      }
    }
    fs.writeFileSync(path.join(output, 'evidence.json'), JSON.stringify({ results, errors }, null, 2));
    assert.deepEqual(errors, []);
    for (const result of results) {
      assert.equal(result.scrollWidth, result.width, `horizontal overflow: ${JSON.stringify(result)}`);
      assert.equal(result.overflowX, 'hidden');
      assert.equal(result.rowHeight, 28);
      assert(result.queueInputGap >= -2 && result.queueInputGap <= 1, `queue detached from composer: ${JSON.stringify(result)}`);
      assert(Math.abs(result.queueLeft - result.inputLeft) <= 1, `queue width origin drift: ${JSON.stringify(result)}`);
      assert(Math.abs(result.queueWidth - result.inputWidth) <= 1, `queue width drift: ${JSON.stringify(result)}`);
      assert.equal(result.inputTopRadius, '0px');
      if (result.kind === 'long') { assert(result.textScrollWidth > result.textWidth); assert.equal(result.textOverflow, 'ellipsis'); assert.equal(result.whiteSpace, 'nowrap'); }
      if (result.count === 8) { assert.equal(result.height, 112); assert.equal(result.scrollHeight, 224); }
    }
    console.log(`PASS ${results.length} production-component cases: no horizontal overflow, long-text ellipsis, 28px rows and vertical wheel scrolling`);
  } finally { await browser.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
