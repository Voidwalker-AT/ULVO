//! Native ephemeral execution contexts for Node.js/TypeScript and .NET/C# projects.
//!
//! Enforces:
//! - Authoritative unique session IDs (millis + pid + atomic seq + spec hash prefix)
//! - Canonical host runtime resolution (executable path + version)
//! - Transitive dependency specification fingerprinting
//! - Isolated session workspace / MSBuild output redirection so original project
//!   `node_modules`, `package-lock.json`, `bin`, and `obj` are never mutated
//! - Bounded process execution (explicit timeout + child termination + bounded output)
//! - Receipt consistency (`lease_state`, `timed_out`, `retained_instances`, `retention_reason`)

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ulvo_core::{
    CleanupVerdict, EnvironmentLifecycleState, EnvironmentOwnershipRecord, ExecutionMode,
    NativeExecutionReceipt, SessionRecord, SessionStatus,
};

static NATIVE_SESSION_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_CAPTURED_OUTPUT_BYTES: usize = 262_144;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeEcosystemKind {
    NodeTypeScript,
    DotNetCSharp,
}

impl NativeEcosystemKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::NodeTypeScript => "node",
            Self::DotNetCSharp => "dotnet",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedNativeRuntime {
    pub executable: PathBuf,
    pub version: String,
    pub package_manager: Option<(PathBuf, String)>,
}

/// Detect native ecosystem from project root files (lockfile/manifest authority).
pub fn detect_native_ecosystem(project_root: &Path) -> Option<NativeEcosystemKind> {
    if project_root.join("package.json").is_file() {
        return Some(NativeEcosystemKind::NodeTypeScript);
    }
    if let Ok(entries) = std::fs::read_dir(project_root) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.ends_with(".csproj")
                || name.ends_with(".sln")
                || name.ends_with(".slnx")
                || name == "global.json"
            {
                return Some(NativeEcosystemKind::DotNetCSharp);
            }
        }
    }
    None
}

fn find_in_path(tool: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let candidates: Vec<String> = if cfg!(windows) {
        vec![
            format!("{tool}.exe"),
            format!("{tool}.cmd"),
            tool.to_string(),
        ]
    } else {
        vec![tool.to_string()]
    };
    for dir in std::env::split_paths(&path_var) {
        for c in &candidates {
            let p = dir.join(c);
            if p.is_file() {
                return Some(ulvo_core::strip_unc_prefix(
                    &p.canonicalize().unwrap_or(p),
                ));
            }
        }
    }
    None
}

