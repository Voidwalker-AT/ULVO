import os
import subprocess
import json
import re
from pathlib import Path

EXE = r"E:\Workspace\Active\ULVO\target\release\ulvo.exe"
ANSI_RE = re.compile(r"\x1b\[[0-9;]*[a-zA-Z]")

def test_command(name, args, env_vars=None):
    env = os.environ.copy()
    if env_vars:
        for k, v in env_vars.items():
            if v is None:
                env.pop(k, None)
            else:
                env[k] = v
    r = subprocess.run([EXE] + args, capture_output=True, env=env, cwd=r"E:\Workspace\Active\ULVO")
    stdout_raw = r.stdout
    stderr_raw = r.stderr
    stdout_text = stdout_raw.decode("utf-8", errors="replace")
    stderr_text = stderr_raw.decode("utf-8", errors="replace")
    
    stdout_escapes = len(ANSI_RE.findall(stdout_text))
    stderr_escapes = len(ANSI_RE.findall(stderr_text))
    
    has_diamond = "\u25c6" in stdout_text
    has_ascii_star = "* ULVO" in stdout_text
    has_unicode_dash = "─" in stdout_text
    has_ascii_dash = "-----" in stdout_text
    has_bullet = "●" in stdout_text
    has_arrow = "›" in stdout_text

    return {
        "name": name,
        "args": args,
        "env": env_vars or {},
        "exit_code": r.returncode,
        "stdout_bytes_len": len(stdout_raw),
        "stdout_escapes": stdout_escapes,
        "stderr_escapes": stderr_escapes,
        "has_diamond": has_diamond,
        "has_ascii_star": has_ascii_star,
        "has_unicode_dash": has_unicode_dash,
        "has_ascii_dash": has_ascii_dash,
        "has_bullet": has_bullet,
        "has_arrow": has_arrow,
        "stdout_sample": stdout_text.splitlines()[:5] if stdout_text else []
    }

def main():
    scenarios = [
        ("default_auto", []),
        ("color_always", ["--color=always"]),
        ("color_never", ["--color=never"]),
        ("no_color_flag", ["--no-color"]),
        ("no_color_env", [], {"NO_COLOR": "1"}),
        ("color_always_with_no_color_flag", ["--color=always", "--no-color"]),
        ("color_always_with_no_color_env", ["--color=always"], {"NO_COLOR": "1"}),
        ("ascii_flag", ["--ascii"]),
        ("ascii_with_color_always", ["--ascii", "--color=always"]),
        ("json_flag", ["--json"]),
        ("json_with_color_always", ["--json", "--color=always"]),
        ("help_default", ["--help"]),
        ("help_color_always", ["--help", "--color=always"]),
        ("help_color_never", ["--help", "--color=never"]),
        ("wt_session_simulated", [], {"WT_SESSION": "b3e0c0a1-4e4f-4d2a-8c8b-5f5e5d5c5b5a"}),
        ("wt_session_with_color_always", ["--color=always"], {"WT_SESSION": "b3e0c0a1-4e4f-4d2a-8c8b-5f5e5d5c5b5a"}),
    ]

    results = []
    for name, args, *rest in scenarios:
        env_vars = rest[0] if rest else None
        res = test_command(name, args, env_vars)
        results.append(res)
        print(f"{name:<35} | Exit: {res['exit_code']} | Escapes: {res['stdout_escapes']:2d} | Diamond: {res['has_diamond']!s:<5} | Star: {res['has_ascii_star']!s:<5} | Dash(U): {res['has_unicode_dash']!s:<5}")

    out_path = Path(r"E:\Workspace\Active\ULVO\target\terminal_diagnosis_results.json")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(f"\nDiagnosis results written to {out_path}")

if __name__ == "__main__":
    main()
