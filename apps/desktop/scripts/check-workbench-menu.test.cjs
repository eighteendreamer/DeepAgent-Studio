const test=require('node:test'),assert=require('node:assert/strict');
const {loadTypeScript}=require('./audit-workflow-contract.cjs');
const toolLabels = loadTypeScript('../src/components/plugins/toolLabels.ts', {
  '../../locales/en.json': { default: require('../src/locales/en.json') },
});
function fixture(plugins){
 const changes=[],selected=[],jsx=(type,props)=>({type,props});
 const {SidebarPluginHeader}=loadTypeScript('../src/components/SidebarPluginHeader.tsx',{
  react:{useState:()=>[false,next=>changes.push(next)],useRef:()=>({current:null}),useEffect(){}},
  'react/jsx-runtime':{jsx,jsxs:jsx},
  'react-i18next':{useTranslation:()=>({t:(_,o)=>o.defaultValue})},
  'lucide-react':{Bot:'bot',Plus:'plus',X:'x'},
  './plugins/toolLabels': toolLabels,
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
 const h=fixture([]);const button=h.all.find(n=>n.type==='button'&&n.props['aria-label']==='Open tools');assert.ok(button);button.props.onClick();assert.deepEqual(h.selected,['launcher']);
});

test('the workbench surface forwards Radix placement after a collision flip without adding its own offsets', () => {
 const { createElement: h, cloneElement } = require('react');
 const { renderToStaticMarkup } = require('react-dom/server');
 const radix = require('@radix-ui/react-dropdown-menu');
 const { all } = fixture([{ id: 'plugin-1', type: 'browser', title: 'Browser', desc: '' }]);
 const { props } = all.find(node => node.type === 'DropdownMenuContent');
 // Radix owns collision resolution. Feed its two possible placements through
 // the actual dropdown adapter and SpringSurface, without a browser portal.
 let side = 'bottom';
 const springMotion = loadTypeScript('../src/components/ui/springMotion.ts', {
  '../settings/interactionPreferences': loadTypeScript('../src/components/settings/interactionPreferences.ts'),
 });
 const { DropdownMenu, DropdownMenuContent } = loadTypeScript('../src/components/shadcn/dropdown-menu.tsx', {
  '@radix-ui/react-dropdown-menu': {
   ...radix,
   Portal: ({ children }) => children,
   Content({ children, asChild, side: preferred, align, collisionPadding, avoidCollisions, style, className }) {
    assert.equal(asChild, true);
    assert.equal(preferred, 'bottom');
    assert.equal(align, 'end');
    assert.equal(collisionPadding, 8);
    assert.equal(avoidCollisions, true);
    return cloneElement(children, { 'data-side': side, 'data-align': align, style, className });
   },
  },
  '../ui/motion': loadTypeScript('../src/components/ui/motion.ts'),
  './utils': loadTypeScript('../src/components/shadcn/utils.ts'),
  '../ui/SpringSurface': loadTypeScript('../src/components/ui/SpringSurface.tsx', {
   './liquidMenuMotion': loadTypeScript('../src/components/ui/liquidMenuMotion.ts', { './springMotion': springMotion }),
   './menuSurface.css': {}, './springMotion': springMotion,
  }),
 });
 const render = () => renderToStaticMarkup(h(DropdownMenu, { open: true }, h(DropdownMenuContent, props, 'Browser')));
 const below = render();
 assert.match(below, /data-side="bottom"/);
 assert.match(below, /data-align="end"/);
 assert.match(below, /max-height:min\(420px, var\(--radix-dropdown-menu-content-available-height/);
 assert.match(below, /overflow-y:auto/);
 assert.match(below, /data-spring-shell=/);
 assert.equal((below.match(/<div\b/g) ?? []).length, 1, 'the popup must have only one positioning surface');
 assert.doesNotMatch(below, /(?:^|[;" ])(?:left|right|top|bottom|transform|translate|height):/);
 side = 'top';
 assert.equal(render(), below.replace('data-side="bottom"', 'data-side="top"'));
});

test("launcher rows preserve full localized names, plugin titles and the configured shortcuts", () => {
  const { renderToStaticMarkup } = require("react-dom/server");
  const { ToolLauncherPanel } = loadTypeScript("../src/components/ToolLauncherPanel.tsx", {
    "react-i18next": { useTranslation: () => ({
      t: (key, { defaultValue }) => key === "chatView.tools.file_preview" ? "Office 预览" : defaultValue,
    }) },
    "../keyboardShortcuts": { useKeyboardBindings: () => ({
      toolLabel: type => type === "file_preview" ? "Ctrl+Alt+O" : "",
    }) },
    "./plugins/toolLabels": toolLabels,
    "./plugins/toolIconComponents": loadTypeScript("../src/components/plugins/toolIconComponents.ts"),
  });
  const cards = [
    { type: "file_preview", title: "File Preview", desc: "Preview office documents" },
    { type: "custom", title: "内部工具 <A>", desc: "Additional tool" },
  ];
  for (const variant of ["codex", "bottom"]) {
    const selected = [];
    const tree = ToolLauncherPanel({ variant, cards, onSelect: card => selected.push(card) });
    const html = renderToStaticMarkup(tree);
    assert.match(html, /Office 预览/);
    assert.match(html, /Ctrl \+ Alt \+ O/);
    assert.match(html, /内部工具 &lt;A&gt;/);
    assert.doesNotMatch(html, /Preview office documents|Additional tool/);
    const rows = tree.props.children.at(-1).props.children;
    for (const row of rows) row.props.onClick();
    assert.deepEqual(selected, cards);
  }
});
