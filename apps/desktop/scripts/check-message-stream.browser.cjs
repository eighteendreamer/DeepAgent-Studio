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
    // Prebundle the worker too. Discovering its Prism imports mid-stream reloads the fixture.
    optimizeDeps: { entries: ['scripts/message-stream-verification.html', 'src/components/highlightCode.worker.ts'], include: ['prismjs'] },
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
    await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', {
      configurable: true, value: { writeText: async text => { window.copiedText = text; } },
    }));
    const checkCopy = async (button, expected) => {
      await button.scrollIntoViewIfNeeded();
      const before = await button.boundingBox();
      await button.click();
      await button.locator('[data-copy-state="copied"]').waitFor();
      assert.equal(await page.evaluate(() => window.copiedText), expected);
      assert.deepEqual(await button.boundingBox(), before);
      const offset = await button.evaluate(el => {
        const box = el.getBoundingClientRect();
        const icon = el.querySelector('.copy-success svg').getBoundingClientRect();
        return Math.max(Math.abs(icon.x + icon.width / 2 - box.x - box.width / 2),
          Math.abs(icon.y + icon.height / 2 - box.y - box.height / 2));
      });
      assert.ok(offset <= 0.5, 'copy icon offset: ' + offset);
    };
    const actions = page.locator('[data-user-message-actions]');
    const userCopy = actions.getByRole('button', { name: '复制', exact: true });
    const edit = actions.getByRole('button', { name: '编辑消息', exact: true });
    const [bubble, copyBox, editBox, answer] = await Promise.all([
      page.locator('[data-user-message-id]'), userCopy, edit, page.locator('[data-app-surface="copy"]'),
    ].map(locator => locator.boundingBox()));
    assert.equal(copyBox.y - (bubble.y + bubble.height), 3);
    assert.equal(editBox.x - (copyBox.x + copyBox.width), 4);
    assert.equal(editBox.y, copyBox.y);
    assert.equal(editBox.x + editBox.width, bubble.x + bubble.width);
    assert.equal(answer.y - (editBox.y + editBox.height), 8);
    assert.deepEqual([copyBox.width, copyBox.height, editBox.width, editBox.height], [28, 28, 28, 28]);
    const expectActions = async (user, assistant) => {
      await page.waitForFunction(([user, assistant]) => {
        const question = document.querySelector('[data-user-message-actions]');
        const reply = document.querySelector('[aria-label="复制回答"]').parentElement;
        return getComputedStyle(question).opacity === String(user) && getComputedStyle(reply).opacity === String(assistant);
      }, [user, assistant], { timeout: 2500 });
    };
    await page.mouse.move(bubble.x - 20, bubble.y + 10);
    await expectActions(0, 0);
    await page.mouse.move(answer.x + 20, answer.y + 10);
    await expectActions(0, 1);
    await page.getByRole('button', { name: '复制回答', exact: true }).hover();
    await expectActions(0, 1);
    await page.mouse.move(bubble.x + 20, bubble.y + 10);
    await expectActions(1, 0);
    await page.mouse.move(copyBox.x + 10, copyBox.y - 1);
    await expectActions(1, 0);
    assert.deepEqual(await page.locator('[data-app-surface="copy"]').boundingBox(), answer);
    // Finishing the stream enables Edit. Both triggers must still update the shared hint.
    let firstHint;
    for (const [button, label] of [[userCopy, '复制'], [edit, '编辑消息'], [userCopy, '复制']]) {
      if (firstHint) await page.mouse.move(editBox.x - 2, editBox.y + editBox.height / 2);
      await button.hover();
      const hint = page.locator('[data-slot="hover-card-content"]:visible').filter({ hasText: label });
      await hint.waitFor({ timeout: 3000 });
      firstHint ??= await hint.elementHandle();
      assert.ok(await hint.evaluate((el, first) => el === first, firstHint), 'crossing the gap must not reopen the hint');
      const box = await hint.boundingBox();
      assert.ok(box.x + box.width <= copyBox.x && box.y + box.height <= answer.y,
        'user action hints must stay clear of both buttons and the reply');
    }
    await checkCopy(userCopy, '很长的消息。'.repeat(200));
    await page.mouse.move(1, 1);
    await expectActions(0, 0);
    await page.keyboard.press('Tab');
    await expectActions(1, 0);
    assert.ok(await edit.evaluate(el => document.activeElement === el && getComputedStyle(el, '::before').outlineWidth === '2px'),
      'Tab should move focus from Copy to Edit with a visible outline');
    const tint = await page.locator('[data-user-message-id]').evaluate(el => getComputedStyle(el).backgroundColor);
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => document.querySelector('[data-message-edit-shell][data-state="open"]')?.dataset.editAnimating === 'false');
    const editColors = await page.locator('[data-message-edit-shell]').evaluate(shell =>
      [shell, shell.querySelector('[aria-hidden="false"]')].map(el => getComputedStyle(el).backgroundColor));
    assert.deepEqual(editColors, [tint, 'rgba(0, 0, 0, 0)'], 'editing must keep the original bubble tint without a second fill');
    assert.equal(await page.locator('[data-message-edit-shell]').evaluate(el => getComputedStyle(el).boxShadow), 'none',
      'the inline editor must stay flat like the resting message');
    await page.getByRole('button', { name: '取消', exact: true }).click();
    await page.waitForFunction(() => document.querySelector('[data-message-edit-shell]')?.dataset.editAnimating === 'false');
    const update = (answer, settled = false) => page.evaluate(({answer, settled}) =>
      window.messageSnapshot({chunk:92, text:'fixture', answer, settled}), {answer, settled});
    const code = 'const example = "<img onerror=bad>";';
    const prefix = '```typescript\n' + code;
    const surface = page.locator('.markdown-code-surface code');
    const copyCode = expected => checkCopy(page.locator('.markdown-code-surface [data-slot="code-block-copy-button"]'), expected);
    await update(prefix);
    await surface.waitFor();
    assert.equal(await surface.textContent(), code);
    assert.equal(await surface.locator('.token').count(), 0);
    await copyCode(code);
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
    await copyCode('let n = 7;');
    await update('**replacement**', true);
    await page.getByText('replacement',{exact:true}).waitFor();
    assert.equal(await surface.count(),0,'a rewind removes all stale code');
    assert.deepEqual(errors, []);
    console.log(JSON.stringify({ samples: streamed.length, painted: streamed.filter(frame => frame.painted).length,
      heightRange: [Math.min(...streamed.map(frame => frame.height)), Math.max(...streamed.map(frame => frame.height))], pageErrors: errors }));
  } finally { await browser?.close(); await server.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
