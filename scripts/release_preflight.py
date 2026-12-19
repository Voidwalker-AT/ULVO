"""Fail-closed release preflight for ULVO (version alignment & CI workflow integrity)."""
from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys


def _extract_regex(path: pathlib.Path, pattern: str) -> str | None:
    if not path.is_file():
        return None
    m = re.search(pattern, path.read_text(encoding="utf-8"), re.MULTILINE)
    return m.group(1) if m else None


def check_version_alignment(repo_root: pathlib.Path, git_ref: str = "") -> tuple[bool, dict]:
    versions: dict[str, str | None] = {
        "Cargo.toml": _extract_regex(repo_root / "Cargo.toml", r'^version\s*=\s*"([^"]+)"'),
        "apps/ulvo-desktop/package.json": _extract_regex(
            repo_root / "apps/ulvo-desktop/package.json", r'"version"\s*:\s*"([^"]+)"'
        ),
        "apps/ulvo-desktop/src-tauri/Cargo.toml": _extract_regex(
            repo_root / "apps/ulvo-desktop/src-tauri/Cargo.toml", r'^version\s*=\s*"([^"]+)"'
        ),
        "apps/ulvo-desktop/src-tauri/tauri.conf.json": _extract_regex(
            repo_root / "apps/ulvo-desktop/src-tauri/tauri.conf.json", r'"version"\s*:\s*"([^"]+)"'
        ),
        "installer/ulvo_installer.iss": _extract_regex(
            repo_root / "installer/ulvo_installer.iss", r'#define\s+AppVersion\s+"([^"]+)"'
        ),
    }
    reasons: list[str] = []
    missing = [k for k, v in versions.items() if not v]
    if missing:
        reasons.append(f"missing_version_declarations:{','.join(missing)}")
    unique = {v for v in versions.values() if v}
    if len(unique) != 1:
        reasons.append(f"version_mismatch:{sorted(unique)}")
    canonical = next(iter(unique)) if len(unique) == 1 else None
    if git_ref.startswith("refs/tags/v") and canonical:
        tag_ver = git_ref.removeprefix("refs/tags/v")
        if not tag_ver.startswith(canonical):
            reasons.append(f"tag_version_mismatch:tag={tag_ver}!=canonical={canonical}")
    return len(reasons) == 0, {
        "ok": len(reasons) == 0,
        "canonical_version": canonical,
        "versions": versions,
        "reasons": reasons,
    }


def check_workflow_integrity(workflow_path: pathlib.Path) -> tuple[bool, dict]:
    reasons: list[str] = []
    if not workflow_path.is_file():
        return False, {"ok": False, "reasons": [f"workflow_missing:{workflow_path}"]}
    text = workflow_path.read_text(encoding="utf-8")

    if "build-and-verify:" not in text:
        reasons.append("missing_build_and_verify_job")
    else:
        build_section = text.split("build-and-verify:", 1)[1].split("publish-release:", 1)[0]
        if "continue-on-error: true" in build_section:
            reasons.append("forbidden_continue_on_error_in_build_and_verify")
        if "LASTEXITCODE" not in build_section:
            reasons.append("missing_native_exit_code_checks")

    if "publish-release:" not in text:
        reasons.append("missing_publish_job")
    else:
        pub_section = text.split("publish-release:", 1)[1].split("linux-portability-assessment:", 1)[0]
        if "if: startsWith(github.ref, 'refs/tags/v')" not in pub_section:
            reasons.append("publish_job_not_tag_gated")
        if "needs: build-and-verify" not in pub_section:
            reasons.append("publish_job_missing_build_and_verify_need")
        if "SHA256SUMS.txt" not in pub_section:
            reasons.append("publish_job_missing_sha256_reverification")

    return len(reasons) == 0, {"ok": len(reasons) == 0, "reasons": reasons}


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Fail-closed ULVO release preflight")
    ap.add_argument("--repo-root", type=pathlib.Path, default=pathlib.Path("."))
    ap.add_argument("--git-ref", default="")
    args = ap.parse_args(argv)

    v_ok, v_rep = check_version_alignment(args.repo_root, git_ref=args.git_ref)
    w_ok, w_rep = check_workflow_integrity(args.repo_root / ".github/workflows/release.yml")
    ok = v_ok and w_ok
    print(json.dumps({"ok": ok, "version_alignment": v_rep, "workflow_integrity": w_rep}, indent=2))
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
