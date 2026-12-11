use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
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

#[derive(Default)]
pub struct ModernOpsState {
    pub active_child_pid: Arc<Mutex<Option<u32>>>,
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

#[tauri::command]
pub async fn run_ulvo_command(
    ops: State<'_, ModernOpsState>,
    args: Vec<String>,
    project_dir: Option<String>,
) -> Result<ExecutionReceiptDto, String> {
    if args.is_empty() {
        return Err("Command arguments cannot be empty.".to_string());
    }
    let pid_slot = ops.active_child_pid.clone();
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
        let child = cmd.spawn().map_err(|e| format!("Failed to spawn {}: {e}", bin.display()))?;
        let pid = child.id();
        if let Ok(mut guard) = pid_slot.lock() {
            *guard = Some(pid);
        }
        let output = child.wait_with_output().map_err(|e| format!("Wait failed: {e}"))?;
        let cancelled = if let Ok(mut guard) = pid_slot.lock() {
            let was_cleared = guard.is_none();
            *guard = None;
            was_cleared
        } else {
            false
        };
        let (stdout, t1) = bound_utf8(&output.stdout);
        let (stderr, t2) = bound_utf8(&output.stderr);
        let code = output.status.code().unwrap_or(-1);
        Ok(ExecutionReceiptDto {
            command: args,
            project_dir,
            exit_code: code,
            duration_ms: start.elapsed().as_millis() as u64,
            stdout,
            stderr,
            truncated: t1 || t2,
            cancelled,
            ok: code == 0 && !cancelled,
        })
    })
    .await
    .map_err(|e| format!("Execution task join error: {e}"))?
}

#[tauri::command]
pub fn cancel_ulvo_command(ops: State<'_, ModernOpsState>) -> Result<bool, String> {
    let mut guard = ops.active_child_pid.lock().map_err(|e| e.to_string())?;
    if let Some(pid) = guard.take() {
        #[cfg(target_os = "windows")]
        {
            let mut kcmd = Command::new("taskkill");
            configure_no_console(&mut kcmd);
            let _ = kcmd.args(["/PID", &pid.to_string(), "/T", "/F"]).output();
        }
        #[cfg(not(target_os = "windows"))]
        let _ = Command::new("kill").args(["-TERM", &pid.to_string()]).output();
        return Ok(true);
    }
    Ok(false)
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
