use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EnvironmentLifecycleState {
    Defined,
    Resolved,
    Materializing,
    Ready,
    Executing,
    Released,
    Reclaimable,
    Reclaimed,
    Failed,
    FailedReclamation,
}

impl std::fmt::Display for EnvironmentLifecycleState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Defined => write!(f, "DEFINED"),
            Self::Resolved => write!(f, "RESOLVED"),
            Self::Materializing => write!(f, "MATERIALIZING"),
            Self::Ready => write!(f, "READY"),
            Self::Executing => write!(f, "EXECUTING"),
            Self::Released => write!(f, "RELEASED"),
            Self::Reclaimable => write!(f, "RECLAIMABLE"),
            Self::Reclaimed => write!(f, "RECLAIMED"),
            Self::Failed => write!(f, "FAILED"),
            Self::FailedReclamation => write!(f, "FAILED_RECLAMATION"),
        }
    }
}

impl EnvironmentLifecycleState {
    pub fn is_reclaimable(&self) -> bool {
        matches!(self, Self::Released | Self::Reclaimable | Self::Failed | Self::FailedReclamation)
    }

    pub fn can_transition_to(&self, next: EnvironmentLifecycleState) -> bool {
        use EnvironmentLifecycleState::*;
        match (self, next) {
            (Defined, Resolved) => true,
            (Defined, Failed) => true,
            (Resolved, Materializing) => true,
            (Resolved, Failed) => true,
            (Materializing, Ready) => true,
            (Materializing, Failed) => true,
            (Ready, Executing) => true,
            (Ready, Released) => true,
            (Ready, Reclaimable) => true,
            (Executing, Released) => true,
            (Executing, Failed) => true,
            (Executing, FailedReclamation) => true,
            (Released, Executing) => true,
            (Released, Reclaimable) => true,
            (Released, Reclaimed) => true,
            (Reclaimable, Reclaimed) => true,
            (Reclaimable, Executing) => true,
            (Reclaimable, FailedReclamation) => true,
            (Failed, Reclaimed) => true,
            (Failed, Materializing) => true,
            (FailedReclamation, Reclaimed) => true,
            (FailedReclamation, Materializing) => true,
            (FailedReclamation, Executing) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProcessLiveness {
    Alive,
    Terminated,
    Unknown,
}

impl ProcessLiveness {
    pub fn is_alive(&self) -> bool {
        matches!(self, Self::Alive)
    }

    pub fn blocks_reclamation(&self) -> bool {
        matches!(self, Self::Alive | Self::Unknown)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LeasedProcess {
    pub pid: u32,
    #[serde(default)]
    pub process_creation_time: Option<u64>,
    pub owner_token: String,
    pub registered_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DependencyManifestFingerprint {
    pub relative_path: String,
    pub content_sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnvironmentSpecification {
    pub project_canonical_path: String,
    pub runtime_ecosystem: String,
    pub runtime_constraint: String,
    pub runtime_resolved_path: String,
    pub package_manager: String,
    pub manifest_hash: String,
    pub dependency_manifests: Vec<DependencyManifestFingerprint>,
    pub platform: String,
    pub architecture: String,
    #[serde(default)]
    pub abi: Option<String>,
    #[serde(default)]
    pub build_variant: Option<String>,
    #[serde(default)]
    pub extras: Vec<String>,
    #[serde(default)]
    pub dependency_groups: Vec<String>,
    #[serde(default)]
    pub install_project: bool,
    #[serde(default)]
    pub portable_spec_hash: String,
}

pub const EPHEMERAL_OWNERSHIP_SENTINEL: &str = "ulvo-managed-ephemeral-environment-v1";

fn default_schema_version_1() -> u32 {
    1
}

pub fn canonical_paths_equal(p1: &str, p2: &str) -> bool {
    let clean1 = p1.trim_start_matches(r"\\?\").trim_end_matches(['\\', '/']).replace('/', "\\");
    let clean2 = p2.trim_start_matches(r"\\?\").trim_end_matches(['\\', '/']).replace('/', "\\");
    if clean1.eq_ignore_ascii_case(&clean2) {
        return true;
    }
    let lower1 = clean1.to_lowercase();
    let lower2 = clean2.to_lowercase();
    lower1.ends_with(&format!("\\{lower2}")) || lower2.ends_with(&format!("\\{lower1}"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnvironmentOwnershipRecord {
    pub sentinel: String,
    #[serde(default = "default_schema_version_1")]
    pub schema_version: u32,
    pub environment_id: String,
    pub project_canonical_path: String,
    pub vault_root: String,
    #[serde(default)]
    pub specification_hash: String,
    pub created_by_pid: u32,
    pub created_at_unix: u64,
}

impl EnvironmentOwnershipRecord {
    pub fn new(
        environment_id: String,
        project_canonical_path: String,
        vault_root: String,
        specification_hash: String,
        created_by_pid: u32,
        created_at_unix: u64,
    ) -> Self {
        Self {
            sentinel: EPHEMERAL_OWNERSHIP_SENTINEL.to_string(),
            schema_version: 1,
            environment_id,
            project_canonical_path,
            vault_root,
            specification_hash,
            created_by_pid,
            created_at_unix,
        }
    }

    pub fn validate(
        &self,
        expected_project_canonical: &str,
        expected_vault_root: &str,
        expected_env_id: &str,
    ) -> Result<(), String> {
        if self.sentinel != EPHEMERAL_OWNERSHIP_SENTINEL {
            return Err(format!(
                "ownership sentinel mismatch (expected '{}', got '{}')",
                EPHEMERAL_OWNERSHIP_SENTINEL, self.sentinel
            ));
        }
        if self.schema_version != 1 {
            return Err(format!(
                "unsupported ownership record schema version: {}",
                self.schema_version
            ));
        }
        if !canonical_paths_equal(&self.project_canonical_path, expected_project_canonical) {
            return Err(format!(
                "ownership project path mismatch: recorded '{}' != expected '{}'",
                self.project_canonical_path, expected_project_canonical
            ));
        }
        if !canonical_paths_equal(&self.vault_root, expected_vault_root) {
            return Err(format!(
                "ownership vault root mismatch: recorded '{}' != expected '{}'",
                self.vault_root, expected_vault_root
            ));
        }
        if self.environment_id != expected_env_id {
            return Err(format!(
                "ownership environment_id mismatch: recorded '{}' != expected '{}'",
                self.environment_id, expected_env_id
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentLease {
    pub lease_id: String,
    pub environment_id: String,
    pub project_path: String,
    pub environment_path: String,
    pub state: EnvironmentLifecycleState,
    pub active_pids: Vec<u32>,
    #[serde(default)]
    pub leased_processes: Vec<LeasedProcess>,
    pub created_at_unix: u64,
    pub updated_at_unix: u64,
    pub lease_timeout_seconds: u64,
    pub owner_token: String,
    pub python_version: Option<String>,
    #[serde(default)]
    pub specification_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub name: String,
    pub passed: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDoctorReport {
    pub schema_version: u32,
    pub project_path: String,
    pub manifest_valid: bool,
    pub uv_available: bool,
    pub uv_version: Option<String>,
    pub runtime_requested: Option<String>,
    pub runtime_resolved: Option<String>,
    pub runtime_available: bool,
    pub dependencies_resolvable: bool,
    pub environment_state: EnvironmentLifecycleState,
    pub active_processes: usize,
    pub checks: Vec<DoctorCheck>,
    #[serde(default)]
    pub connector: Option<crate::manifest::ConnectorContract>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectResolveReport {
    pub schema_version: u32,
    pub project_path: String,
    pub project_name: String,
    pub runtime_requested: String,
    pub runtime_resolved: String,
    pub package_manager: String,
    pub requirement_files: Vec<String>,
    pub environment_target_path: String,
    #[serde(default)]
    pub specification_hash: String,
    pub state: EnvironmentLifecycleState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentStatusReport {
    pub schema_version: u32,
    pub project_path: String,
    pub environment_id: String,
    pub environment_path: String,
    pub state: EnvironmentLifecycleState,
    pub is_materialized: bool,
    pub active_pids: Vec<u32>,
    #[serde(default)]
    pub leased_processes: Vec<LeasedProcess>,
    pub is_quiescent: bool,
    pub can_reclaim: bool,
    pub python_executable: Option<String>,
    pub python_version: Option<String>,
    #[serde(default)]
    pub specification_hash: Option<String>,
    #[serde(default)]
    pub connector: Option<crate::manifest::ConnectorContract>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentReclaimReport {
    pub schema_version: u32,
    pub project_path: String,
    pub environment_id: String,
    pub environment_path: String,
    pub reclaimed: bool,
    pub bytes_reclaimed: u64,
    #[serde(default)]
    pub physical_bytes_reclaimed: u64,
    #[serde(default)]
    pub volume_free_bytes_delta: Option<i64>,
    #[serde(default)]
    pub file_count_reclaimed: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultEnvironmentAuditItem {
    pub environment_id: String,
    pub environment_path: String,
    pub project_path: Option<String>,
    pub specification_hash: Option<String>,
    pub state: EnvironmentLifecycleState,
    pub is_materialized: bool,
    pub is_quiescent: bool,
    pub can_reclaim: bool,
    pub is_aborted_materialization: bool,
    pub active_pids: Vec<u32>,
    pub logical_bytes: u64,
    pub physical_bytes: u64,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultEnvironmentsAuditReport {
    pub schema_version: u32,
    pub vault_environments_dir: String,
    pub total_environments: usize,
    pub active_environments: usize,
    pub reclaimable_environments: usize,
    pub aborted_environments: usize,
    pub unknown_environments: usize,
    pub total_logical_bytes: u64,
    pub total_physical_bytes: u64,
    pub items: Vec<VaultEnvironmentAuditItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultEnvironmentsGcReport {
    pub schema_version: u32,
    pub vault_environments_dir: String,
    pub total_scanned: usize,
    pub reclaimed_count: usize,
    pub blocked_active_count: usize,
    pub preserved_unknown_count: usize,
    pub physical_bytes_reclaimed: u64,
    pub volume_free_bytes_delta: Option<i64>,
    pub reclaimed_items: Vec<EnvironmentReclaimReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CleanupVerdict {
    ReclaimedSuccess,
    RetainedByPolicy,
    RetainedByFlag,
    FailedReclamation { reason: String },
    SkippedActiveLeases,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunExecutionResult {
    pub schema_version: u32,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub cleanup_verdict: CleanupVerdict,
    pub residual_environment_path: Option<String>,
    pub active_lease_state: EnvironmentLifecycleState,
    pub physical_storage_delta_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portable_spec_hash: Option<String>,
}

pub const NATIVE_EXECUTION_RECEIPT_SCHEMA: &str = "ulvo.execution_receipt.v1";
pub const PORTABLE_RESOURCE_MAP_SCHEMA: &str = "ulvo.resource_map.v1";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SessionStatus {
    Materializing,
    Active,
    Closed,
    FailedReclamation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub schema_version: u32,
    pub session_id: String,
    pub instance_id: String,
    pub project_root: String,
    pub project_name: String,
    pub spec_hash: String,
    pub portable_spec_hash: String,
    pub runtime_executable: String,
    pub materialized_path: String,
    pub scratch_root: String,
    pub owner_pid: u32,
    pub owner_pid_creation_time: Option<u64>,
    pub created_at_unix: u64,
    pub updated_at_unix: u64,
    pub status: SessionStatus,
    pub command_count: u64,
    pub materialization_ms: u64,
    #[serde(default)]
    pub resolved_resources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionCloseReport {
    pub schema_version: u32,
    pub session_id: String,
    pub instance_id: String,
    pub materialized_path: String,
    pub cleanup_verdict: CleanupVerdict,
    pub cleanup_ms: u64,
    pub retained_instances: Vec<String>,
    pub retention_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableResourceMap {
    pub schema_version: String,
    pub portable_spec_hash: String,
    pub ecosystem: String,
    pub runtime_constraint: String,
    pub package_manager: String,
    pub platform: String,
    pub architecture: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_variant: Option<String>,
    #[serde(default)]
    pub extras: Vec<String>,
    #[serde(default)]
    pub dependency_groups: Vec<String>,
    #[serde(default)]
    pub install_project: bool,
    pub manifest_hash: String,
    pub dependency_manifests: Vec<DependencyManifestFingerprint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeExecutionReceipt {
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<String>,
    pub session_id: String,
    pub instance_id: String,
    pub project_id: String,
    pub spec_hash: String,
    pub portable_spec_hash: String,
    pub resolved_resources: Vec<String>,
    pub materialized_path: String,
    pub runtime_executable: String,
    pub native_exit_code: i32,
    pub duration_ms: u64,
    pub materialization_ms: u64,
    pub execution_ms: u64,
    pub cleanup_ms: u64,
    pub timed_out: bool,
    pub lease_state: EnvironmentLifecycleState,
    pub cleanup_verdict: CleanupVerdict,
    pub retained_resources: Vec<String>,
    pub retained_instances: Vec<String>,
    pub retention_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CacheClassification {
    Essential,
    Reclaimable,
    Ephemeral,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageManagerCacheStats {
    pub name: String,
    pub cache_path: String,
    pub physical_bytes: u64,
    pub file_count: usize,
    pub classification: CacheClassification,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageCacheStatusReport {
    pub schema_version: u32,
    pub vault_packages_dir: String,
    pub total_physical_bytes: u64,
    pub total_files: usize,
    pub package_managers: Vec<PackageManagerCacheStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageCachePruneReport {
    pub schema_version: u32,
    pub vault_packages_dir: String,
    pub unreferenced_archives_found: usize,
    pub unreferenced_archives_reclaimed: usize,
    pub physical_bytes_reclaimed: u64,
    pub volume_free_bytes_delta: Option<i64>,
    pub is_dry_run: bool,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageCacheGcReport {
    pub schema_version: u32,
    pub vault_packages_dir: String,
    pub target_budget_bytes: Option<u64>,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub physical_bytes_reclaimed: u64,
    pub volume_free_bytes_delta: Option<i64>,
    pub is_dry_run: bool,
    pub reclaimed_packages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CacheResourceClass {
    UlvoOwnedDisposable,
    UlvoOwnedShared,
    ActiveEnvironment,
    ExternalPackageManager,
    BuildIntermediate,
    LogsAndDiagnostics,
    RecoveryAndRollback,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheEntryInfo {
    pub name: String,
    pub path: String,
    pub resource_class: CacheResourceClass,
    pub logical_bytes: u64,
    pub physical_bytes: u64,
    pub file_count: usize,
    pub active_references: usize,
    pub is_disposable: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheListReport {
    pub schema_version: u32,
    pub vault_root: String,
    pub total_logical_bytes: u64,
    pub total_physical_bytes: u64,
    pub disposable_physical_bytes: u64,
    pub entries: Vec<CacheEntryInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpectedFileIdentity {
    pub relative_path: String,
    pub file_index: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_serial_number: Option<u64>,
    pub size_bytes: u64,
    pub link_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheCleanupCandidate {
    pub relative_path: String,
    pub full_path: String,
    pub category: String,
    pub ownership_proof: String,
    pub logical_bytes: u64,
    pub physical_bytes: u64,
    pub file_count: usize,
    pub offline_impact: String,
    pub expected_identities: Vec<ExpectedFileIdentity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheCleanupPlan {
    pub schema_version: u32,
    pub plan_id: String,
    pub created_at_unix: u64,
    pub expires_at_unix: u64,
    pub vault_root: String,
    pub target_scope: String,
    pub candidates: Vec<CacheCleanupCandidate>,
    pub total_candidates: usize,
    pub estimated_physical_bytes: u64,
    pub estimated_logical_bytes: u64,
    pub offline_impact_summary: String,
    pub required_permissions: String,
    pub rollback_limitations: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hmac_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkippedResource {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupReceipt {
    pub schema_version: u32,
    pub operation_id: String,
    pub plan_id: String,
    pub started_at_unix: u64,
    pub completed_at_unix: u64,
    pub duration_ms: u64,
    pub resources_selected: usize,
    pub resources_removed: usize,
    pub resources_skipped: Vec<SkippedResource>,
    pub estimated_physical_bytes: u64,
    pub actual_physical_bytes_reclaimed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlinked_allocated_bytes: Option<u64>,
    pub volume_free_bytes_before: Option<u64>,
    pub volume_free_bytes_after: Option<u64>,
    pub volume_free_bytes_delta: Option<i64>,
    pub remaining_candidates_count: usize,
    pub exit_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_sha256: Option<String>,
}


#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApprovedReclamationTarget {
    pub environment_id: String,
    pub environment_path: String,
    #[serde(default)]
    pub expected_project_path: Option<String>,
    #[serde(default)]
    pub expected_specification_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApprovedReclamationPlan {
    #[serde(default = "default_schema_version_1")]
    pub schema_version: u32,
    pub plan_id: String,
    pub vault_root: String,
    pub created_at_unix: u64,
    #[serde(default)]
    pub approved_by: Option<String>,
    #[serde(default)]
    pub approval_scope: Option<String>,
    pub approved_targets: Vec<ApprovedReclamationTarget>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlanReclamationStatus {
    Reclaimed,
    WouldReclaim,
    Blocked,
    SkippedMissing,
}

impl std::fmt::Display for PlanReclamationStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reclaimed => write!(f, "RECLAIMED"),
            Self::WouldReclaim => write!(f, "WOULD_RECLAIM"),
            Self::Blocked => write!(f, "BLOCKED"),
            Self::SkippedMissing => write!(f, "SKIPPED_MISSING"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanReclamationJournalEntry {
    pub environment_id: String,
    pub environment_path: String,
    pub status: PlanReclamationStatus,
    pub reason: String,
    pub allocated_bytes_reclaimed: u64,
    pub logical_bytes_reclaimed: u64,
    pub file_count_reclaimed: usize,
    pub started_at_unix: u64,
    pub finished_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanReclamationJournal {
    pub schema_version: u32,
    pub plan_id: String,
    pub computed_plan_id: String,
    pub dry_run: bool,
    pub vault_root: String,
    pub total_approved: usize,
    pub reclaimed_count: usize,
    pub would_reclaim_count: usize,
    pub blocked_count: usize,
    pub skipped_missing_count: usize,
    pub total_allocated_bytes_reclaimed: u64,
    pub total_logical_bytes_reclaimed: u64,
    pub total_files_reclaimed: usize,
    pub volume_free_bytes_delta: Option<i64>,
    pub entries: Vec<PlanReclamationJournalEntry>,
    pub journal_path: Option<String>,
}


/// Explicit retention classes (Classes A-H) for autonomous resource governance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionClass {
    /// Class A: Active leased resources - never evict while an authorized consumer remains active.
    ActiveLeased,
    /// Class B: Required canonical resources - retain for registered projects or offline reconstruction.
    RequiredCanonical,
    /// Class C: Reusable cold resources - eligible for policy-based eviction only when ownership,
    /// inactivity, reconstructibility, and zero active hardlinks/references are established.
    ReusableCold,
    /// Class D: Disposable execution resources - automatically reclaim after final consumer releases lease.
    DisposableExecution,
    /// Class E: Incomplete acquisitions - automatically reclaim when owner PID is dead and ownership verified.
    IncompleteAcquisition,
    /// Class F: Disposable generated build outputs - reclaim only if ULVO owns build context & outputs preserved.
    DisposableBuildOutput,
    /// Class G: Persistent project data - never automatically delete.
    PersistentProjectData,
    /// Class H: Unknown or protected resources - fail closed and preserve.
    UnknownOrProtected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    #[default]
    Auto,
    RuntimeOnly,
    DependencyDependent,
    Build,
    InteractiveSession,
    PersistentApp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaintenanceTrigger {
    AgentStartup,
    SessionCreate,
    SessionComplete,
    FinalLeaseRelease,
    PackageAcquisitionComplete,
    PackageAcquisitionFailed,
    AgentShutdown,
    Periodic,
    StoragePressure,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageBudgetPolicy {
    pub schema_version: u32,
    pub logical_warn_gb: f64,
    pub logical_pressure_gb: f64,
    pub min_free_c_gb: f64,
    pub min_free_e_gb: f64,
    pub cold_retention_days: u64,
    pub disposable_session_retention_secs: u64,
    pub max_temp_allocation_gb: f64,
    pub max_receipt_files: usize,
    #[serde(default)]
    pub pinned_resources: Vec<String>,
    #[serde(default)]
    pub protected_paths: Vec<String>,
    #[serde(default)]
    pub hard_min_free_bytes: Option<u64>,
}

impl Default for StorageBudgetPolicy {
    fn default() -> Self {
        Self {
            schema_version: 1,
            logical_warn_gb: 40.0,
            logical_pressure_gb: 45.0,
            min_free_c_gb: 15.0,
            min_free_e_gb: 15.0,
            cold_retention_days: 30,
            disposable_session_retention_secs: 0,
            max_temp_allocation_gb: 5.0,
            max_receipt_files: 200,
            pinned_resources: Vec::new(),
            protected_paths: Vec::new(),
            hard_min_free_bytes: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreMaterializationEstimate {
    pub estimated_bytes: u64,
    pub exact_bytes_known: bool,
    pub safety_reserve_bytes: u64,
    pub required_free_bytes: u64,
    pub available_free_bytes: u64,
    pub breakdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenanceDecisionRecord {
    pub path: String,
    pub retention_class: RetentionClass,
    pub action: String,
    pub reason: String,
    pub physical_bytes: u64,
    pub logical_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenanceReport {
    pub schema_version: u32,
    pub trigger: MaintenanceTrigger,
    pub dry_run: bool,
    pub throttled: bool,
    pub started_at_unix: u64,
    pub duration_ms: u64,
    pub reclaimed_sessions: usize,
    pub reclaimed_incomplete: usize,
    pub reclaimed_cold_entries: usize,
    pub reclaimed_build_contexts: usize,
    pub pruned_receipts: usize,
    pub physical_bytes_reclaimed: u64,
    pub logical_bytes_reclaimed: u64,
    pub vault_free_bytes_before: Option<u64>,
    pub vault_free_bytes_after: Option<u64>,
    pub budget_conflict: Option<String>,
    pub decisions: Vec<MaintenanceDecisionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildOwnershipRecord {
    pub schema_version: u32,
    pub sentinel: String,
    pub build_id: String,
    pub project_root: String,
    pub owner_pid: u32,
    pub created_at_unix: u64,
    pub pinned: bool,
    pub required_outputs_preserved: bool,
}


#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReclamationPlanKind {
    Environments,
    CachePrune,
    CacheGc,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReclamationPlanCandidate {
    pub resource_id: String,
    pub resource_path: String,
    pub resource_kind: String,
    pub retention_class: String,
    pub physical_bytes: u64,
    pub file_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_project_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_specification_hash: Option<String>,
    #[serde(default)]
    pub is_aborted_materialization: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReclamationPreviewPlan {
    pub schema_version: u32,
    pub plan_id: String,
    pub kind: ReclamationPlanKind,
    pub vault_root: String,
    pub created_at_unix: u64,
    pub expires_at_unix: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_gb: Option<f64>,
    pub total_candidates: usize,
    pub total_reclaimable_bytes: u64,
    pub candidates: Vec<ReclamationPlanCandidate>,
    pub blocked_or_protected_count: usize,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReclamationTargetOutcomeStatus {
    Reclaimed,
    SkippedMissing,
    BlockedActive,
    BlockedProtected,
    BlockedBoundaryOrLink,
    BlockedOwnershipMismatch,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReclamationTargetReceipt {
    pub resource_id: String,
    pub resource_path: String,
    pub status: ReclamationTargetOutcomeStatus,
    pub bytes_reclaimed: u64,
    pub file_count_reclaimed: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReclamationApplyReceipt {
    pub schema_version: u32,
    pub plan_id: String,
    pub kind: ReclamationPlanKind,
    pub vault_root: String,
    pub applied_at_unix: u64,
    pub approved_candidate_count: usize,
    pub reclaimed_count: usize,
    pub skipped_or_blocked_count: usize,
    pub physical_bytes_reclaimed: u64,
    pub volume_free_bytes_delta: Option<i64>,
    pub results: Vec<ReclamationTargetReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_path: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lifecycle_state_transitions() {
        use EnvironmentLifecycleState::*;
        assert!(Defined.can_transition_to(Resolved));
        assert!(Resolved.can_transition_to(Materializing));
        assert!(Materializing.can_transition_to(Ready));
        assert!(Ready.can_transition_to(Executing));
        assert!(Executing.can_transition_to(Released));
        assert!(Released.can_transition_to(Reclaimable));
        assert!(Reclaimable.can_transition_to(Reclaimed));

        // Invalid transitions
        assert!(!Defined.can_transition_to(Executing));
        assert!(!Materializing.can_transition_to(Reclaimed));
        assert!(!Reclaimed.can_transition_to(Executing));
    }

    #[test]
    fn test_lifecycle_reclaimability() {
        assert!(EnvironmentLifecycleState::Released.is_reclaimable());
        assert!(EnvironmentLifecycleState::Reclaimable.is_reclaimable());
        assert!(EnvironmentLifecycleState::Failed.is_reclaimable());
        assert!(!EnvironmentLifecycleState::Executing.is_reclaimable());
        assert!(!EnvironmentLifecycleState::Materializing.is_reclaimable());
        assert!(!EnvironmentLifecycleState::Ready.is_reclaimable());
    }

    #[test]
    fn test_ownership_record_validation() {
        let record = EnvironmentOwnershipRecord::new(
            "env_12345".into(),
            r"E:\Workspace\Active\NexusNode\server".into(),
            r"E:\Workspace\Active\ULVO\vault".into(),
            "abcdef1234567890".into(),
            100,
            123456789,
        );

        // Success matching
        assert!(record.validate(
            r"\\?\E:\Workspace\Active\NexusNode\server",
            r"E:\Workspace\Active\ULVO\vault\",
            "env_12345",
        ).is_ok());

        // Project mismatch
        assert!(record.validate(
            r"E:\Workspace\Active\OtherProject",
            r"E:\Workspace\Active\ULVO\vault",
            "env_12345",
        ).is_err());

        // Vault mismatch
        assert!(record.validate(
            r"E:\Workspace\Active\NexusNode\server",
            r"C:\OtherVault",
            "env_12345",
        ).is_err());

        // Environment ID mismatch
        assert!(record.validate(
            r"E:\Workspace\Active\NexusNode\server",
            r"E:\Workspace\Active\ULVO\vault",
            "env_different",
        ).is_err());
    }

    #[test]
    fn test_process_liveness() {
        assert!(ProcessLiveness::Alive.is_alive());
        assert!(!ProcessLiveness::Terminated.is_alive());
        assert!(!ProcessLiveness::Unknown.is_alive());

        assert!(ProcessLiveness::Alive.blocks_reclamation());
        assert!(ProcessLiveness::Unknown.blocks_reclamation());
        assert!(!ProcessLiveness::Terminated.blocks_reclamation());
    }
}
