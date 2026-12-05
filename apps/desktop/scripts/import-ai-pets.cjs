// Maintainer-only importer: asset/config data is adapted to the existing Tauri
// catalog. No upstream Electron code, credentials, model matching or updater ships.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const ts = require('typescript');
const { prepareAssets, digest, root } = require('./prepare-pet-assets.cjs');
const { prepareArtwork, assetRecord } = require('./pet-artwork.cjs');

const revision = '08f2c6f3b2771f2c65ff4d6c14c8dfecba9647bc';
const ids = ['gpt', 'claude', 'gemini', 'glm', 'kimi', 'grok'];

function movement(config, action) {
  const p = { ...config.default, ...action.params };
  return { leadMs: Math.round(p.leadSec * 1000), tailMs: Math.round(p.tailSec * 1000),
    minDistance: p.minDist, maxDistance: p.maxDist };
}

function characterOf(id, spec, assets, dimensions) {
  const prefix = `ai-pet-7in1/${id}`;
  const a = spec.animations;
  const state = (actions, loop = false, fallback = 'idle') => ({ actions, loop, fallback });
  const work = a.events.workStatus;
  const groups = [
    { id: 'turn', actions: a.turn, weight: spec.animationWeights.turn },
    { id: 'click', actions: a.clicks },
    { id: 'move', actions: a.moves.actions.map(item => item.name), weight: spec.animationWeights.move },
    ...a.categories.map(({ id, actions, weight }) => ({ id, actions, weight })),
    ...Object.entries(a.events).map(([id, actions]) => ({ id, actions })),
  ];
  const actions = Object.fromEntries(assets.map(asset => {
    const name = path.basename(asset.path, '.webm');
    const move = a.moves.actions.find(action => action.name === name);
    return [name, { file: asset.path, preview: null, ...dimensions,
      ...(move && { movement: movement(a.moves, move) }) }];
  }));
  const ratio = dimensions.width / 640;
  return { id, name: spec.name, thumbnail: `${prefix}/character.png`, preview: null,
    canvas: dimensions, hitBox: { x: 200 * ratio, y: 50 * ratio, width: 240 * ratio, height: 285 * ratio },
    defaultSize: 462, actions, groups,
    states: { idle: state(a.idle, true, null), thinking: state([work[0]], true), working: state([work[1]], true),
      result: state([work[2]], true, 'working'), waiting: state([work[3]], true), success: state([work[4]]),
      error: state([work[5]]), drag: state(a.drag, true), click: state(a.clicks),
      enter: state(a.events['登场']), sleep: state(['原地小憩沉眠'], true) } };
}

