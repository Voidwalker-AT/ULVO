import os
import sys
import zipfile
import hashlib
import json
import subprocess
from pathlib import Path
from datetime import datetime, timezone

ULVO_ROOT = Path(r"E:\Workspace\Active\ULVO")
EXPORT_DIR = ULVO_ROOT / "docs" / "audit"
ZIP_NAME = "ULVO_Final_CLI_Deployment_Safety_Evidence_20261108.zip"
ZIP_PATH = EXPORT_DIR / ZIP_NAME
STAGING_DIR = ULVO_ROOT / "target" / "evidence_staging_deploy_safety"

def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()

def main():
    if STAGING_DIR.exists():
        import shutil
        shutil.rmtree(STAGING_DIR)
    STAGING_DIR.mkdir(parents=True, exist_ok=True)

    # 1. Git metadata
    commit_sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ULVO_ROOT).decode().strip()
    branch = subprocess.check_output(["git", "rev-parse", "--abbrev-ref", "HEAD"], cwd=ULVO_ROOT).decode().strip()
    status = subprocess.check_output(["git", "status", "-s"], cwd=ULVO_ROOT).decode()

    env_snapshot = {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "git_commit": commit_sha,
        "git_branch": branch,
        "os_platform": sys.platform,
        "candidate_binary": {
            "path": r"target\release\ulvo.exe",
            "sha256": sha256_file(ULVO_ROOT / "target" / "release" / "ulvo.exe")
        },
        "installed_global_binary": {
            "path": r"bin\ulvo.exe",
            "sha256": sha256_file(ULVO_ROOT / "bin" / "ulvo.exe")
        },
        "installed_agent_binary": {
            "path": r"bin\ulvo-agent.exe",
            "sha256": sha256_file(ULVO_ROOT / "bin" / "ulvo-agent.exe")
        },
        "vault_bin_binary": {
            "path": r"vault\bin\ulvo.exe",
            "sha256": sha256_file(ULVO_ROOT / "vault" / "bin" / "ulvo.exe")
        }
    }
    (STAGING_DIR / "ENVIRONMENT_SNAPSHOT.json").write_text(json.dumps(env_snapshot, indent=2), encoding="utf-8")
    (STAGING_DIR / "GIT_METADATA.txt").write_text(f"Commit: {commit_sha}\nBranch: {branch}\nStatus:\n{status}", encoding="utf-8")

    # 2. Reports
    reports_dir = STAGING_DIR / "reports"
    reports_dir.mkdir(parents=True, exist_ok=True)
    reports = [
        "DEPLOYMENT_TRANSACTION_CORRECTION.md",
        "DEPLOYMENT_SAFETY_CORRECTION.md",
        "DEPLOYMENT_READINESS.md",
        "FINAL_REPORT.md",
        "candidate_acceptance_results.json",
        "deployment_journal_cli_presentation_20261108.json"
    ]
    for r in reports:
        src = EXPORT_DIR / r
        if src.exists():
            (reports_dir / r).write_bytes(src.read_bytes())

    # 3. Scripts
    scripts_dir = STAGING_DIR / "scripts"
    scripts_dir.mkdir(parents=True, exist_ok=True)
    scripts = [
        "deploy_ulvo_cli_safe.ps1",
        "verify_candidate_acceptance.ps1",
        "diagnose_terminal_capabilities.py",
        "test_help_formatting.py"
    ]
    for s in scripts:
        src = ULVO_ROOT / "scripts" / s
        if src.exists():
            (scripts_dir / s).write_bytes(src.read_bytes())

    # 4. Source files
    src_dir = STAGING_DIR / "crates" / "ulvo-cli" / "src"
    src_dir.mkdir(parents=True, exist_ok=True)
    for sf in ["main.rs", "help.rs", "presentation.rs"]:
        src = ULVO_ROOT / "crates" / "ulvo-cli" / "src" / sf
        if src.exists():
            (src_dir / sf).write_bytes(src.read_bytes())

    # 5. Root PACKAGE_MANIFEST.sha256
    manifest_lines = [
        f"# Package Manifest for {ZIP_NAME}",
        f"# Git Commit: {commit_sha}",
        f"# Created UTC: {datetime.now(timezone.utc).isoformat()}",
        "# Format: <sha256>  <relative_path>",
        ""
    ]
    all_files = sorted([p for p in STAGING_DIR.rglob("*") if p.is_file()])
    for p in all_files:
        rel = p.relative_to(STAGING_DIR).as_posix()
        fhash = sha256_file(p)
        manifest_lines.append(f"{fhash}  {rel}")

    manifest_content = "\n".join(manifest_lines) + "\n"
    (STAGING_DIR / "PACKAGE_MANIFEST.sha256").write_text(manifest_content, encoding="utf-8")

    # 6. Create ZIP archive
    if ZIP_PATH.exists():
        ZIP_PATH.unlink()

    with zipfile.ZipFile(ZIP_PATH, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        zf.write(STAGING_DIR / "PACKAGE_MANIFEST.sha256", "PACKAGE_MANIFEST.sha256")
        for p in all_files:
            rel = p.relative_to(STAGING_DIR).as_posix()
            zf.write(p, rel)

    # 7. Verify ZIP integrity
    with zipfile.ZipFile(ZIP_PATH, "r") as zf:
        corrupt = zf.testzip()
        if corrupt:
            raise RuntimeError(f"Zip testzip failed on entry: {corrupt}")
        namelist = zf.namelist()

    zip_hash = sha256_file(ZIP_PATH)
    zip_size = ZIP_PATH.stat().st_size
    print(f"Evidence archive created: {ZIP_PATH}")
    print(f"SHA-256: {zip_hash}")
    print(f"Size: {zip_size} bytes ({zip_size / 1024:.2f} KB)")
    print(f"Entries: {len(namelist)} files verified cleanly.")

if __name__ == "__main__":
    main()
