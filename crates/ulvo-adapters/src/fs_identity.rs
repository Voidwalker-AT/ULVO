use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileSystemIdentity {
    pub volume_serial_number: u64,
    pub file_index: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileSizeInfo {
    pub logical_bytes: u64,
    pub allocated_bytes: Option<u64>,
    pub link_count: u32,
    pub is_sparse: bool,
    pub is_compressed: bool,
    pub is_reparse: bool,
}

#[cfg(windows)]
pub fn query_file_identity_and_size(path: &Path) -> Result<(FileSystemIdentity, FileSizeInfo), String> {
    use std::os::windows::ffi::OsStrExt;

    type HANDLE = *mut std::ffi::c_void;
    type DWORD = u32;
    type BOOL = i32;
    type LPCWSTR = *const u16;
    type LPVOID = *mut std::ffi::c_void;

    const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
    const FILE_READ_ATTRIBUTES: DWORD = 0x0080;
    const FILE_SHARE_READ: DWORD = 1;
    const FILE_SHARE_WRITE: DWORD = 2;
    const FILE_SHARE_DELETE: DWORD = 4;
    const OPEN_EXISTING: DWORD = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: DWORD = 0x02000000;
    const FILE_FLAG_OPEN_REPARSE_POINT: DWORD = 0x00200000;
    const FILE_ATTRIBUTE_SPARSE_FILE: DWORD = 0x00000200;
    const FILE_ATTRIBUTE_REPARSE_POINT: DWORD = 0x00000400;
    const FILE_ATTRIBUTE_COMPRESSED: DWORD = 0x00000800;
    const INVALID_FILE_SIZE: DWORD = 0xFFFFFFFF;

    #[repr(C)]
    #[allow(non_snake_case)]
    struct FILETIME {
        dwLowDateTime: DWORD,
        dwHighDateTime: DWORD,
    }

    #[repr(C)]
    #[allow(non_snake_case)]
    struct BY_HANDLE_FILE_INFORMATION {
        dwFileAttributes: DWORD,
        ftCreationTime: FILETIME,
        ftLastAccessTime: FILETIME,
        ftLastWriteTime: FILETIME,
        dwVolumeSerialNumber: DWORD,
        nFileSizeHigh: DWORD,
        nFileSizeLow: DWORD,
        nNumberOfLinks: DWORD,
        nFileIndexHigh: DWORD,
        nFileIndexLow: DWORD,
    }

    #[repr(C)]
    #[allow(non_snake_case)]
    struct FILE_STANDARD_INFO {
        AllocationSize: i64,
        EndOfFile: i64,
        NumberOfLinks: DWORD,
        DeletePending: u8,
        Directory: u8,
    }

    extern "system" {
        fn CreateFileW(
            lpFileName: LPCWSTR,
            dwDesiredAccess: DWORD,
            dwShareMode: DWORD,
            lpSecurityAttributes: LPVOID,
            dwCreationDisposition: DWORD,
            dwFlagsAndAttributes: DWORD,
            hTemplateFile: HANDLE,
        ) -> HANDLE;

        fn GetFileInformationByHandle(
            hFile: HANDLE,
            lpFileInformation: *mut BY_HANDLE_FILE_INFORMATION,
        ) -> BOOL;

        fn GetFileInformationByHandleEx(hFile: HANDLE, class: i32, buffer: LPVOID, size: DWORD) -> BOOL;

        fn GetCompressedFileSizeW(
            lpFileName: LPCWSTR,
            lpFileSizeHigh: *mut DWORD,
        ) -> DWORD;

        fn CloseHandle(hObject: HANDLE) -> BOOL;
        fn GetLastError() -> DWORD;
    }

    // Extended paths keep metadata queries valid beyond Win32 MAX_PATH.
    // Make the spelling absolute without following reparse points; the opened
    // handle must still describe a link itself, never its target.
    let absolute = std::path::absolute(path).map_err(|e| format!("cannot resolve metadata path: {e}"))?;
    let original: Vec<u16> = absolute.as_os_str().encode_wide().collect();
    let mut wide: Vec<u16> = if original.starts_with(&[92, 92, 63, 92]) {
        original
    } else if original.starts_with(&[92, 92]) {
        "\\\\?\\UNC\\".encode_utf16().chain(original[2..].iter().copied()).collect()
    } else {
        "\\\\?\\".encode_utf16().chain(original).collect()
    };
    wide.push(0);

    // Open handle with FILE_READ_ATTRIBUTES without locking the file for other processes
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };

    if handle == INVALID_HANDLE_VALUE {
        let err = unsafe { GetLastError() };
        return Err(format!("CreateFileW failed for '{}' with error code {}", path.display(), err));
    }

    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };

    if ok == 0 {
        let err = unsafe { GetLastError() };
        unsafe { CloseHandle(handle); }
        return Err(format!("GetFileInformationByHandle failed for '{}' with error code {}", path.display(), err));
    }

    let is_sparse = (info.dwFileAttributes & FILE_ATTRIBUTE_SPARSE_FILE) != 0;
    let is_compressed = (info.dwFileAttributes & FILE_ATTRIBUTE_COMPRESSED) != 0;
    let is_reparse = (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0;

    let logical_bytes = ((info.nFileSizeHigh as u64) << 32) | (info.nFileSizeLow as u64);
    let link_count = info.nNumberOfLinks;

    let identity = FileSystemIdentity {
        volume_serial_number: info.dwVolumeSerialNumber as u64,
        file_index: ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64),
    };

    // GetCompressedFileSize returns logical length for ordinary files. Query
    // FileStandardInfo for allocation units; compressed/sparse files require
    // their actual compressed storage instead of the logical allocation range.
    let allocated_bytes = if is_sparse || is_compressed {
        let mut high: DWORD = 0;
        let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
        if low == INVALID_FILE_SIZE && unsafe { GetLastError() } != 0 {
            None
        } else {
            Some(((high as u64) << 32) | low as u64)
        }
    } else {
        let mut standard: FILE_STANDARD_INFO = unsafe { std::mem::zeroed() };
        let ok = unsafe { GetFileInformationByHandleEx(handle, 1, &mut standard as *mut _ as LPVOID, std::mem::size_of::<FILE_STANDARD_INFO>() as DWORD) };
        if ok != 0 && standard.AllocationSize >= 0 { Some(standard.AllocationSize as u64) } else { None }
    };
    unsafe { CloseHandle(handle); }

    Ok((identity, FileSizeInfo {
        logical_bytes,
        allocated_bytes,
        link_count,
        is_sparse,
        is_compressed,
        is_reparse,
    }))
}

