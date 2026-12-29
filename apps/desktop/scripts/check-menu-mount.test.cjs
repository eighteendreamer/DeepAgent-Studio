const test = require('node:test');
const assert = require('node:assert/strict');
const { createElement: h } = require('react');
const { createRoot } = require('react-dom/client');
const { flushSync } = require('react-dom');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');

const springMotion = loadTypeScript('../src/components/ui/springMotion.ts', {
  '../settings/interactionPreferences': loadTypeScript('../src/components/settings/interactionPreferences.ts'),
});
const { MorphingMenuShell } = loadTypeScript('../src/components/ui/MorphingMenuShell.tsx', {
  '../shadcn/utils': loadTypeScript('../src/components/shadcn/utils.ts'),
  './MorphPanelLayoutContext': loadTypeScript('../src/components/ui/MorphPanelLayoutContext.tsx'),
  './menuSurface.css': {},
  './SpringSurface': loadTypeScript('../src/components/ui/SpringSurface.tsx', {
    './liquidMenuMotion': loadTypeScript('../src/components/ui/liquidMenuMotion.ts', { './springMotion': springMotion }),
    './menuSurface.css': {},
    './springMotion': springMotion,
  }),
});

// React owns the real ref, effect and unmount lifecycles. Supply only the browser
// primitives needed to control viewport measurements and finish a fade on demand.
function fixture(t, reduced = false) {
  const anchorRect = { left: 20, right: 140, top: 400, bottom: 432 };
  const size = { width: 224, height: 264 };
  const events = [], animations = [], mutations = new Set(), observed = new Set();
  let reads = 0, remeasure;
  const document = new EventTarget();
  const window = Object.assign(new EventTarget(), {
    document, innerWidth: 1280, innerHeight: 800, HTMLIFrameElement: class {},
    matchMedia: () => ({ matches: reduced }),
  });
  class Element extends EventTarget {
    nodeType = 1;
    ownerDocument = document;
    style = {};
    attrs = new Map();
    children = [];
    constructor(tag) { super(); this.nodeName = this.tagName = tag.toUpperCase(); }
    appendChild(child) { child.parentNode = this; this.children.push(child); }
    removeChild(child) { this.children.splice(this.children.indexOf(child), 1); child.parentNode = null; }
    setAttribute(key, value) { this.attrs.set(key, String(value)); }
    getAttribute(key) { return this.attrs.get(key) ?? null; }
    hasAttribute(key) { return this.attrs.has(key); }
    removeAttribute(key) { this.attrs.delete(key); }
    toggleAttribute(key, value) { if (value) this.setAttribute(key, ''); else this.removeAttribute(key); }
    get dataset() { return { state: this.getAttribute('data-state') }; }
    get className() { return this.getAttribute('class') ?? ''; }
    *walk() { yield this; for (const child of this.children) yield* child.walk(); }
    querySelector(tag) { return [...this.walk()].find(node => node.tagName === tag.toUpperCase()); }
    contains(node) { return [...this.walk()].includes(node); }
    closest() { return null; }
    focus() { document.activeElement = this; }
    getBoundingClientRect() { reads++; return anchorRect; }
    get offsetWidth() { reads++; return Math.min(size.width, parseFloat(this.style.maxWidth) || Infinity); }
    get scrollHeight() { reads++; return size.height; }
    animate(frames, options) {
      const animation = { node: this, frames, options, playState: 'running',
        cancel() { this.playState = 'idle'; },
        finish() { this.playState = 'finished'; flushSync(() => this.onfinish?.()); } };
      animations.push(animation);
      return animation;
    }
  }
  document.createElement = tag => new Element(tag);
  document.defaultView = window;
  document.body = document.activeElement = new Element('body');
  const browser = {
    window, document, cancelAnimationFrame() {}, getComputedStyle: () => ({ opacity: '0.4' }),
    ResizeObserver: class {
      constructor(callback) { remeasure = callback; }
      observe(node) { observed.add(node); }
      disconnect() { observed.clear(); }
    },
    MutationObserver: class {
      constructor(callback) { this.callback = callback; }
      observe() { mutations.add(this.callback); }
      disconnect() { mutations.delete(this.callback); }
    },
  };
  const original = new Map(Object.keys(browser).map(key => [key, Object.getOwnPropertyDescriptor(globalThis, key)]));
  Object.assign(globalThis, browser);
  const host = new Element('div');
  const root = createRoot(host);
  t.after(async () => {
    root.unmount();
    await new Promise(resolve => setImmediate(resolve));
    for (const [key, descriptor] of original) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else delete globalThis[key];
    }
  });
  function render(open, props = {}) {
    flushSync(() => root.render(h(MorphingMenuShell, {
      open, onOpenChange: value => events.push(value), layoutId: 'menu',
      trigger: h('button', null, 'Trigger'), panelLabel: 'Options', ...props,
    }, h('span', null, 'Choice'))));
    flushSync(() => { for (const notify of mutations) notify(); });
  }
  return {
    render, events, animations, document, window, observed, anchorRect, size, resize: () => remeasure(),
    get reads() { return reads; },
    get anchor() { return [...host.walk()].find(node => node.hasAttribute('data-motion-id')); },
    get trigger() { return host.querySelector('button'); },
    get panel() { return [...host.walk()].find(node => node.hasAttribute('data-morph-panel')); },
  };
}

