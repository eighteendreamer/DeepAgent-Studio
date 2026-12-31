const test = require('node:test');
const assert = require('node:assert/strict');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');
const { createAgentCliController } = loadTypeScript('../src/agentCliState.ts');
const status = (enabled = false) => ({plugin_enabled: enabled, refreshing: false, entries: [], checked_at: null, last_error: null});

test('office and game CLIs expose their actual command capabilities',()=>{
  const fs=require('node:fs'),path=require('node:path');
  const catalog=JSON.parse(fs.readFileSync(path.resolve(__dirname,'../../../crates/deepagent-app-core/src/execution/agent_cli/catalog.json'),'utf8'));
  for(const [id,capability] of [['libreoffice','office_documents'],['godot','build_games']]){
    const entry=catalog.find(row=>row.id===id);assert(entry,`missing ${id}`);
    assert.equal(entry.protocol,'command');assert(entry.declared_capabilities.includes(capability));
  }
});

test('management sends fixed typed requests and a single-use preview id through the shared bridge',async()=>{
  const calls=[];
  const {agentCliManagement}=loadTypeScript('../src/agentCliManagement.ts',{'./api':{getInvoke:()=>async(command,args)=>{calls.push([command,args]);return {id:'preview'};}}});
  await agentCliManagement.preview({cli_id:'gemini',operation:'uninstall',remove_scope:'keep_data'});
  await agentCliManagement.apply('preview');await agentCliManagement.cancel('gemini');
  assert.deepEqual(calls,[['agent_cli_preview',{request:{cli_id:'gemini',operation:'uninstall',remove_scope:'keep_data'}}],['agent_cli_apply',{previewId:'preview'}],['agent_cli_cancel',{id:'gemini'}]]);
});

