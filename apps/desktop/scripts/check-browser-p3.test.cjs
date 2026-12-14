const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');
const { exportPreferences, parsePreferences } = loadTypeScript('../src/components/settings/browserPreferences.ts');
const script = fs.readFileSync(require.resolve('../src-tauri/src/workspace_browser_webmcp.js'), 'utf8');
const tick = () => new Promise(setImmediate);

test('portable preferences exclude permissions, paths, data and unknown versions', () => {
  const portable = { web_links:'builtin', local_links:'system', selection_only:true, ask_destination:true, show_full_url:false };
  const text = exportPreferences({ ...portable, webmcp_enabled:true, download_dir:'no', origins:{}, revision:5 });
  assert.deepEqual(JSON.parse(JSON.stringify(parsePreferences(text))), portable);
  for (const preferences of [{}, {autofill:true}, {webmcp_enabled:true}, {show_full_url:1}, {web_links:'invalid'}, {cookies:[]}]) {
    assert.throws(() => parsePreferences(JSON.stringify({version:1,preferences})));
  }
  assert.throws(() => parsePreferences(JSON.stringify({version:2,preferences:portable})));
  assert.throws(() => parsePreferences(JSON.stringify({version:1,preferences:portable,extra:true})));
});

function fixture() {
  const window = new EventTarget();
  window.top = window;
  const context = new EventTarget();
  const origin = 'https://example.test';
  const tool = { source:window, origin, name:'echo', description:'Test' };
  context.getTools = async () => [tool, {...tool,source:{}}, {...tool,origin:'https://other.test'}, {...tool,annotations:{debugging:true}}];
  context.executeTool = async (entry, input) => { assert.equal(entry,tool); return JSON.stringify(input); };
  const globals = { window, location:{origin}, isSecureContext:true, document:{modelContext:context}, navigator:{}, AbortController };
  const run = vm.runInNewContext('(' + script + ')', globals);
  const poll = async id => { await tick(); return run({action:'poll',id}); };
  const list = async () => {
    assert(run({action:'webmcp_list_tools',id:'first'}).pending);
    const {tools} = await poll('first');
    assert.equal(tools.length,1);
    return {action:'webmcp_call_tool', name:tools[0].name, ref:tools[0].ref, input:{value:42}, id:'second'};
  };
  return { run, poll, list, context, globals, window };
}

test('WebMCP rejects missing APIs, insecure pages and subframes', () => {
  for (const patch of [{document:{}},{isSecureContext:false},{window:{top:{}}}]) {
    const {globals,run} = fixture();
    Object.assign(globals,patch);
    assert.match(run({action:'webmcp_list_tools'}).error,/unavailable/);
  }
});

test('WebMCP uses the discovered same-origin object and rejects a changed registration', async () => {
  const {run,poll,list,context} = fixture();
  const request = await list();
  run(request);
  assert.equal((await poll(request.id)).result,'{"value":42}');
  context.dispatchEvent(new Event('toolchange'));
  run(request);
  assert.match((await poll(request.id)).error,/expired/);
});

for (const event of ['toolchange','pagehide','cancel']) {
  test('WebMCP aborts pending work on ' + event, async () => {
    const {run,poll,list,window,context} = fixture();
    let signal;
    context.executeTool = (_,input,options) => { signal = options.signal; return new Promise(()=>{}); };
    const request = await list();
    run(request);
    assert(!signal.aborted);
    if (event === 'cancel') run({action:'cancel',id:request.id});
    else (event==='pagehide'?window:context).dispatchEvent(new Event(event));
    assert(signal.aborted);
    assert((await poll(request.id)).error);
  });
}
