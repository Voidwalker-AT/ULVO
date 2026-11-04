"""Bounded executable-level CLI qualification. Does not install or reclaim anything.

Use an existing managed Python with psutil. The project must already be managed;
no dependencies, environments, models or connectors are created by this harness.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--vault', type=Path, required=True)
    parser.add_argument('--project', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    config = args.out / 'isolated config space Ω'
    registry = args.vault / 'registry/projects.json'
    protected = [registry, args.project / '.ulvo/manifest.toml', args.project / 'requirements.lock']
    def snapshot():
        return {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in protected}
    before = snapshot()
    rows, checks = [], {}
    env = os.environ.copy()
    env['PYTHONDONTWRITEBYTECODE'] = '1'
    env['HF_HUB_OFFLINE'] = '1'
    env['TRANSFORMERS_OFFLINE'] = '1'
    # Prove that basic CLI startup does not require host Python/Node/Rust/GCC.
    env['PATH'] = str(Path(os.environ.get('SystemRoot', 'C:/Windows')) / 'System32')
    def run(label, words, cwd=None, code=0, as_json=False, timeout=60, vault=None):
        command = [str(args.binary.resolve()), '--vault-root', str((vault or args.vault).resolve()),
                   '--config-root', str(config.resolve())] + words
        started = time.perf_counter_ns()
        p = subprocess.run(command, cwd=cwd or args.out, env=env, capture_output=True,
                           text=True, encoding='utf8', errors='replace', timeout=timeout)
        rows.append(dict(label=label, args=words, exit=p.returncode,
                         elapsed_ms=(time.perf_counter_ns()-started)/1e6,
                         stdout=p.stdout, stderr=p.stderr))
        (args.out / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf8')
        assert p.returncode == code, (label, p.returncode, p.stderr)
        if as_json:
            assert not p.stderr, (label, 'unexpected stderr', p.stderr)
            return json.loads(p.stdout)
        return p
    checks['version-with-system-only-path'] = run('version', ['--version']).stdout.strip() == 'ulvo 1.2.0'
    assert checks['version-with-system-only-path']
    status = run('bare-status', ['--json'], as_json=True)
    checks['bare-json-schema'] = status['schema_version'] == 1
    listing = run('read-only-ls', ['ls', '--json'], as_json=True)
    assert isinstance(listing, list)
    checks['registry-list-returned'] = len(listing) > 0
    info = run('current-info', ['info', '--json'], cwd=args.project, as_json=True)
    explicit = run('explicit-info', ['project', 'inspect', str(args.project), '--json'], as_json=True)
    assert info == explicit
    nested = args.project / 'scripts'
    if nested.is_dir():
        assert run('nested-info', ['info', '--json'], cwd=nested, as_json=True) == explicit
    checks['current-and-explicit-inspection-equivalent'] = True
    assert run('env-default', ['env', '--json'], cwd=args.project, as_json=True) == run('env-explicit', ['env', 'status', str(args.project), '--json'], as_json=True)
    checks['environment-default-equivalent'] = True
    assert run('tools-alias', ['tools', '--json'], as_json=True) == run('inventory-legacy', ['inventory', '--json'], as_json=True)
    checks['tools-alias-equivalent'] = True
    assert run('logs-default', ['logs', '--json'], as_json=True) == run('logs-list', ['logs', 'list', '--json'], as_json=True)
    checks['logs-default-equivalent'] = True
    unknown = args.out / 'unregistered nested fixture'
    unknown.mkdir()
    (unknown/'Cargo.toml').write_text('[package]\nname="unregistered"\n', encoding='utf8')
    run('missing-current-project', ['info'], cwd=unknown, code=1)
    invalid = run('invalid-path-json', ['info', str(args.out/'absent'), '--json'], code=1)
    assert 'error' in json.loads(invalid.stdout) and not invalid.stderr
    run('invalid-command-exit', ['not-a-command'], code=2)
    checks['error-exit-codes-and-streams'] = True
    # None of the inspection commands may create diagnostics/config or update the registry.
    checks['inspections-create-no-config'] = not config.exists()
    checks['inspections-preserve-inputs'] = snapshot() == before
    assert checks['inspections-create-no-config'] and checks['inspections-preserve-inputs']
    empty = args.out / 'empty vault'
    isolated = args.out / 'standalone project Ω space'
    (isolated/'.ulvo').mkdir(parents=True)
    (isolated/'.ulvo/manifest.toml').write_text('schema_version=1\n[project]\nname="offline fixture"\n[runtimes]\npython="3.11"\n', encoding='utf8')
    # A connector-only inspection must not need uv or create the empty vault/config.
    p = run('offline-no-runtime-info', ['info', str(isolated.resolve()), '--json'], vault=empty)
    assert json.loads(p.stdout)['ulvo_manifest'] is not None
    missing = run('missing-environment-status', ['env', '--json'], cwd=isolated, as_json=True, vault=empty)
    assert not missing['is_materialized'] and missing['python_executable'] is None
    assert not empty.exists() and not config.exists()
    checks['offline-inspection-and-missing-runtime-no-install'] = True
    run('current-python-version', ['run', '--', 'python', '--version'], cwd=args.project)
    code = 'import sys,torch,json; x=torch.ones((16,16),device="cuda"); y=x@x; torch.cuda.synchronize(); print(json.dumps({"python":sys.executable,"torch":torch.__version__,"cuda":torch.cuda.is_available(),"device":torch.cuda.get_device_name(0),"tensor_sum":y.sum().item()}))'
    gpu = run('bounded-cuda', ['run', '--', 'python', '-c', code], cwd=args.project, timeout=120)
    gpu_data = json.loads(gpu.stdout.strip().splitlines()[-1])
    assert gpu_data['cuda'] and 'RTX 2050' in gpu_data['device'] and gpu_data['tensor_sum'] == 4096
    assert 'vault' in gpu_data['python'].lower() and '+cu' in gpu_data['torch']
    checks['managed-python-pytorch-cuda-rtx2050-compute'] = True
    tests = run('crossmodallab-regression', ['run', '--', 'python', '-m', 'unittest',
                'tests.test_config_portability', 'tests.test_scorer_verification', '-v'], cwd=args.project, timeout=120)
    assert 'Ran 19 tests' in tests.stderr and 'OK' in tests.stderr
    checks['crossmodallab-19-tests'] = True
    child = run('child-exit-code', ['run', '--', 'python', '-c', 'raise SystemExit(7)'], cwd=args.project, code=7)
    checks['child-exit-code-preserved'] = child.returncode == 7
    checks['protected-files-preserved'] = snapshot() == before
    checks['no-local-venv'] = not (args.project/'.venv').exists()
    assert all(checks.values()), checks
    result = dict(passed=True, checks=checks, binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                  scope='Same-host CLI qualification; no installer or clean-machine certification')
    (args.out/'result.json').write_text(json.dumps(result,indent=2),encoding='utf8')
    print(json.dumps(result,indent=2))


if __name__ == '__main__':
    main()
