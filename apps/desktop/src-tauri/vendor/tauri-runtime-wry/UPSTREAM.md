# Tauri runtime lifetime backport

This directory contains the published `tauri-runtime-wry` 2.12.5 sources and
licenses, with the `src/lib.rs` changes from Tauri PR #15411 applied unchanged:

- Source: https://github.com/tauri-apps/tauri/pull/15411
- Issue: https://github.com/tauri-apps/tauri/issues/15408
- Final PR commit: `1fce865fb915830d47eba2e70e2fdf9788549a14`
- Retrieved aggregate diff SHA-256:
  `bb7e9b230cc265c24669b065be8c0993ef5b1977cecf5506ea9d4b104b2da3bb`

The desktop workspace uses a Cargo path patch so the fix is reproducible and
works offline, without modifying the user's Cargo registry or updating the
rest of Tauri's dependency tree. No local business logic is added here.

## Why this is needed

In the published version, cloning `Context` also clones a Tao event-loop target
containing non-atomic `Rc` state. `Context` is declared `Send` and `Sync`, so
ordinary runtime/window handle clones on worker threads race these reference
counts. The target can be freed while the event loop is still using it.

The backport keeps the strong target reference on the runtime's owning thread.
Handles carry only an atomic `Weak` reference, upgraded on the main thread.
Display-handle requests are routed through the event loop. The upstream patch
also makes reply sends tolerate receivers disappearing during teardown.

`DispatcherMainThreadContext::window_target` changes from an owned Tao target
to `Weak<EventLoopWindowTarget<_>>`. DeepAgent does not consume that internal
API; its Tauri commands and frontend protocol are unchanged.

## Verification and removal

From `apps/desktop/src-tauri` on Windows:

```powershell
cargo run --offline --example runtime_handle_stress
cargo build --offline
```

The probe runs concurrent handle cloning and native runtime teardown without
opening application windows or accessing user data. It must run in a child
process because the unpatched version can abort with native memory corruption.
It is a regression probe, not a proof that every possible native crash is fixed.

Once a compatible official release includes this fix, upgrade and rerun the
probe and desktop acceptance, then remove the path patch and this directory.
Preserve both upstream license files while vendoring.