test('a docked terminal reduces the menu viewport and closing it restores the preferred side', t => {
  const f = fixture(t);
  f.render(false);
  const bounds = { top: 48, bottom: 800 };
  const workspace = Object.assign(new EventTarget(), { getBoundingClientRect: () => bounds });
  f.anchor.closest = selector => selector === '[data-menu-viewport]' ? workspace : null;
  f.render(true, { panelPlacement: 'below' });
  assert.notEqual(f.panel.style.top, 'auto');
  bounds.bottom = 484;
  f.resize();
  assert.equal(f.panel.style.top, 'auto', 'open upward when the terminal covers the lower half');
  assert.equal(f.panel.style.maxHeight, '332px');
  bounds.bottom = 800;
  f.resize();
  assert.notEqual(f.panel.style.top, 'auto');
});

test('mounting a closed menu never measures or mounts a hidden panel', t => {
  const f = fixture(t);
  f.render(false);
  f.render(false);
  assert.equal(f.reads, 0);
  assert.equal(f.animations.length, 0);
  assert.equal(f.observed.size, 0);
  assert.equal(f.panel, undefined);
  assert.equal(f.trigger.textContent, 'Trigger');
});

for (const reduced of [false, true]) test('one stationary trigger and one menu surface throughout open and close (reduced=' + reduced + ')', t => {
  const f = fixture(t, reduced);
  f.render(false);
  const { anchor, trigger } = f;
  trigger.focus();
  f.render(true);
  const { panel } = f;
  assert.equal(f.document.activeElement, panel);
  assert.ok(f.reads > 0);
  assert.equal(panel.inert, false);
  const checkLayers = () => {
    assert.equal(f.anchor, anchor);
    assert.equal(f.trigger, trigger);
    assert.ok(!trigger.inert);
    assert.match(panel.className, /\babsolute\b/);
    const fills = [...anchor.walk()].filter(el => el.className.includes('bg-') || el.style.backgroundColor);
    assert.equal(fills.length, 1);
    assert.equal(fills[0], panel);
    for (const node of [anchor, trigger.parentNode, trigger]) {
      assert.doesNotMatch(node.className, /\b(?:hidden|invisible|opacity-0)\b/);
      for (const key of ['transform', 'translate', 'width', 'height', 'left', 'top', 'opacity']) assert.ok(!node.style[key]);
    }
  };
  checkLayers();
  f.animations.at(-1)?.finish();
  f.render(false);
  assert.equal(f.document.activeElement, trigger);
  assert.equal(f.observed.size, 0);
  if (reduced) {
    assert.equal(f.animations.length, 0);
  } else {
    assert.equal(f.panel, panel);
    assert.equal(panel.inert, true);
    assert.equal(panel.getAttribute('aria-hidden'), 'true');
    checkLayers();
    assert.equal(f.animations.length, 2);
    for (const [index, fade] of f.animations.entries()) {
      assert.equal(fade.node, panel);
      assert.equal(fade.options.duration, 100);
      const transforms = ['scale(0.98)', 'scale(1)'];
      assert.deepEqual(fade.frames.map(frame => frame.transform), index ? transforms.reverse() : transforms);
      assert.equal(fade.options.easing, 'ease-out');
    }
    assert.deepEqual(f.animations.map(a => a.frames.at(-1).opacity), [1, 0]);
    f.animations.at(-1).finish();
  }
  assert.equal(f.panel, undefined);
  const reads = f.reads;
  f.window.dispatchEvent(new Event('resize'));
  f.render(false);
  assert.equal(f.reads, reads);
  assert.equal(f.trigger, trigger);
});

