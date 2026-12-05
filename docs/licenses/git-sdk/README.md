# Git SDK dependency notices

The production read-only Git boundary uses `git2` 0.21.0 and the pinned
`libgit2-sys` 0.18.8+1.9.7, with vendored libgit2 1.9.7.

- `git2` Rust bindings: MIT OR Apache-2.0; the upstream texts are included here.
- `libgit2-sys` binding package: MIT OR Apache-2.0.
- The bundled **libgit2 implementation has its own license**: GPL v2 with the
  linking exception in `libgit2-COPYING.txt`. The wrapper license does not
  replace this license.
- Transitive native dependencies, such as zlib, retain their own licenses.

Sources: [git2 0.21.0](https://crates.io/crates/git2/0.21.0),
[libgit2-sys](https://crates.io/crates/libgit2-sys/0.18.8+1.9.7),
[libgit2 1.9.7 COPYING](https://github.com/libgit2/libgit2/blob/v1.9.7/COPYING).

These notices document this migration's native library. Release packaging must
carry the applicable notices with distributed binaries; this phase does not
produce an installer or alter the desktop resource bundle.
