import os

scoop_archive = r"C:\Users\hp\scoop\persist\uv\cache\archive-v0"
ulvo_archive = r"E:\Workspace\Active\ULVO\vault\packages\python\uv-cache\archive-v0"

def get_pkg_names(p):
    if not os.path.exists(p): return {}
    pkgs = {}
    for entry in os.listdir(p):
        sub = os.path.join(p, entry)
        if os.path.isdir(sub):
            pkgs[entry] = os.path.getsize(sub) if os.path.isfile(sub) else sum(os.path.getsize(os.path.join(r, f)) for r, _, fs in os.walk(sub) for f in fs)
    return pkgs

scoop_pkgs = get_pkg_names(scoop_archive)
ulvo_pkgs = get_pkg_names(ulvo_archive)

common = set(scoop_pkgs.keys()).intersection(set(ulvo_pkgs.keys()))
print(f"Scoop packages in archive-v0: {len(scoop_pkgs)}, ULVO packages in archive-v0: {len(ulvo_pkgs)}")
print(f"Common package hashes in archive-v0: {len(common)}")
for c in list(common)[:10]:
    print(f"  {c}: Scoop={round(scoop_pkgs[c]/1024/1024, 2)} MB, ULVO={round(ulvo_pkgs[c]/1024/1024, 2)} MB")
