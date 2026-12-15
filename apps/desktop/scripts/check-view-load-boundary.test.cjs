const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const { loadTypeScript } = require("./audit-workflow-contract.cjs");

test("root view failures expose a manual reload without automatically losing window state", () => {
  const { ViewLoadBoundary } = loadTypeScript("../src/components/ViewLoadBoundary.tsx", {
    "react-i18next": { useTranslation: () => ({ t: key => key }) },
    "./shadcn/button": { Button: "Button" },
  });
  const before = global.window;
  let reloads = 0;
  global.window = { location: { hash: "#window=canvas", reload: () => { reloads++; } } };
  try {
    const boundary = new ViewLoadBoundary({ children: "loaded view" });
    assert.equal(boundary.render(), "loaded view");
    boundary.state = ViewLoadBoundary.getDerivedStateFromError(new TypeError("Failed to fetch dynamically imported module"));
    let fallback = boundary.render();
    if (typeof fallback.type === "function") fallback = fallback.type(fallback.props);
    assert.equal(fallback.props.role, "alert");
    assert.equal(reloads, 0, "a module error must never force an automatic full-window reload");
    const children = [].concat(fallback.props.children);
    const button = children.find(child => child?.type === "Button");
    assert.ok(button, "offer a visible reload action instead of a blank canvas");
    button.props.onClick();
    assert.equal(reloads, 1);
    assert.equal(global.window.location.hash, "#window=canvas");
  } finally { global.window = before; }
});

test("a page can retry locally without reloading the workspace", () => {
  const { ViewLoadBoundary } = loadTypeScript("../src/components/ViewLoadBoundary.tsx", {
    "react-i18next": { useTranslation: () => ({ t: key => key }) },
    "./shadcn/button": { Button: "Button" },
  });
  const boundary = new ViewLoadBoundary({ children: "ready", local: true });
  boundary.state = { failed: true };
  boundary.setState = next => { boundary.state = next; };
  const fallback = boundary.render();
  fallback.props.retry();
  assert.equal(boundary.render(), "ready");
});

test("both lazy root views have the same recoverable loading boundary", () => {
  const main = fs.readFileSync(path.resolve(__dirname, "../src/main.tsx"), "utf8");
  assert.match(main, /<ViewLoadBoundary>[\s\S]*<Suspense[\s\S]*resolveRootView\(\)[\s\S]*<\/Suspense>[\s\S]*<\/ViewLoadBoundary>/);
});
