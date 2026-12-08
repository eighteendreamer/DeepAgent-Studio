# Context Surface P0 Baseline

This baseline is synthetic because session `ses_01a24afc28c673d39a0fcdd9ff49d48b`
is not present in the checked-out DeepAgent Studio event store. Codex session
records are not used as a substitute.

The baseline freezes current behavior before P1/P2 changes:

- `tool_result_budget` applies an execution-result budget and persists an
  oversized result before returning a model-visible preview.
- `prune_stale_tool_results` is a pressure/recovery operation on the live
  native Responses surface and persists a `ContextSurfacePatched` event.
- `micro_compact_tool_results` runs during compaction and records the existing
  compaction boundary semantics.
- Native `FunctionCall` and `FunctionCallOutput` items remain adjacent and
  replay must produce the same visible surface after reopening a session.
- A cancelled fixture has no committed `ToolCallCompleted`; a retry fixture
  has exactly one committed completion for the same call id.

The P0 tests intentionally assert the current head-biased tool preview. P2 may
replace that assertion when the unified `ToolResultSurface` is introduced.
