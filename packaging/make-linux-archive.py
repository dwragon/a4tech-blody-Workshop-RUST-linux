#!/usr/bin/env python3
"""Build `dist/p91mouse-linux-test.zip` — the archive the Linux tester unpacks.

The tree is staged into `dist/stage/p91mouse` first and only sources, docs and
packaging scripts are copied: no `target/`, no local drafts, logs or dumps. All
CRLF are stripped, because the archive is unpacked on Linux.

    python packaging/make-linux-archive.py

Python is used instead of `zip` because no zip binary is available on the
Windows box where the archive is built; `zipfile` writes the same forward-slash
entry names.
"""

import os
import shutil
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
STAGE = os.path.join(ROOT, "dist", "stage")
PKG = os.path.join(STAGE, "p91mouse")
OUT = os.path.join(ROOT, "dist", "p91mouse-linux-test.zip")

TOP_FILES = ["Cargo.lock", "Cargo.toml", "README.md", "rust-toolchain.toml"]
ASSETS = ["assets/60-p91mouse.rules"]
PACKAGING = ["linux-check.sh", "LINUX-TEST.md", "PKGBUILD"]
CRATES = [
    "p91-app",
    "p91-device",
    "p91-protocol",
    "p91-ui",
    "p91-tui",
    "p91-gui",
    "p91mouse",
]
TEXT_EXT = (".rs", ".toml", ".md", ".sh", ".txt", ".rules")


def is_text(path):
    """`PKGBUILD` has no extension but is a bash script — CRLF breaks makepkg."""
    return path.endswith(TEXT_EXT) or "." not in os.path.basename(path)


def copy_file(relative, destination=None):
    source = os.path.join(ROOT, relative)
    target = os.path.join(PKG, destination or relative)
    os.makedirs(os.path.dirname(target), exist_ok=True)
    shutil.copyfile(source, target)


def strip_cr(path):
    with open(path, "rb") as handle:
        data = handle.read()
    cleaned = data.replace(b"\r\n", b"\n")
    if cleaned != data:
        with open(path, "wb") as handle:
            handle.write(cleaned)


def stage():
    shutil.rmtree(STAGE, ignore_errors=True)
    os.makedirs(PKG)

    for name in TOP_FILES:
        copy_file(name)
    for name in ASSETS:
        copy_file(name)
    for name in PACKAGING:
        copy_file("packaging/" + name, "packaging/" + name)
    for name in sorted(os.listdir(os.path.join(ROOT, "docs"))):
        if name.endswith(".md"):
            copy_file("docs/" + name)

    for crate in CRATES:
        copy_file(f"crates/{crate}/Cargo.toml")
        for sub in ("src", "tests"):
            source = os.path.join(ROOT, "crates", crate, sub)
            if not os.path.isdir(source):
                continue
            for base, _, files in os.walk(source):
                for name in files:
                    full = os.path.join(base, name)
                    rel = os.path.relpath(full, ROOT).replace(os.sep, "/")
                    copy_file(rel)

    staged = []
    for base, _, files in os.walk(PKG):
        for name in files:
            full = os.path.join(base, name)
            if is_text(full):
                strip_cr(full)
            staged.append(full)
    return staged


def pack(staged):
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    if os.path.exists(OUT):
        os.remove(OUT)
    with zipfile.ZipFile(OUT, "w", zipfile.ZIP_DEFLATED) as archive:
        for full in sorted(staged):
            name = os.path.relpath(full, STAGE).replace(os.sep, "/")
            archive.write(full, name)
    return os.path.getsize(OUT)


if __name__ == "__main__":
    staged = stage()
    size = pack(staged)
    print(f"{len(staged)} files, {size} bytes -> {OUT}")
