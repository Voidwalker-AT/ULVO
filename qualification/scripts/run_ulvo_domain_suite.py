import argparse, json, os, pathlib, shutil, subprocess, sys, tempfile

def run_ulvo(ulvo_bin, vault, args, extra_env=None):
    env = os.environ.copy()
    env['ULVO_VAULT_ROOT'] = str(vault)
    env['ULVO_CONFIG_ROOT'] = str(vault / 'config')
    if extra_env:
        env.update(extra_env)
    cmd = [ulvo_bin, '--vault-root', str(vault), '--config-root', str(vault / 'config')] + args
    r = subprocess.run(cmd, capture_output=True, text=True, encoding='utf-8', errors='replace', env=env, timeout=120)
    return r.returncode, r.stdout.strip(), r.stderr.strip()

def check(name, cond, detail=''):
    return {'check': name, 'passed': bool(cond), 'detail': detail}

def suite_identity_catalog(ulvo_bin, vault):
    checks = []
    rc, out, _ = run_ulvo(ulvo_bin, vault, ['--version'])
    checks.append(check('cli_version_nonzero_empty', rc == 0 and out.startswith('ulvo '), out))

    rc, out, _ = run_ulvo(ulvo_bin, vault, ['resource', 'distributions', '--json'])
    dists = json.loads(out) if rc == 0 else []
    vendors = {d['vendor']: d['acquisition_support'] for d in dists}
    checks.append(check('distributions_enumerated', len(dists) >= 8, f'count={len(dists)}'))
    checks.append(check('oracle_discovery_only', vendors.get('oracle-jdk') == 'discovery_only', str(vendors.get('oracle-jdk'))))
    checks.append(check('redhat_discovery_only', vendors.get('redhat-openjdk') == 'discovery_only', str(vendors.get('redhat-openjdk'))))

    rc, out, err = run_ulvo(ulvo_bin, vault, ['resource', 'acquire', 'java', '--vendor', 'oracle-jdk', '--version', '21', '--json'])
    checks.append(check('oracle_acquire_refused', rc != 0 and 'DISCOVERY_ONLY' in (out + err), (out + err)[:180]))
    return checks

def suite_state_selection(ulvo_bin, vault):
    checks = []
    # 1. Metadata-only package semantics & wrong-kind selection guard
    rc, out, err = run_ulvo(ulvo_bin, vault, ['resource', 'acquire', 'torch', '--vendor', 'pytorch-wheels', '--version', '2.6.0', '--abi', 'cp312', '--variant', 'cpu', '--offline', '--json'])
    rec = json.loads(out).get('record', {}) if rc == 0 else {}
    cid = rec.get('canonical_id', '')
    checks.append(check('metadata_only_package_honest', rc == 0 and rec.get('verified') is False and rec.get('archive_sha256') is None and rec.get('metadata', {}).get('resource_state') == 'metadata_only', json.dumps(rec.get('metadata'))))

    rc_sel, out_sel, err_sel = run_ulvo(ulvo_bin, vault, ['resource', 'select', cid, '--json'])
    checks.append(check('wrong_kind_select_refused', rc_sel != 0 and 'WRONG_RESOURCE_KIND' in (out_sel + err_sel), (out_sel + err_sel)[:180]))

    # 2. Missing explicit override fails closed
    rc_ov, out_ov, _ = run_ulvo(ulvo_bin, vault, ['resource', 'resolve', 'python', '--override', 'python:python@missing:9.9.9:windows-x86_64:default:default', '--json'])
    ov_j = json.loads(out_ov) if rc_ov == 0 else {}
    checks.append(check('missing_override_fails_closed', ov_j.get('selected_canonical_id') is None and 'EXPLICIT_OVERRIDE_UNAVAILABLE' in ov_j.get('reason', ''), ov_j.get('reason', '')))

    # 3. Unsatisfied .python-version fails closed
    proj = vault / 'proj_unsat'
    proj.mkdir(parents=True, exist_ok=True)
    (proj / '.python-version').write_text('3.99.0\n', encoding='utf-8')
    rc_c, out_c, _ = run_ulvo(ulvo_bin, vault, ['resource', 'resolve', 'python', '--project', str(proj), '--json'])
    c_j = json.loads(out_c) if rc_c == 0 else {}
    checks.append(check('unsatisfied_compat_fails_closed', c_j.get('selected_canonical_id') is None and 'PROJECT_COMPATIBILITY_UNSATISFIED' in c_j.get('reason', ''), c_j.get('reason', '')))

    # 4. Corrupt registry fails closed on mutation without wiping state
    reg_p = vault / 'state' / 'resource_registry.json'
    orig_reg = reg_p.read_text(encoding='utf-8')
    reg_p.write_text('{corrupt_json', encoding='utf-8')
    rc_cor, out_cor, err_cor = run_ulvo(ulvo_bin, vault, ['resource', 'acquire', 'numpy', '--vendor', 'pytorch-wheels', '--version', '2.2.0', '--abi', 'cp312', '--variant', 'cpu', '--offline', '--json'])
    still_corrupt = reg_p.read_text(encoding='utf-8') == '{corrupt_json'
    reg_p.write_text(orig_reg, encoding='utf-8')
    checks.append(check('corrupt_registry_fails_closed', rc_cor != 0 and 'STATE_CORRUPT' in (out_cor + err_cor) and still_corrupt, (out_cor + err_cor)[:180]))
    return checks

