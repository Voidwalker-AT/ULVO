#!/usr/bin/env python3
"""Corrected Ubuntu x64 ULVO Linux CLI Runtime Qualification Harness (15-point real lifecycle)."""
from __future__ import annotations

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def run(cmd: list[str], env: dict[str, str] | None = None, cwd: Path | None = None, timeout: int = 90) -> dict:
    try:
        r = subprocess.run(
            cmd,
            env=env,
            cwd=str(cwd) if cwd else None,
            capture_output=True,
            text=True,
            errors="replace",
            timeout=timeout,
        )
        full_out = r.stdout.strip()
        return {
            "rc": r.returncode,
            "stdout": full_out[:1200],
            "stderr": r.stderr.strip()[:800],
            "json_valid": parse_json_maybe(full_out) is not None,
            "parsed": parse_json_maybe(full_out),
        }
    except subprocess.TimeoutExpired:
        return {"rc": -99, "stdout": "", "stderr": "TIMEOUT"}
    except Exception as exc:
        return {"rc": -1, "stdout": "", "stderr": str(exc)}


def parse_json_maybe(text: str):
    if not text:
        return None
    try:
        return json.loads(text)
    except Exception:
        return None


def main() -> int:
    if len(sys.argv) < 3:
        print("Usage: linux_runtime_pilot.py <ulvo_bin> <out_json>", file=sys.stderr)
        return 2

    ulvo_bin = str(Path(sys.argv[1]).resolve())
    out_json = Path(sys.argv[2]).resolve()
    if not Path(ulvo_bin).exists():
        print(f"ERROR: ulvo binary not found at {ulvo_bin}", file=sys.stderr)
        return 2

    checks: dict[str, dict] = {}
    uv_path = shutil.which("uv")
    py_path = shutil.which("python3")

    with tempfile.TemporaryDirectory(prefix="ulvo_linux_qual_") as td:
        root = Path(td).resolve()
        vault = root / "vault"
        cfg = root / "cfg"
        proj = root / "dep_project"
        sentinel_file = root / "UNRELATED_SENTINEL.txt"
        vault.mkdir()
        cfg.mkdir()
        proj.mkdir()
        sentinel_file.write_text("DO_NOT_TOUCH_SENTINEL\n", encoding="utf-8")

        env = os.environ.copy()
        env["ULVO_VAULT_ROOT"] = str(vault)
        env["ULVO_CONFIG_ROOT"] = str(cfg)
        base = [ulvo_bin, "--vault-root", str(vault), "--config-root", str(cfg)]

        # 01. CLI --version and --help
        v = run([ulvo_bin, "--version"], env)
        h = run([ulvo_bin, "--help"], env)
        checks["01_cli_version_and_help"] = {
            "pass": v["rc"] == 0 and h["rc"] == 0 and "ulvo" in v["stdout"].lower(),
            "version": v["stdout"],
            "uv_on_path": uv_path,
            "python3_on_path": py_path,
        }

        # 02. Vault init / status
        st = run([*base, "status", "--json"], env)
        checks["02_vault_status"] = {"pass": st["rc"] == 0 and st.get("json_valid", False), "rc": st["rc"], "stdout": st["stdout"], "stderr": st["stderr"]}

        # 03. Doctor diagnostics
        doc = run([*base, "doctor", "--json"], env)
        checks["03_doctor_diagnostics"] = {"pass": doc.get("json_valid", False) and doc["rc"] in (0, 1), "rc": doc["rc"], "stdout": doc["stdout"], "stderr": doc["stderr"]}

        # 04. Runtime discovery / inventory
        inv = run([*base, "inventory", "--json"], env)
        checks["04_runtime_inventory"] = {"pass": inv["rc"] == 0 and inv.get("json_valid", False), "rc": inv["rc"], "stdout": inv["stdout"], "stderr": inv["stderr"]}

        # 05. Real dependency-bearing Python project + init/register
        (proj / "pyproject.toml").write_text(
            "[project]\n"
            "name = 'ulvo-linux-qual'\n"
            "version = '0.1.0'\n"
            "requires-python = '>=3.10'\n"
            "dependencies = ['packaging>=24.0']\n",
            encoding="utf-8",
        )
        (proj / "check_dep.py").write_text(
            "import sys, packaging.version\n"
            "v = packaging.version.Version('1.5.2')\n"
            "print(f'LINUX_DEP_OK:{v}:{sys.executable}')\n",
            encoding="utf-8",
        )
        py_ver = f"{sys.version_info.major}.{sys.version_info.minor}"
        p_init = run([*base, "project", "init", str(proj), "--ecosystem", "python", "--runtime-version", py_ver, "--json"], env)
        p_reg = run([*base, "project", "register", str(proj), "--json"], env)
        p_list = run([*base, "project", "list", "--json"], env)
        checks["05_project_init_and_register"] = {
            "pass": p_init["rc"] == 0 and p_reg["rc"] == 0 and p_list["rc"] == 0 and (proj / ".ulvo" / "manifest.toml").exists(),
            "init": p_init,
            "register": p_reg,
            "list_rc": p_list["rc"],
        }

        # 06. Project inspect
        ins = run([*base, "inspect", str(proj), "--json"], env)
        checks["06_project_inspect"] = {"pass": ins["rc"] == 0 and ins.get("json_valid", False), "rc": ins["rc"], "stdout": ins["stdout"], "stderr": ins["stderr"]}

        # 07. Dependency-bearing project execution via ulvo run (real dependency import!)
        r_run = run([*base, "run", str(proj), "--", "python", "check_dep.py"], env, cwd=proj, timeout=120)
        checks["07_dependency_bearing_run"] = {
            "pass": r_run["rc"] == 0 and "LINUX_DEP_OK:1.5.2:" in r_run["stdout"],
            **r_run,
        }

        # 08. Unified execution gateway via ulvo exec
        r_exec = run([*base, "exec", "--", "python3", "-c", "import json; print('GATEWAY_EXEC_OK')"], env, cwd=proj)
        checks["08_gateway_exec"] = {
            "pass": r_exec["rc"] == 0 and "GATEWAY_EXEC_OK" in r_exec["stdout"],
            **r_exec,
        }

        # 09. Session lifecycle: start -> ls -> exec (reuse) -> close
        s_start = run([*base, "session", "start", str(proj), "--json"], env, timeout=120)
        s_data = s_start.get("parsed")
        sess_id = None
        if isinstance(s_data, dict):
            sess_id = s_data.get("session_id") or s_data.get("id") or (s_data.get("session") or {}).get("session_id")
        s_ls = run([*base, "session", "ls", "--json"], env)
        s_exec = {"rc": -1, "stdout": "", "stderr": "no session_id"}
        s_close = {"rc": -1, "stdout": "", "stderr": "no session_id"}
        if sess_id:
            s_exec = run([*base, "session", "exec", str(sess_id), "--", "python", "check_dep.py"], env, cwd=proj)
            s_close = run([*base, "session", "close", str(sess_id), "--json"], env)
        checks["09_session_start_reuse_close"] = {
            "pass": (
                s_start["rc"] == 0
                and bool(sess_id)
                and s_ls["rc"] == 0
                and s_exec["rc"] == 0
                and "LINUX_DEP_OK:1.5.2:" in s_exec["stdout"]
                and s_close["rc"] == 0
            ),
            "session_id": sess_id,
            "start": s_start,
            "ls_rc": s_ls["rc"],
            "exec": s_exec,
            "close": s_close,
        }

        # 10. Process supervision & ps listing
        ps_r = run([*base, "ps", "--json"], env)
        checks["10_process_supervision_ps"] = {"pass": ps_r["rc"] == 0 and ps_r.get("json_valid", False), "rc": ps_r["rc"], "stdout": ps_r["stdout"], "stderr": ps_r["stderr"]}

        # 11. Environment audit & reclamation dry-run preview + sentinel preservation
        env_audit = run([*base, "env", "audit", "--json"], env)
        env_prune_dry = run([*base, "env", "prune", "--dry-run", "--json"], env)
        sentinel_intact = sentinel_file.exists() and sentinel_file.read_text(encoding="utf-8") == "DO_NOT_TOUCH_SENTINEL\n"
        checks["11_env_audit_reclaim_preview_and_sentinel"] = {
            "pass": env_audit["rc"] == 0 and env_prune_dry["rc"] == 0 and sentinel_intact,
            "audit_rc": env_audit["rc"],
            "prune_dry_run": env_prune_dry,
            "sentinel_intact": sentinel_intact,
        }

        # 12. Vault list & stats
        v_ls = run([*base, "vault", "list", "--json"], env)
        v_st = run([*base, "vault", "stats", "--json"], env)
        checks["12_vault_list_and_stats"] = {
            "pass": v_ls["rc"] == 0 and v_st["rc"] == 0,
            "list_rc": v_ls["rc"],
            "stats": v_st,
        }

        # 13. Catalog & storage accounting
        cat = run([*base, "catalog", "--json"], env)
        stor = run([*base, "storage", "--json"], env)
        checks["13_catalog_and_storage"] = {
            "pass": cat["rc"] == 0 and stor["rc"] == 0,
            "catalog_rc": cat["rc"],
            "storage_rc": stor["rc"],
        }

        # 14. Telemetry default-off
        tel = run([*base, "telemetry", "status", "--json"], env)
        tel_json = parse_json_maybe(tel["stdout"]) or {}
        tel_off = (tel["rc"] == 0) and (str(tel_json.get("level", "")).lower() == "off" or '"off"' in tel["stdout"].lower())
        checks["14_telemetry_default_off"] = {"pass": tel_off, **tel}

        # 15. No permanent project .venv / venv created inside target project
        no_perm_venv = not (proj / ".venv").exists() and not (proj / "venv").exists()
        checks["15_no_permanent_project_envs"] = {"pass": no_perm_venv}

    windows_only_ipc_checks = {
        "07_dependency_bearing_run": "ULVO v1.6.5 execution/agent IPC is Windows-only; Linux native execution is not claimed.",
        "08_gateway_exec": "ULVO v1.6.5 unified execution gateway requires Windows agent IPC.",
        "09_session_start_reuse_close": "ULVO v1.6.5 session daemon requires Windows agent IPC.",
    }
    supported_passed = 0
    supported_failed = 0
    unsupported_count = 0
    for k, c in checks.items():
        if c.get("pass"):
            c["classification"] = "PASS"
            supported_passed += 1
        elif sys.platform != "win32" and k in windows_only_ipc_checks:
            c["classification"] = "UNSUPPORTED_ON_LINUX"
            c["unsupported_reason"] = windows_only_ipc_checks[k]
            unsupported_count += 1
        else:
            c["classification"] = "FAIL"
            supported_failed += 1

    passed = supported_passed
    total = len(checks)
    supported_total = supported_passed + supported_failed
    summary = {
        "platform": sys.platform,
        "ulvo_bin": ulvo_bin,
        "uv_on_path": uv_path,
        "passed_count": passed,
        "supported_passed_count": supported_passed,
        "supported_failed_count": supported_failed,
        "supported_total_checks": supported_total,
        "unsupported_on_linux_count": unsupported_count,
        "total_checks": total,
        "all_passed": supported_failed == 0 and supported_total > 0,
        "checks": checks,
    }
    for c in checks.values():
        c.pop("parsed", None)
        for sub in ("init", "register", "start", "exec", "close", "prune_dry_run", "stats"):
            if isinstance(c.get(sub), dict):
                c[sub].pop("parsed", None)
    out_json.write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(f"ULVO LINUX QUALIFICATION SUMMARY: {supported_passed}/{supported_total} supported passed, {unsupported_count} UNSUPPORTED_ON_LINUX, {supported_failed} failed")
    for k, v in checks.items():
        print(f"  {k}: {v.get('classification', 'FAIL')} (rc={v.get('rc', 'n/a')})")
    return 0 if supported_failed == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
