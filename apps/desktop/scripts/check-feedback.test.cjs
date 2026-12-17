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
test('feedback paper narrows from the top, enters the channel and reverses without gaps',()=>{
  const js=ts.transpileModule(fs.readFileSync(path.join(__dirname,'../src/components/feedback/paperStrips.ts'),'utf8'),{
    compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022},
  }).outputText;
  const motion={};
  new Function('exports','require',js)(motion,()=>({}));
  const panel={width:510,height:500,left:245,top:170,bottom:670};
  const channel={left:290,top:-50,width:420,height:160};
  const frame=(i,p)=>motion.stripFrame(panel,channel,i,p);
  assert.equal(frame(0,0).topWidth,1);
  assert.ok(frame(0,.4).topWidth<frame(39,.4).topWidth);
  assert.equal(frame(39,1).opacity,0);
  for(const p of [0,.2,.4,.6,.8,1]){
    for(let i=0;i<40;i++){
      const v=frame(i,p);
      assert.ok(v.topWidth>=0&&v.bottomWidth<=1&&v.height>0);
      if(i>0){
        const prev=frame(i-1,p);
        assert.ok(Math.abs(v.topWidth-prev.bottomWidth)<1e-6);
        assert.ok(Math.abs(v.y+12.5-prev.y-(prev.height+v.height)*6.25)<1e-6);
      }
    }
  }
});
test('desktop actions only record categorical context and remove global listeners',async()=>{
  const js=ts.transpileModule(fs.readFileSync(path.join(__dirname,'../src/uiDiagnostics.ts'),'utf8'),{
    compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022},
  }).outputText;
  const api={},logs=[],listeners=new Map();
  const surface={
    addEventListener:(kind,fn)=>listeners.set(kind,fn),
    removeEventListener:(kind,fn)=>{assert.equal(listeners.get(kind),fn);listeners.delete(kind)},
  };
  class Target {
    closest(selector){return selector==='[data-session-id]'?this:null}
    get textContent(){throw Error('must not read user text')}
  }
  new Function('exports','require','document','window','Element',js)(
    api,()=>({getInvoke:()=>async(name,args)=>logs.push([name,args])}),surface,surface,Target);
  const stop=api.observeActions('private-plugin-id',()=>null);
  listeners.get('click')({isTrusted:true,target:new Target()});
  listeners.get('error')({message:'private error'});
  stop();
  assert.equal(listeners.size,0);
  assert.deepEqual(logs[1],['record_ui_action',{interaction:{view:'plugin',action:'session',target:'open_session'},runId:null}]);
  assert.doesNotMatch(JSON.stringify(logs),/private/);
});
new Function('exports','require',code)(lib,()=>({getInvoke:()=>async (name,params)=>calls.push({name,params})}));

test('only valid feedback IDs are copied and a clipboard failure preserves the receipt',async t=>{
  const clipboard=[];
  const api={};
  let denied=false;
  new Function('exports','require',code)(api,()=>({
    getInvoke:()=>async (command,{id})=>{
      assert.equal(command,'feedback_copy_receipt');
      if(denied)throw new Error('clipboard denied');
      clipboard.push(id);
      return true;
    },
  }));
  const id='FB-1234567890ABCDEF';
  const mock=t.mock.method(globalThis,'fetch',async()=>Response.json({feedbackId:'invalid'}));
  const submit=()=>api.submitFeedback('/api/v1/feedback',new FormData());
  assert.deepEqual(await submit(),{error:'receipt'});
  assert.deepEqual(clipboard,[]);
  mock.mock.mockImplementation(async()=>Response.json({feedbackId:id}));
  assert.deepEqual(await submit(),{id,copied:true});
  denied=true;
  assert.deepEqual(await submit(),{id,copied:false});
  assert.deepEqual(clipboard,[id]);
  assert.equal(mock.mock.calls.length,3);
});

test('feedback chooses the latest failure, preserves explicit target, never substitutes a missing run',()=>{
  const a={id:'a',status:'succeeded'}, b={id:'b',status:'failed'}, c={id:'c',status:'blocked'};
  assert.equal(lib.recommended([a,b,c]),b);
  assert.equal(lib.recommended([a,b,c],'c'),c);
  assert.equal(lib.recommended([a,b,c],'missing'),undefined);
  assert.equal(lib.recommended([a]),a);
});

test('missing or rejected receipt IPC never asks for browser clipboard access',async t=>{
  const id='FB-1234567890ABCDEF';
  t.mock.method(globalThis,'fetch',async()=>Response.json({feedbackId:id}));
  let writes=0;
  for (const [invoke,expected] of [[null,false],[async()=>{throw Error('missing command')},false],[async()=>false,true]]) {
    const api={};
    new Function('exports','require',code)(api,()=>({
      getInvoke:()=>invoke, writeClipboardText:async text=>{assert.equal(text,id);writes++},
    }));
    const result=await api.submitFeedback('/api/v1/feedback',new FormData());
    assert.deepEqual(result,{id,copied:expected});
    assert.equal(writes,Number(expected));
  }
  assert.equal(writes,1);
});

