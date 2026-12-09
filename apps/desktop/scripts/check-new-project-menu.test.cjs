const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const root = path.resolve(__dirname, "../src");
const sidebar = fs.readFileSync(path.join(root, "components/Sidebar.tsx"), "utf8");
const zh = JSON.parse(fs.readFileSync(path.join(root, "locales/zh.json"), "utf8"));
const en = JSON.parse(fs.readFileSync(path.join(root, "locales/en.json"), "utf8"));
test("new-project modal distinguishes creating and adding folders without changing their actions", () => {
  assert.match(sidebar, /<Dialog open={isNewProjectMenuOpen} onOpenChange={setIsNewProjectMenuOpen}>/);
  assert.ok(sidebar.includes("onCreateProject();"));
  assert.ok(sidebar.includes("onAddProject();"));
  assert.match(sidebar, /<FolderPlus className="size-4"\s*\/>/);
  assert.match(sidebar, /<FolderOpen className="size-4"\s*\/>/);
  assert.ok(sidebar.includes('t("sidebar.newBlankProjectDescription")'));
  assert.ok(sidebar.includes('t("sidebar.useExistingFolderDescription")'));
  for (const locale of [zh.sidebar, en.sidebar]) {
    assert.ok(locale.newBlankProjectDescription);
    assert.ok(locale.useExistingFolderDescription);
  }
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
