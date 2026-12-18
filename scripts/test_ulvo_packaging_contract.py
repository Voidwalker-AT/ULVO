#!/usr/bin/env python3
"""Verify ULVO Windows x64 Inno Setup packaging contract and version alignment."""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def main() -> int:
    cargo_txt = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', cargo_txt, re.M)
    assert m, "Missing version in Cargo.toml"
    ver = m.group(1)

    pkg = json.loads((ROOT / "apps/ulvo-desktop/package.json").read_text(encoding="utf-8"))
    assert pkg["version"] == ver, f"package.json version {pkg['version']} != {ver}"

    tauri_cargo = (ROOT / "apps/ulvo-desktop/src-tauri/Cargo.toml").read_text(encoding="utf-8")
    m2 = re.search(r'^version\s*=\s*"([^"]+)"', tauri_cargo, re.M)
    assert m2 and m2.group(1) == ver, f"src-tauri/Cargo.toml version mismatch vs {ver}"

    tauri_conf = json.loads((ROOT / "apps/ulvo-desktop/src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    assert tauri_conf["version"] == ver, f"tauri.conf.json version {tauri_conf['version']} != {ver}"

    iss_path = ROOT / "installer/ulvo_installer.iss"
    assert iss_path.exists(), "Missing installer/ulvo_installer.iss"
    iss = iss_path.read_text(encoding="utf-8")
    for token in [
        "AppId={{A6E2D9C4-7B51-4F3A-9C8E-1140ULVO1400}}",
        f'#define AppVersion "{ver}"',
        "PrivilegesRequired=lowest",
        "ArchitecturesAllowed=x64compatible",
        "OutputBaseFilename=ULVO-v{#AppVersion}-windows-x64-setup",
        "ulvo.exe",
        "ulvo-agent.exe",
        "ulvo-desktop.exe",
        "AddDirToUserPath",
        "RemoveDirFromUserPath",
        "IsWebView2Installed",
    ]:
        assert token in iss, f"Missing required directive/token in ulvo_installer.iss: {token}"

    rel = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
    assert "installer/ulvo_installer.iss" in rel, "release.yml must reference installer/ulvo_installer.iss"
    assert "ULVO-*-windows-x64-setup.exe" in rel, "release.yml must smoke test setup.exe"
    assert "/VERYSILENT" in rel, "release.yml must run silent installer smoke test"

    print(f"ULVO packaging contract PASSED (version={ver})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
