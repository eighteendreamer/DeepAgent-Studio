// Exercises the real file workspace with a deterministic Tauri boundary fixture.
// FILES_WORKSPACE_PLAYWRIGHT can point to an existing Playwright package.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || 'playwright');

async function main() {
  const root = path.resolve(__dirname, '..');
  const output = path.join(root, 'target/files-workspace');
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, 'index.html'), '<!doctype html><html><head><meta charset="UTF-8"></head><body style="margin:0"><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(output, 'fixture.tsx'), `
    import React, { useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import '/src/styles.css';
    import i18n from '/src/i18n';
    import { ThemeProvider, useThemeContext } from '/src/theme/ThemeProvider';
    import { FilesPlugin } from '/src/components/plugins/FilesPlugin';
    i18n.changeLanguage('zh');
    window.setLanguage = language => i18n.changeLanguage(language).then(() => {});
    function Fixture() {
      const [project, setProject] = useState(null);
      const theme = useThemeContext();
      window.__switchProject = setProject;
      window.__setTheme = mode => theme.setMode(mode);
      window.__setPalette = patch => theme.updateWorkingPalette(theme.activeVariant, patch);
      window.__setWallpaper = enabled => {
        const canvas = document.createElement('canvas');
        canvas.width = 900; canvas.height = 700;
        const context = canvas.getContext('2d');
        const gradient = context.createLinearGradient(0, 0, 900, 700);
        gradient.addColorStop(0, '#87b5db'); gradient.addColorStop(.5, '#d6bce7'); gradient.addColorStop(1, '#8dc9bd');
        context.fillStyle = gradient; context.fillRect(0, 0, 900, 700);
        context.fillStyle = '#608ab2'; context.beginPath(); context.arc(720, 180, 160, 0, Math.PI * 2); context.fill();
        theme.updatePreferences({ backgroundImage: enabled ? { dataUrl: canvas.toDataURL('image/png'), name: 'fixture.png' } : null, backgroundStrength: 75 });
      };
      return <div style={{ height: '100vh', width: '100vw' }}><FilesPlugin projectPath={project} /></div>;
    }
    createRoot(document.getElementById('root')!).render(<ThemeProvider><Fixture /></ThemeProvider>);
  `);
  const transport = `
    const root = 'D:\\\\fixture-project';
    const join = rel => root + '\\\\' + rel.replaceAll('/', '\\\\');
    const entry = (rel, is_dir = false) => ({ path: join(rel), name: rel.split('/').at(-1), rel_path: rel.replaceAll('/', '\\\\'), is_dir, size_bytes: is_dir ? null : 320, ext: is_dir ? '' : rel.split('.').at(-1) });
    const directories = {
      [root]: [entry('src', true), entry('empty', true), entry('blocked', true), entry('slow', true), entry('Cargo.toml'), entry('README.md'), entry('diagram.svg'), entry('data.csv')],
      [join('src')]: [entry('src/lib', true), entry('src/main.rs')],
      [join('src/lib')]: [entry('src/lib/parser', true)],
      [join('src/lib/parser')]: [entry('src/lib/parser/parser_tests_with_a_long_file_name.rs')],
      [join('empty')]: [],
      [join('blocked')]: [entry('blocked/recovered.txt')],
    };
    const fixture = window.__filesFixture = { lists: [], previews: [], opens: [], blockedAttempts: 0 };
    export async function setWindowTranslucent() {}
    export async function listProjectFiles(project, dir) {
      fixture.lists.push({ project, dir });
      if (project === '/second-project') return { root_path: project, entries: [{ path: project + '/new.rs', name: 'new.rs', rel_path: 'new.rs', is_dir: false, size_bytes: 10, ext: 'rs' }] };
      if (dir === join('blocked') && fixture.blockedAttempts++ === 0) throw new Error('fixture: directory access failed');
      if (dir === join('slow')) return new Promise(resolve => { fixture.releaseSlow = () => resolve({ root_path: root, entries: [entry('slow/stale.rs')] }); });
      return { root_path: root, entries: directories[dir ?? root] ?? [] };
    }
    const rust = 'use markdown_to_html::{parse, MarkdownParser};\\n\\n#[test]\\nfn renders_paragraphs_inline_markup_and_html_escaping() {\\n    let markdown = "' + 'long source text '.repeat(24) + '";\\n    assert_eq!(parse(markdown), "expected");\\n}';
    export async function previewOpenFile(file) {
      fixture.previews.push(file);
      const name = file.split(/[\\\\/]/).at(-1), ext = name.split('.').at(-1);
      const kind = ext === 'svg' ? 'image' : ext === 'csv' ? 'csv' : 'text';
      const text = ext === 'md' ? '# Workspace preview\\n\\nMarkdown **renders correctly**.' : ext === 'toml' ? '[package]\\nname = "markdown_to_html"\\nversion = "0.1.0"\\ndescription = "A small Markdown to HTML parser implemented from scratch"\\n\\n[lib]\\npath = "src/lib.rs"' : ext === 'csv' ? 'name,count\\napples,12\\npears,8' : rust;
      return { metadata: { path: file, name, ext, size_bytes: text.length, kind }, text: kind === 'image' ? null : text, sheets: null, truncated: false, message: null };
    }
    export async function previewReadDataUrl() { return 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="400" height="240"><rect width="400" height="240" rx="24" fill="#dbeafe"/><text x="95" y="130" font-size="24" fill="#1e3a8a">File preview</text></svg>'); }
    export async function previewRenderPages() { return { rendered: false, pages: [] }; }
    export async function openProjectInFileManager(path) { fixture.opens.push(path); }
  `;
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({
    root, configFile: false, cacheDir: path.join(root, 'node_modules/.vite-files-workspace'),
    optimizeDeps: { entries: [path.join(output, 'index.html')], include: ['react-markdown', 'remark-gfm'] },
    plugins: [react(), { name: 'files-fixture-transport', enforce: 'pre', load(id) {
      if (id.replaceAll('\\', '/') === path.join(root, 'src/api.ts').replaceAll('\\', '/')) return transport;
    } }],
    server: { host: '127.0.0.1', port: 0, watch: null },
  });
  let browser, page;
  const errors = [], results = [], networkErrors = [];
  try {
    await server.listen();
    const executablePath = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean)
      .map(dir => path.join(dir, 'Microsoft/Edge/Application/msedge.exe')).find(file => fs.existsSync(file));
    browser = await chromium.launch({ headless: true, ...(executablePath ? { executablePath } : {}) });
    page = await browser.newPage({ viewport: { width: 920, height: 720 }, permissions: ['clipboard-read', 'clipboard-write'] });
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', message => { if (message.type() === 'error') networkErrors.push(message.text()); });
    page.on('requestfailed', request => networkErrors.push(request.url() + ': ' + request.failure()?.errorText));
    page.on('response', response => { if (response.status() >= 400) networkErrors.push(response.status() + ': ' + response.url()); });
    const url = server.resolvedUrls.local[0] + 'target/files-workspace/index.html';
    await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 120000 });
    const tree = page.getByRole('tree', { name: '项目文件树' });
    const row = name => tree.getByRole('treeitem', { name, exact: true });
    const crumbs = page.getByRole('navigation', { name: '文件路径' });
    const preview = page.locator('[data-file-preview]');
    async function checkThemeSurface(label, wallpaper) {
      await page.waitForFunction(() => !document.documentElement.classList.contains('theme-color-transition'));
      await page.mouse.move(0, 0);
      await page.waitForFunction(() => {
        const workspace = document.querySelector('[data-files-workspace]');
        const probe = document.createElement('span');
        workspace.append(probe);
        probe.style.color = 'var(--theme-text-secondary)';
        const ancestorSettled = getComputedStyle(workspace.querySelector('nav li > button')).color === getComputedStyle(probe).color;
        probe.style.color = 'var(--theme-fg)';
        const currentSettled = getComputedStyle(workspace.querySelector('[aria-current="page"]')).color === getComputedStyle(probe).color;
        probe.style.backgroundColor = 'var(--wallpaper-copy, var(--theme-bg))';
        const surfaceSettled = getComputedStyle(workspace).backgroundColor === getComputedStyle(probe).backgroundColor;
        probe.remove();
        return ancestorSettled && currentSettled && surfaceSettled;
      });
      const colors = await page.evaluate(() => {
        const workspace = document.querySelector('[data-files-workspace]');
        const probe = document.createElement('span');
        workspace.append(probe);
        const token = name => {
          probe.style.color = `var(${name})`;
          return getComputedStyle(probe).color;
        };
        const background = node => getComputedStyle(node).backgroundColor;
        const selected = workspace.querySelector('[role="treeitem"][aria-selected="true"]');
        const surface = background(workspace);
        const context = document.createElement('canvas').getContext('2d');
        context.fillStyle = surface; context.fillRect(0, 0, 1, 1);
        const result = {
          surface, surfaceAlpha: context.getImageData(0, 0, 1, 1).data[3],
          base: token('--theme-bg'), hover: token('--theme-hover'), secondary: token('--theme-text-secondary'),
          foreground: token('--theme-fg'),
          children: [workspace.firstElementChild, workspace.querySelector('[data-file-preview]'), workspace.querySelector('aside')].map(background),
          open: background(workspace.querySelector('[aria-label="打开文件位置"]')),
          ancestor: getComputedStyle(workspace.querySelector('nav li > button')).color,
          current: getComputedStyle(workspace.querySelector('[aria-current="page"]')).color,
          selection: background(selected.querySelector('span[aria-hidden="true"]')),
        };
        probe.remove();
        return result;
      });
      assert.deepEqual(colors.children, Array(3).fill('rgba(0, 0, 0, 0)'), label + ': toolbar, preview and tree share one surface');
      assert.equal(colors.open, 'rgba(0, 0, 0, 0)', label + ': open action has no opaque fill');
      assert.equal(colors.ancestor, colors.secondary, label + ': ancestor path uses the readable secondary ink');
      assert.equal(colors.current, colors.foreground, label + ': current path uses the theme foreground');
      assert.equal(colors.selection, colors.hover, label + ': tree selection uses the shared interaction tint');
      if (wallpaper) assert.ok(colors.surfaceAlpha > 0 && colors.surfaceAlpha < 255, label + ': shared reading surface remains translucent');
      else assert.equal(colors.surface, colors.base, label + ': workspace follows the current theme background');
      await page.getByRole('button', { name: '打开文件位置' }).hover();
      await page.waitForFunction(expected => getComputedStyle(document.querySelector('[aria-label="打开文件位置"]')).backgroundColor === expected, colors.hover);
      await row('README.md').hover();
      await page.waitForFunction(expected => getComputedStyle([...document.querySelectorAll('[role="treeitem"]')].find(node => node.textContent === 'README.md')).backgroundColor === expected, colors.hover);
      await page.mouse.move(0, 0);
      await page.waitForFunction(() => [...document.querySelectorAll('[role="treeitem"]')].every(node => getComputedStyle(node).backgroundColor === 'rgba(0, 0, 0, 0)'));
      results.push({ themeSurface: label, colors });
    }
    const workspace = page.locator('[data-files-workspace]');
    const reads = () => page.evaluate(() => [window.__filesFixture.lists.length, window.__filesFixture.previews.length]);
    async function checkNoProject(expectedReads) {
      await workspace.waitFor({ timeout: 60000 });
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      assert.deepEqual(await reads(), expectedReads, 'no project must not read the fallback directory or preview');
      assert.equal(await workspace.innerText(), '选择项目后可查看文件');
      assert.equal(await workspace.locator('button, [role="tree"], [data-file-preview]').count(), 0);
    }
    await checkNoProject([0, 0]);
    await page.evaluate(() => window.__switchProject('D:\\fixture-project'));
    await preview.getByRole('heading', { name: 'Workspace preview' }).waitFor({ timeout: 60000 });
    assert.equal(await row('README.md').getAttribute('aria-selected'), 'true');
    assert.equal(await page.evaluate(() => window.__filesFixture.lists.length), 1, 'initially loads only the root');
    results.push('initial file and rendered Markdown');

    await page.getByRole('searchbox').fill('no-such-file');
    for (const lang of require('./test-i18n.cjs').browserLanguages) {
      await page.evaluate(lang => window.setLanguage(lang), lang);
      const labels = require(`../src/locales/${lang}.json`).plugins.files;
      const input = page.getByRole('searchbox', { name: labels.filter });
      assert.equal(await input.inputValue(), 'no-such-file');
      await page.getByText(labels.noMatch).waitFor();
    }
    await page.getByRole('searchbox').fill('');
    await row('Cargo.toml').waitFor();
    if (process.argv.includes('--locales')) {
      assert.deepEqual(errors, []);
      console.log('File filtering passed in all shipped languages');
      return;
    }

    await row('Cargo.toml').click();
    await page.locator('[data-file-code] .token[style*="color"]').first().waitFor();
    await checkThemeSurface('light', false);
    await page.screenshot({ path: path.join(output, 'light-toml.png') });
    assert.equal((await row('Cargo.toml').boundingBox()).height, 28, 'tree buttons use compact 28px height');
    await page.evaluate(() => window.__setWallpaper(true));
    await page.waitForFunction(() => document.documentElement.classList.contains('theme-custom-background'));
    await checkThemeSurface('wallpaper-light', true);
    await page.screenshot({ path: path.join(output, 'wallpaper-light.png') });
    await row('empty').click();
    await preview.getByRole('heading', { name: 'empty', exact: true }).waitFor();
    await page.mouse.move(0, 0);
    await page.waitForFunction(() => document.querySelector('nav[aria-label="文件路径"]').querySelectorAll('li').length === 2 && [...document.querySelectorAll('[role="treeitem"]')].every(node => getComputedStyle(node).backgroundColor === 'rgba(0, 0, 0, 0)'));
    await page.screenshot({ path: path.join(output, 'wallpaper-light-directory.png') });
    await row('Cargo.toml').click();
    await page.locator('[data-file-code]').waitFor();
    await page.evaluate(() => window.__setTheme('dark'));
    await page.waitForFunction(() => document.documentElement.classList.contains('dark'));
    await checkThemeSurface('wallpaper-dark', true);
    await page.screenshot({ path: path.join(output, 'wallpaper-dark.png') });
    await page.evaluate(() => { window.__setWallpaper(false); window.__setTheme('light'); });
    await page.waitForFunction(() => !document.documentElement.classList.contains('theme-custom-background'));
    await checkThemeSurface('restored-light', false);
    results.push('compact file tree and wallpaper visibility in light/dark themes');
    const treeRect = await tree.boundingBox(), previewRect = await preview.boundingBox();
    assert.ok(treeRect.x > previewRect.x + previewRect.width - 1, 'tree remains right of preview');

    await row('src').focus();
    await page.keyboard.press('ArrowRight');
    await row('lib').waitFor();
    await page.keyboard.press('ArrowRight');
    assert.equal(await page.locator(':focus').innerText(), 'lib');
    await page.keyboard.press('Enter');
    await row('parser').waitFor();
    await row('parser').click();
    const fileName = 'parser_tests_with_a_long_file_name.rs';
    await row(fileName).click();
    await page.locator('[data-file-code] .token[style*="color"]').first().waitFor();
    assert.equal(await row(fileName).getAttribute('aria-selected'), 'true');
    assert.ok((await crumbs.innerText()).includes(fileName));
    assert.equal(await page.evaluate(() => window.__filesFixture.lists.filter(call => call.dir?.endsWith('src')).length), 1, 'select and expand share one lazy request');
    const geometry = await page.locator('[data-preview-scroll]').evaluate(scroll => {
      const code = scroll.querySelector('code'), numbers = [...code.querySelectorAll('.linenumber')];
      const lineHeight = parseFloat(getComputedStyle(code).lineHeight);
      return { width: scroll.clientWidth, scrollWidth: scroll.scrollWidth, whitespace: getComputedStyle(code).whiteSpace,
        lineHeight, numberCount: numbers.length, numberTops: numbers.map(n => n.getBoundingClientRect().top) };
    });
    assert.equal(geometry.whitespace, 'pre');
    assert.ok(geometry.scrollWidth > geometry.width * 2, 'long lines overflow horizontally');
    assert.equal(geometry.numberCount, 7);
    for (let i = 1; i < geometry.numberTops.length; i++) assert.ok(Math.abs(geometry.numberTops[i] - geometry.numberTops[i - 1] - geometry.lineHeight) < 1, 'line numbers stay on source lines');
    await page.locator('[data-preview-scroll]').evaluate(scroll => { scroll.scrollLeft = 200; });
    assert.ok(await page.locator('[data-preview-scroll]').evaluate(scroll => scroll.scrollLeft > 0));
    await page.locator('[data-preview-scroll]').evaluate(scroll => { scroll.scrollLeft = 0; });
    await page.screenshot({ path: path.join(output, 'light-rust.png') });
    results.push({ keyboardLazyLoadingAndSourceGeometry: geometry });

    await crumbs.getByRole('button', { name: '显示上级目录' }).click();
    await page.getByRole('menuitem', { name: 'lib', exact: true }).click();
    await preview.getByRole('heading', { name: 'lib', exact: true }).waitFor();
    await row(fileName).click();
    await row(fileName).hover();
    await page.getByText(fileName, { exact: true }).last().waitFor();
    await page.getByRole('searchbox', { name: '筛选文件' }).fill('parser_tests');
    await page.waitForFunction(() => document.querySelectorAll('[role="treeitem"]').length === 4);
    assert.equal(await tree.getByRole('treeitem').count(), 4, 'filter preserves loaded ancestors');
    await page.getByRole('searchbox').fill('no-such-file');
    await page.getByText('未找到匹配的文件').waitFor();
    await page.getByRole('searchbox').fill('');
    await row('empty').waitFor();
    results.push('collapsed breadcrumb navigation and loaded-file filtering');

    await row('empty').click();
    await preview.getByText('这个目录是空的。').waitFor();
    await row('blocked').click();
    await preview.getByRole('alert').waitFor();
    await page.getByRole('button', { name: '重新加载目录' }).click();
    await preview.getByRole('button', { name: /recovered.txt/ }).waitFor();
    await row('src').focus();
    await page.keyboard.press('End');
    assert.equal(await page.locator(':focus').innerText(), 'data.csv');
    await page.keyboard.press('Home');
    assert.equal(await page.locator(':focus').innerText(), 'src');
    await row(fileName).focus();
    await page.keyboard.press('ArrowLeft');
    assert.equal(await page.locator(':focus').innerText(), 'parser');
    await page.keyboard.press('ArrowLeft');
    assert.equal(await row('parser').getAttribute('aria-expanded'), 'false');
    results.push('empty directory, failure/retry and keyboard boundaries');

    await row('diagram.svg').click();
    await preview.getByRole('img', { name: 'diagram.svg' }).waitFor();
    await row('data.csv').click();
    await preview.getByRole('cell', { name: 'apples' }).waitFor();
    await page.getByRole('button', { name: '打开文件位置' }).click();
    await page.getByRole('menuitem', { name: '打开当前文件位置' }).click();
    assert.ok(await page.evaluate(() => window.__filesFixture.opens.at(-1).endsWith('data.csv')));
    await page.getByRole('button', { name: '文件操作' }).click();
    await page.getByRole('menuitem', { name: '复制路径', exact: true }).click();
    assert.ok((await page.evaluate(() => navigator.clipboard.readText())).endsWith('data.csv'));
    await page.getByRole('button', { name: '收起文件树' }).click();
    assert.equal(await tree.count(), 0);
    await page.getByRole('button', { name: '展开文件树' }).click();
    results.push('image/CSV previews, open/copy and tree collapse');

    await row('Cargo.toml').click();
    await page.evaluate(() => window.__setTheme('dark'));
    await page.waitForFunction(() => document.documentElement.classList.contains('dark'));
    await checkThemeSurface('dark', false);
    await page.screenshot({ path: path.join(output, 'dark-toml.png') });
    await page.setViewportSize({ width: 600, height: 640 });
    const overflow = await page.locator('[data-files-workspace]').evaluate(el => el.scrollWidth - el.clientWidth);
    assert.ok(overflow <= 1, 'narrow workspace does not overflow');
    await page.screenshot({ path: path.join(output, 'narrow-dark.png') });
    results.push('light/dark and 600px workspace layout');

    await page.evaluate(() => window.__setPalette({ background: '#1d2635', foreground: '#e0e9f5', foregroundMuted: '#9baecb', hover: '#35445b', border: '#47556a' }));
    await page.waitForFunction(() => document.documentElement.style.getPropertyValue('--theme-bg') === '#1d2635');
    await checkThemeSurface('custom-dark', false);
    await page.screenshot({ path: path.join(output, 'custom-dark.png') });
    await page.evaluate(() => window.__setWallpaper(true));
    await page.waitForFunction(() => document.documentElement.classList.contains('theme-custom-background'));
    await checkThemeSurface('custom-wallpaper-dark', true);
    await page.screenshot({ path: path.join(output, 'custom-wallpaper-dark.png') });

    await row('slow').click();
    await page.waitForFunction(() => typeof window.__filesFixture.releaseSlow === 'function');
    await page.evaluate(() => window.__switchProject('/second-project'));
    await row('new.rs').waitFor();
    await page.evaluate(() => window.__filesFixture.releaseSlow());
    await page.getByRole('searchbox').fill('stale');
    await page.waitForFunction(() => document.querySelectorAll('[role="treeitem"]').length === 0);
    assert.equal(await tree.getByRole('treeitem').count(), 0, 'old project response cannot enter the new tree');
    assert.ok((await crumbs.innerText()).includes('second-project'));
    assert.ok(!(await crumbs.innerText()).includes('fixture-project'));
    await page.getByRole('searchbox').fill('');
    await preview.locator('[data-file-code]').waitFor();
    results.push('project switching rejects stale directory responses');
    const previousReads = await reads();
    for (const path of [null, '', '  ']) {
      await page.evaluate(value => window.__switchProject(value), path);
      await checkNoProject(previousReads);
    }
    await page.evaluate(() => window.__switchProject('/second-project'));
    await preview.locator('[data-file-code]').waitFor();
    assert.deepEqual(errors, []);
    results.push('no implicit workspace before selection or after clearing a project');
    fs.writeFileSync(path.join(output, 'results.json'), JSON.stringify({ results, errors }, null, 2));
    console.log('PASS: ' + JSON.stringify(results) + '\nEvidence: ' + output);
  } catch (error) {
    if (page) {
      await page.screenshot({ path: path.join(output, 'failure.png') });
      fs.writeFileSync(path.join(output, 'failure.html'), await page.content());
    }
    console.error({ results, errors, networkErrors });
    throw error;
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
