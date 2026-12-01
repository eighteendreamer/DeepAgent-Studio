// Read-only source inventory. Counts declarations, not rendered words or failures.
// gray_site includes arbitrary text colors for manual review; it is not a hue classifier.
// File groups describe ownership, not the transitive component tree of a page.
const fs = require('node:fs');
const path = require('node:path');
const ts = require('typescript');
const vm = require('node:vm');
const sourceRoot = path.resolve(__dirname, '../src');
const out = path.resolve(__dirname, '../../../target/font-audit');
const files = [];
function walk(dir) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) walk(file);
    else if (/\.(tsx?|css)$/.test(file)) files.push(file);
  }
}
walk(sourceRoot);
function group(file) {
  const f = file.replaceAll('\\', '/');
  if (f.startsWith('canvas/')) return '无限画布/工作流';
  const settings = /^components\/settings\/([^/]+Settings)\.tsx$/.exec(f);
  if (settings) return `设置/${settings[1]}`;
  if (f.startsWith('components/settings/')) return '设置/共享子组件';
  if (f.startsWith('pet/')) return '桌宠';
  if (f.startsWith('theme/')) return '共享/主题';
  for (const [key, name] of [['chat-timeline/', '聊天/时间线'], ['plugins/', '工作区插件'],
    ['remote/', '远程工作区'], ['terminal/', '终端'], ['git/', 'Git工作台'], ['project-map/', '项目地图'],
    ['shadcn/', '共享/shadcn'], ['arc/', '共享/Arc'], ['ui/', '共享/交互动效']]) {
    if (f.startsWith(`components/${key}`)) return name;
  }
  const match = /components\/(StartView|ChatView|SkillsView|KnowledgeView|AutomationView|PluginsViewReal|OnboardingWizard)\.(tsx|css)$/.exec(f);
  if (match) return ({StartView:'首页',ChatView:'聊天/工作台',SkillsView:'技能',KnowledgeView:'知识库',AutomationView:'自动化',PluginsViewReal:'插件中心',OnboardingWizard:'首次配置'})[match[1]];
  if (/components\/(Composer|EnvironmentInfo|SessionUsage|ConversationMode|Question|Approval)/.test(f)) return '聊天/输入及状态';
  if (/components\/.*(Sidebar|TitleBar|Navigation|Session|Search)/.test(f)) return '共享/导航及侧栏';
  return '其他共享及独立组件';
}
const grayToken = /^(?:text-(?:text-(?:secondary|tertiary|muted)|muted-foreground|(?:gray|slate|zinc|neutral|stone)-[1-9]00)(?:\/[^\s]+)?|text-\[(?:#(?:[0-9a-f]{3,8})|(?:rgba?|color-mix)\()[^\s]*\])$/i;
const configuredColors = new Set(Object.keys(load('../tailwind.config.js').default.theme.extend.colors));
const rows = [];
for (const file of files) {
  const text = fs.readFileSync(file, 'utf8');
  const relative = path.relative(sourceRoot, file).replaceAll('\\', '/');
  const add = (position, kind, value, node) => {
    const line = text.slice(0, position).split('\n').length;
    rows.push({ group: group(relative), file: relative, line, kind, value,
      context: node ? node.getText().replace(/\s+/g, ' ').slice(0, 240) : text.split(/\r?\n/)[line - 1].trim().slice(0, 240) });
  };
  if (/\.css$/.test(file)) {
    const color = /(?:^|[;{\s])color\s*:\s*([^;}]+)/g;
    for (const match of text.matchAll(color)) if (/secondary|muted|#[89aAbB][0-9a-f]{2,7}|rgba?\(/i.test(match[1])) add(match.index, 'css_color_candidate', match[1].trim());
    continue;
  }
  const ast = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true);
  function visit(node) {
    if (ts.isPropertyAssignment(node) && node.name.getText(ast).replace(/['"]/g,'') === 'color' && ts.isStringLiteral(node.initializer)) {
      const value = node.initializer.text;
      if (/rgba?\(|#|secondary|muted/.test(value)) add(node.getStart(), 'inline_color_candidate', value, node);
    }
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) || ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node)) {
      const tokens = node.text.split(/\s+/);
      const gray = tokens.filter(token => grayToken.test(token.split(':').at(-1)));
      const baseGray = gray.filter(token => !token.includes(':'));
      const hover = tokens.filter(token => /(?:hover|focus|active|selected|state)[^\s]*:text-(?:text-base|black|gray-900)/.test(token));
      const opacity = tokens.filter(token => /(?:^|:)opacity-(?:0|[1-8]\d)(?:$|\/)/.test(token));
      const element = (() => { let parent = node.parent; for (let i=0; parent && i<5; i++,parent=parent.parent) if (ts.isJsxOpeningElement(parent)||ts.isJsxSelfClosingElement(parent)) return parent; return node; })();
      if (gray.length) add(node.getStart(), 'gray_site', gray.join(' '), element);
      if (baseGray.length && hover.length) add(node.getStart(), 'interaction_darkens', [...baseGray,...hover].join(' '), element);
      if (opacity.length) add(node.getStart(), 'opacity_site', opacity.join(' '), element);
      if (baseGray.length && opacity.some(token => !token.includes(':'))) add(node.getStart(), 'gray_plus_opacity', [...baseGray,...opacity].join(' '), element);
      const unknown = tokens.filter(token => {
        const base = token.split(':').at(-1).split('/')[0];
        return /^text-text-(?:tertiary|muted)$/.test(base) && !configuredColors.has(base.slice(5));
      });
      if (unknown.length) add(node.getStart(), 'unconfigured_token', unknown.join(' '), element);
    }
    ts.forEachChild(node, visit);
  }
  visit(ast);
}
const counts = {};
for (const file of files) if (/[/\\]settings[/\\][^/\\]+Settings\.tsx$/.test(file)) counts[group(path.relative(sourceRoot,file))] ??= {};
for (const row of rows) { const g = counts[row.group] ??= {}; g[row.kind] = (g[row.kind] ?? 0) + 1; }
function load(file, requires={}) {
  const module = {exports:{}};
  vm.runInNewContext(ts.transpileModule(fs.readFileSync(path.join(sourceRoot,file),'utf8'),{compilerOptions:{module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2020}}).outputText,
    {module,exports:module.exports,require:name=>{
      if (Object.hasOwn(requires, name)) return requires[name];
      throw new Error(`Unexpected import ${name} in ${file}; update the audit loader explicitly.`);
    }});
  return module.exports;
}
const colorUtils=load('theme/colorUtils.ts');
// Font resolution is not invoked by paletteToTokens; no DOM or window is provided.
const {paletteToTokens}=load('theme/themeTokens.ts',{'./colorUtils':colorUtils,'./themeFonts':{}});
const {BUILTIN_PRESETS}=load('theme/themePresets.ts');
const contrast=[];
for (const preset of BUILTIN_PRESETS) for (const [variant,palette] of Object.entries(preset.variants)) {
  const tokens=paletteToTokens(palette), muted=tokens['--theme-text-secondary'];
  const rgb=colorUtils.parseHex(muted), bg=colorUtils.parseHex(palette.background);
  const opacityColor=a=>colorUtils.formatHex({r:rgb.r*a+bg.r*(1-a),g:rgb.g*a+bg.g*(1-a),b:rgb.b*a+bg.b*(1-a)});
  contrast.push({preset:preset.id,variant,foreground:tokens['--theme-fg'],muted,background:palette.background,
    main:colorUtils.contrastRatio(tokens['--theme-fg'],palette.background),secondary:colorUtils.contrastRatio(muted,palette.background),
    secondary80:colorUtils.contrastRatio(opacityColor(.8),palette.background),secondary60:colorUtils.contrastRatio(opacityColor(.6),palette.background)});
}
fs.mkdirSync(out,{recursive:true});
fs.writeFileSync(path.join(out,'source-inventory.json'),JSON.stringify({files:files.length,counts,rows,contrast},null,2));
const quote=v=>'"'+String(v??'').replaceAll('"','""')+'"';
fs.writeFileSync(path.join(out,'source-inventory.csv'),'\ufeffgroup,file,line,kind,value,context\n'+rows.map(row=>Object.values(row).map(quote).join(',')).join('\n'));
console.log(JSON.stringify({files:files.length,counts,total:Object.fromEntries([...new Set(rows.map(row=>row.kind))].map(kind=>[kind,rows.filter(row=>row.kind===kind).length])),contrast:contrast.filter(x=>x.preset==='codex'),failingSecondary:contrast.filter(x=>x.secondary<4.5).length,palettes:contrast.length},null,2));
