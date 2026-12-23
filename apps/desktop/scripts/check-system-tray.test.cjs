const test = require("node:test");
const assert = require("node:assert/strict");
const { loadTypeScript } = require("./audit-workflow-contract.cjs");

test("native automation selects the workbench when the tray webview loads first", () => {
  const { desktopMainPage } = require("./desktop-main-page.cjs");
  for (const origin of ["http://localhost:1420", "http://tauri.localhost", "https://tauri.localhost"]) {
    const pages = ["tray.html", "splash.html", "pet.html", "?session=example", ""]
      .map(path => ({ url: () => origin + "/" + path }));
    assert.equal(desktopMainPage({ contexts: () => [{ pages: () => pages }] }), pages.at(-1));
  }
});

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

test("the tray projection preserves the whole history in activity order without mutating the sidebar", () => {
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

test("tray popup keeps the main menu anchored and scrolls long histories within the work area", () => {
  const { popupLayout } = loadTypeScript("../src/tray/layout.ts");
  for (const x of [18, 800, 1570]) {
    for (const y of [0, 450, 950]) {
      const area = { x, y, width: 1600, height: 900 };
      const compact = popupLayout(area, 36, false);
      const more = popupLayout(area, 36, true);
      assert.equal(compact.left + compact.main.x, more.left + more.main.x);
      assert.equal(compact.top + compact.main.y, more.top + more.main.y);
      assert.equal(more.history.height, 440);
      assert.ok(more.left >= 0 && more.left + more.width <= area.width);
      assert.ok(more.top >= 0 && more.top + more.height <= area.height);
      assert.ok(compact.width < more.width);
      assert.equal(more.history.x < more.main.x, x > area.width / 2);
    }
  }
});

test("empty menus stay compact and a short history does not reserve an empty panel", () => {
  const { popupLayout } = loadTypeScript("../src/tray/layout.ts");
  const area = { x: 610, y: 490, width: 640, height: 480 };
  const empty = popupLayout(area, 0, true);
  assert.equal(empty.history, null);
  assert.ok(empty.width < 260 && empty.height < 180);
  const one = popupLayout(area, 1, true);
  assert.ok(one.history.height < 70);
  assert.ok(one.width <= area.width);
  assert.ok(one.history.y < one.main.y + one.main.height);
});

test("a centred icon on a narrow display leaves space for both menus", () => {
  const { popupLayout } = loadTypeScript("../src/tray/layout.ts");
  for (const x of [319, 320, 321]) {
    const area = { x, y: 500, width: 640, height: 420 };
    const { main, history, width, height } = popupLayout(area, 100, true);
    assert.ok(history.width >= 230 && history.height <= area.height);
    assert.ok(width <= area.width && height <= area.height);
    assert.ok(main.x + main.width < history.x || history.x + history.width < main.x);
  }
});

test("the standalone tray stylesheet provides the corner tokens used by generated radii", async () => {
  const { readFileSync } = require("node:fs");
  const { join } = require("node:path");
  const { default: continuousCorners } = await import("./continuous-corners.postcss.mjs");
  const css = readFileSync(join(__dirname, "../src/tray/tray.css"), "utf8");
  const result = await require("postcss")([continuousCorners()]).process(css, { from: undefined });
  assert.match(result.css, /--continuous-corner-scale:\s*1\s*[;}]/);
  assert.match(result.css, /border-radius:[^;]*var\(--continuous-corner-scale\)/);
});
