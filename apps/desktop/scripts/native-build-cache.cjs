#!/usr/bin/env node
"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");

const CACHE_VERSION = 1;

function walkFiles(root, files = []) {
  if (!fs.existsSync(root)) return files;
  const stat = fs.statSync(root);
  if (stat.isFile()) {
    files.push(root);
    return files;
  }
  for (const entry of fs.readdirSync(root, { withFileTypes: true })) {
    if (entry.name === "target" || entry.name === "node_modules" || entry.name === ".git") continue;
    walkFiles(path.join(root, entry.name), files);
  }
  return files;
}

function signature(paths) {
  const entries = [];
  for (const input of paths) {
    for (const file of walkFiles(input)) {
      const stat = fs.statSync(file);
      entries.push(`${path.resolve(file)}\0${stat.size}\0${stat.mtimeMs}`);
    }
  }
  entries.sort();
  return crypto.createHash("sha256").update(entries.join("\n")).digest("hex");
}

function readCache(file) {
  try {
    const value = JSON.parse(fs.readFileSync(file, "utf8"));
    return value?.version === CACHE_VERSION ? value : undefined;
  } catch {
    return undefined;
  }
}

function fileDigest(file) {
  return crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");
}

function isFresh({ cacheFile, key, inputs, artifact, required = [] }) {
  if (process.env.DEEPAGENT_FORCE_NATIVE_REBUILD === "1") return false;
  if (!fs.existsSync(artifact) || required.some((file) => !fs.existsSync(file))) return false;
  const cache = readCache(cacheFile);
  return cache?.key === key && cache?.signature === signature(inputs) &&
    cache?.artifactSha256 === fileDigest(artifact);
}

function writeCache({ cacheFile, key, inputs, artifact }) {
  fs.mkdirSync(path.dirname(cacheFile), { recursive: true });
  const value = {
    version: CACHE_VERSION,
    key,
    signature: signature(inputs),
    artifact: path.resolve(artifact),
    artifactSha256: fileDigest(artifact),
  };
  const temporary = `${cacheFile}.${process.pid}.tmp`;
  fs.writeFileSync(temporary, `${JSON.stringify(value)}\n`);
  fs.renameSync(temporary, cacheFile);
}

module.exports = { isFresh, signature, writeCache };
