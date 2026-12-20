// Offline design review. All examples are local to the page and reset on reload.
const $ = selector => document.querySelector(selector);
const view = document.body.dataset.view;
const dialog = $('dialog');
const designs = { index: 'A · 设置列表', diagnostics: 'B · 诊断工作台', migration: 'C · 换机向导' };
const icons = {
  back: 'M20 12H4m7-7-7 7 7 7', next: 'M9 5l7 7-7 7', arrow: 'M4 12h16m-7-7 7 7-7 7',
  chart: 'M4 3v17h17M9 16v-4m5 4V8m5 8V4', start: 'M12 2v10M6 5a9 9 0 1 0 12 0',
  settings: 'M9 3h6l.6 2.5 2.2 1.3 2.5-.6 2 4-2 1.8v2l1.7 2-2.6 3.7-2.5-.8-2 1L14 22h-4l-.9-2.1-2-1-2.5.8L2 16l1.7-2v-2l-2-1.8 2-4 2.5.6 2.2-1.3ZM15.4 12.5a3.4 3.4 0 1 1-6.8 0 3.4 3.4 0 1 1 6.8 0',
  sun: 'M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4M17.6 17.6 19 19M5 19l1.4-1.4M17.6 6.4 19 5', moon: 'M21 14A9 9 0 0 1 10 3a9.5 9.5 0 1 0 11 11Z',
  sliders: 'M3 7h3m5 0h10M3 17h10m5 0h3M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0',
  box: 'M3 7l9-5 9 5v10l-9 5-9-5ZM3 7l9 5 9-5m-9 5v10M7.5 4.5l9 5',
  face: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M8 14q4 5 8 0M9 9h.1m5.8 0h.1',
  keyboard: 'M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2ZM6 9h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M6 12h.1m3.9 0h.1m3.9 0h.1m3.9 0h.1M8 15h8',
  down: 'M12 2v13m-5-5 5 5 5-5M3 15v4a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-4',
  disk: 'M3 13h18l-3-9H6Zm0 0v7h18v-7m-14 3.5h.1m3 0h.1',
  server: 'M3 3h18v7H3ZM3 14h18v7H3ZM7 6.5h.1M7 17.5h.1',
  link: 'M10 13a4 4 0 0 0 6 0l4-4a4.2 4.2 0 0 0-6-6l-2 2M14 11a4 4 0 0 0-6 0l-4 4a4.2 4.2 0 0 0 6 6l2-2',
  git: 'M6 3v12M6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm12-12a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM9 18q9 0 9-9',
  terminal: 'M4 5l6 6-6 6m9 1h7', archive: 'M2 4h20v5H2Zm2 5v12h16V9m-11 4h6',
  info: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 11v5m0-9v.5',
  monitor: 'M4 3h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V5q0-2 2-2Zm8 14v4m-5 0h10',
  check: 'M4 12l5 5L20 6', good: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M7 12l3 3 7-7',
  warning: 'M12 8v5m0 3v.3M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0',
  close: 'M5 5l14 14M19 5 5 19', refresh: 'M3 11a9 9 0 0 1 15-6l3 3m0-6v6h-6M21 13a9 9 0 0 1-15 6l-3-3m0 6v-6h6',
  undo: 'M3 4v6h6M3 10a9 9 0 1 1 1 7M12 7v5l3 2',
  shield: 'M12 2q4 3 9 3v6q0 7-9 11-9-4-9-11V5q5 0 9-3ZM8 12l3 3 5-6',
  tool: 'M14 6l4-4a6 6 0 0 0-7 8L3 18a2.2 2.2 0 0 0 3 3l8-8a6 6 0 0 0 8-7l-4 4Z',
  file: 'M5 2h9l5 5v15H5ZM14 2v6h5M9 12h6m-6 4h6',
  folder: 'M2 5q0-2 2-2h6l3 4h7q2 0 2 2v9q0 2-2 2H4q-2 0-2-2ZM2 10h20',
  transfer: 'M3 7h17l-4-4m5 14H4l4 4',
  compass: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M16 8l-2 6-6 2 2-6Z',
};
const icon = key => `<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${icons[key]}"/></svg>`;
const btn = (action, text, key, cls = '') => `<button data-action="${action}" class="${cls}">${key ? icon(key) : ''}${text}</button>`;
const tip = text => `<div class="tip">${icon('shield')}<span>${text}</span></div>`;
const row = (key, title, note, actions) => `<div class="item">${icon(key)}<div class="grow"><strong>${title}</strong><p>${note}</p></div><div class="actions">${actions}</div></div>`;
const section = (title, rows, extra = '') => `<section><div class="section-title"><h2>${title}</h2>${extra}</div><div class="rows">${rows}</div></section>`;
const pairs = items => `<dl>${items.map(([a,b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>`;
const cap = (title, subtitle, actions) => `<div class="cap"><div><h1>${title}</h1><p>${subtitle}</p></div><div class="actions">${actions}</div></div>`;
const prefs = [ ['界面语言', '简体中文', 'English', '跟随系统'], ['外观', '浅色', '深色', '跟随系统'], ['长文本防误发', '开启', '关闭', '关闭'], ['追加消息方式', '排队', '引导', '排队'] ];
const packages = [ ['应用偏好', '外观、语言、输入和快捷键', 2], ['对话与项目索引', '128 条对话，含历史消息和项目路径', 84], ['附件与画布素材', '图片、文档和录音，可能包含个人信息', 654], ['资源清单', '只保存资源名称和版本，稍后按需下载', 1] ];
const mb = n => `${n.toLocaleString('zh-CN')} MB`;
const destinations = ['移动硬盘 / DeepAgent', '此电脑 / 文档', 'U 盘 / 备份'];
const available = [32768, 131072, 256];
const initial = () => ({ login:false, path:true, fixed:false, selected:0, tab:'health',
  values:prefs.map(p=>p[1]), mode:view==='migration'?'backup':null, step:0,
  items:[true,true,true,false], saved:[true,true,true,false], destination:0,
  latest:'昨天 18:42', scanned:'今天 09:41', conflict:'skip' });
