const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const root = path.resolve(__dirname, "../src");
const sidebar = fs.readFileSync(path.join(root, "components/Sidebar.tsx"), "utf8");
const zh = JSON.parse(fs.readFileSync(path.join(root, "locales/zh.json"), "utf8"));
const en = JSON.parse(fs.readFileSync(path.join(root, "locales/en.json"), "utf8"));
const start = sidebar.indexOf('<DropdownMenuContent align="end" className="w-60 p-1.5">');
const end = sidebar.indexOf("</DropdownMenuContent>", start);
const menu = sidebar.slice(start, end);

test("new-project menu distinguishes creating and adding folders without changing their actions", () => {
  assert.notEqual(start, -1);
  assert.ok(menu.includes('onSelect={() => onCreateProject()}'));
  assert.ok(menu.includes('onSelect={() => onAddProject()}'));
  assert.match(menu, /<FolderPlus className="size-4"\s*\/>/);
  assert.match(menu, /<FolderOpen className="size-4"\s*\/>/);
  assert.ok(menu.includes('t("sidebar.newBlankProjectDescription")'));
  assert.ok(menu.includes('t("sidebar.useExistingFolderDescription")'));
  for (const locale of [zh.sidebar, en.sidebar]) {
    assert.ok(locale.newBlankProjectDescription);
    assert.ok(locale.useExistingFolderDescription);
  }
});
