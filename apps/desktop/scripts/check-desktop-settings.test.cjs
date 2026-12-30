const test = require("node:test");
const assert = require("node:assert/strict");
const { loadTypeScript } = require("./audit-workflow-contract.cjs");

function storage() {
  const values = new Map();
  const previous = global.window;
  const events = [];
  global.window = {
    localStorage: { getItem: key => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) },
    dispatchEvent: event => events.push(event.type),
  };
  return { values, events, restore: () => { global.window = previous; } };
}

test("appearance follows system motion, persists overrides and updates other windows", () => {
  const fixture = storage();
  const previousDocument = global.document;
  const media = Object.assign(new EventTarget(), { matches: true });
  const dataset = {};
  global.document = { documentElement: { dataset } };
  global.window = Object.assign(new EventTarget(), { localStorage: global.window.localStorage, matchMedia: () => media });
  try {
    const modulePath = "../src/components/settings/interactionPreferences.ts";
    const api = loadTypeScript(modulePath);
    api.initializeInteractionPreferences();
    const systemDefaults = {
      motionPreference: "system", reduceMotion: "true", pointerCursor: "false", streamerMode: "false", diffMarker: "color",
    };
    assert.deepEqual(dataset, systemDefaults);
    let changes = 0;
    const unsubscribe = api.subscribeInteractionPreferences(() => { changes++; });
    media.matches = false;
    media.dispatchEvent(new Event("change"));
    assert.equal(dataset.reduceMotion, "false");
    api.setInteractionPreferences({ reduceMotion: "on", pointerCursor: true });
    assert.equal(dataset.reduceMotion, "true");
    assert.equal(dataset.pointerCursor, "true");
    const reloaded = loadTypeScript(modulePath);
    assert.deepEqual(reloaded.getInteractionPreferences(), {
      reduceMotion: "on", pointerCursor: true, streamerMode: false, spellCheck: true, diffMarker: "color",
    });
    const storageKey = [...fixture.values.keys()][0];
    fixture.values.set(storageKey, JSON.stringify({ reduceMotion: "off", pointerCursor: true }));
    global.window.dispatchEvent(Object.assign(new Event("storage"), { key: storageKey }));
    media.matches = true;
    media.dispatchEvent(new Event("change"));
    assert.equal(api.shouldReduceMotion(), false);
    assert.equal(changes, 3);
    unsubscribe();
    fixture.values.clear();
    global.window.dispatchEvent(Object.assign(new Event("storage"), { key: null }));
    assert.equal(changes, 3);
    assert.deepEqual(dataset, systemDefaults);
  } finally {
    fixture.restore();
    if (previousDocument === undefined) delete global.document;
    else global.document = previousDocument;
  }
});

test("Git preferences persist typed values and notify only after a successful write", async () => {
  const fixture = storage();
  const git = loadTypeScript("../src/components/git/gitSettings.ts", { "../../i18n": require("./test-i18n.cjs"), "../../api": { gitPreferences: async () => null, gitPreferencesSave: async value => value } });
  try {
    const saved = await git.saveGitUiSettings({ branchPrefix: "feature", confirmBeforePush: false, batchStageAll: true, commitInstructions: "提交信息使用中文" });
    assert.equal(saved.branchPrefix, "feature/");
    assert.deepEqual(git.getGitUiSettings(), saved);
    assert.deepEqual(fixture.events, [git.GIT_SETTINGS_CHANGED]);
    global.window.localStorage.setItem = () => { throw new Error("quota exhausted"); };
    const cachedFailure = await git.saveGitUiSettings({ ...saved, branchPrefix: "fix/" });
    assert.equal(cachedFailure.branchPrefix, "fix/");
    assert.deepEqual(git.getGitUiSettings(), cachedFailure);
    assert.equal(fixture.events.length, 2);
  } finally { fixture.restore(); }
});

