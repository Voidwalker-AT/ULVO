"""Read-only native/authenticated witness for the frozen Windows beta agent.

Requires explicit vault, agent and fresh output paths. Never starts/stops a
process, creates credentials, edits publications or reconciles environments.
"""
import argparse
import ctypes
from ctypes import wintypes as W
import hashlib
import json
import os
from pathlib import Path
import socket
import struct
import sys
import time


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def key(path):
    return os.path.normcase(os.path.normpath(str(path).removeprefix('\\\\?\\')))


def identity(path):
    stat = path.stat()
    return [stat.st_dev, stat.st_ino]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--vault', required=True, type=Path)
    parser.add_argument('--agent', required=True, type=Path)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--expected-hash', type=str, default='41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00')
    args = parser.parse_args()
    if args.out.exists():
        raise ValueError('Existing witness evidence is preserved; use fresh output')
    result = dict(passed=False)
    handle = None
    try:
        if sys.platform != 'win32':
            raise ValueError('Native witness requires Windows')
        vault, agent = args.vault.resolve(strict=True), args.agent.resolve(strict=True)
        record = json.loads((vault/'agent.instance.json').read_text(encoding='utf8'))
        result['identity'] = record
        assert record['protocol'] == 2 and record['port'] > 0
        assert key(record['vault_root']) == key(vault)
        assert key(record['executable']) == key(agent)
        assert identity(vault) == [record['vault_volume'], record['vault_index']]
        assert identity(agent) == [record['executable_volume'], record['executable_index']]
        assert sha(agent) == (args.expected_hash or '41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00')
        kernel = ctypes.WinDLL('kernel32', use_last_error=True)
        kernel.OpenProcess.argtypes = [W.DWORD, W.BOOL, W.DWORD]
        kernel.OpenProcess.restype = W.HANDLE
        kernel.CloseHandle.argtypes = [W.HANDLE]
        kernel.GetProcessTimes.argtypes = [W.HANDLE]+[ctypes.POINTER(W.FILETIME)]*4
        kernel.QueryFullProcessImageNameW.argtypes = [W.HANDLE, W.DWORD, W.LPWSTR, ctypes.POINTER(W.DWORD)]
        kernel.WaitForSingleObject.argtypes = [W.HANDLE, W.DWORD]
        handle = kernel.OpenProcess(0x1000 | 0x100000, False, record['pid'])
        assert handle, 'Native process inspection unavailable'
        times = [W.FILETIME() for _ in range(4)]
        assert kernel.GetProcessTimes(handle, *[ctypes.byref(t) for t in times])
        created = (times[0].dwHighDateTime << 32) | times[0].dwLowDateTime
        assert created == record['created'] and kernel.WaitForSingleObject(handle, 0) == 258
        name, size = ctypes.create_unicode_buffer(32768), W.DWORD(32768)
        assert kernel.QueryFullProcessImageNameW(handle, 0, name, ctypes.byref(size))
        assert key(name.value) == key(agent)
        table = ctypes.WinDLL('iphlpapi').GetExtendedTcpTable
        table.argtypes = [ctypes.c_void_p, ctypes.POINTER(W.DWORD), W.BOOL, W.ULONG, ctypes.c_int, W.ULONG]
        table.restype = W.DWORD
        with socket.create_connection(('127.0.0.1', record['port']), timeout=2) as stream:
            stream.settimeout(2)
            stream.sendall(b'{')  # Only this public byte precedes native peer proof.
            local, peer = stream.getsockname(), stream.getpeername()
            deadline, matched = time.monotonic()+.2, False
            while True:
                size = W.DWORD()
                assert table(None, ctypes.byref(size), False, 2, 5, 0) == 122
                assert 4 <= size.value <= 16*1024*1024
                buffer = ctypes.create_string_buffer(size.value)
                code = table(buffer, ctypes.byref(size), False, 2, 5, 0)
                if code != 122:
                    assert code == 0
                    count = struct.unpack_from('I', buffer.raw)[0]
                    assert count <= (len(buffer.raw)-4)//24
                    for index in range(count):
                        state, la, lp, ra, rp, pid = struct.unpack_from('6I', buffer.raw, 4+index*24)
                        if (state == 5 and pid == record['pid']
                                and socket.inet_ntoa(struct.pack('I', la)) == peer[0]
                                and socket.ntohs(lp & 65535) == peer[1]
                                and socket.inet_ntoa(struct.pack('I', ra)) == local[0]
                                and socket.ntohs(rp & 65535) == local[1]):
                            matched = True
                if matched:
                    break
                if time.monotonic() >= deadline:
                    raise ValueError('Native peer proof failed; credential withheld')
                time.sleep(.005)
            assert kernel.WaitForSingleObject(handle, 0) == 258
            token = (vault/'agent.token').read_text(encoding='utf8').strip()
            request = json.dumps(dict(auth_token=token, action=dict(action='status'),
                                      expected_instance=record['instance_id'])).encode()+b'\n'
            assert request.startswith(b'{')
            stream.sendall(request[1:])
            body = b''
            while True:
                chunk = stream.recv(65536)
                if not chunk:
                    break
                body += chunk
                assert len(body) <= 65536
        response = json.loads(body)
        assert response['success'] and response['identity'] == record
        assert response['data']['operational'] and response['data']['pid'] == record['pid']
        assert key(response['data']['vault_root']) == key(vault)
        assert kernel.WaitForSingleObject(handle, 0) == 258
        result.update(passed=True, native_process_lifetime_verified=True,
                      native_server_flow_owner_verified=True, authenticated_response=response)
    except Exception as error:
        result['error'] = type(error).__name__+': '+str(error)
    finally:
        if handle:
            kernel.CloseHandle(handle)
    args.out.write_text(json.dumps(result, indent=2), encoding='utf8')
    print('Independent agent status witness:', result['passed'])
    return 0 if result['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
