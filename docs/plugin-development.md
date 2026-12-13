# DeepAgent Studio Plugin Development

This guide describes the package format used by built-in and installed plugins. Put the manifest, skills, MCP configuration, settings schema, executable files, and other assets in one plugin directory. Install that directory or a ZIP through **Settings → Plugins → Install**. The host scans the package, asks for the existing risk confirmation when needed, imports its manifest into the plugin catalog, and uses the plugin's enabled state to publish or withdraw its capabilities.

The runnable example is [`examples/plugins/contract-demo`](../examples/plugins/contract-demo). It declares a Skill, a stdio MCP server, a settings page, and a managed resource. The AppCore integration test installs the package into a temporary plugin root and exercises settings persistence, MCP discovery and invocation, disable, restart, re-enable, and uninstall.

## Package layout

```text
contract-demo/
├── .codex-plugin/
│   └── plugin.json
├── .mcp.json
├── settings.json
├── mcp/
│   └── server.cjs
└── skills/
    └── contract-demo/
        └── SKILL.md
```

`plugin.json` is the source of plugin metadata. Standard fields such as `skills`, `mcpServers`, `hooks`, `commands`, `agents`, and `outputStyles` keep their existing meaning. DAS-specific host contributions are declared under `extensions["com.deepagent.studio"]` with contract version `1`.

```json
{
  "name": "contract-demo",
  "version": "1.0.0",
  "description": "Example plugin",
  "skills": "skills",
  "mcpServers": ".mcp.json",
  "extensions": {
    "com.deepagent.studio": {
      "version": 1,
      "contributions": [
        {
          "kind": "page",
          "id": "preferences",
          "title": "Contract Demo",
          "placement": "settings",
          "entry": { "kind": "settings_schema", "path": "./settings.json" }
        },
        {
          "kind": "download_resource",
          "id": "sample-license",
          "title": "Sample license resource",
          "version": "1.0.0",
          "artifacts": [
            {
              "platform": "windows-x64",
              "url": "https://example.com/immutable-resource.zip",
              "sha256": "<64 lowercase hexadecimal characters>",
              "archive": "zip",
              "sizeBytes": 1234,
              "probe": "bin/resource.exe"
            }
          ]
        }
      ]
    }
  }
}
```

The resource URL above is illustrative. Use a real immutable HTTPS release URL and its exact SHA-256 and byte length in an installed plugin. A `zip` resource declares a relative `probe` path inside the extracted archive. A `raw` resource probe must match the downloaded file name. The host chooses the installation directory. The package cannot select an arbitrary host path or run an installation command.

## MCP tools

Declare an MCP server in `.mcp.json`, then reference package files through the existing `${PLUGIN_ROOT}` and `${PLUGIN_DATA}` placeholders. The host starts declared MCP processes only while the plugin is enabled and all dependencies are available.

```json
{
  "mcpServers": {
    "contract-demo": {
      "type": "stdio",
      "command": "node",
      "args": ["${PLUGIN_ROOT}/mcp/server.cjs"],
      "cwd": "${PLUGIN_ROOT}"
    }
  }
}
```

The model receives the server's tools through the existing MCP registry. The tool catalog records the MCP server and owning plugin as provenance. Network permissions and tool approvals continue to come from the host policy.

## Settings pages

A `settings_schema` page is rendered by the host's generic settings form. It does not load JavaScript or HTML from the package. The schema file must be a contained `./` path in the plugin directory and no larger than 1 MiB.

The supported form schema is a JSON object with `properties` and `additionalProperties: false`. It accepts up to 64 fields of type `string`, `boolean`, `number`, or `integer`. A field may include `title`, `description`, `default`, string `minLength`/`maxLength`, numeric `minimum`/`maximum`, or a bounded `enum`. Required field names must refer to declared properties. Settings values are limited to 64 KiB, validated again when saved, and stored in the host SQLite plugin catalog under the plugin and contribution IDs.

Example:

```json
{
  "type": "object",
  "title": "Contract Demo Settings",
  "additionalProperties": false,
  "properties": {
    "workspace_label": {
      "type": "string",
      "title": "Workspace label",
      "default": "Demo workspace",
      "minLength": 1,
      "maxLength": 80
    },
    "response_style": {
      "type": "string",
      "enum": ["concise", "detailed"],
      "default": "concise"
    }
  },
  "required": ["workspace_label", "response_style"]
}
```

The host owns the settings UI and storage contract. Plugin MCP processes do not automatically receive these values as environment variables. A plugin that needs settings during execution must use a host-supported integration. The current MCP manifest protocol does not yet provide a settings-value injection field.

## Pages in the More menu

Set `"placement": "more_menu"` on a page to open it in the main workspace from the left navigation’s **More** menu. It accepts `settings_schema` and registered `host_component` bindings. The [example manifest](../examples/plugins/contract-demo/.codex-plugin/plugin.json) declares one page per placement. Each page has its own ID and saved schema values.

## Enablement and lifecycle

Installed personal plugins are enabled by default. Enabling a plugin makes its declared Skill roots, MCP configuration, hooks, commands, agents, pages, and resource entries available through the existing host registries. Disabling it withdraws those entries, hides its pages and resources, stops its owned MCP connections, and prevents old MCP tool or Skill snapshots from being invoked. Settings values remain in the catalog while disabled and are removed on uninstall with the plugin's catalog record. Runtime files are removed by the existing install ledger when uninstall is requested.

The model-facing tool catalog distinguishes MCP tools by server and owning plugin. To make provenance visible, inspect the tool catalog returned by the Harness or app-server after enabling the example. The fixture verifies the Rust `ToolProvenance::Mcp` owner and invokes the discovered MCP adapter directly.

## Validation and common errors

The host rejects unsupported extension versions, unknown contribution fields, duplicate IDs of the same kind, malformed settings schemas, missing or escaping settings paths, invalid download metadata, and invalid settings values. Representative diagnostics include:

```text
extensions.com.deepagent.studio: unsupported contribution version 2
extensions.com.deepagent.studio: settings schema must exist inside the plugin package
extensions.com.deepagent.studio: plugin setting 'response_style' is outside its allowed values
```

Host bindings are references to implementations already compiled into the host. External packages cannot create arbitrary native host tools or React pages by declaring a binding. Use standard MCP tools and `settings_schema` for package-provided capabilities that the host supports generically.

## Run the example acceptance test

From the repository root:

```powershell
$env:CARGO_BUILD_JOBS = '1'
cargo test -p deepagent-app-core --offline --test plugin_real_fixtures external_contract_demo_installs_projects_runs_and_uninstalls_as_one_plugin -- --nocapture
```

The MCP portion requires Node.js, which the desktop bundle's MCP process host also uses for Node-based plugin servers.
