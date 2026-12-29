// Only the maintainer importer fetches individual source videos. Builds verify bundled files offline.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');

const root = path.resolve(__dirname, '../src-tauri/resources/pets/dsh-pet');
const base = 'https://github.com/Houraiji9/ai-pet-7in1/releases/download/assets/';
const digest = bytes => crypto.createHash('sha256').update(bytes).digest('hex');

async function download(asset) {
  for (let attempt = 0; ; attempt++) {
    try {
      const response = await fetch(`${base}${asset.sha256}.webm`, { signal: AbortSignal.timeout(120_000) });
      if (!response.ok) {
        const error = new Error(`HTTP ${response.status}`);
        error.retryable = response.status === 429 || response.status >= 500;
        await response.body?.cancel();
        throw error;
      }
      if (Number(response.headers.get('content-length')) > asset.bytes) {
        await response.body?.cancel();
        throw new Error('Unexpected video size');
      }
      const chunks = [];
      let size = 0;
      for await (const chunk of response.body) {
        size += chunk.length;
        if (size > asset.bytes) throw new Error('Video exceeds pinned size');
        chunks.push(chunk);
      }
      return Buffer.concat(chunks);
    } catch (error) {
      if (attempt >= 2 || !(error.retryable || error instanceof TypeError || error.name === 'TimeoutError')) throw error;
      console.log(`[pet-assets] retry ${attempt + 1}: ${asset.path}`);
      await new Promise(resolve => setTimeout(resolve, 1000 * (attempt + 1)));
    }
  }
}

function verified(file, asset) {
  try {
    const bytes = fs.readFileSync(file);
    return bytes.length === asset.bytes && digest(bytes) === asset.sha256;
  } catch (error) {
    if (error.code === 'ENOENT') return false;
    throw error;
  }
}

async function prepareAssets(assets, destination = root) {
  let cursor = 0;
  let downloaded = 0;
  await Promise.all(Array.from({ length: Math.min(16, assets.length) }, async () => {
    while (cursor < assets.length) {
      const asset = assets[cursor++];
      if (!/^ai-pet-7in1\/(gpt|claude|gemini|glm|kimi|grok)\/webm\/[^/\\:]+\.webm$/u.test(asset.path)
          || !/^[a-f0-9]{64}$/.test(asset.sha256) || !Number.isSafeInteger(asset.bytes)
          || asset.bytes <= 0 || asset.bytes > 32 * 1024 * 1024) {
        throw new Error(`Invalid pinned pet asset: ${asset.path}`);
      }
      const target = path.join(destination, asset.path);
      if (verified(target, asset)) continue;
      // Unique sibling temp files permit concurrent dev/build preparation.
      fs.mkdirSync(path.dirname(target), { recursive: true });
      const temporary = `${target}.${crypto.randomUUID()}.part`;
      try {
        const bytes = await download(asset);
        if (bytes.length !== asset.bytes || digest(bytes) !== asset.sha256
            || !bytes.subarray(0, 4).equals(Buffer.from([0x1a, 0x45, 0xdf, 0xa3]))) {
          throw new Error('Video size, SHA-256 or WebM signature mismatch');
        }
        fs.writeFileSync(temporary, bytes, { flag: 'wx' });
        fs.renameSync(temporary, target);
        downloaded++;
        if (downloaded % 30 === 0) console.log(`[pet-assets] downloaded ${downloaded} videos`);
      } catch (error) {
        throw new Error(`Pet resource ${asset.path}: ${error.message}`, { cause: error });
      } finally {
        fs.rmSync(temporary, { force: true });
      }
    }
  }));
  console.log(`[pet-assets] verified ${assets.length} additional pet videos; downloaded ${downloaded}`);
}

// Collection covers are intentionally bundled so the settings page can show
// every character before its full animation pack is downloaded.
const isOptionalAsset = file => /^ai-pet-7in1\/[^/]+\//.test(file)
  && !/\/cover\.png$/u.test(file);

const bundledDefaultAnimations = new Set([
  'webm/待机呼吸休闲.webm',
  'webm/原地左转奔跑.webm',
  'webm/原地小憩沉眠.webm',
]);
const isBundledAsset = file => {
  if (isOptionalAsset(file)) return false;
  if (file.startsWith('webm/')) return bundledDefaultAnimations.has(file);
  if (file.startsWith('preview/')) return file === 'preview/daiji-huxi-xiuxian.gif';
  return true;
};

if (require.main === module) {
  const catalog = JSON.parse(fs.readFileSync(path.join(root, 'catalog.json'), 'utf8'));
  const bundled = catalog.files.filter(asset => !isOptionalAsset(asset.path));
  for (const asset of bundled) {
    if (!verified(path.join(root, asset.path), asset)) throw new Error(`Invalid bundled pet asset: ${asset.path}`);
  }
  console.log(`[pet-assets] verified ${bundled.length} bundled files offline`);
}

module.exports = { prepareAssets, verified, digest, root, isOptionalAsset, isBundledAsset };
