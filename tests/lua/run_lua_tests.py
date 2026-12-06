#!/usr/bin/env python3
"""Offline Lua test harness for Tidyfi (WoW Forever 1.60.1.71139).

Run with:
    uv run --with lupa==2.8 python tests/lua/run_lua_tests.py
"""

from __future__ import annotations

import pathlib
import sys

from lupa import LuaRuntime


REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
ADDON_DIR = REPO_ROOT / "addon" / "Tidyfi"
TOC_PATH = ADDON_DIR / "Tidyfi.toc"
TEST_LUA_PATH = pathlib.Path(__file__).resolve().parent / "test_tidyfi.lua"


def parse_toc(toc_path: pathlib.Path) -> tuple[dict[str, str], list[pathlib.Path]]:
    if not toc_path.is_file():
        raise FileNotFoundError(f"Missing TOC file: {toc_path}")

    meta: dict[str, str] = {}
    files: list[pathlib.Path] = []

    for raw_line in toc_path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if line.startswith("##"):
            body = line[2:].strip()
            if ":" in body:
                k, v = body.split(":", 1)
                meta[k.strip()] = v.strip()
            continue
        if line.startswith("#"):
            continue
        target = toc_path.parent / line
        if not target.is_file():
            raise FileNotFoundError(f"TOC references missing file: {target}")
        files.append(target)

    return meta, files


def verify_toc(meta: dict[str, str], files: list[pathlib.Path]) -> None:
    expected_meta = {
        "Interface": "16001",
        "Title": "Tidyfi",
        "Version": "0.1.0",
        "SavedVariables": "TidyfiDB",
    }
    for key, expected in expected_meta.items():
        actual = meta.get(key)
        if actual != expected:
            raise AssertionError(
                f"Tidyfi.toc metadata mismatch for '{key}': expected '{expected}', got '{actual}'"
            )

    expected_order = [
        "Core.lua",
        "ZoneTracker.lua",
        "ZoneBeacon.lua",
        "DockFrame.lua",
        "SettingsUI.lua",
        "SlashCommands.lua",
    ]
    actual_order = [p.name for p in files]
    if actual_order != expected_order:
        raise AssertionError(
            f"Tidyfi.toc load order mismatch: expected {expected_order}, got {actual_order}"
        )


def main() -> int:
    print("Tidyfi Lua Test Suite (WoW Forever 1.60.1.71139 offline sandbox)")
    meta, files = parse_toc(TOC_PATH)
    verify_toc(meta, files)
    print(f"  [PASS] toc_metadata_and_load_order ({len(files)} files)")

    lua = LuaRuntime(unpack_returned_tuples=True)
    test_module = lua.eval(f"assert(loadfile({str(TEST_LUA_PATH)!r}))()")

    lua_file_list = lua.table_from([str(p) for p in files])
    passed, total, failures = test_module.run_all(lua_file_list)

    fail_count = len(failures)
    print(f"\nSummary: {passed + 1}/{total + 1} tests passed ({fail_count} failed)")
    return 0 if fail_count == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
