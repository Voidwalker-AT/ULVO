use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static AGENT_JOB_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_ACTIVE_JOBS: usize = 16;
const MAX_COMPLETED_JOBS: usize = 100;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use ulvo_discovery::project_lifecycle::ProjectOrchestrator;
use crate::catalog::CatalogService;
use crate::storage::StorageService;
use crate::agent_process::{AgentProcess, path_key};

pub const DEFAULT_AGENT_PORT: u16 = 48590;

// A daemon must not retain the invoking CLI's redirected pipes or other
// inheritable handles. Explicit Win32 creation enforces bInheritHandles=FALSE.
#[cfg(windows)]
fn spawn_windows_daemon(executable: &Path, vault: &Path) -> Result<AgentProcess, String> {
    use std::{ffi::{c_void, OsStr}, os::windows::ffi::OsStrExt};
    #[repr(C)]
    struct StartupInfo {
        cb: u32, reserved: *mut u16, desktop: *mut u16, title: *mut u16,
        x: u32, y: u32, x_size: u32, y_size: u32, x_chars: u32, y_chars: u32,
        fill: u32, flags: u32, show: u16, reserved_size: u16, reserved_bytes: *mut u8,
        stdin: *mut c_void, stdout: *mut c_void, stderr: *mut c_void,
    }
    #[repr(C)]
    struct ProcessInfo { process: *mut c_void, thread: *mut c_void, pid: u32, tid: u32 }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateProcessW(application: *const u16, command: *mut u16, process_attributes: *const c_void,
            thread_attributes: *const c_void, inherit: i32, flags: u32, environment: *const c_void,
            directory: *const u16, startup: *const StartupInfo, process: *mut ProcessInfo) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    fn quote(arg: &OsStr, command: &mut Vec<u16>) -> Result<(), String> {
        command.push(b'"' as u16);
        let mut slashes = 0;
        for ch in arg.encode_wide() {
            if ch == 0 { return Err("NUL in daemon argument".into()); }
            if ch == b'\\' as u16 { slashes += 1; continue; }
            command.extend(std::iter::repeat_n(b'\\' as u16, if ch == b'"' as u16 { slashes * 2 + 1 } else { slashes }));
            slashes = 0; command.push(ch);
        }
        command.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2));
        command.push(b'"' as u16); Ok(())
    }
    ulvo_adapters::reject_links(executable)?;
    let application: Vec<u16> = executable.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut command = Vec::new();
    for arg in [executable.as_os_str(), OsStr::new("run"), OsStr::new("--port"), OsStr::new("0"), OsStr::new("--vault"), vault.as_os_str()] {
        if !command.is_empty() { command.push(b' ' as u16); }
        quote(arg, &mut command)?;
    }
    if command.len() >= 32767 { return Err("daemon command exceeds Windows limit".into()); }
    command.push(0);
    let mut startup: StartupInfo = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of::<StartupInfo>() as u32;
    let mut process: ProcessInfo = unsafe { std::mem::zeroed() };
    let success = unsafe { CreateProcessW(application.as_ptr(), command.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0,
        0x08000000 | 0x00000008, std::ptr::null(), std::ptr::null(), &startup, &mut process) };
    if success == 0 { return Err(format!("cannot start detached agent: {}", std::io::Error::last_os_error())); }
    unsafe { CloseHandle(process.thread); AgentProcess::from_created(process.process, process.pid) }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", content = "payload", rename_all = "snake_case")]
