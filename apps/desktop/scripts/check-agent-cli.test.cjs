const test = require('node:test');
const assert = require('node:assert/strict');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');
const { createAgentCliController } = loadTypeScript('../src/agentCliState.ts');
const status = (enabled = false) => ({plugin_enabled: enabled, refreshing: false, entries: [], checked_at: null, last_error: null});

test('management sends fixed typed requests and a single-use preview id through the shared bridge',async()=>{
  const calls=[];
  const {agentCliManagement}=loadTypeScript('../src/agentCliManagement.ts',{'./api':{getInvoke:()=>async(command,args)=>{calls.push([command,args]);return {id:'preview'};}}});
  await agentCliManagement.preview({cli_id:'gemini',operation:'uninstall',remove_scope:'keep_data'});
  await agentCliManagement.apply('preview');await agentCliManagement.cancel('gemini');
  assert.deepEqual(calls,[['agent_cli_preview',{request:{cli_id:'gemini',operation:'uninstall',remove_scope:'keep_data'}}],['agent_cli_apply',{previewId:'preview'}],['agent_cli_cancel',{id:'gemini'}]]);
});

test('CLI cards offer managed install/update and do not auto-enable on render',()=>{
  const React=require('react'),{renderToStaticMarkup}=require('react-dom/server');
  const entries=[{id:'gemini',name:'Gemini',command:'gemini',description:'fixture',protocol:'acp',keywords:[],enabled:false,installations:[]},{id:'codex',name:'Codex',command:'codex',description:'fixture',protocol:'codex',keywords:[],enabled:false,installations:[{path:'D:/fixture/codex.exe',version:'1.0.0',source:'managed',probe_status:'detected'}]}];
  let mutations=0;
  const button=({children,onClick,...props})=>React.createElement('button',props,children);
  const {SubagentSettings}=loadTypeScript('../src/components/settings/SubagentSettings.tsx',{
    '../../hooks/useAgentCliCatalog':{useAgentCliCatalog:()=>({status:{...status(true),entries,management_available:true,operations:[]}}),agentCliController:{setEnabled:()=>mutations++}},
    '../../agentCliManagement':{agentCliManagement:{}},'./AgentCliManagementDialog':{AgentCliManagementDialog:()=>null},'../message':{message:{}},
    '../shadcn/button':{Button:button},'../shadcn/input':{Input:props=>React.createElement('input',props)},
    '../shadcn/arc/switch':{Switch:({checked,...props})=>React.createElement('button',{'aria-checked':checked,'aria-label':props['aria-label']})},
    '../shadcn/arc/tabs':{Tabs:({children})=>children,TabsList:({children})=>children,TabsTrigger:button},
  });
  const html=renderToStaticMarkup(React.createElement(SubagentSettings));
  assert.match(html,/检查更新/);assert.match(html,/>安装</);assert.match(html,/>卸载</);assert.match(html,/受管安装/);assert.equal(mutations,0);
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
      '../hooks/useAgentCliCatalog': {useAgentCliCatalog: () => ({status: status(enabled)})},
      'react-i18next': {useTranslation: () => ({t: (key, options) => options?.defaultValue ?? key})},
      './ui/SlidingPill': {useSlidingIndicator: () => ({containerRef: null, containerProps: {}, indicatorStyle: {}}), SlidingPill: () => null},
      './settings/settingsCategories': {preloadSettingsCategory: async () => {}},
    });
    const html = renderToStaticMarkup(React.createElement(SettingsSidebar, {activeCategoryId: 'general', onBack(){}, onSelectCategory(){}}));
    assert.equal(html.includes('data-cat="subagents"'), enabled);
  }
});

test('disabling the plugin also removes an already visited settings panel', () => {
  const React = require('react'), {renderToStaticMarkup} = require('react-dom/server');
  for (const enabled of [false, true]) {
    const {SettingsView} = loadTypeScript('../src/components/SettingsView.tsx', {
      '../hooks/useAgentCliCatalog': {useAgentCliCatalog: () => ({status: status(enabled)})},
      'react-i18next': {useTranslation: () => ({t: key => key})},
      './ui/SurfaceVisibility': {SurfaceVisibility: React.createContext(true)},
      './settings/settingsCategories': {preloadSettingsCategory: async () => {}, settingsCategory: id => id,
        settingsCategories: {general: () => 'General', subagents: () => 'Subagents'}},
    });
    const html = renderToStaticMarkup(React.createElement(SettingsView, {activeCategoryId:'subagents'}));
    assert.equal(html.includes('data-settings-category="subagents"'), enabled);
    assert.equal(html.includes('data-settings-category="general"'), !enabled);
  }
});
