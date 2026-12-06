#!/usr/bin/env python3
"""Unified validation script for Tidyfi (WoW Forever addon, MV3 extension, Rust/Tauri overlay).

Run with:
    uv run --with lupa==2.8 --with Pillow==13.0.0 python tools/validate.py
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

from lupa import LuaRuntime
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
ADDON_DIR = ROOT / "addon" / "Tidyfi"
TOC_PATH = ADDON_DIR / "Tidyfi.toc"
EXTENSION_DIR = ROOT / "extension"
DESKTOP_DIR = ROOT / "desktop"
TAURI_DIR = DESKTOP_DIR / "src-tauri"

RESTRICTED_EVENTS = (
    "COMBAT_LOG_EVENT",
    "COMBAT_LOG_EVENT_UNFILTERED",
    "MINIMAP_PING",
)

FORBIDDEN_RUST_RUNTIME_PATTERNS = (
    "Command::new",
    "tokio::process",
    "cmd.exe",
    "powershell",
    "pwsh",
)


def fail(msg: str) -> None:
    print(f"[FAIL] {msg}", file=sys.stderr)
    raise SystemExit(1)


def ok(msg: str) -> None:
    print(f"[PASS] {msg}")


def find_cargo() -> str:
    cargo = shutil.which("cargo")
    if cargo:
        return cargo
    fallback = Path.home() / ".cargo" / "bin" / "cargo"
    if fallback.exists():
        return str(fallback)
    fail("cargo not found in PATH or ~/.cargo/bin/cargo")
    return ""


def validate_addon() -> str:
    if not TOC_PATH.is_file():
        fail(f"Missing TOC file: {TOC_PATH}")

    toc_lines = TOC_PATH.read_text(encoding="utf-8").splitlines()
    headers: dict[str, str] = {}
    toc_files: list[str] = []

    for raw in toc_lines:
        line = raw.strip()
        if not line:
            continue
        if line.startswith("##"):
            m = re.match(r"^##\s*([^:]+):\s*(.*)$", line)
            if m:
                headers[m.group(1).strip()] = m.group(2).strip()
        elif not line.startswith("#"):
            toc_files.append(line)

    if headers.get("Interface") != "16001":
        fail(f"Expected ## Interface: 16001, got {headers.get('Interface')!r}")
    if headers.get("Title") != "Tidyfi":
        fail(f"Expected ## Title: Tidyfi, got {headers.get('Title')!r}")
    version = headers.get("Version", "")
    if not re.match(r"^\d+\.\d+\.\d+$", version):
        fail(f"Invalid ## Version in Tidyfi.toc: {version!r}")
    if "TidyfiDB" not in headers.get("SavedVariables", ""):
        fail("Tidyfi.toc must declare ## SavedVariables: TidyfiDB")

    disk_lua = sorted(p.name for p in ADDON_DIR.glob("*.lua"))
    if sorted(toc_files) != disk_lua:
        fail(f"TOC file list mismatch. TOC={toc_files}, disk={disk_lua}")

    lua = LuaRuntime(unpack_returned_tuples=True)
    lua_check = lua.eval('function(src, name) local fn, err = load(src, name); return fn ~= nil, err or "" end')
    for rel in toc_files:
        path = ADDON_DIR / rel
        source = path.read_text(encoding="utf-8")
        is_ok, err = lua_check(source, f"@{rel}")
        if not is_ok:
            fail(f"Lua syntax error in {path}: {err}")

        if "tidify" in source.lower():
            fail(f"Branding typo ('Tidify') found in {path}")

        for ev in RESTRICTED_EVENTS:
            if re.search(rf'RegisterEvent\s*\(\s*["\']{ev}["\']', source):
                fail(f"Restricted event {ev} registered in {path}")

    ok(f"Addon TOC, Lua syntax, branding, and restricted-event checks passed (v{version})")

    lua_test_script = ROOT / "tests" / "lua" / "run_lua_tests.py"
    res = subprocess.run([sys.executable, str(lua_test_script)], cwd=ROOT)
    if res.returncode != 0:
        fail("Offline Lua test suite failed")
    ok("Offline Lua test suite passed")
    return version


def validate_extension() -> None:
    manifest_path = EXTENSION_DIR / "manifest.json"
    if not manifest_path.is_file():
        fail(f"Missing extension manifest: {manifest_path}")

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("manifest_version") != 3:
        fail("Extension must use manifest_version 3")

    for size_str, icon_rel in manifest.get("icons", {}).items():
        icon_path = EXTENSION_DIR / icon_rel
        if not icon_path.is_file():
            fail(f"Missing extension icon referenced in manifest: {icon_path}")
        expected = int(size_str)
        with Image.open(icon_path) as img:
            if img.size != (expected, expected):
                fail(f"Icon {icon_path} size {img.size} != ({expected}, {expected})")

    for js_file in sorted(EXTENSION_DIR.rglob("*.js")):
        res = subprocess.run(["node", "--check", str(js_file)], cwd=ROOT)
        if res.returncode != 0:
            fail(f"JS syntax error in {js_file}")

    ext_tests = ROOT / "tests" / "extension" / "tidal.test.mjs"
    res = subprocess.run(["node", "--test", str(ext_tests)], cwd=ROOT)
    if res.returncode != 0:
        fail("Extension Node unit tests failed")
    ok("Extension MV3 manifest, icon dimensions, JS syntax, and unit tests passed")


def validate_desktop() -> None:
    ui_js = DESKTOP_DIR / "ui" / "app.js"
    res = subprocess.run(["node", "--check", str(ui_js)], cwd=ROOT)
    if res.returncode != 0:
        fail(f"JS syntax error in {ui_js}")

    main_rs = (TAURI_DIR / "src" / "main.rs").read_text(encoding="utf-8")
    if 'windows_subsystem = "windows"' not in main_rs:
        fail("desktop/src-tauri/src/main.rs must declare windows_subsystem = \"windows\"")

    for rs_file in sorted((TAURI_DIR / "src").rglob("*.rs")):
        text = rs_file.read_text(encoding="utf-8")
        # Ignore comments/test modules? Keep strict across all non-comment lines in runtime src.
        for lineno, line in enumerate(text.splitlines(), 1):
            stripped = line.strip()
            if stripped.startswith("//"):
                continue
            for pat in FORBIDDEN_RUST_RUNTIME_PATTERNS:
                if pat in stripped:
                    fail(f"Potential Windows console flash pattern {pat!r} at {rs_file}:{lineno}")

    cargo = find_cargo()
    env = os.environ.copy()
    cargo_bin = str(Path(cargo).parent)
    if cargo_bin not in env.get("PATH", ""):
        env["PATH"] = f"{cargo_bin}:{env.get('PATH', '')}"

    res = subprocess.run([cargo, "check", "--offline"], cwd=TAURI_DIR, env=env)
    if res.returncode != 0:
        fail("cargo check failed in desktop/src-tauri")

    res = subprocess.run([cargo, "test", "--offline"], cwd=TAURI_DIR, env=env)
    if res.returncode != 0:
        fail("cargo test failed in desktop/src-tauri")

    ok("Desktop Rust/Tauri check, tests, JS syntax, and Windows console-flash audit passed")


def main() -> None:
    print("=== Tidyfi Validation Suite ===")
    validate_addon()
    validate_extension()
    validate_desktop()
    print("=== ALL VALIDATION CHECKS PASSED ===")


if __name__ == "__main__":
    main()
