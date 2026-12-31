const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require(process.env.FILES_WORKSPACE_PLAYWRIGHT || 'playwright');
const { browserLanguages } = require('./test-i18n.cjs');

test('canvas switches languages without rewriting saved categories or draft input', async t => {
  const root = path.resolve(__dirname, '..');
  const dir = path.join(root, 'target/canvas-language');
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'index.html'),
    '<!doctype html><meta charset="utf-8"><div id="root"></div><script type="module" src="./main.tsx"></script>');
  fs.writeFileSync(path.join(dir, 'main.tsx'), `
    import React, { useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import i18n from '/src/i18n';
    import { getCommands } from '/src/api';
    import { ImageCompareForm } from '/src/canvas/workflow/components/ConfigForms';
    import { NodeTextOutput } from '/src/canvas/workflow/components/NodeTextOutput';
    import { CreativeLibraryPanel } from '/src/canvas/workflow/components/CreativeLibraryPanel';
    import { NodePicker } from '/src/canvas/workflow/components/NodePicker';
    import { SchemaConfigForm } from '/src/canvas/workflow/components/SchemaConfigForm';
    import { TriggerScheduleContent } from '/src/canvas/workflow/nodes/professional/ProfessionalNodes';
    import { createDefaultNodeData, getAllNodeDefinitions, nodeDisplayLabel } from '/src/canvas/workflow/utils/nodeRegistry';
    import { CategoryPickerContent } from '/src/canvas/workflow/nodes/creative/CategoryPickerContent';
    import { useCanvasStore } from '/src/canvas/workflow/store/canvasStore';
    import { useCanvasSettingsStore, useScenarioModelOptions } from '/src/canvas/workflow/store/canvasSettingsStore';
    import { ModelSettingsTab } from '/src/canvas/workflow/components/settings/ModelSettingsTab';
    import { WorkspaceSettingsTab } from '/src/canvas/workflow/components/settings/WorkspaceSettingsTab';
    import { ShortcutsSettingsTab } from '/src/canvas/workflow/components/settings/ShortcutsSettingsTab';
    import { VideoEditForm } from '/src/canvas/workflow/components/VideoEditForm';
    import { WorkflowPersistenceNotice } from '/src/canvas/workflow/components/WorkflowPersistenceNotice';
    import { creativeDisplayLabel } from '/src/canvas/workflow/utils/creativeLabels';
    import { creativeNodeLabel, CREATIVE_NODE_KINDS, PROFESSIONAL_NODE_CATEGORIES } from '/src/canvas/workflow/types';
    import { parseWorkflowImport } from '/src/canvas/workflow/utils/workflowImportExport';
    import { parseSnippetLibrary, validateSnippetName, SNIPPET_LIMITS } from '/src/canvas/workflow/utils/workflowSnippets';
    import { conditionBranchView } from '/src/canvas/workflow/utils/conditionBranches';
    import { writeCanvasPreference } from '/src/canvas/workflow/utils/canvasPreferences';
    import { readCreativeLibrary, writeCreativeLibrary } from '/src/canvas/workflow/utils/creativeLibrary';
    writeCreativeLibrary(['其他', 'other', 'my-category'].map((category, i) => ({
      id: String(i), category, name: 'My idea ' + i, createdAt: i, isFavorite: false
    })));
    window.readLibrary = readCreativeLibrary;
    writeCanvasPreference('workflow-snippets', { version: 1, snippets: [{
      id: 'example', name: 'Demo {{value}}', createdAt: 1, edges: [],
      nodes: [{ id: 'a', type: 'professional-llm', position: { x: 0, y: 0 }, data: { kind: 'llm', label: 'LLM' } }],
    }] });
    window.getCommands = getCommands;
    // Only compare configuration semantics. Titles, hints and enum labels should change.
    function schemaContract({ title, description, properties, items, additionalProperties, ...schema }) {
      delete schema['x-enum-labels'];
      if (properties) schema.properties = Object.fromEntries(
        Object.entries(properties).map(([field, child]) => [field, schemaContract(child)]));
      if (items) schema.items = schemaContract(items);
      if (additionalProperties !== undefined) schema.additionalProperties =
        typeof additionalProperties === 'boolean' ? additionalProperties : schemaContract(additionalProperties);
      return schema;
    }
    window.nodeContracts = () => getAllNodeDefinitions().map(({ kind, configSchema, outputs }) => ({
      defaults: createDefaultNodeData(kind),
      schema: schemaContract(configSchema),
      outputs: outputs.map(({ type, name }) => ({ type, name })),
    }));
    window.nodeLabels = () => {
      const node = createDefaultNodeData('end');
      return [nodeDisplayLabel(node), nodeDisplayLabel({ ...node, label: 'Custom {{node}}' })];
    };
    window.openPicker = mode => {
      const store = useCanvasStore.getState();
      store.setMode(mode);
      store.openNodePicker({ x: 12, y: 12, worldX: 100, worldY: 100 });
    };
    window.switchLanguage = lang => i18n.changeLanguage(lang).then(() => undefined);
    function Fixture() {
      const [data, update] = useState({});
      const [open, show] = useState(false);
      const [http, setHttp] = useState(() => createDefaultNodeData('http-request'));
      return <>
        <ImageCompareForm data={data} onUpdate={patch => update(old => ({ ...old, ...patch }))} />
        <NodeTextOutput status="idle" />
        <CategoryPickerContent id="fixture" data={{ creativeCategoryKey: 'text' }} />
        <NodePicker />
        <section id="schema">
          <SchemaConfigForm nodeId="http" data={http} onUpdate={patch => setHttp(old => ({ ...old, ...patch }))} />
          <TriggerScheduleContent data={{ scheduleFrequency: 'weekly' }} />
        </section>
        <button onClick={() => show(true)}>Open library</button>
        {open && <CreativeLibraryPanel onClose={() => show(false)} />}
      </>;
    }
    function SettingsFixture() {
      const options = useScenarioModelOptions('text', 'demo::missing');
      return <>
        <section id="models"><ModelSettingsTab /></section>
        <section id="workspace"><WorkspaceSettingsTab /></section>
        <section id="shortcuts"><ShortcutsSettingsTab /></section>
        <section id="video"><VideoEditForm data={{}} onUpdate={() => {}} /></section>
        <section id="conflict"><WorkflowPersistenceNotice problems={[{
          mode: 'creative', conflict: true, recovering: false,
          message: 'stale message', messageKey: 'canvas.creativeNodes.changed',
        }]} /></section>
        <output id="invalid-ref">{options[0].label}</output>
      </>;
    }
    const root = createRoot(document.getElementById('root'));
    root.render(<Fixture />);
    window.showSettings = () => {
      useCanvasSettingsStore.setState({ loaded: true, providers: [{
        id: 'demo', name: 'Demo', enabled: true, protocol: 'openai',
        baseUrl: 'https://example.invalid', apiKeySet: false, models: [],
      }] });
      root.render(<SettingsFixture />);
    };
    window.invalidWorkflow = () => parseWorkflowImport('{').error;
    window.validationMessages = () => {
      const errorOf = fn => {
        try { fn(); } catch (error) { return error.message; }
        throw new Error('Invalid input was accepted');
      };
      return [
        errorOf(() => parseSnippetLibrary('{')),
        errorOf(() => validateSnippetName('x'.repeat(SNIPPET_LIMITS.name + 1))),
        conditionBranchView([]).error,
      ];
    };
    window.creativeLabels = () => {
      const image = { kind: 'image-gen', label: '图片生成' };
      const option = { kind: 'video-gen', creativeCategoryKey: 'video', creativeActionKey: 'image-to-video',
        label: '单图参考生视频', creativeAction: '单图参考生视频' };
      return [
        creativeDisplayLabel(image),
        creativeDisplayLabel({ ...image, sourceFileName: '图片生成.png' }),
        creativeDisplayLabel(option),
        creativeDisplayLabel({ ...option, label: 'My title {{name}}' }),
        PROFESSIONAL_NODE_CATEGORIES[0].items[1].label,
        CREATIVE_NODE_KINDS.map(kind => creativeNodeLabel(kind, 'zh')),
      ];
    };
  `);
  const { createServer } = await import('vite');
  const { default: react } = await import('@vitejs/plugin-react');
  const server = await createServer({
    root, configFile: false, plugins: [react()], cacheDir: path.join(root, 'node_modules/.vite-canvas-language'),
    optimizeDeps: {
      entries: [path.join(dir, 'index.html')],
      include: ['@tauri-apps/plugin-dialog', '@tauri-apps/api/webviewWindow', '@tauri-apps/plugin-opener'],
    },
    server: { host: '127.0.0.1', port: 0, watch: null, hmr: false },
  });
  t.after(() => server.close());
  await server.listen();
  const executablePath = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean)
    .map(dir => path.join(dir, 'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
  const browser = await chromium.launch({ executablePath });
  t.after(() => browser.close());
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(server.resolvedUrls.local[0] + 'target/canvas-language/index.html');
  await page.locator('#root input').first().fill('draft.png');
  const contracts = await page.evaluate(() => window.nodeContracts());
  assert.ok(contracts.length > 0);
  const schema = page.locator('#schema');
  const headers = schema.locator('[id="http.httpHeaders"]');
  await headers.fill('{"draft":');
  await schema.getByRole('alert').waitFor();
  const original = await page.evaluate(() => window.readLibrary());
  await page.getByRole('button', { name: 'Open library' }).click();
  for (const lang of browserLanguages) {
    const { canvas, commands } = require(`../src/locales/${lang}.json`);
    await page.evaluate(lang => window.switchLanguage(lang), lang);
    const [mock, native] = await page.evaluate(async () => {
      const mock = (await window.getCommands('')).filter(c => c.id.startsWith('slash.'));
      window.__TAURI_INTERNALS__ = {
        invoke: async command => {
          if (command !== 'commands') throw Error(command);
          return [...mock.map(c => ({ ...c, category: '原分类', description: '原说明' })),
            { id: 'slash.personal', description: 'My project' },
            { id: 'slash.my-plugin:plan', description: 'My plugin' }];
        },
      };
      try { return [mock, await window.getCommands('')]; }
      finally { delete window.__TAURI_INTERNALS__; }
    });
    assert.equal(mock.length, Object.keys(commands.slash).length);
    for (const cmd of mock) {
      assert.equal(cmd.category, commands.category);
      assert.equal(cmd.description, commands.slash[cmd.title.slice(1)]);
    }
    assert.deepEqual(native.slice(0, mock.length), mock);
    assert.deepEqual(native.slice(-2).map(c => c.description), ['My project', 'My plugin']);
    await page.getByPlaceholder(canvas.configForms.imageBPlaceholder, { exact: true }).waitFor();
    await schema.getByText(canvas.nodeSchema.requestUrl, { exact: true }).waitFor();
    assert.equal(await headers.getAttribute('aria-label'), canvas.nodeSchema.requestHeaders, lang);
    assert.equal(await headers.inputValue(), '{"draft":', lang);
    assert.equal(await schema.getByRole('alert').textContent(), canvas.schemaConfig.invalidJson, lang);
    await schema.getByText(canvas.nodeSchema.responseBody, { exact: true }).waitFor();
    await schema.getByText(canvas.nodeSchema.weekly, { exact: true }).waitFor();
    assert.deepEqual(await page.evaluate(() => window.nodeContracts()), contracts, lang);
    assert.deepEqual(await page.evaluate(() => window.nodeLabels()), [canvas.nodeSchema.end, 'Custom {{node}}'], lang);
    await page.getByText(canvas.nodeOutput.empty, { exact: true }).waitFor();
    await page.getByText(canvas.picker.options['text-to-image'], { exact: true }).waitFor();
    await page.getByPlaceholder(canvas.creativeLibrary.searchPlaceholder, { exact: true }).waitFor();
    assert.equal(await page.locator('#root input').first().inputValue(), 'draft.png', lang);
    for (const [i, category] of ['其他', 'other', 'my-category'].entries()) {
      const card = page.getByText(`My idea ${i}`, { exact: true }).locator('..');
      assert.equal(await card.locator('span').first().textContent(), i < 2 ? canvas.categoryLabels.other : category, lang);
    }
  }
  await page.keyboard.press('Escape');
  await page.locator('.wf-floating-layer').waitFor({ state: 'detached' });
  // Valid JSON with an invalid header value takes a separate validation path.
  await headers.fill('{"draft":12}');
  for (const lang of ['en', 'ka', 'zh']) {
    const { canvas } = require(`../src/locales/${lang}.json`);
    await page.evaluate(lang => window.switchLanguage(lang), lang);
    await schema.getByText(canvas.nodeSchema.expectedType.replace('{{type}}', 'string'), { exact: true }).waitFor();
    assert.equal(await headers.inputValue(), '{"draft":12}', lang);
  }
  await headers.fill('{"draft":"ok"}');
  await schema.getByRole('alert').waitFor({ state: 'detached' });
  const picker = page.locator('.wf-picker');
  await page.evaluate(() => window.openPicker('creative'));
  for (const lang of browserLanguages) {
    const { canvas } = require(`../src/locales/${lang}.json`);
    await page.evaluate(lang => window.switchLanguage(lang), lang);
    await picker.getByText(canvas.picker.categories.text, { exact: true }).waitFor();
    await picker.getByText(canvas.picker.descriptions.image, { exact: true }).waitFor();
  }
  await page.evaluate(() => window.openPicker('professional'));
  for (const lang of browserLanguages) {
    const { canvas: { picker: { professional }, snippets }, common } = require(`../src/locales/${lang}.json`);
    await page.evaluate(lang => window.switchLanguage(lang), lang);
    const tab = key => picker.locator('.wf-picker-tabs').getByRole('button', { name: professional[key], exact: true });
    await tab('nodes').click();
    await picker.getByText(professional['knowledge-retrieval'], { exact: true }).waitFor();
    await tab('startTab').click();
    await picker.getByText(professional['trigger-schedule'], { exact: true }).waitFor();
    await tab('snippets').click();
    await picker.getByPlaceholder(snippets.name, { exact: true }).waitFor();
    const search = picker.getByPlaceholder(snippets.search, { exact: true });
    await search.fill('no-match');
    await picker.getByText(snippets.noMatch, { exact: true }).waitFor();
    await search.clear();
    const name = 'Demo {{value}}';
    await picker.getByRole('button', { name: snippets.insert.replace('{{name}}', name), exact: true }).click();
    const dialog = page.getByRole('dialog');
    await dialog.getByText(snippets.insertBody.replace('{{name}}', name), { exact: true }).waitFor();
    await dialog.getByRole('button', { name: common.cancel, exact: true }).click();
    await dialog.waitFor({ state: 'detached' });
  }
  assert.deepEqual(await page.evaluate(() => window.readLibrary()), original);
  await page.evaluate(() => window.showSettings());
  const models = page.locator('#models');
  const zh = require('../src/locales/zh.json').canvas.modelSettings;
  const originalLabels = (await page.evaluate(() => window.creativeLabels())).at(-1);
  assert.ok(originalLabels.every(text => text && !text.includes('canvas.')));
  await models.getByRole('button', { name: zh.test, exact: true }).click();
  await models.getByText(zh.needsModel, { exact: true }).waitFor();
  for (const lang of browserLanguages) {
    const { canvas } = require(`../src/locales/${lang}.json`);
    await page.evaluate(lang => window.switchLanguage(lang), lang);
    await models.getByText(canvas.modelSettings.needsModel, { exact: true }).waitFor();
    await models.getByPlaceholder(canvas.modelSettings.searchProviders, { exact: true }).waitFor();
    await page.locator('#workspace').getByText(canvas.workspaceSettings.transfer, { exact: true }).waitFor();
    await page.locator('#shortcuts').getByText(canvas.shortcutSettings.panHint, { exact: true }).waitFor();
    await page.locator('#video').getByText(canvas.videoEdit.hint, { exact: true }).waitFor();
    await page.locator('#conflict').getByText(canvas.creativeNodes.changed, { exact: true }).waitFor();
    assert.deepEqual(await page.evaluate(() => window.creativeLabels()), [
      canvas.modelSettings.generateImage, '图片生成', canvas.picker.options['single-image-to-video'],
      'My title {{name}}', canvas.nodeSchema.end, originalLabels,
    ], lang);
    assert.equal(await page.locator('#invalid-ref').innerText(), canvas.modelSettings.invalidRef.replace('{{ref}}', 'demo::missing'));
    assert.equal(await page.evaluate(() => window.invalidWorkflow()), canvas.workspaceSettings.invalidJson);
    assert.deepEqual(await page.evaluate(() => window.validationMessages()), [
      canvas.snippetErrors.libraryJson,
      canvas.snippetErrors.length.replace('{{limit}}', '80'),
      'ConditionConfigInvalid: ' + canvas.workflowErrors.branchRequired,
    ], lang);
  }
  assert.deepEqual(errors, []);
});
