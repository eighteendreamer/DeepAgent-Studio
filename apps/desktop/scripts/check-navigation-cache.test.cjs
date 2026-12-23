const test = require('node:test');
const assert = require('node:assert/strict');
const {loadTypeScript} = require('./audit-workflow-contract.cjs');

test('catalog snapshots expire by domain, isolate projects and fence late scans', async () => {
  const {createQueryDispatcher}=loadTypeScript('../src/queryDispatcher.ts');
  let now=0, calls=0;
  const invoke=createQueryDispatcher(async()=>++calls,{now:()=>now});
  for (const [cmd,ttl,write] of [
    ['list_skills',300000,'skill_market_install'],['list_plugins',300000,'commit_plugin_install'],
    ['runtime_list',300000,'runtime_migrate_resources'],['kb_summaries',60000,'kb_save'],
    ['harness_models_list',300000,'harness_models_fetch'],['get_usage_statistics',30000,'set_active_project'],
  ]) {
    const first=invoke(cmd);
    assert.equal(first,invoke(cmd),cmd);
    const value=await first;
    now+=ttl-1;
    assert.equal(await invoke(cmd),value,cmd);
    now++;
    const renewed=await invoke(cmd);
    assert.notEqual(renewed,value,cmd);
    await invoke(write);
    assert.notEqual(await invoke(cmd),renewed,write);
  }
  const scan=invoke('runtime_list');
  await invoke('runtime_install');
  assert.notEqual(await scan,await invoke('runtime_list'));
  const summary=await invoke('kb_summaries',{offset:0});
  await invoke('kb_summaries',{offset:0,rescan:true});
  assert.notEqual(summary,await invoke('kb_summaries',{offset:0}));
  const skills=await invoke('list_skills');
  await invoke('set_active_project');
  assert.notEqual(skills,await invoke('list_skills'));
});

test('runtime disk misses never mask a scan and forced results replace older reads', async () => {
  const {createQueryDispatcher} = loadTypeScript('../src/queryDispatcher.ts');
  const reads = [];
  const invoke = createQueryDispatcher(cmd => cmd === 'runtime_set_default'
    ? Promise.resolve() : new Promise(resolve => reads.push(resolve)));
  const snapshot = () => invoke('runtime_list', {cacheOnly:true});
  const miss = snapshot();
  reads[0](null);
  assert.equal(await miss, null);
  assert.equal(invoke.peek('runtime_list'), undefined);
  const scan = invoke('runtime_list', {force:false});
  reads[1](['installed']);
  assert.equal(await scan, invoke.peek('runtime_list'));
  assert.deepEqual(await snapshot(), ['installed']);
  await invoke('runtime_set_default');
  assert.equal(invoke.peek('runtime_list'), undefined);
  const old = snapshot();
  const force = invoke('runtime_list', {force:true});
  reads[3](['refreshed']);
  await force;
  reads[2](['obsolete']);
  await old;
  assert.deepEqual(await snapshot(), ['refreshed']);
  assert.equal(reads.length, 4);
});

test('manual refresh shares an active scan and writes fence late results', async () => {
  const {createQueryDispatcher} = loadTypeScript('../src/queryDispatcher.ts');
  const pending = [];
  const invoke = createQueryDispatcher(cmd => cmd === 'runtime_uninstall'
    ? Promise.resolve(true) : new Promise(resolve => pending.push(resolve)));
  const old = invoke('runtime_list');
  invoke.expire('runtime_list');
  assert.equal(invoke('runtime_list'),old);
  await invoke('runtime_uninstall');
  const fresh = invoke('runtime_list');
  pending[1]('new');
  await fresh;
  pending[0]('old');
  await old;
  assert.equal(await invoke('runtime_list'),'new');
  invoke.expire('runtime_list');
  const forced = invoke('runtime_list');
  assert.equal(pending.length,3);
  pending[2]('forced');
  assert.equal(await forced,'forced');
});

test('local settings snapshots survive navigation and terminal I/O, but writes fence stale replies', async () => {
  const {createQueryDispatcher} = loadTypeScript('../src/queryDispatcher.ts');
  const calls=[];
  const invoke=createQueryDispatcher((command,args)=>new Promise((resolve,reject)=>calls.push({command,args,resolve,reject})));
  const first=invoke('get_settings'); calls[0].resolve({version:1}); await first;
  assert.deepEqual(await invoke('get_settings'),{version:1}); assert.equal(calls.length,1);
  const io=invoke('terminal_write',{data:'x'});calls[1].resolve(null);await io;
  assert.deepEqual(await invoke('get_settings'),{version:1});assert.equal(calls.length,2);
  const write=invoke('set_output_style',{style:'concise'});
  const during=invoke('get_settings');calls[3].resolve({version:1});await during;
  calls[2].resolve(null);await write;
  const fresh=invoke('get_settings');assert.equal(calls.length,5);calls[4].resolve({version:2});
  assert.deepEqual(await fresh,{version:2});
});