def suite_removal_storage(ulvo_bin, vault):
    checks = []
    # Acquire disposable metadata resource, test plan tamper rejection, then valid removal
    rc, out, _ = run_ulvo(ulvo_bin, vault, ['resource', 'acquire', 'torch', '--vendor', 'pytorch-wheels', '--version', '2.6.0', '--abi', 'cp312', '--variant', 'cu124', '--offline', '--json'])
    cid = json.loads(out)['record']['canonical_id'] if rc == 0 else ''
    ok_f = vault / 'ok_plan.json'
    rc_p, out_p, _ = run_ulvo(ulvo_bin, vault, ['resource', 'remove', cid, '--plan-out', str(ok_f), '--json'])
    plan = json.loads(out_p) if rc_p == 0 else {}
    checks.append(check('remove_plan_generated', rc_p == 0 and plan.get('allowed') is True and bool(plan.get('plan_hash')), plan.get('plan_id', '')))

    bad_plan = dict(plan); bad_plan['plan_hash'] = '0000tampered'
    bad_f = vault / 'bad_plan.json'; bad_f.write_text(json.dumps(bad_plan), encoding='utf-8')
    rc_b, out_b, err_b = run_ulvo(ulvo_bin, vault, ['resource', 'remove', '--apply-plan', str(bad_f), '--json'])
    checks.append(check('tampered_plan_rejected', rc_b != 0 and 'PLAN_HASH_MISMATCH' in (out_b + err_b), (out_b + err_b)[:160]))

    rc_ok, out_ok, _ = run_ulvo(ulvo_bin, vault, ['resource', 'remove', '--apply-plan', str(ok_f), '--json'])
    checks.append(check('valid_plan_removed', rc_ok == 0 and json.loads(out_ok).get('removed') is True, out_ok[:160]))

    # Storage governance truthful fields
    rc_s, out_s, _ = run_ulvo(ulvo_bin, vault, ['resource', 'storage', '--json'])
    sg = json.loads(out_s) if rc_s == 0 else {}
    checks.append(check('storage_governance_truthful_fields', rc_s == 0 and 'unique_merged_identities_count' in sg and 'duplicate_disk_directories' in sg, str(list(sg.keys()))))
    return checks

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--ulvo-bin', default=os.environ.get('ULVO_QUAL_BIN') or shutil.which('ulvo') or 'ulvo')
    ap.add_argument('--suite', choices=['identity_catalog', 'state_selection', 'removal_storage', 'all'], default='all')
    args = ap.parse_args()

    tmp = pathlib.Path(tempfile.mkdtemp(prefix='ulvo_perm_qual_'))
    try:
        checks = []
        if args.suite in ('identity_catalog', 'all'):
            checks += suite_identity_catalog(args.ulvo_bin, tmp)
        if args.suite in ('state_selection', 'all'):
            checks += suite_state_selection(args.ulvo_bin, tmp)
        if args.suite in ('removal_storage', 'all'):
            checks += suite_removal_storage(args.ulvo_bin, tmp)
        passed = sum(1 for c in checks if c['passed'])
        failed = len(checks) - passed
        print(json.dumps({'ulvo_bin': args.ulvo_bin, 'suite': args.suite, 'passed': passed, 'failed': failed, 'checks': checks}, indent=2))
        sys.exit(0 if failed == 0 else 1)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

if __name__ == '__main__':
    main()
