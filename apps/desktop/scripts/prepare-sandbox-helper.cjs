#!/usr/bin/env node
"use strict";

// Build the Windows MXC helper before Tauri starts its Cargo build. The helper
// is a normal bundled resource, so a clean release cannot accidentally package
// a stale executable left by an earlier build.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const readline = require("node:readline");
const { spawn, spawnSync } = require("node:child_process");
const { prepareNativeBuildEnv } = require("./native-build-env.cjs");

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

function writeRuntimeManifest(source, destination, helperDigest) {
  const manifest = JSON.parse(fs.readFileSync(source, "utf8"));
  const windowsHelper = manifest.helpers?.windows?.find(
    (helper) => helper.id === "deepagent-command-runner",
  );
  if (windowsHelper) {
    windowsHelper.bundled = true;
    windowsHelper.sha256 = helperDigest;
  }
  fs.mkdirSync(path.dirname(destination), { recursive: true });
  fs.writeFileSync(destination, `${JSON.stringify(manifest, null, 2)}\n`);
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
  if (!plan.target.includes("-windows-")) {
    return { ...plan, skipped: true, reason: "non-Windows target" };
  }

  env = await prepareEnv({ root, env: { ...env, TAURI_ENV_TARGET_TRIPLE: plan.target } });
  console.log(`[prepare-sandbox-helper] building ${plan.target} (${plan.release ? "release" : "debug"})`);
  const executable = await build([
    ...plan.args, "--manifest-path", path.join(root, "Cargo.toml"),
  ], { cwd: root, env });
  const stat = fs.statSync(executable);
  if (!stat.isFile() || stat.size === 0) throw new Error("sandbox helper executable is missing or empty");

  const profile = plan.release ? "release" : "debug";
  const resourceRoot = path.join(root, "apps/desktop/src-tauri/resources/sandbox");
  const destination = path.join(resourceRoot, "deepagent-command-runner.exe");
  const targetResource = path.join(root, "target", profile, "resources/sandbox/deepagent-command-runner.exe");
  const copied = copyIfChanged(executable, destination);
  const targetCopied = copyIfChanged(executable, targetResource);
  const manifest = path.join(resourceRoot, "manifest.json");
  const runtimeManifest = path.join(root, "target", profile, "resources/sandbox/manifest.json");
  writeRuntimeManifest(manifest, runtimeManifest, sha256(executable));
  console.log(`[prepare-sandbox-helper] ${copied || targetCopied ? "prepared" : "unchanged"}: ${destination}`);
  return {
    ...plan,
    skipped: false,
    executable,
    destination,
    targetResource,
    runtimeManifest,
    copied: copied || targetCopied,
  };
}

module.exports = { buildPlan, prepareSandboxHelper, runCargo };

if (require.main === module) {
  prepareSandboxHelper({ mode: process.argv[2] || "dev" }).catch((error) => {
    console.error(`[prepare-sandbox-helper] ${error.message}`);
    process.exitCode = 1;
  });
}