test('reopening during exit keeps the existing panel and cancels obsolete dismissal', t => {
  const f = fixture(t);
  f.render(true);
  const panel = f.panel;
  f.render(false);
  const exiting = f.animations.at(-1);
  f.render(true);
  assert.equal(exiting.playState, 'idle');
  exiting.finish();
  assert.equal(f.panel, panel);
  assert.equal(panel.inert, false);
  assert.equal(panel.getAttribute('aria-hidden'), 'false');
  assert.equal(f.animations.at(-1).frames[0].opacity, 0.4, 'resume from the displayed opacity');
});

test('Escape is consumed once, respects nested dialogs, and dismissal handlers detach on close', t => {
  const f = fixture(t);
  const escape = () => Object.assign(new Event('keydown', { cancelable: true }), { key: 'Escape' });
  f.render(true);
  const handled = escape();
  handled.preventDefault();
  f.document.dispatchEvent(handled);
  assert.deepEqual(f.events, []);
  const event = escape();
  f.document.dispatchEvent(event);
  assert.equal(event.defaultPrevented, true);
  assert.deepEqual(f.events, [false]);
  f.render(false);
  f.document.dispatchEvent(escape());
  f.document.dispatchEvent(new Event('pointerdown'));
  assert.deepEqual(f.events, [false]);
});

test('moving focus outside before dismissal does not steal it back', t => {
  const f = fixture(t);
  f.render(false);
  f.trigger.focus();
  f.render(true);
  f.document.body.focus();
  f.document.dispatchEvent(new Event('pointerdown'));
  assert.deepEqual(f.events, [false]);
  f.render(false);
  assert.equal(f.document.activeElement, f.document.body);
});

test('content growth flips placement and viewport resize restores the preferred side', t => {
  const f = fixture(t);
  Object.assign(f.anchorRect, { left: 1196, right: 1224, top: 544, bottom: 572 });
  f.size.height = 140;
  f.render(true, { panelPlacement: 'below' });
  const { anchor, panel } = f;
  assert.ok(f.observed.has(anchor) && f.observed.has(panel));
  assert.equal(panel.style.left, '-152px', 'menu fits inside the 12px viewport inset');
  assert.equal(panel.style.maxHeight, '208px');
  assert.equal(panel.style.top, 'calc(100% + 8px)');
  assert.equal(panel.style.bottom, 'auto');
  f.size.height = 620;
  f.resize();
  assert.equal(panel.style.maxHeight, '524px');
  assert.equal(panel.style.top, 'auto');
  assert.equal(panel.style.bottom, 'calc(100% + 8px)');
  f.window.innerHeight = 1280;
  f.window.dispatchEvent(new Event('resize'));
  assert.equal(panel.style.top, 'calc(100% + 8px)');
  assert.equal(panel.style.bottom, 'auto');
  assert.equal(f.anchor, anchor);
  assert.equal(f.panel, panel);
  assert.equal(f.animations.length, 1, 'placement changes must not restart the reveal');
});

test('right-aligned content stays inside the supplied surface as its width shrinks', t => {
  const f = fixture(t);
  const edges = { left: 360, right: 1024 };
  const boundary = { getBoundingClientRect: () => edges };
  Object.assign(f.anchorRect, { left: 368, right: 440, top: 30, bottom: 62 });
  f.render(true, { panelAlign: 'right', horizontalBoundaryRef: { current: boundary } });
  assert.ok(f.observed.has(boundary));
  assert.equal(f.panel.style.maxWidth, '664px');
  assert.equal(f.panel.style.left, '-8px');
  assert.equal(f.panel.style.top, 'calc(100% + 8px)', 'flips below when above has only 10px');
  Object.assign(f.anchorRect, { left: 620, right: 692 });
  f.resize();
  assert.equal(f.panel.style.left, '-152px');
  edges.left = 600;
  edges.right = 760;
  f.resize();
  assert.equal(f.panel.style.maxWidth, '160px');
  assert.equal(f.panel.style.left, '-20px');
});
