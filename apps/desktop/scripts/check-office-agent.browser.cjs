// Render the actual DOCX/XLSX produced by office_agent_acceptance.rs.
// Only Tauri IPC/asset transport is replaced; extraction DTOs come from Rust.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = path.resolve(__dirname, '../target/office-agent-ui');
const artifacts = path.resolve(__dirname, '../../../target/office-agent-acceptance');
fs.mkdirSync(output, { recursive: true });
const previews = Object.fromEntries(['report.docx', 'data.xlsx'].map(name => [name, JSON.parse(fs.readFileSync(path.join(artifacts, name + '.json'), 'utf8'))]));
fs.writeFileSync(path.join(output, 'fixture.html'), `<!doctype html><html><head><meta charset="utf-8"></head><body><div id="root"></div><script type="module" src="./entry.tsx?run=${Date.now()}"></script></body></html>`);
fs.writeFileSync(path.join(output, 'entry.tsx'), `
import React,{useState} from 'react';
import {createRoot} from 'react-dom/client';
import {mockIPC,mockWindows,mockConvertFileSrc} from '@tauri-apps/api/mocks';
import '/src/i18n';import '/src/icons';import '/src/styles.css';
import {FilePreviewPlugin} from '/src/components/plugins/FilePreviewPlugin';
mockWindows('main');mockConvertFileSrc('windows');
const previews=${JSON.stringify(previews)};
mockIPC(async(command,args)=>{if(command==='preview_open_file') return previews[args.path.split(/[\\\\/]/).at(-1)];return null;});
function Fixture(){const [name,setName]=useState('report.docx');return <div style={{height:'100vh'}}><nav><button onClick={()=>setName('report.docx')}>Word</button><button onClick={()=>setName('data.xlsx')}>Excel</button></nav><div style={{height:'calc(100vh - 30px)'}}><FilePreviewPlugin initialPath={previews[name].metadata.path}/></div></div>}
createRoot(document.getElementById('root')).render(<Fixture/>);
`);
async function main() {
  const browser = await chromium.launch({ headless: true, channel: 'msedge' });
  try {
    const page = await browser.newPage({ viewport: { width: 1000, height: 820 } });
    const errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    await page.route('http://asset.localhost/**', route => {
      const requested = decodeURIComponent(new URL(route.request().url()).pathname.slice(1));
      const name = requested.split(/[\\/]/).at(-1);
      if (!Object.hasOwn(previews, name)) return route.abort();
      return route.fulfill({ status: 200, body: fs.readFileSync(path.join(artifacts, name)), headers: { 'access-control-allow-origin': '*', 'content-type': 'application/octet-stream' } });
    });
    await page.goto((process.env.DESKTOP_UI_URL || 'http://127.0.0.1:1420') + '/target/office-agent-ui/fixture.html');
    await page.getByText('Office 验收', { exact: true }).waitFor({ timeout: 60000 });
    await page.screenshot({ path: path.join(output, 'word.png') });
    await page.getByRole('button', { name: 'Excel', exact: true }).click();
    await page.getByText('销售', { exact: true }).waitFor({ timeout: 60000 });
    await page.locator('canvas').waitFor();
    await page.waitForFunction(() => {
      const canvas = document.querySelector('canvas');
      if (!canvas || canvas.width < 100 || canvas.height < 100) return false;
      const pixels = canvas.getContext('2d').getImageData(0, 0, canvas.width, Math.min(canvas.height, 300)).data;
      let dark = 0;
      for (let i = 0; i < pixels.length; i += 4) if (pixels[i] < 100 && pixels[i + 1] < 100 && pixels[i + 2] < 100 && pixels[i + 3] > 0) dark++;
      return dark > 100;
    });
    await page.screenshot({ path: path.join(output, 'excel.png') });
    await page.getByText('备注', { exact: true }).click();
    await page.getByText(/共 1 行，1 列/).waitFor();
    await page.screenshot({ path: path.join(output, 'excel-second-sheet.png') });
    assert.deepEqual(errors, []);
    fs.writeFileSync(path.join(output, 'result.json'), JSON.stringify({ actualDocxRendered: true, actualXlsxRendered: true, secondSheetSwitch: true, pageErrors: errors, nativeAssetTransport: false }, null, 2));
    console.log('Office Agent actual DOCX and XLSX UI rendering passed');
  } finally { await browser.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