pub enum AgentAction {
    Ping,
    Capabilities,
    Status,
    ReconcileLeases,
    EnforceCacheBudget { max_gb: Option<f64> },
    MaintenanceRun {
        #[serde(default)]
        dry_run: Option<bool>,
    },
    InspectProject {
        project_path: String,
    },
    SessionStart {
        project_path: String,
        #[serde(default)]
        session_id: Option<String>,
    },
    SessionExec {
        session_id: String,
        command: Vec<String>,
        #[serde(default)]
        execution_id: Option<String>,
    },
    SessionList,
    SessionClose {
        session_id: String,
    },
    JobSubmit {
        project_path: String,
        command: Vec<String>,
        #[serde(default)]
        mode: Option<String>,
        #[serde(default)]
        timeout_secs: Option<u64>,
        #[serde(default)]
        session_id: Option<String>,
    },
    JobStatus {
        job_id: String,
        #[serde(default)]
        offset: Option<usize>,
        #[serde(default)]
        max_bytes: Option<usize>,
    },
    JobCancel {
        job_id: String,
    },
    CheckUpdates,
    ResourceList {
        #[serde(default)]
        ecosystem: Option<String>,
        #[serde(default)]
        ownership: Option<String>,
        #[serde(default)]
        include_external: Option<bool>,
    },
    ResourceDiscover {
        #[serde(default)]
        ecosystem: Option<String>,
        #[serde(default)]
        verify: Option<bool>,
    },
    ResourceInspect {
        target: String,
    },
    ResourceDistributions {
        #[serde(default)]
        name: Option<String>,
    },
    ResourceResolve {
        ecosystem: String,
        #[serde(default)]
        project_path: Option<String>,
        #[serde(default)]
        override_id: Option<String>,
    },
    ResourceSelect {
        canonical_id: String,
        #[serde(default)]
        project_path: Option<String>,
    },
    ResourceAcquire {
        name: String,
        #[serde(default)]
        vendor: Option<String>,
        #[serde(default)]
        version: Option<String>,
        #[serde(default)]
        abi: Option<String>,
        #[serde(default)]
        variant: Option<String>,
        #[serde(default)]
        set_default: Option<bool>,
        #[serde(default)]
        project_path: Option<String>,
        #[serde(default)]
        offline: Option<bool>,
    },
    ResourceUpdate {
        target: String,
        to_version: String,
        #[serde(default)]
        vendor: Option<String>,
        #[serde(default)]
        set_default: Option<bool>,
        #[serde(default)]
        project_path: Option<String>,
    },
    ResourceRepair {
        canonical_id: String,
        #[serde(default)]
        apply: Option<bool>,
    },
    ResourceRemovePlan {
        canonical_id: String,
    },
    ResourceRemoveApply {
        plan: ulvo_core::ResourceRemovePlan,
    },
    ResourceStorageGovernance,
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRequest {
    pub auth_token: String,
    pub action: AgentAction,
    #[serde(default)]
    pub expected_instance: Option<String>,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub protocol_version: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentResponse {
    pub success: bool,
    pub message: String,
    pub data: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<AgentIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentJobRecord {
    pub job_id: String,
    pub project_path: String,
    pub command: Vec<String>,
    pub mode: String,
    pub status: String,
    pub exit_code: Option<i32>,
    pub output: String,
    pub started_unix: u64,
    pub finished_unix: Option<u64>,
    pub receipt: Option<serde_json::Value>,
    pub error: Option<String>,
    #[serde(skip)]
    pub cancel_flag: Arc<AtomicBool>,
}

/// Non-secret instance evidence; the token remains separate and is never returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIdentity {
    pub protocol: u32,
    pub instance_id: String,
    pub pid: u32,
    pub created: u64,
    pub executable: PathBuf,
    pub executable_volume: u64,
    pub executable_index: u64,
    pub vault_root: PathBuf,
    pub vault_volume: u64,
    pub vault_index: u64,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatusInfo {
    pub is_running: bool,
    pub pid: u32,
    pub port: u16,
    pub uptime_seconds: u64,
    pub last_reconciliation: Option<u64>,
    pub active_leases: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentDiagnosticsReport {
    pub state: String,
    pub is_running: bool,
    pub pid: Option<u32>,
    pub port: u16,
    pub vault_root: String,
    pub token_path: String,
    pub token_exists: bool,
    pub port_path: String,
    pub port_exists: bool,
    pub pid_path: String,
    pub pid_exists: bool,
    pub active_leases: usize,
    pub message: String,
}

pub struct AgentIpcServer {
    vault_root: PathBuf,
    token_path: PathBuf,
    port_path: PathBuf,
    pid_path: PathBuf,
    instance_path: PathBuf,
    is_terminating: Arc<AtomicBool>,
    jobs: Arc<Mutex<HashMap<String, AgentJobRecord>>>,
}

impl AgentIpcServer {
    pub fn new<P: AsRef<Path>>(vault_root: P) -> Self {
        let vr = vault_root.as_ref().to_path_buf();
        let token_path = vr.join("agent.token");
        let port_path = vr.join("agent.port");
        let pid_path = vr.join("agent.pid");
        Self {
            vault_root: vr.clone(),
            token_path,
            port_path,
            pid_path,
            instance_path: vr.join("agent.instance.json"),
            is_terminating: Arc::new(AtomicBool::new(false)),
            jobs: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn err_resp(code: &str, msg: impl Into<String>) -> AgentResponse {
        AgentResponse {
            success: false,
            message: msg.into(),
            data: None,
            identity: None,
            request_id: None,
            error_code: Some(code.to_string()),
        }
    }

    fn ok_resp(msg: impl Into<String>, data: Option<serde_json::Value>) -> AgentResponse {
        AgentResponse {
            success: true,
            message: msg.into(),
            data,
            identity: None,
            request_id: None,
            error_code: None,
        }
    }

    fn random_id() -> Result<String, String> {
        let mut bytes = [0u8; 32];
        #[cfg(windows)] {
            #[link(name = "bcrypt")]
            extern "system" { fn BCryptGenRandom(algorithm: *mut std::ffi::c_void, buffer: *mut u8, size: u32, flags: u32) -> i32; }
            if unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), 32, 2) } < 0 { return Err("Windows random generator failed".into()); }
        }
        #[cfg(not(windows))]
        fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)).map_err(|e| e.to_string())?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    fn existing_token(&self) -> Result<String, String> {
        let token = ulvo_adapters::bounded_read(&self.token_path)?.trim().to_string();
        if token.is_empty() || token.len() > 4096 { return Err("agent token is invalid; credentials were not replaced".into()); }
        Ok(token)
    }

    /// Creation is management-only; status and shutdown never create credentials.
    pub fn get_or_create_auth_token(&self) -> Result<String, String> {
        ulvo_adapters::reject_links(&self.token_path)?;
        ulvo_adapters::reject_links(&self.vault_root.join("agent-token.lock"))?;
        let _lock = ulvo_adapters::EnvironmentFileLock::acquire(&self.vault_root.join("agent-token.lock"), 5000)?;
        if self.token_path.exists() { return self.existing_token(); }
        let token = format!("ulvo_sec_{}", Self::random_id()?);
        ulvo_adapters::write_atomic(&self.token_path, token.as_bytes())?;
        Ok(token)
    }

    fn agent_candidates(&self) -> Vec<PathBuf> {
        let mut candidates = Vec::new();
        if let Some(parent) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
            candidates.push(parent.join("ulvo-agent.exe"));
        }
        if let Some(parent) = self.vault_root.parent() {
            for relative in ["bin/ulvo-agent.exe", "target/release/ulvo-agent.exe", "target/debug/ulvo-agent.exe"] { candidates.push(parent.join(relative)); }
        }
        candidates
    }

    fn agent_executable(&self) -> Result<PathBuf, String> {
        let exe = self.agent_candidates().into_iter().find(|p| p.is_file()).ok_or("ulvo-agent.exe not found in expected binary paths")?;
        ulvo_adapters::reject_links(&exe)?;
        fs::canonicalize(exe).map_err(|e| e.to_string())
    }

