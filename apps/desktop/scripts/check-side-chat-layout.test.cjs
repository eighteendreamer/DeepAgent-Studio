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
  assert.match(styles, /\.side-chat-content-width\s*\{[\s\S]*?width:\s*min\(80%,\s*752px\)/);
  assert.match(styles, /@media \(max-width: 560px\)[\s\S]*?\.side-chat-content-width \{ width: 100%; \}/);
});

test("narrow workbench overlays before the conversation is squeezed", () => {
  assert.match(workbench, /CHAT_RESPONSIVE_BUFFER\s*=\s*80/);
  assert.match(workbench, /overlayBelow=\{MIN_CHAT_WIDTH \+ sidebarMinWidth \+ \(activeTab\?\.type === "chat" \? CHAT_RESPONSIVE_BUFFER : 0\)\}/);
  assert.match(workbench, /maxSize=\{activeTab\?\.type === "chat" \? CHAT_MAX_WIDTH : undefined\}/);
});
