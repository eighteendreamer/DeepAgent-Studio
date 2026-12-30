const test = require('node:test');
const assert = require('node:assert/strict');
const { loadTypeScript } = require('./audit-workflow-contract.cjs');

test('queue editor retains failed edits, serializes delivery and binds writes to the original session', async () => {
  const slots = []; let cursor = 0, rejectWrite, pending, calls = [], errors = [];
  const entry = id => ({ state: 'editing', request: { id, prompt: 'wrapped', editor: { text: 'original text' }, display: { attachments: [{ name: 'report.xlsx' }] } } });
  let queues = { a: { items: [entry('one')] }, b: { items: [entry('two')] } };
  const react = {
    useState(initial) { const slot = cursor++; if (!(slot in slots)) slots[slot] = initial; return [slots[slot], value => { slots[slot] = typeof value === 'function' ? value(slots[slot]) : value; }]; },
    useRef(initial) { const slot = cursor++; if (!(slot in slots)) slots[slot] = { current: initial }; return slots[slot]; },
  };
  const { useFollowUpEditor } = loadTypeScript('../src/components/useFollowUpEditor.ts', {
    react,
    'react-i18next': { useTranslation: () => ({ t: (_key, options) => options?.defaultValue ?? 'Attachment' }) },
    '../followUpApi': {
      useFollowUps: selector => selector({ queues }),
      controlFollowUps: (session, action) => { calls.push({ session, action }); return new Promise((resolve, reject) => { pending = resolve; rejectWrite = reject; }); },
    },
    './message': { message: { error: error => errors.push(error) } },
  });
  const render = session => { cursor = 0; return useFollowUpEditor(session); };
  let editor = render('a');
  assert.deepEqual(editor.attachmentNames, ['report.xlsx']);
  editor.onChange('edited text'); editor = render('a');
  const failed = editor.onSave(editor.text);
  assert.equal(render('a').pending, true);
  assert.equal(await editor.onSave('double click'), false);
  rejectWrite(Error('disk unavailable')); assert.equal(await failed, false);
  assert.equal(render('a').text, 'edited text'); assert.equal(errors.length, 1);
  render('b').onChange('separate draft');
  assert.equal(render('a').text, 'edited text');
  const retry = render('a').onSave('edited text');
  assert.equal(render('b').text, 'separate draft');
  pending(); assert.equal(await retry, true);
  assert.equal(calls.at(-1).session, 'a');
  assert.deepEqual(calls.at(-1).action, { type: 'edit', id: 'one', prompt: 'edited text' });
  editor = render('b'); editor.onChange('cancel this');
  const cancelled = render('b').onCancel(); pending(); await cancelled;
  assert.deepEqual(calls.at(-1), { session: 'b', action: { type: 'cancel_edit', id: 'two' } });
  queues = { a: { items: [] }, b: { items: [] } };
  assert.equal(render('b'), undefined);
});
