const test=require('node:test'),assert=require('node:assert/strict');
const {loadTypeScript}=require('./audit-workflow-contract.cjs');
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm'),ts=require('typescript');
function fixture(plugins){
 const changes=[],selected=[],jsx=(type,props)=>({type,props});
 const {SidebarPluginHeader}=loadTypeScript('../src/components/SidebarPluginHeader.tsx',{
  react:{useState:()=>[false,next=>changes.push(next)],useRef:()=>({current:null}),useEffect(){}},
  'react/jsx-runtime':{jsx,jsxs:jsx},
  'react-i18next':{useTranslation:()=>({t:(_,o)=>o.defaultValue})},
  'lucide-react':{Bot:'bot',Plus:'plus',X:'x'},
  './plugins/toolIconComponents':{toolIconComponent:()=> 'icon'},
  '../keyboardShortcuts':{useKeyboardBindings:()=>({toolLabel:()=>''})},
  './ui/HoverInfo':{HoverInfo:'hint'},'./shadcn/button':{Button:'button'},
  './shadcn/dropdown-menu':Object.fromEntries(['DropdownMenu','DropdownMenuTrigger','DropdownMenuContent','DropdownMenuItem'].map(key=>[key,key])),
  './ui/motion':{FLOATING_MENU:{}},
 });
 const tree=SidebarPluginHeader({tabs:[],activeTabId:'new',onSelectTab(){},onCloseTab(){},availablePlugins:plugins,onSelectPlugin:p=>selected.push(p),onShowLauncher:()=>selected.push('launcher')});
 const all=[];function walk(n){if(Array.isArray(n))return n.forEach(walk);if(!n||typeof n!=='object')return;all.push(n);walk(n.props?.children)}walk(tree);
 return{all,selected,changes};
}
test('workbench picker uses shared collision-aware menu and a bounded scrolling surface',()=>{
 const card={id:'plugin-1',type:'browser',title:'Browser',desc:''},h=fixture([card]);
 const content=h.all.find(n=>n.type==='DropdownMenuContent');assert.ok(content,'must use the existing portal and collision boundary');
 assert.equal(content.props.avoidCollisions,true);assert.equal(content.props.collisionPadding,8);
 assert.match(content.props.style.maxHeight,/radix-dropdown-menu-content-available-height/);
 assert.equal(content.props.style.overflowY,'auto');
 const item=h.all.find(n=>n.type==='DropdownMenuItem');item.props.onSelect();assert.deepEqual(h.selected,[card]);
});
test('empty picker preserves the launcher action',()=>{
 const h=fixture([]);const button=h.all.find(n=>n.type==='button'&&n.props['aria-label']==='Open plugin');assert.ok(button);button.props.onClick();assert.deepEqual(h.selected,['launcher']);
});

test('animated menu follows a collision flip after its first layout measurement',()=>{
 const source=ts.createSourceFile('SpringSurface.tsx',fs.readFileSync(path.resolve(__dirname,'../src/components/ui/SpringSurface.tsx'),'utf8'),ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX),functions={};
 function visit(node){if(ts.isVariableDeclaration(node)&&['dimensions','place'].includes(node.name.getText(source)))functions[node.name.getText(source)]=node.initializer.getText(source);ts.forEachChild(node,visit)}visit(source);
 const surface={offsetWidth:224,offsetHeight:264,style:{}},compact={style:{}},attrs={'data-side':'top','data-align':'end'};
 const context={surface,compact,node:{getAttribute:k=>attrs[k],getBoundingClientRect:()=>({left:1000,top:280}),offsetWidth:224},
  trigger:{getBoundingClientRect:()=>({left:1196,right:1224,top:544,bottom:572})},side:'bottom',align:'start',targetWidth:224,targetHeight:264,
  window:{innerWidth:1280,innerHeight:800},motionTone:'menu',disposed:false,borderLeft:0,borderTop:0};
 const code=ts.transpileModule(`const dimensions=${functions.dimensions};const place=${functions.place};result={dimensions,place}`,{compilerOptions:{target:ts.ScriptTarget.ES2022}}).outputText;
 vm.runInNewContext(code,context);
 assert.equal(context.result.dimensions().height,264,'resolved top space replaces the initial bottom constraint');
 context.result.place();assert.equal(surface.style.top,'28px');assert.equal(surface.style.left,'0px');
 attrs['data-side']='bottom';context.result.place();assert.equal(surface.style.top,'248px','bottom placement remains clamped inside the viewport');
});
