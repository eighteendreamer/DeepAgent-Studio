const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const { prepareAssets, digest } = require('./prepare-pet-assets.cjs');

test('preparation repairs corrupt media, verifies content and reuses the offline cache', async t => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'pet-assets-'));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  const bytes = Buffer.from([0x1a, 0x45, 0xdf, 0xa3, 1, 2, 3, 4]);
  const asset = { path: 'ai-pet-7in1/gpt/webm/idle.webm', bytes: bytes.length, sha256: digest(bytes) };
  const target = path.join(directory, asset.path);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.writeFileSync(target, Buffer.alloc(bytes.length));
  const fetch = global.fetch;
  t.after(() => { global.fetch = fetch; });
  let requests = 0;
  global.fetch = async url => {
    requests++;
    assert.equal(url, `https://github.com/Houraiji9/ai-pet-7in1/releases/download/assets/${asset.sha256}.webm`);
    return new Response(bytes);
  };
  await prepareAssets([asset], directory);
  assert.deepEqual(fs.readFileSync(target), bytes);
  global.fetch = () => { throw new Error('offline'); };
  await prepareAssets([asset], directory);
  assert.equal(requests, 1);
});

test('untrusted paths and corrupt responses never replace an existing file', async t => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'pet-assets-'));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  const bytes = Buffer.from([0x1a, 0x45, 0xdf, 0xa3, 1, 2, 3, 4]);
  const asset = { path: 'ai-pet-7in1/gpt/webm/idle.webm', bytes: bytes.length, sha256: digest(bytes) };
  await assert.rejects(prepareAssets([{ ...asset, path: '../outside.webm' }], directory), /Invalid pinned/);
  const target = path.join(directory, asset.path);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.writeFileSync(target, 'keep');
  const fetch = global.fetch;
  t.after(() => { global.fetch = fetch; });
  global.fetch = async () => new Response(Buffer.alloc(bytes.length));
  await assert.rejects(prepareAssets([asset], directory), /mismatch/);
  assert.equal(fs.readFileSync(target, 'utf8'), 'keep');
  assert.deepEqual(fs.readdirSync(path.dirname(target)), ['idle.webm']);
  global.fetch = async () => new Response(Buffer.alloc(bytes.length + 1));
  await assert.rejects(prepareAssets([asset], directory), /exceeds/);
  assert.equal(fs.readFileSync(target, 'utf8'), 'keep');
});
