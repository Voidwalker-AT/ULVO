use serde::{Deserialize, Serialize};
use crate::{Backend, Ownership};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    LanguageRuntime,
    Compiler,
    Sdk,
    PackageManager,
    Toolchain,
    PackageStore,
    SharedLibrary,
    Environment,
    Executable,
    ExternalToolReference,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ecosystem {
    Rust,
    Python,
    NodeJs,
    Go,
    Java,
    Ruby,
    DotNet,
    Cpp,
    Generic(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Windows,
    Linux,
    Darwin,
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Architecture {
    X86_64,
    X86,
    Aarch64,
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Abi {
    Gnu,
    Msvc,
    Musl,
    None,
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Discovered,
    Verified,
    Missing,
    Modified,
    Conflicted,
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Provenance {
    pub source_type: String,
    pub canonical_url: Option<String>,
    pub expected_sha256: Option<String>,
    pub actual_sha256: Option<String>,
    pub manifest_path: Option<String>,
    pub notes: Option<String>,
}

/// 12-Dimensional Canonical Resource Record capturing stable resource identity,
/// version, architecture, ABI, backend, content hash, native manager ownership,
/// physical identity, registered consumers, active leases, offline retention,
/// and reclamation policy.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CanonicalResourceRecord {
    /// 1. Stable Resource Identity: Canonical URI / coordinate (e.g. "ulvo::python::3.11.9#win64")
    pub resource_id: String,
    /// 2. Version string
    pub version: Option<String>,
    /// 3. Target Architecture
    pub architecture: Architecture,
    /// 4. Application Binary Interface (ABI)
    pub abi: Abi,
    /// 5. Execution Backend
    pub backend: Backend,
    /// 6. Content Hash: Cryptographic digest (SHA-256 lowercase hex)
    pub content_hash: Option<String>,
    /// 7. Native Package Manager Ownership: e.g. "uv", "pacman", "cargo", "npm", "ulvo"
    pub manager_ownership: String,
    /// 8. Physical NTFS File Identity (Volume Serial Number, 64-bit File Index, allocated bytes)
    pub physical_identity: Option<PhysicalFileIdentity>,
    /// 9. Registered Consumers: Project paths or environment URIs referencing this resource
    pub registered_consumers: Vec<String>,
    /// 10. Active Leases: Active session leases holding this resource from reclamation
    pub active_leases: Vec<String>,
    /// 11. Offline Retention Requirement
    pub offline_retention: OfflineRetentionRequirement,
    /// 12. Reclamation Policy
    pub reclamation_policy: ReclamationPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PhysicalFileIdentity {
    pub volume_serial: u64,
    pub file_index: u64,
    pub hardlink_count: u32,
    pub physical_allocated_bytes: u64,
    pub logical_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineRetentionRequirement {
    CriticalOffline,
    OfflineCache,
    RegenerableLocal,
    Disposable,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReclamationPolicy {
    ImmutablePermanent,
    LeaseGuarded,
    LruEvictable,
    DryRunOnly,
}

impl CanonicalResourceRecord {
    pub fn new(
        resource_id: impl Into<String>,
        manager_ownership: impl Into<String>,
        backend: Backend,
        architecture: Architecture,
        abi: Abi,
    ) -> Self {
        Self {
            resource_id: resource_id.into(),
            version: None,
            architecture,
            abi,
            backend,
            content_hash: None,
            manager_ownership: manager_ownership.into(),
            physical_identity: None,
            registered_consumers: Vec::new(),
            active_leases: Vec::new(),
            offline_retention: OfflineRetentionRequirement::CriticalOffline,
            reclamation_policy: ReclamationPolicy::ImmutablePermanent,
        }
    }
}

/// 6-Dimensional Unified Resource Record capturing content, package identity,
/// native package manager ownership, physical NTFS identity, consumers,
/// offline durability requirement, and immutability classification.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct UnifiedResourceRecord {
    /// 1. Content Identity: Cryptographic hash (SHA-256 or BLAKE3 lowercase hex)
    pub content_hash: Option<String>,
    /// 2. Package Identity: Canonical package coordinate (e.g. "torch==2.6.0+cu124", "gcc@14.2.0")
    pub package_identity: String,
    /// 3. Native Package Manager Ownership: e.g. "uv", "pacman", "cargo", "npm", "ulvo"
    pub manager_ownership: String,
    /// 4. Physical NTFS Volume Serial Number
    pub ntfs_volume_serial: Option<u64>,
    /// 4. Physical NTFS 64-bit File Index / Inode
    pub ntfs_file_index: Option<u64>,
    /// 4. Hardlink count reported by filesystem
    pub hardlink_count: u32,
    /// 4. Physical allocated size in bytes
    pub physical_size_bytes: u64,
    /// 5. Consumers: Registered project IDs or active environment paths referencing this physical resource
    pub consumers: Vec<String>,
    /// 6. Offline Durability Requirement: Is this file strictly required for offline recovery/rebuild?
    pub offline_requirement: bool,
    /// Immutability Classification: Immutable package store archive vs mutable workspace file
    pub is_immutable: bool,
}

impl UnifiedResourceRecord {
    pub fn new(
        package_identity: impl Into<String>,
        manager_ownership: impl Into<String>,
        is_immutable: bool,
    ) -> Self {
        Self {
            content_hash: None,
            package_identity: package_identity.into(),
            manager_ownership: manager_ownership.into(),
            ntfs_volume_serial: None,
            ntfs_file_index: None,
            hardlink_count: 1,
            physical_size_bytes: 0,
            consumers: Vec::new(),
            offline_requirement: false,
            is_immutable,
        }
    }
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn system_time_to_rfc3339(time: std::time::SystemTime) -> String {
    let dur = time.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = dur.as_secs();
    let z = (secs / 86400) as i64 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let sec_in_day = secs % 86400;
    let hour = sec_in_day / 3600;
    let min = (sec_in_day % 3600) / 60;
    let sec = sec_in_day % 60;
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

pub fn current_time_rfc3339() -> String {
    system_time_to_rfc3339(std::time::SystemTime::now())
}

pub fn normalize_path_for_platform(path: &str, platform: &Platform) -> String {
    let p = path.replace('\\', "/");
    let trimmed = p.trim_end_matches('/');
    match platform {
        Platform::Windows => trimmed.to_lowercase(),
        _ => trimmed.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ResourceId(pub String);

impl ResourceId {
    pub fn new(
        ecosystem: &Ecosystem,
        backend: &Backend,
        platform: &Platform,
        architecture: &Architecture,
        abi: &Abi,
        kind: &ResourceKind,
        name: &str,
        version: Option<&str>,
        installation_path: Option<&str>,
    ) -> Self {
        let path_hash = match installation_path {
            Some(p) => {
                let norm = normalize_path_for_platform(p, platform);
                format!("{:016x}", fnv1a_64(norm.as_bytes()))
            }
            None => "unanchored".to_string(),
        };
        let ver = version.unwrap_or("unknown");
        let id_str = format!(
            "ulvo::{ecosystem:?}::{backend:?}::{platform:?}-{architecture:?}-{abi:?}::{kind:?}::{name}@{ver}#{path_hash}"
        ).to_lowercase();
        ResourceId(id_str)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ResourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Resource {
    pub resource_id: ResourceId,
    pub resource_kind: ResourceKind,
    pub ecosystem: Ecosystem,
    pub name: String,
    pub version: Option<String>,
    pub platform: Platform,
    pub architecture: Architecture,
    pub backend: Backend,
    pub abi: Abi,
    pub installation_path: Option<String>,
    pub manager: Option<String>,
    pub ownership: Ownership,
    pub verification_status: VerificationStatus,
    pub provenance: Option<Provenance>,
    pub capabilities: Vec<String>,
    pub created_at: Option<String>,
    pub last_verified_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_profile: Option<UnifiedResourceRecord>,
}

impl Resource {
    pub fn new(
        resource_kind: ResourceKind,
        ecosystem: Ecosystem,
        name: impl Into<String>,
        version: Option<String>,
        platform: Platform,
        architecture: Architecture,
        backend: Backend,
        abi: Abi,
        installation_path: Option<String>,
        manager: Option<String>,
        ownership: Ownership,
        verification_status: VerificationStatus,
        provenance: Option<Provenance>,
        capabilities: Vec<String>,
    ) -> Self {
        let name = name.into();
        let resource_id = ResourceId::new(
            &ecosystem,
            &backend,
            &platform,
            &architecture,
            &abi,
            &resource_kind,
            &name,
            version.as_deref(),
            installation_path.as_deref(),
        );
        Self {
            resource_id,
            resource_kind,
            ecosystem,
            name,
            version,
            platform,
            architecture,
            backend,
            abi,
            installation_path,
            manager,
            ownership,
            verification_status,
            provenance,
            capabilities,
            created_at: None,
            last_verified_at: None,
            storage_profile: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_resource_id_same_inputs() {
        let id1 = ResourceId::new(
            &Ecosystem::Rust,
            &Backend::Windows,
            &Platform::Windows,
            &Architecture::X86_64,
            &Abi::Gnu,
            &ResourceKind::Compiler,
            "rustc",
            Some("1.96.0"),
            Some("E:\\Workspace\\Active\\ULVO\\vault\\runtimes\\rust\\bin\\rustc.exe"),
        );
        let id2 = ResourceId::new(
            &Ecosystem::Rust,
            &Backend::Windows,
            &Platform::Windows,
            &Architecture::X86_64,
            &Abi::Gnu,
            &ResourceKind::Compiler,
            "rustc",
            Some("1.96.0"),
            Some("e:/workspace/active/ulvo/vault/runtimes/rust/bin/rustc.exe"),
        );
        assert_eq!(id1, id2, "Windows paths must normalize to identical resource IDs regardless of slashes/case");
    }

    #[test]
    fn backend_separation_prevents_collision() {
        let win = ResourceId::new(
            &Ecosystem::Rust,
            &Backend::Windows,
            &Platform::Windows,
            &Architecture::X86_64,
            &Abi::Gnu,
            &ResourceKind::Compiler,
            "rustc",
            Some("1.96.0"),
            Some("C:/rust/rustc.exe"),
        );
        let wsl = ResourceId::new(
            &Ecosystem::Rust,
            &Backend::Wsl,
            &Platform::Linux,
            &Architecture::X86_64,
            &Abi::Gnu,
            &ResourceKind::Compiler,
            "rustc",
            Some("1.96.0"),
            Some("/usr/bin/rustc"),
        );
        assert_ne!(win, wsl, "Windows and WSL resources must not collide");
    }

    #[test]
    fn architecture_separation_prevents_collision() {
        let x64 = ResourceId::new(
            &Ecosystem::Rust,
            &Backend::Windows,
            &Platform::Windows,
            &Architecture::X86_64,
            &Abi::Gnu,
            &ResourceKind::Compiler,
            "rustc",
            Some("1.96.0"),
            None,
        );
        let aarch64 = ResourceId::new(
            &Ecosystem::Rust,
            &Backend::Windows,
            &Platform::Windows,
            &Architecture::Aarch64,
            &Abi::Gnu,
            &ResourceKind::Compiler,
            "rustc",
            Some("1.96.0"),
            None,
        );
        assert_ne!(x64, aarch64, "x86_64 and Aarch64 must have distinct IDs");
    }

    #[test]
    fn abi_separation_prevents_collision() {
        let gnu = ResourceId::new(
            &Ecosystem::Rust,
            &Backend::Windows,
            &Platform::Windows,
            &Architecture::X86_64,
            &Abi::Gnu,
            &ResourceKind::Compiler,
            "rustc",
            Some("1.96.0"),
            None,
        );
        let msvc = ResourceId::new(
            &Ecosystem::Rust,
            &Backend::Windows,
            &Platform::Windows,
            &Architecture::X86_64,
            &Abi::Msvc,
            &ResourceKind::Compiler,
            "rustc",
            Some("1.96.0"),
            None,
        );
        assert_ne!(gnu, msvc, "GNU and MSVC ABIs must have distinct IDs");
    }

    #[test]
    fn linux_paths_preserve_casing() {
        let norm1 = normalize_path_for_platform("/opt/MyTools/bin", &Platform::Linux);
        let norm2 = normalize_path_for_platform("/opt/mytools/bin", &Platform::Linux);
        assert_ne!(norm1, norm2, "Linux path normalization must preserve case");
    }

    #[test]
    fn unified_resource_record_serialization_and_defaults() {
        let mut rec = UnifiedResourceRecord::new("torch==2.6.0+cu124", "uv", true);
        rec.content_hash = Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into());
        rec.ntfs_volume_serial = Some(0x12345678);
        rec.ntfs_file_index = Some(0x9abcdef0);
        rec.hardlink_count = 2;
        rec.physical_size_bytes = 4096;
        rec.consumers.push("CrossModalLab".into());
        rec.offline_requirement = true;

        let json = serde_json::to_string(&rec).unwrap();
        let deserialized: UnifiedResourceRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(rec, deserialized);
        assert!(deserialized.is_immutable);
        assert_eq!(deserialized.manager_ownership, "uv");
        assert_eq!(deserialized.consumers, vec!["CrossModalLab".to_string()]);
    }

    #[test]
    fn canonical_resource_record_12_attributes_serialization() {
        let mut can = CanonicalResourceRecord::new(
            "ulvo::python::3.11.9#win64",
            "uv",
            Backend::Windows,
            Architecture::X86_64,
            Abi::None,
        );
        can.version = Some("3.11.9".into());
        can.content_hash = Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into());
        can.physical_identity = Some(PhysicalFileIdentity {
            volume_serial: 0x83574700,
            file_index: 0x000a0000000512d4,
            hardlink_count: 5,
            physical_allocated_bytes: 32768,
            logical_bytes: 28450,
        });
        can.registered_consumers.push("E:\\Workspace\\Active\\CrossModalLab".into());
        can.registered_consumers.push("E:\\Workspace\\Active\\ULVO\\vault\\environments\\managed\\dev".into());
        can.active_leases.push("lease::session::20261109_163359".into());
        can.offline_retention = OfflineRetentionRequirement::CriticalOffline;
        can.reclamation_policy = ReclamationPolicy::ImmutablePermanent;

        let json = serde_json::to_string_pretty(&can).unwrap();
        let de: CanonicalResourceRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(can, de);
        assert_eq!(de.resource_id, "ulvo::python::3.11.9#win64");
        assert_eq!(de.reclamation_policy, ReclamationPolicy::ImmutablePermanent);
        assert_eq!(de.registered_consumers.len(), 2);
        assert_eq!(de.physical_identity.unwrap().hardlink_count, 5);
    }
}
