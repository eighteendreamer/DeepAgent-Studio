const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const root = path.resolve(__dirname, "../src");
const sidebar = fs.readFileSync(path.join(root, "components/Sidebar.tsx"), "utf8");
const zh = JSON.parse(fs.readFileSync(path.join(root, "locales/zh.json"), "utf8"));
const en = JSON.parse(fs.readFileSync(path.join(root, "locales/en.json"), "utf8"));
test("new-project modal keeps both choices compact and preserves their actions", () => {
  assert.match(sidebar, /<Dialog open={isNewProjectMenuOpen} onOpenChange={setIsNewProjectMenuOpen}>/);
  assert.match(sidebar, /w-\[min\(92vw,22rem\)\]/);
  assert.match(sidebar, /h-10 min-h-10/);
  assert.doesNotMatch(sidebar, /newBlankProjectDescription|useExistingFolderDescription/);
  assert.ok(sidebar.includes("onCreateProject();"));
  assert.ok(sidebar.includes("onAddProject();"));
  assert.match(sidebar, /<FolderPlus aria-hidden="true" className="size-4 shrink-0 text-text-secondary"\s*\/>/);
  assert.match(sidebar, /<FolderOpen aria-hidden="true" className="size-4 shrink-0 text-text-secondary"\s*\/>/);
  for (const locale of [zh.sidebar, en.sidebar]) {
    assert.ok(locale.newProject);
    assert.ok(locale.newBlankProject);
    assert.ok(locale.useExistingFolder);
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
