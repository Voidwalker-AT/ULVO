//! Native ephemeral execution contexts for Node.js/TypeScript and .NET/C# projects.
//!
//! Coordinates host-installed native toolchains (`node`/`npm`, `dotnet`) with session-scoped
//! temporary scratch directories under `<vault>/scratch/sessions/<session_id>` and shared
//! `EnvironmentOwnershipRecord` / `NativeExecutionReceipt` contracts — without creating
//! permanent per-project environments or forcing non-Python stacks into Python venvs.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use ulvo_core::{
    CleanupVerdict, EnvironmentLifecycleState, EnvironmentOwnershipRecord, NativeExecutionReceipt, SessionRecord,
    SessionStatus,
};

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

/// Detect native ecosystem from project root files (lockfile/manifest authority).
pub fn detect_native_ecosystem(project_root: &Path) -> Option<NativeEcosystemKind> {
    if project_root.join("package.json").is_file() {
        return Some(NativeEcosystemKind::NodeTypeScript);
    }
    if let Ok(entries) = std::fs::read_dir(project_root) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.ends_with(".csproj") || name.ends_with(".sln") || name.ends_with(".slnx") || name == "global.json" {
                return Some(NativeEcosystemKind::DotNetCSharp);
            }
        }
    }
    None
}

/// Compute a deterministic SHA-256 fingerprint over native dependency authority files.
pub fn compute_native_spec_hash(project_root: &Path, kind: NativeEcosystemKind) -> Result<String, String> {
    let mut payload = format!("ecosystem={};", kind.label());
    let candidates: Vec<PathBuf> = match kind {
        NativeEcosystemKind::NodeTypeScript => vec![
            project_root.join("package.json"),
            project_root.join("package-lock.json"),
            project_root.join("tsconfig.json"),
        ],
        NativeEcosystemKind::DotNetCSharp => {
            let mut v = vec![
                project_root.join("global.json"),
                project_root.join("packages.lock.json"),
                project_root.join("NuGet.Config"),
            ];
            if let Ok(entries) = std::fs::read_dir(project_root) {
                let mut extras: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
                        n.ends_with(".csproj") || n.ends_with(".sln") || n.ends_with(".slnx")
                    })
                    .collect();
                extras.sort();
                v.extend(extras);
            }
            v
        }
    };
    for p in candidates {
        if p.is_file() {
            let bytes = std::fs::read(&p).map_err(|e| format!("failed reading {}: {e}", p.display()))?;
            let h = ulvo_adapters::sha256_hex(&bytes);
            payload.push_str(&format!("{}={};", p.file_name().unwrap_or_default().to_string_lossy(), h));
        }
    }
    Ok(ulvo_adapters::sha256_hex(payload.as_bytes()))
}

