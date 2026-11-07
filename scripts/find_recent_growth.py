import os
import time
from datetime import datetime

# Look for files and directories modified today: 2026-11-07
START_TIME = datetime(2026, 11, 7, 15, 0, 0).timestamp() # 3 PM onwards today

print(f"Scanning E:\\ for items modified after 2026-11-07 15:00:00 (timestamp {START_TIME})...", flush=True)

root = "E:\\"
recent_items = []

for dirpath, dirnames, filenames in os.walk(root, topdown=True):
    # Skip noisy system directories or deep non-ULVO huge trees unless recent
    if any(p in dirpath for p in ["$RECYCLE.BIN", "System Volume Information", "Docker", "WSL"]):
        dirnames.clear()
        continue
        
    for f in filenames:
        fp = os.path.join(dirpath, f)
        try:
            st = os.stat(fp, follow_symlinks=False)
            if st.st_mtime >= START_TIME:
                recent_items.append((fp, st.st_size, st.st_mtime))
        except OSError:
            pass

print(f"Found {len(recent_items)} files modified since 15:00 today.", flush=True)

# Group by directory prefix
dir_summary = {}
for fp, sz, mt in recent_items:
    # get top 3 levels
    parts = fp.split(os.sep)
    prefix = os.sep.join(parts[:4]) if len(parts) >= 4 else os.path.dirname(fp)
    if prefix not in dir_summary:
        dir_summary[prefix] = {"size": 0, "count": 0, "latest": 0}
    dir_summary[prefix]["size"] += sz
    dir_summary[prefix]["count"] += 1
    if mt > dir_summary[prefix]["latest"]:
        dir_summary[prefix]["latest"] = mt

sorted_summary = sorted(dir_summary.items(), key=lambda x: x[1]["size"], reverse=True)
print("\n" + "=" * 95)
print(f"{'Path Prefix':<55} | {'Size (MB)':>10} | {'Files':>6} | {'Latest Modified'}")
print("-" * 95)
total_recent = 0
for prefix, data in sorted_summary:
    mb = data["size"] / (1024 * 1024)
    total_recent += data["size"]
    latest_str = datetime.fromtimestamp(data["latest"]).strftime("%Y-%m-%d %H:%M:%S")
    if mb > 1.0:
        print(f"{prefix:<55} | {mb:10.2f} | {data['count']:6} | {latest_str}")
print("-" * 95)
print(f"Total Recent Growth Identified: {total_recent / (1024**3):.2f} GB ({total_recent / (1024**2):.2f} MB)")