test('CLI cards hide paths and group actions by installation state without auto-enabling',()=>{
  const React=require('react'),{renderToStaticMarkup}=require('react-dom/server');
  const entries=[{id:'gemini',name:'Gemini',command:'gemini',description:'fixture',protocol:'acp',keywords:[],enabled:false,installations:[]},{id:'codex',name:'Codex',command:'codex',description:'fixture',protocol:'codex',keywords:[],enabled:false,installations:[{path:'D:/fixture/codex.exe',version:'1.0.0',source:'managed',probe_status:'detected'}]},{id:'claude-code',name:'Claude Code',command:'claude',description:'fixture',protocol:'claude-sdk',keywords:[],enabled:false,installations:[{path:'D:/fixture/claude.exe',version:'2.0.0',source:'known_location',probe_status:'detected'}]}];
  let mutations=0;
  const button=({children,onClick,...props})=>React.createElement('button',props,children);
  const {SubagentSettings}=loadTypeScript('../src/components/settings/SubagentSettings.tsx',{
    'react-i18next':require('./test-i18n.cjs'),
    '../../hooks/useAgentCliCatalog':{useAgentCliCatalog:()=>({status:{...status(true),entries,management_available:true,operations:[]}}),agentCliController:{setEnabled:()=>mutations++}},
    '../../agentCliManagement':{agentCliManagement:{}},'./AgentCliManagementDialog':{AgentCliManagementDialog:()=>null},'../message':{message:{}},
    '../shadcn/button':{Button:button},'../shadcn/input':{Input:props=>React.createElement('input',props)},
    '../shadcn/arc/switch':{Switch:({checked,...props})=>React.createElement('button',{'aria-checked':checked,'aria-label':props['aria-label']})},
    '../shadcn/arc/tabs':{Tabs:({children})=>children,TabsList:({children})=>children,TabsTrigger:button},
    '../ui/HoverInfo':{HoverInfo:({children})=>children},
    '../../api':{openExternalUrl:()=>{}},
    '../shadcn/select':{Select:({children})=>children,SelectContent:({children})=>children,SelectItem:({children})=>children,SelectTrigger:button,SelectValue:()=>null},
  });
  const html=renderToStaticMarkup(React.createElement(SubagentSettings));
  const cards=Object.fromEntries([...html.matchAll(/<article[^>]*data-agent-cli="([^"]+)"[^>]*>([\s\S]*?)<\/article>/g)].map(([,id,content])=>[id,content]));
  assert.match(cards.gemini,/>安装|>settings\.agentCli\.install</);
  assert.doesNotMatch(cards.gemini,/aria-checked|>卸载</);
  for(const id of ['codex','claude-code']){
    assert.doesNotMatch(cards[id],/>安装|>settings\.agentCli\.install</);
    assert.match(cards[id],/data-agent-cli-actions/);
    assert.match(cards[id],/>卸载|>settings\.agentCli\.uninstall</);
    assert.match(cards[id],/aria-checked="false"/);
  }
  assert.match(cards.codex,/aria-label="更新 Codex"/);
  assert.match(cards.codex,/v1\.0\.0/);
  assert.doesNotMatch(html,/D:\/fixture|常见安装目录|PATH/);
  for(const id of Object.keys(cards)) assert.match(cards[id],new RegExp(`src="/agent-clis/${id}\\.`));
  assert.equal(mutations,0);
});

test('subagent enable switches update immediately without toggling disabled opacity while saving',()=>{
  const fs=require('node:fs'),path=require('node:path');
  const source=fs.readFileSync(path.resolve(__dirname,'../src/components/settings/SubagentSettings.tsx'),'utf8');
  assert.match(source,/const saving = useRef\(false\)/);
  assert.match(source,/setOptimisticEnabled\(current => \(\{ \.\.\.current, \[entry\.id\]: enabled \}\)\)/);
  assert.match(source,/const enabled = optimisticEnabled\[entry\.id\] \?\? entry\.enabled/);
  assert.match(source,/<Switch[^>]*checked=\{enabled\} disabled=\{busy\}/);
  assert.doesNotMatch(source,/saving !== null \|\| busy/);
});

test('navigation reads the same snapshot without probing or reloading', async () => {
  let reads = 0;
  const controller = createAgentCliController({read: async () => { reads++; return status(); }});
  await controller.load(); await controller.load();
  assert.equal(reads, 1);
  assert.equal(controller.getSnapshot().status.plugin_enabled, false);
});

test('a stale read cannot restore disabled plugin state after a refresh', async () => {
  let resolve;
  const controller = createAgentCliController({read: () => new Promise(r => resolve = r), refresh: async () => status(true)});
  const old = controller.load();
  await controller.refresh();
  resolve(status(false)); await old;
  assert.equal(controller.getSnapshot().status.plugin_enabled, true);
});

test('refresh failures keep the previous database snapshot and expose the error', async () => {
  const controller = createAgentCliController({read: async () => status(true), refresh: async () => { throw new Error('probe timeout'); }});
  await controller.load();
  await assert.rejects(controller.refresh(), /probe timeout/);
  assert.equal(controller.getSnapshot().status.plugin_enabled, true);
  assert.match(controller.getSnapshot().error, /probe timeout/);
});

test('concurrent first subscribers share one read', async () => {
  let reads = 0, resolve;
  const controller = createAgentCliController({read: () => { reads++; return new Promise(r => resolve = r); }});
  const first = controller.load(), second = controller.load();
  resolve(status()); await Promise.all([first, second]);
  assert.equal(reads, 1);
});

test('the settings route is present only while the manager plugin is enabled', () => {
  const React = require('react'), {renderToStaticMarkup} = require('react-dom/server');
  for (const enabled of [false, true]) {
    const {SettingsSidebar} = loadTypeScript('../src/components/SettingsSidebar.tsx', {
      '../hooks/usePluginContributions': {usePluginContributions: () => enabled ? [{}] : []},
      'react-i18next': {useTranslation: () => ({t: (key, options) => options?.defaultValue ?? key})},
      './ui/motion': loadTypeScript('../src/components/ui/motion.ts'),
      './ui/SlidingPill': {useSlidingIndicator: () => ({containerRef: null, containerProps: {}, indicatorStyle: {}}), SlidingPill: () => null},
      './settings/settingsCategories': {preloadSettingsCategory: async () => {}},
      './settings/SettingsSurface.css': {},
      './settings/pluginSettingsPages': {pluginSettingsPages: () => enabled ? [{
        id: 'plugin:subagent-manager@builtin:subagents_settings',
        title: '子代理', category: 'subagents',
      }] : []},
    });
    const html = renderToStaticMarkup(React.createElement(SettingsSidebar, {activeCategoryId: 'general', onBack(){}, onSelectCategory(){}}));
    assert.equal(html.includes('data-cat="plugin:subagent-manager@builtin:subagents_settings"'), enabled);
  }
});

test('built-in plugin settings use translated categories and third-party pages keep their titles', () => {
  const React = require('react'), {renderToStaticMarkup} = require('react-dom/server');
  const { SettingsSidebar } = loadTypeScript('../src/components/SettingsSidebar.tsx', {
    '../hooks/usePluginContributions': {usePluginContributions: () => []},
    'react-i18next': require('./test-i18n.cjs').testI18n('ka'),
    './ui/SlidingPill': {useSlidingIndicator: () => ({}), SlidingPill: () => null},
    './settings/settingsCategories': {preloadSettingsCategory: async () => {}},
    './settings/SettingsSurface.css': {},
    './settings/pluginSettingsPages': { pluginSettingsPages: () => [
      { id: 'plugin:one', title: '电脑操控', category: 'computer' },
      { id: 'plugin:two', title: '子代理', category: 'subagents' },
      { id: 'plugin:three', title: 'Example Plugin', category: 'plugin-settings-schema' },
    ] },
  });
  const html = renderToStaticMarkup(React.createElement(SettingsSidebar, {activeCategoryId: 'general', onBack(){}, onSelectCategory(){}}));
  const tabs = require('../src/locales/ka.json').settings.tabs;
  for (const label of [tabs.computer, tabs.subagents, 'Example Plugin']) assert.ok(html.includes(label));
  assert.doesNotMatch(html, /电脑操控|子代理|settings\.tabs\./);
});

test('disabling the plugin also removes an already visited settings panel', () => {
  const React = require('react'), {renderToStaticMarkup} = require('react-dom/server');
  for (const enabled of [false, true]) {
    const {SettingsView} = loadTypeScript('../src/components/SettingsView.tsx', {
      '../hooks/usePluginContributions': {usePluginContributions: () => enabled ? [{}] : []},
      'react-i18next': {useTranslation: () => ({t: key => key})},
      './ui/SurfaceVisibility': {SurfaceVisibility: React.createContext(true)},
      './settings/PluginSettingsSchemaView': {PluginSettingsSchemaView: () => null},
      './settings/settingsCategories': {preloadSettingsCategory: async () => {}, settingsCategory: id => id,
        settingsCategories: {general: () => 'General', subagents: () => 'Subagents'}},
      './settings/SettingsSurface.css': {},
      './settings/pluginSettingsPages': {pluginSettingsPages: () => enabled ? [{
        id: 'plugin:subagent-manager@builtin:subagents_settings',
        title: '子代理', category: 'subagents',
      }] : []},
    });
    const html = renderToStaticMarkup(React.createElement(SettingsView, {activeCategoryId:'plugin:subagent-manager@builtin:subagents_settings'}));
    assert.equal(html.includes('data-settings-category="plugin:subagent-manager@builtin:subagents_settings"'), enabled);
    assert.equal(html.includes('data-settings-category="subagents"'), false);
  }
});
