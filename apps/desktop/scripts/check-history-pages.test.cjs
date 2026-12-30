const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');
const file = path.resolve(__dirname, '../src/sessionHistory.ts');
function host() {
  const module = {exports:{}};
  vm.runInNewContext(ts.transpileModule(fs.readFileSync(file,'utf8'), {
    compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022},
  }).outputText,{module,exports:module.exports,require: name => { assert.equal(name, "./i18n"); return require("./test-i18n.cjs"); }});
  return module.exports;
}
function page(first,last,cursor='older') {
  return {summary:{id:'a'},conversation:[{id:'m'+first}],timeline:[{sequence:first}],
    stats:{event_count:20}, history_page:{generation:1,through_bytes:999,first_sequence:first,
      last_sequence:last,older_cursor:cursor,stats_scope:'window'}};
}
test('older pages prepend in authority order and preserve existing message objects',()=>{
  const {mergeSessionHistory}=host(); const newest=page(40,59),older=page(20,39);
  const merged=mergeSessionHistory(newest,older);
  assert.equal(merged.conversation[1],newest.conversation[0]);
  assert.equal(merged.conversation[0],older.conversation[0]);
  assert.equal(merged.history_page.first_sequence,20);
  assert.equal(merged.history_page.last_sequence,59);
  assert.equal(merged.summary,newest.summary);
});
test('foreign, overlapping, gapped, rewritten and different-cut pages fail before merge',()=>{
  const {mergeSessionHistory}=host();
  for(const mutate of [p=>p.summary.id='b',p=>p.history_page.generation=2,
    p=>p.history_page.through_bytes=1000,p=>p.history_page.last_sequence=40,
    p=>p.history_page.last_sequence=38]) {
    const older=page(20,39);mutate(older);
    assert.throws(()=>mergeSessionHistory(page(40,59),older));
  }
});
test('page request guard rejects stale navigation, refresh, rewind and new live output',()=>{
  const {canApplyHistoryPage}=host();const base=page(40,59);
  assert.equal(canApplyHistoryPage(base,base,'a',false),true);
  assert.equal(canApplyHistoryPage(base,{...base},'a',false),false);
  assert.equal(canApplyHistoryPage(base,base,'b',false),false);
  assert.equal(canApplyHistoryPage(base,base,'a',true),false);
});

test('settled live buffers retain existing turns and never duplicate older loaded history',()=>{
  const {prependHistoryMessages}=host();
  const current=[{id:'u2',turn:{id:'t2'}},{turn:{id:'t2'}},{id:'marker'}];
  const older=[{id:'u1',turn:{id:'t1'}},{id:'u2',turn:{id:'t2'}},{turn:{id:'t2'}},{id:'marker'}];
  const merged=prependHistoryMessages(older,current);
  assert.equal(merged.length,4);assert.equal(merged[0],older[0]);assert.equal(merged[1],current[0]);
});

function requestHost(name = 'loadOlderHistory') {
  const ast=ts.createSourceFile('App.tsx',fs.readFileSync(path.resolve(__dirname,'../src/App.tsx'),'utf8'),ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
  let callback;
  function visit(node){if(ts.isVariableDeclaration(node)&&node.name.getText(ast)===name)callback=node.initializer.arguments[0].getText(ast);ts.forEachChild(node,visit)}visit(ast);
  assert.ok(callback,'exercise the callback actually wired into App');
  const base=page(40,59),live=new Map();let resolve,reject,calls=0;
  const context={...host(),base,detailRef:{current:base},historyEpoch:{current:1},activeIdRef:{current:'a'},activePendingRunKeyRef:{current:null},
    historyRequest:{current:null},activeRunIdsRef:{current:new Map()},liveTranscripts:{current:live},sessionPrefetch:{invalidate(){}},
    getSessionDetail:()=>{calls++;return new Promise((yes,no)=>{resolve=yes;reject=no})},mapConversationToChatMessages:items=>items,
    setDetail:value=>context.detailRef.current=value,
    setHistoryLoad:value=>context.loading=typeof value==='function'?value(context.loading):value,
    setHistoryOpen:value=>context.opening=typeof value==='function'?value(context.opening):value};
  vm.runInNewContext(ts.transpileModule(`exports.run = ${callback}`,{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}}).outputText,{...context,exports:context});
  return {context,resolve:result=>resolve(result),reject:error=>reject(error),calls:()=>calls};
}
test('actual page callback ignores late navigation, rewind, refresh, run start and changed live output',async()=>{
  for(const mutate of [c=>c.activeIdRef.current='b',c=>c.historyEpoch.current++,c=>c.detailRef.current={...c.base},
    c=>c.activeRunIdsRef.current.set('a','run'),c=>c.liveTranscripts.current.set('a',[{id:'live'}])]){
    const h=requestHost(),before=h.context.detailRef.current;
    const pending=h.context.run();mutate(h.context);const expected=h.context.detailRef.current;
    h.resolve(page(20,39));await pending;
    assert.equal(h.context.detailRef.current,expected);assert.equal(h.context.historyRequest.current,null);
  }
});
test('actual callback coalesces clicks, retains failed history and allows retry',async()=>{
  const h=requestHost(),base=h.context.base;
  const pending=h.context.run();await h.context.run();assert.equal(h.calls(),1);
  h.reject(new Error('synthetic error'));await pending;
  assert.equal(h.context.detailRef.current,base);assert.match(h.context.loading.error,/synthetic error/);
  const retry=h.context.run();h.resolve(page(20,39));await retry;
  assert.equal(h.context.detailRef.current.conversation.length,2);assert.equal(h.context.loading,null);
});

test('a new run during manual reload clears the finished loading indicator without replacing content',async()=>{
  const h=requestHost('reloadHistory'),base=h.context.base;
  const pending=h.context.run();assert.equal(h.context.opening.loading,true);
  h.context.activeRunIdsRef.current.set('a','run');h.resolve(page(60,79));await pending;
  assert.equal(h.context.detailRef.current,base);assert.equal(h.context.opening,null);
});

test('the production durable mapper reuses unchanged messages after older pages are prepended',()=>{
  const ast=ts.createSourceFile('App.tsx',fs.readFileSync(path.resolve(__dirname,'../src/App.tsx'),'utf8'),ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
  const node=ast.statements.find(n=>ts.isFunctionDeclaration(n)&&n.name?.text==='mapConversationToChatMessages');
  const module={exports:{}};vm.runInNewContext(ts.transpileModule(node.getText(ast)+'\nexports.map=mapConversationToChatMessages',{
    compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS},
  }).outputText,{module,exports:module.exports,conversationMessageCache:new WeakMap(),historyProjection:new WeakMap(),mapConversationPart:p=>p});
  const a={id:'a',role:'user',content:'latest',parts:[]},b={id:'b',role:'user',content:'older',parts:[]};
  const page=[a],first=module.exports.map(page),second=module.exports.map([b,a]);
  assert.equal(first,module.exports.map(page));
  assert.equal(first[0],second[1]);
});
