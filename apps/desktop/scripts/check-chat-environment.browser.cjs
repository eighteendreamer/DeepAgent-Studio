const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require(process.env.TERMINAL_PLAYWRIGHT || "playwright");

async function main() {
  const { createServer } = await import("vite");
  const root = path.resolve(__dirname, "..");
  const server = await createServer({
    root, configFile: false, esbuild: { jsx: "automatic" },
    cacheDir: "node_modules/.vite-chat-environment",
    optimizeDeps: { entries: ["src/components/EnvironmentInfoMenu.tsx", "src/i18n.ts"] },
    server: { host: "127.0.0.1", port: 0, watch: null },
    plugins: [{
      name: "chat-environment-fixture",
      enforce: "pre",
      resolveId(id, importer) {
        if (id === "/fixture.tsx") return id;
        if (importer?.endsWith("EnvironmentInfoMenu.tsx")) {
          if (id.endsWith("/api")) return "\0ssh-fixture";
          if (id.endsWith("/GitBranchSubMenu")) return "\0git-fixture";
        }
      },
      load(id) {
        if (id === "\0ssh-fixture") return 'export async function sshListConnections() { return [{id:"test", name:"Test server"}]; }';
        if (id === "\0git-fixture") return "export const GitBranchSubMenu = () => null;";
        if (id === "/fixture.tsx") return `
          import React from "react";
          import { createRoot } from "react-dom/client";
          import "/src/i18n";
          import { EnvironmentInfoMenu } from "/src/components/EnvironmentInfoMenu";
          function Fixture() {
            const [selection, select] = React.useState(["remote", null]);
            return <EnvironmentInfoMenu gitStatus={null} messages={[]}
              envMode={selection[0]} selectedConnectionId={selection[1]}
              onEnvironmentChange={(mode, id) => select(window.selection = [mode, id])}>
              <button>Environment</button>
            </EnvironmentInfoMenu>;
          }
          createRoot(document.getElementById("root")).render(<Fixture />);
        `;
      },
    }],
  });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    const page = await browser.newPage();
    page.on("pageerror", error => console.error(error.message));
    await page.route("**/fixture.html", route => route.fulfill({
      contentType: "text/html",
      body: '<div id="root"></div><script type="module" src="/fixture.tsx"></script>',
    }));
    await page.addInitScript(() => {
      localStorage.setItem("envMode", "local");
    });
    await page.goto(server.resolvedUrls.local[0] + "fixture.html", { timeout: 120000 });
    const button = name => page.getByRole("button", { name });
    const remote = /远程模式|Remote mode/i;
    const local = /本地模式|Local mode/i;
    await button("Environment").click();
    await button(remote).click();
    await page.getByRole("menuitem", { name: local }).click();
    assert.deepEqual(await page.evaluate(() => window.selection), ["local", null]);
    await button(local).click();
    await button(remote).click();
    await page.getByRole("menuitem", { name: /Test server/ }).click();
    assert.deepEqual(await page.evaluate(() => window.selection), ["remote", "test"]);
    await button(/Test server/).waitFor();
    console.log("Chat environment selection passed");
  } finally {
    await browser?.close();
    await server.close();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
