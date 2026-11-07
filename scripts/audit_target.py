import os
import sys

sys.stdout.reconfigure(encoding='utf-8')

target = r'E:\Workspace\Active\ULVO\target'
subs = {}
exts = {}
total_target = 0

for r, d, f in os.walk(target):
    for file in f:
        fp = os.path.join(r, file)
        try:
            sz = os.path.getsize(fp)
            total_target += sz
            rel = os.path.relpath(fp, target)
            parts = rel.split(os.sep)
            cat = os.sep.join(parts[:2]) if len(parts) >= 2 else parts[0]
            if cat not in subs:
                subs[cat] = {'size': 0, 'count': 0}
            subs[cat]['size'] += sz
            subs[cat]['count'] += 1
            
            ext = os.path.splitext(file)[1].lower() or '[no_ext]'
            exts[ext] = exts.get(ext, 0) + sz
        except OSError:
            pass

print("=== TARGET BY SUBDIRECTORY ===")
for c, d in sorted(subs.items(), key=lambda x: x[1]['size'], reverse=True):
    sz_mb = d['size'] / (1024**2)
    cnt = d['count']
    print(f"{c:<35} | {sz_mb:9.2f} MB | {cnt:5} files")

print(f"\nTotal Target Size: {total_target / (1024**2):.2f} MB ({total_target / (1024**3):.2f} GB)")

print("\n=== TARGET BY EXTENSION ===")
for e, sz in sorted(exts.items(), key=lambda x: x[1], reverse=True)[:15]:
    print(f"{e:<15} | {sz / (1024**2):9.2f} MB")
