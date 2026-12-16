// Real React composer + remote routing; synthetic clipboard and loopback-only mocks.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || 'playwright');

async function main() {
  const root = path.resolve(__dirname, '..');
  const output = path.join(root, 'target/remote-media');
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, 'index.html'), '<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output, 'fixture.tsx'), `
    import React from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css'; import '/src/i18n';
    import { RemoteChatPanel } from '/src/components/remote/RemoteChatPanel';
    import { MessageSendMotionContext } from '/src/components/ui/MessageSendMotionContext';
    import { MessageSendMotion } from '/src/components/ui/messageSendMotion';
    import { ProcessToolRow } from '/src/components/chat-timeline/ProcessToolRow';
    const terminal = { prepareForAi: async () => ({ version: 2, context: 'fixture terminal',
      session: { sessionId: 'ssh:fixture:visible', runId: 'ui-fixture', backend: 'ssh' },
      lease: { leaseId: 'fixture', holder: 'runtime' }, bracketedPaste: true }), returnControl: async () => {} };
    const raw = '\\x1b[7msu - postgres\\x1b[27m\\x1b[A\\x1b[C\\x1b[?2004l\\r\\n\\x1b]0;hidden-title\\x07服务已停止🙂\\r\\n';
    createRoot(document.getElementById('root')!).render(<div style={{ display: 'flex', height: 700, width: 1100 }}>
      <div data-history style={{ width: 420, padding: 16 }}><ProcessToolRow tool={{ call_id: 'legacy', name: 'bash', args: '{"command":"down"}', status: 'ok', output: { stdout: raw } }} /></div>
      <div data-panel style={{ width: 340 }}><MessageSendMotionContext.Provider value={new MessageSendMotion()}>
        <RemoteChatPanel connected connectionId="fixture" terminal={terminal} onClose={() => {}} />
      </MessageSendMotionContext.Provider></div>
    </div>);
  `);
  const { createServer } = await import('vite');
  const server = await createServer({ root, configFile: false, optimizeDeps: { entries: ['target/remote-media/index.html'] }, plugins: [{
    name: 'remote-media-fixture', enforce: 'pre',
    resolveId(id) { if (id === '@tauri-apps/api/event') return '\0fixture-events'; },
    load(id) {
      if (id === '\0fixture-events') return `export async function listen(name, fn) { window.__media.listeners[name] = fn; return () => delete window.__media.listeners[name]; }`;
      if (id.replaceAll('\\', '/') === path.join(root, 'src/hooks/useComposerModelSettings.ts').replaceAll('\\', '/')) {
        return `const model = { id:'fixture', label:'Fixture vision', providerLabel:'Loopback', thinkingLevels:[], thinkingDistinct:[], thinkingDisable:true, contextWindow:32000 };
          const models = [model, ...Array.from({length:12}, (_,i) => ({...model, id:'item-'+i, label:'Fixture model '+i}))];
          export function useComposerModelSettings() { return { modelOptions:models, activeModelOptions:models, selectedModel:'fixture', selectedThinking:null, switching:false, chooseModel(){}, chooseThinking(){} }; }`;
      }
    },
  }], server: { host: '127.0.0.1', port: 0, watch: { ignored: ['**/target/**', '**/src-tauri/**'] } } });
  let browser;
  const errors = [];
  try {
    await server.listen();
    const executablePath = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean)
      .map(dir => path.join(dir, 'Microsoft/Edge/Application/msedge.exe')).find(file => fs.existsSync(file));
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    const page = await browser.newPage({ viewport: { width: 1140, height: 740 } });
    page.on('pageerror', error => errors.push(error.message));
    await page.addInitScript(() => {
      window.__media = { calls: [], listeners: {}, pendingIngest: null };
      window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
        window.__media.calls.push({ command, args });
        if (command === 'get_active_permission_preset') return window.__media.preset ?? 'default';
        if (command === 'get_permission_preset_visibility') return { default_enabled:true,auto_review_enabled:true,full_access_enabled:true };
        if (command === 'set_active_permission_preset') { window.__media.preset=args.preset; return; }
        if (command === 'attachment_ingest') {
          await new Promise(resolve => { window.__media.pendingIngest = resolve; });
          return { ...args.input, status:'ready', original_path:'C:/fixture/paste.png', storage_dir:'C:/fixture', size_bytes:68, sha256:'fixture-sha' };
        }
        if (command === 'start_chat_v2') {
          setTimeout(() => window.__media.listeners['session://completed']?.({ payload: { run_id:args.runId, session_id:'fixture-chat', status:'completed' } }), 50);
          return { run_id:args.runId, session_id:'fixture-chat' };
        }
        if (command === 'attachment_remove') return true;
        throw Error('unexpected fixture command: ' + command);
      } };
    });
    await page.goto(server.resolvedUrls.local[0] + 'target/remote-media/index.html', {timeout:90000});
    const editor = page.getByRole('textbox', { name: '描述你想做什么…' });
    await editor.waitFor();
    await editor.focus();
    const panel = page.locator('[data-panel]');
    await panel.screenshot({path:path.join(output,'remote-composer.png')});
    await panel.getByRole('button',{name:'请求批准'}).click();
    await page.getByText('替我审批',{exact:true}).click();
    await page.waitForFunction(() => window.__media.preset === 'auto_review');
    await panel.getByRole('button',{name:'替我审批'}).waitFor();
    await panel.locator('[data-morph-panel]').waitFor({state:'detached'});
    const surface = panel.locator('[data-message-composer-surface]');
    const toolbar = panel.locator('.composer-toolbar');
    for (const width of [554, 280, 460, 340]) {
      await panel.evaluate((node, w) => node.style.width = w + 'px', width);
      await editor.focus();
      if (width === 554) await surface.screenshot({path:path.join(output,'remote-toolbar.png')});
      const layout = await toolbar.evaluate(el => {
        const box = selector => el.querySelector(selector).getBoundingClientRect();
        const left = box('.composer-primary-tools button');
        const model = box('.composer-model-tools button[aria-expanded]');
        const send = box('.composer-send-btn');
        return { inset:left.left-el.getBoundingClientRect().left, gap:send.left-model.right,
          overlap:left.right-model.left, overflow:el.scrollWidth-el.clientWidth };
      });
      for (const tools of ['model', 'primary']) {
        await toolbar.locator('.composer-' + tools + '-tools .morph-menu-compact button').click();
        const menu = panel.locator('[data-morph-panel][aria-hidden="false"]');
        await menu.waitFor();
        await page.waitForTimeout(700);
        const bounds = await panel.boundingBox(), popup = await menu.boundingBox();
        if (width === 554) await panel.screenshot({path:path.join(output,'remote-'+tools+'-open.png')});
        assert(popup.width > 160 && popup.x >= bounds.x && popup.x + popup.width <= bounds.x + bounds.width,
          tools+' menu clipped at '+width+'px');
        await page.keyboard.press('Escape');
        await panel.locator('[data-morph-panel]').waitFor({state:'detached'});
      }
      assert(layout.inset <= 1 && layout.gap >= 0 && layout.gap <= 10 && layout.overlap <= 0 && layout.overflow <= 1, JSON.stringify(layout));
      for (const focused of [false,true]) {
        if (focused) await editor.focus();
        else await editor.blur();
        await page.waitForTimeout(350);
        assert.equal(await surface.evaluate(el=>getComputedStyle(el).borderColor),'rgb(0, 0, 0)');
      }
    }
    await editor.evaluate(element => {
      const bytes = Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jZ1EAAAAASUVORK5CYII='), ch => ch.charCodeAt(0));
      const clipboardData = new DataTransfer();
      clipboardData.items.add(new File([bytes], 'screenshot.png', { type:'image/png' }));
      element.dispatchEvent(new ClipboardEvent('paste', { bubbles:true, cancelable:true, clipboardData }));
    });
    await page.waitForFunction(() => !!window.__media.pendingIngest);
    const send = page.getByRole('button', { name:'发送', exact:true });
    assert.equal(await send.isDisabled(), true, 'do not drop an image by submitting before ingest completes');
    await page.evaluate(() => window.__media.pendingIngest());
    await page.waitForFunction(() => document.querySelector('button[aria-label="发送"]')?.disabled === false);
    await page.screenshot({ path:path.join(output, 'pasted-image.png') });
    await send.click();
    await page.waitForFunction(() => window.__media.calls.some(call => call.command === 'start_chat_v2'));
    const call = await page.evaluate(() => window.__media.calls.find(call => call.command === 'start_chat_v2'));
    assert.equal(call.args.envMode, 'remote');
    assert.deepEqual(call.args.attachments.map(image => [image.type, image.path, image.media_type]), [['image', 'C:/fixture/paste.png', 'image/png']]);
    await page.getByRole('log').locator('img[alt="screenshot.png"]').waitFor();
    await page.locator('[data-history]').getByRole('button', { name:/运行命令/ }).click();
    const text = await page.locator('[data-history] [aria-label="标准输出"]').innerText();
    assert.equal(text.trim(), 'su - postgres\n服务已停止🙂');
    await editor.fill('这是测试消息');
    await page.waitForFunction(() => document.querySelector('button[aria-label="发送"]')?.disabled === false);
    await send.click();
    await page.getByRole('log').getByText('这是测试消息').waitFor();
    assert.equal(await editor.inputValue(), '');
    assert.equal(await page.locator('.message-send-flight-root').count(), 0, 'remote send left a text clone');
    await editor.evaluate(async element => {
      const source = window.__media.calls.find(call => call.command === 'attachment_ingest').args.input.data_url;
      const file = new File([await (await fetch(source)).blob()], 'items-only.png', { type:'image/png' });
      window.__media.pendingIngest = null;
      const event = new Event('paste', { bubbles:true, cancelable:true });
      Object.defineProperty(event, 'clipboardData', { value: { files:[], items:[{ kind:'file', getAsFile:() => file }], getData:() => '' } });
      element.dispatchEvent(event);
    });
    await page.waitForFunction(() => !!window.__media.pendingIngest);
    await page.evaluate(() => window.__media.pendingIngest());
    await page.waitForFunction(() => document.querySelector('button[aria-label="发送"]')?.disabled === false);
    assert.equal(await page.locator('img[alt="items-only.png"]').count(), 1, 'clipboard items work even when files is empty');
    await page.screenshot({ path:path.join(output, 'sent-image-clean-output.png') });
    assert.deepEqual(errors, []);
    console.log('PASS: clipboard files/items, image preview, ingest gating, image-only remote admission, user image history, clean legacy terminal output');
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
