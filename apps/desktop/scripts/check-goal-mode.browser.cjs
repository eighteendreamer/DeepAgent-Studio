// Renderer test with real controls and an isolated, synthetic host. No user DB or provider.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const ts = require("typescript");
const { chromium } = require("playwright");

(async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "deepagent-goal-ui-"));
  const workspace = path.join(root, "workspace");
  fs.mkdirSync(workspace);
  const browser = await chromium.launch({ channel: "msedge", headless: true });
  const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
  try {
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    const id = "test-goal-session";
    const summary = { id, title: "目标验收会话", mode: "normal", created_at: 1, updated_at: 1, ended: false, pinned: false };
    const turns = [];
    const runs = [];
    const controls = [];
    let goal = null;
    let release;
    await page.exposeFunction("fixtureList", () => runs.length ? [summary] : []);
    await page.exposeFunction("fixtureDetail", () => ({ summary, project_path: workspace, conversation: turns, stats: {}, timeline: [] }));
    await page.exposeFunction("fixtureGoal", () => goal);
    await page.exposeFunction("fixtureGoalControl", control => {
      controls.push(control);
      assert.equal(control.revision, goal.revision);
      if (control.type === "pause") {
        goal = { ...goal, revision: "paused", status: "paused", resumedAt: null, elapsedMs: 5000 };
        release("已暂停。");
      } else if (control.type === "edit") {
        goal = { ...goal, revision: "edited", objective: control.objective };
      } else if (control.type === "clear") {
        goal = null;
      }
      return goal;
    });
    await page.exposeFunction("fixtureRun", args => {
      runs.push(args);
      if (args.goalInput?.type === "start") {
        goal = { revision: "started", objective: args.goalInput.objective, status: "active", elapsedMs: 0, resumedAt: Date.now(), detail: null };
      } else if (args.goalInput?.type === "resume") {
        assert.equal(args.goalInput.revision, "edited");
        goal = { ...goal, revision: "resumed", status: "active", resumedAt: Date.now() };
      } else {
        throw new Error("unexpected run");
      }
      turns.push({ role: "user", content: args.prompt, parts: [] });
      return id;
    });
    await page.exposeFunction("fixtureWait", () => new Promise(resolve => {
      release = answer => {
        turns.push({ role: "assistant", content: answer, parts: [{ kind: "text", text: answer }] });
        resolve(answer);
      };
    }));
    const model = {
      providerId: "fixture", providerChannel: "Fixture", modelName: "fixture-model", displayName: "Fixture model",
      contextWindow: 64000, outputLimit: 4096, thinkingLevels: [], thinkingDistinct: [], thinkingDisable: false,
      reasoningEffort: null, defaultReasoningEffort: null, protocol: "responses",
    };
    await page.addInitScript(({ model }) => {
      localStorage.setItem("i18nextLng", "zh");
      localStorage.setItem("onboarding_complete", "true");
      window.planAuditModel = model;
    }, { model });
    await page.route("**/src/harnessModelsApi.ts", async route => {
      const response = await route.fetch();
      const source = (await response.text()).replace(/import\s*\{\s*invoke\s*\}\s*from\s*["'][^"']+["'];?/,
        `const invoke = async command => {
          if (command === 'harness_model_selection') return window.planAuditModel;
          if (command === 'harness_active_models') return [window.planAuditModel];
          if (command === 'harness_providers_list') return [{id:'fixture', channel:'Fixture', enabled:true, hasApiKey:true}];
          return [];
        };`);
      await route.fulfill({ response, body: source });
    });
    const bodies = {
      getSettings: `{return {configured:true,available_models:['fixture-model'],chat_model:'fixture-model',model_capabilities:[],sandbox_mode:'none'};}`,
      listSessions: `{return window.fixtureList();}`,
      getSessionDetail: `{return window.fixtureDetail();}`,
      getSessionGoal: `{return window.fixtureGoal();}`,
      controlSessionGoal: `{return window.fixtureGoalControl(control);}`,
      runChat: `{
        const id = await window.fixtureRun({prompt, sessionId, initialPlanMode, goalInput});
        const waiting = window.fixtureWait();
        onSessionReady?.(id);
        onEvent({type: 'run_started'});
        const answer = await waiting;
        onEvent({type: 'run_completed', message:answer});
        return id;
      }`,
    };
    await page.route("**/src/api.ts", async route => {
      const response = await route.fetch();
      let source = await response.text();
      const ast = ts.createSourceFile("api.js", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.JS);
      const edits = ast.statements.filter(node => ts.isFunctionDeclaration(node) && bodies[node.name?.text])
        .map(node => ({ start: node.body.getStart(ast), end: node.body.end, body: bodies[node.name.text] }));
      assert.equal(edits.length, Object.keys(bodies).length);
      for (const edit of edits.reverse()) source = source.slice(0, edit.start) + edit.body + source.slice(edit.end);
      await route.fulfill({ response, body: source });
    });
    const url = process.env.GOAL_UI_TEST_URL || "http://127.0.0.1:1438/";
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: 120000 });
    const input = page.locator(".composer-textarea:visible");
    const choose = label => page.getByRole("option").filter({ hasText: label });
    const bar = page.locator("[data-composer-goal]");
    await input.waitFor({ timeout: 60000 });
    await input.fill("@");
    await choose("目标模式").click();
    await input.fill("@");
    await choose("文件和文件夹").waitFor();
    assert.equal(await choose("计划模式").count(), 0);
    await input.fill("检查工作区的标记文件");
    await input.press("Enter");
    await bar.getByText("进行中的目标", { exact: true }).waitFor();
    assert.deepEqual(runs[0].goalInput, { type: "start", objective: "检查工作区的标记文件" });
    assert.equal(runs[0].initialPlanMode, false);
    await bar.getByRole("button", { name: "暂停目标" }).click();
    await bar.getByText("已暂停的目标", { exact: true }).waitFor();
    await page.getByText("已暂停。", { exact: true }).waitFor();
    assert.deepEqual(controls[0], { type: "pause", revision: "started" });
    await page.reload({ waitUntil: "domcontentloaded" });
    await page.getByText(summary.title, { exact: true }).first().click();
    await bar.getByText("已暂停的目标", { exact: true }).waitFor();
    await input.fill("@");
    await choose("文件和文件夹").waitFor();
    assert.equal(await choose("计划模式").count(), 0);
    await input.fill("");
    await bar.getByRole("button", { name: "编辑目标" }).click();
    await page.getByRole("textbox", { name: "编辑目标" }).fill("核验修改后的目标");
    await page.getByRole("button", { name: "保存", exact: true }).click();
    await bar.getByText("核验修改后的目标", { exact: true }).waitFor();
    await bar.getByRole("button", { name: "继续目标" }).click();
    await bar.getByText("进行中的目标", { exact: true }).waitFor();
    assert.deepEqual(runs[1].goalInput, { type: "resume", revision: "edited" });
    goal = { ...goal, revision: "complete", status: "complete", resumedAt: null, elapsedMs: 6000 };
    release("核验完成。");
    await bar.getByText("已完成的目标", { exact: true }).waitFor();
    const screenshot = path.join(root, "goal-completed.png");
    await page.screenshot({ path: screenshot });
    await bar.getByRole("button", { name: "删除目标" }).click();
    await bar.waitFor({ state: "hidden" });
    await input.fill("@");
    await choose("计划模式").waitFor();
    assert.deepEqual(errors, []);
    console.log(JSON.stringify({ workspace, screenshot, runs: runs.length, controls: controls.map(c => c.type) }));
  } catch (error) {
    console.error(`Renderer fixture directory: ${root}`);
    fs.writeFileSync(path.join(root, "diagnostic.txt"), await page.evaluate(() => document.body.innerText + "\n" + (document.querySelector("[data-chat-scroll]")?.innerHTML || "")));
    await page.screenshot({ path: path.join(root, "failure.png") });
    throw error;
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
