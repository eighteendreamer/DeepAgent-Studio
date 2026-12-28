const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const root = path.resolve(__dirname, "..");
const sideChat = fs.readFileSync(path.join(root, "src/components/plugins/SideChatPlugin.tsx"), "utf8");
const workbench = fs.readFileSync(path.join(root, "src/components/RightSidebarWorkbench.tsx"), "utf8");
const styles = fs.readFileSync(path.join(root, "src/styles.css"), "utf8");

test("side chat content has a bounded responsive measure", () => {
  assert.equal((sideChat.match(/side-chat-content-width/g) || []).length, 3);
  assert.match(styles, /\.side-chat-content-width\s*\{[\s\S]*?width:\s*min\(100%,\s*752px\)/);
});

test("workbench keeps the original drag boundary and responsive overlay", () => {
  assert.match(workbench, /overlayBelow=\{MIN_CHAT_WIDTH \+ sidebarMinWidth\}/);
  assert.doesNotMatch(workbench, /CHAT_MAX_WIDTH|CHAT_RESPONSIVE_BUFFER|maxSize=\{activeTab\?\.type === "chat"/);
});
