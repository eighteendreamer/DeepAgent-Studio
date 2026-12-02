// Runs the real workspace, xterm and menus with an in-memory terminal transport.
// TERMINAL_PLAYWRIGHT may point at an existing Playwright package.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || 'playwright');

async function main() {
  const root = path.resolve(__dirname, '..');
  const output = path.join(root, 'target/terminal-workspace');
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, 'index.html'), `<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>`);
  fs.writeFileSync(path.join(output, 'fixture.tsx'), `
    import React from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css';
    import '/src/i18n';
    import { ThemeProvider } from '/src/theme/ThemeProvider';
    import { TerminalWorkspace } from '/src/components/terminal/TerminalWorkspace';
    const remote = new URLSearchParams(location.search).has('remote');
    createRoot(document.getElementById('root')!).render(<ThemeProvider>
      <div style={{ height: 500, width: 900, display: 'flex', flexDirection: 'column' }}>
        <div data-outer-header style={{ height: 32, flexShrink: 0 }}>Terminal</div>
        <div data-workspace style={{ flex: 1, minHeight: 0 }}><TerminalWorkspace
          mode={remote ? 'remote' : 'local'} connectionId={remote ? 'fixture' : null} connectionName="测试服务器"
          onActiveTerminal={handle => { window.__activeTerminal = handle; }} />
        </div>
      </div>
    </ThemeProvider>);
  `);
  const transport = `
    const fixture = window.__terminalFixture = { sessions: [], writes: [], closed: [], sizes: [] };
    const buffers = new Map(), wakes = new Map(), leases = new Map(), leaseListeners = new Map();
    export async function setWindowTranslucent() {}
    export async function sshStatus() { return { name: '测试服务器', username: 'fixture', host: '127.0.0.1', port: 22 }; }
    export async function sshRemoteProbe() { return { shell: '/bin/bash' }; }
    export async function terminalSessionOpen(runId, cols, rows, target) {
      const sessionId = 'fixture-' + (fixture.sessions.length + 1);
      const session = { sessionId, runId, cols, rows, backend: target.kind };
      fixture.sessions.push(session);
      const lease = { sessionId, runId, leaseId: sessionId, epoch: 1, holder: 'user' }; leases.set(sessionId, lease);
      return [session, lease];
    }
    export async function terminalSessionRead(session, cursor) {
      const text = '\\x1b]0;C:\\\\WINDOWS\\\\System32\\\\WindowsPowerShell\\\\v1.0\\\\powershell.exe\\x07PS D:\\\\code> ';
      const bytes = new TextEncoder().encode(text + (buffers.get(session.sessionId) || ''));
      return { cursor: bytes.length, data: Array.from(bytes.slice(cursor)), truncated: false, eof: false };
    }
    export async function terminalSessionSubscribe(session, wake) { wakes.set(session.sessionId, wake); return () => wakes.delete(session.sessionId); }
    export async function terminalSessionWatchLease(session, onLease) { leaseListeners.set(session.sessionId, onLease); return () => leaseListeners.delete(session.sessionId); }
    export async function terminalSessionRelease(session, lease, holder) {
      if (leases.get(session.sessionId).leaseId !== lease.leaseId) throw Error('stale lease');
      const next = { ...lease, epoch: lease.epoch + 1, leaseId: session.sessionId + ':' + (lease.epoch + 1), holder };
      leases.set(session.sessionId, next); leaseListeners.get(session.sessionId)?.(next); return next;
    }
    export async function terminalSessionTakeover(session, holder) { return terminalSessionRelease(session, leases.get(session.sessionId), holder); }
    export async function terminalSessionWrite(session, lease, data) {
      fixture.writes.push({ id: session.sessionId, data });
      const encoded = data.match(/printf '%s' '([^']+)'/);
      const nonce = encoded && atob(encoded[1]).match(/deepagent;([a-f0-9-]+);/);
      if (nonce) {
        buffers.set(session.sessionId, (buffers.get(session.sessionId) || '') + '\\x1b]777;deepagent;' + nonce[1] + ';ready;bash\\x07\\x1b]777;deepagent;' + nonce[1] + ';prompt;0;L3RtcA==\\x07');
        wakes.get(session.sessionId)?.();
      }
    }
    export async function terminalSessionWriteBytes() {}
    export async function terminalSessionLock() {}
    export async function terminalSessionUnlock() {}
    export async function terminalSessionRenew() {}
    export async function terminalSessionResize(session, lease, cols, rows) { fixture.sizes.push({ id: session.sessionId, cols, rows }); }
    export async function terminalSessionClose(session) { fixture.closed.push(session.sessionId); }
  `;
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({
    root, configFile: false, cacheDir: path.join(output, 'vite-cache'),
    optimizeDeps: { entries: [path.join(output, 'index.html')] },
    plugins: [react(), { name: 'terminal-fixture-transport', enforce: 'pre',
      load(id) { if (id.replaceAll('\\', '/') === path.join(root, 'src/api.ts').replaceAll('\\', '/')) return transport; },
    }],
    server: { host: '127.0.0.1', port: 0, watch: { ignored: ['**/target/**', '**/src-tauri/**', '**/public/file-viewer/**'] } },
  });
  let browser;
  const results = [], errors = [];
  try {
    await server.listen();
    console.log('Fixture server ready');
    const executablePath = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean)
      .map(dir => path.join(dir, 'Microsoft/Edge/Application/msedge.exe')).find(file => fs.existsSync(file));
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    const page = await browser.newPage({ viewport: { width: 1000, height: 620 } });
    page.on('pageerror', error => errors.push(error.message));
    const url = server.resolvedUrls.local[0] + 'target/terminal-workspace/index.html';
    const visible = () => page.locator('[data-terminal-tab]:visible');
    async function checkGeometry(mode, split = false) {
      const metrics = await page.locator('[data-workspace]').evaluate(workspace => {
        const rect = workspace.getBoundingClientRect();
        return Array.from(workspace.querySelectorAll('[data-terminal-tab]')).filter(node => node.offsetHeight).map(node => {
          const box = node.getBoundingClientRect();
          return { top: box.top - rect.top, bottom: box.bottom - rect.top, height: box.height, containerHeight: rect.height };
        });
      });
      assert.equal(metrics.length, split ? 2 : 1);
      assert.equal(metrics[0].top, 0, 'terminal starts directly below the outer header');
      assert.equal(metrics.at(-1).bottom, metrics[0].containerHeight, 'terminal uses all remaining height');
      if (split) assert.equal(metrics[0].bottom, metrics[1].top, 'split panes have no reserved header gap');
      assert.equal(await page.locator('[data-workspace] button[aria-current="page"]').count(), 0);
      results.push({ mode, split, metrics });
    }
    for (const mode of ['local', 'remote']) {
      await page.goto(url + (mode === 'remote' ? '?remote=1' : ''));
      await page.waitForFunction(() => document.querySelector('.xterm-rows')?.textContent.includes('PS D:'));
      await checkGeometry(mode);
      await page.screenshot({ path: path.join(output, mode + '.png') });
      if (mode === 'remote') {
        const binding = await page.evaluate(() => window.__activeTerminal.prepareForAi());
        assert.equal(binding.lease.holder, 'runtime');
        assert.equal(binding.session.sessionId, 'fixture-1');
        await page.getByRole('button', { name: '接管终端', exact: true }).waitFor();
        await page.screenshot({ path: path.join(output, 'remote-ai-control.png') });
        const count = await page.evaluate(() => window.__terminalFixture.writes.length);
        await page.keyboard.type('blocked-input');
        assert.equal(await page.evaluate(() => window.__terminalFixture.writes.length), count);
        await page.getByRole('button', { name: '接管终端', exact: true }).click();
        await page.evaluate(() => window.__activeTerminal.send('user-resumed'));
        assert.equal(await page.evaluate(() => window.__terminalFixture.writes.at(-1).data), 'user-resumed');
        assert.equal(await page.evaluate(() => window.__terminalFixture.sessions.length), 1, 'AI borrowing creates no new terminal');
      }
      const firstId = await visible().getAttribute('data-terminal-tab');
      const openMenu = () => visible().first().click({ button: 'right', position: { x: 60, y: 60 } });
      await openMenu();
      await page.getByRole('menuitem', { name: '新建终端', exact: true }).click();
      await page.waitForFunction(() => window.__terminalFixture.sessions.length === 2);
      await checkGeometry(mode);
      const secondId = await visible().getAttribute('data-terminal-tab');
      assert.notEqual(firstId, secondId);
      await openMenu();
      const switchItems = page.locator('[role="menuitem"][draggable="true"]');
      assert.equal(await switchItems.count(), 2);
      await switchItems.first().click();
      assert.equal(await visible().getAttribute('data-terminal-tab'), firstId);
      await openMenu();
      await page.getByRole('menuitem', { name: '布局', exact: true }).click();
      await page.getByRole('button', { name: '向下分屏', exact: true }).click();
      await page.waitForFunction(() => window.__terminalFixture.sessions.length === 3);
      await checkGeometry(mode, true);
      await page.screenshot({ path: path.join(output, mode + '-split.png') });
      assert.equal(await page.locator('[data-terminal-tab]').count(), 3, 'existing terminals remain mounted');
      assert.equal(await page.evaluate(() => window.__terminalFixture.closed.length), 0, 'switching and splitting do not close sessions');
      await openMenu();
      await page.locator('[role="menuitem"][draggable="true"]').nth(1).dragTo(visible().nth(1), { targetPosition: { x: 700, y: 60 } });
      await page.keyboard.press('Escape');
      assert.equal(await visible().nth(1).getAttribute('data-terminal-tab'), secondId, 'menu entries can move a terminal into another pane');
      await checkGeometry(mode, true);
      await visible().nth(1).click({ button: 'right', position: { x: 60, y: 60 } });
      await page.getByRole('menuitem', { name: '关闭终端', exact: true }).click();
      await page.getByRole('dialog').getByRole('button', { name: '关闭终端', exact: true }).click();
      await page.waitForFunction(() => window.__terminalFixture.closed.length === 1);
      assert.equal(await page.locator('[data-terminal-tab]').count(), 2);
      await checkGeometry(mode, true);
    }
    assert.deepEqual(errors, []);
    fs.writeFileSync(path.join(output, 'results.json'), JSON.stringify({ results, errors }, null, 2));
    console.log('PASS: local/remote header removal, full-height layout, new/switch/split/move/close and stable sessions. Evidence: ' + output);
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
