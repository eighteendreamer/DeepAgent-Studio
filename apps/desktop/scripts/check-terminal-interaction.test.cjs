const assert = require('node:assert/strict');
const { test } = require('node:test');
const { Worker: NodeWorker } = require('node:worker_threads');
const { terminalLoader } = require('./terminal-test-loader.cjs');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');

const terminalFile = path.join(__dirname, '../src/components/plugins/TerminalPlugin.tsx');
const terminalAst = ts.createSourceFile(terminalFile, readFileSync(terminalFile, 'utf8'), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);

function terminalCallback(name, context, accept = () => true) {
  let found;
  function visit(node) {
    if (ts.isVariableDeclaration(node) && node.name.getText(terminalAst) === name && accept(node)) found = node;
    ts.forEachChild(node, visit);
  }
  visit(terminalAst); assert.ok(found, name);
  const source = `const ${found.getText(terminalAst)};\n${name};`;
  return vm.runInNewContext(ts.transpileModule(source, { compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS } }).outputText, context);
}

function terminalLayout() {
  const calls = [], timers = new Map(), frames = new Map(), errors = [];
  let id = 0;
  const term = { cols:80, rows:24, resize(cols, rows) { calls.push(['screen',cols,rows]); this.cols=cols; this.rows=rows; }, modes:{bracketedPasteMode:false} };
  const controller = { resize:async (cols,rows)=>{calls.push(['pty',cols,rows]);}, write:async data=>{calls.push(['input',data]);} };
  const context = {
    useCallback:fn=>fn, termRef:{current:term}, fitRef:{current:{proposeDimensions:()=>context.size}},
    containerRef:{current:{getBoundingClientRect:()=>context.rect}}, activeRef:{current:true}, controllerRef:{current:controller},
    layoutFrame:{current:null}, resizeTimer:{current:null}, size:{cols:80,rows:24}, rect:{width:800,height:400}, setError:error=>errors.push(error),
    window:{
      setTimeout(fn) { const key=++id; timers.set(key,fn); return key; }, clearTimeout:key=>timers.delete(key),
      requestAnimationFrame(fn) { const key=++id; frames.set(key,fn); return key; }, cancelAnimationFrame:key=>frames.delete(key),
    },
  };
  context.syncLayout = terminalCallback('syncLayout',context);
  const schedule = terminalCallback('scheduleLayout',context);
  const flush = queue => { const pending=[...queue.values()]; queue.clear(); pending.forEach(fn=>fn()); };
  return { context, term, controller, calls, errors, timers, frames, schedule, settle:()=>{flush(timers);flush(frames);} };
}

test('rapid panel resizing coalesces both screen and PTY grids, including a pending animation frame', () => {
  const layout = terminalLayout();
  for (let rows=25;rows<100;rows++) {
    layout.context.size={cols:100,rows}; layout.schedule(true);
    assert.equal(layout.calls.length,0, 'screen must not reflow before the PTY resize is scheduled');
    assert.equal(layout.timers.size,1);
  }
  const timer=[...layout.timers.values()][0]; layout.timers.clear(); timer();
  assert.equal(layout.frames.size,1);
  layout.context.size={cols:120,rows:30}; layout.schedule(true);
  assert.equal(layout.frames.size,0, 'new measurements cancel a stale frame');
  layout.settle();
  assert.deepEqual(layout.calls,[['screen',120,30],['pty',120,30]]);
});

test('hidden or unmeasurable terminal grids never resize either side', () => {
  const layout = terminalLayout();
  layout.context.size={cols:90,rows:30}; layout.schedule(true); layout.context.activeRef.current=false; layout.settle();
  assert.deepEqual(layout.calls,[]);
  layout.context.activeRef.current=true;
  for (const size of [undefined,{cols:NaN,rows:30},{cols:90,rows:Infinity}]) {
    layout.context.size=size; assert.equal(layout.context.syncLayout(true),null);
  }
  layout.context.size={cols:90,rows:30}; layout.context.rect={width:0,height:400};
  assert.equal(layout.context.syncLayout(true),null);
  assert.deepEqual(layout.calls,[]);
});

