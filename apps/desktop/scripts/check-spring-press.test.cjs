const test = require('node:test');
const assert = require('node:assert/strict');
const React = require('react');
const { renderToStaticMarkup } = require('react-dom/server');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');

const utils = { cn: (...classes) => classes.filter(Boolean).join(' ') };
const imports = {
  '../shadcn/utils': utils, './utils': utils,
  './motion': { MOTION: { fast: 'transition-colors duration-100' } },
  './button.module.css': {default: {}}, './control-tokens.module.css': {default: {}},
};

for (const [file, name, props, icon] of [
  ['shadcn/button', 'Button', { size: 'icon', variant: 'ghost' }, true],
  ['ui/IconButton', 'IconButton', {}, true],
  ['ui/TintButton', 'TintButton', {}, false],
  ['arc/button/button', 'Button', { loading: true }, false],
  ['shadcn/arc/button', 'Button', { loading: true }, false],
]) {
  test(file + ' renders one stationary press target and keeps its label', () => {
    const Control = loadTypeScript('../src/components/' + file + '.tsx', imports)[name];
    const render = props => renderToStaticMarkup(React.createElement(Control, props, 'action'));
    const html = render(props);
    assert.equal((html.match(/<button\b/g) ?? []).length, 1);
    assert.match(html, /action/);
    assert.doesNotMatch(html, /transform:|scale:|translate:/);
    if (icon) {
      assert.match(html, /ui-icon-button/);
      assert.doesNotMatch(html, /rounded-full/);
    }
    if (props.loading) {
      assert.match(html, /aria-disabled="true"/);
      assert.match(html, /aria-busy="true"/);
      assert.doesNotMatch(html, / disabled=""/);
    }
    assert.match(render({ disabled: true }), / disabled=""/);
  });
}
