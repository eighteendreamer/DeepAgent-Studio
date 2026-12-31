const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const localeRoot = path.resolve(__dirname, "../src/locales");

function flatten(value, prefix = "", output = {}) {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    for (const [key, child] of Object.entries(value)) {
      flatten(child, prefix ? `${prefix}.${key}` : key, output);
    }
  } else {
    output[prefix] = value;
  }
  return output;
}

function loadLocales() {
  return Object.fromEntries(fs.readdirSync(localeRoot)
    .filter(file => file.endsWith(".json"))
    .map(file => [file.slice(0, -5), flatten(JSON.parse(fs.readFileSync(path.join(localeRoot, file), "utf8")))]));
}

function placeholders(value) {
  if (typeof value !== "string") return [];
  return [...value.matchAll(/{{\s*([\w.-]+)\s*}}/g)]
    .map(match => match[1])
    .sort();
}

test("chat UI uses local labels and preserves user data", () => {
  const { en, ...locales } = loadLocales();
  const { testI18n } = require("./test-i18n.cjs");
  // Shared units, provider names, punctuation-only templates and outgoing prompts.
  const shared = new Set([
    "titleBar.downloadingUpdateMB", "chatTimeline.footer.tokens", "contextCapacity.tokens",
    "composer.attachments.statusLabel", "composer.models.lingsiAPI", "composer.models.lingsiAPI_5_5_zh",
    "composer.plan.executionRequest", "composer.addMenu.webPrompt",
  ]);
  const sections = new Set([
    "conversationRail", "sidebar", "titleBar", "searchModal", "chatView", "askUserDialog", "balanceChip",
    "chat", "chatTimeline", "composer", "chatSession", "contextCapacity", "renameSession", "usage", "followUp",
  ]);
  const keys = Object.keys(en).filter(key => sections.has(key.split(".")[0]) && !shared.has(key));
  for (const [language, messages] of Object.entries(locales)) {
    for (const key of keys) {
      assert.notEqual(messages[key], en[key], `${language} English fallback at ${key}`);
    }
    const { t } = testI18n(language);
    for (const label of [
      t("conversationRail.turn", { count: 23, prompt: "alpha.ts" }),
      t("sidebar.section.archiveDescription", { count: 23, section: "alpha.ts" }),
    ]) {
      assert.ok(label.includes("23") && label.includes("alpha.ts"), `${language}: ${label}`);
    }
    const partial = t("composer.activity.partialUnknown");
    const changes = t("composer.activity.changeAria", { count: 23, additions: 57, deletions: 11, unknown: ` · ${partial}` });
    assert.ok(["23", "57", "11", partial].every(value => changes.includes(value)), `${language}: ${changes}`);
  }
});

test("non-CJK language packs do not duplicate Chinese UI messages", () => {
  const { zh, ...locales } = loadLocales();
  for (const [language, messages] of Object.entries(locales)) {
    if (language.startsWith("zh") || language === "ja") continue;
    const copied = Object.keys(zh).filter(key => /\p{Script=Han}/u.test(zh[key]) && messages[key] === zh[key]);
    assert.deepEqual(copied, [], `${language} contains Chinese fallback text`);
  }
});

test("every shipped locale covers the Chinese and English key schema", () => {
  const locales = loadLocales();
  const canonicalKeys = new Set([
    ...Object.keys(locales.en),
    ...Object.keys(locales.zh),
  ]);

  for (const [language, messages] of Object.entries(locales)) {
    const missing = [...canonicalKeys].filter(key => !(key in messages));
    assert.deepEqual(missing, [], `${language}: missing locale keys`);
  }
});

test("locale interpolation placeholders stay compatible with the base message", () => {
  const locales = loadLocales();
  const base = { ...locales.en, ...locales.zh };

  for (const [language, messages] of Object.entries(locales)) {
    for (const [key, value] of Object.entries(base)) {
      assert.deepEqual(
        placeholders(messages[key]),
        placeholders(value),
        `${language}: placeholder mismatch for ${key}`,
      );
    }
  }
});

