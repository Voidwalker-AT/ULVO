import subprocess
import time
import statistics
import json
import os
import sys

BINARY = r"E:\Workspace\Active\ULVO\target\debug\ulvo.exe"
COMMANDS = [
    ("ulvo (default)", []),
    ("ulvo --help", ["--help"]),
    ("ulvo --version", ["--version"]),
    ("ulvo status", ["status"]),
    ("ulvo ls", ["ls"]),
    ("ulvo info", ["info"]),
    ("ulvo cache", ["cache"]),
    ("ulvo logs", ["logs"]),
]

def measure_command(binary, args, runs=10):
    durations = []
    # Cold run
    start = time.perf_counter()
    r = subprocess.run([binary] + args, capture_output=True, text=True, cwd=r"E:\Workspace\Active\ULVO")
    cold_time = (time.perf_counter() - start) * 1000.0
    
    # Warm runs
    for _ in range(runs):
        start = time.perf_counter()
        r = subprocess.run([binary] + args, capture_output=True, text=True, cwd=r"E:\Workspace\Active\ULVO")
        durations.append((time.perf_counter() - start) * 1000.0)
    
    median = statistics.median(durations)
    p_min = min(durations)
    p_max = max(durations)
    
    return {
        "cold_ms": round(cold_time, 2),
        "warm_median_ms": round(median, 2),
        "warm_min_ms": round(p_min, 2),
        "warm_max_ms": round(p_max, 2),
        "runs": runs,
        "exit_code": r.returncode
    }

def main():
    binary = sys.argv[1] if len(sys.argv) > 1 else BINARY
    print(f"Measuring ULVO CLI Performance across baseline commands with {binary}...", flush=True)
    results = {}
    for label, args in COMMANDS:
        runs = 3 if "cache" in label else 5
        res = measure_command(binary, args, runs=runs)
        results[label] = res
        print(f"  {label:<18} | Cold: {res['cold_ms']:6.2f} ms | Warm Median: {res['warm_median_ms']:6.2f} ms (Range: {res['warm_min_ms']:5.2f}-{res['warm_max_ms']:5.2f} ms) | Exit: {res['exit_code']}", flush=True)
    
    out_path = r"E:\Workspace\Active\ULVO\docs\audit\cli_performance_baseline.json"
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(results, f, indent=2)
    print(f"\nResults saved to {out_path}", flush=True)

if __name__ == "__main__":
    main()
