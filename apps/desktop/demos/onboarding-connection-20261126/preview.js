/* Local design prototype. No API calls, credential persistence, or application IPC. */
(() => {
  'use strict';

  const designs = [
    { id: 'minimal', letter: 'A', name: '极简聚焦', file: 'minimal.html' },
    { id: 'guided', letter: 'B', name: '分栏引导', file: 'guided.html' },
    { id: 'studio', letter: 'C', name: '深色工作台', file: 'studio.html' },
  ];
  const refinedDesigns = [
    { id: 'guided-air', letter: 'B1', name: '留白分栏', file: 'guided-air.html' },
    { id: 'guided-card', letter: 'B2', name: '一体卡片', file: 'guided-card.html' },
    { id: 'guided-rail', letter: 'B3', name: '窄侧栏', file: 'guided-rail.html' },
  ];
  const protocols = {
    chat_completions: { name: 'Chat Completions', short: 'Chat', hint: 'OpenAI 兼容的对话接口' },
    responses: { name: 'Responses', short: 'Responses', hint: 'OpenAI Responses 接口' },
    messages: { name: 'Messages', short: 'Messages', hint: 'Anthropic 兼容的消息接口' },
  };
  const providers = [
    { id: 'deepseek', name: 'DeepSeek', description: '官方 API · 默认推荐', mark: 'D',
      url: 'https://api.deepseek.com', protocol: 'chat_completions',
      protocols: ['chat_completions', 'responses', 'messages'], docs: 'https://api-docs.deepseek.com/', keyHint: '输入你的 DeepSeek API Key' },
    { id: 'openai', name: 'OpenAI', description: '官方 API', mark: 'O',
      url: 'https://api.openai.com/v1', protocol: 'responses',
      protocols: ['responses', 'chat_completions'], docs: 'https://developers.openai.com/api/docs/', keyHint: '输入你的 OpenAI API Key' },
    { id: 'anthropic', name: 'Anthropic', description: '官方 API', mark: 'A',
      url: 'https://api.anthropic.com', protocol: 'messages',
      protocols: ['messages'], docs: 'https://platform.claude.com/docs/en/api/overview', keyHint: '输入你的 Anthropic API Key' },
    { id: 'custom', name: '自定义供应商', description: '中转服务 / 兼容接口', mark: '+',
      url: '', protocol: 'chat_completions',
      protocols: ['chat_completions', 'responses', 'messages'], docs: null, keyHint: '输入供应商提供的 API Key' },
  ];
  const icon = (name, className = '') => {
    const paths = {
      arrow: '<path d="M5 12h14m-6-6 6 6-6 6"/>',
      back: '<path d="m14 7-5 5 5 5"/>',
      chevron: '<path d="m6 9 6 6 6-6"/>',
      check: '<path d="m5 12 4 4L19 6"/>',
      key: '<circle cx="8" cy="9" r="4"/><path d="m11 12 8 8m-2-2 2-2m-5-1 2-2"/>',
      eye: '<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/>',
      eyeOff: '<path d="m3 3 18 18M10.6 5.1 12 5c6.5 0 10 7 10 7a19 19 0 0 1-3.1 3.9M6.4 6.4A21 21 0 0 0 2 12s3.5 7 10 7c1.9 0 3.6-.6 5-1.4M10 10a3 3 0 0 0 4 4"/>',
      shield: '<path d="m12 3 8 3v6c0 5-8 9-8 9s-8-4-8-9V6l8-3Z"/><path d="m8.5 12 2.5 2.5 4.5-5"/>',
      external: '<path d="M14 3h7v7m0-7L10 14M10 3H4v17h17v-6"/>',
      sliders: '<path d="M4 7h5m4 0h7M4 17h9m4 0h3"/><circle cx="11" cy="7" r="2"/><circle cx="15" cy="17" r="2"/>',
      link: '<path d="m10 13 4-4m-5 7-1 1a4 4 0 0 1-6-6l4-4a4 4 0 0 1 6 0m0 0 1-1a4 4 0 0 1 6 6l-4 4a4 4 0 0 1-6 0"/>',
      spark: '<path d="m12 3 2.5 6.5L21 12l-6.5 2.5L12 21l-2.5-6.5L3 12l6.5-2.5L12 3Z"/>',
      code: '<path d="m8 7-5 5 5 5m8-10 5 5-5 5m-3-13-2 16"/>',
      globe: '<circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4" ry="9"/><path d="M3 12h18"/>',
    };
    return `<svg class="icon ${className}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[name] || paths.spark}</svg>`;
  };
  const design = document.body.dataset.design;
  const refined = refinedDesigns.some(item => item.id === design);
  const activeDesigns = refined ? refinedDesigns : designs;
  const meta = activeDesigns.find(item => item.id === design);
  const state = { provider: providers[0], protocol: 'chat_completions', advanced: design !== 'minimal', busy: false, timer: null };
  const brand = `<div class="brand"><img src="brand.png" alt="" width="28" height="28"><span>DeepAgent <b>Studio</b></span></div>`;
  const toolbar = `<div class="review-bar"><a class="back-link" href="${refined ? 'guided-refined.html' : 'index.html'}">${icon('back')}<span>全部方案</span></a><nav aria-label="切换设计方案">${activeDesigns.map(item => `<a href="${item.file}" ${item.id === design ? 'aria-current="page"' : ''}><span>${item.letter}</span> ${item.name}</a>`).join('')}</nav><span class="review-note">${refined ? '交互预览 · 请使用示例 Key' : '<i></i> 本地交互稿 · 不发送请求'}</span></div>`;
  const steps = `<ol class="steps" aria-label="初始化进度">${['模型接入', '外观', '语言', '沙箱权限', '工作模式'].map((label, index) => `<li ${index === 0 ? 'aria-current="step"' : ''}><span>${String(index + 1).padStart(2, '0')}</span><b>${label}</b></li>`).join('')}</ol>`;
  const header = `<header class="product-header">${brand}<span class="setup-label">首次设置 <span>01 / 05</span></span></header>`;
  const providerButtons = providers.map(provider => `<button type="button" class="provider-option ${provider.id === 'deepseek' ? 'selected' : ''}" data-provider="${provider.id}" aria-pressed="${provider.id === 'deepseek'}"><span class="provider-mark ${provider.id}">${provider.mark}</span><span class="provider-copy"><strong>${provider.name}</strong><small>${provider.description}</small></span><span class="selection-dot">${icon('check')}</span></button>`).join('');

  const form = `<form id="connection-form" novalidate>
    <div class="form-heading"><span class="eyebrow">MODEL CONNECTION</span><h1>${design === 'guided' ? '连接模型，<br>开启你的工作空间。' : design === 'studio' ? '配置你的模型连接' : '从一个连接开始。'}</h1><p>默认使用 DeepSeek 官方 API，也可以接入你熟悉的供应商。</p></div>
    <section class="provider-section" aria-labelledby="provider-label"><div class="label-row"><h2 id="provider-label">选择供应商</h2><span>可随时在设置中调整</span></div><div class="provider-options">${providerButtons}</div></section>
    <div class="provider-caption"><span class="status-dot"></span><span id="provider-caption">正在配置 DeepSeek 官方 API</span><span class="tiny-badge" id="official-badge">官方直连</span></div>
    <div class="field custom-name" id="custom-name-field" hidden><label for="provider-name">供应商名称</label><input id="provider-name" placeholder="例如：团队模型网关" maxlength="80" autocomplete="off"></div>
    <div class="field key-field"><div class="label-row"><label for="api-key">API Key</label><a id="provider-docs" href="https://api-docs.deepseek.com/" target="_blank" rel="noopener noreferrer">接入文档 ${icon('external')}</a></div><div class="key-input">${icon('key')}<input id="api-key" type="password" placeholder="输入你的 DeepSeek API Key" autocomplete="off" spellcheck="false" aria-describedby="key-help feedback"><button type="button" class="icon-button" id="toggle-key" aria-label="显示 API Key" aria-pressed="false">${icon('eye')}</button></div><p class="field-help" id="key-help">设计预览请使用任意示例文字，无需填写真实密钥。</p></div>
    <button type="button" id="advanced-toggle" class="advanced-toggle" aria-expanded="${state.advanced}" aria-controls="connection-details">${icon('sliders')}<span>连接设置</span><span class="protocol-summary" id="protocol-summary">Chat Completions</span>${icon('chevron', 'disclosure-arrow')}</button>
    <div id="connection-details" class="connection-details" ${state.advanced ? '' : 'hidden'}><div class="field"><div class="label-row"><label for="base-url">API 地址 <span class="label-en">Base URL</span></label><button class="text-button" type="button" id="reset-url">恢复默认</button></div><input id="base-url" type="url" value="https://api.deepseek.com" placeholder="https://api.example.com/v1" autocomplete="off" spellcheck="false" aria-describedby="url-help feedback"><p id="url-help" class="field-help">填写服务根地址，无需追加具体请求路径。</p></div><div class="field protocol-field"><label for="protocol">接口协议</label><div class="select-wrap"><select id="protocol" aria-describedby="protocol-help"></select>${icon('chevron')}</div><p id="protocol-help" class="field-help">OpenAI 兼容的对话接口</p></div></div>
    <div id="feedback" class="feedback" aria-live="polite" hidden></div>
    <button type="submit" class="primary-button" id="connect-button"><span id="connect-label">连接并继续</span>${icon('arrow')}</button>
    <p class="privacy-note">${icon('shield')}<span>此预览不会保存或发送你输入的密钥。</span></p>
  </form>`;

  const intro = `<aside class="intro-panel"><span class="intro-kicker"><i></i> YOUR NEXT WORKSPACE</span><div class="intro-title">你的想法，<br>有了新的<br><span>执行方式。</span></div><p class="intro-description">连接模型，让 DeepAgent 和你一起<br>写代码、做研究，把想法变成作品。</p><div class="orbit-art" aria-hidden="true"><div class="orbit orbit-one"></div><div class="orbit orbit-two"></div><div class="orbit orbit-three"></div><div class="art-core"><img src="brand.png" alt="" width="60" height="60"></div><span class="orbit-node node-code">${icon('code')}</span><span class="orbit-node node-spark">${icon('spark')}</span><span class="orbit-node node-globe">${icon('globe')}</span><div class="art-caption">ONE CONNECTION. MANY POSSIBILITIES.</div></div><div class="intro-bottom"><span class="intro-line"></span><p>使用自己的 API Key<br><strong>选择权，始终在你手中。</strong></p></div></aside>`;
  const summary = `<aside class="connection-summary"><span class="summary-icon">${icon('link')}</span><div><span class="eyebrow">CONNECTION PREVIEW</span><strong id="summary-name">DeepSeek 官方 API</strong></div><dl><div><dt>协议</dt><dd id="summary-protocol">Chat Completions</dd></div><div><dt>地址</dt><dd id="summary-url">api.deepseek.com</dd></div><div><dt>状态</dt><dd id="summary-state"><i></i> 等待连接</dd></div></dl></aside>`;

  function renderRefined() {
    const welcome = design === 'guided-card' ? '准备好，<br>开始创造。' : design === 'guided-rail' ? '从这里，<br>开始。' : '让想法，<br>开始发生。';
    const progress = `<div class="progress" role="img" aria-label="初始化第 1 步，共 5 步"><i class="active"></i><i></i><i></i><i></i><i></i></div>`;
    return `${toolbar}<main class="refined-shell">
      <aside class="welcome-panel">${brand}<div class="welcome-copy"><p>${welcome}</p><span>你的 AI 工作空间</span></div><div class="quiet-art" aria-hidden="true"><i></i><i></i><i></i></div>${progress}</aside>
      <section class="form-panel" aria-labelledby="connection-title"><div class="form-container">
        <div class="form-intro"><span class="step-number">01 <small>/ 05</small></span><h1 id="connection-title">连接你的模型</h1><p>填入 API Key，开始使用。</p></div>
        <form id="connection-form" novalidate>
          <div class="supplier-row"><label class="${design === 'guided-air' ? 'supplier-label' : 'sr-only'}" for="provider-picker">模型供应商</label>
          <div class="provider-select"><span id="provider-symbol" class="provider-mark deepseek" aria-hidden="true">D</span><select id="provider-picker">${providers.map(provider => `<option value="${provider.id}">${provider.name}${provider.id === 'custom' ? '' : ' 官方'}</option>`).join('')}</select>${icon('chevron')}</div></div>
          <div class="key-field field credential-area"><div class="label-row"><label for="api-key">API Key</label><a id="provider-docs" href="https://api-docs.deepseek.com/" target="_blank" rel="noopener noreferrer">接入文档 ${icon('external')}</a></div><div class="key-input"><input id="api-key" type="password" placeholder="sk-…" autocomplete="off" spellcheck="false" aria-describedby="feedback"><button type="button" class="icon-button" id="toggle-key" aria-label="显示 API Key" aria-pressed="false">${icon('eye')}</button></div></div>
          ${design !== 'guided-air' ? `<button type="button" id="advanced-toggle" class="advanced-toggle" aria-expanded="false" aria-controls="connection-details"><span>连接选项</span>${icon('chevron')}</button>` : ''}
          <div id="connection-details" class="connection-details" hidden>
            <div class="field" id="custom-name-field" hidden><label for="provider-name">供应商名称</label><input id="provider-name" placeholder="例如：团队模型网关" maxlength="80" autocomplete="off" aria-describedby="feedback"></div>
            <div class="field"><div class="label-row"><label for="base-url">API 地址</label><button type="button" class="text-button" id="reset-url">恢复默认</button></div><input id="base-url" type="url" value="https://api.deepseek.com" placeholder="https://api.example.com/v1" autocomplete="off" spellcheck="false" aria-describedby="feedback"></div>
            <div class="field"><label for="protocol">接口协议</label><div class="select-wrap"><select id="protocol" aria-describedby="protocol-help"></select>${icon('chevron')}</div><p id="protocol-help" class="field-help"></p></div>
          </div>
          <div id="feedback" class="feedback" aria-live="polite" hidden></div>
          <div class="form-actions">${design === 'guided-air' ? `<button type="button" id="advanced-toggle" class="advanced-toggle" aria-expanded="false" aria-controls="connection-details"><span>连接选项</span>${icon('chevron')}</button>` : ''}<button type="submit" class="primary-button" id="connect-button"><span id="connect-label">继续</span>${icon('arrow')}</button></div>
        </form>
      </div></section>
    </main>`;
  }
  document.querySelector('#app').innerHTML = refined ? renderRefined() : `${toolbar}<div class="product-shell">${header}<main class="stage ${design}">${design === 'guided' ? intro : ''}<div class="setup-content">${design === 'studio' ? `<div class="studio-heading"><span class="eyebrow">MAKE IT YOURS</span><p>好的工作，从连接开始。</p></div>` : ''}<div class="connection-card">${form}${design === 'studio' ? summary : ''}</div>${steps}</div></main><footer class="product-footer"><span>DeepAgent Studio <i>·</i> 你的 AI 工作空间</span><span>${meta.letter} / ${meta.name}</span></footer></div>`;

  const $ = selector => document.querySelector(selector);
  function clearFeedback() {
    $('#feedback').hidden = true;
    $('#feedback').className = 'feedback';
    for (const field of ['#api-key', '#base-url', '#provider-name']) $(field).removeAttribute('aria-invalid');
    $('#summary-state')?.replaceChildren(document.createTextNode('等待连接'));
  }
  function showFeedback(message, success = false) {
    const feedback = $('#feedback');
    feedback.textContent = message;
    feedback.className = `feedback ${success ? 'success' : 'error'}`;
    feedback.hidden = false;
  }
  function syncSummary() {
    if ($('#protocol-summary')) $('#protocol-summary').textContent = protocols[state.protocol].name;
    $('#protocol-help').textContent = protocols[state.protocol].hint;
    if ($('#summary-protocol')) $('#summary-protocol').textContent = protocols[state.protocol].name;
    if ($('#summary-name')) $('#summary-name').textContent = state.provider.id === 'custom' ? ($('#provider-name').value.trim() || '自定义供应商') : `${state.provider.name} 官方 API`;
    if ($('#summary-url')) $('#summary-url').textContent = $('#base-url').value.replace(/^https?:\/\//, '') || '等待填写';
  }
  function setAdvanced(open) {
    state.advanced = open;
    $('#connection-details').hidden = !open;
    $('#advanced-toggle').setAttribute('aria-expanded', String(open));
  }
  function defaultUrl() {
    return state.provider.id === 'deepseek' && state.protocol === 'messages' ? 'https://api.deepseek.com/anthropic' : state.provider.url;
  }
  function chooseProvider(id) {
    state.provider = providers.find(provider => provider.id === id);
    state.protocol = state.provider.protocol;
    const custom = id === 'custom';
    for (const button of document.querySelectorAll('[data-provider]')) {
      const selected = button.dataset.provider === id;
      button.classList.toggle('selected', selected);
      button.setAttribute('aria-pressed', String(selected));
    }
    $('#protocol').innerHTML = state.provider.protocols.map(value => `<option value="${value}">${protocols[value].name}</option>`).join('');
    $('#protocol').value = state.protocol;
    $('#base-url').value = defaultUrl();
    $('#api-key').value = '';
    $('#api-key').type = 'password';
    $('#api-key').placeholder = refined ? 'sk-…' : state.provider.keyHint;
    $('#toggle-key').innerHTML = icon('eye');
    $('#toggle-key').setAttribute('aria-label', '显示 API Key');
    $('#toggle-key').setAttribute('aria-pressed', 'false');
    if ($('#provider-caption')) $('#provider-caption').textContent = custom ? '接入中转服务、团队网关或兼容接口' : `正在配置 ${state.provider.name} 官方 API`;
    if ($('#official-badge')) $('#official-badge').hidden = custom;
    $('#custom-name-field').hidden = !custom;
    $('#provider-name').required = custom;
    $('#provider-docs').hidden = !state.provider.docs;
    if (state.provider.docs) $('#provider-docs').href = state.provider.docs;
    $('#reset-url').hidden = custom;
    if ($('#provider-symbol')) {
      $('#provider-symbol').textContent = state.provider.mark;
      $('#provider-symbol').className = `provider-mark ${id}`;
    }
    setAdvanced(refined ? custom : design !== 'minimal' || id !== 'deepseek');
    clearFeedback();
    syncSummary();
  }
  function setBusy(busy) {
    state.busy = busy;
    $('#connection-form').setAttribute('aria-busy', String(busy));
    for (const control of document.querySelectorAll('#connection-form button, #connection-form input, #connection-form select')) control.disabled = busy;
    $('#connect-label').textContent = refined ? (busy ? '连接中…' : '继续') : (busy ? '正在演示连接…' : '连接并继续');
    $('#connect-button').classList.toggle('loading', busy);
  }
  document.querySelectorAll('[data-provider]').forEach(button => button.addEventListener('click', () => chooseProvider(button.dataset.provider)));
  $('#provider-picker')?.addEventListener('change', event => chooseProvider(event.target.value));
  $('#advanced-toggle').addEventListener('click', () => setAdvanced(!state.advanced));
  $('#toggle-key').addEventListener('click', () => {
    const visible = $('#api-key').type === 'password';
    $('#api-key').type = visible ? 'text' : 'password';
    $('#toggle-key').innerHTML = icon(visible ? 'eyeOff' : 'eye');
    $('#toggle-key').setAttribute('aria-label', visible ? '隐藏 API Key' : '显示 API Key');
    $('#toggle-key').setAttribute('aria-pressed', String(visible));
  });
  $('#protocol').addEventListener('change', event => {
    const previousDefault = defaultUrl();
    state.protocol = event.target.value;
    if ($('#base-url').value === previousDefault) $('#base-url').value = defaultUrl();
    clearFeedback();
    syncSummary();
  });
  $('#reset-url').addEventListener('click', () => { $('#base-url').value = defaultUrl(); clearFeedback(); syncSummary(); });
  for (const field of ['#api-key', '#base-url', '#provider-name']) $(field).addEventListener('input', () => { clearFeedback(); syncSummary(); });
  $('#connection-form').addEventListener('submit', event => {
    event.preventDefault();
    if (state.busy) return;
    clearFeedback();
    let message = '', invalidField = null;
    if (state.provider.id === 'custom' && !$('#provider-name').value.trim()) {
      message = '请为你的自定义供应商填写一个名称。'; invalidField = $('#provider-name'); setAdvanced(true);
    } else if (!$('#api-key').value.trim()) {
      message = refined ? '请输入 API Key。' : '请填写示例 API Key，再预览连接状态。'; invalidField = $('#api-key');
    } else {
      try {
        const url = new URL($('#base-url').value);
        if (!['https:', 'http:'].includes(url.protocol) || url.username || url.password || url.search || url.hash) throw new Error('invalid URL');
      } catch {
        message = '请填写有效的 HTTP(S) 服务根地址，不要附带密钥、查询参数或片段。'; invalidField = $('#base-url'); setAdvanced(true);
      }
    }
    if (invalidField) {
      invalidField.setAttribute('aria-invalid', 'true'); showFeedback(message); invalidField.focus(); return;
    }
    setBusy(true);
    if ($('#summary-state')) $('#summary-state').textContent = '演示连接中';
    state.timer = setTimeout(() => {
      setBusy(false);
      showFeedback('演示完成：连接成功后将进入「选择系统主题」。此处未验证真实 API。', true);
      if ($('#summary-state')) $('#summary-state').textContent = '演示完成';
    }, 850);
  });
  window.addEventListener('pagehide', () => { clearTimeout(state.timer); $('#api-key').value = ''; });
  window.addEventListener('pageshow', event => { if (event.persisted) { setBusy(false); clearFeedback(); } });
  chooseProvider('deepseek');
})();
