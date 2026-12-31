const assert = require('node:assert/strict');
const fs = require('node:fs');
const { expandTable, tableCopied } = require('../src/locales/zh.json').markdown;
const path = require('node:path');
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || 'playwright');

async function main() {
  const root = path.resolve(__dirname, '..');
  const output = path.join(root, 'target/markdown-table');
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, 'index.html'), '<!doctype html><html><head><meta charset="UTF-8"></head><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output, 'fixture.tsx'), `
    import React from 'react'; import { createRoot } from 'react-dom/client';
    import '/src/styles.css'; import '/src/i18n';
    import { BasicMarkdownText } from '/src/components/BasicMarkdownText';
    import { MathMarkdownText } from '/src/components/MathMarkdownText';
    import { MarkdownText } from '/src/components/MarkdownText';
    const table = ${JSON.stringify('| 指标 | 结果 | 统计口径 |\n| :--- | ---: | :--- |\n| 消息定义 | **36** | 具体消息与通用 `S*F0` |\n| 报告模板 | 12 | [官方资料](https://example.com/spec) |')};
    function App() { const [text, setText] = React.useState(table); const [math,setMath] = React.useState(false);
      const [stream,setStream] = React.useState(null);
      window.__stream = setStream;
      if (stream !== null) return <MarkdownText text={stream} streaming />;
      window.__appendTable = () => setText(table + '\\n| 后续输出 | 47 | 流式更新 |');
      window.__setTableText = setText;window.__enableMath = () => setMath(true);
      const Renderer = math ? MathMarkdownText : BasicMarkdownText;
      return <div style={{ width: 620, padding: 24 }}><Renderer text={'前文说明\\n\\n' + text + '\\n\\n后文说明'} /></div>; }
    createRoot(document.getElementById('root')!).render(<App />);
  `);
  const { createServer } = await import('vite');
  const server = await createServer({ root, configFile:false, cacheDir:path.join(output,'.vite'),
    optimizeDeps:{entries:[path.join(output,'index.html')]},
    server:{ host:'127.0.0.1', port:0, watch:null } });
  let browser; const errors = [];
  try {
    await server.listen();
    const executablePath = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean).map(dir => path.join(dir,'Microsoft/Edge/Application/msedge.exe')).find(file => fs.existsSync(file));
    browser = await chromium.launch({ headless:true, ...(executablePath ? { executablePath } : {}) });
    const page = await browser.newPage({ viewport:{ width:1100,height:780 } });
    page.setDefaultTimeout(60000);
    page.on('pageerror', e => errors.push(e.message));
    await page.addInitScript(() => {
      window.__copied = [];
      Object.defineProperty(navigator,'clipboard',{ configurable:true, value:{ write:async items => {
        window.__copied = await Promise.all(items.map(async item => Object.fromEntries(await Promise.all(item.types.map(async type => [type,await (await item.getType(type)).text()])))));
      } } });
    });
    await page.goto(server.resolvedUrls.local[0] + 'target/markdown-table/index.html');
    await page.getByRole('table').waitFor();
    await page.getByRole('table').evaluate(table => table.setAttribute('onclick','ignored-fixture-attribute'));
    await page.getByRole('button',{ name:'复制表格',exact:true }).click({ timeout:5000 });
    await page.waitForFunction(() => window.__copied.length);
    const copied = await page.evaluate(() => window.__copied[0]);
    assert.equal(copied['text/plain'], '| 指标 | 结果 | 统计口径 |\n| :--- | ---: | :--- |\n| 消息定义 | **36** | 具体消息与通用 `S*F0` |\n| 报告模板 | 12 | [官方资料](https://example.com/spec) |');
    assert.match(copied['text/html'], /<table[ >]/);
    assert.match(copied['text/html'], /font-weight:\s*(700|bold)/);
    assert.match(copied['text/html'], /text-align:\s*right/);
    assert.match(copied['text/html'], /background-color:/);
    const copiedStyles = await page.evaluate(html => {
      const copy = new DOMParser().parseFromString(html, 'text/html');
      return { border:copy.querySelector('th').style.borderBottomWidth, color:copy.querySelector('table').style.color };
    },copied['text/html']);
    assert.equal(copiedStyles.border,'1px');
    assert.match(copiedStyles.color,/^rgba?\(/);
    assert.match(copied['text/html'], /<code style=/);
    assert.match(copied['text/html'], /href="https:\/\/example.com\/spec"/);
    assert.ok(!/onclick=/.test(copied['text/html']));
    assert.ok(!/class=|data-|复制表格|展开表格/.test(copied['text/html']), 'clipboard must be self-contained table HTML');
    await page.getByRole('button',{ name:expandTable,exact:true }).click();
    const modal = page.getByRole('dialog',{ name:'表格预览',exact:true });
    await modal.waitFor();
    assert.equal(await modal.getByRole('table').count(),1);
    assert.equal(await modal.getByRole('button',{ name:'关闭表格预览',exact:true }).evaluate(element => element === document.activeElement),true);
    await modal.getByRole('link').focus();
    await page.keyboard.press('Tab');
    assert.equal(await modal.getByRole('button',{name:'复制表格',exact:true}).evaluate(element => element === document.activeElement),true);
    await page.evaluate(() => window.__appendTable());
    await modal.getByRole('cell',{ name:'后续输出',exact:true }).waitFor();
    await modal.getByRole('button',{ name:'复制表格',exact:true }).click();
    await page.waitForFunction(() => window.__copied[0]['text/plain'].includes('后续输出'));
    await page.screenshot({ path:path.join(output,'expanded.png') });
    await page.keyboard.press('Escape');
    await modal.waitFor({ state:'hidden' });
    assert.equal(await page.getByRole('button',{ name:expandTable,exact:true }).evaluate(element => element === document.activeElement),true);
    await page.setViewportSize({width:420,height:740});
    await page.getByRole('button',{name:expandTable,exact:true}).click();
    await modal.waitFor();
    const bounds = await modal.boundingBox();
    assert.ok(bounds.width <= 420 && bounds.height <= 740);
    await modal.getByRole('button',{name:'关闭表格预览',exact:true}).click();
    await page.evaluate(() => {
      window.__legacy = null;
      Object.defineProperty(navigator,'clipboard',{ configurable:true,value:undefined });
      document.execCommand = command => { const event = new Event('copy',{cancelable:true});
        Object.defineProperty(event,'clipboardData',{value:{setData:(type,value) => { (window.__legacy ??= {})[type]=value; }}});
        document.dispatchEvent(event); return command === 'copy'; };
    });
    await page.getByRole('button',{name:'复制表格',exact:true}).click();
    await page.waitForFunction(() => !!window.__legacy?.['text/html']);
    assert.equal(await page.evaluate(() => window.__legacy['text/plain'].includes('后续输出')),true);
    assert.equal(await page.evaluate(() => window.__legacy['text/plain'].startsWith('| 指标 |')),true);
    await page.evaluate(() => {
      window.__legacy = null;
      Object.defineProperty(navigator,'clipboard',{configurable:true,value:{write:async () => { throw Error('fixture native clipboard rejected'); }}});
    });
    await page.getByRole('button',{name:'复制表格',exact:true}).click();
    await page.waitForFunction(() => !!window.__legacy?.['text/html']);
    await page.getByRole('button',{name:expandTable,exact:true}).click();
    await modal.waitFor();
    await page.mouse.click(2,2);
    await modal.waitFor({state:'hidden'});
    await page.evaluate(() => { document.execCommand = () => false; });
    await page.getByRole('button',{name:'复制表格',exact:true}).click();
    await page.getByRole('status').filter({hasText:'复制失败'}).waitFor();
    await page.evaluate(() => {
      Object.defineProperty(navigator,'clipboard',{configurable:true,value:{
        write:async()=>{throw Error('HTML clipboard unavailable')},
        writeText:async value=>{window.__plainMarkdown=value},
      }});
    });
    await page.getByRole('button',{name:'复制表格',exact:true}).click();
    await page.waitForFunction(()=>window.__plainMarkdown?.startsWith('| 指标 |'));
    await page.getByRole('status').filter({hasText:tableCopied}).waitFor();
    await page.evaluate(() => {
      Object.defineProperty(navigator,'clipboard',{configurable:true,value:{write:async items=>{
        window.__copied=await Promise.all(items.map(async item=>Object.fromEntries(await Promise.all(item.types.map(async type=>[type,await(await item.getType(type)).text()])))));
      }}});
    });
    const second='| 项目 | 内容 |\n| --- | --- |\n| 转义分隔符 | a\\|b、**加粗**、*强调*、`code` |';
    await page.evaluate(second=>window.__setTableText('| 首表 |\n| --- |\n| 第一张表 |\n\n'+second),second);
    await page.getByRole('button',{name:'复制表格',exact:true}).nth(1).click();
    await page.waitForFunction(expected=>window.__copied[0]['text/plain']===expected,second);
    await page.evaluate(()=>window.__enableMath());
    await page.getByRole('table').nth(1).waitFor();
    await page.evaluate(()=>{window.__copied=[]});
    await page.getByRole('button',{name:'复制表格',exact:true}).nth(1).click();
    await page.waitForFunction(expected=>window.__copied[0]?.['text/plain']===expected,second);
    const large = '| Name | Value |\n| --- | ---: |\n' + Array.from({length:96},(_,i)=>`| row${i} | **${i}** |`).join('\n');
    await page.evaluate(value=>window.__stream(value),large);
    await page.getByText('row95',{exact:true}).waitFor();
    assert.equal(await page.locator('table thead').count(),1);
    const firstRow = await page.locator('tbody tr').first().elementHandle();
    const next = large + '\n| last | 96 |';
    await page.evaluate(value=>window.__stream(value),next);
    await page.getByText('last',{exact:true}).waitFor();
    assert.ok(await firstRow.evaluate(row=>row.isConnected));
    assert.equal(await page.locator('table tbody tr').count(),97);
    await page.getByRole('button',{name:'复制表格',exact:true}).click();
    await page.waitForFunction(expected=>window.__copied[0]?.['text/plain']===expected,next);
    await page.getByRole('button',{name:expandTable}).click();
    await page.getByRole('dialog').getByText('row95',{exact:true}).waitFor();
    await page.keyboard.press('Escape');
    assert.deepEqual(errors,[]);
    console.log('PASS: styled HTML + original Markdown clipboard, expanded live table, Escape/focus, responsive viewport, rich fallback/error');
  } finally { await browser?.close(); await server.close(); }
}
main().catch(error => { console.error(error); process.exitCode=1; });
