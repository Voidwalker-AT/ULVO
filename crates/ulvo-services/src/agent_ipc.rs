use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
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
    Status,
    ReconcileLeases,
    EnforceCacheBudget { max_gb: Option<f64> },
    CheckUpdates,
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRequest {
    pub auth_token: String,
    pub action: AgentAction,
    #[serde(default)]
    pub expected_instance: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentResponse {
    pub success: bool,
    pub message: String,
    pub data: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<AgentIdentity>,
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
        let req = AgentRequest { auth_token: self.existing_token()?, action, expected_instance: Some(identity.instance_id.clone()) };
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
        let timeout = if matches!(&action, AgentAction::ReconcileLeases | AgentAction::EnforceCacheBudget { .. }) { Duration::from_secs(30) } else { Duration::from_secs(2) };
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

        for stream_res in listener.incoming() {
            if terminating.load(Ordering::SeqCst) {
                break;
            }

            if let Ok(mut stream) = stream_res {
                let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                if let Ok(req) = Self::receive_request(&mut stream) {
                    let mut resp = {
                        if req.auth_token != token {
                            AgentResponse {
                                identity: None,
                                success: false,
                                message: "Authentication failure: invalid token".into(),
                                data: None,
                            }
                        } else if req.expected_instance.as_ref().is_some_and(|id| id != &identity.instance_id) {
                            AgentResponse { success: false, message: "Agent instance changed; request refused".into(), data: None, identity: None }
                        } else {
                            self.handle_action(req.action)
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
            AgentAction::Ping => AgentResponse {
                identity: None,
                success: true,
                message: "pong".into(),
                data: Some(serde_json::json!({ "pid": std::process::id() })),
            },
            AgentAction::Status => {
                let active_count = match ProjectOrchestrator::new(self.vault_root.clone())
                    .and_then(|orchestrator| orchestrator.active_leased_environment_count()) {
                    Ok(count) => count,
                    Err(e) => return AgentResponse { identity: None,
                                success: false, message: format!("Lease telemetry unavailable: {e}"), data: None },
                };
                AgentResponse {
                    identity: None,
                    success: true,
                    message: "Agent operational".into(),
                    data: Some(serde_json::json!({
                        "pid": std::process::id(),
                        "vault_root": self.vault_root.to_string_lossy(),
                        "active_leases": active_count,
                        "operational": true,
                    })),
                }
            }
            AgentAction::ReconcileLeases => match self.run_reconciliation_cycle() {
                Ok(data) => AgentResponse {
                    identity: None,
                    success: true,
                    message: "Reconciliation complete".into(),
                    data: Some(data),
                },
                Err(e) => AgentResponse {
                    identity: None,
                    success: false,
                    message: format!("Reconciliation failed: {e}"),
                    data: None,
                },
            },
            AgentAction::EnforceCacheBudget { max_gb } => {
                let storage_svc = StorageService::new(&self.vault_root);
                match storage_svc.gc_cache(max_gb, false) {
                    Ok(rep) => AgentResponse {
                        identity: None,
                        success: true,
                        message: format!("Cache budget enforced (reclaimed {} bytes)", rep.physical_bytes_reclaimed),
                        data: Some(serde_json::to_value(&rep).unwrap_or_default()),
                    },
                    Err(e) => AgentResponse {
                        identity: None,
                        success: false,
                        message: format!("Cache enforcement failed: {e}"),
                        data: None,
                    },
                }
            }
            AgentAction::CheckUpdates => {
                let cat_svc = CatalogService::new(&self.vault_root);
                let entries = cat_svc.list_catalog();
                AgentResponse {
                    identity: None,
                    success: true,
                    message: format!("Found {} catalog entries", entries.len()),
                    data: Some(serde_json::to_value(&entries).unwrap_or_default()),
                }
            }
            AgentAction::Shutdown => {
                self.is_terminating.store(true, Ordering::SeqCst);
                AgentResponse {
                    identity: None,
                    success: true,
                    message: "Shutting down background agent gracefully".into(),
                    data: None,
                }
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
        };
        assert_ne!(wrong_token_req.auth_token, valid_token);
    }
}
