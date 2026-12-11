# Contract Demo Plugin

This external-package example declares one Skill, one stdio MCP tool, a generic settings form, and a managed download resource. The manifest is the package's source of metadata and capabilities.

Install this directory through **Settings → Plugins → Install**. The host scans and installs it into the personal plugin root. Enablement publishes all four contributions through the same plugin lifecycle used by built-in packages.

The tool returns a static marker to demonstrate MCP discovery and provenance. The settings page demonstrates host-rendered and persisted settings. This example deliberately does not claim that settings are injected into the MCP subprocess because the current MCP manifest contract has no such binding.

See [`docs/plugin-development.md`](../../../docs/plugin-development.md) for the schema, lifecycle, resource fields, validation limits, and acceptance command.
