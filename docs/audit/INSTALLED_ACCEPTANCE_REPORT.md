# Installed Acceptance Report: ULVO v1.2.0

**Audit Date:** 2026-11-08  
**Platform:** Windows 11 Enterprise x64  
**Executed Binary:** `E:\Workspace\Active\ULVO\bin\ulvo.exe`  
**Acceptance Harness:** `scripts/test-installed-pair-acceptance.ps1`  
**Output Directory:** `target/acceptance-installed-20261108/`  
**Result File:** `target/acceptance-installed-20261108/result.json`  
**Verdict:** 100% INSTALLED ACCEPTANCE PASSED (PASS)

---

## 1. Executive Summary

Following atomic deployment of the modernized release binaries to `E:\Workspace\Active\ULVO\bin\`, full installed acceptance testing was executed against the actual global command `ulvo`.

All test stages passed with exit code 0:
- Global path resolution and SHA-256 verification.
- Root and multi-directory execution across 5 distinct working directories.
- Default dashboard rendering, grouped help, semantic colors, and pure JSON output.
- Windows PowerShell 5.1 and PowerShell 7 compatibility.
- Native background agent lifecycle (start, status, duplicate start, restart, graceful shutdown).
- Hermetic project execution in `CrossModalLab` with PyTorch 2.6.0+cu124 and NVIDIA RTX 2050 CUDA verification.

---

## 2. Global Path Resolution & Identity Verification

The global command `ulvo` was queried using Windows native command resolution:

```powershell
where.exe ulvo
# Result: E:\Workspace\Active\ULVO\bin\ulvo.exe
```

Cryptographic hashes of installed executables:
- `bin/ulvo.exe`: `ae113bb2c1876e066f1bf97e9591296435f1aa529cfc3517b3f4a18f6b9c819b`
- `bin/ulvo-agent.exe`: `41154819ab79ded350bc9aae93bf761001262efaf623614a25ee29a87fe88f00`

---

## 3. Multi-Directory Execution Matrix

The deployed CLI was invoked from 5 distinct working directories to verify canonical vault resolution:

| Working Directory | Command Executed | Observed Result | Status |
| :--- | :--- | :--- | :---: |
| `C:\` | `ulvo --version` & `ulvo --json` | Resolved `E:\Workspace\Active\ULVO\vault`; schema 1 | **PASS** |
| `E:\` | `ulvo --version` & `ulvo --json` | Resolved `E:\Workspace\Active\ULVO\vault`; schema 1 | **PASS** |
| `E:\Workspace` | `ulvo --version` & `ulvo --json` | Resolved `E:\Workspace\Active\ULVO\vault`; schema 1 | **PASS** |
| `E:\Workspace\Active\CrossModalLab` | `ulvo --version` & `ulvo --json` | Detected nearest CML project connector | **PASS** |
| `target\acceptance-installed-20261108` | `ulvo --version` & `ulvo --json` | Fallback to authoritative workstation vault | **PASS** |

---

## 4. Background Agent Lifecycle Verification

The native background agent was tested through automated stages:
1. `agent-start`: Daemon started in detached background process with dynamic TCP port `26624`.
2. `independent-first-status`: Python witness verified kernel process times, image path, and extended TCP table.
3. `agent-duplicate-start`: Attempting to start a second agent returned the existing PID without creating duplicate instances.
4. `agent-restart`: Existing agent shut down cleanly with exit code 0; a new instance was spawned and published.
5. `agent-stop`: Authenticated shutdown signal sent; agent exited with code 0 within 1,200 ms; `agent.pid`, `agent.port`, and `agent.instance.json` unlinked cleanly.

---

## 5. Protected Environment & CUDA Qualification: CrossModalLab

Acceptance executed a real PyTorch CUDA tensor operation inside the hermetic `CrossModalLab` virtual environment (`env_crossmodallab_260321b07610`):

```python
import sys, torch, json, platform
x = torch.ones((16, 16), device='cuda')
y = x @ x
torch.cuda.synchronize()
print(json.dumps(dict(
    python=sys.executable,
    python_version=platform.python_version(),
    torch=torch.__version__,
    cuda=torch.cuda.is_available(),
    device=torch.cuda.get_device_name(0),
    tensor_sum=y.sum().item()
)))
```

### Observed Output:
```json
{
  "python": "E:\\Workspace\\Active\\ULVO\\vault\\environments\\python\\env_crossmodallab_260321b07610\\Scripts\\python.exe",
  "python_version": "3.11.16",
  "torch": "2.6.0+cu124",
  "cuda": true,
  "device": "NVIDIA GeForce RTX 2050",
  "tensor_sum": 4096.0
}
```

In addition:
- 19 targeted unit tests executed via `test-installed-pair-acceptance.ps1`: **OK**
- 358 full test suite unit tests executed via `python -m unittest discover -s tests`: **358 passed in 69.824s, 0 failures, 0 errors**.
