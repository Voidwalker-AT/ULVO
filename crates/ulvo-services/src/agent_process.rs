//! Read-only process evidence. No process-termination capability is exposed.
use std::{path::{Path, PathBuf}, time::Duration};

pub(crate) fn path_key(path: &Path) -> String {
    ulvo_core::strip_unc_prefix(path).to_string_lossy().replace('/', "\\").to_lowercase()
}

#[cfg(windows)]
mod native {
    use super::*;
    #[cfg(test)]
    mod diagnostics { include!("agent_tcp_diagnostics.rs"); }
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
    // We verify an established connection, not listener/bound socket entries.
    // OWNER_PID_ALL can report a non-ESTAB state for a live accepted flow on
    // the qualified host; the connections view supplies the exact native row.
    const TCP_TABLE_OWNER_PID_CONNECTIONS: u32 = 4;

    #[repr(C)]
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub(crate) struct MibTcpRowOwnerPid {
        pub dw_state: u32,
        pub dw_local_addr: u32,
        pub dw_local_port: u32,
        pub dw_remote_addr: u32,
        pub dw_remote_port: u32,
        pub dw_owning_pid: u32,
    }

    #[repr(C)]
    pub(crate) struct MibTcpTableOwnerPid {
        pub dw_num_entries: u32,
        pub table: [MibTcpRowOwnerPid; 1],
    }

    const _: () = {
        assert!(std::mem::size_of::<MibTcpRowOwnerPid>() == 24);
        assert!(std::mem::align_of::<MibTcpRowOwnerPid>() == 4);
        assert!(std::mem::size_of::<MibTcpTableOwnerPid>() == 28);
        assert!(std::mem::align_of::<MibTcpTableOwnerPid>() == 4);
        assert!(core::mem::offset_of!(MibTcpTableOwnerPid, dw_num_entries) == 0);
        assert!(core::mem::offset_of!(MibTcpTableOwnerPid, table) == 4);
        assert!(core::mem::offset_of!(MibTcpRowOwnerPid, dw_state) == 0);
        assert!(core::mem::offset_of!(MibTcpRowOwnerPid, dw_local_addr) == 4);
        assert!(core::mem::offset_of!(MibTcpRowOwnerPid, dw_local_port) == 8);
        assert!(core::mem::offset_of!(MibTcpRowOwnerPid, dw_remote_addr) == 12);
        assert!(core::mem::offset_of!(MibTcpRowOwnerPid, dw_remote_port) == 16);
        assert!(core::mem::offset_of!(MibTcpRowOwnerPid, dw_owning_pid) == 20);
    };

    pub(crate) fn parse_tcp_table_owner_pid(bytes: &[u8]) -> Result<(u32, &[MibTcpRowOwnerPid]), String> {
        if (bytes.as_ptr() as usize) % std::mem::align_of::<u32>() != 0 {
            return Err("TCP table buffer is not aligned to 4-byte boundary".into());
        }
        if bytes.len() < std::mem::size_of::<u32>() {
            return Err("TCP table buffer is truncated: smaller than header".into());
        }
        let num_entries = unsafe { *(bytes.as_ptr() as *const u32) };
        let row_count = num_entries as usize;
        let header_size = std::mem::size_of::<u32>();
        let row_size = std::mem::size_of::<MibTcpRowOwnerPid>();
        let required_bytes = row_count
            .checked_mul(row_size)
            .and_then(|r| r.checked_add(header_size))
            .ok_or_else(|| "TCP table entry count causes integer overflow".to_string())?;

        if bytes.len() < required_bytes {
            return Err(format!(
                "TCP table buffer is truncated: contains {} bytes, but {row_count} entries require {required_bytes} bytes",
                bytes.len()
            ));
        }

        let table_ptr = unsafe { bytes.as_ptr().add(header_size) as *const MibTcpRowOwnerPid };
        let rows = unsafe { std::slice::from_raw_parts(table_ptr, row_count) };
        Ok((num_entries, rows))
    }

