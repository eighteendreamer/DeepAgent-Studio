const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");
const root = path.resolve(__dirname,"..");
function load(file, requireFn = name => name.startsWith('.')
  ? load(path.join(path.dirname(file), name + '.ts')) : require(name), globals = {}) {
  const module = {exports:{}};
  const js = ts.transpileModule(fs.readFileSync(path.join(root,file),"utf8"), {compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,jsx:ts.JsxEmit.ReactJSX}}).outputText;
  vm.runInNewContext(js,{module,exports:module.exports,require: name => name === "../../i18n" || name === "react-i18next" ? require("./test-i18n.cjs") : requireFn(name),Date,document:{activeElement:{}},...globals});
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

test("elapsed time rolls once per second and keeps its clock across streamed updates", () => {
  let clock = 10000;
  const realNow = Date.now;
  const states = [];
  const effects = [];
  const intervals = new Map();
  let cursor = 0;
  let timers = 0;
  Date.now = () => clock;
  try {
    const { WorkMetaRow } = load("src/components/chat-timeline/WorkMetaRow.tsx", name => {
      if (name === "react") return {
        useState: initial => {
          const index = cursor++;
          if (!(index in states)) states[index] = typeof initial === "function" ? initial() : initial;
          return [states[index], value => { states[index] = typeof value === "function" ? value(states[index]) : value; }];
        },
        useEffect: (effect, dependencies) => {
          const index = cursor++;
          const previous = effects[index];
          if (previous && dependencies.every((value, i) => value === previous.dependencies[i])) return;
          previous?.cleanup?.();
          effects[index] = { dependencies, cleanup: effect() };
        },
      };
      if (name === "../arc/input/input") return { RollingNumber: "rolling-number" };
      if (name === "./WorkingOrb") return { WorkingOrb: "orb" };
      if (name === "./CollapseBlurPanel") return { CollapseChevron: "chevron" };
      if (name === "../shadcn/button") return { Button: "button" };
      if (name === "./format") return load("src/components/chat-timeline/format.ts");
      if (name === "./processDisclosure") return load("src/components/chat-timeline/processDisclosure.ts");
      return require(name);
    }, { window: { setInterval, clearInterval } });
    function find(node, predicate) {
      if (Array.isArray(node)) return node.flatMap(child => find(child, predicate));
      if (!node || typeof node !== "object") return [];
      return [...(predicate(node) ? [node] : []), ...find(node.props?.children, predicate)];
    }
    const draw = (processing = true, count = 10) => {
      cursor = 0;
      return WorkMetaRow({ processing, totalMs: 3000, expanded: true, onToggle() {},
        activity: { id: "run", phase: processing ? "working" : "settled", generation: 0,
          startedAt: 10000, progress: { kind: "tool_arguments", argumentChars: count } } });
    };
    const initial = draw();
    const time = find(initial, node => node.props?.["data-elapsed-time"] !== undefined)[0];
    assert.ok(time, "elapsed time has a stable slot, including the first second");
    assert.equal(find(time, node => node.type === "rolling-number")[0].props.word, "0");
    assert.equal(intervals.size, 1);
    for (let count = 20; count < 100; count += 20) {
      clock += 150;
      draw(true, count);
    }
    assert.equal(timers, 1, "progress packets must not restart the clock");
    clock = 13000;
    intervals.values().next().value();
    const elapsed = find(draw(), node => node.type === "rolling-number")[0];
    assert.equal(elapsed.props.word, "3");
    assert.equal(elapsed.props.fast, true);
    draw(false);
    assert.equal(intervals.size, 0, "settling stops the timer");
  } finally {
    Date.now = realNow;
  }

  function setInterval(callback, delay) {
    assert.equal(delay, 1000, "use a seconds clock, not a frame loop");
    const id = ++timers;
    intervals.set(id, callback);
    return id;
  }
  function clearInterval(id) { intervals.delete(id); }
});

test("the visual verification stream retains one admission time while character counts change", () => {
  const filename = path.join(root, "scripts/stream-order-verification.tsx");
  const ast = ts.createSourceFile(filename, fs.readFileSync(filename, "utf8"), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const fixture = ast.statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === "Fixture");
  const states = [];
  let cursor = 0;
  let clock = 10000;
  const module = { exports: {} };
  const context = {
    module, exports: module.exports, require,
    Date: { now: () => clock }, noResend() {},
    useEffect() {}, useMemo: fn => fn(),
    useState: initial => {
      const index = cursor++;
      if (!(index in states)) states[index] = typeof initial === "function" ? initial() : initial;
      return [states[index], value => { states[index] = value; }];
    },
    Button: "button", MessageTurn: "turn", ProcessStoreContext: { Provider: "provider" },
    ...load("src/components/chat-timeline/processDisclosure.ts"),
    ...load("src/components/chat-timeline/chatMessageMapper.ts"),
    ...load("src/components/chat-timeline/groupTurns.ts"),
    ...load("src/components/chat-timeline/orderedToolParts.ts"),
  };
  vm.runInNewContext(ts.transpileModule(fixture.getText(ast) + "\nmodule.exports = Fixture;", {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
  }).outputText, context);
  const read = () => {
    cursor = 0;
    return module.exports().props.children.props.children[1].props.turn.activity;
  };
  read();
  states[0] = 1;
  const first = read();
  clock += 4000;
  states[1] = 5000;
  const next = read();
  assert.equal(next.progress.argumentChars, 5000);
  assert.equal(next.startedAt, first.startedAt, "streaming must not reset the start time every 150ms");
});
test("steps share the popup motion and changes open the workspace directly",()=>{
  const source=fs.readFileSync(path.join(root,"src/components/ComposerActivityBar.tsx"),"utf8");
  assert.equal((source.match(/motionTone="compact"/g)||[]).length,1);
  assert.match(source,/data-composer-changes/);
  assert.doesNotMatch(source,/active === "changes"/);
  const surface=fs.readFileSync(path.join(root,"src/components/ui/SpringSurface.tsx"),"utf8");
  assert.match(surface,/createPopupReveal\(node\)/);
  assert.doesNotMatch(surface,/motionTone === "compact"/);
});
