const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const root = path.resolve(__dirname, "../src");
const sidebar = fs.readFileSync(path.join(root, "components/Sidebar.tsx"), "utf8");
const zh = JSON.parse(fs.readFileSync(path.join(root, "locales/zh.json"), "utf8"));
const en = JSON.parse(fs.readFileSync(path.join(root, "locales/en.json"), "utf8"));
test("new-project flow uses a compact source-folder form with local and remote choices", () => {
  const dialog = fs.readFileSync(path.join(root, "components/CreateProjectDialog.tsx"), "utf8");
  assert.doesNotMatch(sidebar, /isNewProjectMenuOpen|newBlankProjectDescription|useExistingFolderDescription/);
  assert.match(sidebar, /onCreateProject\(\);/);
  assert.match(dialog, /<DialogContent[^>]*className="max-w-\[544px\]/);
  assert.match(dialog, /在此电脑上创建工作区/);
  assert.match(dialog, /工作区位置/);
  assert.doesNotMatch(dialog, /workspacePath|默认位置 · 将新建项目文件夹/);
  assert.match(dialog, /defaultProjectParent\(\)/);
  assert.match(dialog, /setFolder\(current => current \|\| value\)/);
  assert.match(dialog, /disabled=\{locked \|\| \(!selectedFolder && !name\.trim\(\)\)\}/);
  assert.match(dialog, /flex flex-col justify-center/);
  assert.match(dialog, /min-h-\[104px\] items-center gap-2 px-4 py-4/);
  assert.match(dialog, /min-h-0 items-stretch gap-0 px-4 py-2/);
  assert.match(dialog, /selectedFolder/);
  assert.match(dialog, /添加文件夹/);
  assert.match(dialog, /setSelectedFolder\(value\)/);
  assert.match(dialog, /if \(selectedFolder\) await onOpenFolder\(selectedFolder\)/);
  assert.match(dialog, /selectedFolder \? "确认" : "创建项目"/);
  assert.doesNotMatch(dialog, /rounded-lg border border-border-theme bg-bg-base px-3 py-2/);
  assert.match(dialog, /未连接任何远程主机/);
  assert.match(dialog, /<DropdownMenuItem disabled/);
  assert.match(dialog, /添加远程主机/);
  assert.match(dialog, /sshListConnections\(\)/);
  assert.match(dialog, /connections\.map\(connection/);
  assert.match(dialog, /onManageRemote\(connection\.id\)/);
  assert.match(dialog, /type="button" variant="secondary"[^]*onClick=\{\(\) => void chooseFolder\(\)\}/);
  assert.match(dialog, /onCreate\(folder \|\| null, name\.trim\(\)\)/);
  const api = fs.readFileSync(path.join(root, "api.ts"), "utf8");
  assert.match(api, /defaultProjectParent/);
  assert.match(api, /createProject\(parent: string \| null, name: string\)/);
  assert.doesNotMatch(dialog, /新建空白文件夹/);
  const remoteSidebar = fs.readFileSync(path.join(root, "components/remote/RemoteSidebar.tsx"), "utf8");
  assert.match(remoteSidebar, /connection\.id === connectRequestId/);
  assert.match(remoteSidebar, /void handleSelect\(requested\)/);
  const app = fs.readFileSync(path.join(root, "App.tsx"), "utf8");
  assert.match(app, /setActiveSettingsCategory\("connections"\)/);
  assert.match(app, /setOpenSshCreateRequest\(request => request \+ 1\)/);
  const settings = fs.readFileSync(path.join(root, "components/settings/ConnectionsSettings.tsx"), "utf8");
  assert.match(settings, /openSshCreateRequest/);
  assert.match(settings, /openCreate\(\)/);
  for (const locale of [zh.sidebar, en.sidebar]) assert.ok(locale.newProject);
});

test("the LaySoAI sponsor keeps its local branding and official link on the last onboarding slide", () => {
  const banner = fs.readFileSync(path.join(root, "components/OnboardingBanner.tsx"), "utf8");
  const slides = banner.slice(banner.indexOf("ONBOARDING_BANNER_SLIDES"), banner.indexOf("] as const"));
  assert.equal(slides.match(/\bimage:/g)?.length, 1);
  const last = slides.slice(slides.lastIndexOf("{"));
  assert.match(last, /id: "laysoai"/);
  assert.match(last, /image: "\/onboarding\/layso\.png"/);
  assert.match(last, /href: "https:\/\/layso\.ai\/"/);
  for (const file of ["layso.png", "layso-background.png", "gpt.png"]) {
    assert.ok(fs.statSync(path.resolve(__dirname, "../public/onboarding", file)).size > 0);
  }
});
