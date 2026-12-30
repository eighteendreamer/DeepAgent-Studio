import { fileURLToPath } from "node:url";
import { rmSync } from "node:fs";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { feedbackRelay } from "./scripts/feedback-relay";
import { fileViewerRenderers } from "@file-viewer/vite-plugin";

// fileViewerRenderers injects its renderer-registration script into every HTML
// entry. The startup splash never previews files, so strip that script there to
// keep its first paint independent of the main app.
function stripFileViewerFromUtilityWindows(): Plugin {
  return {
    name: "deepagent:strip-file-viewer-from-utility-windows",
    transformIndexHtml: {
      order: "pre",
      handler(html, ctx) {
        if (!/\/(splash|pet|tray)\.html$/.test(ctx.filename.replace(/\\/g, "/"))) return html;
        return html.replace(/<script[^>]*src="[^"]*file-viewer[^"]*"[^>]*><\/script>\s*/g, "");
      },
    },
  };
}

function removeDevFileViewerAssetsForBuild(command: "build" | "serve"): Plugin {
  return {
    name: "deepagent:remove-dev-file-viewer-assets-for-build",
    apply: "build",
    buildStart() {
      if (command !== "build") return;
      // `predev` materializes the viewer tree under public/ for the dev
      // server. Vite copies public/ verbatim during a production build, so
      // remove that dev-only tree before the plugin copies the selected set.
      rmSync(fileURLToPath(new URL("./public/file-viewer", import.meta.url)), {
        recursive: true,
        force: true,
      });
    },
  };
}

// Tauri expects a fixed dev port and a relative base for the bundled assets.
export default defineConfig(({ command }) => ({
  plugins: [
    react(),
    feedbackRelay(),
    // The plugin copies the selected renderer assets for both dev and build.
    // Keeping this in one place avoids relying on the CLI shipped by a full
    // viewer package that is intentionally absent from the reduced bundle.
    // Keep the offline previewer focused on the formats used by the desktop
    // workbench. The full preset also copies CAD, Typst, 3D, EDA, Draw.io and
    // other large WASM/vendor trees into the app bundle.
    fileViewerRenderers({
      copyAssets: true,
      autoPresets: false,
      formats: [
        "pdf",
        "doc",
        "docx",
        "xls",
        "xlsx",
        "ppt",
        "pptx",
        "csv",
        "tsv",
        "text",
        "image",
        "media",
      ],
    }),
    stripFileViewerFromUtilityWindows(),
    removeDevFileViewerAssetsForBuild(command),
  ],
  resolve: {
    alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
  },
  base: "./",
  // Standalone preview servers otherwise share node_modules/.vite and can
  // replace dependencies still referenced by the live multi-window desktop.
  cacheDir: fileURLToPath(new URL("./node_modules/.vite-desktop", import.meta.url)),
  // The pet can be opened after the main WebView has already started. Prepare
  // its exclusive dependency with the first optimization pass.
  optimizeDeps: { include: ["@base-ui/react/context-menu"] },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      // File Viewer copies renderer assets into public/vendor and public/wasm.
      // They are static deployment files outside the module graph. Watching
      // them on Windows can fail with EBUSY while the plugin is copying them.
      // Rust sources, bundled skills and Cargo outputs have their own watcher.
      // Watching those trees here can fail on Windows and does not serve HMR.
      ignored: [
        "**/public/file-viewer/**",
        "**/public/vendor/**",
        "**/public/wasm/**",
        "**/src-tauri/**",
        "**/target/**",
      ],
    },
  },
  build: {
    target: "es2020",
    outDir: "dist",
    emptyOutDir: true,
    rollupOptions: {
      // splash.html is the startup splash window (tauri.conf.json "splashscreen").
      // The splash can start before React or the workspace modules load.
      input: {
        main: fileURLToPath(new URL("./index.html", import.meta.url)),
        splash: fileURLToPath(new URL("./splash.html", import.meta.url)),
        pet: fileURLToPath(new URL("./pet.html", import.meta.url)),
        tray: fileURLToPath(new URL("./tray.html", import.meta.url)),
      },
      output: {
        // [extname] includes the dot only when an extension exists. A trailing
        // dot on LICENSE or NOTICE makes the file unreadable by Tauri on Windows.
        assetFileNames: "assets/[name]-[hash][extname]",
        // Pin the libraries both windows share into their own chunks. Without
        // this, Rollup folds React into whichever file-viewer renderer chunk
        // first claims it, and any entry that imports React then statically
        // loads every renderer chunk.
        manualChunks(id: string) {
          const normalized = id.replace(/\\/g, "/");
          if (/\/node_modules\/(\.pnpm\/[^/]+\/node_modules\/)?(react|react-dom|scheduler)\//.test(normalized)) {
            return "vendor-react";
          }
          if (/\/node_modules\/(\.pnpm\/[^/]+\/node_modules\/)?gsap\//.test(normalized)) {
            return "vendor-gsap";
          }
          if (/\/node_modules\/(\.pnpm\/[^/]+\/node_modules\/)?@tauri-apps\/api\//.test(normalized)) {
            return "vendor-tauri";
          }
          return undefined;
        },
      },
    },
  },
}));