test('input before the pending fit flushes the grid ahead of keyboard and pasted commands', async () => {
  for (const method of ['send','paste']) {
    const layout=terminalLayout();
    layout.context.size={cols:100,rows:40}; layout.schedule(true);
    const controls=terminalCallback('controls',{...layout.context,controller:layout.controller,term:layout.term,acceptsInput:true,status:{locked:false,control:'user'},bootstrap:Promise.resolve(),dirtyInput:false,binary:{busy:false},bracketPaste:text=>text});
    await controls[method]('echo aligned',true);
    assert.deepEqual(layout.calls,[['screen',100,40],['pty',100,40],['input',`echo aligned${method==='paste'?'\r':''}`]]);
  }
});

test('PTY resize failures remain visible and initial measurement does not notify an unopened PTY', async () => {
  const layout=terminalLayout(); layout.context.size={cols:100,rows:40};
  layout.context.syncLayout(false);
  assert.deepEqual(layout.calls,[['screen',100,40]]);
  layout.controller.resize=async()=>{throw Error('PTY resize rejected');};
  layout.context.syncLayout(true); await Promise.resolve();
  assert.match(layout.errors[0],/PTY resize rejected/);
});

test('local ConPTY growth leaves existing scrollback outside the redraw region without changing SSH or Unix behavior', async () => {
  const { Terminal } = require('@xterm/xterm');
  for (const [isRemote, userAgent, conpty] of [[false,'Windows NT 10.0',true],[true,'Windows NT 10.0',false],[false,'Linux',false]]) {
    const term = terminalCallback('term',{
      Terminal, isRemote, navigator:{userAgent}, fontFamily:'monospace', TERMINAL_FONT_SIZE:13, terminalTheme:{},
    },node=>ts.isNewExpression(node.initializer));
    try {
      assert.equal(term.options.windowsPty?.backend,conpty?'conpty':undefined);
      term.resize(80,12);
      await new Promise(resolve=>term.write(Array.from({length:100},(_,i)=>`history ${i}\r\n`).join('')+'prompt> ',resolve));
      const base=term.buffer.active.baseY;
      term.resize(80,15);
      assert.equal(term.buffer.active.baseY,conpty?base:base-3,'ConPTY redraw must not pull history back into the viewport');
    } finally { term.dispose(); }
  }
});

test('broadcast preserves captured targets and reports individual failures without replaying successful targets', async () => {
  const { dispatchTerminalInput } = terminalLoader()('terminalInputDispatch');
  const calls = [], a = { paste: async (...args) => calls.push(['a', ...args]) }, b = { paste: async () => { throw Error('locked'); } };
  const failures = await dispatchTerminalInput([{ id:'a', label:'host A', handle:a }, { id:'b', label:'host B', handle:b }], id => id==='a'?a:b, 'echo hi', false, true);
  assert.equal(calls.length, 1); assert.equal(calls[0][2], true, 'paste and Enter use one operation');
  assert.equal(failures.length, 1); assert.match(failures[0], /host B.*locked/);
  const replaced = await dispatchTerminalInput([{ id:'a', label:'host A', handle:a }], () => ({ paste:async()=>calls.push('wrong') }), 'payload', false, false);
  assert.equal(calls.length, 1); assert.match(replaced[0], /changed/);
});

test('recording enforces shared budgets and discarding releases only its own allocation', () => {
  const load = terminalLoader(), { TerminalBudget } = load('terminalBudget'), { TerminalRecording, parseCast } = load('terminalRecording');
  const budget = new TerminalBudget(300), a = new TerminalRecording(80,24,()=>0,budget), b = new TerminalRecording(80,24,()=>0,budget);
  a.output('x'.repeat(100)); assert.throws(()=>b.output('x'.repeat(100)), /shared/);
  a.dispose(); a.dispose(); b.output('x'.repeat(100)); b.dispose();
  assert.throws(()=>b.output('closed'), /discarded/);
  const invalid = ['{"version":2,"width":0,"height":24}', '{"version":2,"width":80,"height":24}\n[0,"r","99999x24"]', '{"version":2,"width":80,"height":24}\n[-1,"o","bad"]'];
  for (const cast of invalid) assert.throws(()=>parseCast(cast));
});

