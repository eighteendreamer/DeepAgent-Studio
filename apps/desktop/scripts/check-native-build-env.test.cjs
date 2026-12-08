const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const { prepareNativeBuildEnv, installPortablePerl, nativeToolsCacheRoot } = require("./native-build-env.cjs");

const host = "x86_64-pc-windows-msvc";
const options = { platform: "win32", arch: "x64", root: path.resolve(__dirname, "../../..") };

test("a normal Windows build provisions native Perl without changing PATH or the caller environment", async () => {
  const env = { Path: "Git/usr/bin" };
  let installs = 0;
  const result = await prepareNativeBuildEnv({ ...options, env,
    probe: (file) => file === "cached/perl.exe",
    install: async () => { installs++; return "cached/perl.exe"; },
  });
  assert.equal(result.OPENSSL_SRC_PERL, "cached/perl.exe");
  assert.equal(result.Path, env.Path);
  assert.deepEqual(env, { Path: "Git/usr/bin" });
  assert.equal(installs, 1);
});

test("native PATH Perl is reused; explicit Perl is respected and an invalid explicit value fails early", async () => {
  const install = async () => assert.fail("unexpected download");
  for (const env of [{}, { PERL: "custom/perl.exe" }, { OPENSSL_SRC_PERL: "explicit/perl.exe", PERL: "other" }]) {
    const expected = env.OPENSSL_SRC_PERL || env.PERL || "perl";
    const result = await prepareNativeBuildEnv({ ...options, env, install,
      probe: (file) => file === expected });
    assert.equal(result.OPENSSL_SRC_PERL, expected);
  }
  await assert.rejects(prepareNativeBuildEnv({ ...options, env: { PERL: "broken" }, install,
    probe: () => false }), /native Windows Perl.*broken/);
});

test("other platforms, non-MSVC targets and explicit non-vendored OpenSSL need no preparation", async () => {
  const unavailable = () => assert.fail("unexpected Perl lookup or download");
  for (const override of [
    { platform: "linux" }, { platform: "darwin" },
    { env: { TAURI_ENV_TARGET_TRIPLE: "aarch64-apple-darwin" } },
    { env: { TAURI_ENV_TARGET_TRIPLE: "x86_64-pc-windows-gnu" } },
    { env: { OPENSSL_NO_VENDOR: "1" } },
    { env: { TAURI_ENV_TARGET_TRIPLE: host, X86_64_PC_WINDOWS_MSVC_OPENSSL_NO_VENDOR: "1" } },
  ]) {
    const env = override.env || {};
    assert.equal(await prepareNativeBuildEnv({ ...options, env, ...override,
      probe: unavailable, install: unavailable }), env);
  }
});

test("a failed provision never hands Cargo an unusable executable", async () => {
  await assert.rejects(prepareNativeBuildEnv({ ...options, env: {}, probe: () => false,
    install: async () => "invalid-cache/perl.exe" }), /native Windows Perl/);
  await assert.rejects(prepareNativeBuildEnv({ ...options, env: {}, probe: () => false,
    install: async () => { throw new Error("download failed"); } }), /download failed/);
});

test("the managed dependency cache survives repository build-directory cleanup", () => {
  const root = "D:/repo";
  assert.equal(
    nativeToolsCacheRoot(root, { LOCALAPPDATA: "C:/Users/test/AppData/Local" }),
    path.join("C:/Users/test/AppData/Local", "DeepAgent-Studio", "native-tools"),
  );
  assert.equal(
    nativeToolsCacheRoot(root, {}),
    path.join(root, "target/native-tools"),
  );
});

test("a valid cache is reused offline without downloading or extracting", async (t) => {
  fs.mkdirSync(path.join(options.root, "target"), { recursive: true });
  const root = fs.mkdtempSync(path.join(options.root, "target/native-env-test-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const file = await installPortablePerl({ root, probe: () => true,
    download: async () => assert.fail("unexpected download"),
    extract: () => assert.fail("unexpected extraction"),
  });
  assert.ok(file.endsWith(path.join("perl", "bin", "perl.exe")));
  assert.deepEqual(fs.readdirSync(root), []);
});

test("a corrupt archive is rejected before extraction and its staging directory is removed", async (t) => {
  fs.mkdirSync(path.join(options.root, "target"), { recursive: true });
  const root = fs.mkdtempSync(path.join(options.root, "target/native-env-test-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  await assert.rejects(installPortablePerl({ root, probe: () => false,
    download: async (_url, file) => fs.writeFileSync(file, "invalid archive"),
    extract: () => assert.fail("unverified archive must not be extracted"),
  }), /SHA-256/);
  assert.deepEqual(fs.readdirSync(path.join(root, "target/native-tools")), []);
});

test("download failures clean their partial files and remain retryable", async (t) => {
  fs.mkdirSync(path.join(options.root, "target"), { recursive: true });
  const root = fs.mkdtempSync(path.join(options.root, "target/native-env-test-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  let calls = 0;
  for (let i = 0; i < 2; i++) {
    await assert.rejects(installPortablePerl({ root, probe: () => false,
      download: async (_url, file) => { calls++; fs.writeFileSync(file, "partial"); throw new Error("network interrupted"); },
    }), /network interrupted/);
    assert.deepEqual(fs.readdirSync(path.join(root, "target/native-tools")), []);
  }
  assert.equal(calls, 2);
});
