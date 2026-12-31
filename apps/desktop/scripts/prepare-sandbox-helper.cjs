#!/usr/bin/env node
"use strict";

// Build the Windows MXC helper before Tauri starts its Cargo build. The helper
// is a normal bundled resource, so a clean release cannot accidentally package
// a stale executable left by an earlier build.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const os = require("node:os");
const readline = require("node:readline");
const { spawn, spawnSync } = require("node:child_process");
const { prepareNativeBuildEnv } = require("./native-build-env.cjs");
const { isFresh, writeCache } = require("./native-build-cache.cjs");

const repoRoot = path.resolve(__dirname, "..", "..", "..");

function rustHost(env) {
  const result = spawnSync(env.RUSTC || "rustc", ["-vV"], {
    env,
    encoding: "utf8",
    windowsHide: true,
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`Cannot query Rust host: ${result.stderr}`);
  return /^host:\s*(\S+)/m.exec(result.stdout)?.[1];
}

function buildPlan(mode, env, host) {
  if (!["dev", "build"].includes(mode)) throw new Error("Expected sandbox helper mode: dev or build");
  const target = env.TAURI_ENV_TARGET_TRIPLE || host;
  if (!/^[a-zA-Z0-9_]+(?:-[a-zA-Z0-9_]+){2,}$/.test(target || "")) {
    throw new Error("Cannot determine a valid Rust target triple for the sandbox helper");
  }
  const release = mode === "build" && env.TAURI_ENV_DEBUG !== "true";
  const args = [
    "build", "-p", "deepagent-sandbox-runner", "--bin", "deepagent-command-runner",
    "--locked", "--target", target, "--message-format=json-render-diagnostics",
  ];
  if (release) args.push("--release");
  return { target, release, args };
}

function runCargo(args, { cwd, env }) {
  return new Promise((resolve, reject) => {
    const child = spawn(env.CARGO || "cargo", args, {
      cwd,
      env,
      windowsHide: true,
      stdio: ["ignore", "pipe", "inherit"],
    });
    let executable;
    const lines = readline.createInterface({ input: child.stdout });
    lines.on("line", (line) => {
      let message;
      try { message = JSON.parse(line); } catch {
        process.stdout.write(line + "\n");
        return;
      }
      if (message.reason === "compiler-artifact" &&
          message.target?.name === "deepagent-command-runner" &&
          message.target.kind?.includes("bin") &&
          message.executable) {
        executable = message.executable;
      }
    });
    child.on("error", reject);
    child.on("close", (code, signal) => {
      if (code !== 0) reject(new Error(`sandbox helper build failed (${signal || code})`));
      else if (!executable) reject(new Error("Cargo did not report a sandbox helper executable"));
      else resolve(executable);
    });
  });
}

function sha256(file) {
  return crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");
}

function copyIfChanged(source, destination) {
  const copied = !fs.existsSync(destination) || sha256(source) !== sha256(destination);
  if (!copied) return false;
  fs.mkdirSync(path.dirname(destination), { recursive: true });
  const temporary = `${destination}.${process.pid}.tmp`;
  try {
    fs.copyFileSync(source, temporary);
    fs.renameSync(temporary, destination);
  } finally {
    if (fs.existsSync(temporary)) fs.unlinkSync(temporary);
  }
  return true;
}

function signWindowsHelper(file, env = process.env) {
  const certificate = env.WINDOWS_CERTIFICATE;
  if (!certificate) throw new Error("WINDOWS_CERTIFICATE is required to sign the Windows sandbox helper");
  const password = env.WINDOWS_CERTIFICATE_PASSWORD || "";
  // Windows SDK 10.0.26100's SignTool rejects the HTTPS form of DigiCert's
  // RFC 3161 endpoint with "Invalid Timestamp URL" before it makes a request.
  // Keep the documented HTTP endpoint as the default. The timestamp response
  // is signed, and callers with a compatible SDK can override it explicitly.
  const timestampUrl = env.WINDOWS_TIMESTAMP_URL || "http://timestamp.digicert.com";
  let parsedTimestamp;
  try { parsedTimestamp = new URL(timestampUrl); } catch { throw new Error("WINDOWS_TIMESTAMP_URL must be an absolute http(s) URL"); }
  if (!(["http:", "https:"].includes(parsedTimestamp.protocol))) {
    throw new Error("WINDOWS_TIMESTAMP_URL must use http or https");
  }
  const pfx = path.join(os.tmpdir(), `deepagent-sandbox-${process.pid}.pfx`);
  try {
    fs.writeFileSync(pfx, Buffer.from(certificate, "base64"));
    const lookup = spawnSync("powershell.exe", [
      "-NoProfile", "-NonInteractive", "-Command",
      "$candidate = Get-ChildItem 'C:/Program Files (x86)/Windows Kits/10/bin' -Recurse -Filter signtool.exe | Where-Object { $_.DirectoryName -match '[\\\\/]x64$' } | Sort-Object FullName -Descending | Select-Object -First 1; if (-not $candidate) { exit 1 }; $candidate.FullName",
    ], { encoding: "utf8", windowsHide: true });
    if (lookup.status !== 0) {
      throw new Error("signtool.exe was not found");
    }
    const signtool = lookup.stdout.trim();
    const signed = spawnSync(signtool, [
      "sign", "/fd", "SHA256", "/td", "SHA256", "/tr", timestampUrl,
      "/f", pfx, "/p", password, file,
    ], { stdio: "inherit", windowsHide: true });
    if (signed.error) throw signed.error;
    if (signed.status !== 0) throw new Error(`signtool.exe failed with exit code ${signed.status}`);
  } finally {
    if (fs.existsSync(pfx)) fs.unlinkSync(pfx);
  }
}

// One signing key per package. Only the public half leaves this process, via
// the compiler environment, never via the installed, replaceable manifest.
function signedMessage(digest) {
  return Buffer.from("native-sandbox-v1:deepagent-command-runner:" + digest);
}

function writeRuntimeManifest(source, destination, helperDigest, { signatureRequired }) {
  const manifest = JSON.parse(fs.readFileSync(source, "utf8"));
  const windowsHelper = manifest.helpers?.windows?.find(
    (helper) => helper.id === "deepagent-command-runner",
  );
  if (!windowsHelper) throw new Error("Missing Windows sandbox helper declaration");
  windowsHelper.bundled = true;
  windowsHelper.sha256 = helperDigest;
  let publicKey;
  if (signatureRequired) {
    const pair = crypto.generateKeyPairSync("ed25519");
    windowsHelper.signature = crypto.sign(null, signedMessage(helperDigest), pair.privateKey).toString("base64");
    publicKey = pair.publicKey.export({ format: "jwk" }).x;
  }
  manifest.verification.signatureRequired = signatureRequired;
  fs.mkdirSync(path.dirname(destination), { recursive: true });
  fs.writeFileSync(destination, `${JSON.stringify(manifest, null, 2)}\n`);
  return publicKey;
}

function verifyPreparedHelper(root, publicKey) {
  const dir = path.join(root, "apps/desktop/src-tauri/resources/sandbox");
  const manifest = JSON.parse(fs.readFileSync(path.join(dir, "manifest.json"), "utf8"));
  const helper = manifest.helpers.windows.find(item => item.id === "deepagent-command-runner");
  const digest = sha256(path.join(dir, "deepagent-command-runner.exe"));
  const key = crypto.createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: publicKey }, format: "jwk" });
  if (!manifest.verification.signatureRequired || !manifest.verification.digestRequired ||
      manifest.protocol !== "native-sandbox-v1" || helper?.sha256 !== digest ||
      !crypto.verify(null, signedMessage(digest), key, Buffer.from(helper.signature, "base64"))) {
    throw new Error("Packaged Windows sandbox helper verification failed");
  }
}

