<#
.SYNOPSIS
Qualified CLI/agent acceptance. No binary replacement or forced process stop.
.DESCRIPTION
Use -Fixture only under a marked owned scripts/output installation. Production
execution requires a separately approved deployment and the reviewed repository
root. The existing GUI must be closed. Output must be fresh. See
docs/INSTALLED_PAIR_ACCEPTANCE.md for scope and regression commands.
#>
param([string]$Root,[string]$Output,[string]$Python,[string]$ProjectPath,
    [switch]$Fixture,[switch]$LibraryOnly,[switch]$ValidateOnly)
$ErrorActionPreference='Stop'
$script:rows=@();$script:checks=@{};$handles=@()
$pathBefore=$env:PATH
$script:UlvoAcceptanceScript=$PSCommandPath
$vault=Join-Path $Root 'vault';$project=if($ProjectPath){$ProjectPath}else{Join-Path (Split-Path $Root -Parent) 'CrossModalLab'}
$expectedCli=Join-Path $Root 'bin/ulvo.exe';$expectedAgent=Join-Path $Root 'bin/ulvo-agent.exe'
$cliHash='9163ff9a62364c04ff4751fd944e3f67ee2212af08540474efe3b606273d0e0f'
$agentHash='cecbe3b14d7c91149ef5cd3a1272641bd954f8c068caf65fbd7dfa7b2835102d'
$config=Join-Path $Root 'config'
function Get-UlvoAcceptancePathKey([string]$Value){return [IO.Path]::GetFullPath($Value.Replace('\\?\','')).TrimEnd('\').ToLowerInvariant()}
function Get-UlvoAcceptanceFileHash([string]$Path){
    $stream=[IO.File]::OpenRead($Path);$hash=[Security.Cryptography.SHA256]::Create()
    try{return ([BitConverter]::ToString($hash.ComputeHash($stream))).Replace('-','').ToLowerInvariant()}
    finally{$stream.Dispose();$hash.Dispose()}
}
function ConvertTo-UlvoAcceptanceArgument([string]$Word){
    $b=[Text.StringBuilder]::new();[void]$b.Append('"');$slashes=0
    foreach($ch in $Word.ToCharArray()){
        if($ch -eq '\'){$slashes++;continue}
        if($ch -eq '"'){[void]$b.Append(('\'*($slashes*2+1)))}else{[void]$b.Append(('\'*$slashes))}
        $slashes=0;[void]$b.Append($ch)
    }
    [void]$b.Append(('\'*($slashes*2)));[void]$b.Append('"');return $b.ToString()
}
function Save-UlvoAcceptanceProgress {
    @{shell=$PSVersionTable.PSVersion.ToString();path_unchanged=($env:PATH -ceq $pathBefore);checks=$script:checks;commands=$script:rows} |
        ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $Output 'progress.json') -Encoding utf8
}
function Invoke-UlvoNativeAcceptance([string]$Label,[string]$Executable,[string[]]$Words,[string]$Cwd,[int]$Expected=0,[switch]$Json){
    $info=[Diagnostics.ProcessStartInfo]::new();$info.FileName=$Executable
    $info.Arguments=(($Words | ForEach-Object {ConvertTo-UlvoAcceptanceArgument $_}) -join ' ')
    $info.WorkingDirectory=$Cwd;$info.UseShellExecute=$false;$info.CreateNoWindow=$true
    $info.RedirectStandardOutput=$true;$info.RedirectStandardError=$true
    $info.StandardOutputEncoding=[Text.UTF8Encoding]::new($false);$info.StandardErrorEncoding=[Text.UTF8Encoding]::new($false)
    $watch=[Diagnostics.Stopwatch]::StartNew();$proc=[Diagnostics.Process]::Start($info)
    $outTask=$proc.StandardOutput.ReadToEndAsync();$errTask=$proc.StandardError.ReadToEndAsync()
    if(!$proc.WaitForExit(120000)){throw "Command timed out; process retained, no force termination: $Label"}
    $stdout=$outTask.GetAwaiter().GetResult();$stderr=$errTask.GetAwaiter().GetResult();$code=$proc.ExitCode;$watch.Stop()
    [IO.File]::WriteAllText((Join-Path $Output ($Label+'.stdout')),$stdout,[Text.UTF8Encoding]::new($false))
    [IO.File]::WriteAllText((Join-Path $Output ($Label+'.stderr')),$stderr,[Text.UTF8Encoding]::new($false))
    $script:rows+=@{label=$Label;executable=$Executable;args=$Words;cwd=$Cwd;exit=$code;ms=$watch.Elapsed.TotalMilliseconds;stdout=$stdout;stderr=$stderr}
    $proc.Dispose();Save-UlvoAcceptanceProgress
    if($code -ne $Expected){
        $errorValue=[InvalidOperationException]::new("Unexpected exit $code for $Label")
        $errorValue.Data['NativeExitCode']=$code;throw $errorValue
    }
    if($Json){return ($stdout | ConvertFrom-Json)}
    return @{stdout=$stdout;stderr=$stderr;exit=$code}
}
function Invoke-UlvoCliAcceptance([string]$Label,[string[]]$Words,[string]$Cwd,[int]$Expected=0,[switch]$Json){
    if((Get-UlvoAcceptanceFileHash $expectedCli) -cne $cliHash -or (Get-UlvoAcceptanceFileHash $expectedAgent) -cne $agentHash){throw 'Installed candidate bytes changed'}
    return Invoke-UlvoNativeAcceptance -Label $Label -Executable $script:UlvoAcceptanceExecutable -Words $Words -Cwd $Cwd -Expected $Expected -Json:$Json
}
function Get-UlvoAcceptanceIdentity {return (Get-Content -LiteralPath (Join-Path $vault 'agent.instance.json') -Raw -Encoding utf8 | ConvertFrom-Json)}
function Open-UlvoAcceptanceProcess($Identity){
    $proc=[Diagnostics.Process]::GetProcessById([int]$Identity.pid);[void]$proc.Handle
    if((Get-UlvoAcceptancePathKey $proc.Path) -cne (Get-UlvoAcceptancePathKey $expectedAgent) -or $proc.StartTime.ToUniversalTime().ToFileTimeUtc() -ne [long]$Identity.created){$proc.Dispose();throw 'Original native process identity mismatch'}
    return $proc
}
function Test-UlvoAcceptanceAgentStatus([string]$Label){
    $helper=Join-Path $PSScriptRoot 'verify-agent-instance.py';$receipt=Join-Path $Output ($Label+'.json')
    [void](Invoke-UlvoNativeAcceptance -Label $Label -Executable $Python -Words @('-B',$helper,'--vault',$vault,'--agent',$expectedAgent,'--out',$receipt) -Cwd $Root)
    $data=Get-Content -LiteralPath $receipt -Raw -Encoding utf8 | ConvertFrom-Json
    if(!$data.passed){throw 'Independent agent witness failed'}
    return $data
}

function Assert-UlvoAcceptanceCommandResolution([string]$ReportPath){
    $names=@('Get-UlvoAcceptancePathKey','Get-UlvoAcceptanceFileHash',
        'ConvertTo-UlvoAcceptanceArgument','Save-UlvoAcceptanceProgress',
        'Invoke-UlvoNativeAcceptance','Invoke-UlvoCliAcceptance',
        'Get-UlvoAcceptanceIdentity','Open-UlvoAcceptanceProcess',
        'Test-UlvoAcceptanceAgentStatus','Assert-UlvoAcceptanceCommandResolution')
    $audit=@();$bad=@()
    foreach($name in $names){
        $all=@(Get-Command -Name $name -All -ErrorAction SilentlyContinue)
        $audit+=@{name=$name;resolutions=@($all|Select-Object Name,CommandType,Source,Definition);function_files=@($all|Where-Object {$_.CommandType -eq 'Function'}|ForEach-Object {$_.ScriptBlock.File})}
        # Do not call another helper while its command identity is still being
        # audited. A shadowed path helper must never be dispatched by this guard.
        if($all.Count -ne 1 -or $all[0].CommandType -ne 'Function' -or
            [IO.Path]::GetFullPath($all[0].ScriptBlock.File) -ine [IO.Path]::GetFullPath($script:UlvoAcceptanceScript)){$bad+=$name}
    }
    $parameters=(Get-Command Invoke-UlvoCliAcceptance -CommandType Function).Parameters
    foreach($name in @('Label','Words','Cwd','Expected','Json')){if(!$parameters.ContainsKey($name)){$bad+='missing-parameter-'+$name}}
    if($ReportPath){@{passed=($bad.Count -eq 0);bad=$bad;commands=$audit;legacy_cli_alias=@(Get-Command cli -All|Select-Object Name,CommandType,Definition)}|ConvertTo-Json -Depth 8|Set-Content -LiteralPath $ReportPath -Encoding utf8}
    if($bad.Count){throw ('Acceptance helper command collision/binding failure: '+($bad -join ', '))}
    return $true
}
if($LibraryOnly){return}
# Invoke the known function object, so an alias for the guard is also detected
# by the audit instead of being dispatched. Audit before any helper invocation.
[void](& (Get-Command Assert-UlvoAcceptanceCommandResolution -CommandType Function))
# Audit precedes any executable invocation. Do not overwrite earlier evidence.
if(Test-Path -LiteralPath $Output){throw 'Use a fresh acceptance output directory'}
$repoRoot=Split-Path $PSScriptRoot -Parent
if($Fixture){
    $boundary=(Get-UlvoAcceptancePathKey (Join-Path $repoRoot 'scripts/output'))+'\'
    $marker=Join-Path $Root '.owned-ulvo-acceptance-fixture'
    if(!(Get-UlvoAcceptancePathKey $Root).StartsWith($boundary) -or !(Test-Path -LiteralPath $marker) -or
        (Get-Content -LiteralPath $marker -Raw).Trim() -cne 'owned-test-only' -or
        !(Get-UlvoAcceptancePathKey $project).StartsWith((Get-UlvoAcceptancePathKey $Root)+'\')){throw 'Unmarked or escaped acceptance fixture'}
}elseif((Get-UlvoAcceptancePathKey $Root) -cne (Get-UlvoAcceptancePathKey $repoRoot)){throw 'Production root differs from reviewed repository'}

try{
    if(!(Test-Path -LiteralPath $Output)){[void](New-Item -ItemType Directory -Path $Output)}
    [void](& (Get-Command Assert-UlvoAcceptanceCommandResolution -CommandType Function) -ReportPath (Join-Path $Output 'command-resolution.json'))
    if($ValidateOnly){
        $words=@('-B','-c','import sys,json; print(json.dumps(sys.argv[1:]))','space path Ω 开发','trailing\','embedded"quote')
        $value=Invoke-UlvoNativeAcceptance -Label 'argument-quoting-preflight' -Executable $Python -Words $words -Cwd $Root -Json
        if($value.Count -ne 3 -or $value[0] -cne $words[3] -or $value[1] -cne $words[4] -or $value[2] -cne $words[5]){throw 'Native argument quoting mismatch'}
        $script:checks['native-argument-quoting']=$true;Save-UlvoAcceptanceProgress;return
    }
    $command=Get-Command ulvo -ErrorAction Stop
    if($command.CommandType -ne 'Application' -or (Get-UlvoAcceptancePathKey $command.Source) -cne (Get-UlvoAcceptancePathKey $expectedCli)){throw 'Global ulvo resolves to an unapproved entrypoint'}
    $script:UlvoAcceptanceExecutable=$command.Source
    $script:rows+=@{label='global-resolution';commands=@(Get-Command ulvo -All | Select-Object Name,Source,CommandType);where=@(& "$env:SystemRoot\System32\where.exe" ulvo);resolved_sha256=(Get-UlvoAcceptanceFileHash $command.Source)}
    $script:checks['global-resolution-and-hash']=$true
    foreach($cwd in @('C:\','E:\','E:\Workspace',$project,$Output)){
        $n='root-'+$script:rows.Count
        $version=Invoke-UlvoCliAcceptance -Label ($n+'-version') -Words @('--version') -Cwd $cwd
        if($version.stdout.Trim() -cne 'ulvo 1.2.0'){throw 'Unexpected version'}
        $welcome=Invoke-UlvoCliAcceptance -Label ($n+'-normal') -Words @('--no-color','--ascii') -Cwd $cwd
        # Table values wrap on long fixture paths. Remove only continuation-line
        # indentation, preserving spaces within the actual path. JSON diagnostics
        # below independently verify the authoritative canonical vault identity.
        $unwrapped=[regex]::Replace($welcome.stdout,'\r?\n[ \t]{20,}','')
        if(!$unwrapped.Contains($vault)){throw 'Normal startup selected wrong vault'}
        $status=Invoke-UlvoCliAcceptance -Label ($n+'-json') -Words @('--json') -Cwd $cwd -Json
        if($status.schema_version -ne 1 -or !$status.vault_exists){throw 'Invalid JSON startup'}
        $diag=Invoke-UlvoCliAcceptance -Label ($n+'-default-agent-diagnostics') -Words @('agent','status','--json') -Cwd $cwd -Json
        if((Get-UlvoAcceptancePathKey $diag.vault_root) -cne (Get-UlvoAcceptancePathKey $vault)){throw 'Default installed vault selection failed'}
        $explicit=Invoke-UlvoCliAcceptance -Label ($n+'-explicit-vault') -Words @('--vault-root',$vault,'agent','status','--json') -Cwd $cwd -Json
        if((Get-UlvoAcceptancePathKey $explicit.vault_root) -cne (Get-UlvoAcceptancePathKey $vault)){throw 'Explicit vault selection failed'}
    }
    $script:checks['default-and-explicit-E-vault-from-five-directories']=$true
    # Management/execution diagnostics go to existing E: config, preserving CML's
    # no intentional project writes to C: rule. No vault override is supplied.
    $start=Invoke-UlvoCliAcceptance -Label 'agent-start' -Words @('--config-root',$config,'agent','start','--json') -Cwd $Output -Json
    if(!$start.success){throw 'Agent startup failed'}
    $first=Get-UlvoAcceptanceIdentity;$initial=Open-UlvoAcceptanceProcess $first;$handles+=,$initial
    if($first.pid -ne $start.pid -or $first.protocol -ne 2 -or $first.port -le 0 -or (Get-UlvoAcceptancePathKey $first.vault_root) -cne (Get-UlvoAcceptancePathKey $vault)){throw 'Published startup identity invalid'}
    [void](Test-UlvoAcceptanceAgentStatus 'independent-first-status')
    $running=Invoke-UlvoCliAcceptance -Label 'agent-status' -Words @('--config-root',$config,'agent','status','--json') -Cwd $Output -Json
    if(!$running.is_running -or $running.state -ne 'verified_running' -or $running.pid -ne $first.pid){throw 'Agent status invalid'}
    $duplicate=Invoke-UlvoCliAcceptance -Label 'agent-duplicate-start' -Words @('--config-root',$config,'agent','start','--json') -Cwd $Output -Json
    if(!$duplicate.success -or $duplicate.pid -ne $first.pid -or (Get-UlvoAcceptanceIdentity).instance_id -cne $first.instance_id){throw 'Duplicate startup changed instance'}
    $restart=Invoke-UlvoCliAcceptance -Label 'agent-restart' -Words @('--config-root',$config,'agent','restart','--json') -Cwd $Output -Json
    if(!$restart.success -or !$initial.WaitForExit(5000) -or $initial.ExitCode -ne 0){throw 'Original process exit0 not observed at restart'}
    $second=Get-UlvoAcceptanceIdentity;$replacement=Open-UlvoAcceptanceProcess $second;$handles+=,$replacement
    if($second.instance_id -ceq $first.instance_id -or $second.pid -ne $restart.pid){throw 'Restart did not publish a new instance'}
    [void](Test-UlvoAcceptanceAgentStatus 'independent-restarted-status')
    $stopped=Invoke-UlvoCliAcceptance -Label 'agent-stop' -Words @('--config-root',$config,'agent','stop','--json') -Cwd $Output -Json
    if(!$stopped.success -or !$replacement.WaitForExit(5000) -or $replacement.ExitCode -ne 0){throw 'Graceful process exit0 not observed'}
    foreach($name in @('agent.instance.json','agent.pid','agent.port')){if(Test-Path -LiteralPath (Join-Path $vault $name)){throw 'Publication remains after verified shutdown'}}
    $final=Invoke-UlvoCliAcceptance -Label 'agent-after-stop' -Words @('agent','status','--json') -Cwd $Output -Json
    if($final.is_running -or $final.state -ne 'uncertain'){throw 'Stopped process falsely reported running'}
    $script:rows+=@{label='native-agent-lifetimes';initial=$first;restarted=$second;initial_exit_code=$initial.ExitCode;restarted_exit_code=$replacement.ExitCode;retained_handles=$true}
    $script:checks['authenticated-native-start-status-duplicate-restart-stop']=$true
    $gpuResult=$null
    if($Fixture){
        $inspect=Invoke-UlvoCliAcceptance -Label 'fixture-project-inspect' -Words @('info','--json') -Cwd $project -Json
        if((Get-UlvoAcceptancePathKey $inspect.path) -cne (Get-UlvoAcceptancePathKey $project)){throw 'Fixture connector mismatch'}
        $script:checks['fixture-project-inspection']=$true
        $script:checks['CrossModalLab-runtime']='NOT_RUN: isolated fixture; live project not touched'
    }else{
        $inspect=Invoke-UlvoCliAcceptance -Label 'cml-inspect' -Words @('info','--json') -Cwd $project -Json
        if((Get-UlvoAcceptancePathKey $inspect.path) -cne (Get-UlvoAcceptancePathKey $project) -or $inspect.ulvo_manifest.project.name -cne 'CrossModalLab'){throw 'Wrong CML connector'}
        $environment=Invoke-UlvoCliAcceptance -Label 'cml-env-status' -Words @('env','--json') -Cwd $project -Json
        $pythonExpected=Join-Path $vault 'environments/python/env_crossmodallab_260321b07610/Scripts/python.exe'
        if(!$environment.is_materialized -or $environment.environment_id -cne 'env_crossmodallab_260321b07610' -or (Get-UlvoAcceptancePathKey $environment.python_executable) -cne (Get-UlvoAcceptancePathKey $pythonExpected) -or $environment.python_version -cne 'Python 3.11.16'){throw 'CML environment not reused'}
        $version=Invoke-UlvoCliAcceptance -Label 'cml-python-version' -Words @('--config-root',$config,'run','--','python','--version') -Cwd $project
        if(!$version.stdout.Contains('Python 3.11.16')){throw 'Wrong executed Python version'}
        $gpuCode="import sys,torch,json,platform; x=torch.ones((16,16),device='cuda'); y=x@x; torch.cuda.synchronize(); print(json.dumps(dict(python=sys.executable,python_version=platform.python_version(),torch=torch.__version__,cuda=torch.cuda.is_available(),device=torch.cuda.get_device_name(0),tensor_sum=y.sum().item())))"
        $gpu=Invoke-UlvoCliAcceptance -Label 'cml-bounded-cuda' -Words @('--config-root',$config,'run','--','python','-c',$gpuCode) -Cwd $project
        $gpuResult=($gpu.stdout.Trim() -split "`n" | Select-Object -Last 1) | ConvertFrom-Json
        if((Get-UlvoAcceptancePathKey $gpuResult.python) -cne (Get-UlvoAcceptancePathKey $pythonExpected) -or $gpuResult.python_version -cne '3.11.16' -or $gpuResult.torch -cne '2.6.0+cu124' -or !$gpuResult.cuda -or $gpuResult.device -notlike '*RTX 2050*' -or $gpuResult.tensor_sum -ne 4096){throw 'Bounded CUDA acceptance failed'}
        $tests=Invoke-UlvoCliAcceptance -Label 'cml-19-tests' -Words @('--config-root',$config,'run','--','python','-m','unittest','tests.test_config_portability','tests.test_scorer_verification','-v') -Cwd $project
        if(!$tests.stderr.Contains('Ran 19 tests') -or !$tests.stderr.Contains('OK')){throw 'CML 19-test result missing'}
        if(Test-Path -LiteralPath (Join-Path $project '.venv')){throw 'Unexpected local venv'}
        $script:checks['CML-managed-Python-PyTorch-CUDA-and-19-tests']=$true
    }
    if($env:PATH -cne $pathBefore){throw 'Child PATH changed'}
    Save-UlvoAcceptanceProgress
    @{passed=$true;shell=$PSVersionTable.PSVersion.ToString();checks=$script:checks;global_cli=$script:UlvoAcceptanceExecutable;installed_cli_sha256=(Get-UlvoAcceptanceFileHash $expectedCli);installed_agent_sha256=(Get-UlvoAcceptanceFileHash $expectedAgent);path_unchanged=$true;gpu=$gpuResult;scope=$(if($Fixture){'Owned isolated fixture installation; real candidate binaries/lifecycle; live installation and CML untouched'}else{'Actual installed pair and real E: vault; existing CML environment; no live reconciliation; GUI controls unused'})} |
        ConvertTo-Json -Depth 10 | Set-Content -LiteralPath (Join-Path $Output 'result.json') -Encoding utf8
}catch{
    Save-UlvoAcceptanceProgress
    @{passed=$false;error=$_.Exception.Message;commands=$script:rows;checks=$script:checks} | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $Output 'failure.json') -Encoding utf8
    if($_.Exception.Data.Contains('NativeExitCode')){exit [int]$_.Exception.Data['NativeExitCode']}
    throw
}finally{
    foreach($handle in $handles){$handle.Dispose()}
}
