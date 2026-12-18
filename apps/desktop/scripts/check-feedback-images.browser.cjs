// Exercise the real form with synthetic screenshots and an in-memory transport.
const assert = require("node:assert/strict");
const path = require("node:path");
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || "playwright");

async function main() {
  const root = path.resolve(__dirname, "..");
  const { createServer } = await import("vite");
  const { default: react } = await import("@vitejs/plugin-react");
  const server = await createServer({
    root, configFile: false, envFile: false, cacheDir: path.join(root, "node_modules/.vite-feedback-images"),
    define: { "import.meta.env.VITE_FEEDBACK_URL": JSON.stringify("http://127.0.0.1:18787/api/v1/feedback") },
    plugins: [react(), {
      name: "feedback-fixture",
      resolveId(id) { if (id === "/feedback-fixture.js") return id; },
      load(id) {
        if (id === "/feedback-fixture.js") return `
          import React from "react";
          import { createRoot } from "react-dom/client";
          import "/src/styles.css";
          import "/src/i18n.ts";
          import FeedbackDialog from "/src/components/feedback/FeedbackDialog.tsx";
          createRoot(document.getElementById("root")).render(React.createElement(FeedbackDialog,
            {request:{session:null},sessions:[],close(){}}));
        `;
      },
    }], optimizeDeps: { entries: ["src/components/feedback/FeedbackDialog.tsx","src/i18n.ts"], include: ["react-dom/client"] },
    server: { host: "127.0.0.1", port: 0, watch: null },
  });
  let browser;
  try {
    await server.listen();
    browser = await chromium.launch({ channel: process.platform === "win32" ? "msedge" : undefined });
    const page = await browser.newPage({ reducedMotion: "reduce" });
    const errors = [];
    page.on("pageerror", error => { errors.push(error.message); console.error(error.message); });
    page.setDefaultTimeout(15000);
    const origin = server.resolvedUrls.local[0];
    await page.route("**/*", route => {
      const url = route.request().url();
      if (!url.startsWith(origin)) return route.abort();
      if (url !== origin + "__feedback-images") return route.continue();
      return route.fulfill({ contentType: "text/html", body: `<!doctype html><html><body>
        <div id="root"></div><script type="module">
        import runtime from "/@react-refresh";
        runtime.injectIntoGlobalHook(window);
        window.$RefreshReg$ = () => {}; window.$RefreshSig$ = () => type => type;
        window.__vite_plugin_react_preamble_installed__ = true;
        await import("/feedback-fixture.js");
        window.sent = [];
        window.fetch = async (url, init) => {
          const headers = {"X-Feedback-Mode":"local-simulation"};
          if (init.method === "OPTIONS") return new Response(null,{headers});
          window.sent.push(init.body);
          return Response.json({error:"upload"}, {status:502,headers});
        };
        </script></body></html>` });
    });
    await page.goto(origin + "__feedback-images");
    const field = page.locator("[data-feedback-dialog] textarea");
    await field.waitFor();
    await field.fill("local fixture");
    const initial = await field.evaluate(async textarea => {
      const NativeWorker = window.Worker;
      window.encoders = 0;
      window.Worker = class extends NativeWorker {
        constructor(...args) {
          super(...args);
          window.encoders++;
        }
      };
      const canvas = document.createElement("canvas");
      canvas.width = 3840;
      canvas.height = 2160;
      const ctx = canvas.getContext("2d");
      ctx.fillStyle = "#173341";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.font = "24px monospace";
      ctx.fillStyle = "white";
      for (let i = 0; i < 60; i++) {
        ctx.fillText("Example " + i + "   Workspace / Settings", 50, 60 + i * 34);
        ctx.fillText("Console log " + i + "   Sample message", 800, 60 + i * 34);
      }
      const png = () => new Promise(resolve => canvas.toBlob(resolve, "image/png"));
      const large = await png();
      window.sample = large;
      canvas.width = canvas.height = 32;
      const small = await png();
      const clipboardData = new DataTransfer();
      for (const img of [large,small]) clipboardData.items.add(new File([img],"private.png",{type:img.type}));
      textarea.dispatchEvent(new ClipboardEvent("paste",{bubbles:true, clipboardData}));
      return [large.size,small.size];
    });
    assert.ok(initial[0] < 5 * 1024 * 1024);
    assert.deepEqual(await page.evaluate(() => [window.encoders, window.sent.length]), [1, 0],
      "pasting starts local compression, never a submission");
    const submit = page.locator("[data-feedback-submit]");
    await submit.click();
    await page.waitForFunction(() => window.sent.length === 1);
    const result = await page.evaluate(async () => {
      const [large, small] = window.sent[0].getAll("screenshot");
      const bitmap = await createImageBitmap(large);
      const dimensions = [bitmap.width, bitmap.height];
      bitmap.close();
      return { dimensions, sizes: [large.size,small.size], type:large.type, names:[large.name,small.name] };
    });
    console.log({initial, result});
    assert.ok(result.sizes[0] < initial[0] * 0.8);
    assert.equal(result.type,"image/webp");
    assert.deepEqual(result.dimensions,[2560,1440]);
    assert.equal(result.sizes[1],initial[1]);
    assert.deepEqual(result.names,["image-1","image-2"]);
    await submit.click();
    await page.waitForFunction(() => window.sent.length === 2);
    assert.ok(await page.evaluate(async () => {
      const [first,second] = window.sent;
      const digest = async form => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",
        await form.get("screenshot").arrayBuffer()))).join();
      return first.get("id") === second.get("id") && (await digest(first)) === (await digest(second));
    }));
    assert.equal(await page.evaluate(() => window.encoders), 1, "retry uses the prepared attachment");
    await page.locator("[data-feedback-dialog] textarea + div button.absolute").first().click();
    await page.evaluate(() => { window.Worker = class { constructor() { throw new Error("unavailable"); } }; });
    await page.locator("[data-feedback-dialog] input[type=file]").evaluate(input => {
      const data = new DataTransfer();
      data.items.add(new File([window.sample],"example.png",{type:"image/png"}));
      input.files = data.files;
      input.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await submit.click();
    await page.waitForFunction(() => window.sent.length === 3);
    assert.deepEqual(await page.evaluate(() => window.sent[2].getAll("screenshot").map(file => file.size)),
      [initial[1], initial[0]], "remove the old image and retain the replacement when compression is unavailable");
    assert.deepEqual(errors, []);
  } finally {
    await browser?.close();
    await server.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
