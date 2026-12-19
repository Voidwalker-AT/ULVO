"""Fail-closed structural release preflight for ULVO (exact version/tag & YAML workflow integrity)."""
from __future__ import annotations

import argparse
import json
import pathlib
import re

import yaml


def _extract_regex(path: pathlib.Path, pattern: str) -> str | None:
    if not path.is_file():
        return None
    m = re.search(pattern, path.read_text(encoding="utf-8"), re.MULTILINE)
    return m.group(1) if m else None


def _tag_matches_version(tag_ver: str, canonical: str) -> bool:
    return tag_ver == canonical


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
        if not _tag_matches_version(tag_ver, canonical):
            reasons.append(f"tag_version_mismatch:tag={tag_ver}!=canonical={canonical}")
    return len(reasons) == 0, {
        "ok": len(reasons) == 0,
        "canonical_version": canonical,
        "versions": versions,
        "reasons": reasons,
    }


def _is_disabled_if(val: object) -> bool:
    if val is False:
        return True
    if isinstance(val, str):
        norm = val.strip().lower().replace(" ", "")
        if norm in {"false", "${{false}}", "0", "never"}:
            return True
    return False


def _has_real_command(run_text: str, marker: str) -> bool:
    if marker == "actions/upload-artifact" or marker == "actions/download-artifact" or marker == "SHA256SUMS.txt" or marker == "utavo_installer.iss" or marker == "ulvo_installer.iss" or marker == "test_ulvo_packaging_contract.py" or marker == "LASTEXITCODE":
        return marker in run_text
    for raw in run_text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        low = line.lower()
        if low.startswith(("echo ", "write-host ", "write-output ", "printf ", "rem ", "::")):
            continue
        if marker in line:
            return True
    return False


def _job_run_text(job: dict) -> str:
    parts = []
    for step in job.get("steps") or []:
        if isinstance(step, dict):
            if step.get("run"):
                parts.append(str(step["run"]))
            if step.get("uses"):
                parts.append(f"USES:{step['uses']}")
    return "\n".join(parts)


def check_workflow_integrity(workflow_path: pathlib.Path) -> tuple[bool, dict]:
    reasons: list[str] = []
    if not workflow_path.is_file():
        return False, {"ok": False, "reasons": [f"workflow_missing:{workflow_path}"]}
    try:
        doc = yaml.safe_load(workflow_path.read_text(encoding="utf-8"))
    except Exception as exc:
        return False, {"ok": False, "reasons": [f"workflow_yaml_invalid:{exc}"]}
    if not isinstance(doc, dict) or not isinstance(doc.get("jobs"), dict):
        return False, {"ok": False, "reasons": ["workflow_missing_jobs_map"]}

    jobs: dict = doc["jobs"]
    bv = jobs.get("build-and-verify")
    if not isinstance(bv, dict):
        reasons.append("missing_build_and_verify_job")
    else:
        if _is_disabled_if(bv.get("if")):
            reasons.append("forbidden_disabled_job_if:build-and-verify")
        if bv.get("continue-on-error") is True:
            reasons.append("forbidden_continue_on_error_in_build_and_verify")
        for step in bv.get("steps") or []:
            if isinstance(step, dict) and step.get("continue-on-error") is True:
                reasons.append("forbidden_step_continue_on_error_in_build_and_verify")
        bt = _job_run_text(bv)
        for marker, code in (
            ("cargo test", "build_job_missing_cargo_test"),
            ("cargo build --release -p ulvo-cli", "build_job_missing_cli_release_build"),
            ("npm run build", "build_job_missing_frontend_build"),
            ("cargo build --release -p ulvo-desktop", "build_job_missing_desktop_build"),
            ("test_ulvo_packaging_contract.py", "build_job_missing_packaging_contract"),
            ("ulvo_installer.iss", "build_job_missing_installer_build"),
            ("SHA256SUMS.txt", "build_job_missing_sha256_manifest"),
            ("LASTEXITCODE", "build_job_missing_native_exit_checks"),
            ("actions/upload-artifact", "build_job_missing_artifact_upload"),
        ):
            if not _has_real_command(bt, marker):
                reasons.append(code)

    pub = jobs.get("publish-release")
    if not isinstance(pub, dict):
        reasons.append("missing_publish_job")
    else:
        cond = str(pub.get("if") or "").strip()
        if cond != "startsWith(github.ref, 'refs/tags/v')":
            reasons.append(f"publish_job_invalid_if_condition:{cond}")
        needs = pub.get("needs")
        needs_set = {needs} if isinstance(needs, str) else (set(needs) if isinstance(needs, list) else set())
        if "build-and-verify" not in needs_set:
            reasons.append("publish_job_missing_build_and_verify_need")
        pt = _job_run_text(pub)
        if "SHA256SUMS.txt" not in pt:
            reasons.append("publish_job_missing_sha256_reverification")
        if "actions/download-artifact" not in pt:
            reasons.append("publish_job_missing_artifact_download")

    return len(reasons) == 0, {"ok": len(reasons) == 0, "reasons": reasons}


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Fail-closed structural ULVO release preflight")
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
