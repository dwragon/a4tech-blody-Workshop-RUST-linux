#!/usr/bin/env python3
"""Build `p91mouse-<version>-src.zip` — the release source tree with the README.

`make-linux-archive.py` ships a minimal slice for the Linux tester; this one is
the *release*: every workspace crate (read from `Cargo.toml`, so the list cannot
drift), docs, assets, packaging scripts, README and the protocol journal.
`target/`, `dist/`, logs, Frida captures, local drafts and personal notes never
get in. All CRLF are stripped, so the tree is identical on Linux and Windows.

    python packaging/make-release-archive.py

The archive is written into the project folder and unpacks as
`p91mouse-<version>/`.
"""

import os
import re
import shutil
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
STAGE = os.path.join(ROOT, "dist", "stage-release")

#: Root-level files of a release. `prompt.md` (the task statement),
#: `mouse reverse.md` (the protocol journal) and `plan.md` are documentation the
#: README links to, so they travel with the sources.
TOP_FILES = [
    ".gitignore",
    "Cargo.lock",
    "Cargo.toml",
    "README.md",
    "mouse reverse.md",
    "plan.md",
    "prompt.md",
    "rust-toolchain.toml",
]
#: Whole directories, copied recursively.
TOP_DIRS = ["assets", "docs", "packaging", "crates"]

#: Never copied: build output, staging, IDE state and the tester's log.
SKIP_DIRS = {"target", ".git", ".idea", ".vscode", "__pycache__", "dist"}
SKIP_SUFFIX = (".exe", ".pdb", ".log", ".zip", ".obj", ".rlib")
TEXT_EXT = (
    ".rs",
    ".toml",
    ".md",
    ".sh",
    ".py",
    ".txt",
    ".rules",
    ".json",
    ".yml",
    ".yaml",
    ".in",
)
#: Text files without a useful extension (`PKGBUILD` broke `makepkg` once).
TEXT_NAMES = {"PKGBUILD", ".gitignore", "Cargo.lock", "rust-toolchain.toml"}


def workspace():
    """Version and crate list, straight from the workspace manifest."""
    with open(os.path.join(ROOT, "Cargo.toml"), encoding="utf-8") as handle:
        manifest = handle.read()
    version = re.search(r'^version\s*=\s*"([^"]+)"', manifest, re.MULTILINE)
    if version is None:  # pragma: no cover - a broken manifest must shout
        raise SystemExit("Cargo.toml has no [workspace.package] version")
    members = list(
        dict.fromkeys(re.findall(r'"(crates/[^"]+)"', manifest))
    )  # workspace.dependencies repeat the same paths — count each crate once
    if not members:  # pragma: no cover
        raise SystemExit("Cargo.toml lists no workspace members")
    return version.group(1), members


def is_text(path):
    name = os.path.basename(path)
    return path.endswith(TEXT_EXT) or name in TEXT_NAMES or "." not in name


def wanted(relative):
    parts = relative.split("/")
    if any(part in SKIP_DIRS for part in parts):
        return False
    return not relative.endswith(SKIP_SUFFIX)


def stage(package):
    shutil.rmtree(STAGE, ignore_errors=True)
    os.makedirs(package)

    staged = []
    for name in TOP_FILES:
        source = os.path.join(ROOT, name)
        if not os.path.exists(source):
            raise SystemExit(f"missing release file: {name}")
        target = os.path.join(package, name)
        shutil.copyfile(source, target)
        staged.append(target)

    for top in TOP_DIRS:
        for base, dirs, files in os.walk(os.path.join(ROOT, top)):
            dirs[:] = sorted(name for name in dirs if name not in SKIP_DIRS)
            for name in sorted(files):
                full = os.path.join(base, name)
                relative = os.path.relpath(full, ROOT).replace(os.sep, "/")
                if not wanted(relative):
                    continue
                target = os.path.join(package, relative)
                os.makedirs(os.path.dirname(target), exist_ok=True)
                shutil.copyfile(full, target)
                staged.append(target)

    for full in staged:
        if is_text(full):
            strip_cr(full)
    return staged


def strip_cr(path):
    with open(path, "rb") as handle:
        data = handle.read()
    cleaned = data.replace(b"\r\n", b"\n")
    if cleaned != data:
        with open(path, "wb") as handle:
            handle.write(cleaned)


def pack(package, staged, version):
    out = os.path.join(ROOT, f"p91mouse-{version}-src.zip")
    if os.path.exists(out):
        os.remove(out)
    root = os.path.dirname(package)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for full in sorted(staged):
            name = os.path.relpath(full, root).replace(os.sep, "/")
            archive.write(full, name)
    return out, os.path.getsize(out)


if __name__ == "__main__":
    version, members = workspace()
    package = os.path.join(STAGE, f"p91mouse-{version}")
    staged = stage(package)
    for member in members:
        if not os.path.isdir(os.path.join(package, member)):
            raise SystemExit(f"workspace member not staged: {member}")
    out, size = pack(package, staged, version)
    print(f"p91mouse {version}, {len(members)} crates, {len(staged)} files, {size} bytes -> {out}")
