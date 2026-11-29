# Arc-rs Resizable panels integration

Source: [Arc-rs Resizable panels](https://github.com/eighteendreamer/Arc-rs/blob/ef516f09ab6a0d0b60285feb7a48fbff74786e52/crates/arc-ui/src/disclosure/resizable_panels.rs).
Pinned upstream commit: `ef516f09ab6a0d0b60285feb7a48fbff74786e52`.

The extracted panel code retains that source baseline. Its `arc-motion` and
`arc-tokens` dependencies now use crates.io `=0.1.0`, the same published packages
resolved by the application's `arc-gpui` facade. Cargo.lock contains one registry
instance of each; there is no Arc Git dependency. The splitter does not require
the facade's UI/flow modules. No panel implementation was replaced by the gallery
demo. Both-axis interaction regression checks remain required.

This is the MIT component extracted from Arc-rs, using its original `arc-motion`
spring engine and `arc-tokens`. It is separate from application pages.
Local adaptations add vertical/full-container layout, externally retained state,
programmatic collapse/restore, and pixel-sized side panes. Horizontal and vertical
splits use the same interaction implementation. Content and product colors remain
owned by DeepAgent Studio. No runtime, SSH, terminal or workflow logic lives here.

Retain the accompanying LICENSE when redistributing.

Files: `geometry.rs` keeps Arc's rubber-band/collapse math; `panel.rs` is the pane
configuration; `state.rs` owns all sizes and collapse state; `view.rs` retains the
upstream gesture/render flow and spring calls. Local fixes make the full 13px
band receive input above nested scrolling content, use native double-click counts,
limit keyboard handling to the focused splitter, and seed a live drag into the
spring channel before release. These are integration changes, not upstream APIs.
Initially collapsed pixel panes seed their first restore size from configuration;
double-click reset excludes hidden panes from space allocation and retains their
configured restore extent.

The app tests cover both axes, interrupted springs, grip growth, rubber-band
release, drag collapse/restore, keyboard steps, and double-click reset. Build
checks and tests should use the desktop GPUI workspace's `--workspace` flag.

DeepAgent intentionally removes all edge restore tabs. Collapsed panes reopen
through the host buttons or focused splitter keyboard actions, using the same
retained state and spring engine. No pane starts expanded unless its caller
explicitly configures that default.