let state = initial();
let toastTimer;
const toast = text => {
  $('#notice').textContent = text;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { $('#notice').textContent = ''; }, 2600);
};
const total = (items = state.items) => packages.reduce((sum, group, i) => sum + (items[i] ? group[2] : 0), 0);
const count = () => state.items.filter(Boolean).length;
function chrome() {
  $('#toolbar').innerHTML = `<div class="brand"><img src="../../../apps/desktop/src-tauri/icons/32x32.png" alt="">DeepAgent Studio <small>系统管理设计稿</small></div>
    <nav aria-label="切换设计稿">${Object.entries(designs).map(([key,title]) => `<a class="tab" href="${key}.html${document.documentElement.classList.contains('dark')?'?dark':''}" ${key===view?'aria-current="page"':''}>${title}</a>`).join('')}</nav>
    <div class="actions"><small>模拟数据 · 仅供预览</small><button class="quiet" data-action="resetDemo" aria-label="重置演示" title="重置演示">${icon('refresh')}</button><button class="quiet" data-action="theme" aria-label="切换明暗主题" title="切换明暗主题">${icon(document.documentElement.classList.contains('dark')?'sun':'moon')}</button></div>`;
  const links = [['back','返回应用'],['chart','使用统计'],['settings','常规'],['sun','外观'],['sliders','配置'],['box','模型'],['face','个性化'],['keyboard','键盘快捷键'],['down','按需下载资源'],['monitor','系统管理'],['server','MCP 服务器'],['link','连接'],['git','Git'],['terminal','环境'],['compass','浏览器'],['archive','已归档对话'],['info','关于']];
  $('#sidebar').innerHTML = links.map(([key,label])=>`<div class="side-row ${key==='monitor'?'active':''}">${icon(key)}${label}</div>`).join('');
}
function switcher(key, label) {
  return `<button class="switch" data-action="toggle-${key}" role="switch" aria-label="${label}" aria-checked="${state[key]}"></button>`;
}
function preferences() {
  return section('系统集成',
    row('start','登录后启动 DeepAgent Studio','仅对当前 Windows 用户生效。',switcher('login','登录后启动')) +
    row('terminal','将命令行工具加入 PATH','在新打开的终端中使用 deepagent 命令。',switcher('path','加入 PATH'))) +
    section('偏好设置', row('sliders','导入与导出',`${state.values[0]} · ${state.values[1]} · 追加消息${state.values[3]}，不含密钥和权限规则。`,btn('import','导入') + btn('export','导出')) +
    row('undo','恢复默认偏好','可逐项选择。对话、项目和登录状态将保留。',btn('defaults','选择项目')));
}
function backups() {
  return section('备份与迁移', row('archive','本地备份',`上次备份于${state.latest} · ${mb(total(state.saved))} · 已校验`,btn('backup','创建备份',null,'soft')) +
    row('transfer','从备份恢复或换机','预览内容、检查空间，再选择如何处理已有数据。',btn('restore','选择备份')));
}
const health = () => state.fixed ? '全部检查通过' : '有 1 项可以修复';
function overview() {
  return `<div class="content">${cap('系统管理','管理本机偏好、运行环境和个人数据。','')}
    <div class="summary"><div class="ring" style="--portion:${state.fixed?100:6/7*100}%"><span>${state.fixed?7:6}/7</span></div>
      <div class="grow"><h2>${health()}</h2><p>${state.fixed ? '托管工具已通过复检。' : '托管的 Python 缺少文件，部分工具可能无法启动。'}</p></div>
      <div class="actions">${btn('report','查看报告',null,'quiet')}${state.fixed?btn('scan','重新诊断','refresh'):btn('repair','一键修复','tool','primary')}</div>
    </div>${preferences()}${backups()}</div>`;
}
function checks() {
  return [
    ['工作区工具', 'terminal', state.fixed?'Python 3.11 校验通过':'Python 3.11 缺少文件', state.fixed?'已重新安装托管的 Python，启动探测和文件校验均已通过。':'托管目录中找不到 Python 启动文件。依赖此环境的插件和技能可能无法运行。', [['检查对象','Python 3.11'],['来源','应用托管'],['依赖项','2 个插件、1 个技能'],['修复下载量',state.fixed?'无需下载':'26 MB']]],
    ['模型连接','box','已连接','已通过当前供应商的模型列表检查。报告只显示连通状态。', [['凭据','已配置'],['连接','可用']]],
    ['网络搜索','compass','已配置','搜索提供方的配置完整，本次未发起搜索请求。', [['启用的引擎','1 个'],['配置检查','通过']]],
    ['Git','git','可正常运行','可在当前用户环境中运行 Git。', [['命令','git --version'],['来源','系统环境']]],
    ['工作区权限','folder','可读写','当前项目目录可以正常访问，无需更改权限。', [['读取','通过'],['写入','通过']]],
    ['本地数据库','server','连接正常','应用可以打开本地数据库，基础查询已通过。', [['连接','正常'],['查询','正常']]],
    ['磁盘空间','disk','可用 128 GB','数据目录所在磁盘有足够空间用于本次修复。', [['可用容量','128 GB'],['建议预留','2 GB']]],
  ];
}
function report() {
  const rows = checks();
  const [name,key,short,detail,stats] = rows[state.selected];
  const issue = !state.fixed && state.selected === 0;
  return `<div class="panel report"><div class="list">${rows.map(([name,,subtitle],i) => {
    const problem = !state.fixed && i===0;
    return `<button class="${problem?'issue':''}" aria-pressed="${i===state.selected}" data-action="select-${i}">${icon(problem?'warning':'good')}<span class="grow">${name}<small>${subtitle}</small></span>${icon('next')}</button>`;
  }).join('')}</div><div class="detail"><div class="detail-title"><div class="tile ${issue?'warn':''}">${icon(key)}</div><div><div class="tag ${issue?'warn':''}">${name} · ${issue?'待修复':'已通过'}</div><h2>${short}</h2></div></div>
    <p>${detail}</p>${pairs(stats)}
    ${issue?tip('仅替换应用托管的 Python。安装校验失败时恢复原目录，系统 Python 和项目虚拟环境保持原样。'):tip('此项无需修复。重新诊断将按当前环境更新结果。')}
    <div class="actions">${issue?btn('repair','一键修复','tool','primary'):''}${btn('scan','重新诊断','refresh')}</div>
    </div></div>`;
}
function workbench() {
  const tabs = [['health','诊断与修复'],['preferences','设置与集成'],['backups','备份与迁移']];
  return `<div class="content wide">${cap('系统管理',`上次检查于${state.scanned} · ${health()}`,btn('scan','运行诊断','refresh'))}
    <div class="tabs">${tabs.map(([key,text])=>`<button aria-pressed="${key===state.tab}" data-action="tab-${key}">${text}</button>`).join('')}</div>
    ${state.tab==='health'?report():state.tab==='preferences'?preferences():backups()}</div>`;
}

