"""Compare CLI presentation/JSON contracts using isolated synthetic projects.

Does not install runtimes, start an agent, reclaim storage or inspect a live vault.
The optional baseline permits independent compatibility comparisons.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary', required=True, type=Path)
    p.add_argument('--baseline', type=Path)
    p.add_argument('--out', required=True, type=Path)
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    root = args.out.resolve()
    project = root/'Demo Ω 开发 combining e\u0301 with a long project name'
    (project/'.ulvo').mkdir(parents=True)
    (project/'.ulvo/manifest.toml').write_text("schema_version = 1\n[project]\nname = 'Demo'\n[runtimes]\npython = '3.11'\n", encoding='utf8')
    vault, config = root/'vault', root/'config'
    env = os.environ.copy()
    env.pop('NO_COLOR', None)
    rows, checks = [], {}
    ansi = re.compile(r'\x1b\[[0-?]*[ -/]*[@-~]')

    def run(label, words, binary=None, overrides=None, expected=None):
        current = env.copy()
        current.update(overrides or {})
        cmd = [str((binary or args.binary).resolve()), '--vault-root', str(vault), '--config-root', str(config)]+words
        r = subprocess.run(cmd, cwd=project, env=current, stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
        out, err = r.stdout.decode('utf8', errors='replace'), r.stderr.decode('utf8', errors='replace')
        rows.append(dict(label=label,args=words,exit=r.returncode,stdout=out,stderr=err))
        (root/'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf8')
        if expected is not None:
            assert r.returncode == expected, (label,r.returncode,err)
        return out, err, r.returncode

    # Deliberate registration is confined to the fixture. Inspection begins only
    # after it completes, with all fixture metadata hashed for preservation.
    run('fixture-register',['project','register',str(project)],expected=0)
    protected = [project/'.ulvo/manifest.toml',vault/'registry/projects.json']
    before = {str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in protected}
    welcome, err, _ = run('welcome',[],expected=0)
    assert not ansi.search(welcome+err) and 'QUICK COMMANDS' in welcome and 'Unknown (not queried)' in welcome
    checks['welcome-is-local-and-redirected-plain'] = True
    out,_,_=run('forced-color',['--color=always'],expected=0)
    assert '\x1b[36m' in out
    checks['explicit-color'] = True
    for label,words,extra in [('no-color',['--color=always','--no-color'],{}),('never',['--color=never'],{}),('no-color-env',['--color=always'],{'NO_COLOR':'1'})]:
        out,err,_=run(label,words,overrides=extra,expected=0)
        assert '\x1b' not in out+err
    checks['no-color-flags-and-environment'] = True
    for words in [['--color=always','--help'],['env','--color=always','--help']]:
        out,_,_=run('colored-help',words,expected=0)
        assert '\x1b[36m' in out
        if words[0]=='--color=always':
            assert all(heading in ansi.sub('',out) for heading in ['Projects and execution:','Environments and runtimes:','Storage and caches:','Diagnostics:','Agent and advanced management:'])
        out,err,_=run('help-no-color',words+['--no-color'],expected=0)
        assert '\x1b' not in out+err
    checks['help-policy-at-root-and-subcommand'] = True
    for command in [[],['ls'],['info'],['env'],['logs'],['agent','status'],['storage','report',str(project)],['migrate','report',str(project)]]:
        out,err,code=run('json-'+('-'.join(command[:2]) or 'welcome'),command+['--json','--color=always'])
        value=json.loads(out)
        assert not err and '\x1b' not in out and out.isascii()
        if args.baseline:
            old,old_err,old_code=run('baseline-json',command+['--json'],binary=args.baseline)
            assert old_code==code and not old_err
            assert json.loads(old)==value, command
    checks['json-purity-and-baseline-values'] = True
    out,err,_=run('error',['info',str(root/'absent'),'--color=always'],expected=1)
    assert not out and '\x1b[31m' in err and 'ulvo --help' in err
    out,err,_=run('error-plain',['info',str(root/'absent'),'--no-color'],expected=1)
    assert not out and '\x1b' not in err
    out,err,_=run('json-error',['info',str(root/'absent'),'--json','--color=always'],expected=1)
    value=json.loads(out)
    assert value['schema_version']==1 and 'error' in value and not err and '\x1b' not in out
    run('parse-error',['unknown-command'],expected=2)
    checks['error-streams-and-exit-codes'] = True
    for words in [[],['ls'],['info'],['env'],['tools'],['agent','status'],['storage','report',str(project)],['migrate','report',str(project)],['--help']]:
        out,err,_=run('narrow',words+['--no-color','--ascii'],overrides={'COLUMNS':'28'},expected=0)
        assert '\x1b' not in out+err
        assert all(len(line)<=28 for line in out.splitlines()), out
        assert '\ufffd' not in out
    checks['narrow-unicode-paths-and-ascii-symbols'] = True
    for a,b in [(['tools'],['inventory']),(['logs'],['logs','list'])]:
        left=run('alias',a+['--json'],expected=0)[0]
        right=run('canonical',b+['--json'],expected=0)[0]
        assert json.loads(left)==json.loads(right)
    checks['aliases'] = True
    assert before=={str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in protected}
    checks['inspection-preserves-fixture-metadata'] = True
    result=dict(passed=True,checks=checks,binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),scope='Synthetic presentation contracts; live CrossModalLab execution is qualified separately')
    (root/'result.json').write_text(json.dumps(result,indent=2),encoding='utf8')
    print(json.dumps(result,indent=2))


if __name__ == '__main__':
    main()
