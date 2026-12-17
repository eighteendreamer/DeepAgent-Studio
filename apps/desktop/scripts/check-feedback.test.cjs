const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const ts = require('typescript');
const code = ts.transpileModule(fs.readFileSync(path.join(__dirname,'../src/components/feedback/feedback.ts'),'utf8'), {
  compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022},
}).outputText;
const lib = {};
const calls = [];
new Function('exports','require',code)(lib,()=>({getInvoke:()=>async (name,params)=>calls.push({name,params})}));

test('feedback chooses the latest failure, preserves explicit target, never substitutes a missing run',()=>{
  const a={id:'a',status:'succeeded'}, b={id:'b',status:'failed'}, c={id:'c',status:'blocked'};
  assert.equal(lib.recommended([a,b,c]),b);
  assert.equal(lib.recommended([a,b,c],'c'),c);
  assert.equal(lib.recommended([a,b,c],'missing'),undefined);
  assert.equal(lib.recommended([a]),a);
});

test('only local IPC receives identifiers, only authorized bug reports contain snapshots',async()=>{
  const scope={session:'private',turns:[{id:'1',label:'private'},{id:'2'}]};
  await lib.snapshot(scope);
  assert.deepEqual(calls[0],{name:'feedback_preview',params:{sessionId:'private',runIds:['1','2']}});
  const draft={...lib.emptyDraft,scope,text:'example',images:[new File(['image'],'private.png')]};
  for(const [kind,approved] of [['idea','log'],['bug',undefined],['other','log']]){
    const body=lib.feedbackBody('uuid',{...draft,kind},approved);
    assert.deepEqual([...body.keys()],['id','description','kind','consent','screenshot']);
    assert.equal(body.get('screenshot').name,'image-1');
    assert.equal(body.get('consent'),'false');
  }
  assert.equal(lib.feedbackBody('uuid',draft,'unchanged').get('snapshot'),'unchanged');
});

test('release defaults to the public feedback service and rejects invalid overrides',()=>{
  assert.equal(lib.endpoint(undefined,false),'https://fsnode.pantoria.cn/api/v1/feedback');
  assert.equal(lib.endpoint(undefined,true),undefined);
  for(const url of ['','http://localhost/api/v1/feedback','https://example.com/','https://example.com/api/v1/feedback?a=1']){
    assert.equal(lib.endpoint(url,false),undefined);
  }
  const url='https://feedback.example.com/api/v1/feedback';
  assert.equal(lib.endpoint(url,false),url);
});

test('the local simulator identifies itself before receiving any content and returns a marked receipt',async t=>{
  const url='http://127.0.0.1:18787/api/v1/feedback';
  assert.equal(lib.isSimulator(url),true);
  assert.equal(lib.isSimulator('https://fsnode.pantoria.cn/api/v1/feedback'),false);
  const requests=[];
  let verified=false;
  t.mock.method(globalThis,'fetch',async (target,options)=>{
    requests.push([target,options.method]);
    const headers=verified?{'X-Feedback-Mode':'local-simulation'}:{};
    if(options.method==='OPTIONS') return Response.json({ok:true},{headers});
    return Response.json({feedbackId:'FB-0123456789ABCDEF'},{headers});
  });
  const form=lib.feedbackBody('id',{...lib.emptyDraft,text:'example'});
  assert.equal((await lib.sendFeedback(url,form)).error,'simulation');
  assert.deepEqual(requests,[[url,'OPTIONS']]);
  verified=true;
  assert.equal((await lib.sendFeedback(url,form)).id,'FB-0123456789ABCDEF');
  assert.deepEqual(requests.at(-1),[url,'POST']);
});

test('feedback uses Arc UI controls without always-visible helper paragraphs',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../src/components/feedback/FeedbackDialog.tsx'),'utf8');
  assert.doesNotMatch(source,/<select\b|<option\b|feedback\.(scopeNote|includes|local|about|privacy)"/);
  assert.match(source,/<DropdownMenu\b/);
  assert.match(source,/<SortableDataTable\b/);
  assert.match(source,/<Checkbox\s+data-feedback-consent/);
});

test('feedback categories keep equal columns and the selected border inside the scroll area',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../src/components/feedback/FeedbackDialog.tsx'),'utf8');
  const group=source.slice(source.indexOf('<fieldset disabled={busy}'),source.indexOf('onClick=',source.indexOf('data-kind={kind}')));
  assert.match(group,/grid-cols-3/);
  assert.match(group,/variant="outline"/);
  assert.match(group,/aria-pressed:border-/);
  assert.doesNotMatch(group,/\bring-1\b/);
});
