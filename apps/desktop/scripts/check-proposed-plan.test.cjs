const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ts = require('typescript');

const root = path.resolve(__dirname, '..');
function load(relative) {
  const module = { exports: {} };
  const source = fs.readFileSync(path.join(root, relative), 'utf8');
  const code = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  }).outputText;
  vm.runInNewContext(code, { module, exports: module.exports });
  return module.exports;
}

const { parseProposedPlan } = load('src/components/chat-timeline/proposedPlan.ts');

test('enters the plan container as soon as the opening marker arrives', () => {
  assert.deepEqual(JSON.parse(JSON.stringify(parseProposedPlan('<proposed_plan>第一步'))), {
    before: '',
    plan: '第一步',
    after: '',
    hasPlan: true,
    active: true,
  });
});

test('keeps partial stream markers out of normal markdown', () => {
  assert.deepEqual(JSON.parse(JSON.stringify(parseProposedPlan('说明\n<proposed_pla'))), {
    before: '说明\n',
    plan: '',
    after: '',
    hasPlan: true,
    active: true,
  });
  assert.deepEqual(JSON.parse(JSON.stringify(parseProposedPlan('<proposed_plan>正文</proposed_pl'))), {
    before: '',
    plan: '正文',
    after: '',
    hasPlan: true,
    active: true,
  });
});

test('returns text after the closing marker to normal rendering', () => {
  assert.deepEqual(JSON.parse(JSON.stringify(parseProposedPlan('<proposed_plan>正文</proposed_plan>\n继续回答'))), {
    before: '',
    plan: '正文',
    after: '\n继续回答',
    hasPlan: true,
    active: false,
  });
});