test("malformed stored fields cannot turn false into truthy strings or discard valid fields", async () => {
  const fixture = storage();
  const git = loadTypeScript("../src/components/git/gitSettings.ts", { "../../i18n": require("./test-i18n.cjs"), "../../api": { gitPreferences: async () => null, gitPreferencesSave: async value => value } });
  try {
    fixture.values.set("deepagent.git.settings.v1", JSON.stringify({ branchPrefix: 42, confirmBeforePush: "false", batchStageAll: true, commitInstructions: null }));
    assert.deepEqual(git.getGitUiSettings(), { ...git.DEFAULT_GIT_UI_SETTINGS, batchStageAll: true });
    await assert.rejects(git.saveGitUiSettings({ ...git.DEFAULT_GIT_UI_SETTINGS, commitInstructions: "a".repeat(4001) }), /4000/);
    for (const prefix of ["bad..ref", "bad ref", "refs/.hidden", "bad.lock/", "/start", "a//b"]) {
      await assert.rejects(() => git.saveGitUiSettings({ ...git.DEFAULT_GIT_UI_SETTINGS, branchPrefix: prefix }), /分支前缀/);
    }
    assert.equal((await git.saveGitUiSettings({ ...git.DEFAULT_GIT_UI_SETTINGS, branchPrefix: "" })).branchPrefix, "");
  } finally { fixture.restore(); }
});

test("new Git preferences use the product prefix and preserve a user's existing prefix", () => {
  const fixture = storage();
  const git = loadTypeScript("../src/components/git/gitSettings.ts", { "../../i18n": require("./test-i18n.cjs"), "../../api": { gitPreferences: async () => null, gitPreferencesSave: async value => value } });
  try {
    assert.equal(git.getGitUiSettings().branchPrefix, "deepagent/");
    fixture.values.set("deepagent.git.settings.v1", JSON.stringify({ branchPrefix: "codex/" }));
    assert.equal(git.getGitUiSettings().branchPrefix, "codex/");
  } finally { fixture.restore(); }
});

test("desktop settings use native commands, preserving enum and shortcut contracts", async () => {
  const calls = [];
  let native = true;
  const api = loadTypeScript("../src/desktopSettingsApi.ts", { "./api": { getInvoke: () => native ? async (command, args) => { calls.push({ command, args }); return args?.settings ?? {}; } : null } });
  const notifications = { completion: "never", permission: false, issue: true };
  assert.deepEqual(await api.saveNotificationSettings(notifications), notifications);
  const dictation = { hold: "mod+shift+d", toggle: null, dictionary: ["DeepAgent", "Eighteen"] };
  await api.saveDictation(dictation);
  await api.clearDictationHistory();
  await api.setDictationShortcutCapture(true);
  assert.deepEqual(calls, [
    { command: "desktop_notification_save", args: { settings: notifications } },
    { command: "dictation_save", args: { settings: dictation } },
    { command: "dictation_clear_history", args: undefined },
    { command: "dictation_shortcut_capture", args: { capturing: true } },
  ]);
  native = false;
  await assert.rejects(api.loadDictation(), /Tauri/);
  await assert.rejects(api.loadNotificationSettings(), /Tauri/);
});

test("commit draft transports instructions rather than using them as a commit message", async () => {
  const fixture = storage();
  const calls = [];
  global.window.__TAURI_INTERNALS__ = {};
  try {
    const client = loadTypeScript("../src/api.ts", { "@tauri-apps/api/core": { invoke: async (command, args) => { calls.push({ command, args }); return { title: "草稿", body: "" }; } } });
    await client.gitCommitMessageDraft("D:/fixture/repo", "  使用中文  ");
    await client.gitCommitMessageDraft("D:/fixture/repo");
    assert.deepEqual(calls, [
      { command: "git_commit_message_draft", args: { path: "D:/fixture/repo", instructions: "使用中文" } },
      { command: "git_commit_message_draft", args: { path: "D:/fixture/repo", instructions: null } },
    ]);
  } finally { fixture.restore(); }
});
