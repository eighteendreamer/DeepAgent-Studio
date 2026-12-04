// Run from apps/desktop: node demos/follow-up-strip/build.cjs
const fs = require("node:fs");
const path = require("node:path");
const { createRequire } = require("node:module");
const { pathToFileURL } = require("node:url");
const desktop = path.resolve(__dirname, "../..");
const viteRequire = createRequire(require.resolve("vite/package.json", { paths: [desktop] }));

async function main() {
  const output = path.join(desktop, "../../target/follow-up-strip-preview");
  const bundle = viteRequire("esbuild").buildSync({
    entryPoints: [path.join(__dirname, "main.tsx")], outfile: "preview.js", bundle: true, write: false,
    format: "esm", platform: "browser", jsx: "automatic", minify: true,
    define: { "process.env.NODE_ENV": '"production"' },
  });
  const { default: config } = await import(pathToFileURL(path.join(desktop, "postcss.config.js")).href);
  const cssSource = path.join(desktop, "src/styles.css");
  const base = fs.readFileSync(cssSource, "utf8").replace(/^@import[^;]+;/gm, "");
  const css = (await require("postcss")(config.plugins).process(`${base}\n${fs.readFileSync(path.join(__dirname, "preview.css"), "utf8")}`, { from: cssSource })).css;
  const js = bundle.outputFiles.find(file => file.path.endsWith(".js")).text.replace(/<\/script/gi, "<\\/script");
  fs.mkdirSync(output, { recursive: true });
  fs.writeFileSync(path.join(output, "index.html"), `<!doctype html><html lang="zh-CN"><head><meta charset="UTF-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>发送队列 · Goal 样式预览</title><style>${css}</style></head><body><div id="root"></div><script type="module">${js}</script></body></html>`);
  console.log(path.join(output, "index.html"));
}
main().catch(error => { console.error(error); process.exitCode = 1; });