fn probe_version(exe: &Path) -> Result<String, String> {
    let out = Command::new(exe)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("failed probing version of {}: {e}", exe.display()))?;
    if !out.status.success() {
        return Err(format!(
            "version probe for {} exited with {:?}",
            exe.display(),
            out.status.code()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Resolve canonical native runtime executable path and version (never raw PATH string alone).
pub fn resolve_native_runtime(kind: NativeEcosystemKind) -> Result<ResolvedNativeRuntime, String> {
    match kind {
        NativeEcosystemKind::NodeTypeScript => {
            let node = find_in_path("node")
                .ok_or_else(|| "canonical node executable not found on PATH".to_string())?;
            let node_ver = probe_version(&node)?;
            let pm = find_in_path("npm").and_then(|npm| {
                probe_version(&npm).ok().map(|v| (npm, v))
            });
            Ok(ResolvedNativeRuntime {
                executable: node,
                version: node_ver,
                package_manager: pm,
            })
        }
        NativeEcosystemKind::DotNetCSharp => {
            let dotnet = find_in_path("dotnet")
                .ok_or_else(|| "canonical dotnet SDK executable not found on PATH".to_string())?;
            let ver = probe_version(&dotnet)?;
            Ok(ResolvedNativeRuntime {
                executable: dotnet,
                version: ver,
                package_manager: None,
            })
        }
    }
}

fn collect_transitive_spec_files(project_root: &Path, kind: NativeEcosystemKind) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![(project_root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 4 || ulvo_adapters::is_reparse_point(&dir) {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if ulvo_adapters::is_reparse_point(&p) {
                    continue;
                }
                let name = e.file_name().to_string_lossy().to_string();
                let lower = name.to_lowercase();
                if p.is_dir() {
                    if matches!(
                        lower.as_str(),
                        ".git" | "node_modules" | "bin" | "obj" | "target" | ".ulvo"
                    ) {
                        continue;
                    }
                    stack.push((p, depth + 1));
                } else if p.is_file() {
                    let is_spec = match kind {
                        NativeEcosystemKind::NodeTypeScript => matches!(
                            lower.as_str(),
                            "package.json" | "package-lock.json" | "tsconfig.json" | ".npmrc"
                        ),
                        NativeEcosystemKind::DotNetCSharp => {
                            lower.ends_with(".csproj")
                                || lower.ends_with(".sln")
                                || lower.ends_with(".slnx")
                                || matches!(
                                    lower.as_str(),
                                    "global.json"
                                        | "packages.lock.json"
                                        | "nuget.config"
                                        | "directory.build.props"
                                        | "directory.build.targets"
                                        | "directory.packages.props"
                                )
                        }
                    };
                    if is_spec {
                        found.push(p);
                    }
                }
            }
        }
    }
    found.sort();
    found
}

/// Compute a deterministic SHA-256 fingerprint over transitive native dependency authority files.
pub fn compute_native_spec_hash(
    project_root: &Path,
    kind: NativeEcosystemKind,
) -> Result<String, String> {
    let mut payload = format!(
        "ecosystem={};os={};arch={};",
        kind.label(),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let specs = collect_transitive_spec_files(project_root, kind);
    for p in specs {
        let rel = p.strip_prefix(project_root).unwrap_or(&p);
        let bytes =
            std::fs::read(&p).map_err(|e| format!("failed reading {}: {e}", p.display()))?;
        let h = ulvo_adapters::sha256_hex(&bytes);
        payload.push_str(&format!("{}={};", rel.to_string_lossy(), h));
    }
    Ok(ulvo_adapters::sha256_hex(payload.as_bytes()))
}



fn strip_win_unc(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    p.to_path_buf()
}

fn validate_relative_subpath(rel: &str) -> Result<PathBuf, String> {
    if rel.trim().is_empty() || rel.contains('\0') {
        return Err("manifest relative path must not be empty or contain NUL".to_string());
    }
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(format!("manifest path '{rel}' must be relative to project root"));
    }
    let mut first_comp: Option<String> = None;
    for c in p.components() {
        match c {
            std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                return Err(format!("manifest path '{rel}' escapes project containment"));
            }
            std::path::Component::Normal(s) => {
                if first_comp.is_none() {
                    first_comp = Some(s.to_string_lossy().to_lowercase());
                }
            }
            std::path::Component::CurDir => {}
        }
    }
    if first_comp.as_deref() == Some(".ulvo") {
        return Err(format!("manifest path '{rel}' must not target .ulvo metadata directory"));
    }
    Ok(p.to_path_buf())
}

fn sync_persistent_entry_back(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.exists() || ulvo_adapters::is_reparse_point(src) {
        return Ok(());
    }
    if dst.exists() && ulvo_adapters::is_reparse_point(dst) {
        return Err(format!("persistent_data destination {} is a reparse point", dst.display()));
    }
    if src.is_file() {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("failed creating {}: {e}", parent.display()))?;
        }
        let bytes = std::fs::read(src).map_err(|e| format!("failed reading {}: {e}", src.display()))?;
        ulvo_adapters::write_atomic(dst, &bytes)?;
    } else if src.is_dir() {
        std::fs::create_dir_all(dst).map_err(|e| format!("failed creating {}: {e}", dst.display()))?;
        for entry in std::fs::read_dir(src).map_err(|e| format!("failed reading {}: {e}", src.display()))?.flatten() {
            sync_persistent_entry_back(&entry.path(), &dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn is_npm_dep_mgmt_or_meta(command_args: &[String]) -> bool {
    let first = command_args.first().map(|s| s.as_str()).unwrap_or("");
    if !first.eq_ignore_ascii_case("npm") {
        return false;
    }
    match command_args.get(1).map(|s| s.as_str()) {
        Some("ci" | "install" | "i" | "uninstall" | "rm" | "update" | "up" | "audit" | "cache" | "--version" | "-v" | "version" | "help" | "-h" | "--help") => true,
        None => true,
        _ => false,
    }
}

fn package_json_has_deps(pkg_json: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(pkg_json) else { return false; };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return false; };
    let has_dep = v.get("dependencies").and_then(|d| d.as_object()).map(|m| !m.is_empty()).unwrap_or(false);
    let has_dev = v.get("devDependencies").and_then(|d| d.as_object()).map(|m| !m.is_empty()).unwrap_or(false);
    has_dep || has_dev
}

fn generate_unique_native_session_id(spec_hash: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let seq = NATIVE_SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    let prefix: String = spec_hash.chars().take(8).collect();
    format!("sess_{}_{}_{}_{}", millis, std::process::id(), seq, prefix)
}

fn copy_project_for_isolated_session(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("failed creating {}: {e}", dst.display()))?;
    for entry in std::fs::read_dir(src)
        .map_err(|e| format!("failed reading {}: {e}", src.display()))?
        .flatten()
    {
        let p = entry.path();
        if ulvo_adapters::is_reparse_point(&p) {
            continue;
        }
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_lowercase();
        if matches!(lower.as_str(), ".git" | "node_modules" | "bin" | "obj" | "target") {
            continue;
        }
        let target = dst.join(&name);
        if p.is_dir() {
            copy_project_for_isolated_session(&p, &target)?;
        } else if p.is_file() {
            std::fs::copy(&p, &target)
                .map_err(|e| format!("failed copying {} -> {}: {e}", p.display(), target.display()))?;
        }
    }
    Ok(())
}

fn read_bounded<R: Read>(mut reader: R, limit: usize) -> (String, bool) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut truncated = false;
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n <= limit {
                    buf.extend_from_slice(&chunk[..n]);
                } else {
                    let rem = limit.saturating_sub(buf.len());
                    buf.extend_from_slice(&chunk[..rem]);
                    truncated = true;
                    break;
                }
            }
            Err(_) => break,
        }
    }
    (String::from_utf8_lossy(&buf).into_owned(), truncated)
}

