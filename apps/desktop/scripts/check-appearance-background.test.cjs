const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');

const KEY = 'settings.appearance.wallpaper.';
const image = { dataUrl: 'data:image/webp;base64,UklGRg==', name: 'wallpaper.webp' };
const settle = () => new Promise(resolve => setImmediate(resolve));

function host({ backgroundImage = image, prepare = async () => image, failSave = false } = {}) {
  const cells = [], effects = [], cleanups = [], writes = [];
  const preferences = { backgroundImage, backgroundStrength: 59 };
  let cursor = 0, first = true, tree;
  const useState = initial => {
    const index = cursor++;
    if (!(index in cells)) cells[index] = typeof initial === 'function' ? initial() : initial;
    return [cells[index], next => { cells[index] = typeof next === 'function' ? next(cells[index]) : next; }];
  };
  const module = { exports: {} };
  const filename = path.resolve(__dirname, '../src/components/settings/AppearanceBackgroundSection.tsx');
  const code = ts.transpileModule(fs.readFileSync(filename, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports, require(name) {
    if (name === 'react') return { useState, useId: () => 'wallpaper', useMemo: fn => fn(),
      useRef: value => useState(() => ({ current: value }))[0],
      useEffect: fn => { if (first) effects.push(fn); },
    };
    if (name === 'react/jsx-runtime') return { jsx: (type, props) => ({ type, props }), jsxs: (type, props) => ({ type, props }) };
    if (name === 'react-i18next') return { useTranslation: () => ({ t: key => key }) };
    if (name === '../../theme/ThemeProvider') return { useThemeContext: () => ({ state: { preferences }, activePalette: {},
      updatePreferences(patch) { if (failSave) throw new Error('storage full'); writes.push(patch); Object.assign(preferences, patch); },
    }) };
    if (name === '../../theme/themeBackground') return {
      BACKGROUND_IMAGE_ACCEPT: 'image/png,image/jpeg,image/webp', MAX_BACKGROUND_STRENGTH: 100,
      BackgroundImageError: class extends Error {}, prepareBackgroundImage: prepare,
      wallpaperOpacity: value => value / 100, wallpaperTextExposure: () => 1, previewWallpaperOpacity() {},
    };
    return new Proxy({}, { get: (_, key) => String(key) });
  } }, { filename });
  function render() {
    cursor = 0; tree = module.exports.AppearanceBackgroundSection();
    first = false; effects.splice(0).forEach(fn => cleanups.push(fn()));
    return tree;
  }
  function nodes(node) {
    if (Array.isArray(node)) return node.flatMap(nodes);
    return node?.props ? [node, ...nodes(node.props.children)] : [];
  }
  render();
  return { render, nodes: (node = tree) => nodes(node), writes, preferences,
    button: key => nodes(tree).find(node => node.type === 'Button' && node.props['aria-label'] === KEY + key).props,
    input: () => nodes(tree).find(node => node.props.type === 'file').props,
    dispose: () => cleanups.forEach(fn => fn?.()),
  };
}

test('thumbnail uses the shared full-image viewer and separate replacement/removal buttons', () => {
  const h = host();
  const viewer = h.nodes().find(node => node.type === 'ImagePreviewTrigger');
  assert.equal(viewer.props.src, image.dataUrl);
  assert.ok(h.button('replace')); assert.ok(h.button('remove'));
  assert.equal(h.nodes(viewer).some(node => node.type === 'Button'), false, 'no nested action buttons');
  assert.equal(h.nodes().filter(node => node.type === 'HoverInfo').length, 4);
  h.dispose();
});

test('empty thumbnail uploads and existing thumbnail replaces through the same file input', async () => {
  for (const initial of [null, image]) {
    const h = host({ backgroundImage: initial });
    let opens = 0;
    h.input().ref.current = { click() { opens++; } };
    h.button(initial ? 'replace' : 'upload').onClick();
    assert.equal(opens, 1);
    const target = { files: [{ name: image.name }], value: image.name };
    h.input().onChange({ currentTarget: target });
    assert.equal(target.value, '', 'same image can be selected again');
    await settle(); h.render();
    assert.equal(h.writes.length, 1);
    assert.equal(h.preferences.backgroundImage, image);
    assert.equal(h.preferences.backgroundStrength, 59);
    h.dispose();
  }
});

test('removal clears only the background and leaves an upload entry', () => {
  const h = host();
  h.button('remove').onClick(); h.render();
  assert.equal(h.preferences.backgroundImage, null);
  assert.equal(h.preferences.backgroundStrength, 59);
  assert.ok(h.button('upload'));
  assert.equal(h.nodes().some(node => node.type === 'ImagePreviewTrigger'), false);
  h.dispose();
});

test('failed replacement or persistence preserves the original image', async () => {
  for (const options of [{ prepare: async () => { throw new Error('invalid image'); } }, { failSave: true }]) {
    const h = host(options);
    h.input().onChange({ currentTarget: { files: [{}], value: 'image.png' } });
    await settle(); h.render();
    assert.equal(h.writes.length, 0);
    assert.equal(h.preferences.backgroundImage, image);
    assert.ok(h.nodes().find(node => node.props.role === 'alert'));
    h.dispose();
  }
});

test('pending image processing disables mutation and cannot save after unmount', async () => {
  let resolve;
  const h = host({ prepare: () => new Promise(ok => { resolve = ok; }) });
  h.input().onChange({ currentTarget: { files: [{}], value: '' } }); h.render();
  assert.equal(h.button('replace').disabled, true);
  assert.equal(h.button('remove').disabled, true);
  h.dispose(); resolve(image); await settle();
  assert.equal(h.writes.length, 0);
});
