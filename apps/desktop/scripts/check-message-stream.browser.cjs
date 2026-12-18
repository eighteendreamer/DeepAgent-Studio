// Isolated Vite + actual React message rendering. No user DB or provider calls.
const assert = require('node:assert/strict');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require(process.env.DEEPAGENT_TEST_PLAYWRIGHT || 'playwright');

(async () => {
  const { createServer } = await import('vite');
  const root = path.resolve(__dirname, '..');
  const server = await createServer({ root, configFile: path.join(root, 'vite.config.ts'),
    plugins: process.argv.includes('--baseline') ? [{ name: 'original-message-motion', enforce: 'pre',
      load(id) {
        const file = path.relative(path.resolve(root, '../..'), id).replace(/\\/g, '/');
        if (['apps/desktop/src/components/chat-timeline/MessageBubble.tsx', 'apps/desktop/src/components/ui/useMessageEditMotion.ts'].includes(file))
          return execFileSync('git', ['show', `HEAD:${file}`], { cwd: root, encoding: 'utf8' });
      },
    }] : [],
    cacheDir: path.join(root, 'node_modules/.vite-message-stream'), logLevel: 'error',
    optimizeDeps: { entries: ['scripts/message-stream-verification.html'], include: ['prismjs'] },
    server: { host: '127.0.0.1', port: 0, strictPort: false, open: false, watch: null } });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({ headless: true, channel: 'msedge' });
    const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/scripts/message-stream-verification.html`);
    await page.locator('[data-user-message-id]').waitFor();
    await page.waitForFunction(() => document.querySelector('[data-message-edit-shell]')?.dataset.editAnimating === 'false');
    const streamed = await page.evaluate(async () => {
      const frames = [];
      let answer = '';
      for (let chunk = 1; chunk <= 90; chunk++) {
        answer += `正文${chunk} `;
        window.messageSnapshot({ chunk, text: '你好', answer, settled: false });
        await new Promise(resolve => setTimeout(resolve, 33));
        const shell = document.querySelector('[data-message-edit-shell]');
        const bubble = document.querySelector('[data-user-message-id]');
        frames.push({ chunk: Number(document.querySelector('[data-stream-chunk]').dataset.streamChunk),
          animating: shell.dataset.editAnimating, height: shell.getBoundingClientRect().height,
          contentHeight: bubble.getBoundingClientRect().height,
          painted: document.querySelector('[data-app-surface="copy"]')?.textContent.includes(`正文${chunk} `) });
      }
      return frames;
    });
    assert(streamed.every(frame => frame.animating === 'false'), 'streaming must not restart edit/close animations');
    assert(streamed.every(frame => Math.abs(frame.height - frame.contentHeight) <= 1), 'short messages must keep their content height');
    assert(streamed.filter(frame => frame.painted).length >= 85, 'incoming increments must appear throughout the stream');
    // Actual content changes are observed even without changing the animation dependency.
    await page.evaluate(() => window.messageSnapshot({ chunk: 91, text: '很长的消息。'.repeat(200), answer: '完成', settled: true }));
    await page.waitForFunction(() => {
      const shell = document.querySelector('[data-message-edit-shell]');
      const bubble = document.querySelector('[data-user-message-id]');
      return shell.getBoundingClientRect().height > 100 && Math.abs(shell.getBoundingClientRect().height - bubble.getBoundingClientRect().height) <= 1;
    });
    await page.getByRole('button', { name: '编辑', exact: true }).click();
    await page.getByRole('button', { name: '取消', exact: true }).click();
    await page.waitForFunction(() => document.querySelector('[data-message-edit-shell]')?.dataset.editAnimating === 'false');
    const update = (answer, settled = false) => page.evaluate(({answer, settled}) =>
      window.messageSnapshot({chunk:92, text:'fixture', answer, settled}), {answer, settled});
    const code = 'const example = "<img onerror=bad>";';
    const prefix = '```typescript\n' + code;
    const surface = page.locator('.markdown-code-surface code');
    await update(prefix);
    await surface.waitFor();
    assert.equal(await surface.textContent(), code);
    assert.equal(await surface.locator('.token').count(), 0);
    await update(prefix + '\n```\n\n**first**');
    await surface.locator('.token.keyword').waitFor();
    const token = await surface.locator('.token.keyword').elementHandle();
    await update(prefix + '\n```\n\n**first** and more');
    await page.getByText(/and more/).first().waitFor();
    assert.ok(await token.evaluate(node => node.isConnected), 'completed fence must retain its DOM');
    assert.equal(await surface.locator('img').count(), 0);
    await update('```rust\nlet n = 7;\n```', true);
    await surface.locator('.token.keyword').waitFor();
    await page.waitForFunction(() => document.querySelector('.markdown-code-surface code')?.textContent === 'let n = 7;');
    await update('**replacement**', true);
    await page.getByText('replacement',{exact:true}).waitFor();
    assert.equal(await surface.count(),0,'a rewind removes all stale code');
    assert.deepEqual(errors, []);
    console.log(JSON.stringify({ samples: streamed.length, painted: streamed.filter(frame => frame.painted).length,
      heightRange: [Math.min(...streamed.map(frame => frame.height)), Math.max(...streamed.map(frame => frame.height))], pageErrors: errors }));
  } finally { await browser?.close(); await server.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