fn run_bounded_child(mut cmd: Command, timeout: Duration) -> Result<(i32, bool, String, String), String> {
    let job = ulvo_adapters::JobSupervisor::new()
        .map_err(|e| format!("failed initializing JobSupervisor: {e}"))?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed spawning native command: {e}"))?;
    if let Err(e) = job.assign_process(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("failed assigning native process to JobSupervisor: {e}"));
    }
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_handle = std::thread::spawn(move || {
        stdout_pipe
            .map(|r| read_bounded(r, MAX_CAPTURED_OUTPUT_BYTES))
            .unwrap_or_default()
    });
    let err_handle = std::thread::spawn(move || {
        stderr_pipe
            .map(|r| read_bounded(r, MAX_CAPTURED_OUTPUT_BYTES))
            .unwrap_or_default()
    });

    let start = Instant::now();
    let mut timed_out = false;
    let mut job_opt = Some(job);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    // Dropping JobSupervisor closes the Windows Job Object handle with
                    // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, atomically terminating parent + all descendants.
                    drop(job_opt.take());
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break None,
        }
    };

    // Drop JobSupervisor immediately on child exit so any orphaned descendants
    // retaining inherited stdout/stderr pipe handles are terminated before join().
    drop(job_opt.take());

    let (stdout, _) = out_handle.join().unwrap_or_default();
    let (stderr, _) = err_handle.join().unwrap_or_default();
    let exit_code = if timed_out {
        124
    } else {
        status.and_then(|s| s.code()).unwrap_or(1)
    };
    Ok((exit_code, timed_out, stdout, stderr))
}

/// Execute a command inside a session-scoped, isolated native context for Node/TS or .NET/C#.
pub fn run_native_ephemeral_session(
    vault_root: &Path,
    project_root: &Path,
    kind: NativeEcosystemKind,
    command_args: &[String],
) -> Result<(NativeExecutionReceipt, String, String), String> {
    run_native_ephemeral_session_with_options(
        vault_root,
        project_root,
        kind,
        command_args,
        None,
        Duration::from_secs(60),
    )
}


/// Explicit runtime-only inspection detection (no arbitrary command guessing).
pub fn is_runtime_only_command(kind: NativeEcosystemKind, command_args: &[String]) -> bool {
    let first = command_args.first().map(|s| s.as_str()).unwrap_or("");
    let second = command_args.get(1).map(|s| s.as_str()).unwrap_or("");
    if command_args.len() > 2 {
        return false;
    }
    match kind {
        NativeEcosystemKind::NodeTypeScript => {
            (first.eq_ignore_ascii_case("node")
                && matches!(second, "--version" | "-v" | "--help" | "-h"))
                || (first.eq_ignore_ascii_case("npm")
                    && matches!(second, "--version" | "-v" | "--help" | "-h"))
        }
        NativeEcosystemKind::DotNetCSharp => {
            first.eq_ignore_ascii_case("dotnet")
                && matches!(
                    second,
                    "--version" | "--info" | "--list-sdks" | "--list-runtimes" | "--help" | "-h"
                )
        }
    }
}

