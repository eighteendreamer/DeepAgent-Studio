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
  assert.match(dialog, /<DialogContent[^>]*className="max-w-\[520px\]/);
  assert.match(dialog, /在此电脑上创建工作区/);
  assert.match(dialog, /工作区位置/);
  assert.match(dialog, /const workspacePath = folder/);
  assert.match(dialog, /将创建工作区/);
  assert.match(dialog, /min-h-\[104px\].*flex-col items-center justify-center/);
  assert.match(dialog, /未连接任何远程主机/);
  assert.match(dialog, /<DropdownMenuItem disabled/);
  assert.match(dialog, /添加远程主机/);
  assert.match(dialog, /sshListConnections\(\)/);
  assert.match(dialog, /connections\.map\(connection/);
  assert.match(dialog, /onManageRemote\(connection\.id\)/);
  assert.match(dialog, /type="button" variant="secondary"[^]*onClick=\{\(\) => void chooseFolder\(\)\}/);
  assert.match(dialog, /onCreate\(folder, name\.trim\(\)\)/);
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

test("LaySoAI sponsor artwork is the first onboarding banner slide", () => {
  const banner = fs.readFileSync(path.join(root, "components/OnboardingBanner.tsx"), "utf8");
  const publicAsset = path.resolve(__dirname, "../public/onboarding/laysoai-sponsor.png");
  const firstSlide = banner.slice(banner.indexOf("ONBOARDING_BANNER_SLIDES"), banner.indexOf('id: "workspace"'));
  assert.ok(firstSlide.indexOf('id: "laysoai"') < firstSlide.indexOf('image: "/onboarding/laysoai-sponsor.png"'));
  assert.ok(firstSlide.indexOf('id: "laysoai"') >= 0);
  assert.ok(fs.statSync(publicAsset).size > 100_000);
  assert.match(banner, /slide\.id !== "laysoai"/);
});
