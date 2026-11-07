import os
import time
import sys

def get_dir_size_fast(path, timeout_sec=20):
    total_size = 0
    file_count = 0
    dir_count = 0
    t0 = time.perf_counter()
    stack = [path]
    timed_out = False
    
    while stack:
        if time.perf_counter() - t0 > timeout_sec:
            timed_out = True
            break
        curr = stack.pop()
        try:
            with os.scandir(curr) as it:
                for entry in it:
                    try:
                        if entry.is_symlink():
                            continue
                        if entry.is_dir():
                            dir_count += 1
                            stack.append(entry.path)
                        elif entry.is_file():
                            file_count += 1
                            total_size += entry.stat(follow_symlinks=False).st_size
                    except OSError:
                        pass
        except OSError:
            pass
    elapsed = time.perf_counter() - t0
    return total_size, file_count, dir_count, elapsed, timed_out

def main():
    root = "E:\\"
    try:
        items = sorted(os.listdir(root))
    except Exception as e:
        print(f"Error reading {root}: {e}")
        return

    print(f"Scanning {len(items)} top-level items on E:\\ ...", flush=True)
    results = []
    
    for item in items:
        full = os.path.join(root, item)
        # Skip system protected folders that block user access
        if item in ["$RECYCLE.BIN", "System Volume Information"]:
            results.append((item, "SYS", 0, 0, 0, 0.0, False))
            continue
            
        if os.path.isfile(full):
            try:
                sz = os.path.getsize(full)
                results.append((item, "FILE", sz, 1, 0, 0.0, False))
            except OSError:
                results.append((item, "FILE", 0, 1, 0, 0.0, False))
        elif os.path.isdir(full):
            t_start = time.perf_counter()
            sz, fc, dc, el, to = get_dir_size_fast(full, timeout_sec=15)
            results.append((item, "DIR", sz, fc, dc, el, to))
            if sz > 500 * 1024 * 1024 or to:
                gb = sz / (1024**3)
                print(f"  [Scanned] {item:<30} -> {gb:6.2f} GB ({fc} files, {el:.2f}s, timed_out={to})", flush=True)

    results.sort(key=lambda x: x[2], reverse=True)
    print("\n" + "=" * 90)
    print(f"{'Name':<35} | {'Type':<4} | {'Size (GB)':>9} | {'Files':>8} | {'Time (s)':>8} | {'Status'}")
    print("-" * 90)
    total_e_scanned = 0
    for name, typ, sz, fc, dc, el, to in results:
        gb = sz / (1024**3)
        total_e_scanned += sz
        status = "PARTIAL (>15s)" if to else "COMPLETE"
        if gb > 0.05 or typ == "FILE":
            print(f"{name:<35} | {typ:<4} | {gb:9.2f} | {fc:8} | {el:8.2f} | {status}")
    print("-" * 90)
    print(f"Total Scanned Apparent Logical Size: {total_e_scanned / (1024**3):.2f} GB")

if __name__ == "__main__":
    main()
