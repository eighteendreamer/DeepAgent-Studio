# Third-Party Notices

This file records third-party material redistributed as part of DeepAgent
Studio, together with the license each item is redistributed under.

Rust and Node dependencies are declared in `Cargo.toml` / `package.json` and
resolved by their package managers; their notices are not duplicated here.
This file covers material **copied into this repository** and shipped inside the
application bundle, where the redistribution obligation is ours.

## Arc UI Resizable Panels

`apps/desktop/src/components/arc/` contains the free Resizable Panels component,
its CSS Module and motion tokens from Arc UI, retrieved on 2026-11-24:

- https://uiarc.dev/r/resizable-panels.json
- https://uiarc.dev/r/arc-motion-tokens.json

Arc declares its free components MIT licensed at https://uiarc.dev/llms.txt.
The license and upstream attribution are retained in
`apps/desktop/src/components/arc/LICENSE`. Local adaptations add controlled
collapse and responsive overlays, map colors to DeepAgent theme tokens, and
use the existing `framer-motion` dependency.

## Bundled plugins

Plugins under `apps/desktop/src-tauri/resources/plugins/` ship inside the
application. Every one of them must be classified in
`apps/desktop/src-tauri/bundled-plugins.json` as either first-party or
third-party, and `apps/desktop/scripts/check-plugin-licenses.cjs` enforces that
each third-party entry keeps its license file in-tree and appears in the table
below. An unclassified plugin fails CI.

| Plugin | Upstream | Version | License | License file | Content hash |
| --- | --- | --- | --- | --- | --- |
| `rea` | https://github.com/morluto/rea | Wrapper 0.1.0 / REA 6.4.0 | MIT runtime; Apache-2.0 wrapper | `resources/plugins/rea/LICENSE-REA`, `LICENSE` | `sha256:626043c621490efcaf9ca6fb90c5345cf6734ec819a47efdc73f93dc846aa9ec` |
| `superpowers` | https://github.com/obra/superpowers | 5.1.3 | MIT | `resources/plugins/superpowers/LICENSE` | `sha256:185371a2eccc4d17f72186fa0bc339cd77318cdaf8eb84a990427055c2b73aa8` |
| `wedecode` | https://gitee.com/xiaoshangongzuoshi/wxapkg | 0.9.1 | GPL-3.0-or-later | `resources/plugins/wedecode/LICENSE` | `sha256:a1552075c3f819c35653e9abd230009945fd1dd55ca01b0a5c67b26e5551fff4` |

The Superpowers composer icon was restored from the locally installed 5.0.7
bundle under the same retained MIT license; its skills remain at 5.1.3.

WEDecode's source digest covers a canonical LF checkout. Its tracked source tree
is unchanged from the previous hash record (`c568f977`); only checkout line
endings are now fixed across platforms. This does not resolve the corresponding
source item below.

REA's manifest, MCP configuration, original Skill and icon are maintained in the
bundled resource directory. Its Windows x64 `runtime.zip` and metadata are
generated from `plugins/rea/runtime/package-lock.json` by the existing packager;
they are not committed. The recorded directory hash excludes these two generated
files and covers the wrapper and retained notices. Build preparation verifies
the generated ZIP digest and locked inputs; rebuilding checks npm integrity and
the published Windows native artifact. The payload retains upstream and
dependency license files. The resource directory also keeps `LICENSE-REA`,
`REA-THIRD_PARTY_NOTICES.md` and `DEPENDENCY_NOTICES.json`.

### Open compliance item: `wedecode` corresponding source

`wedecode` is redistributed under GPL-3.0-or-later and its plugin directory
contains `runtime.zip` (~29 MB) in addition to the manifest and command
definition. GPL-3.0 §6 requires that whoever conveys object code also convey
the machine-readable **Corresponding Source**, through one of the routes §6a–§6e
allows — most practically §6d, offering equivalent access to the source from the
same place the object code is offered.

The license text is now shipped alongside the plugin, which satisfies §4/§5.
The Corresponding Source obligation is **not yet resolved** and needs a decision:

1. **Verify what `runtime.zip` contains.** If it is unmodified upstream
   published output, §6d can be satisfied by pointing at the upstream release
   next to the bundled artifact. If it was rebuilt or modified here, the
   modifications must be published and marked per §5a.
2. **Choose a route.** Either ship/point at the Corresponding Source, or stop
   conveying the object code — for example by downloading the runtime on first
   use instead of bundling it, which removes the conveyance entirely.
3. **Check aggregation.** GPL-3.0 §5 treats separate, independent works stored
   on one medium as an "aggregate", which does not extend the GPL to the rest of
   the bundle. Whether the plugin qualifies as an aggregate here depends on how
   the application invokes it and warrants review rather than assumption.

Until this is settled, treat `wedecode` as a known open item rather than a
cleared dependency.

## Vendored source

| File | Upstream | License |
| --- | --- | --- |
| `apps/desktop/src/splash/StrokeText.tsx` | https://github.com/DavidHDev/react-bits (`src/ts-tailwind/TextAnimations/StrokeText/StrokeText.tsx`) | MIT + Commons Clause License Condition v1.0, Copyright (c) 2026 David Haz |

`StrokeText.tsx` is used as part of the application (the startup splash) and
keeps the upstream copyright and permission notice in its file header. The
Commons Clause forbids selling, sublicensing or redistributing the component
itself, alone or as a port, so it must not be republished as a standalone
component or in a component library.

## Computer Control / Cua Driver

The `computer-control` plugin is an Apache-2.0 DeepAgent wrapper with the Cua
MIT license notice retained in `resources/plugins/computer-control/LICENSE-CUA`.
Cua Driver `0.69.0+deepagent.p2.1` is downloaded on demand from the reviewed
[DeepAgent release](https://github.com/eighteendreamer/DeepAgent-Studio/releases/tag/cua-driver-deepagent-v0.69.0-p2.1),
built from upstream revision `4faf963cb8744a104d920ad1a822a13d02a219d3` and the
recorded DeepAgent patches. The resource registry pins
the ZIP and installed file SHA-256 values. No Driver binary, Spaces, Bench,
optional perception extension or model artifact is bundled in the installer.
Source and license: https://github.com/trycua/cua/tree/4faf963cb8744a104d920ad1a822a13d02a219d3

Plugin source content hash: `sha256:f50a255a34997c41d3d4f1579b44ccc8dfbcb5aaccdb5b9084160a4ee1cad37e`.

## Reference material

`借鉴/` holds upstream projects consulted during development. It is a reference
tree, not a source of redistributed code, and nothing under it ships in the
application bundle. In particular `借鉴/claude-code` is Anthropic's repository
under "All rights reserved" and Anthropic's Commercial Terms of Service: its
plugins grant no redistribution right and must not be copied into
`resources/plugins/`. They can be offered as a marketplace source that the user
installs from, which is how Claude Code distributes them itself.