test("literal translation keys used by desktop sources resolve in the language packs", () => {
  require("node:child_process").execFileSync(process.execPath, [
    path.join(__dirname, "audit-i18n.cjs"), "--strict",
  ], { encoding: "utf8" });
});

test("settings and conversation labels are localized beyond the base languages", () => {
  const locales = loadLocales();
  const keys = [
    "settings.general.permissionRules.priority", "settings.general.execution.title",
    "settings.general.outputStyle.title", "settings.usage.lastDays", "desktopPet.turnOn",
    "settings.models.fetchModels", "settings.modelEditor.windowHint", "settings.resources.search",
    "settings.resources.names.speech-sherpa-onnx", "settings.systemManagement.startOnLogin",
    "settings.mcp.managedInPlugin", "advancedConfig.reviewHint", "settings.config.workspaceTools.enable",
    "contextCapacity.usage", "chatTimeline.footer.copyAnswer", "createProject.placeholder",
  ];
  for (const language of ["ka", "ja", "zh-TW", "zh-HK"]) {
    for (const key of keys) {
      assert.ok(locales[language][key], `${language} missing ${key}`);
      assert.notEqual(locales[language][key], locales.en[key], `${language} English fallback at ${key}`);
      if (language === "ka") assert.match(locales[language][key], /\p{Script=Georgian}/u, key);
    }
  }
});

test("workspace, recording and model controls have translations in every shipped language", () => {
  const { en, ...locales } = loadLocales();
  for (const key of [
    "chatView.tools.utilities", "chatView.tools.recordingDesc", "chatView.tools.mobile_preview",
    "settings.general.agentEnvironments.wslDesc", "settings.models.removeWarning", "sidebar.database",
    "common.underConstruction", "plugins.files.filterHint", "plugins.recording.permission",
    "projectMap.refreshHint", "mobileDebug.pick",
  ]) {
    for (const [language, messages] of Object.entries(locales)) {
      assert.ok(messages[key]?.trim(), `${language} missing ${key}`);
      assert.notEqual(messages[key], en[key], `${language} English fallback at ${key}`);
    }
  }
});

test("localized desktop settings do not copy English UI strings", () => {
  const { en, ...locales } = loadLocales();
  const keys = Object.keys(en).filter(key =>
    /^(advancedConfig|desktopPet|settings\.(appearance|usage|mcp|systemManagement|resources|general|models|modelEditor|config\.workspaceTools))\./.test(key) &&
    key !== "settings.appearance.presets.codex" && key !== "settings.appearance.sourceHanSans" &&
    key !== "settings.general.languages.english" &&
    !/^desktopPet\.names\.(claude|gemini|glm|kimi|grok)$/.test(key));
  for (const [language, messages] of Object.entries(locales)) {
    const untranslated = keys.filter(key => !messages[key]?.trim() || messages[key] === en[key]);
    assert.deepEqual(untranslated, [], language);
    assert.match(messages["desktopPet.creation.draft"], /^\/pet\s/);
    assert.match(messages["settings.modelEditor.extractHint"], /<thinking>.*<\/thinking>/);
    assert.ok(messages["advancedConfig.catalogHint"].includes("SkillTool"), language);
    assert.ok(messages["advancedConfig.searchTools"].includes("tool_search"), language);
  }
});

test("built-in CLI descriptions match the catalog and all languages cover every card", () => {
  const catalog = require("../../../crates/deepagent-app-core/src/execution/agent_cli/catalog.json");
  const expected = Object.fromEntries(catalog.map(entry => [entry.id, entry.description]));
  assert.deepEqual(require("../src/locales/zh.json").settings.agentCli.descriptions, expected);
  for (const [language, messages] of Object.entries(loadLocales())) {
    for (const id of Object.keys(expected)) {
      assert.ok(messages[`settings.agentCli.descriptions.${id}`]?.trim(), `${language} missing ${id}`);
    }
  }
});