async function main() {
  const [upstream, ffmpeg] = process.argv.slice(2);
  if (!upstream || !ffmpeg) throw new Error('Usage: node scripts/import-ai-pets.cjs <pinned upstream checkout> <ffmpeg>');
  const text = fs.readFileSync(path.join(upstream, 'app/config/species.jsonc'), 'utf8');
  const parsed = ts.parseConfigFileTextToJson('species.jsonc', text);
  if (parsed.error) throw new Error('Invalid upstream animation configuration');
  const response = await fetch('https://github.com/Houraiji9/ai-pet-7in1/releases/download/assets/manifest.json');
  if (!response.ok) throw new Error(`Manifest HTTP ${response.status}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  const manifest = JSON.parse(bytes);
  if (manifest.schema !== 1 || ids.some(id => manifest.files.filter(f => f.id === id).length !== 112)) {
    throw new Error('Upstream assets changed; review the new manifest before importing');
  }
  const files = manifest.files.map(f => ({ path: `ai-pet-7in1/${f.id}/webm/${f.name}.webm`, bytes: f.size, sha256: f.sha256 }));
  await prepareAssets(files);
  const catalog = JSON.parse(fs.readFileSync(path.join(root, 'catalog.json'), 'utf8'));
  catalog.characters = catalog.characters.filter(c => !ids.includes(c.id));
  catalog.files = catalog.files.filter(f => !f.path.startsWith('ai-pet-7in1/'));
  const ffprobe = path.join(path.dirname(ffmpeg), process.platform === 'win32' ? 'ffprobe.exe' : 'ffprobe');
  const run = (exe, args) => execFileSync(exe, args, { encoding: 'utf8', windowsHide: true });
  for (const id of ids) {
    const assets = files.filter(asset => asset.path.startsWith(`ai-pet-7in1/${id}/`));
    const idle = assets.find(asset => asset.path.endsWith('/待机呼吸休闲.webm'));
    const video = path.join(root, idle.path);
    const metadata = JSON.parse(run(ffprobe, ['-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=width,height', '-of', 'json', video]));
    const { width, height } = metadata.streams[0];
    const character = characterOf(id, parsed.config.species[id], assets, { width, height });
    const hit = character.hitBox;
    run(ffmpeg, ['-y', '-v', 'error', '-c:v', 'libvpx-vp9', '-i', video, '-frames:v', '1',
      '-vf', `crop=${hit.width}:${hit.height}:${hit.x}:${hit.y},scale=256:-1`, '-update', '1', path.join(root, character.thumbnail)]);
    const reference = character.thumbnail;
    catalog.characters.push(character);
    files.push(...prepareArtwork(character, ffmpeg));
    if (reference !== character.thumbnail) files.push(assetRecord(reference));
  }
  // Preserve the old character ID and all existing user settings. Its imported
  // configuration now participates in the same data-driven action scheduler.
  const original = catalog.characters.find(c => c.id === 'blue-maid');
  const spec = parsed.config.species.deepseek;
  for (const g of original.groups) {
    g.weight = g.id === 'turn' ? spec.animationWeights.turn : g.id === 'move' ? spec.animationWeights.move
      : spec.animations.categories.find(item => item.id === g.id)?.weight;
  }
  for (const action of spec.animations.moves.actions) {
    if (original.actions[action.name]) original.actions[action.name].movement = movement(spec.animations.moves, action);
  }
  const addText = (name, text) => {
    const relative = `ai-pet-7in1/${name}`;
    const data = Buffer.from(text.replace(/\r\n/g, '\n'));
    fs.writeFileSync(path.join(root, relative), data);
    files.push({ path: relative, bytes: data.length, sha256: digest(data) });
  };
  for (const file of ['LICENSE', 'LICENSE-ASSETS.md', 'NOTICE.md']) addText(file, fs.readFileSync(path.join(upstream, file), 'utf8'));
  addText('SOURCE.json', JSON.stringify({ repository: 'https://github.com/Houraiji9/ai-pet-7in1', revision,
    configSha256: digest(Buffer.from(text)), assetManifestSha256: digest(bytes), generated: manifest.generated }, null, 2) + '\n');
  addText('ATTRIBUTION.md', '# AI 七合一桌宠素材\n\n来源：https://github.com/Houraiji9/ai-pet-7in1\n\n'
    + '角色原作：ZipZipPipe《大 AI 与小 AI 们》；改编参考图：ApprenTice / AI-Fanworks。\n'
    + '六个角色动画：Houraiji9 在上述设计上的再创作。角色形象及动画为 CC BY-NC-SA 4.0，署名、非商业、相同方式共享；见 LICENSE-ASSETS.md。\n\n'
    + '本适配导入动画、动作配置、待机动画首帧，并另行制作列表三视图封面（见 ARTWORK.md）。Tauri、React/TypeScript 交互复用 DeepAgent Studio 现有桌宠链路，未引入 Electron、前台模型识别、账号额度查询、密钥读取、自动更新或聊天功能。\n'
    + 'DeepSeek 原版角色仍沿用 dsh-pet 资源及原有署名，以保留角色选择和用户创建流程。\n');
  catalog.files.push(...files);
  for (const name of ['ARTWORK.md']) {
    const relative = `ai-pet-7in1/${name}`;
    if (fs.existsSync(path.join(root, relative))) {
      const data = fs.readFileSync(path.join(root, relative));
      catalog.files.push({ path: relative, bytes: data.length, sha256: digest(data) });
    }
  }
  fs.writeFileSync(path.join(root, 'catalog.json'), JSON.stringify(catalog, null, 2) + '\n');
  console.log(`Imported ${ids.length} animated pets; kept blue-maid and the custom pack contract.`);
}

if (require.main === module) main().catch(error => { console.error(error); process.exitCode = 1; });
module.exports = { characterOf, movement };
