# DeepAgent Studio — Desktop UI

A Codex-style desktop UI for the DeepAgent runtime, built on **Tauri v2 + React +
TypeScript + Vite**.

## Layout (Codex-style)

```text
┌───────────────────────────────────────────────────────────┐
│  DeepAgent.Studio                      [⌘K]      [tauri]    │  top bar
├────────────┬───────────────────────────────┬──────────────┤
│ Sessions   │  Session title + id           │  Metrics     │
│ (sidebar)  │  Agent timeline (replayable)  │  (inspector) │
│            │                               │              │
└────────────┴───────────────────────────────┴──────────────┘
   ⌘K Command Palette · ⌘D Diff View · Approval Dialog overlays
```

- **Sidebar** — session list with relative time + active/ended badges.
- **Main** — the replayable Agent Timeline (icons, labels, durations) built from
  the append-only event log.
- **Inspector** — live session metrics (events, messages, tool calls, success
  rate, durations); toggle with the palette.
- **Command Palette** (⌘K / Ctrl+K) — fuzzy-filtered command list served by
  `app-core::commands`; arrow-key navigation, Enter to run.
- **Diff View** (⌘D / Ctrl+D) — side-by-side editor + unified diff computed by
  `app-core::diff` (real LCS diff in Rust, mirrored in TS for preview).
- **Approval Dialog** — high-risk tool gate: shows tool + args + reason with
  Approve/Reject (driven by the runtime's `WaitingApproval` state).

## Architecture

The UI talks to the Rust kernel through a thin contract:

```text
React (api.ts)  ──invoke──▶  Tauri commands (src-tauri)  ──▶  deepagent-app-core::AppService  ──▶  kernel
```

`deepagent-app-core` exposes serializable DTOs, so the UI never depends on
kernel internals. When run outside Tauri (plain `vite dev` or the static build),
`api.ts` falls back to deterministic mock data so the UI is always runnable.

## Develop

```bash
pnpm install
pnpm dev          # browser preview with mock data (http://localhost:1420)
pnpm build        # type-check + production bundle (verified in CI)
pnpm tauri dev    # full desktop app (requires the Tauri toolchain + system webview)
```

## Paste MCP configuration

In Settings → MCP → Add Server, choose **Import JSON**, paste the configuration,
then choose **Fill in form**. Accepted shapes are `{ "mcpServers": { name: config } }`,
a named server map, or a single connection object. If a document contains multiple
servers, select one to edit. A single unnamed connection uses the name already in
the form; enter one before saving if it is blank.

Import fills the existing form without connecting or saving. Use **Test connection**
or **Save** afterwards. Arguments (including empty arguments), environment values,
working directory, HTTP headers and the optional response budget are retained.
Invalid JSON, unsupported transports and unknown or incorrectly typed fields are
rejected without replacing the current draft. Closing import clears its pasted text.

Run the importer and existing response-budget regressions with
`pnpm test:mcp-response-budget`.

### Local MCP startup and interrupted installs

Recognized `npx` launches (including `cmd.exe /d /c npx ...`) default to a
180-second startup deadline; other servers default to 30 seconds. Override the
deadline per server through the existing environment editor or imported JSON:

```json
"env": { "DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS": "240" }
```

The value must be an integer from 1 to 3600. Connection tests, background startup
and reconnects use the same policy. Existing runtime selection still prefers a
working local runtime before the internal fallback.

Implicit npx installations use the application's `cache/mcp-npx` directory.
Only a successfully initialized installation is reusable. Interrupted attempts
are discarded after process termination, and simultaneous connections lease
separate installations. This host cache policy is a local design using the
existing file-lock and staged-payload pattern; it is not an MCP protocol field.
Explicit `NPM_CONFIG_CACHE` values remain user-managed and are never deleted by
this mechanism. Existing shared npm caches are not modified or migrated.

## Build status

- ✅ Frontend builds (`pnpm build`: tsc typecheck + vite bundle).
- ✅ Interactive components: Command Palette (⌘K), Diff View (⌘D), Approval
  Dialog — wired to Tauri commands (`commands`, `compute_diff`) over
  `deepagent-app-core`.
- ⏳ `pnpm tauri dev`/`build` require the platform Tauri prerequisites
  (Rust + WebView2 on Windows / WebKitGTK on Linux / WKWebView on macOS). A
  placeholder icon ships at `src-tauri/icons/icon.png`; replace it with real
  multi-resolution icons (`pnpm tauri icon`) before distribution. The
  `src-tauri` crate is intentionally outside the Cargo workspace so the kernel
  workspace stays lean.
