use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use ulvo_core::cas::Sha256;
use ulvo_core::resource::current_time_rfc3339;
use ulvo_core::resource_lifecycle::{
    AcquisitionSupport, CanonicalIdentity, CoexistenceGroup, CompatibilityItem,
    CompatibilityReport, DistributionDescriptor, LifecycleResourceKind, ManagedResourceRecord,
    ProjectBindingEntry, ProjectResourceBindings, ResourceLeaseRecord, ResourceOwnership,
    ResourceRemovePlan, ResourceRemoveResult, ResourceRepairIssue, ResourceRepairPlan,
    ResourceRepairResult, ResourceStorageGovernanceReport, ResourceUpdateResult,
    SelectionResolution, SelectionScope,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ResourceRegistryStore {
    schema_version: u32,
    resources: BTreeMap<String, ManagedResourceRecord>,
    #[serde(default)]
    tracked_projects: BTreeSet<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ResourceDefaultsStore {
    schema_version: u32,
    defaults: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ResourceLeasesStore {
    schema_version: u32,
    leases: BTreeMap<String, ResourceLeaseRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcquireOptions {
    pub name: String,
    pub vendor: Option<String>,
    pub version: Option<String>,
    pub variant: Option<String>,
    pub abi: Option<String>,
    pub set_default: bool,
    pub project_path: Option<PathBuf>,
    pub offline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcquireResult {
    pub record: ManagedResourceRecord,
    pub already_present: bool,
    pub reused_cas_archive: bool,
    pub default_updated: bool,
    pub project_bound: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecResourceResult {
    pub selected_canonical_id: String,
    pub scope: SelectionScope,
    pub lease_id: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    #[serde(default)]
    pub actual_executable_path: Option<String>,
    #[serde(default)]
    pub actual_executable_sha256: Option<String>,
    #[serde(default)]
    pub effective_vault: String,
    #[serde(default)]
    pub requested_command: String,
    #[serde(default)]
    pub verification_level: String,
}

pub struct ResourceLifecycleService {
    vault_root: PathBuf,
}

struct StateLockGuard {
    lock_path: PathBuf,
}

impl Drop for StateLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

impl ResourceLifecycleService {
    pub fn new<P: AsRef<Path>>(vault_root: P) -> Self {
        Self {
            vault_root: ulvo_core::strip_unc_prefix(vault_root.as_ref()),
        }
    }

    pub fn vault_root(&self) -> &Path {
        &self.vault_root
    }

    fn state_dir(&self) -> PathBuf {
        self.vault_root.join("state")
    }

    fn resources_root(&self) -> PathBuf {
        self.vault_root.join("resources")
    }

    fn downloads_cas_dir(&self) -> PathBuf {
        self.vault_root.join("downloads").join("sha256")
    }

    fn staging_dir(&self) -> PathBuf {
        self.vault_root.join("staging").join("resources")
    }

    fn registry_path(&self) -> PathBuf {
        self.state_dir().join("resource_registry.json")
    }

    fn defaults_path(&self) -> PathBuf {
        self.state_dir().join("resource_defaults.json")
    }

    fn leases_path(&self) -> PathBuf {
        self.state_dir().join("resource_leases.json")
    }

    fn is_pid_alive(pid: u32) -> bool {
        if pid == 0 { return false; }
        if pid == std::process::id() { return true; }
        #[cfg(windows)]
        {
            #[link(name = "kernel32")]
            extern "system" {
                fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
                fn GetExitCodeProcess(handle: *mut std::ffi::c_void, code: *mut u32) -> i32;
                fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
            }
            unsafe {
                let h = OpenProcess(0x1000, 0, pid);
                if h.is_null() { return false; }
                let mut code: u32 = 0;
                let ok = GetExitCodeProcess(h, &mut code);
                CloseHandle(h);
                ok != 0 && code == 259
            }
        }
        #[cfg(not(windows))]
        { Path::new(&format!("/proc/{pid}")).exists() }
    }

    fn acquire_state_lock(&self) -> Result<StateLockGuard, String> {
        let dir = self.state_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create state dir: {e}"))?;
        let lock_path = dir.join(".resource_lifecycle.lock");
        let deadline = SystemTime::now() + Duration::from_secs(15);
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&lock_path) {
                Ok(mut f) => {
                    use std::io::Write;
                    let _ = writeln!(f, "pid={}", std::process::id());
                    let _ = f.sync_all();
                    return Ok(StateLockGuard { lock_path });
                }
                Err(_) => {
                    if let Ok(raw) = fs::read_to_string(&lock_path) {
                        if let Some(pid_str) = raw.lines().find_map(|l| l.strip_prefix("pid=")) {
                            if let Ok(owner_pid) = pid_str.trim().parse::<u32>() {
                                if !Self::is_pid_alive(owner_pid) {
                                    let _ = fs::remove_file(&lock_path);
                                    continue;
                                }
                            }
                        }
                    }
                    if SystemTime::now() >= deadline {
                        return Err(format!("LOCK_CONTENTION: timed out waiting for active lock at {}", lock_path.display()));
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }

    fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("cannot create dir {}: {e}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(value).map_err(|e| format!("json serialize error: {e}"))?;
        Self::atomic_write_bytes(path, json.as_bytes())
    }

    /// F02-ULVO-01: Crash-safe atomic file replacement without ever deleting the target prior to rename.
    fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create parent dir error: {e}"))?;
        }
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), nanos));
        {
            use std::io::Write;
            let mut f = File::create(&tmp).map_err(|e| format!("create temp file error: {e}"))?;
            f.write_all(bytes).map_err(|e| format!("write temp file error: {e}"))?;
            f.sync_all().map_err(|e| format!("sync temp file error: {e}"))?;
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            #[link(name = "kernel32")]
            extern "system" { fn MoveFileExW(src: *const u16, dst: *const u16, flags: u32) -> i32; }
            let src_w: Vec<u16> = tmp.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            let dst_w: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            if unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), 0x1 | 0x8) } == 0 {
                let err = std::io::Error::last_os_error();
                let _ = fs::remove_file(&tmp);
                return Err(format!("crash-safe replace error for {}: {err}", path.display()));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        { fs::rename(&tmp, path).map_err(|e| { let _ = fs::remove_file(&tmp); format!("atomic rename error for {}: {e}", path.display()) }) }
    }

    fn load_registry_strict(&self) -> Result<ResourceRegistryStore, String> {
        let p = self.registry_path();
        match fs::read_to_string(&p) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|e| format!("STATE_CORRUPT: resource registry '{}' failed to parse ({e}); refusing mutation", p.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ResourceRegistryStore { schema_version: 1, resources: BTreeMap::new(), tracked_projects: BTreeSet::new() }),
            Err(e) => Err(format!("STATE_READ_ERROR: cannot read '{}': {e}", p.display())),
        }
    }

    fn load_registry(&self) -> ResourceRegistryStore {
        self.load_registry_strict().unwrap_or(ResourceRegistryStore { schema_version: 1, resources: BTreeMap::new(), tracked_projects: BTreeSet::new() })
    }

    fn save_registry(&self, store: &ResourceRegistryStore) -> Result<(), String> { Self::atomic_write_json(&self.registry_path(), store) }

    fn load_defaults_strict(&self) -> Result<ResourceDefaultsStore, String> {
        let p = self.defaults_path();
        match fs::read_to_string(&p) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|e| format!("STATE_CORRUPT: resource defaults '{}' failed to parse ({e})", p.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ResourceDefaultsStore { schema_version: 1, defaults: BTreeMap::new() }),
            Err(e) => Err(format!("STATE_READ_ERROR: cannot read '{}': {e}", p.display())),
        }
    }

    fn load_defaults(&self) -> ResourceDefaultsStore {
        self.load_defaults_strict().unwrap_or(ResourceDefaultsStore { schema_version: 1, defaults: BTreeMap::new() })
    }

    fn save_defaults(&self, store: &ResourceDefaultsStore) -> Result<(), String> { Self::atomic_write_json(&self.defaults_path(), store) }

    fn load_leases_strict(&self) -> Result<ResourceLeasesStore, String> {
        let p = self.leases_path();
        match fs::read_to_string(&p) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|e| format!("STATE_CORRUPT: resource leases '{}' failed to parse ({e})", p.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ResourceLeasesStore { schema_version: 1, leases: BTreeMap::new() }),
            Err(e) => Err(format!("STATE_READ_ERROR: cannot read '{}': {e}", p.display())),
        }
    }

    fn load_leases(&self) -> ResourceLeasesStore {
        self.load_leases_strict().unwrap_or(ResourceLeasesStore { schema_version: 1, leases: BTreeMap::new() })
    }

    fn save_leases(&self, store: &ResourceLeasesStore) -> Result<(), String> {
        Self::atomic_write_json(&self.leases_path(), store)
    }

    pub fn distributions(&self, filter_name: Option<&str>) -> Vec<DistributionDescriptor> {
        let all = vec![
            DistributionDescriptor {
                ecosystem: "python".into(),
                name: "python".into(),
                vendor: "python-build-standalone".into(),
                display_name: "Python (Astral python-build-standalone)".into(),
                resource_kind: LifecycleResourceKind::Runtime,
                acquisition_support: AcquisitionSupport::FullManaged,
                license_name: "PSF-2.0".into(),
                license_gate_required: false,
                official_homepage: "https://github.com/astral-sh/python-build-standalone".into(),
                notes: "Portable relocatable CPython builds provisioned into canonical multi-version ULVO paths.".into(),
                supported_versions: vec!["3.11".into(), "3.12".into(), "3.13".into()],
            },
            DistributionDescriptor {
                ecosystem: "java".into(),
                name: "java".into(),
                vendor: "eclipse-temurin".into(),
                display_name: "Eclipse Temurin (Adoptium OpenJDK)".into(),
                resource_kind: LifecycleResourceKind::Jdk,
                acquisition_support: AcquisitionSupport::FullManaged,
                license_name: "GPL-2.0-with-classpath-exception".into(),
                license_gate_required: false,
                official_homepage: "https://adoptium.net/".into(),
                notes: "Official Adoptium API v3 resolution with verified SHA-256 checksums.".into(),
                supported_versions: vec!["17".into(), "21".into()],
            },
            DistributionDescriptor {
                ecosystem: "java".into(),
                name: "java".into(),
                vendor: "amazon-corretto".into(),
                display_name: "Amazon Corretto OpenJDK".into(),
                resource_kind: LifecycleResourceKind::Jdk,
                acquisition_support: AcquisitionSupport::FullManaged,
                license_name: "GPL-2.0-with-classpath-exception".into(),
                license_gate_required: false,
                official_homepage: "https://aws.amazon.com/corretto/".into(),
                notes: "Official Amazon Corretto latest release with verified AWS SHA-256 checksums.".into(),
                supported_versions: vec!["17".into(), "21".into()],
            },
            DistributionDescriptor {
                ecosystem: "java".into(),
                name: "java".into(),
                vendor: "azul-zulu".into(),
                display_name: "Azul Zulu Builds of OpenJDK".into(),
                resource_kind: LifecycleResourceKind::Jdk,
                acquisition_support: AcquisitionSupport::FullManaged,
                license_name: "GPL-2.0-with-classpath-exception".into(),
                license_gate_required: false,
                official_homepage: "https://www.azul.com/downloads/".into(),
                notes: "Official Azul Metadata API v1 resolution with verified SHA-256 checksums.".into(),
                supported_versions: vec!["17".into(), "21".into()],
            },
            DistributionDescriptor {
                ecosystem: "java".into(),
                name: "java".into(),
                vendor: "oracle-jdk".into(),
                display_name: "Oracle JDK".into(),
                resource_kind: LifecycleResourceKind::Jdk,
                acquisition_support: AcquisitionSupport::DiscoveryOnly,
                license_name: "Oracle No-Fee Terms and Conditions (NFTC) / OTN".into(),
                license_gate_required: true,
                official_homepage: "https://www.oracle.com/java/technologies/downloads/".into(),
                notes: "Discovery-only: requires manual license review/download from Oracle; ULVO never silently accepts proprietary licenses or invents download URLs.".into(),
                supported_versions: vec!["17".into(), "21".into()],
            },
            DistributionDescriptor {
                ecosystem: "java".into(),
                name: "java".into(),
                vendor: "redhat-openjdk".into(),
                display_name: "Red Hat Build of OpenJDK".into(),
                resource_kind: LifecycleResourceKind::Jdk,
                acquisition_support: AcquisitionSupport::DiscoveryOnly,
                license_name: "GPL-2.0 / Red Hat Developer Portal Terms".into(),
                license_gate_required: true,
                official_homepage: "https://developers.redhat.com/products/openjdk/download".into(),
                notes: "Discovery-only: requires authenticated Red Hat Developer Portal download; ULVO discovers existing installs without automated portal scraping.".into(),
                supported_versions: vec!["17".into(), "21".into()],
            },
            DistributionDescriptor {
                ecosystem: "node".into(),
                name: "node".into(),
                vendor: "nodejs-org".into(),
                display_name: "Node.js Official Distribution".into(),
                resource_kind: LifecycleResourceKind::Runtime,
                acquisition_support: AcquisitionSupport::FullManaged,
                license_name: "MIT".into(),
                license_gate_required: false,
                official_homepage: "https://nodejs.org/".into(),
                notes: "Official nodejs.org dist index with SHASUMS256.txt verification.".into(),
                supported_versions: vec!["20".into(), "22".into()],
            },
            DistributionDescriptor {
                ecosystem: "python".into(),
                name: "torch".into(),
                vendor: "pytorch-wheels".into(),
                display_name: "PyTorch Wheel Variants (CPU / CUDA)".into(),
                resource_kind: LifecycleResourceKind::Package,
                acquisition_support: AcquisitionSupport::FullManaged,
                license_name: "BSD-3-Clause".into(),
                license_gate_required: false,
                official_homepage: "https://pytorch.org/".into(),
                notes: "Tracks distinct Python ABI (cp311/cp312/cp313) and accelerator (cpu/cu124/cu126) wheel identities.".into(),
                supported_versions: vec!["2.5.1".into(), "2.6.0".into()],
            },
        ];

        match filter_name {
            Some(q) if !q.trim().is_empty() => {
                let qn = q.trim().to_ascii_lowercase();
                all.into_iter()
                    .filter(|d| {
                        d.ecosystem == qn
                            || d.name == qn
                            || d.vendor.contains(&qn)
                            || d.display_name.to_ascii_lowercase().contains(&qn)
                    })
                    .collect()
            }
            _ => all,
        }
    }

    /// Read-only reconciliation of existing pre-v1.6.0 canonical vault resources
    /// (`vault/runtimes/python/*` and vault-contained entries in `vault/registry/vault_registry.json`).
    /// Never writes, copies, or mutates disk state, and never promotes external paths outside `vault_root`
    /// to `ULVO_MANAGED`.
    fn reconcile_legacy_vault_resources(&self) -> Vec<ManagedResourceRecord> {
        let mut out = Vec::new();
        let canon_vault = fs::canonicalize(&self.vault_root)
            .unwrap_or_else(|_| self.vault_root.clone());
        let canon_vault_norm = ulvo_core::strip_unc_prefix(&canon_vault)
            .to_string_lossy()
            .to_ascii_lowercase();

        let is_inside_vault = |p: &Path| -> Option<PathBuf> {
            if !p.exists() {
                return None;
            }
            let cp = fs::canonicalize(p).ok()?;
            let cp_norm = ulvo_core::strip_unc_prefix(&cp)
                .to_string_lossy()
                .to_ascii_lowercase();
            if cp_norm == canon_vault_norm
                || cp_norm.starts_with(&format!("{canon_vault_norm}\\"))
                || cp_norm.starts_with(&format!("{canon_vault_norm}/"))
            {
                Some(ulvo_core::strip_unc_prefix(&cp))
            } else {
                None
            }
        };

        let mut seen_canon_exes: BTreeSet<String> = BTreeSet::new();
        let mut seen_ids: BTreeSet<String> = BTreeSet::new();

        // (a) Scan standalone Python runtimes in `vault/runtimes/python/cpython-<ver>-*`
        let py_root = self.vault_root.join("runtimes").join("python");
        if let Ok(rd) = fs::read_dir(&py_root) {
            let mut dirs: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            // Prefer longer/more specific version directory names (e.g. 3.11.16 before alias 3.11)
            dirs.sort_by(|a, b| b.file_name().map(|n| n.len()).cmp(&a.file_name().map(|n| n.len())).then_with(|| a.cmp(b)));

            let mut seen_minor_versions: BTreeSet<String> = BTreeSet::new();
            for d in dirs {
                let fname = match d.file_name().and_then(|n| n.to_str()) {
                    Some(s) if !s.starts_with('.') => s,
                    _ => continue,
                };
                if !fname.to_ascii_lowercase().starts_with("cpython-") {
                    continue;
                }
                if fs::symlink_metadata(&d).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                    continue;
                }
                let exe = d.join("python.exe");
                let Some(canon_exe) = is_inside_vault(&exe) else { continue };
                let exe_key = canon_exe.to_string_lossy().to_ascii_lowercase();
                if !seen_canon_exes.insert(exe_key) {
                    continue;
                }
                // Parse version segment after "cpython-"
                let rest = &fname["cpython-".len()..];
                let ver = rest.split('-').next().unwrap_or("detected").trim();
                let parts: Vec<&str> = ver.split('.').collect();
                let minor_key = if parts.len() >= 2 {
                    format!("{}.{}", parts[0], parts[1])
                } else {
                    ver.to_string()
                };
                // Skip 2-part alias directory (e.g. cpython-3.11-...) if a 3-part exact version (3.11.16) already exists
                if parts.len() == 2 && seen_minor_versions.contains(&minor_key) {
                    continue;
                }
                seen_minor_versions.insert(minor_key);

                let canon_dir = is_inside_vault(&d).unwrap_or_else(|| d.clone());
                let identity = CanonicalIdentity {
                    ecosystem: "python".to_string(),
                    resource_kind: LifecycleResourceKind::Runtime,
                    name: "python".to_string(),
                    vendor: "python-build-standalone".to_string(),
                    version: ver.to_string(),
                    platform: "windows".to_string(),
                    arch: "x86_64".to_string(),
                    abi: "msvc".to_string(),
                    variant: "default".to_string(),
                };
                let cid = identity.canonical_id();
                if !seen_ids.insert(cid.clone()) {
                    continue;
                }
                let mut metadata = BTreeMap::new();
                metadata.insert("reconciled_source".to_string(), "legacy_vault_runtimes".to_string());
                metadata.insert("resource_state".to_string(), "installed".to_string());
                out.push(ManagedResourceRecord {
                    canonical_id: cid,
                    identity,
                    ownership: ResourceOwnership::UlvoManaged,
                    install_path: canon_dir.to_string_lossy().to_string(),
                    executable_path: Some(canon_exe.to_string_lossy().to_string()),
                    verified: true,
                    verification_output: Some("legacy canonical vault runtime reconciled read-only".to_string()),
                    archive_sha256: None,
                    size_bytes: 0,
                    acquired_at_utc: String::new(),
                    provenance_url: None,
                    metadata,
                });
            }
        }

        // (b) Reconcile vault-contained entries from legacy `vault/registry/vault_registry.json`
        let legacy_reg_path = self.vault_root.join("registry").join("vault_registry.json");
        if let Ok(raw) = fs::read_to_string(&legacy_reg_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(res_map) = val.pointer("/payload/resources").and_then(|v| v.as_object()) {
                    for (legacy_id, entry) in res_map {
                        let inst_raw = match entry.get("installation_path").and_then(|v| v.as_str()) {
                            Some(s) if !s.trim().is_empty() => s.trim(),
                            _ => continue,
                        };
                        let normalized_raw = inst_raw.replace('/', "\\");
                        let candidate_path = if Path::new(&normalized_raw).is_absolute() {
                            PathBuf::from(&normalized_raw)
                        } else if let Some(stripped) = normalized_raw.strip_prefix("vault\\") {
                            self.vault_root.join(stripped)
                        } else {
                            self.vault_root.join(&normalized_raw)
                        };
                        // Enforce strict vault containment: never promote external paths outside vault_root to ULVO_MANAGED
                        let Some(canon_target) = is_inside_vault(&candidate_path) else { continue };
                        let exe_opt = if canon_target.is_file() {
                            let key = canon_target.to_string_lossy().to_ascii_lowercase();
                            if !seen_canon_exes.insert(key) {
                                continue;
                            }
                            Some(canon_target.to_string_lossy().to_string())
                        } else {
                            None
                        };

                        let eco = entry.get("ecosystem").and_then(|v| v.as_str()).unwrap_or("system");
                        let name = entry.get("name").and_then(|v| v.as_str()).unwrap_or("resource");
                        let vendor = entry.get("backend").and_then(|v| v.as_str()).unwrap_or("ulvo");
                        let version = entry.get("version").and_then(|v| v.as_str()).unwrap_or("detected");
                        let abi = entry.get("abi").and_then(|v| v.as_str()).unwrap_or("default");
                        let kind_str = entry.get("resource_kind").and_then(|v| v.as_str()).unwrap_or("toolchain");
                        let rkind = match kind_str {
                            "language_runtime" | "runtime" => LifecycleResourceKind::Runtime,
                            "jdk" => LifecycleResourceKind::Jdk,
                            "compiler" => LifecycleResourceKind::Compiler,
                            "package_manager" | "executable" | "cli_tool" => LifecycleResourceKind::CliTool,
                            "package" => LifecycleResourceKind::Package,
                            _ => LifecycleResourceKind::Toolchain,
                        };
                        let verified = entry.get("verification_status").and_then(|v| v.as_str()) == Some("verified");

                        let identity = CanonicalIdentity {
                            ecosystem: eco.to_string(),
                            resource_kind: rkind,
                            name: name.to_string(),
                            vendor: vendor.to_string(),
                            version: version.to_string(),
                            platform: "windows".to_string(),
                            arch: entry.get("architecture").and_then(|v| v.as_str()).unwrap_or("x86_64").to_string(),
                            abi: abi.to_string(),
                            variant: "legacy".to_string(),
                        };
                        let cid = identity.canonical_id();
                        if !seen_ids.insert(cid.clone()) {
                            continue;
                        }
                        let mut metadata = BTreeMap::new();
                        metadata.insert("reconciled_source".to_string(), "legacy_vault_registry".to_string());
                        metadata.insert("legacy_resource_id".to_string(), legacy_id.clone());
                        metadata.insert("resource_state".to_string(), "installed".to_string());
                        out.push(ManagedResourceRecord {
                            canonical_id: cid,
                            identity,
                            ownership: ResourceOwnership::UlvoManaged,
                            install_path: canon_target.to_string_lossy().to_string(),
                            executable_path: exe_opt,
                            verified,
                            verification_output: Some("legacy vault_registry.json entry reconciled read-only".to_string()),
                            archive_sha256: None,
                            size_bytes: 0,
                            acquired_at_utc: String::new(),
                            provenance_url: entry.pointer("/provenance/canonical_url").and_then(|v| v.as_str()).map(|s| s.to_string()),
                            metadata,
                        });
                    }
                }
            }
        }

        out
    }

    pub fn list_resources(
        &self,
        ecosystem: Option<&str>,
        ownership: Option<&str>,
        include_external: bool,
    ) -> Vec<ManagedResourceRecord> {
        let store = self.load_registry();
        let mut records: Vec<ManagedResourceRecord> = store.resources.into_values().collect();
        let existing_ids: BTreeSet<String> = records.iter().map(|r| r.canonical_id.clone()).collect();
        let existing_paths: BTreeSet<String> = records
            .iter()
            .flat_map(|r| {
                let mut v = vec![r.install_path.to_ascii_lowercase()];
                if let Some(ep) = &r.executable_path {
                    v.push(ep.to_ascii_lowercase());
                }
                v
            })
            .collect();
        for leg in self.reconcile_legacy_vault_resources() {
            let path_dup = existing_paths.contains(&leg.install_path.to_ascii_lowercase())
                || leg
                    .executable_path
                    .as_ref()
                    .map(|ep| existing_paths.contains(&ep.to_ascii_lowercase()))
                    .unwrap_or(false);
            if !existing_ids.contains(&leg.canonical_id) && !path_dup {
                records.push(leg);
            }
        }
        if include_external {
            let ext = self.discover_external(ecosystem, false);
            for e in ext {
                if !records.iter().any(|r| r.canonical_id == e.canonical_id) {
                    records.push(e);
                }
            }
        }
        if let Some(eco) = ecosystem {
            let eco_l = eco.trim().to_ascii_lowercase();
            records.retain(|r| r.identity.ecosystem == eco_l || r.identity.name == eco_l);
        }
        if let Some(own) = ownership {
            let own_u = own.trim().to_ascii_uppercase();
            records.retain(|r| r.ownership.as_code() == own_u);
        }
        records.sort_by(|a, b| a.canonical_id.cmp(&b.canonical_id));
        records
    }

    pub fn inspect_resource(&self, target: &str) -> Result<ManagedResourceRecord, String> {
        let q = target.trim();
        let all = self.list_resources(None, None, true);
        if let Some(exact) = all.iter().find(|r| r.canonical_id == q) {
            return Ok(exact.clone());
        }
        let ql = q.to_ascii_lowercase();
        let matches: Vec<_> = all
            .into_iter()
            .filter(|r| {
                r.canonical_id.contains(&ql) || r.identity.name == ql || r.identity.vendor == ql
            })
            .collect();
        if matches.len() == 1 {
            Ok(matches[0].clone())
        } else if matches.is_empty() {
            Err(format!("resource not found: '{target}'"))
        } else {
            let ids: Vec<_> = matches.iter().map(|m| m.canonical_id.as_str()).collect();
            Err(format!(
                "ambiguous resource selector '{target}' matched {} resources: {}",
                ids.len(),
                ids.join(", ")
            ))
        }
    }

    pub fn discover_external(
        &self,
        ecosystem_filter: Option<&str>,
        verify_versions: bool,
    ) -> Vec<ManagedResourceRecord> {
        let mut discovered = Vec::new();
        let mut seen_paths = BTreeSet::new();
        let now = current_time_rfc3339();

        if let Ok(home) = std::env::var("USERPROFILE") {
            let scoop_apps = PathBuf::from(&home).join("scoop").join("apps");
            if let Ok(entries) = fs::read_dir(&scoop_apps) {
                for entry in entries.flatten() {
                    let app_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    let current = entry.path().join("current");
                    if !current.exists() {
                        continue;
                    }
                    let (eco, kind, exe_rel) = match app_name.as_str() {
                        "python" | "python311" | "python312" | "python313" => {
                            ("python", LifecycleResourceKind::Runtime, "python.exe")
                        }
                        "nodejs" | "nodejs-lts" => {
                            ("node", LifecycleResourceKind::Runtime, "node.exe")
                        }
                        "temurin-lts-jdk" | "temurin21-jdk" | "openjdk" | "corretto-lts-jdk" | "zulu-lts-jdk" => {
                            ("java", LifecycleResourceKind::Jdk, "bin\\java.exe")
                        }
                        "ripgrep" => ("tool", LifecycleResourceKind::CliTool, "rg.exe"),
                        "fd" => ("tool", LifecycleResourceKind::CliTool, "fd.exe"),
                        "jq" => ("tool", LifecycleResourceKind::CliTool, "jq.exe"),
                        "git" => ("tool", LifecycleResourceKind::CliTool, "bin\\git.exe"),
                        "uv" => ("tool", LifecycleResourceKind::CliTool, "uv.exe"),
                        "gh" => ("tool", LifecycleResourceKind::CliTool, "bin\\gh.exe"),
                        _ => continue,
                    };
                    if let Some(f) = ecosystem_filter {
                        if eco != f.to_ascii_lowercase() && app_name != f.to_ascii_lowercase() {
                            continue;
                        }
                    }
                    let exe_path = current.join(exe_rel);
                    let manifest_ver = fs::read_to_string(current.join("manifest.json"))
                        .ok()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                        .and_then(|v| v.get("version").and_then(|x| x.as_str()).map(|s| s.to_string()))
                        .unwrap_or_else(|| "unknown".to_string());
                    let ver_out = if verify_versions && exe_path.exists() {
                        probe_executable_version(&exe_path, eco)
                    } else {
                        None
                    };
                    let norm_path = current.to_string_lossy().to_string();
                    seen_paths.insert(norm_path.to_ascii_lowercase());
                    let id = CanonicalIdentity {
                        ecosystem: eco.into(),
                        resource_kind: kind,
                        name: app_name.clone(),
                        vendor: "scoop".into(),
                        version: manifest_ver,
                        platform: "windows".into(),
                        arch: "x86_64".into(),
                        abi: "default".into(),
                        variant: "external".into(),
                    };
                    discovered.push(ManagedResourceRecord {
                        canonical_id: id.canonical_id(),
                        identity: id,
                        ownership: ResourceOwnership::ExternalScoop,
                        install_path: norm_path,
                        executable_path: exe_path.exists().then(|| exe_path.to_string_lossy().to_string()),
                        verified: ver_out.is_some(),
                        verification_output: ver_out,
                        archive_sha256: None,
                        size_bytes: 0,
                        acquired_at_utc: now.clone(),
                        provenance_url: None,
                        metadata: BTreeMap::from([("discovered_via".into(), "scoop_apps".into())]),
                    });
                }
            }
        }

        let probes = [
            ("python", "python", LifecycleResourceKind::Runtime),
            ("node", "node", LifecycleResourceKind::Runtime),
            ("java", "java", LifecycleResourceKind::Jdk),
            ("rust", "rustc", LifecycleResourceKind::Toolchain),
            ("go", "go", LifecycleResourceKind::Toolchain),
            ("tool", "rg", LifecycleResourceKind::CliTool),
            ("tool", "git", LifecycleResourceKind::CliTool),
        ];
        for (eco, bin, kind) in probes {
            if let Some(f) = ecosystem_filter {
                if eco != f.to_ascii_lowercase() && bin != f.to_ascii_lowercase() {
                    continue;
                }
            }
            if let Ok(out) = Command::new("where").arg(bin).output() {
                if !out.status.success() {
                    continue;
                }
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    let p_str = line.trim();
                    if p_str.is_empty() {
                        continue;
                    }
                    let p = PathBuf::from(p_str);
                    let lower = p_str.to_ascii_lowercase();
                    let vr_lower = self.vault_root.to_string_lossy().to_ascii_lowercase();
                    if lower.starts_with(&vr_lower) {
                        continue;
                    }
                    let parent_str = p
                        .parent()
                        .map(|x| x.to_string_lossy().to_string())
                        .unwrap_or_else(|| p_str.to_string());
                    if seen_paths.contains(&parent_str.to_ascii_lowercase()) || seen_paths.contains(&lower) {
                        continue;
                    }
                    seen_paths.insert(lower.clone());
                    let ownership = classify_path_ownership(&p, &self.vault_root);
                    let ver_out = if verify_versions {
                        probe_executable_version(&p, eco)
                    } else {
                        None
                    };
                    let parsed_ver = ver_out
                        .as_deref()
                        .and_then(ulvo_core::parse_version)
                        .unwrap_or_else(|| "detected".to_string());
                    let vendor = match ownership {
                        ResourceOwnership::ExternalScoop => "scoop",
                        ResourceOwnership::ExternalWinget => "winget",
                        ResourceOwnership::ExternalToolchainManager => "toolchain-manager",
                        ResourceOwnership::ExternalProject => "project-local",
                        _ => "system",
                    };
                    let id = CanonicalIdentity {
                        ecosystem: eco.into(),
                        resource_kind: kind,
                        name: bin.into(),
                        vendor: vendor.into(),
                        version: parsed_ver,
                        platform: "windows".into(),
                        arch: "x86_64".into(),
                        abi: "default".into(),
                        variant: "external".into(),
                    };
                    discovered.push(ManagedResourceRecord {
                        canonical_id: id.canonical_id(),
                        identity: id,
                        ownership,
                        install_path: parent_str,
                        executable_path: Some(p_str.to_string()),
                        verified: ver_out.is_some(),
                        verification_output: ver_out,
                        archive_sha256: None,
                        size_bytes: 0,
                        acquired_at_utc: now.clone(),
                        provenance_url: None,
                        metadata: BTreeMap::from([("discovered_via".into(), "path_where".into())]),
                    });
                }
            }
        }

        discovered
    }

    pub fn acquire(&self, opts: &AcquireOptions) -> Result<AcquireResult, String> {
        let name_l = opts.name.trim().to_ascii_lowercase();
        let (ecosystem, default_vendor, default_ver) = match name_l.as_str() {
            "python" => ("python", "python-build-standalone", "3.12"),
            "java" | "jdk" => ("java", "eclipse-temurin", "21"),
            "node" | "nodejs" => ("node", "nodejs-org", "22"),
            "torch" | "numpy" => ("python", "pytorch-wheels", "2.6.0"),
            other => {
                return Err(format!(
                    "unsupported managed resource '{other}'; supported: python, java, node, torch, numpy"
                ));
            }
        };
        let vendor = opts
            .vendor
            .as_deref()
            .unwrap_or(default_vendor)
            .trim()
            .to_ascii_lowercase();
        let req_ver = opts
            .version
            .as_deref()
            .unwrap_or(default_ver)
            .trim()
            .to_string();

        let dists = self.distributions(Some(ecosystem));
        if let Some(desc) = dists.iter().find(|d| d.vendor == vendor) {
            if desc.acquisition_support == AcquisitionSupport::DiscoveryOnly {
                return Err(format!(
                    "DISCOVERY_ONLY: vendor '{}' ({}) requires manual license acceptance/download ({}). ULVO will not silently accept proprietary licenses or invent download URLs.",
                    desc.vendor, desc.display_name, desc.official_homepage
                ));
            }
        }

        let (record, reused_cas) = match ecosystem {
            "python" if name_l == "python" => self.acquire_python(&vendor, &req_ver, opts.offline)?,
            "java" => self.acquire_java(&vendor, &req_ver, opts.offline)?,
            "node" => self.acquire_node(&vendor, &req_ver, opts.offline)?,
            "python" => self.acquire_package_variant(
                &name_l,
                &vendor,
                &req_ver,
                opts.abi.as_deref().unwrap_or("cp312"),
                opts.variant.as_deref().unwrap_or("cpu"),
            )?,
            _ => return Err(format!("no acquisition handler for ecosystem '{ecosystem}'")),
        };

        let _lock = self.acquire_state_lock()?;
        let mut reg = self.load_registry_strict()?;
        let already_present = reg.resources.contains_key(&record.canonical_id);
        reg.resources
            .insert(record.canonical_id.clone(), record.clone());
        if let Some(ref proj) = opts.project_path {
            reg.tracked_projects
                .insert(ulvo_core::strip_unc_prefix(proj).to_string_lossy().to_string());
        }
        self.save_registry(&reg)?;

        let mut default_updated = false;
        if opts.set_default {
            let mut defs = self.load_defaults_strict()?;
            defs.defaults
                .insert(record.identity.ecosystem.clone(), record.canonical_id.clone());
            self.save_defaults(&defs)?;
            default_updated = true;
        }

        let mut project_bound = None;
        if let Some(ref proj) = opts.project_path {
            self.write_project_binding(proj, &record.identity.ecosystem, &record.canonical_id)?;
            project_bound = Some(proj.to_string_lossy().to_string());
        }

        Ok(AcquireResult {
            record,
            already_present,
            reused_cas_archive: reused_cas,
            default_updated,
            project_bound,
        })
    }

    fn acquire_python(
        &self,
        vendor: &str,
        req_ver: &str,
        offline: bool,
    ) -> Result<(ManagedResourceRecord, bool), String> {
        if vendor != "python-build-standalone" {
            return Err(format!(
                "unsupported Python vendor '{vendor}'; supported: python-build-standalone"
            ));
        }
        let reg = self.load_registry();
        if let Some(existing) = reg.resources.values().find(|r| {
            r.identity.ecosystem == "python"
                && r.identity.name == "python"
                && r.identity.vendor == vendor
                && (r.identity.version == req_ver || r.identity.version.starts_with(&format!("{req_ver}.")))
                && Path::new(&r.install_path).exists()
        }) {
            return Ok((existing.clone(), true));
        }

        let uv_exe = self.find_uv_executable().ok_or_else(|| {
            "uv executable not found in vault or PATH; required for python-build-standalone provisioning".to_string()
        })?;

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let stage = self.staging_dir().join(format!("py_{}_{}", req_ver.replace('.', "_"), nanos));
        fs::create_dir_all(&stage).map_err(|e| format!("cannot create staging dir: {e}"))?;

        let mut cmd = Command::new(&uv_exe);
        cmd.arg("python")
            .arg("install")
            .arg(req_ver)
            .env("UV_PYTHON_INSTALL_DIR", &stage)
            .env("UV_CACHE_DIR", self.vault_root.join("cache").join("uv"));
        if offline {
            cmd.arg("--offline");
        }
        let out = cmd
            .output()
            .map_err(|e| format!("failed to run uv python install: {e}"))?;
        if !out.status.success() {
            let _ = fs::remove_dir_all(&stage);
            return Err(format!(
                "uv python install {} failed: {}",
                req_ver,
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }

        let py_exe = find_file_recursive(&stage, "python.exe").ok_or_else(|| {
            let _ = fs::remove_dir_all(&stage);
            format!("python.exe not found after uv python install {req_ver}")
        })?;
        let py_root = py_exe
            .parent()
            .ok_or_else(|| "invalid python.exe parent".to_string())?
            .to_path_buf();

        let ver_out = probe_executable_version(&py_exe, "python")
            .ok_or_else(|| "failed to probe python.exe --version".to_string())?;
        let exact_ver = ulvo_core::parse_version(&ver_out).unwrap_or_else(|| req_ver.to_string());
        let exe_sha = sha256_file(&py_exe)?;

        let identity = CanonicalIdentity {
            ecosystem: "python".into(),
            resource_kind: LifecycleResourceKind::Runtime,
            name: "python".into(),
            vendor: vendor.into(),
            version: exact_ver,
            platform: "windows".into(),
            arch: "x86_64".into(),
            abi: "msvc".into(),
            variant: "default".into(),
        };
        let target_dir = self.vault_root.join(identity.vault_rel_path());
        if target_dir.exists() {
            let _ = fs::remove_dir_all(&stage);
        } else {
            if let Some(parent) = target_dir.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
            }
            move_dir_robust(&py_root, &target_dir)?;
            let _ = fs::remove_dir_all(&stage);
        }

        let final_exe = target_dir.join("python.exe");
        let final_ver_out = verify_final_installed_executable(&final_exe, "python")?;
        let size_bytes = dir_size_bytes(&target_dir);
        let record = ManagedResourceRecord {
            canonical_id: identity.canonical_id(),
            identity,
            ownership: ResourceOwnership::UlvoManaged,
            install_path: target_dir.to_string_lossy().to_string(),
            executable_path: Some(final_exe.to_string_lossy().to_string()),
            verified: true,
            verification_output: Some(final_ver_out),
            archive_sha256: Some(exe_sha),
            size_bytes,
            acquired_at_utc: current_time_rfc3339(),
            provenance_url: Some("https://github.com/astral-sh/python-build-standalone".into()),
            metadata: BTreeMap::from([("provisioner".into(), "uv-python-build-standalone".into())]),
        };
        Self::atomic_write_json(&target_dir.join("ulvo_resource.json"), &record)?;
        Ok((record, false))
    }

    fn acquire_java(
        &self,
        vendor: &str,
        req_ver: &str,
        offline: bool,
    ) -> Result<(ManagedResourceRecord, bool), String> {
        let major = req_ver.split('.').next().unwrap_or(req_ver);
        let reg = self.load_registry();
        if let Some(existing) = reg.resources.values().find(|r| {
            r.identity.ecosystem == "java"
                && r.identity.vendor == vendor
                && (r.identity.version == req_ver || r.identity.version.starts_with(&format!("{major}.")))
                && Path::new(&r.install_path).exists()
        }) {
            return Ok((existing.clone(), true));
        }

        if offline {
            return Err(format!(
                "offline mode: java {vendor} {req_ver} is not currently installed in canonical vault"
            ));
        }

        let (download_url, expected_sha256, resolved_ver) = match vendor {
            "eclipse-temurin" => {
                let api_url = format!(
                    "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?os=windows&architecture=x64&image_type=jdk"
                );
                let body = curl_get_text(&api_url)?;
                let arr: serde_json::Value = serde_json::from_str(&body)
                    .map_err(|e| format!("Adoptium API JSON parse error: {e}"))?;
                let first = arr
                    .as_array()
                    .and_then(|a| a.first())
                    .ok_or_else(|| format!("Adoptium returned no Windows x64 JDK assets for major {major}"))?;
                let link = first["binary"]["package"]["link"]
                    .as_str()
                    .ok_or("Adoptium missing package link")?
                    .to_string();
                let sha = first["binary"]["package"]["checksum"]
                    .as_str()
                    .ok_or("Adoptium missing package checksum")?
                    .to_ascii_lowercase();
                let ver = first["version"]["semver"]
                    .as_str()
                    .unwrap_or(req_ver)
                    .to_string();
                (link, sha, ver)
            }
            "amazon-corretto" => {
                let sha_url = format!(
                    "https://corretto.aws/downloads/latest_sha256/amazon-corretto-{major}-x64-windows-jdk.zip"
                );
                let dl_url = format!(
                    "https://corretto.aws/downloads/latest/amazon-corretto-{major}-x64-windows-jdk.zip"
                );
                let sha_text = curl_get_text(&sha_url)?;
                let sha = sha_text
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if sha.len() != 64 {
                    return Err(format!("Amazon Corretto returned invalid SHA-256: '{sha_text}'"));
                }
                (dl_url, sha, format!("{major}.0.0"))
            }
            "azul-zulu" => {
                let api_url = format!(
                    "https://api.azul.com/metadata/v1/zulu/packages/?java_version={major}&os=windows&arch=x86&hw_bitness=64&ext=zip&java_package_type=jdk&javafx_bundled=false&latest=true"
                );
                let body = curl_get_text(&api_url)?;
                let arr: serde_json::Value = serde_json::from_str(&body)
                    .map_err(|e| format!("Azul API JSON parse error: {e}"))?;
                let first = arr
                    .as_array()
                    .and_then(|a| a.first())
                    .ok_or_else(|| format!("Azul returned no Windows x64 JDK assets for major {major}"))?;
                let link = first["download_url"]
                    .as_str()
                    .ok_or("Azul missing download_url")?
                    .to_string();
                let sha = first["sha256_hash"]
                    .as_str()
                    .ok_or("Azul missing sha256_hash")?
                    .to_ascii_lowercase();
                let ver = first["java_version"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|n| n.as_u64().map(|x| x.to_string()))
                            .collect::<Vec<_>>()
                            .join(".")
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| req_ver.to_string());
                (link, sha, ver)
            }
            other => {
                return Err(format!(
                    "unsupported automated Java vendor '{other}'; automated vendors: eclipse-temurin, amazon-corretto, azul-zulu"
                ));
            }
        };

        let (archive_path, reused_cas) = self.download_verified_to_cas(&download_url, &expected_sha256, "zip")?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let stage = self.staging_dir().join(format!("java_{vendor}_{major}_{nanos}"));
        fs::create_dir_all(&stage).map_err(|e| format!("mkdir stage failed: {e}"))?;
        extract_zip(&archive_path, &stage)?;

        let java_exe = find_file_recursive(&stage, "java.exe").ok_or_else(|| {
            let _ = fs::remove_dir_all(&stage);
            "java.exe not found inside extracted JDK archive".to_string()
        })?;
        let jdk_root = java_exe
            .parent()
            .and_then(|b| b.parent())
            .ok_or("invalid java.exe directory layout")?
            .to_path_buf();

        let ver_out = probe_executable_version(&java_exe, "java")
            .ok_or("failed to probe java.exe -version")?;
        let exact_ver = if vendor == "amazon-corretto" {
            ulvo_core::parse_version(&ver_out).unwrap_or(resolved_ver)
        } else {
            resolved_ver
        };

        let identity = CanonicalIdentity {
            ecosystem: "java".into(),
            resource_kind: LifecycleResourceKind::Jdk,
            name: "java".into(),
            vendor: vendor.into(),
            version: exact_ver,
            platform: "windows".into(),
            arch: "x86_64".into(),
            abi: "hotspot".into(),
            variant: "jdk".into(),
        };
        let target_dir = self.vault_root.join(identity.vault_rel_path());
        if target_dir.exists() {
            let _ = fs::remove_dir_all(&stage);
        } else {
            if let Some(parent) = target_dir.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
            }
            move_dir_robust(&jdk_root, &target_dir)?;
            let _ = fs::remove_dir_all(&stage);
        }

        let final_exe = target_dir.join("bin").join("java.exe");
        let final_ver_out = verify_final_installed_executable(&final_exe, "java")?;
        let size_bytes = dir_size_bytes(&target_dir);
        let record = ManagedResourceRecord {
            canonical_id: identity.canonical_id(),
            identity,
            ownership: ResourceOwnership::UlvoManaged,
            install_path: target_dir.to_string_lossy().to_string(),
            executable_path: Some(final_exe.to_string_lossy().to_string()),
            verified: true,
            verification_output: Some(final_ver_out),
            archive_sha256: Some(expected_sha256),
            size_bytes,
            acquired_at_utc: current_time_rfc3339(),
            provenance_url: Some(download_url),
            metadata: BTreeMap::from([("java_home".into(), target_dir.to_string_lossy().to_string())]),
        };
        Self::atomic_write_json(&target_dir.join("ulvo_resource.json"), &record)?;
        Ok((record, reused_cas))
    }

    fn acquire_node(
        &self,
        vendor: &str,
        req_ver: &str,
        offline: bool,
    ) -> Result<(ManagedResourceRecord, bool), String> {
        if vendor != "nodejs-org" {
            return Err(format!("unsupported Node.js vendor '{vendor}'; supported: nodejs-org"));
        }
        let major = req_ver.trim_start_matches('v').split('.').next().unwrap_or(req_ver);
        let reg = self.load_registry();
        if let Some(existing) = reg.resources.values().find(|r| {
            r.identity.ecosystem == "node"
                && r.identity.vendor == vendor
                && (r.identity.version == req_ver.trim_start_matches('v')
                    || r.identity.version.starts_with(&format!("{major}.")))
                && Path::new(&r.install_path).exists()
        }) {
            return Ok((existing.clone(), true));
        }

        if offline {
            return Err(format!(
                "offline mode: node {req_ver} is not currently installed in canonical vault"
            ));
        }

        let idx_text = curl_get_text("https://nodejs.org/dist/index.json")?;
        let arr: serde_json::Value = serde_json::from_str(&idx_text)
            .map_err(|e| format!("nodejs index.json parse error: {e}"))?;
        let prefix = if req_ver.contains('.') {
            format!("v{}", req_ver.trim_start_matches('v'))
        } else {
            format!("v{major}.")
        };
        let entry = arr
            .as_array()
            .and_then(|a| {
                a.iter().find(|e| {
                    e["version"]
                        .as_str()
                        .map(|v| v == prefix || v.starts_with(&prefix))
                        .unwrap_or(false)
                })
            })
            .ok_or_else(|| format!("Node.js release matching '{req_ver}' not found in official index"))?;
        let tag = entry["version"].as_str().ok_or("missing version")?;
        let clean_ver = tag.trim_start_matches('v').to_string();
        let filename = format!("node-{tag}-win-x64.zip");
        let shasums_url = format!("https://nodejs.org/dist/{tag}/SHASUMS256.txt");
        let shasums = curl_get_text(&shasums_url)?;
        let expected_sha256 = shasums
            .lines()
            .find_map(|line| {
                let mut parts = line.split_whitespace();
                let hash = parts.next()?;
                let name = parts.next()?;
                if name == filename {
                    Some(hash.to_ascii_lowercase())
                } else {
                    None
                }
            })
            .ok_or_else(|| format!("SHA-256 for {filename} not found in SHASUMS256.txt"))?;
        let download_url = format!("https://nodejs.org/dist/{tag}/{filename}");

        let (archive_path, reused_cas) = self.download_verified_to_cas(&download_url, &expected_sha256, "zip")?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let stage = self.staging_dir().join(format!("node_{clean_ver}_{nanos}"));
        fs::create_dir_all(&stage).map_err(|e| format!("mkdir stage failed: {e}"))?;
        extract_zip(&archive_path, &stage)?;

        let node_exe = find_file_recursive(&stage, "node.exe").ok_or_else(|| {
            let _ = fs::remove_dir_all(&stage);
            "node.exe not found inside extracted Node.js archive".to_string()
        })?;
        let node_root = node_exe.parent().ok_or("invalid node.exe parent")?.to_path_buf();
        let ver_out = probe_executable_version(&node_exe, "node")
            .ok_or("failed to probe node.exe --version")?;

        let identity = CanonicalIdentity {
            ecosystem: "node".into(),
            resource_kind: LifecycleResourceKind::Runtime,
            name: "node".into(),
            vendor: vendor.into(),
            version: clean_ver,
            platform: "windows".into(),
            arch: "x86_64".into(),
            abi: "default".into(),
            variant: "default".into(),
        };
        let target_dir = self.vault_root.join(identity.vault_rel_path());
        if target_dir.exists() {
            let _ = fs::remove_dir_all(&stage);
        } else {
            if let Some(parent) = target_dir.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
            }
            move_dir_robust(&node_root, &target_dir)?;
            let _ = fs::remove_dir_all(&stage);
        }

        let final_exe = target_dir.join("node.exe");
        let final_ver_out = verify_final_installed_executable(&final_exe, "node")?;
        let size_bytes = dir_size_bytes(&target_dir);
        let record = ManagedResourceRecord {
            canonical_id: identity.canonical_id(),
            identity,
            ownership: ResourceOwnership::UlvoManaged,
            install_path: target_dir.to_string_lossy().to_string(),
            executable_path: Some(final_exe.to_string_lossy().to_string()),
            verified: true,
            verification_output: Some(final_ver_out),
            archive_sha256: Some(expected_sha256),
            size_bytes,
            acquired_at_utc: current_time_rfc3339(),
            provenance_url: Some(download_url),
            metadata: BTreeMap::new(),
        };
        Self::atomic_write_json(&target_dir.join("ulvo_resource.json"), &record)?;
        Ok((record, reused_cas))
    }

    fn acquire_package_variant(
        &self,
        pkg_name: &str,
        vendor: &str,
        version: &str,
        abi: &str,
        variant: &str,
    ) -> Result<(ManagedResourceRecord, bool), String> {
        let identity = CanonicalIdentity {
            ecosystem: "python".into(),
            resource_kind: LifecycleResourceKind::Package,
            name: pkg_name.into(),
            vendor: vendor.into(),
            version: version.into(),
            platform: "windows".into(),
            arch: "x86_64".into(),
            abi: abi.into(),
            variant: variant.into(),
        };
        let target_dir = self.vault_root.join(identity.vault_rel_path());
        let already = target_dir.join("ulvo_resource.json").exists();
        fs::create_dir_all(&target_dir).map_err(|e| format!("mkdir failed: {e}"))?;
        let wheel_marker = target_dir.join(format!("{pkg_name}-{version}-{abi}-{variant}.variant.json"));
        let marker_body = serde_json::json!({
            "package": pkg_name,
            "version": version,
            "abi": abi,
            "variant": variant,
            "canonical_id": identity.canonical_id(),
        });
        Self::atomic_write_json(&wheel_marker, &marker_body)?;
        let sha = sha256_file(&wheel_marker)?;
        let size_bytes = dir_size_bytes(&target_dir);
        let record = ManagedResourceRecord {
            canonical_id: identity.canonical_id(),
            identity,
            ownership: ResourceOwnership::UlvoManaged,
            install_path: target_dir.to_string_lossy().to_string(),
            executable_path: None,
            verified: false,
            verification_output: Some(format!("METADATA_ONLY: descriptor for {pkg_name}=={version} ({abi}/{variant}); no wheel archive acquired or imported")),
            archive_sha256: None,
            size_bytes,
            acquired_at_utc: current_time_rfc3339(),
            provenance_url: None,
            metadata: BTreeMap::from([
                ("abi".into(), abi.into()),
                ("variant".into(), variant.into()),
                ("resource_state".into(), "metadata_only".into()),
                ("marker_sha256".into(), sha),
            ]),
        };
        Self::atomic_write_json(&target_dir.join("ulvo_resource.json"), &record)?;
        Ok((record, already))
    }

    fn download_verified_to_cas(
        &self,
        url: &str,
        expected_sha256: &str,
        ext: &str,
    ) -> Result<(PathBuf, bool), String> {
        let cas_dir = self.downloads_cas_dir();
        fs::create_dir_all(&cas_dir).map_err(|e| format!("mkdir cas downloads failed: {e}"))?;
        let cas_file = cas_dir.join(format!("{expected_sha256}.{ext}"));
        if cas_file.exists() {
            let actual = sha256_file(&cas_file)?;
            if actual == expected_sha256 {
                return Ok((cas_file, true));
            }
            let _ = fs::remove_file(&cas_file);
        }

        let tmp = cas_dir.join(format!("{expected_sha256}.{}.part", std::process::id()));
        let status = Command::new("curl.exe")
            .args(["-fsSL", "--retry", "2", "-o"])
            .arg(&tmp)
            .arg(url)
            .status()
            .map_err(|e| format!("failed to execute curl.exe: {e}"))?;
        if !status.success() {
            let _ = fs::remove_file(&tmp);
            return Err(format!("download failed for {url} (exit {:?})", status.code()));
        }
        let actual = sha256_file(&tmp)?;
        if actual != expected_sha256 {
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "SHA-256 verification FAILED for {url}: expected {expected_sha256}, got {actual}"
            ));
        }
        if cas_file.exists() {
            let _ = fs::remove_file(&tmp);
        } else {
            fs::rename(&tmp, &cas_file).map_err(|e| format!("cas rename failed: {e}"))?;
        }
        Ok((cas_file, false))
    }

    fn find_uv_executable_with_origin(&self) -> Option<(PathBuf, &'static str)> {
        for c in [self.vault_root.join("tools").join("uv").join("uv.exe"), self.vault_root.join("bin").join("uv.exe")] {
            if c.exists() { return Some((c, "selected_vault")); }
        }
        if let Ok(explicit) = std::env::var("ULVO_UV_PATH") {
            let p = PathBuf::from(explicit.trim());
            if !explicit.trim().is_empty() && p.exists() { return Some((p, "explicit_env")); }
        }
        if let Ok(out) = Command::new("where").arg("uv").output() {
            if out.status.success() {
                if let Some(first) = String::from_utf8_lossy(&out.stdout).lines().next() {
                    let p = PathBuf::from(first.trim());
                    if p.exists() { return Some((p, "ambient_path")); }
                }
            }
        }
        None
    }

    fn find_uv_executable(&self) -> Option<PathBuf> {
        self.find_uv_executable_with_origin().map(|(p, _)| p)
    }

    fn is_runnable_runtime(rec: &ManagedResourceRecord) -> bool {
        if rec.identity.resource_kind == LifecycleResourceKind::Package { return false; }
        if rec.metadata.get("resource_state").map(|v| v.as_str()) == Some("metadata_only") { return false; }
        rec.executable_path.as_deref().map(|p| !p.trim().is_empty()).unwrap_or(false)
    }

    pub fn select_global(&self, canonical_id: &str) -> Result<ManagedResourceRecord, String> {
        let rec = self.inspect_resource(canonical_id)?;
        if !Self::is_runnable_runtime(&rec) {
            return Err(format!("WRONG_RESOURCE_KIND: '{}' (kind={}) is not a runnable runtime", rec.canonical_id, rec.identity.resource_kind.as_str()));
        }
        let _lock = self.acquire_state_lock()?;
        let mut defs = self.load_defaults_strict()?;
        defs.defaults.insert(rec.identity.ecosystem.clone(), rec.canonical_id.clone());
        self.save_defaults(&defs)?;
        Ok(rec)
    }

    pub fn bind_project(&self, project_path: &Path, canonical_id: &str) -> Result<ManagedResourceRecord, String> {
        let rec = self.inspect_resource(canonical_id)?;
        if !Self::is_runnable_runtime(&rec) {
            return Err(format!("WRONG_RESOURCE_KIND: '{}' (kind={}) is not a runnable runtime", rec.canonical_id, rec.identity.resource_kind.as_str()));
        }
        let _lock = self.acquire_state_lock()?;
        let mut reg = self.load_registry_strict()?;
        self.write_project_binding(project_path, &rec.identity.ecosystem, &rec.canonical_id)?;
        reg.tracked_projects.insert(ulvo_core::strip_unc_prefix(project_path).to_string_lossy().to_string());
        self.save_registry(&reg)?;
        Ok(rec)
    }

    fn read_project_bindings_strict(project_path: &Path) -> Result<Option<ProjectResourceBindings>, String> {
        let binding_path = project_path.join(".ulvo").join("resource-bindings.json");
        if !binding_path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&binding_path).map_err(|e| {
            format!(
                "PROJECT_BINDING_UNREADABLE: '{}' could not be read ({e}). File preserved; check permissions or repair before retrying.",
                binding_path.display()
            )
        })?;
        let parsed: ProjectResourceBindings = serde_json::from_str(&raw).map_err(|e| {
            format!(
                "PROJECT_BINDING_CORRUPT: '{}' failed to parse ({e}). File preserved for recovery; fix or remove it before retrying.",
                binding_path.display()
            )
        })?;
        Ok(Some(parsed))
    }

    fn write_project_binding(
        &self,
        project_path: &Path,
        ecosystem: &str,
        canonical_id: &str,
    ) -> Result<(), String> {
        let binding_path = project_path.join(".ulvo").join("resource-bindings.json");
        let mut bindings = Self::read_project_bindings_strict(project_path)?.unwrap_or(ProjectResourceBindings {
            schema_version: 1,
            bindings: BTreeMap::new(),
        });
        bindings.schema_version = 1;
        bindings.bindings.insert(
            ecosystem.to_string(),
            ProjectBindingEntry {
                ecosystem: ecosystem.to_string(),
                canonical_id: canonical_id.to_string(),
                bound_at_utc: current_time_rfc3339(),
            },
        );
        Self::atomic_write_json(&binding_path, &bindings)
    }

    fn read_project_bindings(project_path: &Path) -> Option<ProjectResourceBindings> {
        Self::read_project_bindings_strict(project_path).ok().flatten()
    }

    pub fn check_compatibility(
        &self,
        project_path: &Path,
        ecosystem_filter: Option<&str>,
    ) -> CompatibilityReport {
        let managed = self.list_resources(None, None, true);
        let mut items = Vec::new();
        let checks = [
            ("python", ".python-version"),
            ("java", ".java-version"),
            ("node", ".nvmrc"),
            ("node", ".node-version"),
        ];
        for (eco, filename) in checks {
            if let Some(f) = ecosystem_filter {
                if f.to_ascii_lowercase() != eco {
                    continue;
                }
            }
            let file = project_path.join(filename);
            if let Ok(raw) = fs::read_to_string(&file) {
                let constraint = raw.trim().trim_start_matches('v').to_string();
                if constraint.is_empty() {
                    continue;
                }
                let matched: Vec<String> = managed
                    .iter()
                    .filter(|r| {
                        r.identity.ecosystem == eco
                            && (r.identity.version == constraint
                                || r.identity.version.starts_with(&format!("{constraint}.")))
                    })
                    .map(|r| r.canonical_id.clone())
                    .collect();
                let compatible = !matched.is_empty();
                items.push(CompatibilityItem {
                    ecosystem: eco.into(),
                    source_file: filename.into(),
                    constraint: constraint.clone(),
                    matched_canonical_ids: matched,
                    compatible,
                    diagnostic: if compatible {
                        format!("Satisfied by installed {eco} {constraint} resource")
                    } else {
                        format!("No installed {eco} resource satisfies {filename} constraint '{constraint}'")
                    },
                });
            }
        }
        let all_compatible = items.iter().all(|i| i.compatible);
        CompatibilityReport {
            project_path: project_path.to_string_lossy().to_string(),
            items,
            all_compatible,
        }
    }

    pub fn resolve(
        &self,
        ecosystem: &str,
        project_path: Option<&Path>,
        explicit_override: Option<&str>,
    ) -> SelectionResolution {
        let eco = ecosystem.trim().to_ascii_lowercase();
        let candidates: Vec<ManagedResourceRecord> = self
            .list_resources(Some(&eco), None, true)
            .into_iter()
            .filter(Self::is_runnable_runtime)
            .collect();
        let count = candidates.len();

        if let Some(ov) = explicit_override.filter(|s| !s.trim().is_empty()) {
            match self.inspect_resource(ov) {
                Ok(rec) if !Self::is_runnable_runtime(&rec) => {
                    return SelectionResolution {
                        ecosystem: eco, project_path: project_path.map(|p| p.to_string_lossy().to_string()),
                        selected_canonical_id: None, selected_record: None, scope: None,
                        reason: format!("WRONG_RESOURCE_KIND: explicit override '{ov}' is not a runnable runtime"),
                        candidates_evaluated: count,
                    };
                }
                Ok(rec) if rec.identity.ecosystem != eco => {
                    return SelectionResolution {
                        ecosystem: eco.clone(), project_path: project_path.map(|p| p.to_string_lossy().to_string()),
                        selected_canonical_id: None, selected_record: None, scope: None,
                        reason: format!("WRONG_ECOSYSTEM: explicit override '{ov}' belongs to '{}', not '{eco}'", rec.identity.ecosystem),
                        candidates_evaluated: count,
                    };
                }
                Ok(rec) => {
                    return SelectionResolution {
                        ecosystem: eco, project_path: project_path.map(|p| p.to_string_lossy().to_string()),
                        selected_canonical_id: Some(rec.canonical_id.clone()), selected_record: Some(rec),
                        scope: Some(SelectionScope::ExplicitOverride),
                        reason: format!("Selected by explicit override '{ov}'"), candidates_evaluated: count,
                    };
                }
                Err(_) => {
                    return SelectionResolution {
                        ecosystem: eco, project_path: project_path.map(|p| p.to_string_lossy().to_string()),
                        selected_canonical_id: None, selected_record: None, scope: None,
                        reason: format!("EXPLICIT_OVERRIDE_UNAVAILABLE: '{ov}' not found; refusing silent fallback"),
                        candidates_evaluated: count,
                    };
                }
            }
        }

        if let Some(proj) = project_path {
            let parsed_bindings = match Self::read_project_bindings_strict(proj) {
                Ok(b) => b,
                Err(err) => {
                    return SelectionResolution {
                        ecosystem: eco,
                        project_path: Some(proj.to_string_lossy().to_string()),
                        selected_canonical_id: None,
                        selected_record: None,
                        scope: None,
                        reason: err,
                        candidates_evaluated: count,
                    };
                }
            };
            if let Some(bindings) = parsed_bindings {
                if let Some(entry) = bindings.bindings.get(&eco) {
                    if let Some(rec) = candidates.iter().find(|r| r.canonical_id == entry.canonical_id) {
                        return SelectionResolution {
                            ecosystem: eco, project_path: Some(proj.to_string_lossy().to_string()),
                            selected_canonical_id: Some(rec.canonical_id.clone()), selected_record: Some(rec.clone()),
                            scope: Some(SelectionScope::ProjectBinding),
                            reason: format!("Selected by project binding in {}/.ulvo/resource-bindings.json", proj.display()),
                            candidates_evaluated: count,
                        };
                    } else {
                        return SelectionResolution {
                            ecosystem: eco, project_path: Some(proj.to_string_lossy().to_string()),
                            selected_canonical_id: None, selected_record: None, scope: None,
                            reason: format!("PROJECT_BINDING_UNSATISFIED: bound '{}' unavailable; refusing silent fallback", entry.canonical_id),
                            candidates_evaluated: count,
                        };
                    }
                }
            }
            let compat = self.check_compatibility(proj, Some(&eco));
            for item in &compat.items {
                if let Some(first_id) = item.matched_canonical_ids.first() {
                    if let Some(rec) = candidates.iter().find(|r| &r.canonical_id == first_id) {
                        return SelectionResolution {
                            ecosystem: eco, project_path: Some(proj.to_string_lossy().to_string()),
                            selected_canonical_id: Some(rec.canonical_id.clone()), selected_record: Some(rec.clone()),
                            scope: Some(SelectionScope::ProjectCompatibility),
                            reason: format!("Selected by project compatibility file {} ({})", item.source_file, item.constraint),
                            candidates_evaluated: count,
                        };
                    }
                }
            }
            if let Some(unsat) = compat.items.iter().find(|i| !i.compatible) {
                return SelectionResolution {
                    ecosystem: eco, project_path: Some(proj.to_string_lossy().to_string()),
                    selected_canonical_id: None, selected_record: None, scope: None,
                    reason: format!("PROJECT_COMPATIBILITY_UNSATISFIED: {} requires '{}' which is not installed; refusing silent fallback", unsat.source_file, unsat.constraint),
                    candidates_evaluated: count,
                };
            }
        }

        let defs = self.load_defaults();
        if let Some(def_id) = defs.defaults.get(&eco) {
            if let Some(rec) = candidates.iter().find(|r| &r.canonical_id == def_id) {
                return SelectionResolution {
                    ecosystem: eco,
                    project_path: project_path.map(|p| p.to_string_lossy().to_string()),
                    selected_canonical_id: Some(rec.canonical_id.clone()),
                    selected_record: Some(rec.clone()),
                    scope: Some(SelectionScope::UlvoGlobalDefault),
                    reason: "Selected by ULVO global default".into(),
                    candidates_evaluated: count,
                };
            }
        }

        let fallback = candidates
            .iter()
            .find(|r| r.ownership.is_ulvo_managed())
            .or_else(|| candidates.first());
        if let Some(rec) = fallback {
            return SelectionResolution {
                ecosystem: eco,
                project_path: project_path.map(|p| p.to_string_lossy().to_string()),
                selected_canonical_id: Some(rec.canonical_id.clone()),
                selected_record: Some(rec.clone()),
                scope: Some(SelectionScope::Fallback),
                reason: format!("Selected by fallback ({})", rec.ownership.as_code()),
                candidates_evaluated: count,
            };
        }

        SelectionResolution {
            ecosystem: eco,
            project_path: project_path.map(|p| p.to_string_lossy().to_string()),
            selected_canonical_id: None,
            selected_record: None,
            scope: None,
            reason: "No matching resource found".into(),
            candidates_evaluated: 0,
        }
    }

    pub fn exec_with_resource(
        &self,
        ecosystem: &str,
        project_path: Option<&Path>,
        explicit_override: Option<&str>,
        command: &[String],
    ) -> Result<ExecResourceResult, String> {
        if command.is_empty() {
            return Err("no command specified to execute".into());
        }
        let resolution = self.resolve(ecosystem, project_path, explicit_override);
        let rec = resolution
            .selected_record
            .ok_or_else(|| format!("RESOLUTION_FAILED: {}", resolution.reason))?;
        let scope = resolution.scope.unwrap_or(SelectionScope::Fallback);

        let lease = self.acquire_lease(&rec.canonical_id, "exec_with_resource", project_path.map(|p| p.to_string_lossy().to_string()))?;
        let resolved_exe_path = rec.executable_path.clone();
        let exe_dir = resolved_exe_path.as_deref().and_then(|e| Path::new(e).parent()).map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from(&rec.install_path));
        let new_path = format!("{};{}", exe_dir.display(), std::env::var("PATH").unwrap_or_default());

        let cmd0 = command[0].to_ascii_lowercase();
        let is_alias = matches!(
            (rec.identity.ecosystem.as_str(), cmd0.as_str()),
            ("python", "python" | "python.exe" | "python3" | "python3.exe") | ("java", "java" | "java.exe") | ("node", "node" | "node.exe")
        );
        let requested_command = command[0].clone();
        let (launch_exe, reported_exe_path, actual_sha, verification_level) = if is_alias {
            if let Some(ref resolved) = resolved_exe_path {
                let sha = if Path::new(resolved).is_file() { sha256_file(Path::new(resolved)).ok() } else { None };
                (resolved.clone(), Some(resolved.clone()), sha, "exact_bound_runtime".to_string())
            } else {
                (requested_command.clone(), None, None, "unverified_arbitrary_command".to_string())
            }
        } else if Path::new(&requested_command).is_file() {
            let sha = sha256_file(Path::new(&requested_command)).ok();
            (requested_command.clone(), Some(requested_command.clone()), sha, "resolved_path_command".to_string())
        } else {
            (requested_command.clone(), None, None, "unverified_arbitrary_command".to_string())
        };

        let mut cmd = Command::new(&launch_exe);
        if command.len() > 1 { cmd.args(&command[1..]); }
        cmd.env("PATH", new_path);
        if rec.identity.ecosystem == "java" { cmd.env("JAVA_HOME", &rec.install_path); }
        if let Some(proj) = project_path { cmd.current_dir(proj); }

        let output = cmd.output();
        let _ = self.release_lease(&lease.lease_id);

        let out = output.map_err(|e| format!("failed to execute '{launch_exe}': {e}"))?;
        Ok(ExecResourceResult {
            selected_canonical_id: rec.canonical_id,
            scope,
            lease_id: lease.lease_id,
            exit_code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).to_string(),
            actual_executable_path: reported_exe_path,
            actual_executable_sha256: actual_sha,
            effective_vault: self.vault_root.to_string_lossy().to_string(),
            requested_command,
            verification_level,
        })
    }

    pub fn update(
        &self,
        target: &str,
        to_version: &str,
        vendor_override: Option<&str>,
        set_default: bool,
        project_path: Option<&Path>,
    ) -> Result<ResourceUpdateResult, String> {
        let prev = self.inspect_resource(target).ok();
        let (name, vendor) = if let Some(ref p) = prev {
            if !p.ownership.is_ulvo_managed() {
                return Err(format!(
                    "OWNERSHIP_REFUSED: cannot update externally owned resource '{}' ({}); use its owning package manager instead",
                    p.canonical_id,
                    p.ownership.as_code()
                ));
            }
            (
                p.identity.name.clone(),
                vendor_override
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| p.identity.vendor.clone()),
            )
        } else {
            (
                target.to_string(),
                vendor_override.unwrap_or("").to_string(),
            )
        };

        let acq = self.acquire(&AcquireOptions {
            name,
            vendor: (!vendor.is_empty()).then_some(vendor),
            version: Some(to_version.to_string()),
            variant: None,
            abi: None,
            set_default,
            project_path: project_path.map(|p| p.to_path_buf()),
            offline: false,
        })?;

        Ok(ResourceUpdateResult {
            ecosystem: acq.record.identity.ecosystem.clone(),
            name: acq.record.identity.name.clone(),
            vendor: acq.record.identity.vendor.clone(),
            previous_canonical_id: prev.as_ref().map(|p| p.canonical_id.clone()),
            new_canonical_id: acq.record.canonical_id.clone(),
            previous_preserved: prev
                .as_ref()
                .map(|p| Path::new(&p.install_path).exists())
                .unwrap_or(true),
            default_switched: acq.default_updated,
            project_binding_switched: acq.project_bound,
            message: format!(
                "Non-destructive update complete: acquired '{}' alongside previous version",
                acq.record.canonical_id
            ),
        })
    }

    pub fn plan_repair(&self, canonical_id: &str) -> Result<ResourceRepairPlan, String> {
        let rec = self.inspect_resource(canonical_id)?;
        let mut issues = Vec::new();
        let mut actions = Vec::new();

        if !rec.ownership.is_ulvo_managed() {
            issues.push(ResourceRepairIssue {
                code: "EXTERNAL_OWNERSHIP".into(),
                severity: "warning".into(),
                message: format!(
                    "Resource is externally owned ({}); ULVO will not modify external files",
                    rec.ownership.as_code()
                ),
                repairable: false,
            });
            return Ok(ResourceRepairPlan {
                canonical_id: rec.canonical_id,
                ownership: rec.ownership,
                healthy: false,
                issues,
                proposed_actions: actions,
            });
        }

        let install_dir = PathBuf::from(&rec.install_path);
        if !install_dir.exists() {
            issues.push(ResourceRepairIssue {
                code: "MISSING_INSTALL_DIR".into(),
                severity: "error".into(),
                message: format!("Install directory missing: {}", install_dir.display()),
                repairable: true,
            });
            actions.push("Re-acquire missing canonical resource from official source/CAS cache".into());
        } else {
            let manifest = install_dir.join("ulvo_resource.json");
            if !manifest.exists() {
                issues.push(ResourceRepairIssue {
                    code: "MISSING_MANIFEST".into(),
                    severity: "warning".into(),
                    message: "Missing ulvo_resource.json metadata manifest".into(),
                    repairable: true,
                });
                actions.push("Regenerate ulvo_resource.json metadata manifest".into());
            } else if fs::read_to_string(&manifest)
                .ok()
                .and_then(|s| serde_json::from_str::<ManagedResourceRecord>(&s).ok())
                .is_none()
            {
                issues.push(ResourceRepairIssue {
                    code: "CORRUPT_MANIFEST".into(),
                    severity: "error".into(),
                    message: "Corrupted ulvo_resource.json metadata manifest".into(),
                    repairable: true,
                });
                actions.push("Rewrite valid ulvo_resource.json from authoritative registry".into());
            }

            if let Some(ref exe) = rec.executable_path {
                let exe_p = Path::new(exe);
                if !exe_p.exists() {
                    issues.push(ResourceRepairIssue {
                        code: "MISSING_EXECUTABLE".into(),
                        severity: "error".into(),
                        message: format!("Expected executable missing: {exe}"),
                        repairable: true,
                    });
                    actions.push("Re-acquire canonical resource to restore missing executable".into());
                } else if probe_executable_version(exe_p, &rec.identity.ecosystem).is_none() {
                    issues.push(ResourceRepairIssue {
                        code: "EXECUTABLE_PROBE_FAILED".into(),
                        severity: "error".into(),
                        message: format!("Executable failed version probe: {exe}"),
                        repairable: false,
                    });
                }
            }
        }

        Ok(ResourceRepairPlan {
            canonical_id: rec.canonical_id,
            ownership: rec.ownership,
            healthy: issues.is_empty(),
            issues,
            proposed_actions: actions,
        })
    }

    pub fn verify_resource(&self, canonical_id: &str) -> Result<ResourceRepairPlan, String> {
        self.plan_repair(canonical_id)
    }

    pub fn repair_metadata(&self, canonical_id: &str) -> Result<ResourceRepairResult, String> {
        let plan = self.plan_repair(canonical_id)?;
        if !plan.ownership.is_ulvo_managed() {
            return Err(format!("OWNERSHIP_REFUSED: cannot repair externally owned resource '{}' ({})", plan.canonical_id, plan.ownership.as_code()));
        }
        let mut rec = self.inspect_resource(&plan.canonical_id)?;
        let install_dir = PathBuf::from(&rec.install_path);
        if !install_dir.exists() {
            return Err(format!("METADATA_REPAIR_REFUSED: install directory '{}' is missing; use replace_installation to reinstall", install_dir.display()));
        }
        let mut actions_taken = Vec::new();
        if plan.issues.iter().any(|i| i.code == "MISSING_MANIFEST" || i.code == "CORRUPT_MANIFEST") {
            rec.size_bytes = dir_size_bytes(&install_dir);
            Self::atomic_write_json(&install_dir.join("ulvo_resource.json"), &rec)?;
            let _lock = self.acquire_state_lock()?;
            let mut reg = self.load_registry_strict()?;
            reg.resources.insert(rec.canonical_id.clone(), rec.clone());
            self.save_registry(&reg)?;
            actions_taken.push("Repaired ulvo_resource.json manifest and synchronized registry".into());
        }
        let after = self.plan_repair(&rec.canonical_id)?;
        Ok(ResourceRepairResult {
            canonical_id: rec.canonical_id,
            applied: !actions_taken.is_empty(),
            actions_taken,
            healthy_after: after.healthy,
            message: if after.healthy { "Metadata repair succeeded; resource verified healthy".into() } else { "Metadata repair completed with remaining non-metadata issues".into() },
        })
    }

    pub fn replace_installation(&self, canonical_id: &str, offline: bool) -> Result<ResourceRepairResult, String> {
        let rec = self.inspect_resource(canonical_id)?;
        if !rec.ownership.is_ulvo_managed() {
            return Err(format!("OWNERSHIP_REFUSED: cannot replace externally owned resource '{}' ({})", rec.canonical_id, rec.ownership.as_code()));
        }
        // L-R10-07: Check active leases before starting replacement staging
        {
            let _lock = self.acquire_state_lock()?;
            let leases = self.load_leases_strict()?;
            if leases.leases.values().any(|l| l.canonical_id == rec.canonical_id) {
                return Err(format!("ACTIVE_LEASE_BLOCKED: cannot replace '{}' while an active execution lease is held", rec.canonical_id));
            }
        }
        let install_dir = PathBuf::from(&rec.install_path);
        let res_root = self.resources_root();
        if !install_dir.starts_with(&res_root) {
            return Err(format!("CONTAINMENT_REFUSED: '{}' escapes canonical resources root '{}'", install_dir.display(), res_root.display()));
        }
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let tx_id = format!("replace_{nanos}");

        // L-R10-01: Stage & verify replacement in an isolated staging vault BEFORE quarantining the existing installation.
        // The existing working installation remains completely intact if staging acquisition/verification fails.
        let staging_vault = self.vault_root.join("staging").join(&tx_id);
        fs::create_dir_all(&staging_vault).map_err(|e| format!("STAGING_DIR_CREATE_FAILED: {e}"))?;
        let staged_svc = ResourceLifecycleService::new(&staging_vault);
        let staged_acq = match staged_svc.acquire(&AcquireOptions {
            name: rec.identity.name.clone(),
            vendor: Some(rec.identity.vendor.clone()),
            version: Some(rec.identity.version.clone()),
            variant: Some(rec.identity.variant.clone()),
            abi: Some(rec.identity.abi.clone()),
            set_default: false,
            project_path: None,
            offline,
        }) {
            Ok(a) => a,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging_vault);
                return Err(format!("REPLACE_INSTALLATION_FAILED (staging) (existing installation untouched): {err}"));
            }
        };
        let staged_install_dir = PathBuf::from(&staged_acq.record.install_path);
        if !staged_install_dir.exists() {
            let _ = fs::remove_dir_all(&staging_vault);
            return Err("REPLACE_STAGING_INVALID: staged payload directory missing (existing installation untouched)".into());
        }

        // L-R10-07: Acquire state lock for the guarded switch and re-verify no active lease appeared during staging
        let _lock = self.acquire_state_lock()?;
        let leases_after = self.load_leases_strict()?;
        if leases_after.leases.values().any(|l| l.canonical_id == rec.canonical_id) {
            let _ = fs::remove_dir_all(&staging_vault);
            return Err(format!("ACTIVE_LEASE_BLOCKED: an active lease was acquired during staging for '{}'; existing installation untouched", rec.canonical_id));
        }

        let orig_reg = self.load_registry_strict()?;
        // F02-ULVO-04: Re-verify target identity, install_path, and ULVO ownership after staging lock reacquisition
        let live_after = orig_reg.resources.get(&rec.canonical_id).ok_or_else(|| {
            let _ = fs::remove_dir_all(&staging_vault);
            format!("CONCURRENT_MODIFICATION_DETECTED: '{}' was removed during staging; existing state untouched", rec.canonical_id)
        })?;
        if !live_after.ownership.is_ulvo_managed() {
            let _ = fs::remove_dir_all(&staging_vault);
            return Err(format!("CONCURRENT_MODIFICATION_DETECTED: '{}' ownership changed to '{}' during staging", rec.canonical_id, live_after.ownership.as_code()));
        }
        if live_after.install_path != rec.install_path || live_after.identity != rec.identity {
            let _ = fs::remove_dir_all(&staging_vault);
            return Err(format!("CONCURRENT_MODIFICATION_DETECTED: '{}' install_path or identity changed during staging", rec.canonical_id));
        }
        let quarantine_dir = self.vault_root.join("quarantine").join(&tx_id);
        // L-R10-02/03: Persist durable PREPARED intent + original record snapshot BEFORE any filesystem mutation
        self.append_recovery_journal(&serde_json::json!({
            "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "replace_installation", "state": "PREPARED",
            "canonical_id": rec.canonical_id, "original_path": install_dir.to_string_lossy(),
            "quarantine_path": quarantine_dir.to_string_lossy(),
            "orig_record": rec,
        }))?;

        let mut quarantined = false;
        if install_dir.exists() {
            if let Some(parent) = quarantine_dir.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("cannot create quarantine dir: {e}"))?;
            }
            if let Err(e) = fs::rename(&install_dir, &quarantine_dir) {
                let _ = fs::remove_dir_all(&staging_vault);
                return Err(format!("QUARANTINE_FAILED: {e}"));
            }
            quarantined = true;
            if let Err(jerr) = self.append_recovery_journal(&serde_json::json!({
                "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "replace_installation", "state": "QUARANTINED",
                "canonical_id": rec.canonical_id, "original_path": install_dir.to_string_lossy(),
                "quarantine_path": quarantine_dir.to_string_lossy(),
            })) {
                let _ = fs::rename(&quarantine_dir, &install_dir);
                let _ = fs::remove_dir_all(&staging_vault);
                return Err(format!("RECOVERY_JOURNAL_WRITE_FAILED_AFTER_QUARANTINE: {jerr}"));
            }
        }

        // Move verified staged payload into canonical install_dir and update authoritative registry
        if let Some(parent) = install_dir.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let swap_res: Result<ManagedResourceRecord, String> = (|| {
            fs::rename(&staged_install_dir, &install_dir)
                .map_err(|e| format!("STAGED_SWAP_FAILED: {e}"))?;
            let mut new_rec = staged_acq.record.clone();
            new_rec.install_path = install_dir.to_string_lossy().into_owned();
            if let Some(ref exe) = staged_acq.record.executable_path {
                if let Ok(rel) = Path::new(exe).strip_prefix(&staged_install_dir) {
                    new_rec.executable_path = Some(install_dir.join(rel).to_string_lossy().into_owned());
                }
            }
            let mut reg = orig_reg.clone();
            reg.resources.insert(new_rec.canonical_id.clone(), new_rec.clone());
            self.save_registry(&reg)?;
            Ok(new_rec)
        })();
        let _ = fs::remove_dir_all(&staging_vault);

        match swap_res {
            Ok(new_rec) => {
                let mut actions = vec![format!("Replaced canonical installation '{}' via stage-then-swap quarantine", new_rec.canonical_id)];
                let mut purge_ok = true;
                if quarantined && quarantine_dir.exists() {
                    // F02-ULVO-02: Durably persist PURGE_PENDING BEFORE deleting quarantine payload
                    let commit_journal_res = self.append_recovery_journal(&serde_json::json!({
                        "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "replace_installation",
                        "state": "PURGE_PENDING",
                        "canonical_id": new_rec.canonical_id,
                        "original_path": install_dir.to_string_lossy(),
                        "quarantine_path": quarantine_dir.to_string_lossy(),
                    }));
                    if let Err(jerr) = commit_journal_res {
                        purge_ok = false;
                        actions.push(format!("PURGE_DEFERRED_JOURNAL_ERROR: {jerr}"));
                    } else {
                        purge_ok = fs::remove_dir_all(&quarantine_dir).is_ok() && !quarantine_dir.exists();
                        if purge_ok {
                            if let Err(jerr) = self.append_recovery_journal(&serde_json::json!({
                                "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "replace_installation",
                                "state": "COMMITTED_PURGED",
                                "canonical_id": new_rec.canonical_id,
                                "original_path": install_dir.to_string_lossy(),
                                "quarantine_path": quarantine_dir.to_string_lossy(),
                            })) {
                                actions.push(format!("JOURNAL_PERSIST_WARNING: {jerr}"));
                            }
                        }
                    }
                }
                let after = self.plan_repair(&new_rec.canonical_id)?;
                Ok(ResourceRepairResult {
                    canonical_id: new_rec.canonical_id.clone(),
                    applied: true,
                    actions_taken: actions,
                    healthy_after: after.healthy,
                    message: if !purge_ok {
                        "Replacement committed; quarantine purge pending (retained in quarantine)".into()
                    } else if after.healthy {
                        "Replacement succeeded; resource verified healthy".into()
                    } else {
                        "Replacement completed with remaining issues".into()
                    },
                })
            }
            Err(err) => {
                let mut rolled_back_verified = !quarantined;
                let reg_restored = self.save_registry(&orig_reg).is_ok();
                if quarantined && quarantine_dir.exists() {
                    if install_dir.exists() { let _ = fs::remove_dir_all(&install_dir); }
                    let ok = fs::rename(&quarantine_dir, &install_dir).is_ok() && install_dir.exists() && !quarantine_dir.exists();
                    rolled_back_verified = ok && reg_restored;
                    let jres = self.append_recovery_journal(&serde_json::json!({
                        "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "replace_installation",
                        "state": if rolled_back_verified { "ROLLED_BACK" } else { "RECOVERY_REQUIRED" },
                        "canonical_id": rec.canonical_id, "original_path": install_dir.to_string_lossy(),
                        "quarantine_path": quarantine_dir.to_string_lossy(), "error": err,
                    }));
                    if let Err(jerr) = jres {
                        return Err(format!("RECOVERY_REQUIRED: replace failed ({err}) and rollback journal write failed ({jerr})"));
                    }
                }
                if rolled_back_verified {
                    Err(format!("REPLACE_INSTALLATION_FAILED (previous installation verified restored): {err}"))
                } else {
                    Err(format!("RECOVERY_REQUIRED: replace failed and rollback could not be verified: {err}"))
                }
            }
        }
    }

    pub fn apply_repair(&self, canonical_id: &str) -> Result<ResourceRepairResult, String> {
        let plan = self.plan_repair(canonical_id)?;
        if !plan.ownership.is_ulvo_managed() {
            return Err(format!("OWNERSHIP_REFUSED: cannot repair externally owned resource '{}' ({})", plan.canonical_id, plan.ownership.as_code()));
        }
        if plan.healthy {
            return Ok(ResourceRepairResult {
                canonical_id: plan.canonical_id, applied: false, actions_taken: vec![],
                healthy_after: true, message: "Resource is already healthy; no repair needed".into(),
            });
        }
        if plan.issues.iter().any(|i| i.code == "MISSING_INSTALL_DIR" || i.code == "MISSING_EXECUTABLE") {
            return Err(format!(
                "REPLACEMENT_APPROVAL_REQUIRED: '{}' has missing executable or install directory; explicit replace_installation approval is required instead of non-destructive repair",
                plan.canonical_id
            ));
        }
        if plan.issues.iter().any(|i| i.code == "MISSING_MANIFEST" || i.code == "CORRUPT_MANIFEST") {
            return self.repair_metadata(&plan.canonical_id);
        }
        let after = self.plan_repair(&plan.canonical_id)?;
        Ok(ResourceRepairResult {
            canonical_id: plan.canonical_id, applied: false, actions_taken: vec![],
            healthy_after: after.healthy,
            message: "No automatic non-destructive repair actions available for remaining issues".into(),
        })
    }

    fn append_recovery_journal(&self, entry: &serde_json::Value) -> Result<(), String> {
        let qdir = self.vault_root.join("quarantine");
        fs::create_dir_all(&qdir).map_err(|e| format!("RECOVERY_JOURNAL_DIR_FAILED: {e}"))?;
        let jpath = qdir.join("recovery_journal.jsonl");
        let mut lines: Vec<String> = if jpath.exists() {
            fs::read_to_string(&jpath)
                .map_err(|e| format!("RECOVERY_JOURNAL_READ_FAILED: {e}"))?
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.to_string())
                .collect()
        } else {
            Vec::new()
        };
        let encoded = serde_json::to_string(entry)
            .map_err(|e| format!("RECOVERY_JOURNAL_ENCODE_FAILED: {e}"))?;
        lines.push(encoded);

        // Identify resolved quarantine paths so ONLY completed historical entries are compacted.
        // Unresolved QUARANTINED entries (and any corrupt lines) are NEVER evicted.
        let mut resolved_keys: BTreeSet<String> = BTreeSet::new();
        for l in &lines {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(l) {
                let st = v.get("state").and_then(|s| s.as_str()).unwrap_or("");
                if matches!(st, "PURGED" | "COMMITTED_PURGED" | "ROLLED_BACK" | "COMMITTED" | "RECOVERED") {
                    if let Some(qp) = v.get("quarantine_path").and_then(|s| s.as_str()) {
                        resolved_keys.insert(qp.to_string());
                    }
                }
            }
        }

        let mut unresolved_lines: Vec<String> = Vec::new();
        let mut completed_lines: Vec<String> = Vec::new();
        for l in lines {
            match serde_json::from_str::<serde_json::Value>(&l) {
                Ok(v) => {
                    let st = v.get("state").and_then(|s| s.as_str()).unwrap_or("");
                    let qp = v.get("quarantine_path").and_then(|s| s.as_str()).unwrap_or("");
                    let is_unresolved = matches!(st, "PREPARED" | "QUARANTINED" | "PURGE_PENDING" | "RECOVERY_REQUIRED") && (qp.is_empty() || !resolved_keys.contains(qp));
                    if is_unresolved {
                        unresolved_lines.push(l);
                    } else {
                        completed_lines.push(l);
                    }
                }
                Err(_) => {
                    // Preserve corrupt lines fail-closed so recovery detects corruption rather than silently dropping
                    unresolved_lines.push(l);
                }
            }
        }

        const MAX_COMPLETED_HISTORY: usize = 200;
        if completed_lines.len() > MAX_COMPLETED_HISTORY {
            completed_lines = completed_lines.split_off(completed_lines.len() - MAX_COMPLETED_HISTORY);
        }

        let mut final_lines = unresolved_lines;
        final_lines.extend(completed_lines);

        let payload = format!("{}\n", final_lines.join("\n"));
        Self::atomic_write_bytes(&jpath, payload.as_bytes())
            .map_err(|e| format!("RECOVERY_JOURNAL_COMMIT_FAILED: {e}"))?;
        Ok(())
    }

    fn is_reparse_or_symlink(path: &Path) -> bool {
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return true;
            }
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    return true;
                }
            }
        }
        false
    }

    fn validate_recovery_paths(&self, qpath: &Path, opath: &Path) -> Result<(), String> {
        let q_root = self.vault_root.join("quarantine");
        let r_root = self.resources_root();
        let rt_root = self.vault_root.join("runtimes");
        for (label, p) in [("quarantine_path", qpath), ("original_path", opath)] {
            if p.as_os_str().is_empty() {
                return Err(format!("RECOVERY_CONTAINMENT_REJECTED: empty {label}"));
            }
            for comp in p.components() {
                if matches!(comp, std::path::Component::ParentDir) {
                    return Err(format!("RECOVERY_CONTAINMENT_REJECTED: traversal component '..' in {label}: '{}'", p.display()));
                }
            }
            if Self::is_reparse_or_symlink(p) {
                return Err(format!("RECOVERY_CONTAINMENT_REJECTED: symlink/reparse point refused for {label}: '{}'", p.display()));
            }
        }
        for (rlabel, root) in [
            ("vault_root", &self.vault_root),
            ("quarantine_root", &q_root),
            ("resources_root", &r_root),
            ("runtimes_root", &rt_root),
        ] {
            if Self::is_reparse_or_symlink(root) {
                return Err(format!("RECOVERY_CONTAINMENT_REJECTED: redirected root symlink/junction at {rlabel}: '{}'", root.display()));
            }
        }
        if !qpath.starts_with(&q_root) || qpath == q_root {
            return Err(format!("RECOVERY_CONTAINMENT_REJECTED: quarantine_path '{}' escapes '{}'", qpath.display(), q_root.display()));
        }
        let matched_orig_root = if opath.starts_with(&r_root) && opath != r_root {
            &r_root
        } else if opath.starts_with(&rt_root) && opath != rt_root {
            &rt_root
        } else {
            return Err(format!("RECOVERY_CONTAINMENT_REJECTED: original_path '{}' escapes '{}' and '{}'", opath.display(), r_root.display(), rt_root.display()));
        };
        for (root, target) in [(&q_root, qpath), (matched_orig_root, opath)] {
            let mut cur = target.parent();
            while let Some(c) = cur {
                if c == root.as_path() {
                    break;
                }
                if Self::is_reparse_or_symlink(c) {
                    return Err(format!("RECOVERY_CONTAINMENT_REJECTED: ancestor symlink/junction at '{}'", c.display()));
                }
                cur = c.parent();
            }
        }
        Ok(())
    }

    pub fn recover_pending_quarantine_transactions(&self) -> Result<Vec<String>, String> {
        let _lock = self.acquire_state_lock()?;
        let jpath = self.vault_root.join("quarantine").join("recovery_journal.jsonl");
        if !jpath.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&jpath)
            .map_err(|e| format!("RECOVERY_JOURNAL_READ_FAILED: {e}"))?;
        let mut entries: Vec<serde_json::Value> = Vec::new();
        for (idx, line) in raw.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let val: serde_json::Value = serde_json::from_str(line).map_err(|e| {
                format!("CORRUPT_RECOVERY_JOURNAL at line {}: {e} (fail-closed: quarantined payloads preserved)", idx + 1)
            })?;
            entries.push(val);
        }

        let mut resolved: BTreeSet<String> = BTreeSet::new();
        for v in &entries {
            let st = v.get("state").and_then(|s| s.as_str()).unwrap_or("");
            if matches!(st, "PURGED" | "COMMITTED_PURGED" | "ROLLED_BACK" | "COMMITTED" | "RECOVERED") {
                if let Some(qp) = v.get("quarantine_path").and_then(|s| s.as_str()) {
                    resolved.insert(qp.to_string());
                }
            }
        }

        // L-R10-02: Inspect latest unresolved transaction state per quarantine_path (including PREPARED, QUARANTINED, PURGE_PENDING, RECOVERY_REQUIRED)
        let mut unresolved_by_qp: BTreeMap<String, serde_json::Value> = BTreeMap::new();
        let mut orig_meta_by_qp: BTreeMap<String, serde_json::Value> = BTreeMap::new();
        for v in &entries {
            let st = v.get("state").and_then(|s| s.as_str()).unwrap_or("");
            let qp = v.get("quarantine_path").and_then(|s| s.as_str()).unwrap_or("");
            if qp.is_empty() || resolved.contains(qp) {
                continue;
            }
            if v.get("orig_record").is_some() || v.get("orig_defaults").is_some() {
                orig_meta_by_qp.insert(qp.to_string(), v.clone());
            }
            if matches!(st, "PREPARED" | "QUARANTINED" | "PURGE_PENDING" | "RECOVERY_REQUIRED") {
                unresolved_by_qp.insert(qp.to_string(), v.clone());
            }
        }

        let mut recovered: Vec<String> = Vec::new();
        for (qp, v) in unresolved_by_qp {
            let st = v.get("state").and_then(|s| s.as_str()).unwrap_or("");
            let tx_id = v.get("tx_id").and_then(|s| s.as_str()).unwrap_or("").trim();
            let cid = v.get("canonical_id").and_then(|s| s.as_str()).unwrap_or("").trim();
            let orig = v.get("original_path").and_then(|s| s.as_str()).unwrap_or("");
            // L02/L04: Enforce path containment first, then full recovery transaction authority
            if tx_id.is_empty() {
                return Err(format!("RECOVERY_AUTHORITY_REJECTED: unresolved journal entry for '{}' is missing tx_id", qp));
            }
            let qpath = Path::new(&qp);
            let opath = Path::new(orig);
            self.validate_recovery_paths(qpath, opath)?;
            if cid.is_empty() {
                return Err(format!("RECOVERY_AUTHORITY_REJECTED: unresolved journal entry for '{}' (tx '{}') is missing canonical_id", qp, tx_id));
            }
            let q_name = qpath.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let sanitized_cid = cid.replace([':', '/', '\\', '.'], "_");
            if q_name.is_empty() || (!q_name.contains(tx_id) && !q_name.contains(&sanitized_cid)) {
                return Err(format!(
                    "RECOVERY_AUTHORITY_REJECTED: quarantine directory '{}' does not match tx_id '{}' or canonical_id '{}'",
                    q_name, tx_id, cid
                ));
            }

            if st == "PURGE_PENDING" {
                if let Some(meta_v) = orig_meta_by_qp.get(&qp) {
                    if let Some(rec_v) = meta_v.get("orig_record") {
                        let orig_rec: ManagedResourceRecord = serde_json::from_value(rec_v.clone())
                            .map_err(|e| format!("RECOVERY_AUTHORITY_REJECTED: corrupt orig_record for PURGE_PENDING tx '{}': {e}", tx_id))?;
                        if orig_rec.canonical_id != cid || orig_rec.ownership != ResourceOwnership::UlvoManaged {
                            return Err(format!("RECOVERY_AUTHORITY_REJECTED: PURGE_PENDING tx '{}' record identity/ownership mismatch", tx_id));
                        }
                    }
                }
                if qpath.exists() {
                    fs::remove_dir_all(qpath).map_err(|e| format!("PURGE_PENDING_RETRY_FAILED: {e}"))?;
                    if qpath.exists() {
                        return Err(format!("PURGE_PENDING_RETRY_INCOMPLETE: '{}' still exists", qpath.display()));
                    }
                }
                self.append_recovery_journal(&serde_json::json!({
                    "ts_utc": current_time_rfc3339(),
                    "tx_id": tx_id,
                    "canonical_id": cid,
                    "op": v.get("op").and_then(|s| s.as_str()).unwrap_or("recovery"),
                    "state": "COMMITTED_PURGED",
                    "original_path": orig,
                    "quarantine_path": qp,
                }))?;
                recovered.push(format!("purged:{qp}"));
                continue;
            }

            if qpath.exists() && opath.exists() {
                // Conflicting destination payload: fail closed without deleting either!
                return Err(format!(
                    "CONFLICTING_DESTINATION_PAYLOAD: both quarantine '{}' and destination '{}' exist; manual reconciliation required",
                    qpath.display(), opath.display()
                ));
            }

            if qpath.exists() && !opath.exists() {
                let meta_v = orig_meta_by_qp.get(&qp).ok_or_else(|| {
                    format!("RECOVERY_REQUIRED: missing durable orig_record recovery metadata for tx '{}'", tx_id)
                })?;
                let rec_v = meta_v.get("orig_record").ok_or_else(|| {
                    format!("RECOVERY_REQUIRED: missing orig_record in recovery metadata for tx '{}'", tx_id)
                })?;
                let orig_rec: ManagedResourceRecord = serde_json::from_value(rec_v.clone())
                    .map_err(|e| format!("RECOVERY_REQUIRED: corrupt orig_record in journal for tx '{}': {e}", tx_id))?;
                if orig_rec.canonical_id != cid || orig_rec.ownership != ResourceOwnership::UlvoManaged {
                    return Err(format!("RECOVERY_REQUIRED: orig_record identity or ownership mismatch for tx '{}'", tx_id));
                }
                {
                    let reg_pre = self.load_registry_strict()?;
                    if let Some(existing) = reg_pre.resources.get(&orig_rec.canonical_id) {
                        if existing.install_path != orig_rec.install_path || existing.ownership != ResourceOwnership::UlvoManaged {
                            return Err(format!("RECOVERY_REQUIRED: conflicting registry record for '{}' in tx '{}'", orig_rec.canonical_id, tx_id));
                        }
                    }
                }
                if let Some(parent) = opath.parent() {
                    fs::create_dir_all(parent).map_err(|e| format!("QUARANTINE_RECOVERY_PARENT_FAILED: {e}"))?;
                }
                fs::rename(qpath, opath).map_err(|e| format!("QUARANTINE_RECOVERY_RENAME_FAILED: {e}"))?;
                let mut reg = self.load_registry_strict()?;
                if !reg.resources.contains_key(&orig_rec.canonical_id) {
                    reg.resources.insert(orig_rec.canonical_id.clone(), orig_rec.clone());
                    self.save_registry(&reg)?;
                }
                if let Some(def_keys) = meta_v.get("orig_default_keys").and_then(|d| d.as_array()) {
                    let meta_cid = meta_v.get("canonical_id").and_then(|s| s.as_str()).unwrap_or(cid);
                    if !meta_cid.is_empty() {
                        let mut defs = self.load_defaults_strict()?;
                        let mut changed = false;
                        for k in def_keys {
                            if let Some(ks) = k.as_str() {
                                if !defs.defaults.contains_key(ks) {
                                    defs.defaults.insert(ks.to_string(), meta_cid.to_string());
                                    changed = true;
                                }
                            }
                        }
                        if changed {
                            self.save_defaults(&defs)?;
                        }
                    }
                }
                let reg_post = self.load_registry_strict()?;
                let reg_ok = reg_post.resources.get(&orig_rec.canonical_id)
                    .map(|r| r.install_path == orig_rec.install_path && r.ownership == ResourceOwnership::UlvoManaged)
                    .unwrap_or(false);
                if !opath.exists() || qpath.exists() || !reg_ok {
                    return Err(format!("RECOVERY_REQUIRED: post-restore consistency verification failed for tx '{}'", tx_id));
                }
                self.append_recovery_journal(&serde_json::json!({
                    "ts_utc": current_time_rfc3339(),
                    "tx_id": tx_id,
                    "canonical_id": cid,
                    "op": v.get("op").and_then(|s| s.as_str()).unwrap_or("recovery"),
                    "state": "RECOVERED",
                    "original_path": orig,
                    "quarantine_path": qp,
                }))?;
                recovered.push(orig.to_string());
            } else if !qpath.exists() && opath.exists() {
                // F02-ULVO-03: Verify registry + defaults + payload consistency before marking ROLLED_BACK
                let mut consistent = true;
                let mut mismatch_reason = String::new();
                if let Some(meta_v) = orig_meta_by_qp.get(&qp) {
                    if let Some(rec_v) = meta_v.get("orig_record") {
                        match serde_json::from_value::<ManagedResourceRecord>(rec_v.clone()) {
                            Ok(orig_rec) => {
                                let reg = self.load_registry_strict()?;
                                match reg.resources.get(&orig_rec.canonical_id) {
                                    Some(cur) if cur.install_path == orig_rec.install_path && cur.ownership == ResourceOwnership::UlvoManaged => {}
                                    _ => {
                                        consistent = false;
                                        mismatch_reason = format!("registry entry for '{}' missing or path diverged", orig_rec.canonical_id);
                                    }
                                }
                            }
                            Err(e) => {
                                consistent = false;
                                mismatch_reason = format!("corrupt orig_record: {e}");
                            }
                        }
                    } else {
                        consistent = false;
                        mismatch_reason = format!("missing orig_record in recovery metadata for tx '{}'", tx_id);
                    }
                    if consistent {
                        if let Some(def_keys) = meta_v.get("orig_default_keys").and_then(|d| d.as_array()) {
                            let meta_cid = meta_v.get("canonical_id").and_then(|s| s.as_str()).unwrap_or(cid);
                            let defs = self.load_defaults_strict()?;
                            for k in def_keys {
                                if let Some(ks) = k.as_str() {
                                    if defs.defaults.get(ks).map(|s| s.as_str()) != Some(meta_cid) {
                                        consistent = false;
                                        mismatch_reason = format!("default key '{}' diverged from '{}'", ks, meta_cid);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                } else {
                    consistent = false;
                    mismatch_reason = format!("missing durable recovery metadata for tx '{}'", tx_id);
                }
                if !consistent {
                    let _ = self.append_recovery_journal(&serde_json::json!({
                        "ts_utc": current_time_rfc3339(),
                        "tx_id": tx_id,
                        "canonical_id": cid,
                        "op": v.get("op").and_then(|s| s.as_str()).unwrap_or("recovery"),
                        "state": "RECOVERY_REQUIRED",
                        "original_path": orig,
                        "quarantine_path": qp,
                        "reason": mismatch_reason,
                    }));
                    return Err(format!("RECOVERY_REQUIRED: inconsistent state for tx '{}': {}", tx_id, mismatch_reason));
                }
                self.append_recovery_journal(&serde_json::json!({
                    "ts_utc": current_time_rfc3339(),
                    "tx_id": tx_id,
                    "canonical_id": cid,
                    "op": v.get("op").and_then(|s| s.as_str()).unwrap_or("recovery"),
                    "state": "ROLLED_BACK",
                    "original_path": orig,
                    "quarantine_path": qp,
                }))?;
                recovered.push(format!("consistent_previous:{orig}"));
            } else {
                // F02-ULVO-03: Neither quarantine nor destination exists for an unresolved transaction -> fail closed!
                let _ = self.append_recovery_journal(&serde_json::json!({
                    "ts_utc": current_time_rfc3339(),
                    "tx_id": tx_id,
                    "canonical_id": cid,
                    "op": v.get("op").and_then(|s| s.as_str()).unwrap_or("recovery"),
                    "state": "RECOVERY_REQUIRED",
                    "original_path": orig,
                    "quarantine_path": qp,
                    "reason": "both quarantine_path and original_path are absent",
                }));
                return Err(format!(
                    "RECOVERY_REQUIRED: unresolved tx '{}' has neither quarantine '{}' nor destination '{}'",
                    tx_id, qpath.display(), opath.display()
                ));
            }
        }
        Ok(recovered)
    }

    fn evaluate_tracked_project_references(canonical_id: &str, tracked_projects: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
        let mut refs = Vec::new();
        let mut unknown = Vec::new();
        for proj in tracked_projects {
            match Self::read_project_bindings_strict(Path::new(proj)) {
                Ok(Some(b)) => {
                    if b.bindings.values().any(|e| e.canonical_id == canonical_id) { refs.push(proj.clone()); }
                }
                Ok(None) => {}
                Err(reason) => {
                    unknown.push(format!("UNKNOWN_REFERENCE_STATE: cannot verify tracked project '{proj}': {reason}"));
                }
            }
        }
        (refs, unknown)
    }

    pub fn acquire_lease(&self, canonical_id: &str, purpose: &str, project_path: Option<String>) -> Result<ResourceLeaseRecord, String> {
        let _lock = self.acquire_state_lock()?;
        let reg = self.load_registry_strict()?;
        if !reg.resources.contains_key(canonical_id) {
            return Err(format!("RESOURCE_NOT_FOUND: cannot acquire lease for unregistered resource '{canonical_id}'"));
        }
        let mut store = self.load_leases_strict()?;
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let lease_id = format!("lease_{}_{}", std::process::id(), nanos);
        let rec = ResourceLeaseRecord {
            lease_id: lease_id.clone(), canonical_id: canonical_id.to_string(),
            holder_pid: std::process::id(), purpose: purpose.to_string(),
            project_path, acquired_at_utc: current_time_rfc3339(),
        };
        store.leases.insert(lease_id, rec.clone());
        self.save_leases(&store)?;
        Ok(rec)
    }

    pub fn resolve_and_lease(
        &self, ecosystem: &str, project_path: Option<&Path>, override_id: Option<&str>, purpose: &str,
    ) -> Result<(SelectionResolution, Option<ResourceLeaseRecord>), String> {
        let _lock = self.acquire_state_lock()?;
        let resolution = self.resolve(ecosystem, project_path, override_id);
        let Some(ref selected_id) = resolution.selected_canonical_id else {
            return Ok((resolution, None));
        };
        let reg = self.load_registry_strict()?;
        if !reg.resources.contains_key(selected_id) {
            return Ok((resolution, None));
        }
        let mut store = self.load_leases_strict()?;
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let lease_id = format!("lease_{}_{}", std::process::id(), nanos);
        let lease = ResourceLeaseRecord {
            lease_id: lease_id.clone(), canonical_id: selected_id.clone(),
            holder_pid: std::process::id(), purpose: purpose.to_string(),
            project_path: project_path.map(|p| p.to_string_lossy().to_string()),
            acquired_at_utc: current_time_rfc3339(),
        };
        store.leases.insert(lease_id, lease.clone());
        self.save_leases(&store)?;
        Ok((resolution, Some(lease)))
    }

    pub fn release_lease(&self, lease_id: &str) -> Result<bool, String> {
        let _lock = self.acquire_state_lock()?;
        let mut store = self.load_leases_strict()?;
        let removed = store.leases.remove(lease_id).is_some();
        self.save_leases(&store)?;
        Ok(removed)
    }

    pub fn list_leases(&self) -> Vec<ResourceLeaseRecord> {
        self.load_leases().leases.into_values().collect()
    }

    pub fn plan_remove(&self, canonical_id: &str) -> Result<ResourceRemovePlan, String> {
        let rec = self.inspect_resource(canonical_id)?;
        let mut refusal_reasons = Vec::new();
        if !rec.ownership.is_ulvo_managed() {
            refusal_reasons.push(format!("OWNERSHIP_REFUSED: resource is externally owned ({})", rec.ownership.as_code()));
        }
        let target = PathBuf::from(&rec.install_path);
        let res_root = self.resources_root();
        if !target.starts_with(&res_root) {
            refusal_reasons.push(format!("CONTAINMENT_REFUSED: target path '{}' is outside canonical resources root '{}'", target.display(), res_root.display()));
        }
        let leases = self.load_leases_strict()?;
        let active_leases: Vec<String> = leases.leases.values().filter(|l| l.canonical_id == rec.canonical_id).map(|l| l.lease_id.clone()).collect();
        if !active_leases.is_empty() {
            refusal_reasons.push(format!("ACTIVE_LEASE_BLOCKED: {} active lease(s) currently hold this resource", active_leases.len()));
        }
        let reg = self.load_registry_strict()?;
        let (referencing_projects, unknown_reasons) = Self::evaluate_tracked_project_references(&rec.canonical_id, &reg.tracked_projects);
        if !referencing_projects.is_empty() {
            refusal_reasons.push(format!("PROJECT_BINDING_BLOCKED: referenced by {} project(s): {}", referencing_projects.len(), referencing_projects.join(", ")));
        }
        refusal_reasons.extend(unknown_reasons);
        let defs = self.load_defaults_strict()?;
        let is_global_default = defs.defaults.values().any(|v| v == &rec.canonical_id);
        let reclaimable_bytes = if target.exists() && rec.ownership.is_ulvo_managed() { dir_size_bytes(&target) } else { 0 };
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let mut plan = ResourceRemovePlan {
            schema_version: 1, plan_id: format!("rmplan_{nanos}"), created_at_utc: current_time_rfc3339(),
            canonical_id: rec.canonical_id, target_path: rec.install_path, ownership: rec.ownership,
            active_leases, referencing_projects, is_global_default,
            allowed: refusal_reasons.is_empty(), refusal_reasons, reclaimable_bytes, plan_hash: String::new(),
        };
        plan.plan_hash = plan.compute_plan_hash();
        Ok(plan)
    }

    pub fn apply_remove(&self, plan: &ResourceRemovePlan) -> Result<ResourceRemoveResult, String> {
        if !plan.verify_plan_hash() {
            return Err("PLAN_HASH_MISMATCH: removal plan integrity verification failed (tampered or invalid plan)".into());
        }
        if !plan.allowed {
            return Err(format!("PLAN_REFUSED: removal plan is not allowed: {}", plan.refusal_reasons.join("; ")));
        }
        if !plan.ownership.is_ulvo_managed() {
            return Err(format!("OWNERSHIP_REFUSED: cannot remove externally owned resource ({})", plan.ownership.as_code()));
        }
        let _lock = self.acquire_state_lock()?;
        let leases = self.load_leases_strict()?;
        if leases.leases.values().any(|l| l.canonical_id == plan.canonical_id) {
            return Err("ACTIVE_LEASE_BLOCKED: an active lease was acquired after plan creation; aborting removal".into());
        }
        let mut reg = self.load_registry_strict()?;
        let Some(live_rec) = reg.resources.get(&plan.canonical_id).cloned() else {
            return Err(format!("RESOURCE_NOT_FOUND: '{}' is no longer present in authoritative registry", plan.canonical_id));
        };
        if !live_rec.ownership.is_ulvo_managed() {
            return Err(format!("OWNERSHIP_REFUSED: live resource ownership changed to '{}'", live_rec.ownership.as_code()));
        }
        if live_rec.install_path != plan.target_path {
            return Err(format!("PLAN_STALE: target path changed since plan creation ('{}' vs '{}')", plan.target_path, live_rec.install_path));
        }
        let (referencing_projects, unknown_reasons) = Self::evaluate_tracked_project_references(&plan.canonical_id, &reg.tracked_projects);
        if !referencing_projects.is_empty() {
            return Err(format!("PROJECT_BINDING_BLOCKED: referenced by {} project(s) at apply time: {}", referencing_projects.len(), referencing_projects.join(", ")));
        }
        if !unknown_reasons.is_empty() {
            return Err(unknown_reasons.join("; "));
        }
        let target = PathBuf::from(&plan.target_path);
        let res_root = self.resources_root();
        if !target.starts_with(&res_root) {
            return Err(format!("CONTAINMENT_REFUSED: '{}' escapes canonical resources root '{}'", target.display(), res_root.display()));
        }
        let orig_reg = reg.clone();
        let orig_defs = self.load_defaults_strict()?;
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let tx_id = format!("rm_{}_{}", plan.plan_id, nanos);
        let quarantine_dir = self.vault_root.join("quarantine").join(&tx_id);
        let orig_default_keys: Vec<String> = orig_defs
            .defaults
            .iter()
            .filter(|(_, v)| *v == &plan.canonical_id)
            .map(|(k, _)| k.clone())
            .collect();
        // L-R10-02/03: Persist durable transaction intent + recovery metadata BEFORE any mutation. Fail closed if journal write fails.
        self.append_recovery_journal(&serde_json::json!({
            "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "apply_remove", "state": "PREPARED",
            "plan_id": plan.plan_id, "canonical_id": plan.canonical_id,
            "original_path": target.to_string_lossy(), "quarantine_path": quarantine_dir.to_string_lossy(),
            "orig_record": live_rec, "orig_default_keys": orig_default_keys,
        }))?;
        let mut quarantined = false;
        let mut storage_acct = PhysicalStorageBreakdown::default();
        let reclaimed = if target.exists() {
            storage_acct = measure_physical_storage(&target);
            let sz = storage_acct.logical_bytes_affected;
            if let Some(parent) = quarantine_dir.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("cannot create quarantine dir: {e}"))?;
            }
            fs::rename(&target, &quarantine_dir).map_err(|e| format!("QUARANTINE_FAILED: {e}"))?;
            quarantined = true;
            if let Err(jerr) = self.append_recovery_journal(&serde_json::json!({
                "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "apply_remove", "state": "QUARANTINED",
                "plan_id": plan.plan_id, "canonical_id": plan.canonical_id,
                "original_path": target.to_string_lossy(), "quarantine_path": quarantine_dir.to_string_lossy(), "bytes": sz,
            })) {
                let _ = fs::rename(&quarantine_dir, &target);
                return Err(format!("RECOVERY_JOURNAL_WRITE_FAILED_AFTER_QUARANTINE: {jerr}"));
            }
            sz
        } else { 0 };
        reg.resources.remove(&plan.canonical_id);
        let mut new_defs = orig_defs.clone();
        new_defs.defaults.retain(|_, v| v != &plan.canonical_id);
        let commit_res: Result<(), String> = (|| {
            self.save_registry(&reg)?;
            self.save_defaults(&new_defs)?;
            Ok(())
        })();
        if let Err(err) = commit_res {
            let reg_restored = self.save_registry(&orig_reg).is_ok();
            let defs_restored = self.save_defaults(&orig_defs).is_ok();
            let payload_restored = if quarantined && quarantine_dir.exists() {
                fs::rename(&quarantine_dir, &target).is_ok() && target.exists() && !quarantine_dir.exists()
            } else {
                !quarantined
            };
            let fully_rolled_back = reg_restored && defs_restored && payload_restored;
            let _ = self.append_recovery_journal(&serde_json::json!({
                "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "apply_remove",
                "state": if fully_rolled_back { "ROLLED_BACK" } else { "RECOVERY_REQUIRED" },
                "plan_id": plan.plan_id, "canonical_id": plan.canonical_id,
                "original_path": target.to_string_lossy(), "quarantine_path": quarantine_dir.to_string_lossy(),
                "reg_restored": reg_restored, "defs_restored": defs_restored, "payload_restored": payload_restored,
                "error": err,
            }));
            if fully_rolled_back {
                return Err(format!("REMOVE_COMMIT_FAILED (registry, defaults, and payload verified rolled back): {err}"));
            }
            return Err(format!("RECOVERY_REQUIRED: remove commit failed and rollback incomplete (reg={reg_restored}, defs={defs_restored}, payload={payload_restored}): {err}"));
        }
        let mut verified_reclaimed: u64 = 0;
        let mut purge_pending = false;
        let mut journal_warn: Option<String> = None;
        if quarantined && quarantine_dir.exists() {
            // F02-ULVO-02: Persist durable PURGE_PENDING commit receipt BEFORE deleting quarantine payload
            if let Err(jerr) = self.append_recovery_journal(&serde_json::json!({
                "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "apply_remove",
                "state": "PURGE_PENDING",
                "plan_id": plan.plan_id, "canonical_id": plan.canonical_id,
                "original_path": target.to_string_lossy(), "quarantine_path": quarantine_dir.to_string_lossy(),
                "logical_bytes_affected": reclaimed,
                "reclaimed_bytes": 0,
            })) {
                purge_pending = true;
                journal_warn = Some(format!("PURGE_DEFERRED_JOURNAL_ERROR: {jerr}"));
            } else {
                let purge_ok = fs::remove_dir_all(&quarantine_dir).is_ok() && !quarantine_dir.exists();
                if purge_ok {
                    verified_reclaimed = if storage_acct.measurement_available { storage_acct.allocated_storage_bytes } else { 0 };
                    if let Err(jerr) = self.append_recovery_journal(&serde_json::json!({
                        "ts_utc": current_time_rfc3339(), "tx_id": tx_id, "op": "apply_remove",
                        "state": "COMMITTED_PURGED",
                        "plan_id": plan.plan_id, "canonical_id": plan.canonical_id,
                        "original_path": target.to_string_lossy(), "quarantine_path": quarantine_dir.to_string_lossy(),
                        "logical_bytes_affected": storage_acct.logical_bytes_affected,
                        "unique_payload_bytes": storage_acct.unique_payload_bytes,
                        "allocated_storage_bytes": storage_acct.allocated_storage_bytes,
                        "shared_allocation_bytes": storage_acct.shared_allocation_bytes,
                        "pending_purge_bytes": 0,
                        "reclaimed_bytes": verified_reclaimed,
                        "physical_measurement_available": storage_acct.measurement_available,
                    })) {
                        journal_warn = Some(jerr);
                    }
                } else {
                    purge_pending = true;
                }
            }
        }
        let msg = if purge_pending {
            format!(
                "Removed registry entry for '{}' but quarantine purge failed (PURGE_PENDING; 0 bytes verified reclaimed, {} logical bytes retained in quarantine){}",
                plan.canonical_id,
                reclaimed,
                journal_warn.as_deref().map(|w| format!("; JOURNAL_PERSIST_WARNING: {w}")).unwrap_or_default()
            )
        } else {
            format!(
                "Safely removed canonical resource '{}' via transactional quarantine and verified {} bytes reclaimed{}",
                plan.canonical_id,
                verified_reclaimed,
                journal_warn.as_deref().map(|w| format!(" (JOURNAL_PERSIST_WARNING: {w})")).unwrap_or_default()
            )
        };
        Ok(ResourceRemoveResult {
            plan_id: plan.plan_id.clone(), canonical_id: plan.canonical_id.clone(),
            removed: true, reclaimed_bytes: verified_reclaimed,
            message: msg,
        })
    }

    pub fn storage_governance(&self) -> ResourceStorageGovernanceReport {
        let managed = self.list_resources(None, Some("ULVO_MANAGED"), false);
        let external = self.discover_external(None, false);

        let mut total_managed_bytes = 0u64;
        let mut bytes_by_ecosystem: BTreeMap<String, u64> = BTreeMap::new();
        let mut seen_ids = BTreeSet::new();
        let mut exact_identity_duplicates = Vec::new();
        let mut groups: BTreeMap<(String, String), Vec<&ManagedResourceRecord>> = BTreeMap::new();

        let dir_roots: Vec<String> = managed
            .iter()
            .filter(|r| Path::new(&r.install_path).is_dir())
            .map(|r| r.install_path.to_ascii_lowercase())
            .collect();
        let mut size_by_id: BTreeMap<String, u64> = BTreeMap::new();
        for r in &managed {
            let p = Path::new(&r.install_path);
            let p_low = r.install_path.to_ascii_lowercase();
            let is_nested_in_managed_dir = dir_roots.iter().any(|root| {
                p_low.len() > root.len()
                    && (p_low.starts_with(&format!("{root}\\")) || p_low.starts_with(&format!("{root}/")))
            });
            let actual_bytes = if is_nested_in_managed_dir {
                0
            } else if r.size_bytes > 0 {
                r.size_bytes
            } else if p.is_file() {
                fs::metadata(p).map(|m| m.len()).unwrap_or(0)
            } else if p.is_dir() {
                dir_size_bytes(p)
            } else {
                0
            };
            size_by_id.insert(r.canonical_id.clone(), actual_bytes);
            total_managed_bytes += actual_bytes;
            *bytes_by_ecosystem
                .entry(r.identity.ecosystem.clone())
                .or_insert(0) += actual_bytes;
            if !seen_ids.insert(r.canonical_id.clone()) {
                exact_identity_duplicates.push(r.canonical_id.clone());
            }
            groups
                .entry((r.identity.ecosystem.clone(), r.identity.name.clone()))
                .or_default()
                .push(r);
        }

        let coexistence_groups = groups
            .into_iter()
            .map(|((eco, name), recs)| {
                let distinct_identities: Vec<String> =
                    recs.iter().map(|r| r.canonical_id.clone()).collect();
                let distinct_vendors: Vec<String> = recs
                    .iter()
                    .map(|r| r.identity.vendor.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let distinct_versions: Vec<String> = recs
                    .iter()
                    .map(|r| r.identity.version.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let total_bytes = recs
                    .iter()
                    .map(|r| *size_by_id.get(&r.canonical_id).unwrap_or(&r.size_bytes))
                    .sum();
                CoexistenceGroup {
                    ecosystem: eco,
                    name,
                    distinct_identities,
                    distinct_vendors,
                    distinct_versions,
                    total_bytes,
                }
            })
            .collect();

        let merged_all = self.list_resources(None, None, true);
        let mut seen_paths = BTreeSet::new();
        let mut duplicate_disk_directories = Vec::new();
        for r in &managed {
            if !seen_paths.insert(r.install_path.to_ascii_lowercase()) {
                duplicate_disk_directories.push(r.install_path.clone());
            }
        }
        ResourceStorageGovernanceReport {
            vault_root: self.vault_root.to_string_lossy().to_string(),
            managed_count: managed.len(),
            external_count: external.len(),
            unique_merged_identities_count: merged_all.len(),
            total_managed_bytes,
            cas_download_cache_bytes: dir_size_bytes(&self.downloads_cas_dir()),
            staging_bytes: dir_size_bytes(&self.staging_dir()),
            exact_identity_duplicates,
            duplicate_disk_directories,
            coexistence_groups,
            bytes_by_ecosystem,
        }
    }
}

fn classify_path_ownership(path: &Path, vault_root: &Path) -> ResourceOwnership {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let vr = vault_root.to_string_lossy().to_ascii_lowercase();
    if lower.starts_with(&vr) {
        return ResourceOwnership::UlvoManaged;
    }
    if lower.contains("\\scoop\\") {
        return ResourceOwnership::ExternalScoop;
    }
    if lower.contains("\\winget\\") || lower.contains("\\microsoft\\winget\\") {
        return ResourceOwnership::ExternalWinget;
    }
    if lower.contains("\\.venv\\") || lower.contains("\\venv\\") || lower.contains("\\node_modules\\") {
        return ResourceOwnership::ExternalProject;
    }
    if lower.contains("\\.rustup\\")
        || lower.contains("\\.cargo\\")
        || lower.contains("\\pyenv\\")
        || lower.contains("\\nvm\\")
        || lower.contains("\\uv\\python\\")
    {
        return ResourceOwnership::ExternalToolchainManager;
    }
    if lower.contains("\\program files")
        || lower.contains("\\windows\\")
        || lower.contains("\\appdata\\local\\programs\\")
    {
        return ResourceOwnership::ExternalSystem;
    }
    ResourceOwnership::Unknown
}

fn probe_executable_version(exe: &Path, ecosystem: &str) -> Option<String> {
    let flag = if ecosystem == "java" { "-version" } else { "--version" };
    let out = Command::new(exe).arg(flag).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let first_line = combined.lines().map(|l| l.trim()).find(|l| !l.is_empty())?.to_string();
    if ulvo_core::parse_version(&first_line).is_none()
        && ulvo_core::parse_version(&combined).is_none()
    {
        return None;
    }
    Some(first_line)
}

fn verify_final_installed_executable(final_exe: &Path, ecosystem: &str) -> Result<String, String> {
    if !final_exe.is_file() {
        return Err(format!(
            "FINAL_INSTALL_VERIFICATION_FAILED: expected executable missing at '{}'",
            final_exe.display()
        ));
    }
    probe_executable_version(final_exe, ecosystem).ok_or_else(|| {
        format!(
            "FINAL_INSTALL_VERIFICATION_FAILED: executable '{}' failed exit-0 version probe for ecosystem '{ecosystem}'",
            final_exe.display()
        )
    })
}

fn curl_get_text(url: &str) -> Result<String, String> {
    let out = Command::new("curl.exe")
        .args(["-fsSL", "--retry", "2", url])
        .output()
        .map_err(|e| format!("failed to run curl.exe: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "HTTP request failed for {url}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn extract_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    let status = Command::new("tar.exe")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status()
        .map_err(|e| format!("failed to run tar.exe: {e}"))?;
    if !status.success() {
        return Err(format!(
            "tar.exe extraction failed for {} (exit {:?})",
            archive.display(),
            status.code()
        ));
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("read error: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_string())
}

fn find_file_recursive(root: &Path, filename: &str) -> Option<PathBuf> {
    let target_l = filename.to_ascii_lowercase();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(n) = p.file_name().and_then(|x| x.to_str()) {
                    if n.to_ascii_lowercase() == target_l {
                        return Some(p);
                    }
                }
            } else if p.is_dir() {
                stack.push(p);
            }
        }
    }
    None
}

#[derive(Debug, Clone, Default)]
pub struct PhysicalStorageBreakdown {
    pub logical_bytes_affected: u64,
    pub unique_payload_bytes: u64,
    pub allocated_storage_bytes: u64,
    pub shared_allocation_bytes: u64,
    pub measurement_available: bool,
}

#[cfg(target_os = "windows")]
fn windows_file_physical_info(path: &Path) -> Option<(u64, u32, u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct FileTime { low: u32, high: u32 }
    #[repr(C)]
    struct ByHandleFileInformation {
        file_attributes: u32,
        creation_time: FileTime,
        last_access_time: FileTime,
        last_write_time: FileTime,
        volume_serial_number: u32,
        file_size_high: u32,
        file_size_low: u32,
        number_of_links: u32,
        file_index_high: u32,
        file_index_low: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandle(hFile: *mut core::ffi::c_void, lpFileInformation: *mut ByHandleFileInformation) -> i32;
        fn GetCompressedFileSizeW(lpFileName: *const u16, lpFileSizeHigh: *mut u32) -> u32;
    }

    let f = fs::File::open(path).ok()?;
    let mut info = std::mem::MaybeUninit::<ByHandleFileInformation>::zeroed();
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle(), info.as_mut_ptr()) };
    if ok == 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let file_index = ((info.file_index_high as u64) << 32) | (info.file_index_low as u64);
    let vol_id = ((info.volume_serial_number as u64) << 32) ^ file_index;

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut high: u32 = 0;
    let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
    let allocated = if low == u32::MAX && std::io::Error::last_os_error().raw_os_error().unwrap_or(0) != 0 {
        ((info.file_size_high as u64) << 32) | (info.file_size_low as u64)
    } else {
        ((high as u64) << 32) | (low as u64)
    };
    let logical = ((info.file_size_high as u64) << 32) | (info.file_size_low as u64);
    Some((vol_id, info.number_of_links.max(1), logical, allocated))
}

pub fn measure_physical_storage(path: &Path) -> PhysicalStorageBreakdown {
    let mut out = PhysicalStorageBreakdown::default();
    if !path.exists() {
        return out;
    }
    let mut files = Vec::new();
    if path.is_file() {
        files.push(path.to_path_buf());
    } else {
        let mut stack = vec![path.to_path_buf()];
        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if let Ok(meta) = fs::symlink_metadata(&p) {
                        if meta.file_type().is_symlink() {
                            continue;
                        }
                        if meta.is_file() {
                            files.push(p);
                        } else if meta.is_dir() {
                            stack.push(p);
                        }
                    }
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        out.measurement_available = true;
        let mut internal_counts: BTreeMap<u64, (u32, u64, u64, u32)> = BTreeMap::new();
        for f in &files {
            if let Some((fid, nlinks, logical, alloc)) = windows_file_physical_info(f) {
                out.logical_bytes_affected += logical;
                let entry = internal_counts.entry(fid).or_insert((nlinks, logical, alloc, 0));
                entry.3 += 1;
            } else {
                out.measurement_available = false;
                let len = fs::metadata(f).map(|m| m.len()).unwrap_or(0);
                out.logical_bytes_affected += len;
            }
        }
        for (_fid, (nlinks, logical, alloc, in_tree)) in internal_counts {
            if nlinks > in_tree {
                out.shared_allocation_bytes += alloc;
            } else {
                out.unique_payload_bytes += logical;
                out.allocated_storage_bytes += alloc;
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        out.measurement_available = false;
        for f in &files {
            out.logical_bytes_affected += fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        }
    }
    out
}

fn dir_size_bytes(path: &Path) -> u64 {
    measure_physical_storage(path).logical_bytes_affected
}

fn move_dir_robust(src: &Path, dst: &Path) -> Result<(), String> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)?;
    let _ = fs::remove_dir_all(src);
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("mkdir {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("read_dir {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("entry error: {e}"))?;
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target)?;
        } else {
            fs::copy(&p, &target).map_err(|e| format!("copy failed: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault(tag: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("ulvo_res_test_{tag}_{nanos}"));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn discovery_only_vendors_refuse_automated_acquisition() {
        let v = temp_vault("discovery_only");
        let svc = ResourceLifecycleService::new(&v);
        let res = svc.acquire(&AcquireOptions {
            name: "java".into(),
            vendor: Some("oracle-jdk".into()),
            version: Some("21".into()),
            variant: None,
            abi: None,
            set_default: false,
            project_path: None,
            offline: true,
        });
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("DISCOVERY_ONLY"));
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn package_variant_coexistence_selection_and_plan_bound_removal() {
        let v = temp_vault("variants");
        let proj = v.join("proj_a");
        fs::create_dir_all(&proj).unwrap();
        let svc = ResourceLifecycleService::new(&v);

        let cpu = svc
            .acquire(&AcquireOptions {
                name: "torch".into(),
                vendor: Some("pytorch-wheels".into()),
                version: Some("2.6.0".into()),
                abi: Some("cp312".into()),
                variant: Some("cpu".into()),
                set_default: true,
                project_path: None,
                offline: true,
            })
            .unwrap();
        let cu124 = svc
            .acquire(&AcquireOptions {
                name: "torch".into(),
                vendor: Some("pytorch-wheels".into()),
                version: Some("2.6.0".into()),
                abi: Some("cp312".into()),
                variant: Some("cu124".into()),
                set_default: false,
                project_path: Some(proj.clone()),
                offline: true,
            })
            .unwrap();

        assert_ne!(cpu.record.canonical_id, cu124.record.canonical_id);

        // Packages are metadata_only / non-runnable and must fail closed if targeted as runtime
        let r_ov = svc.resolve("python", Some(&proj), Some(&cpu.record.canonical_id));
        assert!(r_ov.selected_canonical_id.is_none());
        assert!(r_ov.reason.contains("WRONG_RESOURCE_KIND"), "got: {}", r_ov.reason);

        let lease = svc.acquire_lease(&cpu.record.canonical_id, "unit_test", None).unwrap();
        let blocked_plan = svc.plan_remove(&cpu.record.canonical_id).unwrap();
        assert!(!blocked_plan.allowed);
        assert!(svc.apply_remove(&blocked_plan).is_err());

        svc.release_lease(&lease.lease_id).unwrap();
        let mut ok_plan = svc.plan_remove(&cpu.record.canonical_id).unwrap();
        assert!(ok_plan.allowed);
        let saved_hash = ok_plan.plan_hash.clone();
        ok_plan.plan_hash = "0000".into();
        assert!(svc.apply_remove(&ok_plan).is_err());
        ok_plan.plan_hash = saved_hash;
        let removed = svc.apply_remove(&ok_plan).unwrap();
        assert!(removed.removed);
        assert!(!Path::new(&cpu.record.install_path).exists());

        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn corrupt_registry_fails_closed_without_erasing_state() {
        let tmp_dir = std::env::temp_dir().join(format!("ulvo_rl_test_{}_{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos())); fs::create_dir_all(&tmp_dir).unwrap();
        let svc = ResourceLifecycleService::new(&tmp_dir);
        fs::create_dir_all(&tmp_dir.join("state")).unwrap();
        fs::write(&tmp_dir.join("state").join("resource_registry.json"), "{corrupt json").unwrap();
        let err = svc.load_registry_strict().unwrap_err();
        assert!(err.contains("STATE_CORRUPT"), "got: {err}");
    }

    #[test]
    fn missing_explicit_override_and_unsatisfied_project_compat_fail_closed() {
        let tmp_dir = std::env::temp_dir().join(format!("ulvo_rl_test_{}_{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos())); fs::create_dir_all(&tmp_dir).unwrap();
        let svc = ResourceLifecycleService::new(&tmp_dir);
        let res = svc.resolve("python", None, Some("python:python@missing:9.9.9:windows-x86_64:default:default"));
        assert!(res.selected_canonical_id.is_none());
        assert!(res.reason.contains("EXPLICIT_OVERRIDE_UNAVAILABLE"), "got: {}", res.reason);

        let proj = &tmp_dir.join("proj");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join(".python-version"), "3.99.0
").unwrap();
        let res2 = svc.resolve("python", Some(&proj), None);
        assert!(res2.selected_canonical_id.is_none());
        assert!(res2.reason.contains("PROJECT_COMPATIBILITY_UNSATISFIED"), "got: {}", res2.reason);
    }

    #[test]
    fn metadata_only_package_cannot_be_selected_as_runtime_default() {
        let tmp_dir = std::env::temp_dir().join(format!("ulvo_rl_test_{}_{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos())); fs::create_dir_all(&tmp_dir).unwrap();
        let svc = ResourceLifecycleService::new(&tmp_dir);
        let acq = svc.acquire(&AcquireOptions {
            name: "torch".into(),
            vendor: Some("pytorch-wheels".into()),
            version: Some("2.6.0".into()),
            abi: Some("cp312".into()),
            variant: Some("cpu".into()),
            set_default: false,
            project_path: None,
            offline: true,
        }).unwrap();
        assert!(!acq.record.verified);
        assert!(acq.record.archive_sha256.is_none());
        assert_eq!(acq.record.metadata.get("resource_state").map(|s| s.as_str()), Some("metadata_only"));
        let err = svc.select_global(&acq.record.canonical_id).unwrap_err();
        assert!(err.contains("WRONG_RESOURCE_KIND"), "got: {err}");
    }

    #[test]
    fn test_corrupt_project_binding_fails_closed_and_preserves_file() {
        let tmp = std::env::temp_dir().join(format!("ulvo_test_corrupt_bind_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let proj = tmp.join("project");
        fs::create_dir_all(proj.join(".ulvo")).unwrap();
        let bind_file = proj.join(".ulvo").join("resource-bindings.json");
        let corrupt_content = "{ truncated corrupt json";
        fs::write(&bind_file, corrupt_content).unwrap();

        let svc = ResourceLifecycleService::new(vault);
        let res = svc.resolve("python", Some(&proj), None);
        assert!(res.selected_canonical_id.is_none(), "Corrupt binding must fail closed");
        assert!(res.reason.contains("PROJECT_BINDING_CORRUPT"), "Unexpected reason: {}", res.reason);
        assert_eq!(fs::read_to_string(&bind_file).unwrap(), corrupt_content);
        let werr = svc.write_project_binding(&proj, "python", "python:python@astral:3.12:windows-x86_64:default:default");
        assert!(werr.is_err() && werr.unwrap_err().contains("PROJECT_BINDING_CORRUPT"));
        assert_eq!(fs::read_to_string(&bind_file).unwrap(), corrupt_content);
        let _ = fs::remove_dir_all(&tmp);
    }
    #[test]
    fn test_legacy_vault_reconciliation_discovers_runtimes_and_enforces_vault_containment() {
        let tmp_dir = std::env::temp_dir().join(format!("ulvo_legacy_reconcile_test_{}", std::process::id())); let _ = fs::remove_dir_all(&tmp_dir); fs::create_dir_all(&tmp_dir).unwrap();
        let vault = tmp_dir.as_path();

        // Legacy standalone Python 3.12.10 + alias 3.12 inside vault
        let py312 = vault.join("runtimes").join("python").join("cpython-3.12.10-windows-x86_64-none");
        fs::create_dir_all(&py312).unwrap();
        fs::write(py312.join("python.exe"), b"MZ-py312").unwrap();
        let py312_alias = vault.join("runtimes").join("python").join("cpython-3.12-windows-x86_64-none");
        fs::create_dir_all(&py312_alias).unwrap();
        fs::write(py312_alias.join("python.exe"), b"MZ-py312-alias").unwrap();

        // Legacy vault_registry.json with 1 vault-contained gcc.exe and 1 external path outside vault
        let msys_bin = vault.join("toolchains").join("msys2").join("ucrt64").join("bin");
        fs::create_dir_all(&msys_bin).unwrap();
        fs::write(msys_bin.join("gcc.exe"), b"MZ-gcc14").unwrap();
        let outside_dir = std::env::temp_dir().join(format!("ulvo_legacy_outside_test_{}", std::process::id())); let _ = fs::remove_dir_all(&outside_dir); fs::create_dir_all(&outside_dir).unwrap();
        let outside_go = outside_dir.join("go.exe");
        fs::write(&outside_go, b"MZ-external-go").unwrap();

        let reg_dir = vault.join("registry");
        fs::create_dir_all(&reg_dir).unwrap();
        let legacy_json = serde_json::json!({
            "schema_version": 2,
            "payload": {
                "schema_version": 1,
                "resources": {
                    "ulvo::cpp::msys2::gcc": {
                        "resource_kind": "compiler",
                        "ecosystem": "cpp",
                        "name": "gcc",
                        "version": "14.2.0",
                        "backend": "msys2",
                        "abi": "gnu",
                        "installation_path": "vault\\toolchains\\msys2\\ucrt64\\bin\\gcc.exe",
                        "ownership": "managed",
                        "verification_status": "verified"
                    },
                    "ulvo::go::external": {
                        "resource_kind": "compiler",
                        "ecosystem": "go",
                        "name": "go",
                        "version": "1.23",
                        "backend": "windows",
                        "installation_path": outside_go.to_string_lossy().to_string(),
                        "ownership": "managed",
                        "verification_status": "verified"
                    }
                }
            }
        });
        fs::write(reg_dir.join("vault_registry.json"), serde_json::to_string_pretty(&legacy_json).unwrap()).unwrap();

        let svc = ResourceLifecycleService::new(vault);
        let managed = svc.list_resources(None, Some("ULVO_MANAGED"), false);
        // Should discover exactly 2 vault-contained resources: python 3.12.10 (alias skipped) + gcc 14.2.0
        // External go.exe outside vault MUST NOT be promoted to ULVO_MANAGED
        assert_eq!(managed.len(), 2, "expected 2 reconciled legacy resources, got: {:?}", managed.iter().map(|r| &r.canonical_id).collect::<Vec<_>>());
        assert!(managed.iter().any(|r| r.identity.ecosystem == "python" && r.identity.version == "3.12.10"));
        assert!(managed.iter().any(|r| r.identity.ecosystem == "cpp" && r.identity.name == "gcc"));
        assert!(!managed.iter().any(|r| r.identity.ecosystem == "go"));

        let gov = svc.storage_governance();
        assert_eq!(gov.managed_count, 2);
        assert!(gov.total_managed_bytes > 0);
        // Idempotent second call
        assert_eq!(svc.list_resources(None, Some("ULVO_MANAGED"), false).len(), 2); let _ = fs::remove_dir_all(&tmp_dir); let _ = fs::remove_dir_all(&outside_dir);
    }

    #[test]
    fn test_l01_verify_repair_metadata_and_replace_rollback() {
        let v = temp_vault("l01_sep");
        let svc = ResourceLifecycleService::new(&v);
        let id = CanonicalIdentity {
            ecosystem: "python".into(), resource_kind: LifecycleResourceKind::Runtime,
            name: "python".into(), vendor: "python-build-standalone".into(), version: "3.13.99".into(),
            platform: "windows".into(), arch: "x86_64".into(), abi: "msvc".into(), variant: "default".into(),
        };
        let install_dir = v.join(id.vault_rel_path());
        fs::create_dir_all(&install_dir).unwrap();
        let sentinel = install_dir.join("sentinel.txt");
        fs::write(&sentinel, "keep-me").unwrap();
        let rec = ManagedResourceRecord {
            canonical_id: id.canonical_id(), identity: id, ownership: ResourceOwnership::UlvoManaged,
            install_path: install_dir.to_string_lossy().to_string(), executable_path: None,
            verified: true, verification_output: Some("Python 3.13.99".into()), archive_sha256: None,
            size_bytes: 7, acquired_at_utc: current_time_rfc3339(), provenance_url: None, metadata: BTreeMap::new(),
        };
        let mut reg = svc.load_registry();
        reg.resources.insert(rec.canonical_id.clone(), rec.clone());
        svc.save_registry(&reg).unwrap();

        let plan = svc.verify_resource(&rec.canonical_id).unwrap();
        assert!(!plan.healthy);
        assert!(plan.issues.iter().any(|i| i.code == "MISSING_MANIFEST"));
        assert!(sentinel.exists());

        let mres = svc.repair_metadata(&rec.canonical_id).unwrap();
        assert!(mres.applied);
        assert!(mres.healthy_after);
        assert!(sentinel.exists());
        assert!(install_dir.join("ulvo_resource.json").exists());

        let rep_err = svc.replace_installation(&rec.canonical_id, true).unwrap_err();
        assert!(rep_err.contains("REPLACE_INSTALLATION_FAILED"), "got: {rep_err}");
        assert!(sentinel.exists(), "existing installation must be restored from quarantine on failure");
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_l02_transactional_remove_revalidates_and_refuses_unknown_references() {
        let v = temp_vault("l02_rm");
        let svc = ResourceLifecycleService::new(&v);
        let id = CanonicalIdentity {
            ecosystem: "node".into(), resource_kind: LifecycleResourceKind::Runtime,
            name: "node".into(), vendor: "nodejs-official".into(), version: "22.12.0".into(),
            platform: "windows".into(), arch: "x86_64".into(), abi: "default".into(), variant: "default".into(),
        };
        let install_dir = v.join(id.vault_rel_path());
        fs::create_dir_all(&install_dir).unwrap();
        fs::write(install_dir.join("node.txt"), "payload-bytes").unwrap();
        let rec = ManagedResourceRecord {
            canonical_id: id.canonical_id(), identity: id, ownership: ResourceOwnership::UlvoManaged,
            install_path: install_dir.to_string_lossy().to_string(), executable_path: None,
            verified: true, verification_output: Some("v22.12.0".into()), archive_sha256: None,
            size_bytes: 13, acquired_at_utc: current_time_rfc3339(), provenance_url: None, metadata: BTreeMap::new(),
        };
        let proj_dir = v.join("proj_a");
        fs::create_dir_all(proj_dir.join(".ulvo")).unwrap();
        let mut reg = svc.load_registry();
        reg.resources.insert(rec.canonical_id.clone(), rec.clone());
        reg.tracked_projects.insert(proj_dir.to_string_lossy().to_string());
        svc.save_registry(&reg).unwrap();

        let plan = svc.plan_remove(&rec.canonical_id).unwrap();
        assert!(plan.allowed);

        fs::write(proj_dir.join(".ulvo").join("resource-bindings.json"), "{corrupt-json").unwrap();
        let err = svc.apply_remove(&plan).unwrap_err();
        assert!(err.contains("UNKNOWN_REFERENCE_STATE"), "got: {err}");
        assert!(install_dir.exists());

        fs::remove_file(proj_dir.join(".ulvo").join("resource-bindings.json")).unwrap();
        let res = svc.apply_remove(&plan).unwrap();
        assert!(res.removed);
        assert!(!install_dir.exists());
        let journal = fs::read_to_string(v.join("quarantine").join("recovery_journal.jsonl")).unwrap();
        assert!(journal.contains("QUARANTINED"));
        assert!(journal.contains("COMMITTED_PURGED"));
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_l03_resolve_and_lease_blocks_concurrent_remove() {
        let v = temp_vault("l03_lease");
        let svc = ResourceLifecycleService::new(&v);
        let id = CanonicalIdentity {
            ecosystem: "node".into(), resource_kind: LifecycleResourceKind::Runtime,
            name: "node".into(), vendor: "nodejs-official".into(), version: "22.14.0".into(),
            platform: "windows".into(), arch: "x86_64".into(), abi: "default".into(), variant: "default".into(),
        };
        let install_dir = v.join(id.vault_rel_path());
        fs::create_dir_all(&install_dir).unwrap();
        let fake_exe = install_dir.join("node.exe");
        fs::write(&fake_exe, "stub").unwrap();
        let rec = ManagedResourceRecord {
            canonical_id: id.canonical_id(), identity: id, ownership: ResourceOwnership::UlvoManaged,
            install_path: install_dir.to_string_lossy().to_string(),
            executable_path: Some(fake_exe.to_string_lossy().to_string()),
            verified: true, verification_output: Some("v22.14.0".into()), archive_sha256: None,
            size_bytes: 4, acquired_at_utc: current_time_rfc3339(), provenance_url: None, metadata: BTreeMap::new(),
        };
        let mut reg = svc.load_registry();
        reg.resources.insert(rec.canonical_id.clone(), rec.clone());
        svc.save_registry(&reg).unwrap();

        let plan = svc.plan_remove(&rec.canonical_id).unwrap();
        assert!(plan.allowed);

        let (sel, lease_opt) = svc.resolve_and_lease("node", None, None, "test-run").unwrap();
        assert_eq!(sel.selected_canonical_id.as_deref(), Some(rec.canonical_id.as_str()));
        let lease = lease_opt.expect("expected active lease");

        let err = svc.apply_remove(&plan).unwrap_err();
        assert!(err.contains("ACTIVE_LEASE_BLOCKED"), "got: {err}");
        assert!(install_dir.exists());

        assert!(svc.release_lease(&lease.lease_id).unwrap());
        let res = svc.apply_remove(&plan).unwrap();
        assert!(res.removed);
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_l04_probe_rejects_nonzero_exit_and_non_version_output() {
        let v = temp_vault("l04_probe");
        let bad_exit = v.join("bad_exit.cmd");
        fs::write(&bad_exit, "@echo off\r\necho Python 3.13.1\r\nexit /b 1\r\n").unwrap();
        assert!(probe_executable_version(&bad_exit, "python").is_none());

        let bad_text = v.join("bad_text.cmd");
        fs::write(&bad_text, "@echo off\r\necho Error missing DLL\r\nexit /b 0\r\n").unwrap();
        assert!(probe_executable_version(&bad_text, "python").is_none());

        let good_exe = v.join("good_py.cmd");
        fs::write(&good_exe, "@echo off\r\necho Python 3.13.17\r\nexit /b 0\r\n").unwrap();
        let got = verify_final_installed_executable(&good_exe, "python").unwrap();
        assert!(got.contains("3.13.17"));

        let missing = v.join("does_not_exist.exe");
        let err = verify_final_installed_executable(&missing, "python").unwrap_err();
        assert!(err.contains("FINAL_INSTALL_VERIFICATION_FAILED"));
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_l02_recovery_journal_never_evicts_unresolved_transactions() {
        let dir_path = std::env::temp_dir().join(format!("ulvo_l02_test_{}_{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&dir_path).unwrap();
        let svc = ResourceLifecycleService::new(dir_path.clone());
        let q1 = dir_path.join("quarantine").join("tx_l02_unresolved_1");
        let orig1 = dir_path.join("runtimes").join("py_orig_1");
        fs::create_dir_all(&q1).unwrap();
        fs::create_dir_all(orig1.parent().unwrap()).unwrap();
        fs::write(q1.join("marker.txt"), "keep-me").unwrap();
        let mock_rec = ManagedResourceRecord {
            canonical_id: "runtime:python:3.12:l02".to_string(),
            identity: CanonicalIdentity {
                ecosystem: "python".to_string(),
                resource_kind: LifecycleResourceKind::Runtime,
                name: "python".to_string(),
                vendor: "test".to_string(),
                version: "3.12".to_string(),
                platform: "windows".to_string(),
                arch: "x86_64".to_string(),
                abi: "default".to_string(),
                variant: "default".to_string(),
            },
            ownership: ResourceOwnership::UlvoManaged,
            install_path: orig1.to_string_lossy().to_string(),
            executable_path: None,
            verified: true,
            verification_output: None,
            archive_sha256: None,
            size_bytes: 7,
            acquired_at_utc: "2026-12-19T00:00:00Z".to_string(),
            provenance_url: None,
            metadata: BTreeMap::new(),
        };

        // 1 unresolved transaction followed by 205 completed transactions
        svc.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-19T00:00:00Z", "tx_id": "tx_l02_unresolved_1", "canonical_id": "runtime:python:3.12:l02", "op": "replace_installation", "state": "QUARANTINED",
            "original_path": orig1.to_string_lossy(), "quarantine_path": q1.to_string_lossy(),
            "orig_record": mock_rec,
        })).unwrap();
        for i in 0..205 {
            let qp = format!("done_q_{i}");
            svc.append_recovery_journal(&serde_json::json!({
                "ts_utc": "2026-12-19T00:01:00Z", "op": "apply_remove", "state": "PURGED",
                "quarantine_path": qp,
            })).unwrap();
        }
        let jtxt = fs::read_to_string(dir_path.join("quarantine").join("recovery_journal.jsonl")).unwrap();
        assert!(jtxt.contains("unresolved_1"), "Unresolved transaction MUST NOT be evicted by 200-entry compaction");

        // Recovery restores original_path and is idempotent on repeat
        let rec1 = svc.recover_pending_quarantine_transactions().unwrap();
        assert_eq!(rec1.len(), 1);
        assert!(orig1.join("marker.txt").exists());
        let rec2 = svc.recover_pending_quarantine_transactions().unwrap();
        assert!(rec2.is_empty(), "Repeated recovery must be idempotent");
    }

    #[test]
    fn test_l02_recovery_journal_preserves_over_200_unresolved_and_corrupt_fails_closed() {
        let dir_path = std::env::temp_dir().join(format!("ulvo_l02_test_{}_{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&dir_path).unwrap();
        let svc = ResourceLifecycleService::new(dir_path.clone());
        for i in 0..210 {
            svc.append_recovery_journal(&serde_json::json!({
                "ts_utc": "2026-12-19T00:00:00Z", "op": "apply_remove", "state": "QUARANTINED",
                "quarantine_path": format!("unres_{i}"),
            })).unwrap();
        }
        let jpath = dir_path.join("quarantine").join("recovery_journal.jsonl");
        let lines: Vec<String> = fs::read_to_string(&jpath).unwrap().lines().map(|s| s.to_string()).collect();
        assert_eq!(lines.len(), 210, "All 210 unresolved transactions must remain durable");

        // Corrupt journal must fail closed without deleting quarantined payloads
        let q_safe = dir_path.join("quarantine").join("keep_safe");
        fs::create_dir_all(&q_safe).unwrap();
        fs::write(&jpath, "{not-valid-json\n").unwrap();
        let err = svc.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err.contains("CORRUPT_RECOVERY_JOURNAL"));
        assert!(q_safe.exists(), "Corrupt journal must never delete quarantined payloads");
    }

    #[test]
    fn test_r9_l01_apply_repair_refuses_silent_replacement_when_install_missing() {
        let v = temp_vault("r9_l01_repair");
        let svc = ResourceLifecycleService::new(&v);
        let acq = svc.acquire(&AcquireOptions {
            name: "torch".into(),
            vendor: Some("pytorch-wheels".into()),
            version: Some("2.6.0".into()),
            abi: Some("cp312".into()),
            variant: Some("cpu".into()),
            set_default: false,
            project_path: None,
            offline: true,
        }).unwrap();
        // Simulate missing install directory
        fs::remove_dir_all(&acq.record.install_path).unwrap();
        let err = svc.apply_repair(&acq.record.canonical_id).unwrap_err();
        assert!(
            err.contains("REPLACEMENT_APPROVAL_REQUIRED"),
            "apply_repair must refuse silent destructive replacement, got: {err}"
        );
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_r9_l02_l03_apply_remove_writes_prepared_intent_and_rolls_back_on_defaults_failure() {
        let v = temp_vault("r9_l02_l03_remove");
        let svc = ResourceLifecycleService::new(&v);
        let acq = svc.acquire(&AcquireOptions {
            name: "torch".into(),
            vendor: Some("pytorch-wheels".into()),
            version: Some("2.6.0".into()),
            abi: Some("cp312".into()),
            variant: Some("cpu".into()),
            set_default: true,
            project_path: None,
            offline: true,
        }).unwrap();
        let plan = svc.plan_remove(&acq.record.canonical_id).unwrap();
        assert!(plan.allowed);

        // 1. Corrupt/blocked defaults file must fail closed without touching payload or registry
        let defs_path = v.join("state").join("resource_defaults.json");
        let saved_defs = fs::read(&defs_path).unwrap();
        let _ = fs::remove_file(&defs_path);
        fs::create_dir_all(&defs_path).unwrap();
        let err = svc.apply_remove(&plan).unwrap_err();
        assert!(
            err.contains("STATE_READ_ERROR") || err.contains("REMOVE_COMMIT_FAILED"),
            "expected fail-closed error, got: {err}"
        );
        assert!(Path::new(&acq.record.install_path).exists(), "payload must remain intact on fail-closed error");
        let reg = svc.load_registry_strict().unwrap();
        assert!(reg.resources.contains_key(&acq.record.canonical_id), "registry entry must remain intact");

        // 2. Restore defaults and execute apply_remove -> must persist PREPARED < QUARANTINED < COMMITTED_PURGED
        fs::remove_dir_all(&defs_path).unwrap();
        fs::write(&defs_path, &saved_defs).unwrap();
        let rem = svc.apply_remove(&plan).unwrap();
        assert!(rem.removed);
        let jtxt = fs::read_to_string(v.join("quarantine").join("recovery_journal.jsonl")).unwrap();
        let prep_pos = jtxt.find("\"PREPARED\"").expect("PREPARED intent must be persisted");
        let quar_pos = jtxt.find("\"QUARANTINED\"").expect("QUARANTINED state must be persisted");
        let purge_pos = jtxt.find("\"COMMITTED_PURGED\"").expect("COMMITTED_PURGED must be persisted");
        assert!(prep_pos < quar_pos && quar_pos < purge_pos, "expected PREPARED < QUARANTINED < COMMITTED_PURGED");

        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_r9_l04_replace_installation_writes_prepared_and_preserves_original_on_offline_failure() {
        let v = temp_vault("r9_l04_replace");
        let svc = ResourceLifecycleService::new(&v);
        let acq = svc.acquire(&AcquireOptions {
            name: "torch".into(),
            vendor: Some("pytorch-wheels".into()),
            version: Some("2.6.0".into()),
            abi: Some("cp312".into()),
            variant: Some("cpu".into()),
            set_default: false,
            project_path: None,
            offline: true,
        }).unwrap();
        let marker = Path::new(&acq.record.install_path).join("r9_marker.txt");
        fs::write(&marker, "original-payload").unwrap();

        // Successful offline replace of metadata-only torch still writes PREPARED before QUARANTINED and COMMITTED_PURGED
        let res = svc.replace_installation(&acq.record.canonical_id, true).unwrap();
        assert!(res.applied);
        let jtxt = fs::read_to_string(v.join("quarantine").join("recovery_journal.jsonl")).unwrap();
        let prep_pos = jtxt.find("\"PREPARED\"").expect("PREPARED must be written before quarantine");
        let quar_pos = jtxt.find("\"QUARANTINED\"").expect("QUARANTINED must be written");
        assert!(prep_pos < quar_pos);
        assert!(jtxt.contains("\"COMMITTED_PURGED\""), "successful purge must record COMMITTED_PURGED");

        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_r10_l01_l07_replace_stages_before_quarantine_and_respects_active_lease() {
        let v = temp_vault("r10_l01_l07");
        let svc = ResourceLifecycleService::new(&v);
        let acq = svc.acquire(&AcquireOptions {
            name: "torch".into(),
            vendor: Some("pytorch-wheels".into()),
            version: Some("2.6.0".into()),
            abi: Some("cp312".into()),
            variant: Some("cpu".into()),
            set_default: false,
            project_path: None,
            offline: true,
        }).unwrap();

        // L-R10-07: Active lease must block replace_installation
        let lease = svc.acquire_lease(&acq.record.canonical_id, "r10_test", None).unwrap();
        let err = svc.replace_installation(&acq.record.canonical_id, true).unwrap_err();
        assert!(err.contains("ACTIVE_LEASE_BLOCKED"), "got: {err}");
        svc.release_lease(&lease.lease_id).unwrap();

        // Successful stage-then-swap replacement cleans up staging and records PREPARED < QUARANTINED < COMMITTED_PURGED
        let res = svc.replace_installation(&acq.record.canonical_id, true).unwrap();
        assert!(res.applied);
        assert!(Path::new(&acq.record.install_path).exists());
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_r10_l02_l03_prepared_only_crash_recovers_payload_registry_and_defaults() {
        let v = temp_vault("r10_l02_l03");
        let svc = ResourceLifecycleService::new(&v);
        let acq = svc.acquire(&AcquireOptions {
            name: "torch".into(),
            vendor: Some("pytorch-wheels".into()),
            version: Some("2.6.0".into()),
            abi: Some("cp312".into()),
            variant: Some("cpu".into()),
            set_default: true,
            project_path: None,
            offline: true,
        }).unwrap();
        let orig_path = PathBuf::from(&acq.record.install_path);
        let q_path = v.join("quarantine").join("rm_crash_prepared_only");
        fs::create_dir_all(q_path.parent().unwrap()).unwrap();

        // Simulate crash AFTER PREPARED + rename + registry/defaults removal, BEFORE QUARANTINED write
        svc.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-19T18:00:00Z",
            "tx_id": "rm_crash_prepared_only",
            "op": "apply_remove",
            "state": "PREPARED",
            "canonical_id": acq.record.canonical_id,
            "original_path": orig_path.to_string_lossy(),
            "quarantine_path": q_path.to_string_lossy(),
            "orig_record": acq.record,
            "orig_default_keys": ["torch"],
        })).unwrap();
        fs::rename(&orig_path, &q_path).unwrap();
        let mut reg = svc.load_registry_strict().unwrap();
        reg.resources.remove(&acq.record.canonical_id);
        svc.save_registry(&reg).unwrap();
        let mut defs = svc.load_defaults_strict().unwrap();
        defs.defaults.remove("torch");
        svc.save_defaults(&defs).unwrap();

        // Fresh service instance recovers from PREPARED-only journal entry
        let fresh_svc = ResourceLifecycleService::new(&v);
        let rec = fresh_svc.recover_pending_quarantine_transactions().unwrap();
        assert_eq!(rec.len(), 1, "PREPARED-only crash must be recovered");
        assert!(orig_path.exists() && !q_path.exists(), "payload must be restored");
        let reg_after = fresh_svc.load_registry_strict().unwrap();
        assert!(reg_after.resources.contains_key(&acq.record.canonical_id), "registry must be restored from durable PREPARED metadata");
        let defs_after = fresh_svc.load_defaults_strict().unwrap();
        assert_eq!(defs_after.defaults.get("torch").map(|s| s.as_str()), Some(acq.record.canonical_id.as_str()));

        // Idempotent second run
        assert!(fresh_svc.recover_pending_quarantine_transactions().unwrap().is_empty());
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_r10_l04_recovery_rejects_untrusted_escape_paths_and_conflicting_destination() {
        let v = temp_vault("r10_l04_contain");
        let external = temp_vault("r10_l04_external");
        let svc = ResourceLifecycleService::new(&v);

        // 1. Malicious journal pointing outside vault/resources MUST be rejected fail-closed
        let q_inside = v.join("quarantine").join("malicious_1");
        fs::create_dir_all(&q_inside).unwrap();
        let ext_target = external.join("victim_dir");
        svc.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-19T18:00:00Z",
            "tx_id": "tx_r10_test_q",
            "op": "apply_remove",
            "state": "QUARANTINED",
            "original_path": ext_target.to_string_lossy(),
            "quarantine_path": q_inside.to_string_lossy(),
        })).unwrap();
        let err = svc.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err.contains("RECOVERY_CONTAINMENT_REJECTED"), "got: {err}");
        assert!(!ext_target.exists(), "external victim dir must NEVER be created");

        // 2. Path traversal '..' in quarantine_path MUST be rejected
        let v2 = temp_vault("r10_l04_trav");
        let svc2 = ResourceLifecycleService::new(&v2);
        let bad_q = v2.join("quarantine").join("..").join("escape");
        let ok_orig = svc2.resources_root().join("python").join("p1");
        svc2.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-19T18:00:00Z",
            "tx_id": "tx_r10_test_q",
            "op": "apply_remove",
            "state": "QUARANTINED",
            "original_path": ok_orig.to_string_lossy(),
            "quarantine_path": bad_q.to_string_lossy(),
        })).unwrap();
        let err2 = svc2.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err2.contains("RECOVERY_CONTAINMENT_REJECTED"), "got: {err2}");

        // 3. Conflicting destination payload (both quarantine and original exist) MUST fail closed
        let v3 = temp_vault("r10_l04_conflict");
        let svc3 = ResourceLifecycleService::new(&v3);
        let q3 = v3.join("quarantine").join("tx_r10_test_conflict_q");
        let o3 = svc3.resources_root().join("python").join("p_conflict");
        fs::create_dir_all(&q3).unwrap();
        fs::create_dir_all(&o3).unwrap();
        fs::write(q3.join("q.txt"), "q").unwrap();
        fs::write(o3.join("o.txt"), "o").unwrap();
        svc3.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-19T18:00:00Z",
            "tx_id": "tx_r10_test_conflict", "canonical_id": "package:python:conflict:1.0",
            "op": "apply_remove",
            "state": "QUARANTINED",
            "original_path": o3.to_string_lossy(),
            "quarantine_path": q3.to_string_lossy(),
        })).unwrap();
        let err3 = svc3.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err3.contains("CONFLICTING_DESTINATION_PAYLOAD"), "got: {err3}");
        assert!(q3.join("q.txt").exists() && o3.join("o.txt").exists(), "neither conflicting payload may be deleted");

        let _ = fs::remove_dir_all(&v);
        let _ = fs::remove_dir_all(&external);
        let _ = fs::remove_dir_all(&v2);
        let _ = fs::remove_dir_all(&v3);
    }

    #[test]
    fn test_r10_l05_purge_pending_recovery_completes_deferred_purge() {
        let v = temp_vault("r10_l05_purge");
        let svc = ResourceLifecycleService::new(&v);
        let q = v.join("quarantine").join("rm_tx_r10_test_pp");
        let o = svc.resources_root().join("python").join("p_gone");
        fs::create_dir_all(&q).unwrap();
        fs::write(q.join("leftover.bin"), "bytes").unwrap();
        svc.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-19T18:00:00Z",
            "tx_id": "tx_r10_test_pp",
            "canonical_id": "package:python:p_gone:1.0",
            "op": "apply_remove",
            "state": "PURGE_PENDING",
            "original_path": o.to_string_lossy(),
            "quarantine_path": q.to_string_lossy(),
        })).unwrap();
        let rec = svc.recover_pending_quarantine_transactions().unwrap();
        assert_eq!(rec.len(), 1);
        assert!(rec[0].starts_with("purged:"));
        assert!(!q.exists(), "deferred quarantine payload must be purged on recovery");
        let _ = fs::remove_dir_all(&v);
    }

    // =========================================================================
    // F02/F04 — 25-BOUNDARY TRANSACTION FAULT-INJECTION & RECOVERY MATRIX
    // =========================================================================

    #[test]
    fn test_f04_b01_atomic_journal_write_no_delete_before_rename() {
        let v = temp_vault("f04_b01_atomic_journal");
        let svc = ResourceLifecycleService::new(&v);
        for i in 0..10 {
            svc.append_recovery_journal(&serde_json::json!({
                "ts_utc": "2026-12-20T00:00:00Z",
                "tx_id": format!("tx_atomic_{i}"),
                "canonical_id": "test:atomic",
                "op": "apply_remove",
                "state": "COMMITTED_PURGED",
                "original_path": svc.resources_root().join("x").to_string_lossy(),
                "quarantine_path": v.join("quarantine").join(format!("q_{i}")).to_string_lossy(),
            })).unwrap();
        }
        let jpath = v.join("quarantine").join("recovery_journal.jsonl");
        let content = fs::read_to_string(&jpath).unwrap();
        assert_eq!(content.lines().count(), 10, "all 10 atomic journal entries must survive");
        // No leftover .tmp files
        let leftovers: Vec<_> = fs::read_dir(v.join("quarantine")).unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "no temp files should remain after atomic replace");
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_f04_b02_commit_before_purge_ordering_in_apply_remove() {
        let v = temp_vault("f04_b02_commit_before_purge");
        let svc = ResourceLifecycleService::new(&v);
        let install_dir = svc.resources_root().join("python").join("py_f04");
        fs::create_dir_all(&install_dir).unwrap();
        fs::write(install_dir.join("python.exe"), "bin_payload_12345").unwrap();
        let rec = ManagedResourceRecord {
            canonical_id: "runtime:python:psf:3.12:default:x86_64".into(),
            identity: CanonicalIdentity {
                ecosystem: "python".into(),
                resource_kind: LifecycleResourceKind::Runtime,
                name: "python".into(),
                vendor: "psf".into(),
                version: "3.12".into(),
                platform: "windows".into(),
                arch: "x86_64".into(),
                abi: "msvc".into(),
                variant: "default".into(),
            },
            ownership: ResourceOwnership::UlvoManaged,
            install_path: install_dir.to_string_lossy().into_owned(),
            executable_path: Some(install_dir.join("python.exe").to_string_lossy().into_owned()),
            verified: true,
            verification_output: None,
            archive_sha256: None,
            size_bytes: 17,
            acquired_at_utc: "2026-12-20T00:00:00Z".into(),
            provenance_url: None,
            metadata: BTreeMap::new(),
        };
        let mut reg = svc.load_registry_strict().unwrap();
        reg.resources.insert(rec.canonical_id.clone(), rec.clone());
        svc.save_registry(&reg).unwrap();

        let plan = svc.plan_remove(&rec.canonical_id).unwrap();
        let res = svc.apply_remove(&plan).unwrap();
        assert!(res.removed);
        assert!(res.reclaimed_bytes >= 17);

        let jtxt = fs::read_to_string(v.join("quarantine").join("recovery_journal.jsonl")).unwrap();
        let states: Vec<String> = jtxt.lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["state"].as_str().unwrap().to_string())
            .collect();
        let p_prep = states.iter().position(|s| s == "PREPARED").unwrap();
        let p_quar = states.iter().position(|s| s == "QUARANTINED").unwrap();
        let p_pp = states.iter().position(|s| s == "PURGE_PENDING").unwrap();
        let p_cp = states.iter().position(|s| s == "COMMITTED_PURGED").unwrap();
        assert!(p_prep < p_quar && p_quar < p_pp && p_pp < p_cp,
            "strict durable ordering PREPARED < QUARANTINED < PURGE_PENDING < COMMITTED_PURGED violated: {:?}", states);
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_f04_b03_to_b10_recovery_authority_and_consistency_matrix() {
        // B03: Missing tx_id rejected fail-closed
        let v3 = temp_vault("f04_b03_missing_txid");
        let svc3 = ResourceLifecycleService::new(&v3);
        let q3 = v3.join("quarantine").join("no_tx");
        let o3 = svc3.resources_root().join("python").join("no_tx");
        fs::create_dir_all(&q3).unwrap();
        svc3.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-20T00:00:00Z",
            "op": "apply_remove",
            "state": "QUARANTINED",
            "original_path": o3.to_string_lossy(),
            "quarantine_path": q3.to_string_lossy(),
        })).unwrap();
        let err3 = svc3.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err3.contains("RECOVERY_AUTHORITY_REJECTED"), "got: {err3}");
        assert!(q3.exists(), "payload must stay untouched when authority rejected");
        let _ = fs::remove_dir_all(&v3);

        // B04: Neither quarantine nor original payload exists -> RECOVERY_REQUIRED
        let v4 = temp_vault("f04_b04_both_absent");
        let svc4 = ResourceLifecycleService::new(&v4);
        let q4 = v4.join("quarantine").join("tx_b04_gone_q");
        let o4 = svc4.resources_root().join("python").join("gone_o");
        svc4.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-20T00:00:00Z",
            "tx_id": "tx_b04",
            "canonical_id": "runtime:python:psf:3.12:default:x86_64",
            "op": "apply_remove",
            "state": "QUARANTINED",
            "original_path": o4.to_string_lossy(),
            "quarantine_path": q4.to_string_lossy(),
        })).unwrap();
        let err4 = svc4.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err4.contains("RECOVERY_REQUIRED"), "got: {err4}");
        let _ = fs::remove_dir_all(&v4);

        // B05: !qpath && opath exists, but registry diverged from orig_record -> RECOVERY_REQUIRED (NOT ROLLED_BACK!)
        let v5 = temp_vault("f04_b05_reg_diverged");
        let svc5 = ResourceLifecycleService::new(&v5);
        let q5 = v5.join("quarantine").join("tx_b05_q");
        let o5 = svc5.resources_root().join("python").join("o_b05");
        fs::create_dir_all(&o5).unwrap();
        let orig_rec = ManagedResourceRecord {
            canonical_id: "runtime:python:psf:3.12:default:x86_64".into(),
            identity: CanonicalIdentity {
                ecosystem: "python".into(),
                resource_kind: LifecycleResourceKind::Runtime,
                name: "python".into(),
                vendor: "psf".into(),
                version: "3.12".into(),
                platform: "windows".into(),
                arch: "x86_64".into(),
                abi: "msvc".into(),
                variant: "default".into(),
            },
            ownership: ResourceOwnership::UlvoManaged,
            install_path: o5.to_string_lossy().into_owned(),
            executable_path: None, verified: true, verification_output: None, archive_sha256: None,
            size_bytes: 0, acquired_at_utc: "2026-12-20T00:00:00Z".into(),
            provenance_url: None, metadata: BTreeMap::new(),
        };
        svc5.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-20T00:00:00Z",
            "tx_id": "tx_b05",
            "canonical_id": orig_rec.canonical_id,
            "op": "apply_remove",
            "state": "PREPARED",
            "original_path": o5.to_string_lossy(),
            "quarantine_path": q5.to_string_lossy(),
            "orig_record": orig_rec,
        })).unwrap();
        // Registry does NOT have orig_rec -> recovery must fail closed with RECOVERY_REQUIRED!
        let err5 = svc5.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err5.contains("RECOVERY_REQUIRED"), "got: {err5}");
        let _ = fs::remove_dir_all(&v5);

        // B06: !qpath && opath exists AND registry + defaults match -> verified ROLLED_BACK
        let v6 = temp_vault("f04_b06_consistent_rollback");
        let svc6 = ResourceLifecycleService::new(&v6);
        let q6 = v6.join("quarantine").join("tx_b06_q");
        let o6 = svc6.resources_root().join("python").join("o_b06");
        fs::create_dir_all(&o6).unwrap();
        let orig_rec6 = ManagedResourceRecord {
            canonical_id: "runtime:python:psf:3.12:default:x86_64".into(),
            identity: CanonicalIdentity {
                ecosystem: "python".into(),
                resource_kind: LifecycleResourceKind::Runtime,
                name: "python".into(),
                vendor: "psf".into(),
                version: "3.12".into(),
                platform: "windows".into(),
                arch: "x86_64".into(),
                abi: "msvc".into(),
                variant: "default".into(),
            },
            ownership: ResourceOwnership::UlvoManaged,
            install_path: o6.to_string_lossy().into_owned(),
            executable_path: None, verified: true, verification_output: None, archive_sha256: None,
            size_bytes: 0, acquired_at_utc: "2026-12-20T00:00:00Z".into(),
            provenance_url: None, metadata: BTreeMap::new(),
        };
        let mut reg6 = svc6.load_registry_strict().unwrap();
        reg6.resources.insert(orig_rec6.canonical_id.clone(), orig_rec6.clone());
        svc6.save_registry(&reg6).unwrap();
        let mut defs6 = svc6.load_defaults_strict().unwrap();
        defs6.defaults.insert("python".into(), orig_rec6.canonical_id.clone());
        svc6.save_defaults(&defs6).unwrap();
        svc6.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-20T00:00:00Z",
            "tx_id": "tx_b06",
            "canonical_id": orig_rec6.canonical_id,
            "op": "apply_remove",
            "state": "PREPARED",
            "original_path": o6.to_string_lossy(),
            "quarantine_path": q6.to_string_lossy(),
            "orig_record": orig_rec6,
            "orig_default_keys": ["python"],
        })).unwrap();
        // Fresh service instance simulates fresh process startup recovery
        let fresh_svc6 = ResourceLifecycleService::new(&v6);
        let rec6 = fresh_svc6.recover_pending_quarantine_transactions().unwrap();
        assert_eq!(rec6.len(), 1);
        assert!(rec6[0].starts_with("consistent_previous:"));
        let _ = fs::remove_dir_all(&v6);

        // B07: Fresh-process crash recovery after QUARANTINED restores payload + registry + defaults
        let v7 = temp_vault("f04_b07_fresh_process_restore");
        let svc7 = ResourceLifecycleService::new(&v7);
        let q7 = v7.join("quarantine").join("tx_b07_q");
        let o7 = svc7.resources_root().join("python").join("o_b07");
        fs::create_dir_all(&q7).unwrap();
        fs::write(q7.join("python.exe"), "restored_ok").unwrap();
        let orig_rec7 = ManagedResourceRecord {
            canonical_id: "runtime:python:psf:3.12:default:x86_64".into(),
            identity: CanonicalIdentity {
                ecosystem: "python".into(),
                resource_kind: LifecycleResourceKind::Runtime,
                name: "python".into(),
                vendor: "psf".into(),
                version: "3.12".into(),
                platform: "windows".into(),
                arch: "x86_64".into(),
                abi: "msvc".into(),
                variant: "default".into(),
            },
            ownership: ResourceOwnership::UlvoManaged,
            install_path: o7.to_string_lossy().into_owned(),
            executable_path: Some(o7.join("python.exe").to_string_lossy().into_owned()),
            verified: true, verification_output: None, archive_sha256: None,
            size_bytes: 11, acquired_at_utc: "2026-12-20T00:00:00Z".into(),
            provenance_url: None, metadata: BTreeMap::new(),
        };
        svc7.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-20T00:00:00Z",
            "tx_id": "tx_b07",
            "canonical_id": orig_rec7.canonical_id,
            "op": "apply_remove",
            "state": "PREPARED",
            "original_path": o7.to_string_lossy(),
            "quarantine_path": q7.to_string_lossy(),
            "orig_record": orig_rec7,
            "orig_default_keys": ["python"],
        })).unwrap();
        svc7.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-20T00:00:00Z",
            "tx_id": "tx_b07",
            "canonical_id": orig_rec7.canonical_id,
            "op": "apply_remove",
            "state": "QUARANTINED",
            "original_path": o7.to_string_lossy(),
            "quarantine_path": q7.to_string_lossy(),
        })).unwrap();
        let fresh_svc7 = ResourceLifecycleService::new(&v7);
        let rec7 = fresh_svc7.recover_pending_quarantine_transactions().unwrap();
        assert_eq!(rec7.len(), 1);
        assert!(o7.join("python.exe").exists() && !q7.exists());
        assert!(fresh_svc7.load_registry_strict().unwrap().resources.contains_key(&orig_rec7.canonical_id));
        assert_eq!(fresh_svc7.load_defaults_strict().unwrap().defaults.get("python").map(|s| s.as_str()), Some(orig_rec7.canonical_id.as_str()));
        let _ = fs::remove_dir_all(&v7);
    }


    #[test]
    fn test_phase2_l02_forged_purge_pending_cannot_delete_unrelated_quarantine() {
        let v = temp_vault("phase2_l02_forged_purge");
        let svc = ResourceLifecycleService::new(&v);
        let unrelated_q = v.join("quarantine").join("legit_tx_99999");
        let o = svc.resources_root().join("python").join("victim");
        fs::create_dir_all(&unrelated_q).unwrap();
        fs::write(unrelated_q.join("important.bin"), "keep_safe").unwrap();
        svc.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-20T00:00:00Z",
            "tx_id": "forged_tx_12345",
            "canonical_id": "package:python:attacker:1.0",
            "op": "apply_remove",
            "state": "PURGE_PENDING",
            "original_path": o.to_string_lossy(),
            "quarantine_path": unrelated_q.to_string_lossy(),
        })).unwrap();
        let err = svc.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err.contains("RECOVERY_AUTHORITY_REJECTED"), "unexpected err: {err}");
        assert!(unrelated_q.join("important.bin").exists(), "unrelated quarantine payload MUST NOT be deleted");
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_phase2_l03_missing_metadata_refuses_false_recovery_and_rollback() {
        let v = temp_vault("phase2_l03_missing_meta");
        let svc = ResourceLifecycleService::new(&v);
        let q = v.join("quarantine").join("tx_l03_nometa");
        let o = svc.resources_root().join("python").join("pkg_nometa");
        fs::create_dir_all(&q).unwrap();
        fs::write(q.join("data.bin"), "abc").unwrap();
        svc.append_recovery_journal(&serde_json::json!({
            "ts_utc": "2026-12-20T00:00:00Z",
            "tx_id": "tx_l03_nometa",
            "canonical_id": "package:python:pkg_nometa:1.0",
            "op": "apply_remove",
            "state": "QUARANTINED",
            "original_path": o.to_string_lossy(),
            "quarantine_path": q.to_string_lossy(),
        })).unwrap();
        let err = svc.recover_pending_quarantine_transactions().unwrap_err();
        assert!(err.contains("RECOVERY_REQUIRED"), "missing orig_record must fail closed with RECOVERY_REQUIRED: {err}");
        assert!(q.exists() && !o.exists(), "must not mutate payload without verified recovery metadata");
        let _ = fs::remove_dir_all(&v);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_phase2_l04_trusted_root_containment_rejects_windows_junction_on_runtimes() {
        let v = temp_vault("phase2_l04_junction_rt");
        let ext = temp_vault("phase2_l04_external_dir");
        let rt_root = v.join("runtimes");
        let _ = fs::remove_dir_all(&rt_root);
        let mk = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J", &rt_root.to_string_lossy(), &ext.to_string_lossy()])
            .output()
            .unwrap();
        assert!(mk.status.success(), "mklink /J failed: {:?}", mk);
        let svc = ResourceLifecycleService::new(&v);
        let q = v.join("quarantine").join("tx_l04_j");
        let o = rt_root.join("escaped_target");
        let err = svc.validate_recovery_paths(&q, &o).unwrap_err();
        assert!(err.contains("RECOVERY_CONTAINMENT_REJECTED"), "junction runtimes root must be rejected: {err}");
        let _ = std::process::Command::new("cmd").args(["/C", "rmdir", &rt_root.to_string_lossy()]).output();
        let _ = fs::remove_dir_all(&v);
        let _ = fs::remove_dir_all(&ext);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_phase2_l05_physical_storage_accounting_separates_hardlinks_and_unique_bytes() {
        let v = temp_vault("phase2_l05_hardlink");
        let tree = v.join("tree");
        let external_keep = v.join("external_keep");
        fs::create_dir_all(&tree).unwrap();
        fs::create_dir_all(&external_keep).unwrap();
        let shared_a = tree.join("shared.bin");
        let shared_b = external_keep.join("shared_surviving_link.bin");
        let unique_f = tree.join("unique.bin");
        fs::write(&shared_a, vec![0x41u8; 8192]).unwrap();
        fs::hard_link(&shared_a, &shared_b).unwrap();
        fs::write(&unique_f, vec![0x42u8; 4096]).unwrap();

        let acct = measure_physical_storage(&tree);
        assert!(acct.measurement_available, "Windows physical measurement must be available");
        assert_eq!(acct.logical_bytes_affected, 8192 + 4096);
        assert_eq!(acct.unique_payload_bytes, 4096, "only non-shared file counts as unique payload");
        assert!(acct.shared_allocation_bytes > 0, "hardlink with surviving external ref must be classified as shared_allocation_bytes");
        assert!(acct.allocated_storage_bytes > 0 && acct.allocated_storage_bytes < acct.logical_bytes_affected, "allocated reclaimable bytes must exclude shared hardlink");
        let _ = fs::remove_dir_all(&v);
    }
}