#[cfg(not(windows))]
pub fn query_file_identity_and_size(path: &Path) -> Result<(FileSystemIdentity, FileSizeInfo), String> {
    use std::os::unix::fs::MetadataExt;

    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    let identity = FileSystemIdentity {
        volume_serial_number: meta.dev(),
        file_index: meta.ino(),
    };
    let logical_bytes = meta.len();
    let allocated_bytes = Some(meta.blocks() * 512);
    let link_count = meta.nlink() as u32;
    let is_reparse = meta.file_type().is_symlink();

    Ok((identity, FileSizeInfo {
        logical_bytes,
        allocated_bytes,
        link_count,
        is_sparse: false,
        is_compressed: false,
        is_reparse,
    }))
}

#[cfg(windows)]
#[allow(non_snake_case, clashing_extern_declarations)]
pub fn delete_verified_file_exact(
    path: &Path,
    expected_vol: Option<u64>,
    expected_index: Option<u64>,
    expected_size: u64,
) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    type HANDLE = *mut std::ffi::c_void;
    type DWORD = u32;
    type BOOL = i32;
    type LPVOID = *mut std::ffi::c_void;

    const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
    const DELETE: DWORD = 0x00010000;
    const FILE_READ_ATTRIBUTES: DWORD = 0x0080;
    const FILE_SHARE_READ: DWORD = 1;
    const FILE_SHARE_WRITE: DWORD = 2;
    const FILE_SHARE_DELETE: DWORD = 4;
    const OPEN_EXISTING: DWORD = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: DWORD = 0x02000000;
    const FILE_FLAG_OPEN_REPARSE_POINT: DWORD = 0x00200000;
    const FILE_ATTRIBUTE_REPARSE_POINT: DWORD = 0x00000400;

    #[repr(C)]
    struct FILE_DISPOSITION_INFO {
        DeleteFile: BOOL,
    }

    #[repr(C)]
    struct BY_HANDLE_FILE_INFORMATION {
        dwFileAttributes: DWORD,
        ftCreationTime: [DWORD; 2],
        ftLastAccessTime: [DWORD; 2],
        ftLastWriteTime: [DWORD; 2],
        dwVolumeSerialNumber: DWORD,
        nFileSizeHigh: DWORD,
        nFileSizeLow: DWORD,
        nNumberOfLinks: DWORD,
        nFileIndexHigh: DWORD,
        nFileIndexLow: DWORD,
    }

    extern "system" {
        fn CreateFileW(
            lpFileName: *const u16,
            dwDesiredAccess: DWORD,
            dwShareMode: DWORD,
            lpSecurityAttributes: LPVOID,
            dwCreationDisposition: DWORD,
            dwFlagsAndAttributes: DWORD,
            hTemplateFile: HANDLE,
        ) -> HANDLE;
        fn GetFileInformationByHandle(hFile: HANDLE, lpInfo: *mut BY_HANDLE_FILE_INFORMATION) -> BOOL;
        fn SetFileInformationByHandle(hFile: HANDLE, class: i32, buffer: LPVOID, size: DWORD) -> BOOL;
        fn CloseHandle(hObject: HANDLE) -> BOOL;
        fn GetLastError() -> DWORD;
    }

    let absolute = std::path::absolute(path).map_err(|e| format!("cannot resolve path: {e}"))?;
    let original: Vec<u16> = absolute.as_os_str().encode_wide().collect();
    let mut wide: Vec<u16> = if original.starts_with(&[92, 92, 63, 92]) {
        original
    } else if original.starts_with(&[92, 92]) {
        "\\\\?\\UNC\\".encode_utf16().chain(original[2..].iter().copied()).collect()
    } else {
        "\\\\?\\".encode_utf16().chain(original).collect()
    };
    wide.push(0);

    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            DELETE | FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };

    if handle == INVALID_HANDLE_VALUE {
        let err = unsafe { GetLastError() };
        return Err(format!("CreateFileW failed for '{}' with code {}", path.display(), err));
    }

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    let _guard = HandleGuard(handle);

    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("GetFileInformationByHandle failed for '{}' with code {}", path.display(), err));
    }

    if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(format!("file '{}' is a reparse point/junction", path.display()));
    }

    if info.nNumberOfLinks != 1 {
        return Err(format!("file '{}' has link_count {} (active hardlink detected)", path.display(), info.nNumberOfLinks));
    }

    let file_index = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
    let size = ((info.nFileSizeHigh as u64) << 32) | (info.nFileSizeLow as u64);

    if let Some(exp_vol) = expected_vol {
        if info.dwVolumeSerialNumber as u64 != exp_vol {
            return Err(format!("volume serial mismatch for '{}'", path.display()));
        }
    }
    if let Some(exp_idx) = expected_index {
        if file_index != exp_idx {
            return Err(format!("file index mismatch for '{}' (possible inode swap)", path.display()));
        }
    }
    if size != expected_size {
        return Err(format!("file size changed for '{}'", path.display()));
    }

    let mut disp = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    let ok = unsafe {
        SetFileInformationByHandle(
            handle,
            4, // FileDispositionInfo
            &mut disp as *mut _ as LPVOID,
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as DWORD,
        )
    };

    if ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("SetFileInformationByHandle failed for '{}' with code {}", path.display(), err));
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn delete_verified_file_exact(
    path: &Path,
    _expected_vol: Option<u64>,
    expected_index: Option<u64>,
    expected_size: u64,
) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err(format!("file '{}' is a symlink", path.display()));
    }
    if meta.nlink() != 1 {
        return Err(format!("file '{}' has link_count {}", path.display(), meta.nlink()));
    }
    if let Some(exp_idx) = expected_index {
        if meta.ino() != exp_idx {
            return Err(format!("file inode mismatch for '{}'", path.display()));
        }
    }
    if meta.len() != expected_size {
        return Err(format!("file size changed for '{}'", path.display()));
    }
    std::fs::remove_file(path).map_err(|e| format!("remove_file failed: {e}"))
}

