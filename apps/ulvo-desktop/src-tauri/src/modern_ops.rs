use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;
use tauri::State;

const MAX_OUTPUT_BYTES: usize = 65_536;

#[cfg(target_os = "windows")]
fn configure_no_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn configure_no_console(_cmd: &mut Command) {}

#[derive(Debug, Clone)]
pub struct TrackedChild {
    pub run_id: u64,
    pub pid: u32,
    pub cancel_requested: bool,
}

#[derive(Default, Clone)]
pub struct ChildRegistry {
    next_id: Arc<AtomicU64>,
    runs: Arc<Mutex<HashMap<u64, TrackedChild>>>,
}

impl ChildRegistry {
    pub fn register(&self, pid: u32) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut g) = self.runs.lock() {
            g.insert(id, TrackedChild { run_id: id, pid, cancel_requested: false });
        }
        id
    }
    pub fn mark_exited(&self, run_id: u64) -> bool {
        if let Ok(mut g) = self.runs.lock() {
            if let Some(entry) = g.remove(&run_id) {
                return entry.cancel_requested;
            }
        }
        false
    }
    pub fn snapshot_targets(&self, run_id: Option<u64>) -> Vec<(u64, u32)> {
        if let Ok(mut g) = self.runs.lock() {
            let ids: Vec<u64> = match run_id {
                Some(id) if g.contains_key(&id) => vec![id],
                Some(_) => vec![],
                None => g.keys().copied().collect(),
            };
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(e) = g.get_mut(&id) {
                    e.cancel_requested = true;
                    out.push((e.run_id, e.pid));
                }
            }
            return out;
        }
        vec![]
    }
    pub fn finalize_stop(&self, run_id: u64, confirmed: bool) {
        if confirmed {
            if let Ok(mut g) = self.runs.lock() {
                g.remove(&run_id);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StopCommandResult {
    pub stopped: bool,
    pub status: String,
    pub targeted_pids: Vec<u32>,
    pub confirmed_exited_pids: Vec<u32>,
    pub unconfirmed_pids: Vec<u32>,
    pub errors: Vec<String>,
}

#[derive(Default)]
pub struct ModernOpsState {
    pub child_registry: ChildRegistry,
    pub gui_started_agent_pid: Arc<Mutex<Option<u32>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionReceiptDto {
    pub command: Vec<String>,
    pub project_dir: Option<String>,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub cancelled: bool,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionListDto {
    pub raw_json: serde_json::Value,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentOwnershipDto {
    pub gui_started_pid: Option<u32>,
    pub protocol_version: String,
    pub capabilities: Vec<String>,
}

fn resolve_ulvo_binary() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("ulvo.exe");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    if let Ok(resolved) = ulvo_adapters::resolve_paths(None, None) {
        if let Some(root_parent) = resolved.vault_root.parent() {
            let candidate = root_parent.join("bin").join("ulvo.exe");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from("ulvo")
}

fn bound_utf8(bytes: &[u8]) -> (String, bool) {
    if bytes.len() <= MAX_OUTPUT_BYTES {
        (String::from_utf8_lossy(bytes).to_string(), false)
    } else {
        (String::from_utf8_lossy(&bytes[..MAX_OUTPUT_BYTES]).to_string(), true)
    }
}

fn read_bounded_stream<R: Read + Send + 'static>(
    mut reader: R,
    max_bytes: usize,
) -> thread::JoinHandle<(Vec<u8>, bool)> {
    thread::spawn(move || {
        let mut kept = Vec::with_capacity(max_bytes.min(8192));
        let mut chunk = [0u8; 4096];
        let mut truncated = false;
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if kept.len() < max_bytes {
                        let room = max_bytes - kept.len();
                        let take = room.min(n);
                        kept.extend_from_slice(&chunk[..take]);
                        if take < n { truncated = true; }
                    } else {
                        truncated = true;
                    }
                }
                Err(_) => break,
            }
        }
        (kept, truncated)
    })
}

fn terminate_pid_tree(pid: u32) -> (bool, Option<String>) {
    #[cfg(target_os = "windows")]
    {
        let mut kcmd = Command::new("taskkill");
        configure_no_console(&mut kcmd);
        match kcmd.args(["/PID", &pid.to_string(), "/T", "/F"]).output() {
            Ok(out) => {
                let code = out.status.code().unwrap_or(-1);
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let combined = format!("{stdout} {stderr}").to_lowercase();
                if out.status.success() || code == 128 || combined.contains("not found") || combined.contains("not running") {
                    (true, None)
                } else {
                    (false, Some(format!("taskkill failed for PID {pid} (exit={code}): {}", if !stderr.is_empty() { stderr } else { stdout })))
                }
            }
            Err(e) => (false, Some(format!("failed to invoke taskkill for PID {pid}: {e}"))),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        match Command::new("kill").args(["-TERM", &pid.to_string()]).output() {
            Ok(out) if out.status.success() => (true, None),
            Ok(out) => {
                let s = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if s.to_lowercase().contains("no such process") { (true, None) } else { (false, Some(s)) }
            }
            Err(e) => (false, Some(format!("kill error: {e}"))),
        }
    }
}

#[tauri::command]
pub async fn run_ulvo_command(
    ops: State<'_, ModernOpsState>,
    args: Vec<String>,
    project_dir: Option<String>,
) -> Result<ExecutionReceiptDto, String> {
    if args.is_empty() {
        return Err("Command arguments cannot be empty.".to_string());
    }
    let registry = ops.child_registry.clone();
    let bin = resolve_ulvo_binary();
    tauri::async_runtime::spawn_blocking(move || {
        let start = Instant::now();
        let mut cmd = Command::new(&bin);
        configure_no_console(&mut cmd);
        cmd.args(&args).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(ref pdir) = project_dir {
            if !pdir.trim().is_empty() {
                cmd.current_dir(pdir);
            }
        }
        let mut child = cmd.spawn().map_err(|e| format!("Failed to spawn {}: {e}", bin.display()))?;
        let run_id = registry.register(child.id());
        let h_out = child.stdout.take().map(|r| read_bounded_stream(r, MAX_OUTPUT_BYTES));
        let h_err = child.stderr.take().map(|r| read_bounded_stream(r, MAX_OUTPUT_BYTES));
        let status = child.wait().map_err(|e| {
            let _ = registry.mark_exited(run_id);
            format!("Wait failed: {e}")
        })?;
        let cancelled = registry.mark_exited(run_id);
        let (out_b, t1) = h_out.and_then(|h| h.join().ok()).unwrap_or_else(|| (Vec::new(), false));
        let (err_b, t2) = h_err.and_then(|h| h.join().ok()).unwrap_or_else(|| (Vec::new(), false));
        let code = status.code().unwrap_or(-1);
        Ok(ExecutionReceiptDto {
            command: args,
            project_dir,
            exit_code: code,
            duration_ms: start.elapsed().as_millis() as u64,
            stdout: String::from_utf8_lossy(&out_b).to_string(),
            stderr: String::from_utf8_lossy(&err_b).to_string(),
            truncated: t1 || t2,
            cancelled,
            ok: code == 0 && !cancelled,
        })
    })
    .await
    .map_err(|e| format!("Execution task join error: {e}"))?
}

#[tauri::command]
pub fn cancel_ulvo_command(
    ops: State<'_, ModernOpsState>,
    run_id: Option<u64>,
) -> Result<StopCommandResult, String> {
    let targets = ops.child_registry.snapshot_targets(run_id);
    if targets.is_empty() {
        return Ok(StopCommandResult {
            stopped: false,
            status: "NO_ACTIVE_RUN".into(),
            targeted_pids: vec![],
            confirmed_exited_pids: vec![],
            unconfirmed_pids: vec![],
            errors: vec![],
        });
    }
    let mut targeted = Vec::new();
    let mut confirmed = Vec::new();
    let mut unconfirmed = Vec::new();
    let mut errors = Vec::new();
    for (rid, pid) in targets {
        targeted.push(pid);
        let (ok, err) = terminate_pid_tree(pid);
        ops.child_registry.finalize_stop(rid, ok);
        if ok {
            confirmed.push(pid);
        } else {
            unconfirmed.push(pid);
            if let Some(e) = err { errors.push(e); }
        }
    }
    let all_ok = unconfirmed.is_empty() && !confirmed.is_empty();
    Ok(StopCommandResult {
        stopped: all_ok,
        status: if all_ok { "CLEANUP_CONFIRMED".into() } else { "CLEANUP_UNCONFIRMED".into() },
        targeted_pids: targeted,
        confirmed_exited_pids: confirmed,
        unconfirmed_pids: unconfirmed,
        errors,
    })
}

#[tauri::command]
pub async fn list_ulvo_sessions() -> Result<SessionListDto, String> {
    let bin = resolve_ulvo_binary();
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = Command::new(&bin);
        configure_no_console(&mut cmd);
        let out = cmd.args(["--json", "session", "ls"]).output();
        match out {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout);
                let val = serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!([]));
                Ok(SessionListDto {
                    raw_json: val,
                    ok: o.status.success(),
                    error: if o.status.success() {
                        None
                    } else {
                        Some(String::from_utf8_lossy(&o.stderr).to_string())
                    },
                })
            }
            Err(e) => Ok(SessionListDto {
                raw_json: serde_json::json!([]),
                ok: false,
                error: Some(e.to_string()),
            }),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn close_ulvo_session(session_id: String) -> Result<ExecutionReceiptDto, String> {
    if session_id.trim().is_empty() {
        return Err("session_id is required".to_string());
    }
    let bin = resolve_ulvo_binary();
    tauri::async_runtime::spawn_blocking(move || {
        let start = Instant::now();
        let args = vec!["--json".into(), "session".into(), "close".into(), session_id];
        let mut cmd = Command::new(&bin);
        configure_no_console(&mut cmd);
        let out = cmd.args(&args).output().map_err(|e| e.to_string())?;
        let (stdout, t1) = bound_utf8(&out.stdout);
        let (stderr, t2) = bound_utf8(&out.stderr);
        let code = out.status.code().unwrap_or(-1);
        Ok(ExecutionReceiptDto {
            command: args,
            project_dir: None,
            exit_code: code,
            duration_ms: start.elapsed().as_millis() as u64,
            stdout,
            stderr,
            truncated: t1 || t2,
            cancelled: false,
            ok: code == 0,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_agent_protocol_capabilities(ops: State<'_, ModernOpsState>) -> Result<AgentOwnershipDto, String> {
    let pid = ops.gui_started_agent_pid.lock().map_err(|e| e.to_string())?.clone();
    Ok(AgentOwnershipDto {
        gui_started_pid: pid,
        protocol_version: "2.0".to_string(),
        capabilities: vec![
            "health".into(),
            "reconcile".into(),
            "diagnostics".into(),
            "scoped_sessions".into(),
            "execution_receipts".into(),
            "preview_before_prune".into(),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bound_utf8_truncates_large_output() {
        let big = vec![b'a'; MAX_OUTPUT_BYTES + 128];
        let (s, trunc) = bound_utf8(&big);
        assert!(trunc);
        assert_eq!(s.len(), MAX_OUTPUT_BYTES);
    }

    #[test]
    fn bound_utf8_preserves_small_output() {
        let (s, trunc) = bound_utf8(b"hello ulvo");
        assert!(!trunc);
        assert_eq!(s, "hello ulvo");
    }
}
