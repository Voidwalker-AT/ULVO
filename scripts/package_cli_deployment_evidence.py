import hashlib
import json
import os
from pathlib import Path
import subprocess
import zipfile

ROOT = Path(r"E:\Workspace\Active\ULVO")
DOCS_AUDIT = ROOT / "docs" / "audit"
ZIP_NAME = "ULVO_CLI_Final_Integration_Coordinated_Deployment_Evidence_20261108.zip"
ZIP_PATH = DOCS_AUDIT / ZIP_NAME
STAGING = ROOT / "target" / "evidence_staging_cli"

def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()

def main():
    if STAGING.exists():
        import shutil
        shutil.rmtree(STAGING)
    STAGING.mkdir(parents=True)

    files_to_pack = [
        # Audit Reports
        DOCS_AUDIT / "CLI_INTEGRATION_REPORT.md",
        DOCS_AUDIT / "TERMINAL_PRESENTATION_REPORT.md",
        DOCS_AUDIT / "COMMAND_COMPATIBILITY_MATRIX.md",
        DOCS_AUDIT / "CLI_PERFORMANCE_REPORT.md",
        DOCS_AUDIT / "ECOSYSTEM_INTEGRATION_REPORT.md",
        DOCS_AUDIT / "AGENT_COMPATIBILITY_REPORT.md",
        DOCS_AUDIT / "RUST_REGRESSION_REPORT.md",
        DOCS_AUDIT / "DEPLOYMENT_AND_ROLLBACK.md",
        DOCS_AUDIT / "INSTALLED_ACCEPTANCE_REPORT.md",
        DOCS_AUDIT / "FINAL_IMPLEMENTATION_REPORT.md",
        DOCS_AUDIT / "VERIFICATION_MATRIX.json",
        DOCS_AUDIT / "cli_performance_baseline.json",
        DOCS_AUDIT / "deployment_journal_20261108.json",
        ROOT / "docs" / "CLI_GUIDE.md",
        # Source files
        ROOT / "crates" / "ulvo-cli" / "src" / "daily.rs",
        ROOT / "crates" / "ulvo-cli" / "src" / "help.rs",
        ROOT / "crates" / "ulvo-cli" / "src" / "presentation.rs",
        ROOT / "crates" / "ulvo-cli" / "src" / "main.rs",
        # Test scripts
        ROOT / "scripts" / "execute_safe_deployment.ps1",
        ROOT / "scripts" / "test-cli-presentation.py",
        ROOT / "scripts" / "test-installed-pair-acceptance.ps1",
        ROOT / "scripts" / "verify-agent-instance.py",
        ROOT / "scripts" / "benchmark_cli_perf.py",
        # Acceptance and test outputs
        ROOT / "target" / "acceptance-installed-20261108" / "result.json",
        ROOT / "target" / "acceptance-installed-20261108" / "progress.json",
        ROOT / "target" / "acceptance-installed-20261108" / "command-resolution.json",
        ROOT / "target" / "test-pres-release" / "result.json",
    ]

    # Generate git diff
    diff_out = subprocess.run(["git", "diff", "origin/master...HEAD"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    git_diff_file = STAGING / "git_branch.diff"
    git_diff_file.write_text(diff_out.stdout or "", encoding="utf-8")

    # Generate git log
    log_out = subprocess.run(["git", "log", "-n", "10", "--oneline"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    git_log_file = STAGING / "git_commit_history.txt"
    git_log_file.write_text(log_out.stdout or "", encoding="utf-8")

    # Copy files preserving relative structure
    manifest_entries = []
    
    # Add diff and log
    manifest_entries.append((git_diff_file.name, sha256_file(git_diff_file)))
    manifest_entries.append((git_log_file.name, sha256_file(git_log_file)))

    for f in files_to_pack:
        if not f.exists():
            print(f"Warning: {f} does not exist, skipping.")
            continue
        rel = f.relative_to(ROOT)
        dest = STAGING / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        import shutil
        shutil.copy2(f, dest)
        manifest_entries.append((str(rel).replace("\\", "/"), sha256_file(f)))

    # Write root PACKAGE_MANIFEST.sha256
    manifest_file = STAGING / "PACKAGE_MANIFEST.sha256"
    with open(manifest_file, "w", encoding="utf-8") as mf:
        for rel_path, digest in sorted(manifest_entries):
            mf.write(f"{digest}  {rel_path}\n")

    # Create ZIP
    if ZIP_PATH.exists():
        ZIP_PATH.unlink()

    with zipfile.ZipFile(ZIP_PATH, "w", zipfile.ZIP_DEFLATED) as zf:
        # Put manifest at root
        zf.write(manifest_file, arcname="PACKAGE_MANIFEST.sha256")
        for root, dirs, files in os.walk(STAGING):
            for file in files:
                p = Path(root) / file
                if p == manifest_file:
                    continue
                arc = p.relative_to(STAGING)
                zf.write(p, arcname=str(arc).replace("\\", "/"))

    # Test zip
    with zipfile.ZipFile(ZIP_PATH, "r") as zf:
        test_err = zf.testzip()
        if test_err is not None:
            raise RuntimeError(f"Corrupt ZIP archive at {test_err}")

    zip_hash = sha256_file(ZIP_PATH)
    zip_size = ZIP_PATH.stat().st_size
    print(f"\n==========================================")
    print(f"EVIDENCE ZIP CREATED SUCCESSFULLY")
    print(f"Path: {ZIP_PATH}")
    print(f"Size: {zip_size:,} bytes")
    print(f"SHA-256: {zip_hash}")
    print(f"Manifest entries: {len(manifest_entries)}")
    print(f"==========================================\n")

if __name__ == "__main__":
    main()
