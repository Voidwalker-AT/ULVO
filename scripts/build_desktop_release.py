"""Reproducible ULVO Control Center production desktop build & packaging verifier."""
from __future__ import annotations
import hashlib, os, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP_DIR = ROOT / "apps" / "ulvo-desktop"
EXE = ROOT / "target" / "release" / "ulvo-desktop.exe"
WV2 = ROOT / "target" / "release" / "WebView2Loader.dll"

def main() -> int:
    # 1. Build frontend dist/
    r_npm = subprocess.run(["npm.cmd" if os.name == "nt" else "npm", "run", "build"], cwd=str(APP_DIR))
    if r_npm.returncode != 0:
        return r_npm.returncode
    assert (APP_DIR / "dist" / "index.html").is_file(), "Frontend dist/index.html missing after npm run build"

    # 2. Build Rust/Tauri release binary with custom-protocol feature (embeds frontendDist)
    r_cargo = subprocess.run(["cargo", "build", "--release", "-p", "ulvo-desktop", "--features", "custom-protocol"], cwd=str(ROOT))
    if r_cargo.returncode != 0:
        return r_cargo.returncode

    # 3. Verify packaging invariants
    assert EXE.is_file(), f"Missing {EXE}"
    assert WV2.is_file(), f"Missing {WV2} alongside {EXE}"
    data = EXE.read_bytes()
    assert b"index.html" in data, "Embedded frontendDist marker missing from release binary"
    print(f"OK: {EXE.name} ({EXE.stat().st_size} B, sha256={hashlib.sha256(data).hexdigest()}) + {WV2.name}")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