/// Estimate temporary materialization bytes before staging an isolated native session.
pub fn estimate_native_materialization_bytes(project_root: &Path, kind: NativeEcosystemKind) -> (u64, bool) {
    let mut proj_bytes = 0u64;
    if let Ok(entries) = std::fs::read_dir(project_root) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if matches!(name.as_str(), ".git" | "node_modules" | "bin" | "obj" | "target") {
                continue;
            }
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    proj_bytes = proj_bytes.saturating_add(m.len());
                }
            }
        }
    }
    let dep_reserve: u64 = match kind {
        NativeEcosystemKind::NodeTypeScript if project_root.join("package-lock.json").is_file() => 128 * 1024 * 1024,
        NativeEcosystemKind::DotNetCSharp => 64 * 1024 * 1024,
        _ => 16 * 1024 * 1024,
    };
    (proj_bytes.saturating_add(dep_reserve), false)
}

pub fn run_native_ephemeral_session_with_options(
    vault_root: &Path,
    project_root: &Path,
    kind: NativeEcosystemKind,
    command_args: &[String],
    execution_id: Option<&str>,
    timeout: Duration,
) -> Result<(NativeExecutionReceipt, String, String), String> {
    run_native_ephemeral_session_with_mode(
        vault_root,
        project_root,
        kind,
        command_args,
        execution_id,
        timeout,
        ExecutionMode::Auto,
    )
}

