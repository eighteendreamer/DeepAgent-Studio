"""Verify locked SDK origins and regenerate reviewable runtime-only deltas.

Only reads the reference Git repositories; never modifies their working trees.
"""
from __future__ import annotations

import argparse
import difflib
import hashlib
import io
from pathlib import Path
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parent
SOURCES = {
    "async-openai": "e4daebb3ef3f4b89df9fbab5fb319bff077dcfce",
    "anthropic-sdk": "16dc3e424e7c5041bcc952ebb54d9ec4b2b1ced7",
}


def audit(name: str, source: Path) -> None:
    revision = SOURCES[name]
    subprocess.run(["git", "-C", str(source), "cat-file", "-e", revision], check=True)
    archive = subprocess.check_output(["git", "-C", str(source), "archive", revision])
    with tarfile.open(fileobj=io.BytesIO(archive)) as tree:
        upstream = {item.name: tree.extractfile(item).read().decode("utf-8")
                    for item in tree.getmembers() if item.isfile()
                    and (item.name.endswith((".rs", ".toml", ".md")) or item.name == "LICENSE")}
        # Git for Windows materializes symlinks as their link-target text.
        upstream.update({item.name: item.linkname for item in tree.getmembers() if item.issym()})
    diff = []
    changed = []
    count = 0
    for path in sorted((ROOT / name).rglob("*")):
        if not path.is_file():
            continue
        relative = path.relative_to(ROOT / name).as_posix()
        # Runtime snapshot only; artifacts and generated audit output are excluded.
        if not (relative.endswith((".rs", ".toml", ".md")) or relative == "LICENSE"):
            continue
        before = upstream[relative].replace("\r\n", "\n").splitlines(keepends=True)
        after = path.read_text(encoding="utf-8").replace("\r\n", "\n").splitlines(keepends=True)
        count += 1
        if before != after:
            changed.append(relative)
            diff.extend(difflib.unified_diff(before, after, f"a/{relative}", f"b/{relative}"))
    destination = ROOT / "patches" / f"{name}.patch"
    destination.parent.mkdir(exist_ok=True)
    destination.write_text("".join(diff), encoding="utf-8", newline="\n")
    print(f"{name} {revision}: {count} audited files; changed={','.join(changed)}")


def audit_eventsource(archive_path: Path) -> None:
    """Compare the stream dependency against the exact published crate, without network."""
    data = archive_path.read_bytes()
    expected = "74fef4569247a5f429d9156b9d0a2599914385dd189c539334c625d8099d90ab"
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError("eventsource-stream 0.2.3 archive checksum differs from the locked crate")
    with tarfile.open(fileobj=io.BytesIO(data)) as tree:
        original = {item.name.removeprefix("eventsource-stream-0.2.3/"): tree.extractfile(item).read().decode("utf-8")
                    for item in tree.getmembers() if item.isfile()}
    patch = []
    changed = []
    count = 0
    for path in sorted((ROOT / "eventsource-stream").rglob("*")):
        if not path.is_file() or path.name == "Cargo.lock":
            continue
        relative = path.relative_to(ROOT / "eventsource-stream").as_posix()
        if not (relative.endswith((".rs", ".toml", ".md"))):
            continue
        before = original["Cargo.toml.orig" if relative == "Cargo.toml" else relative].replace("\r\n", "\n").splitlines(keepends=True)
        after = path.read_text(encoding="utf-8").replace("\r\n", "\n").splitlines(keepends=True)
        count += 1
        if before != after:
            changed.append(relative)
            patch.extend(difflib.unified_diff(before, after, f"a/{relative}", f"b/{relative}"))
    (ROOT / "patches" / "eventsource-stream.patch").write_text("".join(patch), encoding="utf-8", newline="\n")
    print(f"eventsource-stream 0.2.3 sha256={expected}: {count} audited files; changed={','.join(changed)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--openai-source", type=Path, required=True)
    parser.add_argument("--anthropic-source", type=Path, required=True)
    parser.add_argument("--eventsource-crate", type=Path)
    args = parser.parse_args()
    audit("async-openai", args.openai_source)
    audit("anthropic-sdk", args.anthropic_source)
    if args.eventsource_crate:
        audit_eventsource(args.eventsource_crate)
    else:
        print("eventsource-stream was not audited; pass --eventsource-crate for complete P2 provenance")