test('expired reads and failures reload; old requests cannot repopulate invalidated snapshots',async()=>{
  const {createQueryDispatcher}=loadTypeScript('../src/queryDispatcher.ts');
  let now=0;const calls=[];
  const invoke=createQueryDispatcher((command,args)=>new Promise((resolve,reject)=>calls.push({command,args,resolve,reject})),{now:()=>now,cacheTtlMs:100});
  const old=invoke('get_settings');const write=invoke('set_output_style');calls[1].resolve(null);await write;
  calls[0].resolve('stale');await old;
  const fresh=invoke('get_settings');assert.equal(calls.length,3);calls[2].resolve('new');await fresh;
  now=101;const expired=invoke('get_settings');calls[3].reject(Error('offline'));await assert.rejects(expired,/offline/);
  const retry=invoke('get_settings');calls[4].resolve('retry');assert.equal(await retry,'retry');
});

test('history navigation reuses bounded snapshots and invalidation never resurrects older reads',async()=>{
  const {createSessionPrefetch}=loadTypeScript('../src/sessionPrefetch.ts');const calls=[];
  const cache=createSessionPrefetch(id=>new Promise(resolve=>calls.push({id,resolve})));
  const a=cache.take('a',1);calls[0].resolve({summary:{id:'a'}});await a;
  assert.equal(await cache.take('a',1),await a);assert.equal(calls.length,1);
  cache.invalidate('a');const fresh=cache.take('a',1);assert.equal(calls.length,2);calls[1].resolve({summary:{id:'a'}});await fresh;
  const changed=cache.take('a',2);assert.equal(calls.length,3);calls[2].resolve({summary:{id:'a'}});await changed;
});

test('pin actions update immediately, serialize per session, and roll back failed persistence',async()=>{
  const {createSessionPinController}=loadTypeScript('../src/sessionPinController.ts');
  let sessions=[{id:'a',pinned:false},{id:'b',pinned:false}];const calls=[];
  const pin=createSessionPinController({read:()=>sessions,update:fn=>{sessions=fn(sessions)},persist:(id,pinned)=>new Promise((resolve,reject)=>calls.push({id,pinned,resolve,reject}))});
  const first=pin('a',true);assert.equal(sessions[0].pinned,true);
  const second=pin('a',false);assert.equal(sessions[0].pinned,false);
  await new Promise(setImmediate);assert.equal(calls.length,1);
  calls[0].resolve(true);await first;await new Promise(setImmediate);assert.equal(calls.length,2);
  calls[1].reject(Error('locked'));await assert.rejects(second,/locked/);
  assert.equal(sessions[0].pinned,true);assert.equal(sessions[1].pinned,false);
});

test('browser policy changes in another window supersede both pending and cached reads',async()=>{
  const {createQueryDispatcher}=loadTypeScript('../src/queryDispatcher.ts');
  const replies=[];
  const invoke=createQueryDispatcher(()=>new Promise(resolve=>replies.push(resolve)));
  const previous=invoke('get_browser_settings');
  const current=invoke('get_browser_settings');
  assert.equal(replies.length,2);
  replies[1]({revision:8}); replies[0]({revision:7});
  await Promise.all([previous,current]);
  const latest=invoke('get_browser_settings');
  assert.equal(replies.length,3);
  replies[2]({revision:9});
  assert.equal((await latest).revision,9);
});

test('plan decisions and current session state always read authoritative data',async()=>{
  const {createQueryDispatcher}=loadTypeScript('../src/queryDispatcher.ts');let calls=0;
  const invoke=createQueryDispatcher(async()=>++calls);
  for(const command of ['get_plan_review','get_session_goal','list_sessions','get_session_usage_totals']){
    const first=await invoke(command);assert.notEqual(await invoke(command),first,command);
  }
  await invoke('get_settings');const before=calls;await invoke('get_settings');assert.equal(calls,before);
  invoke.invalidate();await invoke('get_settings');assert.equal(calls,before+1);
});

test('saved model and personalization changes invalidate settled settings snapshots',async()=>{
  const {createQueryDispatcher}=loadTypeScript('../src/queryDispatcher.ts');let calls=0;
  const invoke=createQueryDispatcher(async()=>++calls);
  for(const mutation of ['update_personalization','clear_anysearch_api_key','harness_models_fetch','harness_provider_connect']){
    await invoke('get_settings');await invoke(mutation);const before=calls;await invoke('get_settings');assert.equal(calls,before+1,mutation);
  }
});