pub fn run_native_ephemeral_session_with_mode(
    vault_root: &Path,
    project_root: &Path,
    kind: NativeEcosystemKind,
    command_args: &[String],
    execution_id: Option<&str>,
    timeout: Duration,
    mode: ExecutionMode,
) -> Result<(NativeExecutionReceipt, String, String), String> {
    if command_args.is_empty() {
        return Err("command_args cannot be empty".to_string());
    }
    let total_start = Instant::now();
    let canon_proj = project_root.canonicalize().unwrap_or_else(|_| project_root.to_path_buf());
    let runtime_only = matches!(mode, ExecutionMode::RuntimeOnly)
        || (matches!(mode, ExecutionMode::Auto) && is_runtime_only_command(kind, command_args));

    if runtime_only {
        let first_arg = command_args[0].as_str();
        let exe_to_run: PathBuf = match (kind, first_arg) {
            (NativeEcosystemKind::NodeTypeScript, "node") => find_in_path("node")
                .ok_or_else(|| "canonical node executable not found on PATH".to_string())?,
            (NativeEcosystemKind::NodeTypeScript, "npm") => find_in_path("npm")
                .ok_or_else(|| "canonical npm executable not found on PATH".to_string())?,
            (NativeEcosystemKind::DotNetCSharp, "dotnet") => find_in_path("dotnet")
                .ok_or_else(|| "canonical dotnet SDK executable not found on PATH".to_string())?,
            _ => find_in_path(first_arg).unwrap_or_else(|| PathBuf::from(first_arg)),
        };
        let spec_hash = ulvo_adapters::sha256_hex(
            format!("rtonly:{}:{}", kind.label(), exe_to_run.display()).as_bytes(),
        );
        let sid = generate_unique_native_session_id(&spec_hash);
        let instance_id = format!("inst_{sid}");
        let mut cmd = Command::new(&exe_to_run);
        cmd.args(&command_args[1..])
            .current_dir(strip_win_unc(&canon_proj))
            .env("NODE_PATH", "")
            .env("ULVO_EXECUTION_MODE", "runtime_only");
        let exec_start = Instant::now();
        let (exit_code, timed_out, stdout, stderr) = run_bounded_child(cmd, timeout)?;
        let exec_ms = exec_start.elapsed().as_millis() as u64;
        let receipt = NativeExecutionReceipt {
            schema_version: "1.0".to_string(),
            execution_id: execution_id
                .map(str::to_string)
                .or_else(|| Some(format!("exec_{sid}"))),
            session_id: sid,
            instance_id,
            project_id: canon_proj.to_string_lossy().into_owned(),
            spec_hash: spec_hash.clone(),
            portable_spec_hash: spec_hash,
            resolved_resources: vec![format!("runtime:{}:{}", kind.label(), exe_to_run.display())],
            materialized_path: strip_win_unc(&canon_proj).to_string_lossy().into_owned(),
            runtime_executable: exe_to_run.to_string_lossy().into_owned(),
            native_exit_code: exit_code,
            duration_ms: total_start.elapsed().as_millis() as u64,
            materialization_ms: 0,
            execution_ms: exec_ms,
            cleanup_ms: 0,
            timed_out,
            lease_state: EnvironmentLifecycleState::Reclaimed,
            cleanup_verdict: CleanupVerdict::ReclaimedSuccess,
            retained_resources: Vec::new(),
            retained_instances: Vec::new(),
            retention_reason: Some("runtime_only_no_materialization".to_string()),
        };
        return Ok((receipt, stdout, stderr));
    }

    let resolved = resolve_native_runtime(kind)?;
    let spec_hash = compute_native_spec_hash(project_root, kind)?;
    let sid = generate_unique_native_session_id(&spec_hash);
    let instance_id = format!("inst_{sid}");

    // Pre-materialization storage guard on vault volume
    let (est_bytes, _) = estimate_native_materialization_bytes(project_root, kind);
    let safety_reserve: u64 = 524_288_000;
    if let Ok(free_bytes) = ulvo_adapters::get_disk_free_bytes(vault_root) {
        if free_bytes < safety_reserve.saturating_add(est_bytes) {
            return Err(format!(
                "BLOCKED_CAPACITY: Insufficient free space on vault volume ({free_bytes} bytes free, need >= {} bytes)",
                safety_reserve.saturating_add(est_bytes)
            ));
        }
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let pid = std::process::id();

    let scratch_root = vault_root.join("scratch").join("sessions");
    std::fs::create_dir_all(&scratch_root)
        .map_err(|e| format!("failed to create scratch sessions dir: {e}"))?;
    let session_dir = scratch_root.join(&sid);
    let work_dir = session_dir.join("work");
    let ctx_dir = session_dir.join("ctx");
    std::fs::create_dir_all(&ctx_dir)
        .map_err(|e| format!("failed to create native session ctx dir: {e}"))?;

    // Crash-recovery invariant: establish ownership & Materializing metadata BEFORE staging work

    let own = EnvironmentOwnershipRecord::new(
        instance_id.clone(),
        canon_proj.to_string_lossy().into_owned(),
        scratch_root.to_string_lossy().into_owned(),
        spec_hash.clone(),
        pid,
        now,
    );
    ulvo_adapters::write_atomic(
        &session_dir.join(".ulvo_session_ownership.json"),
        serde_json::to_string_pretty(&own)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )?;

    let mut resolved_resources = vec![format!(
        "runtime:{}:{}@{}",
        kind.label(),
        resolved.executable.display(),
        resolved.version
    )];
    if let Some((ref pm_exe, ref pm_ver)) = resolved.package_manager {
        resolved_resources.push(format!(
            "package_manager:npm:{}@{}",
            pm_exe.display(),
            pm_ver
        ));
    }

    let mut rec = SessionRecord {
        schema_version: 1,
        session_id: sid.clone(),
        instance_id: instance_id.clone(),
        project_root: canon_proj.to_string_lossy().into_owned(),
        project_name: project_root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".into()),
        spec_hash: spec_hash.clone(),
        portable_spec_hash: spec_hash.clone(),
        runtime_executable: resolved.executable.to_string_lossy().into_owned(),
        materialized_path: work_dir.to_string_lossy().into_owned(),
        scratch_root: scratch_root.to_string_lossy().into_owned(),
        owner_pid: pid,
        owner_pid_creation_time: ulvo_adapters::get_process_creation_time(pid),
        created_at_unix: now,
        updated_at_unix: now,
        status: SessionStatus::Materializing,
        command_count: 0,
        materialization_ms: 0,
        resolved_resources: resolved_resources.clone(),
    };
    ulvo_adapters::write_atomic(
        &session_dir.join(".ulvo_session.json"),
        serde_json::to_string_pretty(&rec)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )?;

    // Validate optional .ulvo/manifest.toml persistent_data & execution.working_dir upfront (fail closed)
    let opt_manifest: Option<ulvo_core::ProjectManifest> = {
        let mp = canon_proj.join(".ulvo").join("manifest.toml");
        if mp.is_file() {
            let raw = std::fs::read_to_string(&mp).map_err(|e| format!("failed reading manifest: {e}"))?;
            Some(toml::from_str::<ulvo_core::ProjectManifest>(&raw).map_err(|e| format!("invalid manifest: {e}"))?)
        } else {
            None
        }
    };
    let mut validated_persistent: Vec<PathBuf> = Vec::new();
    let mut validated_workdir: Option<PathBuf> = None;
    if let Some(m) = &opt_manifest {
        for p in &m.persistent_data {
            validated_persistent.push(validate_relative_subpath(p)?);
        }
        if let Some(wd) = m.execution.as_ref().and_then(|e| e.working_dir.as_deref()) {
            validated_workdir = Some(validate_relative_subpath(wd)?);
        }
    }

    // Copy project source into isolated session workspace so original project node_modules/bin/obj are NEVER mutated
    copy_project_for_isolated_session(project_root, &work_dir)?;

    let mat_ms = total_start.elapsed().as_millis() as u64;
    rec.status = SessionStatus::Active;
    rec.command_count = 1;
    rec.materialization_ms = mat_ms;
    ulvo_adapters::write_atomic(
        &session_dir.join(".ulvo_session.json"),
        serde_json::to_string_pretty(&rec)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )?;

    // Resolve command executable canonically when caller passes "node", "npm", or "dotnet"
    let first_arg = command_args[0].as_str();
    let exe_to_run: PathBuf = match (kind, first_arg) {
        (NativeEcosystemKind::NodeTypeScript, "node") => resolved.executable.clone(),
        (NativeEcosystemKind::NodeTypeScript, "npm") => resolved
            .package_manager
            .as_ref()
            .map(|(p, _)| p.clone())
            .unwrap_or_else(|| PathBuf::from(first_arg)),
        (NativeEcosystemKind::DotNetCSharp, "dotnet") => resolved.executable.clone(),
        _ => PathBuf::from(first_arg),
    };

    let effective_cwd = if let Some(rel_wd) = &validated_workdir {
        let candidate = work_dir.join(rel_wd);
        if !candidate.is_dir() {
            let _ = ulvo_adapters::safe_reclaim_environment_hierarchy(&session_dir, &scratch_root);
            return Err(format!("execution.working_dir '{}' does not exist in project", rel_wd.display()));
        }
        candidate
    } else {
        work_dir.clone()
    };
    let mut cmd = Command::new(&exe_to_run);
    cmd.args(&command_args[1..]).current_dir(strip_win_unc(&effective_cwd));

    match kind {
        NativeEcosystemKind::NodeTypeScript => {
            let npm_cache = strip_win_unc(&vault_root.join("packages").join("node").join("npm-cache"));
            let _ = std::fs::create_dir_all(&npm_cache);
            resolved_resources.push(format!("cache:npm:{}", npm_cache.display()));
            // Prevent silent fallback to any global node_modules installation
            cmd.env("NODE_PATH", "");
            if !is_npm_dep_mgmt_or_meta(command_args) && !work_dir.join("node_modules").exists() {
                if work_dir.join("package-lock.json").is_file() {
                    if let Some((npm_exe, _)) = &resolved.package_manager {
                        let mut ci_cmd = Command::new(npm_exe);
                        ci_cmd
                            .args(["ci", "--prefer-offline", "--no-audit", "--no-fund"])
                            .current_dir(strip_win_unc(&work_dir))
                            .env("npm_config_cache", &npm_cache)
                            .env("npm_config_tmp", strip_win_unc(&ctx_dir.join("npm_tmp")))
                            .env("ULVO_NATIVE_SESSION_ID", &sid);
                        let (ci_rc, ci_to, _, ci_err) = run_bounded_child(ci_cmd, timeout)?;
                        if ci_to || ci_rc != 0 {
                            let _ = ulvo_adapters::safe_reclaim_environment_hierarchy(&session_dir, &scratch_root);
                            return Err(format!(
                                "npm ci materialization failed (rc={ci_rc}, timed_out={ci_to}): {ci_err}"
                            ));
                        }
                    }
                } else if package_json_has_deps(&work_dir.join("package.json")) {
                    let _ = ulvo_adapters::safe_reclaim_environment_hierarchy(&session_dir, &scratch_root);
                    return Err("missing package-lock.json for dematerialized Node project; lockfile required (global node_modules fallback disabled)".to_string());
                }
            }
            cmd.env("npm_config_cache", &npm_cache);
            cmd.env("npm_config_tmp", strip_win_unc(&ctx_dir.join("npm_tmp")));
            cmd.env("ULVO_NATIVE_SESSION_ID", &sid);
        }
        NativeEcosystemKind::DotNetCSharp => {
            let nuget_cache = strip_win_unc(&vault_root.join("packages").join("dotnet").join("nuget"));
            let _ = std::fs::create_dir_all(&nuget_cache);
            resolved_resources.push(format!("cache:nuget:{}", nuget_cache.display()));
            let appdata_dir = strip_win_unc(&ctx_dir.join("appdata"));
            let localappdata_dir = strip_win_unc(&ctx_dir.join("localappdata"));
            let _ = std::fs::create_dir_all(&appdata_dir);
            let _ = std::fs::create_dir_all(&localappdata_dir);
            cmd.env("APPDATA", &appdata_dir);
            cmd.env("LOCALAPPDATA", &localappdata_dir);
            if cfg!(windows) {
                if std::env::var_os("ProgramData").is_none() {
                    cmd.env("ProgramData", r"C:\ProgramData");
                }
                if std::env::var_os("ProgramFiles(x86)").is_none() {
                    cmd.env("ProgramFiles(x86)", r"C:\Program Files (x86)");
                }
            }
            cmd.env("NUGET_PACKAGES", &nuget_cache);
            cmd.env("DOTNET_CLI_HOME", strip_win_unc(&ctx_dir.join("dotnet_home")));
            cmd.env("DOTNET_SKIP_FIRST_TIME_EXPERIENCE", "1");
            cmd.env("DOTNET_NOLOGO", "1");
            cmd.env("ULVO_NATIVE_SESSION_ID", &sid);
        }
    }

    let exec_start = Instant::now();
    let run_res = run_bounded_child(cmd, timeout);
    // Always preserve declared persistent_data back to project_root even on failure/timeout
    for rel in &validated_persistent {
        sync_persistent_entry_back(&work_dir.join(rel), &canon_proj.join(rel))?;
    }
    let (exit_code, timed_out, stdout, stderr) = run_res?;
    let exec_ms = exec_start.elapsed().as_millis() as u64;

    // Safe bottom-up session cleanup with truthful lease_state & retention reporting
    let clean_start = Instant::now();
    let (cleanup_verdict, lease_state, retained_instances, retention_reason) =
        match ulvo_adapters::safe_reclaim_environment_hierarchy(&session_dir, &scratch_root) {
            Ok(_) => (
                CleanupVerdict::ReclaimedSuccess,
                EnvironmentLifecycleState::Reclaimed,
                Vec::new(),
                None,
            ),
            Err(e) => {
                rec.status = SessionStatus::FailedReclamation;
                let _ = ulvo_adapters::write_atomic(
                    &session_dir.join(".ulvo_session.json"),
                    serde_json::to_string_pretty(&rec)
                        .unwrap_or_default()
                        .as_bytes(),
                );
                (
                    CleanupVerdict::FailedReclamation { reason: e.clone() },
                    EnvironmentLifecycleState::Ready,
                    vec![session_dir.to_string_lossy().into_owned()],
                    Some(format!("failed_reclamation: {e}")),
                )
            }
        };
    let clean_ms = clean_start.elapsed().as_millis() as u64;

    let receipt = NativeExecutionReceipt {
        schema_version: "1.0".to_string(),
        execution_id: execution_id
            .map(str::to_string)
            .or_else(|| Some(format!("exec_{sid}"))),
        session_id: sid,
        instance_id,
        project_id: canon_proj.to_string_lossy().into_owned(),
        spec_hash: spec_hash.clone(),
        portable_spec_hash: spec_hash,
        resolved_resources,
        materialized_path: work_dir.to_string_lossy().into_owned(),
        runtime_executable: resolved.executable.to_string_lossy().into_owned(),
        native_exit_code: exit_code,
        duration_ms: total_start.elapsed().as_millis() as u64,
        materialization_ms: mat_ms,
        execution_ms: exec_ms,
        cleanup_ms: clean_ms,
        timed_out,
        lease_state,
        cleanup_verdict,
        retained_resources: Vec::new(),
        retained_instances,
        retention_reason,
    };

    Ok((receipt, stdout, stderr))
}
