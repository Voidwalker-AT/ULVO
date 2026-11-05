"""Windows lifecycle qualification using only fresh owned fixture installations.

Requires existing psutil and an existing Python runtime. Never targets a live vault
or installed process. Fault helper is an explicitly built test executable.
"""
import argparse,ctypes,hashlib,json,os,shutil,socket,subprocess,sys,time,secrets
from pathlib import Path
from ctypes import wintypes as W
import psutil

def main():
    ap=argparse.ArgumentParser(description=__doc__)
    for name in ['cli','agent','legacy-agent','fault-helper','out']:ap.add_argument('--'+name,type=Path,required=True)
    a=ap.parse_args();a.out.mkdir(parents=True,exist_ok=False);out=a.out.resolve();commands=[];checks={};owned=[];completed=False
    digest=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
    normal=lambda p:os.path.normcase(os.path.normpath(str(p).removeprefix('\\\\?\\')))
    kernel=ctypes.WinDLL('kernel32',use_last_error=True)
    kernel.OpenProcess.argtypes=[W.DWORD,W.BOOL,W.DWORD];kernel.OpenProcess.restype=W.HANDLE
    kernel.GetProcessTimes.argtypes=[W.HANDLE]+[ctypes.POINTER(W.FILETIME)]*4;kernel.CloseHandle.argtypes=[W.HANDLE]
    kernel.TerminateProcess.argtypes=[W.HANDLE,W.UINT];kernel.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD]
    kernel.QueryFullProcessImageNameW.argtypes=[W.HANDLE,W.DWORD,W.LPWSTR,ctypes.POINTER(W.DWORD)]
    def identity(pid):
        p=psutil.Process(pid);h=kernel.OpenProcess(0x1000|0x100000,False,pid)
        if not h:raise OSError(ctypes.get_last_error(),'owned process evidence unavailable')
        try:
            times=[W.FILETIME() for _ in range(4)];assert kernel.GetProcessTimes(h,*[ctypes.byref(t) for t in times]);created=(times[0].dwHighDateTime<<32)|times[0].dwLowDateTime
        finally:kernel.CloseHandle(h)
        return dict(pid=pid,created=created,exe=p.exe(),arguments=p.cmdline())
    def alive(who):
        try:
            current=identity(who['pid']);return current['created']==who['created'] and normal(current['exe'])==normal(who['exe'])
        except (psutil.Error,OSError):return False
    def fixture(label,agent=None):
        f=out/label;(f/'bin').mkdir(parents=True);(f/'vault/registry').mkdir(parents=True);(f/'workspace').mkdir();(f/'config').mkdir()
        (f/'.ulvo-lifecycle-fixture').write_text('owned-test-only')
        (f/'config/preferences.json').write_text(json.dumps(dict(vault_path=str(f/'vault'))))
        (f/'vault/registry/projects.json').write_text(json.dumps(dict(schema_version=1,last_updated_utc='owned-fixture',workspace_root=str(f/'workspace'),workspace_roots=[],excluded_patterns=[],projects=[],inaccessible_paths=[])))
        shutil.copy2(a.cli,f/'bin/ulvo.exe')
        if agent:shutil.copy2(agent,f/'bin/ulvo-agent.exe')
        return f
    def env(f,mode=None):
        e=os.environ.copy();e.pop('ULVO_VAULT_ROOT',None);e['ULVO_CONFIG_ROOT']=str(f/'user-config');e['PYTHONDONTWRITEBYTECODE']='1';e['TEMP']=str(out/'temp');e['TMP']=e['TEMP'];Path(e['TEMP']).mkdir(exist_ok=True)
        if mode:e['ULVO_AGENT_TEST_FAULT']=mode
        else:e.pop('ULVO_AGENT_TEST_FAULT',None)
        return e
    def run(f,label,words,code=0,mode=None):
        start=time.monotonic();seen={}
        p=subprocess.Popen([str(f/'bin/ulvo.exe'),*words,'--json'],env=env(f,mode),cwd=f,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        root=psutil.Process(p.pid)
        while p.poll() is None:
            try:
                for q in root.children(recursive=True):
                    if normal(q.exe())==normal(f/'bin/ulvo-agent.exe'):
                        who=identity(q.pid);seen[who['pid']]=who
            except (psutil.Error,OSError):pass
            if time.monotonic()-start>15:raise AssertionError(('CLI deadline',label))
            time.sleep(.02)
        stdout,stderr=p.communicate();row=dict(label=label,words=words,exit=p.returncode,seconds=time.monotonic()-start,stdout=stdout.decode('utf8'),stderr=stderr.decode('utf8'),agent_processes=list(seen.values()))
        commands.append(row);owned.extend(w for w in seen.values() if w not in owned);(out/'commands.json').write_text(json.dumps(commands,indent=2))
        assert p.returncode==code,(label,row)
        return json.loads(row['stdout']) if row['stdout'].strip() else row
    def rpc(f,action,port=None,token=None,instance=None):
        v=f/'vault';record=json.loads((v/'agent.instance.json').read_text(encoding='utf8')) if (v/'agent.instance.json').exists() else None
        port=port or int((v/'agent.port').read_text(encoding='utf8'));token=token or (v/'agent.token').read_text(encoding='utf8').strip()
        req=dict(auth_token=token,action=dict(action=action))
        if instance or record:req['expected_instance']=instance or record['instance_id']
        with socket.create_connection(('127.0.0.1',port),timeout=2) as s:
            s.settimeout(3);s.sendall((json.dumps(req)+'\n').encode());data=b''
            while True:
                part=s.recv(65536)
                if not part:break
                data+=part
        return json.loads(data)
    def record(f,foreground=False):
        r=json.loads((f/'vault/agent.instance.json').read_text(encoding='utf8'));who=identity(r['pid']);expected=f/('bin/ulvo.exe' if foreground else 'bin/ulvo-agent.exe');assert who['created']==r['created'] and normal(who['exe'])==normal(expected);owned.append(who);return r,who
    def crash_owned(who):
        assert Path(who['exe']).resolve().is_relative_to(out) and alive(who)
        h=kernel.OpenProcess(0x1000|0x100000|1,False,who['pid']);assert h
        try:
            times=[W.FILETIME() for _ in range(4)];assert kernel.GetProcessTimes(h,*[ctypes.byref(t) for t in times]);assert (times[0].dwHighDateTime<<32)|times[0].dwLowDateTime==who['created']
            name=ctypes.create_unicode_buffer(32768);size=W.DWORD(32768);assert kernel.QueryFullProcessImageNameW(h,0,name,ctypes.byref(size));assert normal(name.value)==normal(who['exe'])
            assert kernel.TerminateProcess(h,91);assert kernel.WaitForSingleObject(h,3000)==0
        finally:kernel.CloseHandle(h)
    base=Path(getattr(sys,'_base_executable',sys.executable)).resolve()
    sentinel=subprocess.Popen([str(base),'-B','-c','import sys; sys.stdin.buffer.read(1)'],stdin=subprocess.PIPE,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    sentinel_identity=identity(sentinel.pid);survival=[]
    def survives(label):
        assert alive(sentinel_identity),label;survival.append(label)
    try:
        f=fixture('matched',a.agent)
        concurrent=[subprocess.Popen([str(f/'bin/ulvo.exe'),'agent','start','--json'],env=env(f),cwd=f,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE) for _ in range(2)]
        replies=[]
        for index,p in enumerate(concurrent):
            stdout,stderr=p.communicate(timeout=10);commands.append(dict(label='simultaneous-start-'+str(index),exit=p.returncode,stdout=stdout.decode(),stderr=stderr.decode()));assert p.returncode==0;replies.append(json.loads(stdout))
        assert replies[0]['pid']==replies[1]['pid'];checks['simultaneous-start-single-instance']=True
        run(f,'auto-start',['agent','start']);r,who=record(f)
        assert r['port']>0 and rpc(f,'status')['data']['operational'];checks['automatic-port-authenticated-native-identity']=True
        # The external development CLI has its own adjacent agent, but must
        # recognize the exact trusted agent under this explicitly selected vault.
        external=subprocess.run([str(a.cli),'--vault-root',str(f/'vault'),'agent','status','--json'],env=env(f),cwd=f,capture_output=True,timeout=5)
        commands.append(dict(label='external-cli-explicit-vault',exit=external.returncode,stdout=external.stdout.decode(),stderr=external.stderr.decode()))
        assert external.returncode==0 and json.loads(external.stdout)['is_running'];checks['external-cli-explicit-vault-matched-agent']=True
        for index in range(40):
            assert run(f,'repeated-peer-ownership-'+str(index),['agent','status'])['is_running']
        checks['repeated-accepted-flow-ownership']=True
        run(f,'duplicate-client',['agent','start']);assert record(f)[0]['pid']==r['pid'];checks['duplicate-client-single-instance']=True
        duplicate=subprocess.run([str(f/'bin/ulvo-agent.exe'),'run','--port','0','--vault',str(f/'vault')],env=env(f),capture_output=True,timeout=5);assert duplicate.returncode!=0;checks['duplicate-server-refused']=True
        run(f,'reconciliation',['agent','reconcile']);checks['isolated-reconciliation']=True
        saved={n:(f/'vault'/n).read_bytes() for n in ['agent.instance.json','agent.pid','agent.port','agent.token']}
        mutations=[('invalid-token','agent.token',b'invalid-test-token'),('missing-token','agent.token',None),('malformed-pid','agent.pid',b'bad'),('missing-pid','agent.pid',None),('stale-pid','agent.pid',b'4294967295'),('non-agent-pid','agent.pid',str(sentinel.pid).encode()),('malformed-port','agent.port',b'bad'),('missing-port','agent.port',None),('zero-port','agent.port',b'0'),('stale-port','agent.port',b'1')]
        for label,name,value in mutations:
            p=f/'vault'/name
            if value is None:p.unlink()
            else:p.write_bytes(value)
            run(f,label,['agent','stop'],1);survives(label);assert alive(who)
            if label=='invalid-token':run(f,'invalid-token-reconciliation',['agent','reconcile'],1)
            if label in ['invalid-token','zero-port']:run(f,label+'-start',['agent','start'],1)
            assert (not p.exists()) if value is None else p.read_bytes()==value
            p.write_bytes(saved[name]);checks[label+'-refused-with-survival']=True
        for label,change in [('reused-pid-creation',dict(created=r['created']-1)),('wrong-instance',dict(instance_id='0'*64)),('wrong-vault',dict(vault_root=str(f/'workspace'))),('wrong-executable',dict(executable=str(base))),('malformed-instance',None),('non-agent-full-record',dict(pid=sentinel.pid,created=sentinel_identity['created'])),('inspection-unavailable',dict(pid=4294967295))]:
            p=f/'vault/agent.instance.json';changed=dict(r,**(change or {}));p.write_text('{bad' if change is None else json.dumps(changed))
            if label=='non-agent-full-record':(f/'vault/agent.pid').write_text(str(sentinel.pid))
            if label=='inspection-unavailable':(f/'vault/agent.pid').write_text('4294967295')
            run(f,label,['agent','stop'],1);survives(label);assert alive(who);p.write_bytes(saved['agent.instance.json']);(f/'vault/agent.pid').write_bytes(saved['agent.pid']);checks[label+'-refused-with-survival']=True
        with socket.socket() as other:
            other.bind(('127.0.0.1',0));other.listen();other.settimeout(3);redirect=dict(r,port=other.getsockname()[1]);(f/'vault/agent.instance.json').write_text(json.dumps(redirect));(f/'vault/agent.port').write_text(str(redirect['port']))
            run(f,'foreign-process-endpoint',['agent','stop'],1);connection,_=other.accept()
            with connection:
                connection.settimeout(2);received=b''
                while True:
                    chunk=connection.recv(4096)
                    if not chunk:break
                    received+=chunk
                assert received==b'{',('Unexpected public-probe payload length',len(received))  # Public prefix only; no action/token.
            assert alive(who);survives('foreign-process-endpoint');(f/'vault/agent.instance.json').write_bytes(saved['agent.instance.json']);(f/'vault/agent.port').write_bytes(saved['agent.port']);checks['foreign-endpoint-refused-before-token-transmission']=True
        run(f,'restart',['agent','restart']);r2,who2=record(f);assert r2['instance_id']!=r['instance_id'] and not alive(who);checks['verified-restart']=True
        crash_owned(who2);run(f,'restart-after-crash',['agent','restart']);r3,who3=record(f);assert r3['instance_id']!=r2['instance_id'];checks['restart-after-owned-crash']=True
        run(f,'graceful-stop',['agent','stop']);assert not alive(who3);assert not (f/'vault/agent.instance.json').exists();survives('valid-agent-shutdown');checks['observed-graceful-shutdown']=True
        f=fixture('pid-only-no-instance',a.agent);(f/'vault/agent.pid').write_text(str(sentinel.pid));(f/'vault/agent.port').write_text('0');run(f,'pid-only-no-instance',['agent','stop'],1);survives('pid-only-no-instance');assert not (f/'vault/agent.token').exists();checks['pid-file-alone-never-authorizes']=True
        f=fixture('missing-executable');run(f,'missing-executable',['agent','start'],1);checks['missing-executable-fails']=True
        f=fixture('explicit-port',a.agent)
        with socket.socket() as reserve:reserve.bind(('127.0.0.1',0));port=reserve.getsockname()[1]
        agent=subprocess.Popen([str(f/'bin/ulvo-agent.exe'),'run','--port',str(port),'--vault',str(f/'vault')],env=env(f),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        until=time.monotonic()+5
        while not (f/'vault/agent.instance.json').exists() and time.monotonic()<until:time.sleep(.02)
        assert record(f)[0]['port']==port;run(f,'explicit-port-stop',['agent','stop']);assert agent.wait(timeout=5)==0;checks['explicit-port']=True
        f=fixture('foreground-cli-server',a.agent)
        foreground=subprocess.Popen([str(f/'bin/ulvo.exe'),'agent','run','--port','0'],env=env(f),cwd=f,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        until=time.monotonic()+5
        while not (f/'vault/agent.instance.json').exists() and time.monotonic()<until:time.sleep(.02)
        record(f,True);run(f,'foreground-cli-status',['agent','status']);run(f,'foreground-cli-stop',['agent','stop']);assert foreground.wait(timeout=5)==0;checks['foreground-cli-server-compatible']=True
        f=fixture('port-conflict',a.agent)
        with socket.socket() as occupied:
            occupied.bind(('127.0.0.1',0));occupied.listen();port=occupied.getsockname()[1]
            conflict=subprocess.run([str(f/'bin/ulvo-agent.exe'),'run','--port',str(port),'--vault',str(f/'vault')],env=env(f),capture_output=True,timeout=5)
            assert conflict.returncode!=0 and not (f/'vault/agent.instance.json').exists();checks['port-conflict-no-publication']=True
        for mode in ['never_ready','early_exit','wrong_port','wrong_instance','not_operational','slow_response']:
            f=fixture('fault-'+mode,a.fault_helper);run(f,'fault-'+mode,['agent','start'],1,mode)
            assert commands[-1]['seconds']<8;survives(mode);(f/'vault/fault-release').write_text('release')
            checks[mode+'-never-reports-ready']=True
        for mode in ['ignore_shutdown','reject_shutdown','exit_on_status']:
            f=fixture('fault-'+mode,a.fault_helper);(f/'vault/agent.token').write_text('ulvo_sec_'+secrets.token_hex(32))
            agent=subprocess.Popen([str(f/'bin/ulvo-agent.exe'),'run','--port','0','--vault',str(f/'vault')],env=env(f,mode),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            until=time.monotonic()+4
            while not (f/'vault/agent.instance.json').exists() and time.monotonic()<until:time.sleep(.02)
            _,fault_who=record(f);run(f,'fault-'+mode,['agent','stop'],1,mode);survives(mode)
            if mode!='exit_on_status':assert alive(fault_who) and (f/'vault/agent.pid').exists()
            (f/'vault/fault-release').write_text('release');assert agent.wait(timeout=5)==0;checks[mode+'-no-forced-or-false-clean-stop']=True
        f=fixture('interrupted-startup',a.fault_helper)
        interrupted=subprocess.Popen([str(f/'bin/ulvo.exe'),'agent','start','--json'],env=env(f,'never_ready'),cwd=f,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        until=time.monotonic()+4
        while not (f/'vault/fault-process.json').exists() and time.monotonic()<until:time.sleep(.02)
        fault=json.loads((f/'vault/fault-process.json').read_text(encoding='utf8'));fault_who=identity(fault['pid']);assert fault_who['created']==fault['created'] and normal(fault_who['exe'])==normal(f/'bin/ulvo-agent.exe');owned.append(fault_who)
        interrupted_identity=identity(interrupted.pid);interrupted.terminate();stdout,stderr=interrupted.communicate(timeout=5)
        commands.append(dict(label='intentional-owned-startup-interruption',exit=interrupted.returncode,process=interrupted_identity,stdout=stdout.decode(),stderr=stderr.decode()));assert alive(fault_who);survives('interrupted-startup')
        (f/'vault/fault-release').write_text('release');psutil.Process(fault_who['pid']).wait(timeout=5)
        shutil.copy2(a.agent,f/'bin/ulvo-agent.exe');run(f,'recover-interrupted-startup',['agent','start']);record(f);run(f,'stop-recovered-interrupted-startup',['agent','stop']);checks['interrupted-startup-and-recovery']=True
        f=fixture('legacy-agent',a.legacy_agent);run(f,'legacy-agent-start',['agent','start'],1);survives('legacy-agent')
        pid=int((f/'vault/agent.pid').read_text(encoding='utf8'));legacy=identity(pid);assert normal(legacy['exe'])==normal(f/'bin/ulvo-agent.exe');owned.append(legacy)
        run(f,'legacy-agent-start-again',['agent','start'],1);assert int((f/'vault/agent.pid').read_text(encoding='utf8'))==pid and alive(legacy)
        ports=[c.laddr.port for c in psutil.Process(pid).net_connections(kind='tcp') if c.laddr and not c.raddr and c.laddr.ip=='127.0.0.1']
        assert len(ports)==1 and rpc(f,'ping',port=ports[0])['data']['pid']==pid
        assert rpc(f,'shutdown',port=ports[0])['success'];psutil.Process(pid).wait(timeout=5);checks['legacy-incompatibility-explicit-and-safe']=True
        survives('all-completed-controls');assert all(checks.values());completed=True
    finally:
        cleanup=[]
        for f in out.iterdir():
            if not f.is_dir() or not (f/'.ulvo-lifecycle-fixture').exists():continue
            if (f/'vault/fault-process.json').exists():(f/'vault/fault-release').write_text('release')
            if (f/'vault/agent.instance.json').exists():
                try:
                    rec=json.loads((f/'vault/agent.instance.json').read_text(encoding='utf8'));who=identity(rec['pid'])
                    if normal(who['exe'])==normal(f/'bin/ulvo-agent.exe') and who['created']==rec['created']:rpc(f,'shutdown')
                except (OSError,psutil.Error,ValueError):pass
        until=time.monotonic()+6
        while any(alive(w) for w in owned) and time.monotonic()<until:time.sleep(.05)
        survivors=[w for w in owned if alive(w)]
        for who in survivors:
            crash_owned(who);cleanup.append(dict(reason='owned fixture cleanup after failed control; native handle creation/image verified',identity=who))
        survivors=[w for w in owned if alive(w)]
        sentinel_survived=alive(sentinel_identity)
        if sentinel_survived:sentinel.stdin.write(b'1');sentinel.stdin.close();sentinel.wait(timeout=5)
        result=dict(passed=completed and all(checks.values()) and sentinel_survived and not survivors and not cleanup,completed=completed,checks=checks,sentinel=sentinel_identity,sentinel_survived=sentinel_survived,survival_observations=survival,owned_processes=owned,unexpected_survivors=survivors,exceptional_owned_cleanup=cleanup,cli_sha256=digest(a.cli),agent_sha256=digest(a.agent),scope='Owned isolated fixtures only; no installed process, live vault, model or dataset targeted')
        (out/'result.json').write_text(json.dumps(result,indent=2));print(json.dumps(result,indent=2))
    assert result['passed']

if __name__=='__main__':main()
