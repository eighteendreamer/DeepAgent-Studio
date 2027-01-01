'use strict';
// Run from the PowerShell driver. Prepare only in its disposable Git checkout.
const fs = require('node:fs');
const p = require('node:path');
const {createHash,createPublicKey,verify} = require('node:crypto');
const read = f => fs.readFileSync(f, 'utf8').replace(/^\uFEFF/, '');
const json = f => JSON.parse(read(f));
function requireTrue(ok, msg) { if (!ok) throw Error(msg); }
function replaceOne(s, a, b) {
  const parts = s.split(a);
  requireTrue(parts.length === 2, 'Source changed, review Store isolation: ' + a);
  return parts.join(b);
}
function validVersion(v) {
  return typeof v === 'string' && /^[1-9][0-9]{0,4}\.(?:0|[1-9][0-9]{0,4})\.(?:0|[1-9][0-9]{0,4})\.0$/.test(v)
    && v.split('.').every(n => Number(n)<=65535);
}
function paths(root) {
  const desktop = p.join(root,'apps/desktop');
  const tauri = p.join(desktop,'src-tauri');
  return {desktop,tauri,conf:p.join(tauri,'tauri.conf.json'),lib:p.join(tauri,'src/lib.rs'),
          ui:p.join(desktop,'src/update.ts'),cap:p.join(tauri,'capabilities/default.json'),
          parser:p.join(root,'apps/installer/scripts/stage-payload.cjs')};
}
function prepare(root, write=false) {
  const t=paths(root), cfg=json(t.conf), cap=json(t.cap);
  const sidecar=p.join(t.desktop,'scripts/prepare-sidecar.cjs');
  const helper=read(p.join(t.desktop,'scripts/prepare-sandbox-helper.cjs'));
  const backend=read(p.join(root,'crates/deepagent-app-core/src/platform/sandbox_backend/platform.rs'));
  const pin='process.env.DEEPAGENT_SANDBOX_PUBLIC_KEY = publicKey;';
  requireTrue(json(p.join(t.desktop,'package.json')).scripts.tauri==='node scripts/prepare-sidecar.cjs tauri' &&
    cfg.build.beforeBuildCommand.includes('node scripts/prepare-sandbox-helper.cjs build') &&
    helper.includes('if (env.WINDOWS_CERTIFICATE) signWindowsHelper(destination, env);') &&
    helper.includes('crypto.generateKeyPairSync("ed25519")') &&
    helper.includes('return verifyPreparedHelper(repoRoot, process.env.DEEPAGENT_SANDBOX_PUBLIC_KEY)') &&
    backend.includes('option_env!("DEEPAGENT_SANDBOX_PUBLIC_KEY")') &&
    backend.includes('ring::signature::ED25519'), 'Expected the packaged Ed25519 helper workflow from bd0048e. Review the committed sources.');
  // Capture only the public key supplied to the CLI and desktop compiler, outside the payload.
  const wrapper=replaceOne(read(sidecar),pin,pin+'\n    if (require.main === module && process.argv[2] === "tauri" && process.argv[3] === "build") fs.writeFileSync(path.join(repoRoot, "..", "sandbox-pin.txt"), publicKey, {flag:"wx"});');
  if(write) requireTrue(!process.env.WINDOWS_CERTIFICATE && !process.env.DEEPAGENT_SANDBOX_PUBLIC_KEY,'Unexpected external signing environment');
  requireTrue(cfg.productName==='DeepAgent Studio' && cfg.bundle.externalBin.includes('binaries/deepagent')
    && cfg.plugins.updater && cap.permissions.includes('updater:default'),'Review changed Tauri config');
  requireTrue(typeof require(t.parser).parseInstallFiles==='function','Missing project file list parser');
  const rust=replaceOne(replaceOne(read(t.lib),
    '.plugin(tauri_plugin_updater::Builder::new().build())',''),
    '.with_updater(Arc::new(chat_update::Updater::new(app.handle().clone())))','');
  const ui=replaceOne(read(t.ui),'if (!inTauri()) return Promise.resolve(false);',
    'if (!inTauri() || (import.meta as unknown as { env?: Record<string, string> }).env?.VITE_MSIX_STORE === "1") return Promise.resolve(false);');
  cfg.bundle.createUpdaterArtifacts=false;
  delete cfg.plugins.updater;
  cap.permissions=cap.permissions.filter(x=>x!=='updater:default');
  for(const [f,n] of [['StoreLogo',50],['Square44x44Logo',44],['Square150x150Logo',150]]) {
    const png=fs.readFileSync(p.join(t.tauri,'icons',f+'.png'));
    requireTrue(png.toString('hex',0,8)==='89504e470d0a1a0a' && png.readUInt32BE(16)===n && png.readUInt32BE(20)===n,
      'Unexpected icon: '+f);
  }
  if(write) {
    requireTrue(p.basename(root)==='checkout' && fs.existsSync(p.join(root,'..','.store-temp')), 'Refusing to patch the original tree');
    fs.writeFileSync(t.conf,JSON.stringify(cfg,null,2)+'\n');
    fs.writeFileSync(t.cap,JSON.stringify(cap,null,2)+'\n');
    fs.writeFileSync(t.lib,rust);
    fs.writeFileSync(t.ui,ui);
    fs.writeFileSync(sidecar,wrapper);
  }
  console.log('Checked desktop sources, icons and sandbox signing (Ed25519). Tauri version '+cfg.version);
}
function executable(file) {
  const b=Buffer.alloc(4096), fd=fs.openSync(file,'r');
  try { const size=fs.readSync(fd,b);const i=b.readUInt32LE(60);
    requireTrue(b.toString('ascii',0,2)==='MZ' && i+6<=size && b.readUInt32LE(i)===0x4550 && b.readUInt16LE(i+4)===0x8664,
      'Expected Windows x64 binary: '+file);
  } finally { fs.closeSync(fd); }
}
function checkStorePath(name) {
  requireTrue(!/^resources\/skills\/reverse(?:\/|$)/i.test(name.replaceAll('\\','/')),
    'The optional reverse skill must not be bundled in the Store package');
}
function stage(root, dest, version) {
  requireTrue(validVersion(version),'Invalid Store version');
  const t=paths(root), cfg=json(t.conf);
  requireTrue(!cfg.plugins.updater && cfg.bundle.createUpdaterArtifacts===false &&
    !read(t.lib).includes('tauri_plugin_updater::Builder') && !read(t.lib).includes('.with_updater(')
    && !json(t.cap).permissions.includes('updater:default') && read(t.ui).includes('VITE_MSIX_STORE'),
    'Store updater isolation not applied');
  const files=fs.globSync('target/release/nsis/**/installer.nsi',{cwd:t.tauri});
  requireTrue(files.length===1,'Expected exactly one generated NSIS install script');
  const parsed=require(t.parser).parseInstallFiles(read(p.join(t.tauri,files[0])));
  requireTrue(parsed.version===cfg.version,'Version mismatch between Tauri and install script');
  const seen=new Set(), app=p.join(dest,'App'), assets=p.join(dest,'Assets');
  fs.mkdirSync(dest);fs.mkdirSync(assets);
  for(const item of parsed.files){
    checkStorePath(item.path);
    const key=item.path.toLowerCase();
    requireTrue(!seen.has(key) && !/[\\:\x00-\x1f]/.test(key) &&
      key.split('/').every(x=>x && !/[. ]$/.test(x)) && !/\.(pfx|p12|key|pem)$|(^|\/)\.env(\.|$)/i.test(key),
      'Duplicate or invalid package path: '+key);
    const src=fs.realpathSync(item.source), rel=p.relative(fs.realpathSync(root),src);
    requireTrue(!p.isAbsolute(rel) && !rel.startsWith('..') && fs.statSync(src).isFile(),'Unexpected source: '+src);
    seen.add(key);
    const target=p.join(app,item.path);
    fs.mkdirSync(p.dirname(target),{recursive:true}); fs.copyFileSync(src,target);
  }
  for(const name of ['deepagent-desktop.exe','deepagent.exe','resources/sandbox/deepagent-command-runner.exe'])
    executable(p.join(app,name));
  const sb=p.join(app,'resources/sandbox'), m=json(p.join(sb,'manifest.json'));
  const h=m.helpers.windows.find(x=>x.id==='deepagent-command-runner');
  const hash=createHash('sha256').update(fs.readFileSync(p.join(sb,'deepagent-command-runner.exe'))).digest('hex');
  requireTrue(h?.bundled && h.required && h.sha256===hash && m.verification.signatureRequired===true &&
    m.verification.digestRequired===true && m.verification.protocolCompatibilityRequired===true &&
    m.protocol==='native-sandbox-v1','Invalid helper verification metadata or digest');
  const pin=read(p.join(root,'..','sandbox-pin.txt'));
  requireTrue(/^[A-Za-z0-9_-]{43}$/.test(pin) && typeof h.signature==='string','Missing sandbox public key or signature');
  const key=createPublicKey({key:{kty:'OKP',crv:'Ed25519',x:pin},format:'jwk'});
  requireTrue(verify(null,Buffer.from('native-sandbox-v1:deepagent-command-runner:'+hash),key,
    Buffer.from(h.signature,'base64')),'Invalid staged sandbox Ed25519 signature');
  console.log('Verified staged sandbox helper SHA-256 and Ed25519 signature.');
  for(const dir of ['plugins','mcp','skills','pets'])
    requireTrue([...seen].some(x=>x.startsWith('resources/'+dir+'/')),'Missing resources/'+dir);
  for(const f of ['LICENSE','THIRD_PARTY_NOTICES.md']) fs.copyFileSync(p.join(root,f),p.join(dest,f));
  for(const f of ['StoreLogo.png','Square44x44Logo.png','Square150x150Logo.png'])
    fs.copyFileSync(p.join(t.tauri,'icons',f),p.join(assets,f));
  const manifest=replaceOne(read(p.join(__dirname,'AppxManifest.xml')),'Version="1.0.0.0"','Version="'+version+'"');
  fs.writeFileSync(p.join(dest,'AppxManifest.xml'),manifest);
  console.log('Staged '+seen.size+' application files for Store '+version);
}
module.exports={validVersion,prepare,stage,checkStorePath};
if(require.main===module){
  const [mode,root,version,out]=process.argv.slice(2);
  requireTrue(validVersion(version),'Use a version such as 1.0.0.0, fourth component zero');
  if(mode==='check'||mode==='prepare') prepare(p.resolve(root),mode==='prepare');
  else if(mode==='stage') stage(p.resolve(root),out,version);
  else throw Error('Unknown build step');
}
