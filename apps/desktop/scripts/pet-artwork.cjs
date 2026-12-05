// Maintainer-only artwork preparation. List covers and decoded video posters
// have separate roles; reimporting animation data must preserve curated covers.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { digest, root } = require('./prepare-pet-assets.cjs');

function assetRecord(relative) {
  const bytes = fs.readFileSync(path.join(root, relative));
  return { path: relative, bytes: bytes.length, sha256: digest(bytes) };
}

function prepareArtwork(character, ffmpeg) {
  const directory = character.id === 'blue-maid' ? '' : `ai-pet-7in1/${character.id}/`;
  character.poster = `${directory}poster.png`;
  const idle = character.actions[character.states.idle.actions[0]];
  if (!idle) throw new Error(`Missing idle animation for ${character.id}`);
  // Keep the entire animation canvas: the first displayed frame must not jump
  // in size or position when the decoder replaces the loading image.
  execFileSync(ffmpeg, ['-y', '-v', 'error', '-c:v', 'libvpx-vp9', '-i', path.join(root, idle.file),
    '-frames:v', '1', '-update', '1', path.join(root, character.poster)], { windowsHide: true });
  const cover = `${directory}cover.png`;
  if (fs.existsSync(path.join(root, cover))) character.thumbnail = cover;
  return [...new Set([character.thumbnail, character.poster])].map(assetRecord);
}

if (require.main === module) {
  const ffmpeg = process.argv[2];
  if (!ffmpeg) throw new Error('Usage: node scripts/pet-artwork.cjs <ffmpeg>');
  const filename = path.join(root, 'catalog.json');
  const catalog = JSON.parse(fs.readFileSync(filename, 'utf8'));
  const records = catalog.characters.flatMap(character => prepareArtwork(character, ffmpeg));
  const replaced = new Set(records.map(record => record.path));
  catalog.files = [...catalog.files.filter(record => !replaced.has(record.path)), ...records];
  fs.writeFileSync(filename, JSON.stringify(catalog, null, 2) + '\n');
}

module.exports = { prepareArtwork, assetRecord };