pub fn prune_empty_dirs_bottom_up(root: &Path) -> Result<(), String> {
    if !root.is_dir() {
        return Ok(());
    }
    let mut dirs_to_remove = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(current) = stack.pop() {
        dirs_to_remove.push(current.clone());
        if let Ok(entries) = std::fs::read_dir(&current) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                }
            }
        }
    }

    dirs_to_remove.reverse();
    for d in dirs_to_remove {
        std::fs::remove_dir(&d).map_err(|e| format!("cannot remove directory '{}': {e}", d.display()))?;
    }

    Ok(())
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let k: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, part) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes(part.try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    format!(
        "{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
        h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]
    )
}

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let k: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, part) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes(part.try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, val) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&val.to_be_bytes());
    }
    out
}

pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> String {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let key_hash = sha256_bytes(key);
        k_block[..32].copy_from_slice(&key_hash);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0u8; 64];
    let mut opad = [0u8; 64];
    for i in 0..64 {
        ipad[i] = k_block[i] ^ 0x36;
        opad[i] = k_block[i] ^ 0x5c;
    }

    let mut inner_data = Vec::with_capacity(64 + data.len());
    inner_data.extend_from_slice(&ipad);
    inner_data.extend_from_slice(data);
    let inner_hash = sha256_bytes(&inner_data);

    let mut outer_data = Vec::with_capacity(64 + 32);
    outer_data.extend_from_slice(&opad);
    outer_data.extend_from_slice(&inner_hash);
    sha256_hex(&outer_data)
}

