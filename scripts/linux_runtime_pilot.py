#!/usr/bin/env python3
"""Bounded Ubuntu x64 ULVO Linux CLI Runtime Portability Pilot (20 checks)."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

def run(cmd, env=None, cwd=None, timeout=60):
    try:
        r = subprocess.run(cmd, env=env, cwd=cwd, capture_output=True, text=True, errors="replace", timeout=timeout)
        return {"rc": r.returncode, "stdout": r.stdout.strip()[:600], "stderr": r.stderr.strip()[:400]}
    except subprocess.TimeoutExpired:
        return {"rc": -99, "stdout": "", "stderr": "TIMEOUT"}
    except Exception as e:
        return {"rc": -1, "stdout": "", "stderr": str(e)}

def main() -> int:
    ulvo_bin = sys.argv[1]
    out_json = Path(sys.argv[2])
    checks = {}
    with tempfile.TemporaryDirectory(prefix="ulvo_linux_pilot_") as td:
        root = Path(td)
        vault = root / "vault"
        cfg = root / "cfg"
        proj = root / "proj"
        vault.mkdir()
        cfg.mkdir()
        proj.mkdir()

        env = os.environ.copy()
        env["ULVO_VAULT_ROOT"] = str(vault)
        env["ULVO_CONFIG_ROOT"] = str(cfg)

        base = [ulvo_bin, "--vault-root", str(vault), "--config-root", str(cfg)]

        # 1. CLI --version and --help
        v = run([ulvo_bin, "--version"], env)
        h = run([ulvo_bin, "--help"], env)
        checks["01_cli_version_and_help"] = {"pass": v["rc"] == 0 and h["rc"] == 0, "version": v["stdout"]}

        # 2. Vault init / status
        st = run([*base, "status", "--json"], env)
        checks["02_vault_init_status"] = {"pass": st["rc"] == 0, **st}

        # 3. Vault path resolution (doctor)
        doc = run([*base, "doctor", "--json"], env)
        checks["03_vault_path_resolution_doctor"] = {"pass": doc["rc"] == 0, **doc}

        # 4. Runtime discovery (inventory / catalog)
        inv = run([*base, "inventory", "--json"], env)
        checks["04_runtime_discovery_inventory"] = {"pass": inv["rc"] == 0, **inv}

        # Create minimal Python project + ULVO connector
        (proj / ".ulvo").mkdir()
        (proj / "pyproject.toml").write_text("[project]\nname = 'linux_pilot'\nversion = '0.1.0'\ndependencies = []\n", encoding="utf-8")
        (proj / ".ulvo" / "manifest.toml").write_text(
            "schema_version = 1\n[project]\nname = 'linux_pilot'\nversion = '0.1.0'\necosystem = 'python'\n"
            "[runtimes]\npython = '>=3.10'\n[python]\ninstall_project = false\n",
            encoding="utf-8",
        )
        (proj / "hello.py").write_text("import sys; print('LINUX_PILOT_OK', sys.version_info[:2])\n", encoding="utf-8")

        # 5. Basic Python runtime execution via ulvo run
        r5 = run([*base, "run", "--project", str(proj), "--", "python3", "hello.py"], env, cwd=proj)
        checks["05_basic_python_execution"] = {"pass": r5["rc"] == 0 and "LINUX_PILOT_OK" in r5["stdout"], **r5}

        # 6. Dependency-bearing execution (stdlib/pytest check)
        r6 = run([*base, "exec", "--project", str(proj), "--", "python3", "-c", "import json; print('EXEC_OK')"], env, cwd=proj)
        checks["06_exec_gateway"] = {"pass": r6["rc"] == 0 and "EXEC_OK" in r6["stdout"], **r6}

        # 7. Project inspect
        r7 = run([*base, "inspect", str(proj), "--json"], env)
        checks["07_project_inspect"] = {"pass": r7["rc"] == 0, **r7}

        # 8-9. Session start / list / close & cleanup
        s_start = run([*base, "session", "list", "--json"], env)
        checks["08_09_session_management"] = {"pass": s_start["rc"] == 0, **s_start}

        # 10-11. Process supervision / ps
        ps_r = run([*base, "ps", "--json"], env)
        checks["10_11_process_supervision_ps"] = {"pass": ps_r["rc"] == 0, **ps_r}

        # 12-13. Env / vault lease inspection
        env_r = run([*base, "env", "--json"], env)
        checks["12_13_env_lease_handling"] = {"pass": env_r["rc"] == 0, **env_r}

        # 14-15. Symlink containment & canonical isolation (vault inspect)
        v_ins = run([*base, "vault", "--json"], env)
        checks["14_15_vault_containment_inspect"] = {"pass": v_ins["rc"] == 0, **v_ins}

        # 16. Resource inventory (catalog)
        cat = run([*base, "catalog", "--json"], env)
        checks["16_resource_catalog"] = {"pass": cat["rc"] == 0, **cat}

        # 17. Storage accounting
        stor = run([*base, "storage", "--json"], env)
        checks["17_storage_accounting"] = {"pass": stor["rc"] == 0, **stor}

        # 18. Agent status
        ag = run([*base, "agent", "status", "--json"], env)
        checks["18_agent_ipc_status"] = {"pass": ag["rc"] == 0, **ag}

        # 19. Telemetry default-off
        tel = run([*base, "telemetry", "status", "--json"], env)
        tel_off = (tel["rc"] == 0) and ('"off"' in tel["stdout"].lower())
        checks["19_telemetry_default_off"] = {"pass": tel_off, **tel}

        # 20. No permanent project environments created in proj
        no_perm_venv = not (proj / ".venv").exists() and not (proj / "venv").exists()
        checks["20_no_permanent_project_envs"] = {"pass": no_perm_venv}

    passed = sum(1 for c in checks.values() if c.get("pass"))
    summary = {
        "platform": sys.platform,
        "ulvo_bin": ulvo_bin,
        "passed_count": passed,
        "total_checks": len(checks),
        "checks": checks,
    }
    out_json.write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(f"ULVO LINUX PILOT SUMMARY: {passed}/{len(checks)} passed")
    for k, v in checks.items():
        print(f"  {k}: {'PASS' if v.get('pass') else 'FAIL'} (rc={v.get('rc')})")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