// The three layouts share the same transfer preview and simulated backup.
const restoring = () => state.mode === 'restore';
const freeSpace = () => restoring() ? available[1] : available[state.destination];
const fits = () => total() <= freeSpace();
const strategies = { skip:'保留本机内容，跳过冲突项', replace:'先备份本机内容，再用备份覆盖' };
function startTransfer(mode) {
  state.mode = mode;
  state.step = 0;
  state.items = restoring() ? [...state.saved] : initial().items;
  state.conflict = 'skip';
  render();
}
function transferSummary() {
  const space = freeSpace();
  return `<div class="totals">
    <svg class="illustration" viewBox="0 0 200 123" fill="none" aria-hidden="true">
      <ellipse cx="100" cy="102" rx="79" ry="12" fill="var(--edge)" opacity=".6"/>
      <path d="M33 60 53 27h94l20 33v36H33Z" fill="#477dca"/>
      <g stroke="var(--paper)" stroke-width="2">
        <rect x="55" y="17" width="85" height="65" rx="7" fill="#99bdf0" transform="rotate(-10 55 17)"/>
        <rect x="65" y="11" width="83" height="68" rx="7" fill="#7ac7b5" transform="rotate(9 65 11)"/>
        <rect x="56" y="26" width="88" height="52" rx="6" fill="var(--paper)"/>
      </g>
      <path d="M68 39h32m-32 9h58" stroke="var(--edge)" stroke-width="4" stroke-linecap="round"/>
      <path d="M33 58h43l8 11h32l8-11h43v36q0 8-8 8H41q-8 0-8-8Z" fill="#6699e3"/>
      <path d="M89 84h22" stroke="#fff" stroke-width="4" stroke-linecap="round"/>
      <circle cx="155" cy="87" r="18" fill="#238563" stroke="var(--subtle)" stroke-width="3"/>
      <path d="${state.step===2?'M148 87l5 5 9-10':restoring()?'M155 95V79m-6 6 6-6 6 6':'M155 79v16m-6-6 6 6 6-6'}" stroke="white" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>
    </svg>
    <div class="meta">已选 ${count()} 类 · ${restoring()?'恢复':'备份'}大小</div>
    <strong>${mb(total())}</strong>
    <div class="meter" aria-hidden="true">${packages.map((group,i)=>`<i ${state.items[i]?'':'hidden'} style="flex:${group[2]}"></i>`).join('')}</div>
    <div class="meta">${icon('disk')}目标可用 ${space>=1024?`${space/1024} GB`:mb(space)}</div>
    ${fits()?'':`<p class="danger" role="alert">还差 ${mb(total()-space)}，请更换位置或减少内容。</p>`}
    <hr>${tip('不包含登录凭据、API 密钥、权限规则和项目源文件。对话和附件可能含有敏感信息，请妥善保管。')}
  </div>`;
}
function chooseContent() {
  const groups = packages.map(([name,note,size],i) => {
    if (restoring() && !state.saved[i]) return '';
    return `<label><input type="checkbox" data-group="${i}" ${state.items[i]?'checked':''}>
      <span class="grow"><strong>${name}</strong><small>${note}</small></span><small>${mb(size)}</small></label>`;
  }).join('');
  return `<div class="section-title"><h2>${restoring()?'选择要恢复的内容':'选择要带走的内容'}</h2>
    ${btn('all',count()===(restoring()?state.saved.filter(Boolean).length:packages.length)?'取消全选':'全选',null,'quiet')}</div>
    ${restoring()?`<p class="meta">${icon('archive')}Studio-backup.zip · ${state.latest} · 已通过校验</p>`:''}
    <div class="rows">${groups}</div>
    ${restoring()?tip('将恢复到本机应用数据目录。下一步可预览冲突并选择处理方式。'):
      `<label class="location">${icon('folder')}保存到<select id="destination">${destinations.map((name,i)=>`<option value="${i}" ${state.destination===i?'selected':''}>${name}</option>`).join('')}</select></label>`}
    <div class="footer"><small>${count()?'可在下一步确认操作。':'请至少选择一类数据。'}</small>
      <button data-action="next" class="primary" ${count() && fits()?'':'disabled'}>下一步${icon('arrow')}</button></div>`;
}
function reviewTransfer() {
  const selected = packages.filter((_,i)=>state.items[i]).map(group=>group[0]).join('、');
  return `<h2>${restoring()?'确认恢复范围':'确认备份内容'}</h2>
    ${pairs([['所选内容',selected],['文件','Studio-backup.zip'],['目标位置',restoring()?'本机应用数据目录':destinations[state.destination]]])}
    ${restoring()?`<fieldset><legend>发现同名数据，如何处理？</legend>${Object.entries(strategies).map(([key,text])=>
      `<label><input type="radio" name="conflict" value="${key}" ${state.conflict===key?'checked':''}>${text}</label>`).join('')}</fieldset>`:
      tip('备份完成后会自动校验文件。换机时，将备份复制到新设备，再选择「从备份恢复」。')}
    <div class="checklist">${['目标位置可写','磁盘空间充足',restoring()?'备份版本兼容，内容校验通过':'已有备份将保留'].map(text=>`<div class="meta">${icon('good')}${text}</div>`).join('')}</div>
    <div class="footer">${btn('previous','上一步','back')}${btn('execute',restoring()?'确认恢复':'创建备份',restoring()?'undo':'archive','primary')}</div>`;
}
function transferResult() {
  return `<div class="result" role="status"><div class="tile">${icon('check')}</div>
    <h2>${restoring()?'恢复完成':'备份已创建并通过校验'}</h2>
    <p>${restoring()?(state.conflict==='skip'?'已跳过冲突项，保留本机内容。':'覆盖前已创建本机备份。'):`${destinations[state.destination]} / Studio-backup.zip`}</p>
    <p>${restoring()?'重新登录后，可按需下载工具和资源。':'可将此文件复制到新设备上恢复。'}</p>
    <div class="actions">${restoring()?'':btn('restore','预览恢复','undo')}${btn('finish','完成',null,'primary')}</div></div>`;
}
function wizard() {
  const labels = ['选择内容',restoring()?'处理冲突':'确认备份','完成'];
  const steps = labels.map((label,i)=>`<li ${i===state.step?'class="current" aria-current="step"':i<state.step?'class="done"':''}>
    <b>${i<state.step?icon('check'):i+1}</b>${label}</li>`).join('');
  const modes = `<nav aria-label="迁移方式">${[['backup','创建备份'],['restore','从备份恢复']].map(([mode,text])=>
    `<button class="tab" data-action="${mode}" aria-pressed="${state.mode===mode}">${text}</button>`).join('')}</nav>`;
  return `<div class="content wide">
    ${view!=='migration'?btn('finish','返回系统管理','back','quiet return'):''}
    ${cap('备份与迁移','在本机保存备份，或将数据迁移到另一台设备。',modes)}
    <ol class="steps">${steps}</ol>
    <div class="flow"><section class="panel">${[chooseContent,reviewTransfer,transferResult][state.step]()}</section>${transferSummary()}</div>
  </div>`;
}