test('upload errors go to the shared toast without setting a form error',()=>{
  const source=fs.readFileSync(path.join(__dirname,'../src/components/feedback/FeedbackDialog.tsx'),'utf8');
  const finish=source.slice(source.indexOf('finish(result)'),source.indexOf('setTransfer(null)'));
  assert.match(finish,/message\.error\(t\(`feedback\.errors\.\$\{result\.error/);
  assert.doesNotMatch(finish,/setError\(/);
});

test('large approved logs round trip through gzip and only explicit format rejection allows a plain retry',async t=>{
  const api={};
  new Function('exports','require',code)(api,()=>({getInvoke:()=>async()=>true}));
  const log=JSON.stringify({turns:Array(2000).fill({event:"tool_started"})});
  const draft={...api.emptyDraft,text:'example'};
  const sent=[];
  let reject='invalid';
  t.mock.method(globalThis,'fetch',async(_,options)=>{
    const body=options.body;
    const file=body.get('snapshot_gzip');
    sent.push({file,id:body.get('id'),raw:body.get('snapshot')});
    if(file)return Response.json({error:reject},{status:reject==='invalid'?400:502});
    return Response.json({feedbackId:'FB-1234567890ABCDEF'});
  });
  const submit=()=>api.submitFeedback('/api/v1/feedback',api.feedbackBody('uuid',draft,log));
  assert.equal((await submit()).copied,true);
  assert.equal(sent.length,2);
  assert.equal(sent[0].file.type,'application/gzip');
  assert.equal(sent[0].raw,null);
  assert.ok(sent[0].file.size<log.length);
  assert.equal(require('node:zlib').gunzipSync(await sent[0].file.arrayBuffer()).toString(),log);
  assert.deepEqual(sent[1],{file:null,id:'uuid',raw:log});
  reject='upload';
  assert.equal((await submit()).error,'upload');
  assert.equal(sent.length,3);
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

test('an explicit live dev configuration uses the local feedback relay, production stays direct',()=>{
  const live='https://fsnode.pantoria.cn/api/v1/feedback';
  assert.equal(lib.endpoint(live,true),'/api/v1/feedback');
  assert.equal(lib.endpoint(live,false),live);
  assert.equal(lib.isSimulator(lib.endpoint(live,true)),false);
  assert.equal(lib.endpoint(undefined,true),undefined);
});

test('feedback reports simulator unavailability, timeout, missing receipts and service errors separately',async t=>{
  const local='http://127.0.0.1:18787/api/v1/feedback';
  const live='/api/v1/feedback';
  const body=lib.feedbackBody('id',{...lib.emptyDraft,text:'test'});
  const mock=t.mock.method(globalThis,'fetch',async()=>{throw new TypeError('failed to fetch')});
  assert.equal((await lib.sendFeedback(local,body)).error,'simulation');
  assert.equal(mock.mock.calls.length,1);
  assert.equal((await lib.sendFeedback(live,body)).error,'network');
  mock.mock.mockImplementation(async()=>{throw new DOMException('timeout','TimeoutError')});
  assert.equal((await lib.sendFeedback(live,body)).error,'timeout');
  for(const [status,payload,expected] of [[403,'{}','origin'],[200,'<html>','receipt'],[502,'bad gateway','service'],[502,'{"error":"upload"}','upload'],[400,'{"error":"consent"}','consent']]){
    mock.mock.mockImplementation(async()=>new Response(payload,{status}));
    assert.equal((await lib.sendFeedback(live,body)).error,expected);
  }
});

test('dev relay requires explicit opt-in and forwards only the multipart form to the fixed feedback API',async t=>{
  const http=require('node:http');
  const {once}=require('node:events');
  const js=ts.transpileModule(fs.readFileSync(path.join(__dirname,'feedback-relay.ts'),'utf8'),{
    compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022},
  }).outputText;
  const exports={};
  new Function('exports','require',js)(exports,require);
  const live='https://fsnode.pantoria.cn/api/v1/feedback';
  let handler;
  const enable=target=>exports.feedbackRelay().configureServer({
    config:{env:{VITE_FEEDBACK_URL:target}},middlewares:{use:fn=>{handler=fn}},
  });
  enable(undefined);enable('http://127.0.0.1:18787/api/v1/feedback');assert.equal(handler,undefined);
  enable(live);
  const server=http.createServer((req,res)=>handler(req,res,()=>{res.writeHead(404);res.end()}));
  server.listen(0,'127.0.0.1');await once(server,'listening');t.after(()=>server.close());
  const origin=`http://127.0.0.1:${server.address().port}`;
  const send=globalThis.fetch;
  const upstream=t.mock.method(globalThis,'fetch',async (url,options)=>{
    assert.equal(url,live);
    assert.deepEqual(Object.keys(options.headers).sort(),['content-length','content-type']);
    const form=await new Request(url,options).formData();
    assert.equal(form.get('description'),'联调测试');
    assert.equal(form.getAll('screenshot').length,2);
    return Response.json({feedbackId:'FB-1234567812345678'});
  });
  const body=new FormData();body.set('description','联调测试');
  for(let i=0;i<2;i++)body.append('screenshot',new Blob(['img']),'demo.png');
  const url=origin+'/api/v1/feedback';
  assert.equal((await send(url,{method:'POST',headers:{origin:'https://example.org'},body})).status,403);
  assert.equal((await send(url+'?test',{method:'POST',headers:{origin},body})).status,404);
  assert.equal(upstream.mock.calls.length,0);
  const result=await send(url,{method:'POST',headers:{origin},body});
  assert.equal(result.status,200);assert.equal((await result.json()).feedbackId,'FB-1234567812345678');
  assert.equal(upstream.mock.calls.length,1);
});

test('session titles stay unchanged and only duplicate menu entries receive a separate timestamp',()=>{
  const rows=[
    {id:'a',title:'新对话',updated_at:1797437000000},
    {id:'b',title:'中文问候',updated_at:1797437001000},
    {id:'c',title:null,updated_at:1797437002},
    {id:'d',title:' 新对话 ',updated_at:0},
  ];
  const options=lib.sessionOptions(rows,'新对话');
  assert.deepEqual(options.map(o=>o.title),['新对话','中文问候','新对话','新对话']);
  assert.deepEqual(options.map(o=>o.id),['a','b','c','d']);
  assert.deepEqual(options.map(o=>o.updated?.getTime()),[1797437000000,undefined,1797437002000,undefined]);
});
