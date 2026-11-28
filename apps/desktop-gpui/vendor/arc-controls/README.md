# Compact Arc source controls

Source: [Arc-rs](https://github.com/eighteendreamer/Arc-rs/tree/994c81e01037181f8cf0800544b71c3219541d23/crates/arc-ui/src), pinned `994c81e01037181f8cf0800544b71c3219541d23`, MIT. Button, Select, SegmentedControl, ColorPicker and the contained Drawer have local presentation adaptations; other components remain direct Git dependencies. The upstream license is included in `LICENSE`.

This adaptation follows the original Tauri appearance page instead of imposing the Arc gallery's demo geometry on application settings:

- Button: 28/32/36 px sizes, 6 px corners, original adaptive press/label/loading motion. The empty image dropzone uses the same button as a full-surface hit target; image-overlay actions accept a contrasting foreground color.
- Select: 32 px trigger, 6 px corners, optional hidden redundant label, fixed field width. Retains Arc value roll, chevron, menu and checkmark transitions. Kit Positioner handles flipping/clamping; long lists scroll inside the popup. Option IDs use their actual values.
- SegmentedControl: compact 26 px segments, 6 px selection corners and 8 px track. Retains Arc shared-layout motion. An ordinary vertical wheel continues scrolling the page.
- ColorPicker: 32 px rectangular trigger with 22 px swatch and hex, matching `apps/desktop/src/components/shadcn/arc/color-picker.module.css`. The trigger stays in flow; the panel is deferred, end-aligned, flips/clamps within the viewport, closes on Escape/outside click and restores focus on Escape. It keeps Arc area/hue/alpha keyboard and drag behavior, format cycling, contrast and swatches. Parsing/color math comes directly from the pinned `arc-ui` module. A retained Kit Input adds the old editable color field with Enter/blur commit and invalid-value feedback. The original image preview opens a regular Kit Dialog; no Alert is used.

- Drawer: contained right panel with caller-supplied header/body and colors, no overlay, shadow or gallery corner radius. Reuses pinned ArcPresence, smooth/snappy springs and upstream `drawer_pan_offset`, `drawer_should_dismiss`, `drawer_exit_opacity`. Retains closing content and supports header dragging, fling dismissal, Escape/outside click, initial focus and focus restoration. Unlike upstream it focuses only when opening, so body controls retain focus. The caller supplies its container width (the Skills page uses 560 px, or full width below 720 px).

The application owns settings and persistence in its existing Theme Controller. This crate owns presentation and ephemeral component state only. Its API and source changes are local adaptations, not claims about the upstream SDK. Upgrades require comparing adapted files against the pinned originals and rerunning application interaction and native-window checks.

The browser EyeDropper API has no equivalent in this pinned native picker; it remains unavailable. Exact browser blur and pixel-identical GPU composition are not asserted.
