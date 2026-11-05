"""Executable-level, isolated root-resolution checks; never installs dependencies.

The output directory must not exist. Copies only the supplied CLI and creates
synthetic registries/configuration there. Live vaults and host settings are unused.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--desktop', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    base = args.out.resolve()
    config = base / 'user config Ω'
    install = base / 'portable installation'
    vault = install / 'vault'
    (vault / 'registry').mkdir(parents=True)
    (vault / 'registry/vault_registry.json').write_text('{}', encoding='utf8')
    user_vault = base / 'selected user vault'
    user_vault.mkdir()
    config.mkdir()
    exe = install / 'target/release/ulvo.exe'
    exe.parent.mkdir(parents=True)
    shutil.copy2(args.binary, exe)
    bin_exe = install / 'bin/ulvo.exe'
    bin_exe.parent.mkdir()
    shutil.copy2(args.binary, bin_exe)
    env = os.environ.copy()
    for key in ['ULVO_CONFIG_ROOT', 'ULVO_VAULT_ROOT']:
        env.pop(key, None)
    env['ULVO_CONFIG_ROOT'] = str(config)
    env['COLUMNS'] = '240'  # Path identity, not wrapping, is under test here.
    rows = []

    def run(label, binary, words, expected_root=None, code=0, overrides=None):
        local = dict(env, **(overrides or {}))
        result = subprocess.run([str(binary), *words], cwd=base, env=local,
                                capture_output=True, encoding='utf8', timeout=20)
        rows.append(dict(label=label, exit=result.returncode, stdout=result.stdout,
                         stderr=result.stderr, args=words))
        (base / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf8')
        assert result.returncode == code, (label, rows[-1])
        if expected_root is not None:
            assert str(expected_root) in result.stdout, (label, rows[-1])
        return result

    run('installed-marker', bin_exe, ['--no-color', '--ascii'], vault)
    run('cargo-marker', exe, ['--no-color', '--ascii'], vault)
    prefs = install / 'config/preferences.json'
    prefs.parent.mkdir()
    prefs.write_text(json.dumps({'vault_path': str(user_vault)}), encoding='utf8')
    run('installation-preferences', exe, ['--no-color', '--ascii'], user_vault)
    (config / 'preferences.json').write_text(json.dumps({'vault_path': str(vault)}), encoding='utf8')
    run('user-preferences-win', exe, ['--no-color', '--ascii'], vault)
    run('environment-wins', exe, ['--no-color', '--ascii'], user_vault,
        overrides={'ULVO_VAULT_ROOT': str(user_vault)})
    run('explicit-wins', exe, ['--vault-root', str(vault), '--no-color', '--ascii'], vault,
        overrides={'ULVO_VAULT_ROOT': str(user_vault)})
    missing = base / 'missing configured vault'
    (config / 'preferences.json').write_text(json.dumps({'vault_path': str(missing)}), encoding='utf8')
    failed = run('missing-fails-closed', exe, ['--json'], code=1)
    assert not failed.stdout.strip() or json.loads(failed.stdout)['error']
    assert not missing.exists() and not (config / 'vault').exists()
    run('missing-config-override-recovery', exe, ['--vault-root', str(vault), '--no-color', '--ascii'], vault)
    if args.desktop:
        run('desktop-missing-fails-before-services', args.desktop.resolve(), [], code=2)
        assert not missing.exists() and not (config / 'vault').exists()
    result = dict(passed=True, checks=len(rows), binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                  scope='Synthetic isolated executable layouts and precedence; no clean-machine certification')
    (base / 'result.json').write_text(json.dumps(result, indent=2), encoding='utf8')
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
