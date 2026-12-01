const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");
const root = path.resolve(__dirname,"..");
function load(file, requireFn = require) {
  const module = {exports:{}};
  const js = ts.transpileModule(fs.readFileSync(path.join(root,file),"utf8"), {compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,jsx:ts.JsxEmit.ReactJSX}}).outputText;
  vm.runInNewContext(js,{module,exports:module.exports,require:requireFn,Date,document:{activeElement:{}}});
  return module.exports;
}
test("process panels change layout immediately, unmount closed details, and preserve accessibility",()=>{
  let effect;const node={contains:()=>false};
  const {CollapseBlurPanel}=load("src/components/chat-timeline/CollapseBlurPanel.tsx",id=>{
    if(id==="react")return {useRef:()=>({current:node}),useLayoutEffect:fn=>{effect=fn;}};
    if(id==="lucide-react")return {ChevronRight:"ChevronRight"};
    if(id==="../shadcn/utils")return {cn:(...parts)=>parts.filter(Boolean).join(" ")};
    if(id==="react/jsx-runtime")return {jsx:(type,props)=>({type,props}),jsxs:(type,props)=>({type,props})};
    return {};
  });
  const closed=CollapseBlurPanel({open:false,children:"large code"});
  assert.equal(closed.type,"div","process layout must not wait for a height spring");
  assert.equal(closed.props.hidden,true);assert.equal(closed.props.children,null);
  effect();assert.equal(node.inert,true);
  const open=CollapseBlurPanel({open:true,children:"large code"});
  assert.equal(open.props.hidden,false);assert.equal(open.props["aria-hidden"],false);
  assert.equal(open.props.children,"large code");assert.equal(open.props.style?.height,undefined);
  effect();assert.equal(node.inert,false);
});
test("run progress separates content generation, execution and verification and ignores older steps",()=>{
  const {projectTurnProgress,progressLabel}=load("src/components/chat-timeline/processDisclosure.ts");
  let activity={id:"run",phase:"working",generation:0,startedAt:1000};
  activity=projectTurnProgress(activity,"model_request_started",{step:4},1100);
  assert.equal(progressLabel(activity.progress),"等待模型响应");
  activity=projectTurnProgress(activity,"model_tool_progress",{step:4,index:0,name:"write_file",argument_chars:2048,complete:false},1200);
  assert.match(progressLabel(activity.progress),/生成文件内容/);
  assert.equal(activity.progress.argumentChars,2048);
  const current=activity;
  assert.equal(projectTurnProgress(activity,"model_tool_progress",{step:3,name:"read_file",argument_chars:5},1300),current);
  activity=projectTurnProgress(activity,"tool_started",{name:"write_file"},1400);
  assert.match(progressLabel(activity.progress),/写入文件/);
  activity=projectTurnProgress(activity,"verification_started",{kind:"adversarial"},1500);
  assert.match(progressLabel(activity.progress),/审查/);
  assert.equal(activity.startedAt,1000,"timer is anchored to admission, not sum of tool execution times");
});
test("task popovers use compact motion without changing other menus",()=>{
  const source=fs.readFileSync(path.join(root,"src/components/ComposerActivityBar.tsx"),"utf8");
  assert.equal((source.match(/motionTone="compact"/g)||[]).length,2);
  const surface=fs.readFileSync(path.join(root,"src/components/ui/SpringSurface.tsx"),"utf8");
  assert.match(surface,/motionTone === "compact"/);
});
