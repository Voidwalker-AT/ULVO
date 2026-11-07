import os, sys, ctypes
from ctypes import wintypes

_GetCompressedFileSizeW = ctypes.windll.kernel32.GetCompressedFileSizeW
_GetCompressedFileSizeW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]
_GetCompressedFileSizeW.restype = wintypes.DWORD

FILE_ATTRIBUTE_REPARSE_POINT = 0x0400

def get_file_allocated_size(path):
    high = wintypes.DWORD(0)
    low = _GetCompressedFileSizeW(path, ctypes.byref(high))
    if low == 0xFFFFFFFF and ctypes.GetLastError() != 0:
        return os.path.getsize(path)
    return (high.value << 32) + low

def is_reparse_point(path):
    try:
        attrs = ctypes.windll.kernel32.GetFileAttributesW(path)
        if attrs == 0xFFFFFFFF:
            return False
        return bool(attrs & FILE_ATTRIBUTE_REPARSE_POINT)
    except:
        return False

print("Allocated size test:", get_file_allocated_size(r"E:\WSL\ext4.vhdx"), "Logical:", os.path.getsize(r"E:\WSL\ext4.vhdx"))
