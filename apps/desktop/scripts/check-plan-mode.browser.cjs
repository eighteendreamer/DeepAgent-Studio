// Renderer test with real controls and an isolated, synthetic host. No user DB or provider.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const ts = require("typescript");
const { chromium } = require("playwright");

(async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "deepagent-plan-ui-"));
  const workspace = path.join(root, "workspace");
  fs.mkdirSync(workspace);
  const browser = await chromium.launch({ channel: "msedge", headless: true });
  const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
  try {
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    const id = "test-plan-session";
    const proposal = { id: "durable-proposal", markdown: "# 实施验证\n\n1. 检查工作区。\n2. 验证输出。" };
    const text = `<proposed_plan>\n${proposal.markdown}\n</proposed_plan>`;
    const summary = { id, title: "计划验收会话", mode: "normal", created_at: 1, updated_at: 1, ended: false, pinned: false };
    const turns = [];
    const runs = [];
    let active = false;
    let pending = null;
    await page.exposeFunction("fixtureList", () => runs.length ? [summary] : []);
    await page.exposeFunction("fixtureDetail", () => ({ summary, project_path: workspace, conversation: turns, stats: {}, timeline: [] }));
    await page.exposeFunction("fixturePlan", () => ({ active, proposal: pending }));
    await page.exposeFunction("fixtureRun", args => {
      runs.push(args);
      if (args.initialPlanMode) {
        active = true;
        pending = runs.length === 1 ? null : proposal;
      } else if (args.confirmedPlanId === proposal.id && pending) {
        active = false;
        pending = null;
      } else {
        throw new Error("unexpected run");
      }
      const answer = args.confirmedPlanId ? "实施验证完成。" : pending ? text : "我还需要检查。";
      turns.push({ role: "user", content: args.prompt, parts: [] },
        { role: "assistant", content: answer, parts: [{ kind: "text", text: answer }] });
      return { id, answer };
    });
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
    await page.route(/\/src\/harnessModelsApi\.ts(?:\?.*)?$/, async route => {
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
      getPlanReview: `{return window.fixturePlan();}`,
      getPlanMode: `{return (await window.fixturePlan()).active;}`,
      runChat: `{
        const result = await window.fixtureRun({prompt, sessionId, initialPlanMode, confirmedPlanId});
        onSessionReady?.(result.id);
        await new Promise(resolve => setTimeout(resolve, 50));
        onEvent({type: 'run_completed', message:result.answer});
        return result.id;
      }`,
    };
    await page.route(/\/src\/api\.ts(?:\?.*)?$/, async route => {
      const response = await route.fetch();
      let source = await response.text();
      const ast = ts.createSourceFile("api.js", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.JS);
      const edits = ast.statements.filter(node => ts.isFunctionDeclaration(node) && bodies[node.name?.text])
        .map(node => ({ start: node.body.getStart(ast), end: node.body.end, body: bodies[node.name.text] }));
      assert.equal(edits.length, Object.keys(bodies).length);
      for (const edit of edits.reverse()) source = source.slice(0, edit.start) + edit.body + source.slice(edit.end);
      await route.fulfill({ response, body: source });
    });
    const url = process.env.PLAN_UI_TEST_URL || "http://127.0.0.1:1438/";
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: 120000 });
    const input = page.locator(".composer-textarea:visible");
    const choose = label => page.getByRole("option").filter({ hasText: label });
    const review = page.locator("[data-plan-review]");
    await input.waitFor({ timeout: 60000 });
    await input.fill("@");
    await choose("目标模式").click();
    await input.fill("@");
    await choose("文件和文件夹").waitFor();
    assert.equal(await choose("计划模式").count(), 0, "goal draft excludes plan mode");
    await page.getByRole("button", { name: "目标模式", exact: true }).click();
    await choose("计划模式").click();
    await input.fill("@");
    await choose("文件和文件夹").waitFor();
    assert.equal(await choose("目标模式").count(), 0, "plan draft excludes goal mode");
    await input.fill("请规划验证流程");
    await input.press("Enter");
    await page.getByText("我还需要检查。", { exact: true }).waitFor();
    await page.getByRole("button", { name: "计划模式", exact: true, pressed: true }).waitFor();
    await page.waitForFunction(() => !document.querySelector('button[aria-label="停止"]'));
    assert.equal(await review.count(), 0, "ordinary answer has no confirm action");
    await input.fill("@");
    await choose("文件和文件夹").waitFor();
    assert.equal(await choose("目标模式").count(), 0, "persistent plan mode excludes goal mode");
    await input.fill("继续，给出最终计划");
    await input.press("Enter");
    await review.waitFor();
    await review.locator("[data-assistant-plan]").getByRole("heading", { name: "实施验证", exact: true }).waitFor({ timeout: 15000 });
    assert.equal(runs.length, 2);
    await page.reload({ waitUntil: "domcontentloaded" });
    await page.getByText(summary.title, { exact: true }).first().click();
    await review.waitFor();
    await review.locator("[data-assistant-plan]").getByRole("heading", { name: "实施验证", exact: true }).waitFor({ timeout: 15000 });
    assert.equal(await page.locator("[data-assistant-plan]").count(), 1, "proposal is readable once while reviewing");
    await page.screenshot({ path: path.join(root, "plan-review.png") });
    await review.getByRole("button", { name: "在侧边面板中打开计划" }).click();
    const planPreview = page.locator("[data-plan-preview-content]");
    await planPreview.getByRole("heading", { name: "实施验证", exact: true }).waitFor({ timeout: 15000 });
    assert.equal(await planPreview.locator("ol > li").count(), 2);
    const acceptLabel = require("../src/locales/zh.json").composer.plan.accept;
    await review.getByRole("button", { name: acceptLabel, exact: true }).click();
    await page.getByText("实施验证完成。", { exact: true }).waitFor();
    assert.equal(runs.length, 3);
    assert.deepEqual(runs.map(run => run.initialPlanMode), [true, true, false]);
    assert.equal(runs[2].sessionId, id);
    assert.equal(runs[2].confirmedPlanId, proposal.id);
    assert.equal(runs[2].prompt, acceptLabel);
    assert.ok(!runs[2].prompt.includes(proposal.markdown), "review sends identity, not model text");
    assert.equal(
      await page.getByText(acceptLabel, { exact: true }).count(),
      1,
      "confirmed-plan turn keeps the localized user-facing text",
    );
    await page.reload({ waitUntil: "domcontentloaded" });
    await page.getByText(summary.title, { exact: true }).first().click();
    await page.getByText(acceptLabel, { exact: true }).waitFor({ timeout: 15000 });
    await page.screenshot({ path: path.join(root, "plan-review.png") });
    assert.deepEqual(errors, []);
    console.log(JSON.stringify({ workspace, screenshot: path.join(root, "plan-review.png"), runs: runs.length }));
  } catch (error) {
    console.error(`Renderer fixture directory: ${root}`);
    fs.writeFileSync(path.join(root, "diagnostic.txt"), await page.evaluate(() => document.body.innerText + "\n" + (document.querySelector("[data-chat-scroll]")?.innerHTML || "")));
    await page.screenshot({ path: path.join(root, "failure.png") });
    throw error;
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
