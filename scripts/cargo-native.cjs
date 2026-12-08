"use strict";

const path = require("node:path");
const { spawn } = require("node:child_process");
const { prepareNativeBuildEnv } = require("../apps/desktop/scripts/native-build-env.cjs");

const repoRoot = path.resolve(__dirname, "..");

async function main() {
  const env = await prepareNativeBuildEnv({
    root: repoRoot,
    env: { ...process.env },
  });
  const cargo = env.CARGO || "cargo";
  const child = spawn(cargo, process.argv.slice(2), {
    cwd: repoRoot,
    env,
    stdio: "inherit",
    windowsHide: false,
  });
  child.on("error", (error) => {
    console.error(`[cargo-native] failed to start Cargo: ${error.message}`);
    process.exitCode = 1;
  });
  child.on("exit", (code, signal) => {
    if (signal) {
      console.error(`[cargo-native] Cargo exited with signal ${signal}`);
      process.exitCode = 1;
    } else {
      process.exitCode = code ?? 1;
    }
  });
}

main().catch((error) => {
  console.error(`[cargo-native] ${error.message}`);
  process.exitCode = 1;
});