test("Git and diff controls have translated labels, confirmations and recovery instructions", () => {
  const { en, ...locales } = loadLocales();
  const keys = Object.keys(en).filter(key => /^(git|changes|gitIntegration|gitConnection|gitIdentity|workbench)\./.test(key)
    && key !== "git.title");
  for (const [language, messages] of Object.entries(locales)) {
    assert.deepEqual(keys.filter(key => !messages[key]?.trim() || messages[key] === en[key]), [], language);
    assert.notEqual(messages["gitIntegration.historyLimit"], messages["gitIntegration.workspaceLimit"]);
    assert.deepEqual(placeholders(messages["gitIntegration.historyLimit"]), ["count"]);
  }
});

test("Git timestamps and automation deadlines follow the UI language", () => {
  const { loadTypeScript } = require("./audit-workflow-contract.cjs");
  const { formatGitDate } = loadTypeScript("../src/components/git/formatGitDate.ts");
  const { subtitle } = loadTypeScript("../src/components/automation/task.ts");
  const { browserLanguages, testI18n } = require("./test-i18n.cjs");
  const date = new Date(2001, 10, 23, 0, 5);
  const task = { nextRunAt: +date, recurring: true, cron: "5 0 * * *" };
  for (const language of browserLanguages) {
    const { t } = testI18n(language);
    assert.equal(formatGitDate(date.toISOString(), language), date.toLocaleString(language, {
      month: "short", day: "numeric", hour: "2-digit", minute: "2-digit",
    }), language);
    assert.equal(formatGitDate("unknown", language), "unknown");
    const day = date.toLocaleDateString(language, { month: "numeric", day: "numeric" });
    const time = date.toLocaleTimeString(language, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
    assert.equal(subtitle(task, t, language), `${day} ${time} · ${t("automationView.frequency.daily")}`, language);
  }
});

test("settings actions and instructions are translated while names remain intact", () => {
  const { en, zh, ...locales } = loadLocales();
  const sections = new Set([
    "tabs", "about", "hooks", "personalize", "shortcuts", "worktrees", "config", "git",
    "env", "archive", "computer", "agentCli", "projectMapDebug", "pluginSettings",
  ]);
  const names = new Set([
    "developer.name", "developers.eighteen.name", "lsfDesignDaily", "social.xiaohongshu",
    "social.douyin", "social.bilibili", "contactDialog.wechat", "supportDialog.wechat", "supportDialog.alipay",
  ].map(key => "settings.about." + key));
  const keys = Object.keys(en).filter(key => key.startsWith("settings.") && sections.has(key.split(".")[1])
    && en[key] !== zh[key] && !names.has(key));
  for (const [language, messages] of Object.entries(locales)) {
    assert.deepEqual(keys.filter(key => !messages[key]?.trim() || messages[key] === en[key]), [], language);
    assert.ok(messages["settings.computer.foregroundInfo"].includes("Ctrl+Alt+Shift+F10"), language);
    assert.ok(messages["settings.env.help"].includes("environment.toml"), language);
    assert.ok(messages["settings.about.acknowledgements.origin"].includes("Claude Code"), language);
  }
});

test("backup confirmation separates the scope from the server count", () => {
  const { testI18n } = require("./test-i18n.cjs");
  for (const language of Object.keys(loadLocales())) {
    const { t } = testI18n(language);
    for (const scopeKey of ["globalSettings", "currentProject"]) {
      const scope = t(`settings.systemManagement.${scopeKey}`);
      const description = t("settings.systemManagement.restoreDescription", { scope, count: 17 });
      assert.ok(description.includes(scope) && description.includes("17"), language);
      assert.doesNotMatch(description, /[\p{Script=Latin}\p{Script=Cyrillic}]17/u, language);
    }
  }
});

test("Git integration status keys resolve to translated text in every language", () => {
  const { testI18n } = require("./test-i18n.cjs");
  const { gitIntegration } = require("../src/locales/en.json");
  for (const [language, messages] of Object.entries(loadLocales())) {
    const { t } = testI18n(language);
    for (const group of ["states", "verificationStates"]) {
      for (const [state, english] of Object.entries(gitIntegration[group])) {
        const key = `gitIntegration.${group}.${state}`;
        const text = t(key, { returnObjects: true });
        assert.equal(typeof text, "string", `${language} expected text for ${key}`);
        assert.ok(text.trim() && text === messages[key], `${language} missing ${key}`);
        if (language !== "en") assert.notEqual(text, english, `${language} English fallback at ${key}`);
      }
    }
  }
});

test("node schemas, node summaries and dictation settings have localized text", () => {
  const { en, ...locales } = loadLocales();
  const keys = Object.keys(en).filter(key =>
    /^canvas\.node(Schema|Summary)\./.test(key) ||
    /^settings\.general\.(dictation|notifications)\./.test(key) ||
    key === "settings.general.errors.saveComposer");
  for (const [language, messages] of Object.entries(locales)) {
    for (const key of keys) {
      assert.ok(messages[key]?.trim(), `${language} missing ${key}`);
      assert.notEqual(messages[key], en[key], `${language} English fallback at ${key}`);
    }
  }
});

test("shared feedback, language search and usage totals have localized labels", () => {
  const { en, ...locales } = loadLocales();
  const keys = [
    "viewLoading.failed", "copyFeedback.failed", "copyFeedback.name", "copyFeedback.text",
    "settings.usage.date", "settings.general.generalSection.searchLanguage",
    "settings.general.generalSection.noLanguageFound", "settings.general.generalSection.restartRequired",
    "settings.general.generalSection.loadFailed", "startView.noMatchingProjects", "common.continue",
    "common.rebuild", "common.showParentDirectory", "common.scrollTabsLeft", "common.scrollTabsRight",
    "common.closeNotification", "common.attachment", "usage.input", "usage.output", "usage.cost",
  ];
  for (const [language, messages] of Object.entries(locales)) {
    for (const key of keys) {
      assert.ok(messages[key]?.trim(), `${language} missing ${key}`);
      assert.notEqual(messages[key], en[key], `${language} English fallback at ${key}`);
    }
  }
});

test("built-in slash descriptions match the native registry and are translated along with theme names", () => {
  const { en, ...locales } = loadLocales();
  const registry = fs.readFileSync(path.resolve(__dirname, "../../../crates/deepagent-intent/src/slash.rs"), "utf8");
  const names = [...registry.matchAll(/\.register_command\(SlashCommand::new\(\s*"([^"]+)"/g)].map(match => match[1]);
  assert.ok(names.length);
  assert.deepEqual(Object.keys(require("../src/locales/en.json").commands.slash).sort(), names.sort());
  const keys = Object.keys(en).filter(key => key.startsWith("commands.") ||
    (key.startsWith("settings.appearance.presets.") && key !== "settings.appearance.presets.codex"));
  for (const [language, messages] of Object.entries(locales)) {
    for (const key of keys) {
      assert.ok(messages[key]?.trim(), `${language} missing ${key}`);
      assert.notEqual(messages[key], en[key], `${language} English fallback at ${key}`);
    }
  }
});

test("app notices, canvas controls, queue errors and Office metadata are translated without fallback", () => {
  const { en, ...locales } = loadLocales();
  const keys = Object.keys(en).filter(key => /^(appNotice|desktopHost|splash|canvas|composer\.preferences|chatView\.office)\./.test(key));
  for (const source of ["components/NodeFloatingToolbar.tsx", "utils/categoryTree.ts", "components/settings/ModelSettingsTab.tsx"]) {
    const text = fs.readFileSync(path.resolve(__dirname, "../src/canvas/workflow", source), "utf8");
    for (const [, key] of text.matchAll(/(?:labelKey|tooltipKey):\s*"(canvas\.[^"]+)"/g)) {
      assert.ok(en[key], `Unknown ${key} in ${source}`);
    }
  }
  keys.push("gitSettings.instructionsLimit", "gitSettings.invalidPrefix", "chatView.queueRestartRequired", "chatView.queueUnavailable");
  for (const [language, messages] of Object.entries(locales)) {
    for (const key of keys) {
      assert.ok(messages[key]?.trim(), `${language} missing ${key}`);
      assert.notEqual(messages[key], en[key], `${language} English fallback at ${key}`);
    }
    assert.match(messages["canvas.addNode"], /<action>[^<>]+<\/action>/, language);
  }
});