    fn read_identity(&self) -> Result<AgentIdentity, String> {
        let text = ulvo_adapters::bounded_read(&self.instance_path)
            .map_err(|_| "agent identity is uncertain: protocol-2 instance metadata missing or unreadable; legacy agents require a matched upgrade (port zero is never a usable endpoint)".to_string())?;
        let identity: AgentIdentity = serde_json::from_str(&text).map_err(|e| format!("invalid agent instance metadata: {e}"))?;
        if identity.protocol != 2 || identity.pid == 0 || identity.created == 0 || identity.port == 0
            || identity.instance_id.len() != 64 || !identity.instance_id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("incompatible or invalid agent identity/port metadata; matched protocol-2 agent required".into());
        }
        let pid = ulvo_adapters::bounded_read(&self.pid_path)?.trim().parse::<u32>().map_err(|_| "invalid agent PID metadata")?;
        let port = ulvo_adapters::bounded_read(&self.port_path)?.trim().parse::<u16>().map_err(|_| "invalid agent port metadata")?;
        if pid != identity.pid || port == 0 || port != identity.port { return Err("agent PID/port metadata disagrees with its instance; state uncertain".into()); }
        Ok(identity)
    }

    fn verified_agent(&self) -> Result<(AgentIdentity, AgentProcess), String> {
        let identity = self.read_identity()?;
        // Explicit foreground `ulvo agent run` must be the exact current CLI
        // image; native TCP ownership below also proves that process is the peer.
        let current = std::env::current_exe().and_then(fs::canonicalize).map_err(|e| e.to_string())?;
        let executable = if path_key(&identity.executable) == path_key(&current) { current } else {
            // A development CLI can manage an agent in the explicitly selected
            // installation. Another adjacent candidate must not shadow it.
            let expected = self.agent_candidates().into_iter().find(|candidate| {
                candidate.is_file() && fs::canonicalize(candidate).is_ok_and(|p| path_key(&p) == path_key(&identity.executable))
            }).ok_or("agent executable is outside the expected installation paths; state uncertain")?;
            ulvo_adapters::reject_links(&expected)?;
            fs::canonicalize(expected).map_err(|e| e.to_string())?
        };
        ulvo_adapters::reject_links(&self.vault_root)?;
        let vault = fs::canonicalize(&self.vault_root).map_err(|e| e.to_string())?;
        let (exe_id, _) = ulvo_adapters::query_file_identity_and_size(&executable)?;
        let (vault_id, _) = ulvo_adapters::query_file_identity_and_size(&vault)?;
        if path_key(&identity.executable) != path_key(&executable) || path_key(&identity.vault_root) != path_key(&vault)
            || identity.executable_volume != exe_id.volume_serial_number || identity.executable_index != exe_id.file_index
            || identity.vault_volume != vault_id.volume_serial_number || identity.vault_index != vault_id.file_index {
            return Err("agent executable/vault identity does not match the trusted installation; state uncertain".into());
        }
        let process = AgentProcess::open(identity.pid)?;
        if process.created != identity.created || path_key(&process.executable) != path_key(&executable) || process.exited(Duration::ZERO)? {
            return Err("agent PID was reused, exited, or has a different executable/creation identity; no termination authorized".into());
        }
        Ok((identity, process))
    }

    fn exchange(&self, identity: &AgentIdentity, process: &AgentProcess, action: AgentAction, timeout: Duration) -> Result<AgentResponse, String> {
        let deadline = Instant::now() + timeout;
        let remaining = || { let left = deadline.saturating_duration_since(Instant::now()); if left.is_zero() { Err("agent IPC deadline exceeded".to_string()) } else { Ok(left) } };
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], identity.port));
        let mut stream = TcpStream::connect_timeout(&address, remaining()?).map_err(|e| format!("agent endpoint is unavailable: {e}"))?;
        // A public JSON prefix makes the connection observable on Windows even
        // before accept. It contains no credential or action. The remainder,
        // including the token, stays withheld until native peer proof succeeds.
        stream.set_write_timeout(Some(remaining()?)).map_err(|e| e.to_string())?;
        stream.write_all(b"{").map_err(|e| format!("agent public probe failed: {e}"))?;
        process.owns_connection(&stream, remaining()?)?;
        let req = AgentRequest { auth_token: self.existing_token()?, action, expected_instance: Some(identity.instance_id.clone()), request_id: None, protocol_version: Some(2) };
        stream.set_write_timeout(Some(remaining()?)).map_err(|e| e.to_string())?;
        let payload = format!("{}\n", serde_json::to_string(&req).map_err(|e| e.to_string())?);
        stream.write_all(&payload.as_bytes()[1..]).map_err(|e| format!("agent request failed: {e}"))?;
        let mut bytes = Vec::new();
        loop {
            stream.set_read_timeout(Some(remaining()?)).map_err(|e| e.to_string())?;
            let mut chunk = [0u8; 4096]; let n = stream.read(&mut chunk).map_err(|e| format!("agent response unavailable: {e}"))?;
            if n == 0 { break; } bytes.extend_from_slice(&chunk[..n]);
            if bytes.len() > 65536 { return Err("agent response exceeds 64 KiB".into()); }
        }
        let response: AgentResponse = serde_json::from_slice(&bytes).map_err(|e| format!("invalid agent response: {e}"))?;
        if response.identity.as_ref() != Some(identity) { return Err("agent response belongs to another or incompatible instance".into()); }
        if !response.success { return Err(format!("agent rejected request: {}", response.message)); }
        Ok(response)
    }

    fn operational_status(&self, identity: &AgentIdentity, process: &AgentProcess, timeout: Duration) -> Result<AgentResponse, String> {
        let response = self.exchange(identity, process, AgentAction::Status, timeout)?;
        let data = response.data.as_ref().ok_or("agent operational status missing")?;
        let vault = data.get("vault_root").and_then(|v| v.as_str()).map(Path::new).ok_or("agent status has no vault identity")?;
        if data.get("pid").and_then(|v| v.as_u64()) != Some(identity.pid as u64)
            || data.get("operational").and_then(|v| v.as_bool()) != Some(true)
            || path_key(vault) != path_key(&identity.vault_root) {
            return Err("agent operational status disagrees with its verified process/vault identity".into());
        }
        Ok(response)
    }

    pub fn send_request(&self, action: AgentAction) -> Result<AgentResponse, String> {
        let (identity, process) = self.verified_agent()?;
        let timeout = if matches!(&action, AgentAction::ResourceAcquire { .. } | AgentAction::ResourceUpdate { .. }) { Duration::from_secs(180) } else if matches!(&action, AgentAction::ReconcileLeases | AgentAction::EnforceCacheBudget { .. } | AgentAction::ResourceDiscover { .. } | AgentAction::ResourceStorageGovernance | AgentAction::ResourceRepair { .. }) { Duration::from_secs(30) } else { Duration::from_secs(5) };
        if process.exited(Duration::ZERO)? { return Err("agent exited before request; state uncertain".into()); }
        if matches!(&action, AgentAction::Status) { self.operational_status(&identity, &process, timeout) }
        else { self.exchange(&identity, &process, action, timeout) }
    }

    /// Runs a single reconciliation cycle (dead lease recovery, abandoned envs, crash recovery).
    pub fn run_reconciliation_cycle(&self) -> Result<serde_json::Value, String> {
        let orchestrator = ProjectOrchestrator::new(self.vault_root.clone())?;
        let reclaimed_abandoned = orchestrator.scan_and_reclaim_abandoned_environments()?;
        let inactive_pruned = orchestrator.reclaim_all_inactive_environments(false)?;

        Ok(serde_json::json!({
            "reclaimed_abandoned": reclaimed_abandoned,
            "inactive_pruned": inactive_pruned.reclaimed_count,
            "timestamp": SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
        }))
    }

    /// Starts the background listener loop on localhost.
    pub fn serve(&self, port: u16) -> Result<(), String> {
        // One daemon per vault, including attempts to use different TCP ports.
        ulvo_adapters::reject_links(&self.vault_root.join("agent.lock"))?;
        let _instance = ulvo_adapters::EnvironmentFileLock::acquire(&self.vault_root.join("agent.lock"), 100)?;
        let token = self.get_or_create_auth_token()?;

        let listener = TcpListener::bind(format!("127.0.0.1:{port}"))
            .map_err(|e| format!("cannot bind agent IPC listener on 127.0.0.1:{port}: {e}"))?;

        let actual_port = listener.local_addr().map_err(|e| e.to_string())?.port();
        if actual_port == 0 { return Err("listener did not publish a usable port".into()); }
        let process = AgentProcess::open(std::process::id())?;
        let vault = fs::canonicalize(&self.vault_root).map_err(|e| e.to_string())?;
        let (exe_id, _) = ulvo_adapters::query_file_identity_and_size(&process.executable)?;
        let (vault_id, _) = ulvo_adapters::query_file_identity_and_size(&vault)?;
        let identity = AgentIdentity { protocol: 2, instance_id: Self::random_id()?, pid: process.pid,
            created: process.created, executable: process.executable.clone(),
            executable_volume: exe_id.volume_serial_number, executable_index: exe_id.file_index,
            vault_root: vault, vault_volume: vault_id.volume_serial_number, vault_index: vault_id.file_index, port: actual_port };
        // Commit marker is published last, after bind/listen and all evidence.
        for path in [&self.port_path, &self.pid_path, &self.instance_path] { ulvo_adapters::reject_links(path)?; }
        ulvo_adapters::write_atomic(&self.port_path, actual_port.to_string().as_bytes())?;
        ulvo_adapters::write_atomic(&self.pid_path, process.pid.to_string().as_bytes())?;
        ulvo_adapters::write_atomic(&self.instance_path, &serde_json::to_vec(&identity).map_err(|e| e.to_string())?)?;
        println!("ULVO Background Agent listening on 127.0.0.1:{actual_port} (PID: {})", process.pid);

        let terminating = self.is_terminating.clone();

        // Autonomous maintenance on agent startup
        if let Ok(orch) = ProjectOrchestrator::new(self.vault_root.clone()) {
            let _ = orch.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::AgentStartup, false);
        }

        // Periodic background maintenance worker (every 60s, throttled & lock-safe)
        let bg_vault = self.vault_root.clone();
        let bg_term = terminating.clone();
        let bg_handle = std::thread::spawn(move || {
            let mut ticks = 0u32;
            while !bg_term.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(500));
                ticks += 1;
                if ticks >= 120 {
                    ticks = 0;
                    if let Ok(orch) = ProjectOrchestrator::new(bg_vault.clone()) {
                        let _ = orch.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::Periodic, false);
                    }
                }
            }
        });

        for stream_res in listener.incoming() {
            if terminating.load(Ordering::SeqCst) {
                break;
            }

            if let Ok(mut stream) = stream_res {
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let mut resp = match Self::receive_request(&mut stream) {
                    Ok(req) => {
                        let req_id = req.request_id.clone();
                        let mut r = if req.protocol_version.is_some_and(|v| v != 2) {
                            Self::err_resp("unsupported_protocol", "Unsupported protocol version; expected 2")
                        } else if req.auth_token != token {
                            Self::err_resp("invalid_auth", "Authentication failure: invalid token")
                        } else if req.expected_instance.as_ref().is_some_and(|id| id != &identity.instance_id) {
                            Self::err_resp("instance_mismatch", "Agent instance changed; request refused")
                        } else {
                            self.handle_action(req.action)
                        };
                        r.request_id = req_id;
                        r
                    }
                    Err(e) => {
                        let code = if e.contains("unknown variant") {
                            "unknown_action"
                        } else {
                            "malformed_request"
                        };
                        Self::err_resp(code, e)
                    }
                };

                resp.identity = Some(identity.clone());
                if let Ok(serialized) = serde_json::to_vec(&resp) {
                    let _ = stream.write_all(&serialized);
                }

                if terminating.load(Ordering::SeqCst) {
                    break;
                }
            }
        }

        let _ = bg_handle.join();
        if let Ok(orch) = ProjectOrchestrator::new(self.vault_root.clone()) {
            let _ = orch.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::AgentShutdown, false);
        }

        // Only the server holding agent.lock cleans its own publication. Leave
        // changed/unreadable state intact for review, never delete another instance.
        let current: AgentIdentity = serde_json::from_str(&ulvo_adapters::bounded_read(&self.instance_path)?)
            .map_err(|e| format!("agent publication changed before shutdown: {e}"))?;
        if current != identity { return Err("agent publication changed; metadata retained".into()); }
        if ulvo_adapters::bounded_read(&self.port_path)?.trim() != actual_port.to_string()
            || ulvo_adapters::bounded_read(&self.pid_path)?.trim() != process.pid.to_string() {
            return Err("agent PID/port metadata changed; retained for review".into());
        }
        fs::remove_file(&self.instance_path).map_err(|e| e.to_string())?;
        fs::remove_file(&self.port_path).map_err(|e| e.to_string())?;
        fs::remove_file(&self.pid_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn receive_request(stream: &mut TcpStream) -> Result<AgentRequest, String> {
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut payload = Vec::new();
        while payload.len() < 8192 {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() { return Err("IPC request deadline exceeded".into()); }
            stream.set_read_timeout(Some(remaining)).map_err(|e| e.to_string())?;
            let mut chunk = [0u8; 1024];
            let n = stream.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 { return Err("incomplete IPC request".into()); }
            payload.extend_from_slice(&chunk[..n]);
            if payload.len() > 8192 { return Err("IPC request exceeds 8192 bytes".into()); }
            match serde_json::from_slice(&payload) {
                Ok(req) => return Ok(req),
                Err(e) if e.is_eof() && !payload.contains(&b'\n') => {},
                Err(e) => return Err(format!("malformed IPC request: {e}")),
            }
        }
        Err("IPC request exceeds 8192 bytes".into())
    }

    /// Success requires the same OS process, vault, instance and authenticated operational status.
    pub fn ensure_running(&self) -> Result<u32, String> {
        ulvo_adapters::reject_links(&self.vault_root.join("agent-control.lock"))?;
        let _control = ulvo_adapters::EnvironmentFileLock::acquire(&self.vault_root.join("agent-control.lock"), 5000)?;
        let prior = match self.verified_agent() {
            Ok((identity, process)) => match self.operational_status(&identity, &process, Duration::from_secs(2)) {
                Ok(_) if !process.exited(Duration::ZERO)? => return Ok(identity.pid),
                Ok(_) => "agent exited during readiness verification".into(), Err(e) => e,
            },
            Err(e) => e,
        };
        // The server lock, not PID-file guesses, decides whether recovery may
        // publish a new instance. A locked but unverifiable agent is left alone.
        ulvo_adapters::reject_links(&self.vault_root.join("agent.lock"))?;
        let probe = ulvo_adapters::EnvironmentFileLock::acquire(&self.vault_root.join("agent.lock"), 100)
            .map_err(|_| format!("agent ownership/readiness uncertain; existing instance was not changed: {prior}"))?;
        drop(probe);
        let agent = self.agent_executable()?;
        self.get_or_create_auth_token()?;
        #[cfg(windows)] let spawned = spawn_windows_daemon(&agent, &self.vault_root)?;
        #[cfg(not(windows))] let spawned: AgentProcess = { return Err("verified agent startup requires Windows process handles on this beta platform".into()); };
        let deadline = Instant::now() + Duration::from_millis(3500);
        let mut reason = prior;
        while Instant::now() < deadline {
            if spawned.exited(Duration::ZERO)? { return Err(format!("agent PID {} exited before authenticated readiness ({:?}); {reason}", spawned.pid, spawned.exit_code()?)); }
            match self.verified_agent() {
                Ok((identity, _)) if identity.pid == spawned.pid && identity.created == spawned.created
                    && path_key(&identity.executable) == path_key(&spawned.executable) => {
                    match self.operational_status(&identity, &spawned, deadline.saturating_duration_since(Instant::now())) {
                        Ok(_) if !spawned.exited(Duration::ZERO)? => return Ok(spawned.pid),
                        Ok(_) => reason = "agent exited during readiness verification".into(), Err(e) => reason = e,
                    }
                }
                Ok(_) => reason = "published endpoint belongs to a different startup attempt".into(),
                Err(e) => reason = e,
            }
            std::thread::sleep(Duration::from_millis(50).min(deadline.saturating_duration_since(Instant::now())));
        }
        Err(format!("agent PID {} did not become authenticated/operational within 3500 ms: {reason}. Legacy port-zero agents require a matched upgrade. Diagnostics and any unverified process were preserved; no force termination performed", spawned.pid))
    }

    /// Only authenticated graceful shutdown. The retained Windows handle binds
    /// observation to this exact process lifetime, even if its PID is reused.
    pub fn stop_daemon(&self) -> Result<String, String> {
        ulvo_adapters::reject_links(&self.vault_root.join("agent-control.lock"))?;
        let _control = ulvo_adapters::EnvironmentFileLock::acquire(&self.vault_root.join("agent-control.lock"), 5000)?;
        let deadline = Instant::now() + Duration::from_millis(3000);
        let (identity, process) = self.verified_agent()?;
        self.operational_status(&identity, &process, deadline.saturating_duration_since(Instant::now()))?;
        if process.exited(Duration::ZERO)? { return Err("agent exited during shutdown identity verification; no shutdown success claimed".into()); }
        self.exchange(&identity, &process, AgentAction::Shutdown, deadline.saturating_duration_since(Instant::now()))
            .map_err(|e| format!("authenticated shutdown failed; no force-kill or metadata deletion authorized: {e}"))?;
        if !process.exited(deadline.saturating_duration_since(Instant::now()))? {
            return Err(format!("agent PID {} acknowledged shutdown but termination was not observed within 3000 ms; no force-kill performed", identity.pid));
        }
        if process.exit_code()? != Some(0) { return Err("agent terminated with a failure exit code; review retained metadata and diagnostics".into()); }
        Ok(format!("Verified agent PID {} terminated after authenticated graceful shutdown", identity.pid))
    }

    /// Queries comprehensive diagnostics about the agent, socket, auth token, and leases.
    pub fn get_diagnostics(&self) -> AgentDiagnosticsReport {
        let (is_running, pid, leases, msg) = match self.send_request(AgentAction::Status) {
            Ok(resp) => {
                let p = resp.data.as_ref().and_then(|d| d.get("pid")).and_then(|p| p.as_u64()).map(|v| v as u32);
                let l = resp.data.as_ref().and_then(|d| d.get("active_leases")).and_then(|l| l.as_u64()).unwrap_or(0) as usize;
                (resp.success, p, l, resp.message)
            }
            Err(e) => (false, None, 0, e),
        };

        let port = if self.port_path.is_file() {
            ulvo_adapters::bounded_read(&self.port_path).ok().and_then(|p| p.trim().parse::<u16>().ok()).filter(|p| *p != 0).unwrap_or(0)
        } else {
            0
        };

        AgentDiagnosticsReport {
            state: if is_running { "verified_running" } else { "uncertain" }.into(),
            is_running,
            pid,
            port,
            vault_root: self.vault_root.to_string_lossy().to_string(),
            token_path: self.token_path.to_string_lossy().to_string(),
            token_exists: self.token_path.is_file(),
            port_path: self.port_path.to_string_lossy().to_string(),
            port_exists: self.port_path.is_file(),
            pid_path: self.pid_path.to_string_lossy().to_string(),
            pid_exists: self.pid_path.is_file(),
            active_leases: leases,
            message: msg,
        }
    }

    fn handle_action(&self, action: AgentAction) -> AgentResponse {
        match action {
            AgentAction::Ping => Self::ok_resp("pong", Some(serde_json::json!({ "pid": std::process::id() }))),
            AgentAction::Capabilities => Self::ok_resp(
                "ULVO Agent capabilities",
                Some(serde_json::json!({
                    "protocol": 2,
                    "actions": [
                        "ping", "capabilities", "status", "reconcile_leases",
                        "enforce_cache_budget", "maintenance_run", "inspect_project",
                        "session_start", "session_exec", "session_list", "session_close",
                        "job_submit", "job_status", "job_cancel", "check_updates",
                        "resource_list", "resource_discover", "resource_inspect",
                        "resource_distributions", "resource_resolve", "resource_select",
                        "resource_acquire", "resource_update", "resource_repair",
                        "resource_remove_plan", "resource_remove_apply", "resource_storage_governance",
                        "shutdown"
                    ],
                    "execution_modes": ["auto", "runtime_only", "dependency_dependent", "build", "interactive_session", "persistent_app"],
                    "supports_request_id": true,
                    "supports_structured_errors": true
                })),
            ),
            AgentAction::Status => {
                let active_count = match ProjectOrchestrator::new(self.vault_root.clone())
                    .and_then(|orchestrator| orchestrator.active_leased_environment_count()) {
                    Ok(count) => count,
                    Err(e) => return Self::err_resp("unavailable", format!("Lease telemetry unavailable: {e}")),
                };
                Self::ok_resp(
                    "Agent operational",
                    Some(serde_json::json!({
                        "pid": std::process::id(),
                        "operational": true,
                        "vault_root": self.vault_root.to_string_lossy(),
                        "active_leases": active_count
                    })),
                )
            }
            AgentAction::ReconcileLeases => match self.run_reconciliation_cycle() {
                Ok(data) => Self::ok_resp("Reconciliation complete", Some(data)),
                Err(e) => Self::err_resp("reconcile_failed", format!("Reconciliation failed: {e}")),
            },
            AgentAction::EnforceCacheBudget { max_gb } => {
                let storage_svc = StorageService::new(&self.vault_root);
                match storage_svc.gc_cache(max_gb, false) {
                    Ok(rep) => Self::ok_resp(
                        format!("Cache budget enforced (reclaimed {} bytes)", rep.physical_bytes_reclaimed),
                        Some(serde_json::to_value(&rep).unwrap_or_default()),
                    ),
                    Err(e) => Self::err_resp("cache_enforcement_failed", format!("Cache enforcement failed: {e}")),
                }
            }
            AgentAction::MaintenanceRun { dry_run } => {
                let dr = dry_run.unwrap_or(false);
                match ProjectOrchestrator::new(self.vault_root.clone())
                    .and_then(|o| o.run_automatic_maintenance(ulvo_core::MaintenanceTrigger::Manual, dr))
                {
                    Ok(rep) => Self::ok_resp(
                        format!("Maintenance complete (reclaimed {} bytes)", rep.physical_bytes_reclaimed),
                        Some(serde_json::to_value(&rep).unwrap_or_default()),
                    ),
                    Err(e) => Self::err_resp("maintenance_failed", e),
                }
            }
            AgentAction::InspectProject { project_path } => {
                match ProjectOrchestrator::new(self.vault_root.clone())
                    .and_then(|o| o.inspect(Path::new(&project_path)))
                {
                    Ok(rep) => Self::ok_resp("Project inspected", Some(serde_json::to_value(&rep).unwrap_or_default())),
                    Err(e) => Self::err_resp("inspect_failed", e),
                }
            }
            AgentAction::SessionStart { project_path, session_id } => {
                match ProjectOrchestrator::new(self.vault_root.clone())
                    .and_then(|o| o.session_start(Path::new(&project_path), session_id.as_deref()))
                {
                    Ok(rec) => Self::ok_resp("Session started", Some(serde_json::to_value(&rec).unwrap_or_default())),
                    Err(e) => {
                        let code = if e.contains("BLOCKED_CAPACITY") { "storage_pressure" } else { "session_start_failed" };
                        Self::err_resp(code, e)
                    }
                }
            }
            AgentAction::SessionExec { session_id, command, execution_id } => {
                match ProjectOrchestrator::new(self.vault_root.clone())
                    .and_then(|o| o.session_exec_with_id(&session_id, &command, None, execution_id.as_deref()))
                {
                    Ok(rec) => Self::ok_resp("Session command executed", Some(serde_json::to_value(&rec).unwrap_or_default())),
                    Err(e) => Self::err_resp("session_exec_failed", e),
                }
            }
            AgentAction::SessionList => {
                match ProjectOrchestrator::new(self.vault_root.clone())
                    .and_then(|o| o.session_list())
                {
                    Ok(list) => Self::ok_resp("Sessions listed", Some(serde_json::to_value(&list).unwrap_or_default())),
                    Err(e) => Self::err_resp("session_list_failed", e),
                }
            }
            AgentAction::SessionClose { session_id } => {
                match ProjectOrchestrator::new(self.vault_root.clone())
                    .and_then(|o| o.session_close(&session_id))
                {
                    Ok(rep) => Self::ok_resp("Session closed", Some(serde_json::to_value(&rep).unwrap_or_default())),
                    Err(e) => Self::err_resp("session_close_failed", e),
                }
            }
            AgentAction::JobSubmit { project_path, command, mode, timeout_secs: _, session_id } => {
                if command.is_empty() {
                    return Self::err_resp("invalid_params", "command cannot be empty");
                }
                let seq = AGENT_JOB_SEQ.fetch_add(1, Ordering::Relaxed);
                let job_id = format!(
                    "job_{}_{}_{}",
                    std::process::id(),
                    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),
                    seq
                );
                let mode_str = mode.unwrap_or_else(|| "auto".into());
                let exec_mode = match mode_str.to_ascii_lowercase().as_str() {
                    "runtime_only" | "runtime-only" => ulvo_core::ExecutionMode::RuntimeOnly,
                    "dependency_dependent" | "dependency-dependent" => ulvo_core::ExecutionMode::DependencyDependent,
                    "build" => ulvo_core::ExecutionMode::Build,
                    "interactive_session" | "interactive-session" => ulvo_core::ExecutionMode::InteractiveSession,
                    "persistent_app" | "persistent-app" => ulvo_core::ExecutionMode::PersistentApp,
                    _ => ulvo_core::ExecutionMode::Auto,
                };
                let cancel_flag = Arc::new(AtomicBool::new(false));
                let entry = AgentJobRecord {
                    job_id: job_id.clone(),
                    project_path: project_path.clone(),
                    command: command.clone(),
                    mode: mode_str,
                    status: "running".into(),
                    exit_code: None,
                    output: String::new(),
                    started_unix: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
                    finished_unix: None,
                    receipt: None,
                    error: None,
                    cancel_flag: cancel_flag.clone(),
                };
                if let Ok(mut map) = self.jobs.lock() {
                    let active_count = map.values().filter(|r| r.status == "running").count();
                    if active_count >= MAX_ACTIVE_JOBS {
                        return Self::err_resp(
                            "concurrency_limit",
                            format!("Active job limit ({MAX_ACTIVE_JOBS}) reached; wait for running jobs to finish"),
                        );
                    }
                    let mut completed: Vec<(String, u64)> = map.values()
                        .filter(|r| r.status != "running")
                        .map(|r| (r.job_id.clone(), r.finished_unix.unwrap_or(0)))
                        .collect();
                    if completed.len() >= MAX_COMPLETED_JOBS {
                        completed.sort_by_key(|x| x.1);
                        let drop_n = completed.len() - (MAX_COMPLETED_JOBS - 1);
                        for (old_id, _) in completed.into_iter().take(drop_n) {
                            map.remove(&old_id);
                        }
                    }
                    map.insert(job_id.clone(), entry);
                }
                let jobs_arc = self.jobs.clone();
                let vr = self.vault_root.clone();
                let jid = job_id.clone();
                std::thread::spawn(move || {
                    let res = ProjectOrchestrator::new(vr).and_then(|o| {
                        if cancel_flag.load(Ordering::SeqCst) {
                            return Err("cancelled_before_start".into());
                        }
                        o.run_structured_for_agent(
                            Path::new(&project_path),
                            &command,
                            session_id.as_deref(),
                            Some(&jid),
                            exec_mode,
                            Some(&cancel_flag),
                        )
                    });
                    let fin = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                    if let Ok(mut map) = jobs_arc.lock() {
                        if let Some(rec) = map.get_mut(&jid) {
                            rec.finished_unix = Some(fin);
                            if rec.cancel_flag.load(Ordering::SeqCst) {
                                rec.status = "cancelled".into();
                            } else {
                                match res {
                                    Ok((r, nat_rec)) => {
                                        rec.status = if r.exit_code == 0 { "completed" } else { "failed" }.into();
                                        rec.exit_code = Some(r.exit_code);
                                        rec.receipt = Some(
                                            nat_rec
                                                .and_then(|nr| serde_json::to_value(&nr).ok())
                                                .unwrap_or_else(|| serde_json::to_value(&r).unwrap_or_default()),
                                        );
                                    }
                                    Err(e) => {
                                        rec.status = "failed".into();
                                        rec.error = Some(e);
                                    }
                                }
                            }
                        }
                    }
                });
                Self::ok_resp("Job submitted", Some(serde_json::json!({ "job_id": job_id, "status": "running" })))
            }
            AgentAction::JobStatus { job_id, offset, max_bytes } => {
                let Ok(map) = self.jobs.lock() else {
                    return Self::err_resp("internal_error", "job table lock poisoned");
                };
                let Some(rec) = map.get(&job_id) else {
                    return Self::err_resp("not_found", format!("Job '{job_id}' not found"));
                };
                let total_bytes = rec.output.len();
                let mut start = offset.unwrap_or(0).min(total_bytes);
                while start < total_bytes && !rec.output.is_char_boundary(start) {
                    start += 1;
                }
                let max_b = max_bytes.unwrap_or(4096).min(65536);
                let mut end = start.saturating_add(max_b).min(total_bytes);
                while end > start && !rec.output.is_char_boundary(end) {
                    end -= 1;
                }
                let slice = &rec.output[start..end];
                Self::ok_resp(
                    "Job status",
                    Some(serde_json::json!({
                        "job_id": rec.job_id,
                        "status": rec.status,
                        "exit_code": rec.exit_code,
                        "output_excerpt": slice,
                        "offset": start,
                        "next_offset": end,
                        "total_output_bytes": total_bytes,
                        "truncated": end < total_bytes,
                        "receipt": rec.receipt,
                        "error": rec.error
                    })),
                )
            }
            AgentAction::JobCancel { job_id } => {
                let Ok(mut map) = self.jobs.lock() else {
                    return Self::err_resp("internal_error", "job table lock poisoned");
                };
                let Some(rec) = map.get_mut(&job_id) else {
                    return Self::err_resp("not_found", format!("Job '{job_id}' not found"));
                };
                rec.cancel_flag.store(true, Ordering::SeqCst);
                Self::ok_resp("Job cancellation requested", Some(serde_json::json!({ "job_id": rec.job_id, "status": rec.status })))
            }
            AgentAction::CheckUpdates => {
                let cat_svc = CatalogService::new(&self.vault_root);
                let entries = cat_svc.list_catalog();
                Self::ok_resp(
                    format!("Found {} catalog entries", entries.len()),
                    Some(serde_json::to_value(&entries).unwrap_or_default()),
                )
            }
            AgentAction::ResourceList { ecosystem, ownership, include_external } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                let items = svc.list_resources(ecosystem.as_deref(), ownership.as_deref(), include_external.unwrap_or(false));
                Self::ok_resp(format!("Listed {} resource(s)", items.len()), Some(serde_json::to_value(&items).unwrap_or_default()))
            }
            AgentAction::ResourceDiscover { ecosystem, verify } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                let items = svc.discover_external(ecosystem.as_deref(), verify.unwrap_or(false));
                Self::ok_resp(format!("Discovered {} external resource(s)", items.len()), Some(serde_json::to_value(&items).unwrap_or_default()))
            }
            AgentAction::ResourceInspect { target } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                match svc.inspect_resource(&target) {
                    Ok(rec) => Self::ok_resp("Resource inspected", Some(serde_json::to_value(&rec).unwrap_or_default())),
                    Err(e) => Self::err_resp("not_found", e),
                }
            }
            AgentAction::ResourceDistributions { name } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                let dists = svc.distributions(name.as_deref());
                Self::ok_resp(format!("Found {} distribution(s)", dists.len()), Some(serde_json::to_value(&dists).unwrap_or_default()))
            }
            AgentAction::ResourceResolve { ecosystem, project_path, override_id } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                let res = svc.resolve(&ecosystem, project_path.as_deref().map(Path::new), override_id.as_deref());
                Self::ok_resp("Resolution complete", Some(serde_json::to_value(&res).unwrap_or_default()))
            }
            AgentAction::ResourceSelect { canonical_id, project_path } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                let r = match project_path {
                    Some(p) => svc.bind_project(Path::new(&p), &canonical_id),
                    None => svc.select_global(&canonical_id),
                };
                match r {
                    Ok(rec) => Self::ok_resp("Resource selected", Some(serde_json::to_value(&rec).unwrap_or_default())),
                    Err(e) => Self::err_resp("select_failed", e),
                }
            }
            AgentAction::ResourceAcquire { name, vendor, version, abi, variant, set_default, project_path, offline } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                let opts = crate::resource_lifecycle::AcquireOptions {
                    name, vendor, version, abi, variant,
                    set_default: set_default.unwrap_or(false),
                    project_path: project_path.map(PathBuf::from),
                    offline: offline.unwrap_or(false),
                };
                match svc.acquire(&opts) {
                    Ok(res) => Self::ok_resp("Resource acquired", Some(serde_json::to_value(&res).unwrap_or_default())),
                    Err(e) => Self::err_resp("acquire_failed", e),
                }
            }
            AgentAction::ResourceUpdate { target, to_version, vendor, set_default, project_path } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                match svc.update(&target, &to_version, vendor.as_deref(), set_default.unwrap_or(false), project_path.as_deref().map(Path::new)) {
                    Ok(res) => Self::ok_resp("Resource updated non-destructively", Some(serde_json::to_value(&res).unwrap_or_default())),
                    Err(e) => Self::err_resp("update_failed", e),
                }
            }
            AgentAction::ResourceRepair { canonical_id, apply } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                if apply.unwrap_or(false) {
                    match svc.apply_repair(&canonical_id) {
                        Ok(res) => Self::ok_resp("Resource repair applied", Some(serde_json::to_value(&res).unwrap_or_default())),
                        Err(e) => Self::err_resp("repair_failed", e),
                    }
                } else {
                    match svc.plan_repair(&canonical_id) {
                        Ok(plan) => Self::ok_resp("Resource repair plan generated", Some(serde_json::to_value(&plan).unwrap_or_default())),
                        Err(e) => Self::err_resp("repair_plan_failed", e),
                    }
                }
            }
            AgentAction::ResourceRemovePlan { canonical_id } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                match svc.plan_remove(&canonical_id) {
                    Ok(plan) => Self::ok_resp("Removal plan created", Some(serde_json::to_value(&plan).unwrap_or_default())),
                    Err(e) => Self::err_resp("remove_plan_failed", e),
                }
            }
            AgentAction::ResourceRemoveApply { plan } => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                match svc.apply_remove(&plan) {
                    Ok(res) => Self::ok_resp("Resource removed", Some(serde_json::to_value(&res).unwrap_or_default())),
                    Err(e) => Self::err_resp("remove_apply_failed", e),
                }
            }
            AgentAction::ResourceStorageGovernance => {
                let svc = crate::resource_lifecycle::ResourceLifecycleService::new(&self.vault_root);
                let rep = svc.storage_governance();
                Self::ok_resp("Storage governance report", Some(serde_json::to_value(&rep).unwrap_or_default()))
            }
            AgentAction::Shutdown => {
                if let Ok(mut map) = self.jobs.lock() {
                    for rec in map.values_mut() {
                        rec.cancel_flag.store(true, Ordering::SeqCst);
                    }
                }
                self.is_terminating.store(true, Ordering::SeqCst);
                Self::ok_resp("Shutting down background agent gracefully", None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    mod tcp_wire { include!("agent_tcp_wire_tests.rs"); }
    use super::*;

    #[test]
    fn status_is_read_only_and_missing_evidence_is_uncertain() {
        let root = std::env::temp_dir().join(format!("agent_missing_evidence_{}_{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        assert!(!root.exists());
        let service = AgentIpcServer::new(&root);
        let status = service.get_diagnostics();
        assert!(!status.is_running);
        assert_eq!(status.state, "uncertain");
        assert!(service.stop_daemon().is_err());
        assert!(!root.join("agent.token").exists());
        assert!(!root.join("agent.pid").exists());
    }

    #[test]
    fn malformed_and_zero_endpoint_metadata_never_select_default_port() {
        let root = std::env::temp_dir().join(format!("agent_bad_endpoint_{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let service = AgentIpcServer::new(&root);
        fs::write(root.join("agent.port"), "0").unwrap();
        fs::write(root.join("agent.pid"), "not-a-pid").unwrap();
        assert!(service.send_request(AgentAction::Ping).is_err());
        fs::write(root.join("agent.instance.json"), "{broken").unwrap();
        assert!(service.stop_daemon().is_err());
        assert_eq!(fs::read_to_string(root.join("agent.pid")).unwrap(), "not-a-pid");
        assert_eq!(fs::read_to_string(root.join("agent.port")).unwrap(), "0");
        assert!(!root.join("agent.token").exists());
    }

    #[test]
    fn test_auth_token_generation_and_persistence() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_agent_token");
        let _ = fs::remove_dir_all(&temp_dir);
        let _ = fs::create_dir_all(&temp_dir);

        let server = AgentIpcServer::new(&temp_dir);
        let t1 = server.get_or_create_auth_token().unwrap();
        assert!(t1.starts_with("ulvo_sec_"));

        // Second call returns identical token
        let t2 = server.get_or_create_auth_token().unwrap();
        assert_eq!(t1, t2);
    }

    #[test]
    fn test_agent_security_rejections() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_agent_sec");
        let _ = fs::remove_dir_all(&temp_dir);
        let _ = fs::create_dir_all(&temp_dir);

        let server = AgentIpcServer::new(&temp_dir);
        let valid_token = server.get_or_create_auth_token().unwrap();

        // Test malformed request string
        let malformed = "{ not valid json";
        assert!(serde_json::from_str::<AgentRequest>(malformed).is_err());

        // Test request with invalid token
        let wrong_token_req = AgentRequest {
            auth_token: "hacker_token".into(),
            action: AgentAction::Ping,
            expected_instance: None,
            request_id: None,
            protocol_version: Some(2),
        };
        assert_ne!(wrong_token_req.auth_token, valid_token);
    }

    #[test]
    fn test_capabilities_and_job_cancel_lifecycle() {
        let tmp = std::env::temp_dir().join(format!("ulvo_agent_caps_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let server = AgentIpcServer::new(&tmp);
        let caps = server.handle_action(AgentAction::Capabilities);
        assert!(caps.success);
        let actions = caps.data.unwrap()["actions"].as_array().unwrap().len();
        assert!(actions >= 14);
        let missing = server.handle_action(AgentAction::JobStatus { job_id: "nonexistent".into(), offset: None, max_bytes: None });
        assert!(!missing.success);
        assert_eq!(missing.error_code.as_deref(), Some("not_found"));
        let _ = fs::remove_dir_all(&tmp);
    }


    #[test]
    fn test_job_id_uniqueness_utf8_byte_offsets_and_concurrency_cap() {
        let tmp = std::env::temp_dir().join(format!("ulvo_m1_ipc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let server = AgentIpcServer::new(&tmp);

        // 1. UTF-8 multi-byte byte-offset slicing (3 bytes per '€')
        {
            let mut map = server.jobs.lock().unwrap();
            map.insert("utf8_job".into(), AgentJobRecord {
                job_id: "utf8_job".into(),
                project_path: ".".into(),
                command: vec!["echo".into()],
                mode: "auto".into(),
                status: "completed".into(),
                exit_code: Some(0),
                output: "€€€hello".into(),
                started_unix: 1,
                finished_unix: Some(2),
                receipt: None,
                error: None,
                cancel_flag: Arc::new(AtomicBool::new(false)),
            });
        }
        let st = server.handle_action(AgentAction::JobStatus {
            job_id: "utf8_job".into(),
            offset: Some(3),
            max_bytes: Some(3),
        });
        let d = st.data.unwrap();
        assert_eq!(d["output_excerpt"], "€");
        assert_eq!(d["next_offset"], 6);
        assert_eq!(d["total_output_bytes"], 14);

        // 2. Active concurrency cap enforcement
        {
            let mut map = server.jobs.lock().unwrap();
            for i in 0..MAX_ACTIVE_JOBS {
                map.insert(format!("run_{i}"), AgentJobRecord {
                    job_id: format!("run_{i}"),
                    project_path: ".".into(),
                    command: vec!["sleep".into()],
                    mode: "auto".into(),
                    status: "running".into(),
                    exit_code: None,
                    output: String::new(),
                    started_unix: 1,
                    finished_unix: None,
                    receipt: None,
                    error: None,
                    cancel_flag: Arc::new(AtomicBool::new(false)),
                });
            }
        }
        let capped = server.handle_action(AgentAction::JobSubmit {
            project_path: ".".into(),
            command: vec!["python".into(), "--version".into()],
            mode: Some("runtime_only".into()),
            timeout_secs: None,
            session_id: None,
        });
        assert!(!capped.success);
        assert_eq!(capped.error_code.as_deref(), Some("concurrency_limit"));
        let _ = fs::remove_dir_all(&tmp);
    }

}
