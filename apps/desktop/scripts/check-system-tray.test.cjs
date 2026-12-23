const test = require("node:test");
const assert = require("node:assert/strict");
const { loadTypeScript } = require("./audit-workflow-contract.cjs");

function fixture(label = "main", update = null) {
  const calls = [], cleanups = [], refs = [];
  let handler, index = 0;
  const tray = loadTypeScript("../src/useSystemTray.ts", {
    react: {
      useEffect: fn => cleanups.push(fn()),
      useLayoutEffect: fn => fn(),
      useRef: initial => refs[index++] ??= { current: initial },
    },
    "react-i18next": { useTranslation: () => ({ t: key => key }) },
    "@tauri-apps/api/core": {
      isTauri: () => true,
      invoke: async (cmd, args) => { calls.push([cmd, args]); return true; },
    },
    "@tauri-apps/api/webview": {
      getCurrentWebview: () => ({
        label,
        listen: async (_, fn) => { handler = fn; return () => {}; },
      }),
    },
    "./update": {
      hasDownloadedUpdate: () => update !== null,
      installDownloadedUpdate: async () => { calls.push(["install"]); return update; },
    },
  });
  return {
    calls, tray, send: payload => handler?.({ payload }),
    render: (onboarding, rows) => {
      index = 0;
      tray.useSystemTray(onboarding, rows, action => calls.push(["navigate", action]));
    },
    dispose: () => cleanups.forEach(fn => fn?.()),
  };
}

const sessions = [
  { id: "pinned", title: "Old", project: "Demo", updated_at: 1, pinned: true },
  { id: "latest", title: "  ", project: null, updated_at: 9 },
  { id: "second", title: "Same", updated_at: 8 },
  { id: "third", title: "Same", updated_at: 7 },
];

test("the native projection preserves the whole history in activity order without mutating the sidebar", () => {
  const { tray } = fixture();
  const rows = tray.trayRows(sessions, false, "Untitled", "Chat");
  assert.deepEqual(rows.map(row => row.id), ["latest", "second", "third", "pinned"]);
  assert.deepEqual(rows[0], { id: "latest", title: "Untitled", project: "Chat" });
  assert.equal(sessions[0].id, "pinned");
});

test("only the main window routes visible sessions, and logout removes all titles", () => {
  const other = fixture("session-1");
  other.render(false, sessions);
  other.send("new");
  assert.deepEqual(other.calls, []);
  const main = fixture();
  main.render(false, sessions);
  main.send({ session: "gone" });
  main.send({ session: "third" });
  main.send("new");
  main.send("feedback");
  assert.deepEqual(main.calls.slice(1), [
    ["navigate", { session: "third" }], ["navigate", "new"], ["navigate", "feedback"],
  ]);
  main.render(false, sessions.map(row => ({ ...row, pinned: false })));
  assert.equal(main.calls.length, 4);
  main.render(true, sessions);
  main.send({ session: "third" });
  assert.deepEqual(main.calls.at(-1)[1].rows, []);
  main.dispose();
  main.send("new");
  assert.equal(main.calls.length, 5);
});

test("only explicit exit installs a staged update and completes shutdown even on installation failure", async () => {
  for (const update of [null, true, false]) {
    const f = fixture("main", update);
    f.render(false, sessions);
    assert.equal(f.calls.length, 1);
    f.send("exit");
    await new Promise(setImmediate);
    assert.deepEqual(f.calls.slice(1), [
      ...(update === null ? [] : [["install"]]),
      ["tray_finish_exit", { updateFailed: update === false }],
    ]);
  }
});
