use std::collections::BTreeMap;
use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use crate::cas::Sha256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleResourceKind {
    Runtime,
    Jdk,
    Compiler,
    Toolchain,
    Package,
    CliTool,
}

impl LifecycleResourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Runtime => "runtime",
            Self::Jdk => "jdk",
            Self::Compiler => "compiler",
            Self::Toolchain => "toolchain",
            Self::Package => "package",
            Self::CliTool => "cli_tool",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResourceOwnership {
    UlvoManaged,
    ExternalScoop,
    ExternalWinget,
    ExternalSystem,
    ExternalProject,
    ExternalToolchainManager,
    Unknown,
}

impl ResourceOwnership {
    pub fn is_ulvo_managed(&self) -> bool {
        matches!(self, Self::UlvoManaged)
    }

    pub fn as_code(&self) -> &'static str {
        match self {
            Self::UlvoManaged => "ULVO_MANAGED",
            Self::ExternalScoop => "EXTERNAL_SCOOP",
            Self::ExternalWinget => "EXTERNAL_WINGET",
            Self::ExternalSystem => "EXTERNAL_SYSTEM",
            Self::ExternalProject => "EXTERNAL_PROJECT",
            Self::ExternalToolchainManager => "EXTERNAL_TOOLCHAIN_MANAGER",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionSupport {
    FullManaged,
    DiscoveryOnly,
    ExternalOnly,
}

fn sanitize_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.trim().chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "default".to_string()
    } else {
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CanonicalIdentity {
    pub ecosystem: String,
    pub resource_kind: LifecycleResourceKind,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub platform: String,
    pub arch: String,
    pub abi: String,
    pub variant: String,
}

impl CanonicalIdentity {
    pub fn normalized(&self) -> Self {
        Self {
            ecosystem: sanitize_segment(&self.ecosystem),
            resource_kind: self.resource_kind,
            name: sanitize_segment(&self.name),
            vendor: sanitize_segment(&self.vendor),
            version: sanitize_segment(&self.version),
            platform: sanitize_segment(&self.platform),
            arch: sanitize_segment(&self.arch),
            abi: sanitize_segment(&self.abi),
            variant: sanitize_segment(&self.variant),
        }
    }

    /// Deterministic canonical resource ID distinguishing ecosystem, name, vendor, version, platform, arch, abi, and variant.
    pub fn canonical_id(&self) -> String {
        let n = self.normalized();
        format!(
            "{}:{}@{}:{}:{}-{}:{}:{}",
            n.ecosystem, n.name, n.vendor, n.version, n.platform, n.arch, n.abi, n.variant
        )
    }

    /// Collision-free relative vault path under `<vault>/resources/`.
    pub fn vault_rel_path(&self) -> PathBuf {
        let n = self.normalized();
        let target_triple = format!("{}-{}-{}-{}", n.platform, n.arch, n.abi, n.variant);
        PathBuf::from("resources")
            .join(&n.ecosystem)
            .join(&n.name)
            .join(&n.vendor)
            .join(&n.version)
            .join(target_triple)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributionDescriptor {
    pub ecosystem: String,
    pub name: String,
    pub vendor: String,
    pub display_name: String,
    pub resource_kind: LifecycleResourceKind,
    pub acquisition_support: AcquisitionSupport,
    pub license_name: String,
    pub license_gate_required: bool,
    pub official_homepage: String,
    pub notes: String,
    pub supported_versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedResourceRecord {
    pub canonical_id: String,
    pub identity: CanonicalIdentity,
    pub ownership: ResourceOwnership,
    pub install_path: String,
    pub executable_path: Option<String>,
    pub verified: bool,
    pub verification_output: Option<String>,
    pub archive_sha256: Option<String>,
    pub size_bytes: u64,
    pub acquired_at_utc: String,
    pub provenance_url: Option<String>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionScope {
    ExplicitOverride,
    ProjectBinding,
    ProjectCompatibility,
    UlvoGlobalDefault,
    Fallback,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectionResolution {
    pub ecosystem: String,
    pub project_path: Option<String>,
    pub selected_canonical_id: Option<String>,
    pub selected_record: Option<ManagedResourceRecord>,
    pub scope: Option<SelectionScope>,
    pub reason: String,
    pub candidates_evaluated: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectBindingEntry {
    pub ecosystem: String,
    pub canonical_id: String,
    pub bound_at_utc: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProjectResourceBindings {
    pub schema_version: u32,
    pub bindings: BTreeMap<String, ProjectBindingEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompatibilityItem {
    pub ecosystem: String,
    pub source_file: String,
    pub constraint: String,
    pub matched_canonical_ids: Vec<String>,
    pub compatible: bool,
    pub diagnostic: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompatibilityReport {
    pub project_path: String,
    pub items: Vec<CompatibilityItem>,
    pub all_compatible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceLeaseRecord {
    pub lease_id: String,
    pub canonical_id: String,
    pub holder_pid: u32,
    pub purpose: String,
    pub project_path: Option<String>,
    pub acquired_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceRemovePlan {
    pub schema_version: u32,
    pub plan_id: String,
    pub created_at_utc: String,
    pub canonical_id: String,
    pub target_path: String,
    pub ownership: ResourceOwnership,
    pub active_leases: Vec<String>,
    pub referencing_projects: Vec<String>,
    pub is_global_default: bool,
    pub allowed: bool,
    pub refusal_reasons: Vec<String>,
    pub reclaimable_bytes: u64,
    pub plan_hash: String,
}

impl ResourceRemovePlan {
    pub fn compute_plan_hash(&self) -> String {
        #[derive(Serialize)]
        struct CanonicalPayload<'a> {
            schema_version: u32,
            plan_id: &'a str,
            created_at_utc: &'a str,
            canonical_id: &'a str,
            target_path: &'a str,
            ownership: ResourceOwnership,
            active_leases: &'a [String],
            referencing_projects: &'a [String],
            is_global_default: bool,
            allowed: bool,
            refusal_reasons: &'a [String],
            reclaimable_bytes: u64,
        }
        let payload = CanonicalPayload {
            schema_version: self.schema_version,
            plan_id: &self.plan_id,
            created_at_utc: &self.created_at_utc,
            canonical_id: &self.canonical_id,
            target_path: &self.target_path,
            ownership: self.ownership,
            active_leases: &self.active_leases,
            referencing_projects: &self.referencing_projects,
            is_global_default: self.is_global_default,
            allowed: self.allowed,
            refusal_reasons: &self.refusal_reasons,
            reclaimable_bytes: self.reclaimable_bytes,
        };
        let bytes = serde_json::to_vec(&payload).unwrap_or_default();
        Sha256::digest(&bytes).to_string()
    }

    pub fn verify_plan_hash(&self) -> bool {
        !self.plan_hash.is_empty() && self.plan_hash == self.compute_plan_hash()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceRemoveResult {
    pub plan_id: String,
    pub canonical_id: String,
    pub removed: bool,
    pub reclaimed_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceUpdateResult {
    pub ecosystem: String,
    pub name: String,
    pub vendor: String,
    pub previous_canonical_id: Option<String>,
    pub new_canonical_id: String,
    pub previous_preserved: bool,
    pub default_switched: bool,
    pub project_binding_switched: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceRepairIssue {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub repairable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceRepairPlan {
    pub canonical_id: String,
    pub ownership: ResourceOwnership,
    pub healthy: bool,
    pub issues: Vec<ResourceRepairIssue>,
    pub proposed_actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceRepairResult {
    pub canonical_id: String,
    pub applied: bool,
    pub actions_taken: Vec<String>,
    pub healthy_after: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoexistenceGroup {
    pub ecosystem: String,
    pub name: String,
    pub distinct_identities: Vec<String>,
    pub distinct_vendors: Vec<String>,
    pub distinct_versions: Vec<String>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceStorageGovernanceReport {
    pub vault_root: String,
    pub managed_count: usize,
    pub external_count: usize,
    #[serde(default)]
    pub unique_merged_identities_count: usize,
    pub total_managed_bytes: u64,
    pub cas_download_cache_bytes: u64,
    pub staging_bytes: u64,
    pub exact_identity_duplicates: Vec<String>,
    #[serde(default)]
    pub duplicate_disk_directories: Vec<String>,
    pub coexistence_groups: Vec<CoexistenceGroup>,
    pub bytes_by_ecosystem: BTreeMap<String, u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_identity_distinguishes_version_vendor_and_variant() {
        let temurin_21 = CanonicalIdentity {
            ecosystem: "java".into(),
            resource_kind: LifecycleResourceKind::Jdk,
            name: "java".into(),
            vendor: "eclipse-temurin".into(),
            version: "21.0.6+7".into(),
            platform: "windows".into(),
            arch: "x86_64".into(),
            abi: "hotspot".into(),
            variant: "jdk".into(),
        };
        let corretto_21 = CanonicalIdentity {
            vendor: "amazon-corretto".into(),
            ..temurin_21.clone()
        };
        let torch_cpu = CanonicalIdentity {
            ecosystem: "python".into(),
            resource_kind: LifecycleResourceKind::Package,
            name: "torch".into(),
            vendor: "pypi".into(),
            version: "2.6.0".into(),
            platform: "windows".into(),
            arch: "x86_64".into(),
            abi: "cp312".into(),
            variant: "cpu".into(),
        };
        let torch_cu124 = CanonicalIdentity {
            variant: "cu124".into(),
            ..torch_cpu.clone()
        };
        assert_ne!(temurin_21.canonical_id(), corretto_21.canonical_id());
        assert_ne!(temurin_21.vault_rel_path(), corretto_21.vault_rel_path());
        assert_ne!(torch_cpu.canonical_id(), torch_cu124.canonical_id());
    }

    #[test]
    fn remove_plan_hash_detects_tampering() {
        let mut plan = ResourceRemovePlan {
            schema_version: 1,
            plan_id: "rm_1".into(),
            created_at_utc: "2026-12-12T00:00:00Z".into(),
            canonical_id: "python:python@python-build-standalone:3.11.11:windows-x86_64:msvc:default".into(),
            target_path: "E:\\vault\\resources\\python\\python\\python-build-standalone\\3.11.11\\windows-x86_64-msvc-default".into(),
            ownership: ResourceOwnership::UlvoManaged,
            active_leases: vec![],
            referencing_projects: vec![],
            is_global_default: false,
            allowed: true,
            refusal_reasons: vec![],
            reclaimable_bytes: 12345,
            plan_hash: String::new(),
        };
        plan.plan_hash = plan.compute_plan_hash();
        assert!(plan.verify_plan_hash());
        plan.target_path = "C:\\Windows\\System32".into();
        assert!(!plan.verify_plan_hash());
    }
}
