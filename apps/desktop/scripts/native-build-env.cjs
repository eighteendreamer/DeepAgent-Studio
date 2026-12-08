"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { pipeline } = require("node:stream/promises");
const { spawnSync } = require("node:child_process");

// Official portable distribution; digest published with the release asset:
// https://github.com/StrawberryPerl/Perl-Dist-Strawberry/releases/tag/SP_54051_64bit
const perlVersion = "5.40.5.1";
const perlUrl = `https://github.com/StrawberryPerl/Perl-Dist-Strawberry/releases/download/SP_54051_64bit/strawberry-perl-${perlVersion}-64bit-portable.zip`;
const perlSha256 = "6619fe7eeef921ccddb4aac3972fb602a0c690a3074205b863ade998d7bc79a6";

function isNativePerl(file, env) {
  const result = spawnSync(file, ["-MConfig", "-MFile::Spec::Functions=rel2abs", "-e",
    'exit(($^O eq "MSWin32" && rel2abs(".") =~ /\\\\/) ? 0 : 1)'],
  { env, encoding: "utf8", windowsHide: true, timeout: 10_000 });
  return !result.error && result.status === 0;
}

async function downloadArchive(url, file) {
  const response = await fetch(url, { signal: AbortSignal.timeout(600_000) });
  if (!response.ok) throw new Error(`Perl download failed: HTTP ${response.status}`);
  await pipeline(response.body, fs.createWriteStream(file, { flags: "wx" }));
}

function extractPerl(archive, destination) {
  // Only Perl and its licenses are needed, not the bundled GCC/Python toolchains.
  // Paths are passed via env, never interpolated into PowerShell source.
  const script = `
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $root = [IO.Path]::GetFullPath($env:DA_PERL_DEST) + [IO.Path]::DirectorySeparatorChar
    $zip = [IO.Compression.ZipFile]::OpenRead($env:DA_PERL_ARCHIVE)
    try {
      foreach ($entry in $zip.Entries) {
        if ($entry.FullName -notmatch '^(perl/|licenses/|README.txt$)') { continue }
        $target = [IO.Path]::GetFullPath([IO.Path]::Combine($root, $entry.FullName))
        if (!$target.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { throw 'Unsafe Perl archive entry' }
        if ($entry.FullName.EndsWith('/')) { continue }
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target)) | Out-Null
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $target)
      }
    } finally { $zip.Dispose() }
  `;
  const result = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], {
    env: { ...process.env, DA_PERL_ARCHIVE: archive, DA_PERL_DEST: destination },
    encoding: "utf8", windowsHide: true, timeout: 180_000,
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`Perl extraction failed: ${result.stderr}`);
}

async function installPortablePerl({ root, env = process.env, probe = isNativePerl,
  download = downloadArchive, extract = extractPerl, cacheRoot } = {}) {
  const cache = cacheRoot || path.join(root, "target/native-tools");
  const destination = path.join(cache, `strawberry-perl-${perlVersion}`);
  const executable = path.join(destination, "perl/bin/perl.exe");
  if (probe(executable, env)) return executable;
  if (fs.existsSync(destination)) {
    throw new Error(`Cached native Windows Perl is unusable: ${executable}. Remove this cache and retry.`);
  }
  fs.mkdirSync(cache, { recursive: true });
  const staging = fs.mkdtempSync(path.join(cache, "perl-download-"));
  try {
    console.log(`[native-build] preparing Strawberry Perl ${perlVersion} in ${destination} (one-time 290 MB download)`);
    const archive = path.join(staging, "perl.zip");
    await download(perlUrl, archive);
    const hash = crypto.createHash("sha256");
    for await (const chunk of fs.createReadStream(archive)) hash.update(chunk);
    if (hash.digest("hex") !== perlSha256) throw new Error("Perl archive SHA-256 mismatch; refusing to execute it");
    const unpacked = path.join(staging, "unpacked");
    await extract(archive, unpacked);
    if (!probe(path.join(unpacked, "perl/bin/perl.exe"), env)) {
      throw new Error("Downloaded native Windows Perl failed validation");
    }
    try { fs.renameSync(unpacked, destination); } catch (error) {
      // Another build may have completed the same immutable cache concurrently.
      if (!probe(executable, env)) throw error;
    }
    return executable;
  } finally {
    // staging is owned by this invocation and always stays inside the repo cache.
    fs.rmSync(staging, { recursive: true, force: true });
  }
}

function nativeToolsCacheRoot(root, env = process.env) {
  const localAppData = env.LOCALAPPDATA;
  return localAppData
    ? path.join(localAppData, "DeepAgent-Studio", "native-tools")
    : path.join(root, "target/native-tools");
}

async function prepareNativeBuildEnv({ root, env = process.env, platform = process.platform,
  arch = process.arch, probe = isNativePerl, install = installPortablePerl } = {}) {
  const target = env.TAURI_ENV_TARGET_TRIPLE;
  if (platform !== "win32" || (target && !target.endsWith("-windows-msvc"))) return env;
  const targetKey = (target || `${arch === "arm64" ? "aarch64" : "x86_64"}-pc-windows-msvc`)
    .toUpperCase().replaceAll("-", "_");
  const noVendor = env[`${targetKey}_OPENSSL_NO_VENDOR`] ?? env.OPENSSL_NO_VENDOR;
  if (noVendor !== undefined && noVendor !== "0") return env;
  const explicit = env.OPENSSL_SRC_PERL || env.PERL;
  if (explicit) {
    if (!probe(explicit, env)) throw new Error(`Expected native Windows Perl (not Git/Cygwin Perl): ${explicit}`);
    return { ...env, OPENSSL_SRC_PERL: explicit };
  }
  if (probe("perl", env)) return { ...env, OPENSSL_SRC_PERL: "perl" };
  if (arch !== "x64") throw new Error("Install native Windows Perl and set OPENSSL_SRC_PERL");
  const executable = await install({
    root,
    env,
    probe,
    cacheRoot: nativeToolsCacheRoot(root, env),
  });
  if (!probe(executable, env)) throw new Error(`Expected native Windows Perl: ${executable}`);
  return { ...env, OPENSSL_SRC_PERL: executable };
}

module.exports = {
  prepareNativeBuildEnv,
  installPortablePerl,
  isNativePerl,
  nativeToolsCacheRoot,
};
