#!/usr/bin/env python3
"""Release packaging & optional Dropbox delivery script for Tidyfi.

Run with:
    uv run --with lupa==2.8 --with Pillow==13.0.0 python tools/build.py [--deliver]

By default, validates the project and writes dist/Tidyfi-<version>.zip + .sha256
(preserving all older local archives in dist/). Passing --deliver also copies
the verified archive + .sha256 to the directory configured in
private/release-delivery.json and prunes older Tidyfi-* archives there only
after size and SHA-256 read-back verification succeed.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ADDON_DIR = ROOT / "addon" / "Tidyfi"
TOC_PATH = ADDON_DIR / "Tidyfi.toc"
DIST_DIR = ROOT / "dist"
DELIVERY_CONFIG = ROOT / "private" / "release-delivery.json"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def read_toc_version() -> str:
    for line in TOC_PATH.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^##\s*Version:\s*(\d+\.\d+\.\d+)\s*$", line.strip())
        if m:
            return m.group(1)
    raise SystemExit(f"Could not find ## Version in {TOC_PATH}")


def build_zip(version: str) -> tuple[Path, Path]:
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    zip_path = DIST_DIR / f"Tidyfi-{version}.zip"
    sha_path = DIST_DIR / f"Tidyfi-{version}.zip.sha256"

    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for file_path in sorted(ADDON_DIR.rglob("*")):
            if file_path.is_file() and file_path.name != ".DS_Store":
                arcname = Path("Tidyfi") / file_path.relative_to(ADDON_DIR)
                zf.write(file_path, arcname.as_posix())

    digest = sha256_file(zip_path)
    sha_path.write_text(f"{digest}  {zip_path.name}\n", encoding="utf-8")
    print(f"[BUILD] Created {zip_path} ({zip_path.stat().st_size} bytes)")
    print(f"[BUILD] SHA-256: {digest}")
    return zip_path, sha_path


def deliver_to_dropbox(zip_path: Path, sha_path: Path) -> None:
    if not DELIVERY_CONFIG.is_file():
        raise SystemExit(f"Delivery config missing: {DELIVERY_CONFIG}")

    cfg = json.loads(DELIVERY_CONFIG.read_text(encoding="utf-8"))
    if cfg.get("schema") != 1 or not cfg.get("directory"):
        raise SystemExit(f"Invalid delivery config: {DELIVERY_CONFIG}")

    target_dir = Path(cfg["directory"])
    target_dir.mkdir(parents=True, exist_ok=True)

    dst_zip = target_dir / zip_path.name
    dst_sha = target_dir / sha_path.name
    shutil.copy2(zip_path, dst_zip)
    shutil.copy2(sha_path, dst_sha)

    expected_sha = sha256_file(zip_path)
    actual_sha = sha256_file(dst_zip)
    if dst_zip.stat().st_size != zip_path.stat().st_size or actual_sha != expected_sha:
        raise SystemExit("Delivery verification failed for zip archive")
    if dst_sha.read_text(encoding="utf-8") != sha_path.read_text(encoding="utf-8"):
        raise SystemExit("Delivery verification failed for .sha256 file")

    print(f"[DELIVER] Verified {dst_zip} and {dst_sha}")

    # Prune older Tidyfi-* archives in target_dir only after read-back verification.
    for entry in target_dir.iterdir():
        if not entry.is_file():
            continue
        if entry.name in (dst_zip.name, dst_sha.name):
            continue
        if re.match(r"^Tidyfi-\d+\.\d+\.\d+\.zip(\.sha256)?$", entry.name):
            entry.unlink()
            print(f"[DELIVER] Removed previous release file {entry.name}")


def main() -> None:
    parser = argparse.ArgumentParser(description="Validate and package Tidyfi.")
    parser.add_argument(
        "--deliver",
        action="store_true",
        help="Copy verified archive + .sha256 to private/release-delivery.json directory.",
    )
    args = parser.parse_args()

    res = subprocess.run([sys.executable, str(ROOT / "tools" / "validate.py")], cwd=ROOT)
    if res.returncode != 0:
        raise SystemExit(res.returncode)

    version = read_toc_version()
    zip_path, sha_path = build_zip(version)
    if args.deliver:
        deliver_to_dropbox(zip_path, sha_path)


if __name__ == "__main__":
    main()