async function prepareSandboxHelper({
  mode = "dev",
  root = repoRoot,
  env = process.env,
  host,
  build = runCargo,
  prepareEnv = prepareNativeBuildEnv,
} = {}) {
  host ||= rustHost(env);
  const plan = buildPlan(mode, env, host);
  const resourceRoot = path.join(root, "apps/desktop/src-tauri/resources/sandbox");
  const destination = path.join(resourceRoot, "deepagent-command-runner.exe");
  const template = path.join(__dirname, "sandbox-manifest.template.json");
  const manifest = path.join(resourceRoot, "manifest.json");
  if (!plan.target.includes("-windows-")) {
    // The same resource tree can be reused for consecutive cross-target builds.
    if (fs.existsSync(destination)) fs.unlinkSync(destination);
    copyIfChanged(template, manifest);
    return { ...plan, skipped: true, reason: "non-Windows target" };
  }

  env = await prepareEnv({ root, env: { ...env, TAURI_ENV_TARGET_TRIPLE: plan.target } });
  const cacheFile = path.join(root, "target", ".deepagent-sandbox-cache.json");
  const inputs = [path.join(root, "Cargo.toml"), path.join(root, "Cargo.lock"), path.join(root, "crates/deepagent-sandbox-runner"), template];
  const key = `${plan.target}:${plan.release ? "release" : "debug"}`;
  const profile = plan.release ? "release" : "debug";
  const targetResource = path.join(root, "target", profile, "resources/sandbox/deepagent-command-runner.exe");
  const runtimeManifest = path.join(root, "target", profile, "resources/sandbox/manifest.json");
  const required = [manifest, targetResource, runtimeManifest];
  if (!plan.release && isFresh({ cacheFile, key, inputs, artifact: destination, required })) {
    console.log(`[prepare-sandbox-helper] cached: ${destination}`);
    return { ...plan, skipped: false, executable: destination, destination, cached: true };
  }
  console.log(`[prepare-sandbox-helper] building ${plan.target} (${plan.release ? "release" : "debug"})`);
  const executable = await build([
    ...plan.args, "--manifest-path", path.join(root, "Cargo.toml"),
  ], { cwd: root, env });
  const stat = fs.statSync(executable);
  if (!stat.isFile() || stat.size === 0) throw new Error("sandbox helper executable is missing or empty");

  const copied = copyIfChanged(executable, destination);
  if (env.WINDOWS_CERTIFICATE) signWindowsHelper(destination, env);
  const targetCopied = copyIfChanged(destination, targetResource);
  const publicKey = writeRuntimeManifest(template, manifest, sha256(destination), {
    signatureRequired: plan.release,
  });
  copyIfChanged(manifest, runtimeManifest);
  writeCache({ cacheFile, key, inputs, artifact: destination });
  console.log(`[prepare-sandbox-helper] ${copied || targetCopied ? "prepared" : "unchanged"}: ${destination}`);
  return {
    ...plan,
    skipped: false,
    executable,
    destination,
    targetResource,
    runtimeManifest,
    publicKey,
    copied: copied || targetCopied,
  };
}

module.exports = { buildPlan, prepareSandboxHelper, verifyPreparedHelper, runCargo };

if (require.main === module) {
  const mode = process.argv[2] || "dev";
  const run = async () => {
    const target = process.env.TAURI_ENV_TARGET_TRIPLE || rustHost(process.env);
    if (mode === "build" && buildPlan(mode, process.env, target).target.includes("-windows-")) {
      if (!process.env.DEEPAGENT_SANDBOX_PUBLIC_KEY) throw new Error("Run pnpm tauri build to prepare the signed Windows helper");
      return verifyPreparedHelper(repoRoot, process.env.DEEPAGENT_SANDBOX_PUBLIC_KEY);
    }
    await prepareSandboxHelper({ mode, host: target });
  };
  run().catch((error) => {
    console.error(`[prepare-sandbox-helper] ${error.message}`);
    process.exitCode = 1;
  });
}