/// Recursively hardlinks (or copies on cross-volume failure) an immutable tree from `src` to `dst`.
/// Returns (number of files linked, total bytes).
pub fn hardlink_or_copy_tree(src: &Path, dst: &Path) -> Result<(usize, u64), String> {
    if !src.is_dir() {
        return Err(format!("source '{}' is not a directory", src.display()));
    }
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;

    let mut total_files = 0;
    let mut total_bytes = 0;

    fn walk_dir(current_src: &Path, current_dst: &Path, files: &mut usize, bytes: &mut u64) -> Result<(), String> {
        let entries = std::fs::read_dir(current_src).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let path = entry.path();
            let dest_path = current_dst.join(entry.file_name());

            if path.is_dir() {
                std::fs::create_dir_all(&dest_path).map_err(|e| e.to_string())?;
                walk_dir(&path, &dest_path, files, bytes)?;
            } else if path.is_file() {
                let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
                let file_len = meta.len();

                // If dest exists, remove it first
                if dest_path.exists() {
                    let _ = std::fs::remove_file(&dest_path);
                }

                // Attempt hardlink first (fast, zero storage allocation on same volume)
                if std::fs::hard_link(&path, &dest_path).is_err() {
                    // Fallback to copy if hard link fails (e.g., cross-volume)
                    std::fs::copy(&path, &dest_path).map_err(|e| e.to_string())?;
                }

                *files += 1;
                *bytes += file_len;
            }
        }
        Ok(())
    }

    walk_dir(src, dst, &mut total_files, &mut total_bytes)?;
    Ok((total_files, total_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct SafeTestFixture {
        path: PathBuf,
    }

    impl SafeTestFixture {
        fn new(name: &str) -> Self {
            let pid = std::process::id();
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!("ulvo_test_fs_{name}_{pid}_{ts}"));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join(".ulvo_test_sentinel"), format!("pid={pid}\nts={ts}\n")).unwrap();
            Self { path }
        }
    }

    impl Drop for SafeTestFixture {
        fn drop(&mut self) {
            let sentinel = self.path.join(".ulvo_test_sentinel");
            if let Ok(content) = std::fs::read_to_string(&sentinel) {
                if content.contains(&format!("pid={}", std::process::id())) {
                    let _ = std::fs::remove_dir_all(&self.path);
                }
            }
        }
    }

    #[test]
    fn test_sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_hmac_sha256_rfc4231() {
        // RFC 4231 Test Case 1: Key = 20 bytes of 0x0b, Data = "Hi There"
        let key = [0x0bu8; 20];
        let data = b"Hi There";
        assert_eq!(
            hmac_sha256_hex(&key, data),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // RFC 4231 Test Case 2: Key = "Jefe", Data = "what do ya want for nothing?"
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn test_hardlinks_share_filesystem_identity() {
        let fixture = SafeTestFixture::new("hardlinks");
        let file1 = fixture.path.join("original.txt");
        let file2 = fixture.path.join("hardlinked.txt");

        std::fs::write(&file1, b"Hello hardlink identity testing").unwrap();
        // Create hardlink
        if std::fs::hard_link(&file1, &file2).is_ok() {
            let (id1, info1) = query_file_identity_and_size(&file1).unwrap();
            let (id2, info2) = query_file_identity_and_size(&file2).unwrap();

            assert_eq!(id1, id2, "Hardlinked files must share the exact same volume and file_index");
            assert_eq!(info1.link_count, 2);
            assert_eq!(info2.link_count, 2);
            assert_eq!(info1.logical_bytes, info2.logical_bytes);
            assert!(info1.allocated_bytes.is_some());
        }
    }

    #[test]
    fn test_independent_files_with_identical_content_have_different_identities() {
        let fixture = SafeTestFixture::new("independent");
        let file_a = fixture.path.join("file_a.txt");
        let file_b = fixture.path.join("file_b.txt");

        let content = b"Identical file content in two different files";
        std::fs::write(&file_a, content).unwrap();
        std::fs::write(&file_b, content).unwrap();

        let (id_a, info_a) = query_file_identity_and_size(&file_a).unwrap();
        let (id_b, info_b) = query_file_identity_and_size(&file_b).unwrap();

        assert_ne!(id_a, id_b, "Independent files must have distinct filesystem identities even with identical content");
        assert_eq!(info_a.link_count, 1);
        assert_eq!(info_b.link_count, 1);
        assert_eq!(info_a.logical_bytes, info_b.logical_bytes);
    }

    #[test]
    fn test_different_files_with_identical_names_and_sizes() {
        let fixture = SafeTestFixture::new("same_name");
        let dir1 = fixture.path.join("dir1");
        let dir2 = fixture.path.join("dir2");
        std::fs::create_dir_all(&dir1).unwrap();
        std::fs::create_dir_all(&dir2).unwrap();

        let file1 = dir1.join("package.json");
        let file2 = dir2.join("package.json");

        // Same size (10 bytes) but different content
        std::fs::write(&file1, b"1234567890").unwrap();
        std::fs::write(&file2, b"0987654321").unwrap();

        let (id1, info1) = query_file_identity_and_size(&file1).unwrap();
        let (id2, info2) = query_file_identity_and_size(&file2).unwrap();

        assert_ne!(id1, id2);
        assert_eq!(info1.logical_bytes, 10);
        assert_eq!(info2.logical_bytes, 10);
    }

    #[test]
    fn test_query_missing_file_fails() {
        let fixture = SafeTestFixture::new("missing");
        let missing = fixture.path.join("does_not_exist.bin");
        assert!(query_file_identity_and_size(&missing).is_err());
    }

    #[test]
    fn test_ntfs_identity_stability() {
        let fixture = SafeTestFixture::new("stability");
        let file = fixture.path.join("stable.txt");
        std::fs::write(&file, b"NTFS Identity Stability Verification").unwrap();

        let (id1, info1) = query_file_identity_and_size(&file).unwrap();
        let (id2, info2) = query_file_identity_and_size(&file).unwrap();

        assert_eq!(id1, id2, "Querying the same file must yield identical filesystem identity");
        assert_eq!(info1, info2, "Querying the same file must yield identical FileSizeInfo");
    }

    #[cfg(windows)]
    #[test]
    fn ordinary_file_allocation_is_not_its_logical_length() {
        let fixture = SafeTestFixture::new("allocation_rounding");
        let file = fixture.path.join("allocation.bin");
        std::fs::write(&file, vec![0x5a; 5001]).unwrap();
        let (_, info) = query_file_identity_and_size(&file).unwrap();
        assert_eq!(info.logical_bytes, 5001);
        if !info.is_sparse && !info.is_compressed {
            let allocation = info.allocated_bytes.expect("physical allocation must be available");
            assert_ne!(allocation, info.logical_bytes, "ordinary NTFS files occupy whole allocation units");
            assert_eq!(allocation % 512, 0);
        }
    }

    #[test]
    fn test_fixture_cleanup_ownership_safety() {
        let path = {
            let fixture = SafeTestFixture::new("ownership_guard");
            let p = fixture.path.clone();
            assert!(p.join(".ulvo_test_sentinel").is_file());
            // Intentionally remove sentinel to simulate an unowned or external directory
            std::fs::remove_file(p.join(".ulvo_test_sentinel")).unwrap();
            p
            // fixture dropped here
        };

        // Because sentinel was removed, SafeTestFixture::drop must refuse to delete the directory
        assert!(path.is_dir(), "Unowned directory without sentinel must NOT be deleted by fixture cleanup");
        let _ = std::fs::remove_dir_all(&path);
    }
}

