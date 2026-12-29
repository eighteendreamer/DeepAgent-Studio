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

const { parseProposedPlan, summarizeProposedPlan } = load('src/components/chat-timeline/proposedPlan.ts');
const { isPlanExecutionRequest, settlePlanPreview } = load('src/components/conversationModePreview.ts');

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

test('summarizes a plan for the compact inline preview', () => {
  assert.deepEqual(JSON.parse(JSON.stringify(summarizeProposedPlan(
    '# 学生管理系统实施方案\n\n目标是先完成基础架构和核心业务模块。\n\n## 数据库设计\n- users',
  ))), {
    title: '学生管理系统实施方案',
    description: '目标是先完成基础架构和核心业务模块。',
  });
});

test('recognizes the explicit plan execution follow-up', () => {
  assert.equal(isPlanExecutionRequest('开始执行这个方案'), true);
  assert.equal(isPlanExecutionRequest('执行此方案。'), true);
  assert.equal(isPlanExecutionRequest('请实施这个计划'), true);
  assert.equal(isPlanExecutionRequest('implement this plan'), true);
  assert.equal(isPlanExecutionRequest('请修改第二步'), false);
});

test('preserves a dismissed proposal for later execution', () => {
  const parked = {
    runId: 'proposal-1',
    phase: 'parked',
    markdown: '# 方案',
    proposalId: 'proposal-1',
  };
  assert.deepEqual(settlePlanPreview(parked, 'proposal-1', true, {
    id: 'proposal-1',
    markdown: '# 方案',
  }), parked);
});

test('rehydrates a dismissed proposal as parked instead of showing the review prompt again', () => {
  assert.deepEqual(JSON.parse(JSON.stringify(settlePlanPreview(undefined, 'proposal-1', true, {
    id: 'proposal-1',
    markdown: '# 方案',
  }, 'proposal-1'))), {
    runId: 'proposal-1',
    phase: 'parked',
    markdown: '# 方案',
    proposalId: 'proposal-1',
  });
});

test('shows the review prompt for a newer proposal after an older one was dismissed', () => {
  assert.equal(settlePlanPreview(undefined, 'proposal-2', true, {
    id: 'proposal-2',
    markdown: '# 新方案',
  }, 'proposal-1')?.phase, 'review');
});