/// Execute a command inside a session-scoped temporary native context for Node/TS or .NET/C#,
/// automatically cleaning up the scratch session directory on completion.
pub fn run_native_ephemeral_session(
    vault_root: &Path,
    project_root: &Path,
    kind: NativeEcosystemKind,
    command_args: &[String],
) -> Result<(NativeExecutionReceipt, String, String), String> {
    if command_args.is_empty() {
        return Err("command_args cannot be empty".to_string());
    }
    let total_start = Instant::now();
    let spec_hash = compute_native_spec_hash(project_root, kind)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let pid = std::process::id();
    let sid = format!("sess_native_{}_{}_{}", kind.label(), pid, &spec_hash[..8]);
    let instance_id = format!("inst_{sid}");

    let scratch_root = vault_root.join("scratch").join("sessions");
    std::fs::create_dir_all(&scratch_root)
        .map_err(|e| format!("failed to create scratch sessions dir: {e}"))?;
    let session_dir = scratch_root.join(&sid);
    let temp_ctx = session_dir.join("ctx");
    std::fs::create_dir_all(&temp_ctx)
        .map_err(|e| format!("failed to create native session ctx dir: {e}"))?;

    // Establish crash-recoverable ownership & Materializing metadata before execution
    let canon_proj = project_root.canonicalize().unwrap_or_else(|_| project_root.to_path_buf());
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
        serde_json::to_string_pretty(&own).map_err(|e| e.to_string())?.as_bytes(),
    )?;

    let mut rec = SessionRecord {
        schema_version: 1,
        session_id: sid.clone(),
        instance_id: instance_id.clone(),
        project_root: canon_proj.to_string_lossy().into_owned(),
        project_name: project_root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into()),
        spec_hash: spec_hash.clone(),
        portable_spec_hash: spec_hash.clone(),
        runtime_executable: command_args[0].clone(),
        materialized_path: temp_ctx.to_string_lossy().into_owned(),
        scratch_root: scratch_root.to_string_lossy().into_owned(),
        owner_pid: pid,
        owner_pid_creation_time: ulvo_adapters::get_process_creation_time(pid),
        created_at_unix: now,
        updated_at_unix: now,
        status: SessionStatus::Active,
        command_count: 1,
        materialization_ms: total_start.elapsed().as_millis() as u64,
        resolved_resources: vec![format!("native_ecosystem:{}", kind.label())],
    };
    ulvo_adapters::write_atomic(
        &session_dir.join(".ulvo_session.json"),
        serde_json::to_string_pretty(&rec).map_err(|e| e.to_string())?.as_bytes(),
    )?;

    let mat_ms = rec.materialization_ms;
    let exec_start = Instant::now();
    let mut cmd = Command::new(&command_args[0]);
    cmd.args(&command_args[1..]).current_dir(project_root);
    match kind {
        NativeEcosystemKind::NodeTypeScript => {
            // Isolate temporary npm cache/tmp inside session context without polluting project node_modules
            cmd.env("npm_config_tmp", temp_ctx.join("npm_tmp"));
            cmd.env("ULVO_NATIVE_SESSION_ID", &sid);
        }
        NativeEcosystemKind::DotNetCSharp => {
            // Isolate DOTNET_CLI_HOME & TEMP inside session context while reusing canonical NuGet cache
            cmd.env("DOTNET_CLI_HOME", temp_ctx.join("dotnet_home"));
            cmd.env("DOTNET_SKIP_FIRST_TIME_EXPERIENCE", "1");
            cmd.env("DOTNET_NOLOGO", "1");
            cmd.env("ULVO_NATIVE_SESSION_ID", &sid);
        }
    }

    let output = cmd.output().map_err(|e| {
        let _ = ulvo_adapters::safe_reclaim_environment_hierarchy(&session_dir, &scratch_root);
        format!("failed executing native {} command '{}': {e}", kind.label(), command_args[0])
    })?;
    let exec_ms = exec_start.elapsed().as_millis() as u64;
    let exit_code = output.status.code().unwrap_or(1);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

    // Safe bottom-up session cleanup
    let clean_start = Instant::now();
    let cleanup_verdict = match ulvo_adapters::safe_reclaim_environment_hierarchy(&session_dir, &scratch_root) {
        Ok(_) => CleanupVerdict::ReclaimedSuccess,
        Err(e) => {
            rec.status = SessionStatus::FailedReclamation;
            let _ = ulvo_adapters::write_atomic(
                &session_dir.join(".ulvo_session.json"),
                serde_json::to_string_pretty(&rec).unwrap_or_default().as_bytes(),
            );
            CleanupVerdict::FailedReclamation { reason: e }
        }
    };
    let clean_ms = clean_start.elapsed().as_millis() as u64;

    let receipt = NativeExecutionReceipt {
        schema_version: "1.0".to_string(),
        execution_id: Some(format!("exec_{sid}")),
        session_id: sid,
        instance_id,
        project_id: canon_proj.to_string_lossy().into_owned(),
        spec_hash: spec_hash.clone(),
        portable_spec_hash: spec_hash,
        resolved_resources: vec![format!("native_ecosystem:{}", kind.label())],
        materialized_path: temp_ctx.to_string_lossy().into_owned(),
        runtime_executable: command_args[0].clone(),
        native_exit_code: exit_code,
        duration_ms: total_start.elapsed().as_millis() as u64,
        materialization_ms: mat_ms,
        execution_ms: exec_ms,
        cleanup_ms: clean_ms,
        timed_out: false,
        lease_state: EnvironmentLifecycleState::Reclaimed,
        cleanup_verdict,
        retained_resources: Vec::new(),
        retained_instances: Vec::new(),
        retention_reason: None,
    };

    Ok((receipt, stdout, stderr))
}