    fn owns_row(row: &MibTcpRowOwnerPid, local: std::net::SocketAddrV4, peer: std::net::SocketAddrV4, pid: u32) -> bool {
        row.dw_state == 5
            && row.dw_local_addr == u32::from_ne_bytes(peer.ip().octets())
            && u16::from_be((row.dw_local_port & 0xffff) as u16) == peer.port()
            && row.dw_remote_addr == u32::from_ne_bytes(local.ip().octets())
            && u16::from_be((row.dw_remote_port & 0xffff) as u16) == local.port()
            && row.dw_owning_pid == pid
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
            #[cfg(test)] diagnostics::attempt(self,local,peer);
            if !peer.ip().is_loopback() || self.exited(Duration::ZERO)? { return Err("agent endpoint lifetime is uncertain".into()); }
            let mut size = 0u32;
            let first = unsafe { GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, 2, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
            #[cfg(test)] diagnostics::size_query(first,size);
            if first != 122 { return Err(format!("TCP ownership inspection is uncertain: error {first}")); }
            for _ in 0..3 {
                if !(4..=16 * 1024 * 1024).contains(&size) { return Err("TCP ownership table size is invalid".into()); }
                let mut words = vec![0u32; (size as usize).div_ceil(4)];
                #[cfg(test)] let allocated=size;
                let result = unsafe { GetExtendedTcpTable(words.as_mut_ptr() as *mut _, &mut size, 0, 2, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
                #[cfg(test)] diagnostics::table_query(result,allocated,size);
                if result == 122 { continue; }
                if result != 0 { return Err(format!("TCP ownership inspection is uncertain: error {result}")); }

                let byte_slice = unsafe {
                    std::slice::from_raw_parts(words.as_ptr() as *const u8, size as usize)
                };
                let (_count, rows) = parse_tcp_table_owner_pid(byte_slice)?;
                #[cfg(test)] diagnostics::rows(_count,rows,local,peer,self.pid);

                let mut found = false;
                for row in rows {
                    if owns_row(row, local, peer, self.pid) {
                        found = true;
                        break;
                    }
                }

                if found {
                    #[cfg(test)] diagnostics::before_final_liveness();
                    return if self.exited(Duration::ZERO)? { Err("agent exited during TCP ownership verification".into()) } else { Ok(()) };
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

        #[test]
        fn owns_connection_verifies_local_listener() {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            let (server, _) = listener.accept().unwrap();
            let process = AgentProcess::open(std::process::id()).unwrap();
            let (ownership,report)=diagnostics::observe(&process,&client,Duration::from_secs(1));
            println!("tcp_ownership_trace={report}");
            assert!(ownership.is_ok(), "self-listener ownership: {ownership:?}");
            drop(server);
            drop(client);
            drop(listener);
        }

        #[test]
        fn owns_connection_rejects_unrelated_genuine_process() {
            use std::{process::{Command, Stdio}, io::Write};
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            let (server, _) = listener.accept().unwrap();

            // Spawn a genuine separate child process; PID arithmetic is strictly prohibited
            let mut unrelated_child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "agent_process::native::tests::process_lifetime_child", "--test-threads=1"])
                .env("ULVO_NATIVE_HANDLE_TEST_CHILD", "1")
                .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            let unrelated_process = AgentProcess::open(unrelated_child.id()).unwrap();

            // Verify that querying ownership against this genuine external process fails closed
            assert!(unrelated_process.owns_connection(&client, Duration::from_millis(50)).is_err());

            // Clean up child process
            unrelated_child.stdin.take().unwrap().write_all(b"done\n").unwrap();
            let _ = unrelated_child.wait();
            drop(server);
            drop(client);
            drop(listener);
        }

        #[test]
        fn tcp_table_parser_rejects_unaligned_buffer() {
            let buffer = [0u8; 64];
            let unaligned = &buffer[1..];
            assert!(parse_tcp_table_owner_pid(unaligned).is_err());
        }

        #[test]
        fn tcp_table_parser_rejects_truncated_header() {
            assert!(parse_tcp_table_owner_pid(&[]).is_err());
            let small = [0u8; 3];
            assert!(parse_tcp_table_owner_pid(&small).is_err());
        }

        #[test]
        fn tcp_table_parser_rejects_truncated_rows() {
            let mut words = [0u32; 7]; // 28 bytes
            words[0] = 3; // Declares 3 entries (requires 4 + 72 = 76 bytes)
            let bytes = unsafe { std::slice::from_raw_parts(words.as_ptr() as *const u8, words.len() * 4) };
            assert!(parse_tcp_table_owner_pid(bytes).is_err());
        }

        #[test]
        fn tcp_table_parser_rejects_overflowing_entry_count() {
            let mut words = [0u32; 4];
            words[0] = u32::MAX;
            let bytes = unsafe { std::slice::from_raw_parts(words.as_ptr() as *const u8, words.len() * 4) };
            assert!(parse_tcp_table_owner_pid(bytes).is_err());
        }

        #[test]
        fn tcp_table_parser_accepts_valid_buffer_with_exact_layout() {
            // 1 header + 2 rows of 6 DWORDs = 13 DWORDs = 52 bytes
            let mut words = [0u32; 13];
            words[0] = 2; // 2 rows
            // Row 0
            words[1] = 5; // state ESTABLISHED
            words[2] = 0x0100007F; // 127.0.0.1
            words[3] = 0x0000FEBD; // port 48590 in network byte order
            words[4] = 0x0100007F; // 127.0.0.1
            words[5] = 0x00003412; // port 0x1234
            words[6] = 1234; // pid
            // Row 1
            words[7] = 2; // state LISTEN
            words[8] = 0;
            words[9] = 0x00005000; // port 80
            words[10] = 0;
            words[11] = 0;
            words[12] = 5678; // pid

            let bytes = unsafe { std::slice::from_raw_parts(words.as_ptr() as *const u8, words.len() * 4) };
            let (count, rows) = parse_tcp_table_owner_pid(bytes).unwrap();
            assert_eq!(count, 2);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].dw_state, 5);
            assert_eq!(rows[0].dw_local_addr, 0x0100007F);
            assert_eq!(rows[0].dw_local_port, 0x0000FEBD);
            assert_eq!(rows[0].dw_remote_addr, 0x0100007F);
            assert_eq!(rows[0].dw_remote_port, 0x00003412);
            assert_eq!(rows[0].dw_owning_pid, 1234);

            assert_eq!(rows[1].dw_state, 2);
            assert_eq!(rows[1].dw_owning_pid, 5678);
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