test('regex uses display cells for emoji and wide characters; disabling clears existing decorations', async () => {
  let pending; const disposed = [];
  class Worker { constructor() { pending=this; } postMessage() {} terminate() {} }
  const { TerminalHighlighter } = terminalLoader({ Worker })('terminalHighlight');
  const chars = [{c:'😀',w:2},{c:'',w:0},{c:'中',w:2},{c:'',w:0},{c:'X',w:1}];
  const row = { length:5, translateToString:()=> '😀中X', getCell:i=>({getChars:()=>chars[i].c,getWidth:()=>chars[i].w}) };
  const decorations=[];
  const term={ cols:80,rows:1, buffer:{active:{type:'normal',viewportY:0,length:1,baseY:0,cursorY:0,getLine:()=>row}},
    registerMarker:()=>({dispose:()=>disposed.push('marker')}),
    registerDecoration:options=>{decorations.push(options);return {dispose:()=>disposed.push('decoration')};} };
  const highlighter=new TerminalHighlighter(term,[{id:'x',pattern:'X',enabled:true,color:'#ef4444'}],message=>assert.fail(message));
  highlighter.render(); pending.onmessage({data:{ready:true}});
  pending.onmessage({data:{hits:[{line:0,start:2,end:3,color:'#ef4444'}]}});
  assert.equal(decorations[0].x,2); assert.equal(decorations[0].width,2);
  highlighter.configure([]); assert.equal(disposed.length,2); highlighter.dispose();
});

test('catastrophic regex is terminated in a real worker while the caller stays responsive', { timeout:3000 }, async () => {
  const { findHighlights } = terminalLoader()('highlightRegex');
  const workers = [];
  class Worker {
    constructor() {
      this.inner = new NodeWorker("const {parentPort}=require('node:worker_threads'); const find="+findHighlights.toString()+"; parentPort.on('message',m=>parentPort.postMessage({hits:find(m.lines,m.rules)})); parentPort.postMessage({ready:true});", {eval:true});
      this.inner.on('message',data=>this.onmessage?.({data}));
      this.inner.on('error',error=>this.onerror?.(error)); workers.push(this);
    }
    postMessage(data) { this.inner.postMessage(data); }
    terminate() { this.stopped=true; void this.inner.terminate(); }
  }
  const { TerminalHighlighter } = terminalLoader({ Worker })('terminalHighlight');
  const row={translateToString:()=> 'a'.repeat(2000)+'!'};
  const term={rows:1,buffer:{active:{type:'normal',viewportY:0,length:1,getLine:()=>row}}};
  let reported; const failure = new Promise(resolve=>{reported=resolve});
  const highlighter=new TerminalHighlighter(term,[{id:'evil',pattern:'(a+)+$',enabled:true,color:'#ef4444'}],reported);
  highlighter.render();
  assert.match(await failure, /time limit/); assert.equal(workers[0].stopped,true); highlighter.dispose();
});

test('slow worker startup does not consume the regex budget and viewport updates reuse the ready worker', () => {
  const workers=[], timers=new Map(); let id=0;
  class Worker {
    constructor() { this.messages=[]; workers.push(this); }
    postMessage(data) { this.messages.push(data); }
    terminate() { this.stopped=true; }
  }
  const { TerminalHighlighter } = terminalLoader({ Worker,
    setTimeout(fn, ms) { const key=++id; timers.set(key,{fn,ms}); return key; },
    clearTimeout(key) { timers.delete(key); },
  })('terminalHighlight');
  const buffer={type:'normal',viewportY:0,length:1,getLine:()=>({translateToString:()=> 'normal prompt'})};
  const highlighter=new TerminalHighlighter({rows:1,buffer:{active:buffer}},[{id:'default',pattern:'error',enabled:true,color:'#ef4444'}],message=>assert.fail(message));
  highlighter.render(); highlighter.render();
  assert.equal(workers.length,1);
  assert.equal(workers[0].messages.length,0);
  assert.deepEqual([...timers.values()].map(timer=>timer.ms),[10000], '500ms watchdog cannot run while the module is still loading');
  workers[0].onmessage({data:{ready:true}});
  assert.deepEqual([...timers.values()].map(timer=>timer.ms),[500]);
  assert.equal(workers[0].messages.length,1);
  workers[0].onmessage({data:{hits:[]}});
  assert.equal(timers.size,0);
  highlighter.render();
  assert.equal(workers.length,1);
  assert.equal(workers[0].messages.length,2);
  highlighter.configure([]);
  assert.equal(workers[0].stopped,true);
  highlighter.dispose();
  assert.equal(timers.size,0);
});
