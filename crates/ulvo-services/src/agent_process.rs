//! Read-only process evidence. No process-termination capability is exposed.
use std::{path::{Path, PathBuf}, time::Duration};

pub(crate) fn path_key(path: &Path) -> String {
    ulvo_core::strip_unc_prefix(path).to_string_lossy().replace('/', "\\").to_lowercase()
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{ffi::c_void, os::windows::{ffi::OsStringExt, io::{OwnedHandle, FromRawHandle, AsRawHandle}}};
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetProcessTimes(handle: *mut c_void, creation: *mut u64, exit: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
        fn QueryFullProcessImageNameW(handle: *mut c_void, flags: u32, name: *mut u16, size: *mut u32) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, millis: u32) -> u32;
        fn GetExitCodeProcess(handle: *mut c_void, code: *mut u32) -> i32;
    }
    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetExtendedTcpTable(table: *mut c_void, size: *mut u32, order: i32, family: u32, class: u32, reserved: u32) -> u32;
    }
    pub(crate) struct AgentProcess { handle: OwnedHandle, pub pid: u32, pub created: u64, pub executable: PathBuf }
    impl AgentProcess {
        pub fn open(pid: u32) -> Result<Self, String> {
            let raw = unsafe { OpenProcess(0x1000 | 0x100000, 0, pid) };
            if raw.is_null() { return Err(format!("process {pid} identity is unavailable (uncertain): {}", std::io::Error::last_os_error())); }
            unsafe { Self::from_created(raw, pid) }
        }
        /// Takes ownership of the handle returned by CreateProcessW.
        pub unsafe fn from_created(raw: *mut c_void, pid: u32) -> Result<Self, String> {
            let handle = OwnedHandle::from_raw_handle(raw);
            let (mut created, mut exit, mut kernel, mut user) = (0u64, 0u64, 0u64, 0u64);
            if GetProcessTimes(handle.as_raw_handle(), &mut created, &mut exit, &mut kernel, &mut user) == 0 {
                return Err(format!("process {pid} creation time is uncertain: {}", std::io::Error::last_os_error()));
            }
            let mut name = vec![0u16; 32768]; let mut size = name.len() as u32;
            if QueryFullProcessImageNameW(handle.as_raw_handle(), 0, name.as_mut_ptr(), &mut size) == 0 {
                return Err(format!("process {pid} executable identity is uncertain: {}", std::io::Error::last_os_error()));
            }
            let executable = std::fs::canonicalize(PathBuf::from(std::ffi::OsString::from_wide(&name[..size as usize])))
                .map_err(|e| format!("process {pid} executable cannot be resolved: {e}"))?;
            Ok(Self { handle, pid, created, executable })
        }
        pub fn exited(&self, timeout: Duration) -> Result<bool, String> {
            match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), timeout.as_millis().min(u32::MAX as u128 - 1) as u32) } {
                0 => Ok(true), 258 => Ok(false), _ => Err(format!("process {} exit observation is uncertain: {}", self.pid, std::io::Error::last_os_error())),
            }
        }
        pub fn exit_code(&self) -> Result<Option<u32>, String> {
            if !self.exited(Duration::ZERO)? { return Ok(None); }
            let mut code = 0;
            if unsafe { GetExitCodeProcess(self.handle.as_raw_handle(), &mut code) } == 0 { return Err("agent exit code is uncertain".into()); }
            Ok(Some(code))
        }
        /// Bind the connected server-side flow before disclosing the token.
        pub fn owns_connection(&self, stream: &std::net::TcpStream, timeout: Duration) -> Result<(), String> {
            // Windows can expose a pre-accept row immediately after connect.
            // Keep credentials withheld while observing, within the caller's
            // existing deadline rather than extending readiness/shutdown time.
            let deadline = std::time::Instant::now() + timeout.min(Duration::from_millis(1500));
            loop {
                match self.owns_connection_snapshot(stream) {
                    Ok(()) => return Ok(()),
                    Err(error) => {
                        if std::time::Instant::now() >= deadline || self.exited(Duration::ZERO)? { return Err(error); }
                        std::thread::sleep(Duration::from_millis(5).min(deadline.saturating_duration_since(std::time::Instant::now())));
                    }
                }
            }
        }

        fn owns_connection_snapshot(&self, stream: &std::net::TcpStream) -> Result<(), String> {
            let std::net::SocketAddr::V4(local) = stream.local_addr().map_err(|e| e.to_string())? else { return Err("agent client address is not IPv4".into()); };
            let std::net::SocketAddr::V4(peer) = stream.peer_addr().map_err(|e| e.to_string())? else { return Err("agent endpoint is not IPv4".into()); };
            if !peer.ip().is_loopback() || self.exited(Duration::ZERO)? { return Err("agent endpoint lifetime is uncertain".into()); }
            let mut size = 0u32;
            let first = unsafe { GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, 2, 5, 0) };
            if first != 122 { return Err(format!("TCP ownership inspection is uncertain: error {first}")); }
            for _ in 0..3 {
                if !(4..=16 * 1024 * 1024).contains(&size) { return Err("TCP ownership table size is invalid".into()); }
                let mut words = vec![0u32; (size as usize).div_ceil(4)];
                let result = unsafe { GetExtendedTcpTable(words.as_mut_ptr() as *mut _, &mut size, 0, 2, 5, 0) };
                if result == 122 { continue; }
                if result != 0 { return Err(format!("TCP ownership inspection is uncertain: error {result}")); }
                let count = words[0] as usize;
                if count > (words.len() - 1) / 6 { return Err("TCP ownership table is truncated".into()); }
                for row in words[1..1 + count * 6].chunks_exact(6) {
                    if row[0] == 5 && row[1] == u32::from_ne_bytes(peer.ip().octets())
                        && u16::from_be(row[2] as u16) == peer.port()
                        && row[3] == u32::from_ne_bytes(local.ip().octets())
                        && u16::from_be(row[4] as u16) == local.port() && row[5] == self.pid {
                        return if self.exited(Duration::ZERO)? { Err("agent exited during TCP ownership verification".into()) } else { Ok(()) };
                    }
                }
                return Err("connected endpoint is not owned by the verified agent process; token not sent".into());
            }
            Err("TCP ownership table changed repeatedly; state uncertain".into())
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn process_lifetime_child() {
            if std::env::var_os("ULVO_NATIVE_HANDLE_TEST_CHILD").is_some() {
                use std::io::Read;
                std::io::stdin().read_exact(&mut [0u8; 1]).unwrap();
            }
        }
        #[test]
        fn handle_observes_original_lifetime_after_exit() {
            use std::{process::{Command, Stdio}, io::Write};
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "agent_process::native::tests::process_lifetime_child", "--test-threads=1"])
                .env("ULVO_NATIVE_HANDLE_TEST_CHILD", "1")
                .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            let process = AgentProcess::open(child.id()).unwrap();
            assert!(process.created > 0 && process.executable.is_absolute());
            assert!(!process.exited(Duration::ZERO).unwrap());
            child.stdin.take().unwrap().write_all(b"done\n").unwrap();
            assert!(process.exited(Duration::from_secs(3)).unwrap());
            assert_eq!(process.exit_code().unwrap(), Some(0));
            assert!(child.wait().unwrap().success());
        }
        #[test]
        fn inaccessible_identity_is_error_not_ownership() {
            assert!(AgentProcess::open(u32::MAX).is_err());
        }
    }
}
#[cfg(windows)]
pub(crate) use native::AgentProcess;

#[cfg(not(windows))]
pub(crate) struct AgentProcess { pub pid: u32, pub created: u64, pub executable: PathBuf }
#[cfg(not(windows))]
impl AgentProcess {
    pub fn open(_pid: u32) -> Result<Self, String> { Err("verified agent lifecycle requires Windows process handles on this beta platform".into()) }
    pub fn exited(&self, _timeout: Duration) -> Result<bool, String> { Err("process exit cannot be verified on this platform".into()) }
    pub fn exit_code(&self) -> Result<Option<u32>, String> { Err("process exit cannot be verified on this platform".into()) }
    pub fn owns_connection(&self, _stream: &std::net::TcpStream, _timeout: Duration) -> Result<(), String> { Err("TCP ownership cannot be verified on this platform".into()) }
}