function render() {
  $('#page').innerHTML = state.mode ? wizard() : view==='index' ? overview() : workbench();
  $('#page').scrollTop = 0;
}
function modal(title, body, actions = '', wide = false) {
  dialog.classList.toggle('wide-dialog', wide);
  dialog.innerHTML = `<div class="cap"><h2 id="dialog-title">${title}</h2>
    <button class="quiet" aria-label="关闭" data-action="close">${icon('close')}</button></div>
    <div class="body">${body}</div>${actions?`<div class="footer">${btn('close','取消')}${actions}</div>`:''}`;
  if (!dialog.open) dialog.showModal();
}
function showPrefs(action) {
  const exporting = action==='export';
  const column = { export:1, import:2, defaults:3 }[action];
  const rows = prefs.map(([name,...values],i)=>{
    const current = state.values[i];
    const target = values[column-1];
    const same = !exporting && current===target;
    return `<label><input type="checkbox" value="${i}" ${same?'disabled':'checked'}>
      <span class="grow">${name}</span><small>${current}${exporting?'':same?' · 无变化':` → ${target}`}</small></label>`;
  }).join('');
  const title = { export:'导出偏好设置', import:'导入偏好设置', defaults:'恢复默认偏好' }[action];
  modal(title, `<p>${action==='defaults'?'仅恢复勾选的偏好，对话和项目不受影响。':'示例文件 · deepagent-preferences.json'}</p>
    <div id="choices" data-column="${column}">${rows}</div>${tip('不包含凭据、权限规则、启动项和 PATH。')}`,
    btn('apply',exporting?'导出所选项':action==='defaults'?'恢复所选项':'应用所选项',null,'primary'));
  updateChoices();
}
function updateChoices() {
  const checked = dialog.querySelectorAll('#choices input:checked');
  dialog.querySelector('[data-action="apply"]').disabled = !checked.length;
  return checked;
}
function applyPrefs() {
  const column = Number($('#choices').dataset.column);
  const selected = updateChoices();
  if (column!==1) selected.forEach(input=>{ state.values[input.value] = prefs[input.value][column]; });
  dialog.close();
  render();
  toast(`已模拟${['','导出','导入','恢复'][column]} ${selected.length} 项偏好`);
}
let progressTimer;
function simulate(steps, complete) {
  let index = 0;
  modal('模拟操作',`<p role="status">${steps[0]}</p><progress max="${steps.length}" value="1"></progress>`,btn('close','停止演示'));
  progressTimer = setInterval(()=>{
    if (++index===steps.length) {
      clearInterval(progressTimer);
      dialog.close();
      complete();
      render();
    } else {
      dialog.querySelector('p').textContent = steps[index];
      dialog.querySelector('progress').value = index+1;
    }
  }, 520);
}
dialog.addEventListener('close', () => clearInterval(progressTimer));
function diagnose(repair) {
  simulate(repair?['下载托管的 Python · 26 MB','校验文件并替换托管目录','重新检查工具启动状态']:['检查工作区和运行环境','汇总 7 项检查结果'],()=>{
    if (repair) state.fixed = true;
    state.scanned = '刚刚';
    state.tab = 'health';
    state.selected = 0;
    toast(health());
  });
}
function executeTransfer() {
  simulate(restoring()?['检查备份完整性','按所选策略处理冲突','校验恢复结果']:['打包所选内容','写入备份','校验备份完整性'],()=>{
    if (!restoring()) {
      state.saved = [...state.items];
      state.latest = '刚刚';
    }
    state.step = 2;
  });
}
document.addEventListener('change', event=>{
  const input = event.target;
  if (input.closest('#choices')) return updateChoices();
  if (input.name==='conflict') {
    state.conflict = input.value;
    return;
  }
  if (input.id==='destination') state.destination = Number(input.value);
  else if (input.hasAttribute('data-group')) state.items[input.dataset.group] = input.checked;
  else return;
  const selector = input.id ? '#destination' : `[data-group="${input.dataset.group}"]`;
  $('.flow section').innerHTML = chooseContent();
  $('.totals').outerHTML = transferSummary();
  $(selector).focus({preventScroll:true});
});
document.addEventListener('click', event=>{
  const button = event.target.closest('button[data-action]');
  if (!button) return;
  const [action, key] = button.dataset.action.split('-');
  switch (action) {
    case 'theme':
      document.documentElement.classList.toggle('dark');
      chrome();
      return;
    case 'resetDemo':
      state = initial();
      toast('已重置本页演示');
      break;
    case 'toggle':
      state[key] = !state[key];
      button.setAttribute('aria-checked', state[key]);
      return;
    case 'import': case 'export': case 'defaults': return showPrefs(action);
    case 'apply': return applyPrefs();
    case 'close': return dialog.close();
    case 'tab': state.tab = key; break;
    case 'select':
      state.selected = Number(key);
      if (!dialog.open) break;
      return modal('诊断报告',report(),'',true);
    case 'report': return modal('诊断报告',report(),'',true);
    case 'scan': return diagnose(false);
    case 'repair':
      return modal('修复托管的 Python',
        pairs([['将重新安装','Python 3.11'],['下载量','26 MB'],['受影响的功能','2 个插件、1 个技能']])+
        tip('仅替换应用托管目录。校验失败时回滚，不更改系统 Python 和项目虚拟环境。'),
        btn('confirmRepair','开始修复','tool','primary'));
    case 'confirmRepair': return diagnose(true);
    case 'backup': case 'restore': return startTransfer(action);
    case 'all': {
      const choices = restoring() ? state.saved : packages.map(()=>true);
      state.items = count()===choices.filter(Boolean).length ? choices.map(()=>false) : [...choices];
      break;
    }
    case 'next': state.step = 1; break;
    case 'previous': state.step = 0; break;
    case 'execute': return executeTransfer();
    case 'finish':
      state.mode = null;
      state.step = 0;
      toast('演示流程已完成');
      break;
  }
  render();
});
document.documentElement.classList.toggle('dark',new URLSearchParams(location.search).has('dark'));
chrome();
render();
