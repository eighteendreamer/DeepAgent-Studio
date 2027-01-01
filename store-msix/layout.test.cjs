'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { checkStorePath } = require('./layout.cjs');

test('Store rejects the entire optional reverse skill even if a build step restores it', () => {
  for (const name of ['resources/skills/reverse/SKILL.md', 'Resources\\Skills\\REVERSE\\nested\\ref.md']) {
    assert.throws(() => checkStorePath(name), /must not be bundled/);
  }
  for (const name of ['resources/skills/docx/SKILL.md', 'resources/sandbox/manifest.json', 'resources/skills/reverse-index.md']) {
    assert.doesNotThrow(() => checkStorePath(name));
  }
});
