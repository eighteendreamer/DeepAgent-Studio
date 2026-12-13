const test = require('node:test');
const assert = require('node:assert/strict');
const {loadTypeScript} = require('./audit-workflow-contract.cjs');
const {performance} = require('node:perf_hooks');
const fs = require('node:fs');
const path = require('node:path');
const ts = require('typescript');

test('streaming one turn retains all unchanged historical turn identities at 10k messages', () => {
  const {chatMessagesToBlocks} = loadTypeScript('../src/components/chat-timeline/chatMessageMapper.ts');
  const {groupTurns} = loadTypeScript('../src/components/chat-timeline/groupTurns.ts', {
    './editedFiles': loadTypeScript('../src/components/chat-timeline/editedFiles.ts'),
  });
  const messages = Array.from({length:5000},(_,i)=>[
    {id:`u${i}`,role:'user',content:`question ${i}`},
    {id:`a${i}`,role:'assistant',content:`answer ${i}`,parts:[{kind:'text',text:`answer ${i}`}]},
  ]).flat();
  const before = groupTurns(chatMessagesToBlocks(messages));
  const last = messages.at(-1);
  const start = performance.now();
  const after = groupTurns(chatMessagesToBlocks([...messages.slice(0,-1),{...last,content:'new answer',parts:[{kind:'text',text:'new answer'}]}]));
  console.log(JSON.stringify({metric:'10k-message-projection-ms',value:performance.now()-start}));
  assert.equal(after.length,5000);
  for(let i=0;i<4999;i++) assert.equal(after[i],before[i],`unchanged turn ${i} must not rerender`);
  assert.notEqual(after.at(-1),before.at(-1));
  assert.equal(before.at(-1).blocks[0].text,'answer 4999','a previous projection must remain immutable');
  const prepended = [{id:'earlier',role:'user',content:'earlier'},...messages];
  const blocks = chatMessagesToBlocks(messages);
  assert.equal(chatMessagesToBlocks(prepended)[1],blocks[0],'identified messages retain blocks when earlier history is prepended');
});

test('shared query dispatch retains bounded local snapshots after concurrent reads', async () => {
  const {createQueryDispatcher} = loadTypeScript('../src/queryDispatcher.ts');
  const calls=[];
  const invoke=createQueryDispatcher((command,args)=>new Promise((resolve,reject)=>calls.push({command,args,resolve,reject})));
  const first=invoke('get_settings'); const second=invoke('get_settings');
  assert.equal(first,second);assert.equal(calls.length,1);
  calls[0].resolve({configured:true});await first;
  const fresh=invoke('get_settings');assert.equal(calls.length,1);assert.deepEqual(await fresh,{configured:true});
  const a=invoke('harness_models_list',{providerId:'a'}),b=invoke('harness_models_list',{providerId:'b'});
  assert.equal(calls.length,3);calls[1].resolve([]);calls[2].resolve([]);await Promise.all([a,b]);
});

test('writes remain independent and fence pending reads before and after mutations', async () => {
  const {createQueryDispatcher} = loadTypeScript('../src/queryDispatcher.ts');
  const calls=[];
  const invoke=createQueryDispatcher((command)=>new Promise((resolve,reject)=>calls.push({command,resolve,reject})));
  const old=invoke('harness_models_list',{providerId:'a'});
  const write=invoke('harness_model_save',{model:{providerId:'a'}});
  const during=invoke('harness_models_list',{providerId:'a'});
  assert.equal(calls.length,3);
  calls[0].resolve(['old']);await old;
  const joined=invoke('harness_models_list',{providerId:'a'});assert.equal(joined,during,'old cleanup cannot remove a newer request');
  calls[1].resolve(true);await write;
  const after=invoke('harness_models_list',{providerId:'a'});assert.notEqual(after,during);
  calls[2].resolve(['during']);calls[3].resolve(['new']);await Promise.all([during,after]);
  const one=invoke('start_chat_v2',{request:'same'}),two=invoke('start_chat_v2',{request:'same'});
  assert.notEqual(one,two);calls[4].resolve(1);calls[5].resolve(2);await Promise.all([one,two]);
  const failed=invoke('get_settings');calls[6].reject(new Error('unavailable'));await assert.rejects(failed,/unavailable/);
  const retry=invoke('get_settings');assert.equal(calls.length,8);calls[7].resolve(null);await retry;
});

test('settings and model-list bridge handlers offload synchronous database and credential reads', () => {
  const source=fs.readFileSync(path.resolve(__dirname,'../src-tauri/src/lib.rs'),'utf8');
  for(const name of ['get_settings','harness_providers_list','harness_models_list','harness_active_models']) {
    const start=source.indexOf('async fn '+name+'(');assert.ok(start>=0,name+' remains async');
    const end=source.indexOf('#[tauri::command]',start);
    assert.match(source.slice(start,end),/run_blocking\(/,name+' must not block the UI or async worker');
  }
});

test('reloading plugins refreshes the catalog read used by contributed pages', async () => {
  const { createQueryDispatcher } = loadTypeScript('../src/queryDispatcher.ts');
  let available = false;
  const invoke = createQueryDispatcher(async (command) => {
    if (command === 'reload_plugins') available = true;
    return available ? ['new-plugin'] : [];
  });
  assert.deepEqual(await invoke('list_plugins'), []);
  await invoke('reload_plugins');
  assert.deepEqual(await invoke('list_plugins'), ['new-plugin']);
});

test('the main API and registry use the same in-flight query dispatcher',()=>{
  for(const file of ['api.ts','harnessModelsApi.ts']) {
    const ast=ts.createSourceFile(file,fs.readFileSync(path.resolve(__dirname,'../src',file),'utf8'),ts.ScriptTarget.Latest,true);
    assert.ok(ast.statements.some(node=>ts.isImportDeclaration(node)&&node.moduleSpecifier.text==='./queryDispatcher'));
  }
});

test('real API and harness consumers share queries, release failures and never share writes',async()=>{
  const before=global.window;global.window={__TAURI_INTERNALS__:{}};
  const calls=[];
  const imports={'@tauri-apps/api/core':{invoke:(command,args)=>new Promise((resolve,reject)=>calls.push({command,args,resolve,reject}))}};
  const dispatcher=loadTypeScript('../src/queryDispatcher.ts',imports);
  const harness=loadTypeScript('../src/harnessModelsApi.ts',{'./queryDispatcher':dispatcher});
  const api=loadTypeScript('../src/api.ts',{'./queryDispatcher':dispatcher,'./harnessModelsApi':harness});
  try{
    const queries=Array.from({length:20},()=>api.getSettings());await new Promise(setImmediate);
    assert.equal(calls.length,1);calls[0].resolve({configured:true});await Promise.all(queries);
    const old=harness.listHarnessModels('a'),same=harness.listHarnessModels('a');await new Promise(setImmediate);
    assert.equal(calls.length,2);calls[1].reject(new Error('offline'));await Promise.all([assert.rejects(old,/offline/),assert.rejects(same,/offline/)]);
    const retry=harness.listHarnessModels('a');await new Promise(setImmediate);assert.equal(calls.length,3);calls[2].resolve([]);await retry;
  }finally{global.window=before;}
});
