const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const ts = require("typescript");

// Execute the production hook with controllable backend reads, including
// responses arriving after selection changes, dismissal and retries.
function fixture() {
  const cells = [], effects = [], requests = [];
  let cursor = 0;
  const react = {
    useState(initial) {
      const cell = cells[cursor++] ??= { value: initial };
      return [cell.value, value => { cell.value = typeof value === "function" ? value(cell.value) : value; }];
    },
    useEffect(effect, deps) {
      const cell = cells[cursor++] ??= {};
      if (!cell.deps || deps.some((value, i) => value !== cell.deps[i])) effects.push({ cell, effect, deps });
    },
  };
  const module = { exports: {} };
  const source = fs.readFileSync(path.join(__dirname, "../src/components/skills/useSkillActivation.ts"), "utf8");
  vm.runInNewContext(ts.transpileModule(source, { compilerOptions: {
    target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS,
  } }).outputText, { module, exports: module.exports, Error,
    require(name) {
      if (name === "react") return react;
      if (name === "../../api") return { activateSkill(id) {
        return new Promise((resolve, reject) => requests.push({ id, resolve, reject }));
      } };
      throw Error(name);
    },
  });
  return { requests, render(id) {
    cursor = 0;
    const result = module.exports.useSkillActivation(id);
    for (const { cell, effect, deps } of effects.splice(0)) {
      cell.cleanup?.(); cell.deps = deps; cell.cleanup = effect();
    }
    return result;
  } };
}

test("selecting another skill hides the previous body before its request starts", async () => {
  const f = fixture(); f.render("alpha");
  f.requests[0].resolve({ id: "alpha", body: "Alpha instructions" }); await Promise.resolve();
  assert.equal(f.render("alpha").state.body, "Alpha instructions");
  assert.equal(f.render("beta").state.status, "loading");
  assert.deepEqual(f.requests.map(r => r.id), ["alpha", "beta"]);
});

test("an older success or error cannot replace the active skill", async () => {
  for (const rejectOld of [false, true]) {
    const f = fixture(); f.render("alpha"); f.render("beta");
    f.requests[1].resolve({ id: "beta", body: "Beta instructions" }); await Promise.resolve();
    if (rejectOld) f.requests[0].reject(Error("Old read failed"));
    else f.requests[0].resolve({ id: "alpha", body: "Stale instructions" });
    await Promise.resolve();
    assert.equal(f.render("beta").state.body, "Beta instructions");
  }
});

test("closing and reopening the same skill invalidates its pending read", async () => {
  const f = fixture(); f.render("alpha"); f.render(null); f.render("alpha");
  f.requests[0].resolve({ id: "alpha", body: "Stale after close" }); await Promise.resolve();
  assert.equal(f.render("alpha").state.status, "loading");
  f.requests[1].resolve({ id: "alpha", body: "Fresh after reopen" }); await Promise.resolve();
  assert.equal(f.render("alpha").state.body, "Fresh after reopen");
});

test("failed reads preserve their error and retry transitions through loading", async () => {
  const f = fixture(); f.render("alpha");
  f.requests[0].reject(Error("Permission denied")); await Promise.resolve();
  const failed = f.render("alpha");
  assert.equal(failed.state.status, "error"); assert.equal(failed.state.error, "Permission denied");
  failed.retry(); assert.equal(f.render("alpha").state.status, "loading");
  f.requests[1].resolve({ id: "alpha", body: "Recovered" }); await Promise.resolve();
  assert.equal(f.render("alpha").state.body, "Recovered");
});

test("reopening a loaded skill starts fresh instead of flashing the cached body", async () => {
  const f = fixture(); f.render("alpha");
  f.requests[0].resolve({ id: "alpha", body: "Before dismissal" }); await Promise.resolve();
  assert.equal(f.render("alpha").state.status, "ready");
  f.render(null);
  assert.equal(f.render("alpha").state.status, "loading");
});

test("an empty backend result produces the empty state without an unhandled rejection", async () => {
  const f = fixture(); f.render("missing"); f.requests[0].resolve(null); await Promise.resolve();
  const state = f.render("missing").state;
  assert.equal(state.status, "ready"); assert.equal(state.body, "");
});
