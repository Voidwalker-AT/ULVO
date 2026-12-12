use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use ulvo_core::lifecycle::{
    PackageCacheGcReport, PackageCachePruneReport, PackageCacheStatusReport, VaultEnvironmentsAuditReport,
};
use ulvo_discovery::project_lifecycle::ProjectOrchestrator;

const SAFETY_RESERVE_BYTES: u64 = 500_000_000;
const CACHE_FRESH_TTL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComprehensiveStorageReport {
    pub drive_letter: String,
    pub total_capacity_bytes: u64,
    pub available_free_bytes: u64,
    pub safety_reserve_bytes: u64,
    pub safety_floor_satisfied: bool,
    pub vault_physical_bytes: u64,
    pub package_cache_physical_bytes: u64,
    pub shared_store_physical_bytes: u64,
    pub ephemeral_env_physical_bytes: u64,
    pub cas_physical_bytes: u64,
    pub hardlink_sharing_ratio: f64,
    pub package_cache_status: PackageCacheStatusReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickStorageSummary {
    pub drive_letter: String,
    pub total_capacity_bytes: u64,
    pub available_free_bytes: u64,
    pub safety_reserve_bytes: u64,
    pub safety_floor_satisfied: bool,
    pub scan_in_progress: bool,
    pub is_stale: bool,
    pub cached_age_secs: Option<u64>,
    pub last_error: Option<String>,
    pub detailed_report: Option<ComprehensiveStorageReport>,
}

#[derive(Default)]
struct StorageScanState {
    cached: Option<(Instant, ComprehensiveStorageReport)>,
    scan_in_progress: bool,
    last_error: Option<String>,
    total_scans_started: u64,
}

struct ScanGuard {
    state: Arc<Mutex<StorageScanState>>,
}

impl Drop for ScanGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.scan_in_progress = false;
        }
    }
}

#[derive(Clone)]
pub struct StorageService {
    vault_root: PathBuf,
    state: Arc<Mutex<StorageScanState>>,
    cancel_flag: Arc<AtomicBool>,
}

impl StorageService {
    pub fn new<P: AsRef<Path>>(vault_root: P) -> Self {
        Self {
            vault_root: vault_root.as_ref().to_path_buf(),
            state: Arc::new(Mutex::new(StorageScanState::default())),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    fn drive_letter(&self) -> String {
        self.vault_root
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .unwrap_or_else(|| "E:".into())
    }

    pub fn get_quick_storage_summary(&self) -> Result<QuickStorageSummary, String> {
        let (free_bytes, total_capacity_bytes) = ulvo_adapters::get_disk_space_bytes(&self.vault_root)?;
        let safety_floor_satisfied = free_bytes > SAFETY_RESERVE_BYTES;
        let drive_letter = self.drive_letter();

        let (scan_in_progress, last_error, cached_age_secs, is_stale, detailed_report) =
            if let Ok(guard) = self.state.lock() {
                if let Some((cached_at, ref rep)) = guard.cached {
                    let elapsed = cached_at.elapsed();
                    let mut patched = rep.clone();
                    patched.available_free_bytes = free_bytes;
                    patched.total_capacity_bytes = total_capacity_bytes;
                    patched.safety_floor_satisfied = safety_floor_satisfied;
                    (
                        guard.scan_in_progress,
                        guard.last_error.clone(),
                        Some(elapsed.as_secs()),
                        elapsed >= CACHE_FRESH_TTL,
                        Some(patched),
                    )
                } else {
                    (guard.scan_in_progress, guard.last_error.clone(), None, true, None)
                }
            } else {
                (false, None, None, true, None)
            };

        Ok(QuickStorageSummary {
            drive_letter,
            total_capacity_bytes,
            available_free_bytes: free_bytes,
            safety_reserve_bytes: SAFETY_RESERVE_BYTES,
            safety_floor_satisfied,
            scan_in_progress,
            is_stale,
            cached_age_secs,
            last_error,
            detailed_report,
        })
    }

    pub fn cancel_active_scan(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }

    pub fn invalidate_cache(&self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.cached = None;
        }
    }

    pub fn try_begin_detailed_scan(&self, force: bool) -> bool {
        if let Ok(mut guard) = self.state.lock() {
            if guard.scan_in_progress {
                return false;
            }
            if !force {
                if let Some((cached_at, _)) = guard.cached {
                    if cached_at.elapsed() < CACHE_FRESH_TTL {
                        return false;
                    }
                }
            }
            guard.scan_in_progress = true;
            guard.last_error = None;
            guard.total_scans_started = guard.total_scans_started.saturating_add(1);
            self.cancel_flag.store(false, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    pub fn execute_claimed_scan(&self) -> Result<ComprehensiveStorageReport, String> {
        let _guard = ScanGuard {
            state: Arc::clone(&self.state),
        };
        let result = self.compute_detailed_report();
        if let Ok(mut guard) = self.state.lock() {
            match &result {
                Ok(report) => {
                    guard.cached = Some((Instant::now(), report.clone()));
                    guard.last_error = None;
                }
                Err(err) => {
                    if err != "storage scan cancelled" {
                        guard.last_error = Some(err.clone());
                    }
                }
            }
        }
        result
    }

    fn check_cancelled(&self) -> Result<(), String> {
        if self.cancel_flag.load(Ordering::SeqCst) {
            Err("storage scan cancelled".into())
        } else {
            Ok(())
        }
    }

    fn compute_detailed_report(&self) -> Result<ComprehensiveStorageReport, String> {
        self.check_cancelled()?;
        let vr = &self.vault_root;
        let drive = self.drive_letter();

        let (free_bytes, total_capacity_bytes) = ulvo_adapters::get_disk_space_bytes(vr)?;
        self.check_cancelled()?;

        let (vault_bytes, _) = ulvo_adapters::calculate_physical_dir_size(vr);
        self.check_cancelled()?;
        let (pkg_bytes, _) = ulvo_adapters::calculate_physical_dir_size(&vr.join("packages").join("python").join("uv-cache"));
        self.check_cancelled()?;
        let (shared_bytes, _) = ulvo_adapters::calculate_physical_dir_size(&vr.join("packages").join("python").join("shared"));
        self.check_cancelled()?;
        let (env_bytes, _) = ulvo_adapters::calculate_physical_dir_size(&vr.join("environments"));
        self.check_cancelled()?;
        let (cas_bytes, _) = ulvo_adapters::calculate_physical_dir_size(&vr.join("packages").join("cas"));
        self.check_cancelled()?;

        let orchestrator = ProjectOrchestrator::new(vr.clone())?;
        let env_audit = orchestrator.audit_vault_environments().unwrap_or_else(|_| VaultEnvironmentsAuditReport {
            schema_version: 1,
            vault_environments_dir: "".into(),
            total_environments: 0,
            active_environments: 0,
            reclaimable_environments: 0,
            aborted_environments: 0,
            unknown_environments: 0,
            total_logical_bytes: 0,
            total_physical_bytes: 0,
            items: Vec::new(),
        });
        self.check_cancelled()?;

        let sharing_ratio = if env_audit.total_physical_bytes > 0 {
            env_audit.total_logical_bytes as f64 / env_audit.total_physical_bytes as f64
        } else {
            1.0
        };

        let pkg_status = orchestrator.cache_status()?;
        self.check_cancelled()?;

        Ok(ComprehensiveStorageReport {
            drive_letter: drive,
            total_capacity_bytes,
            available_free_bytes: free_bytes,
            safety_reserve_bytes: SAFETY_RESERVE_BYTES,
            safety_floor_satisfied: free_bytes > SAFETY_RESERVE_BYTES,
            vault_physical_bytes: vault_bytes,
            package_cache_physical_bytes: pkg_bytes,
            shared_store_physical_bytes: shared_bytes,
            ephemeral_env_physical_bytes: env_bytes,
            cas_physical_bytes: cas_bytes,
            hardlink_sharing_ratio: sharing_ratio,
            package_cache_status: pkg_status,
        })
    }

    pub fn get_storage_report(&self) -> Result<ComprehensiveStorageReport, String> {
        let (free_bytes, total_capacity_bytes) = ulvo_adapters::get_disk_space_bytes(&self.vault_root)?;
        if let Ok(mut guard) = self.state.lock() {
            if let Some((cached_at, ref mut rep)) = guard.cached {
                if cached_at.elapsed() < CACHE_FRESH_TTL {
                    rep.available_free_bytes = free_bytes;
                    rep.total_capacity_bytes = total_capacity_bytes;
                    rep.safety_floor_satisfied = free_bytes > SAFETY_RESERVE_BYTES;
                    return Ok(rep.clone());
                }
            }
        }
        if self.try_begin_detailed_scan(false) {
            return self.execute_claimed_scan();
        }
        for _ in 0..300 {
            if let Ok(guard) = self.state.lock() {
                if !guard.scan_in_progress {
                    if let Some((_, ref rep)) = guard.cached {
                        let mut patched = rep.clone();
                        patched.available_free_bytes = free_bytes;
                        patched.total_capacity_bytes = total_capacity_bytes;
                        patched.safety_floor_satisfied = free_bytes > SAFETY_RESERVE_BYTES;
                        return Ok(patched);
                    }
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        self.compute_detailed_report()
    }

    pub fn prune_cache(&self, dry_run: bool) -> Result<PackageCachePruneReport, String> {
        let orchestrator = ProjectOrchestrator::new(self.vault_root.clone())?;
        let res = orchestrator.cache_prune(dry_run);
        if !dry_run { self.invalidate_cache(); }
        res
    }

    pub fn gc_cache(&self, max_gb: Option<f64>, dry_run: bool) -> Result<PackageCacheGcReport, String> {
        let orchestrator = ProjectOrchestrator::new(self.vault_root.clone())?;
        let res = orchestrator.cache_gc(max_gb, dry_run);
        if !dry_run { self.invalidate_cache(); }
        res
    }

    pub fn preview_prune_cache(&self) -> Result<ulvo_core::lifecycle::ReclamationPreviewPlan, String> {
        ProjectOrchestrator::new(self.vault_root.clone())?
            .preview_reclamation_plan(ulvo_core::lifecycle::ReclamationPlanKind::CachePrune, None)
    }

    pub fn apply_prune_cache(&self, plan_id: &str) -> Result<ulvo_core::lifecycle::ReclamationApplyReceipt, String> {
        let res = ProjectOrchestrator::new(self.vault_root.clone())?
            .apply_reclamation_plan(plan_id, Some(ulvo_core::lifecycle::ReclamationPlanKind::CachePrune));
        if res.is_ok() { self.invalidate_cache(); }
        res
    }

    pub fn preview_gc_cache(&self, max_gb: Option<f64>) -> Result<ulvo_core::lifecycle::ReclamationPreviewPlan, String> {
        ProjectOrchestrator::new(self.vault_root.clone())?
            .preview_reclamation_plan(ulvo_core::lifecycle::ReclamationPlanKind::CacheGc, max_gb)
    }

    pub fn apply_gc_cache(&self, plan_id: &str) -> Result<ulvo_core::lifecycle::ReclamationApplyReceipt, String> {
        let res = ProjectOrchestrator::new(self.vault_root.clone())?
            .apply_reclamation_plan(plan_id, Some(ulvo_core::lifecycle::ReclamationPlanKind::CacheGc));
        if res.is_ok() { self.invalidate_cache(); }
        res
    }

    #[cfg(test)]
    pub(crate) fn total_scans_started(&self) -> u64 {
        self.state.lock().map(|g| g.total_scans_started).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_storage_report_generation() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_storage_report");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = std::fs::create_dir_all(&temp_dir);
        let svc = StorageService::new(&temp_dir);
        assert!(svc.get_storage_report().is_ok());
    }

    #[test]
    fn test_quick_storage_summary_is_fast_and_non_blocking() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_quick_storage_summary");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = std::fs::create_dir_all(&temp_dir);
        let svc = StorageService::new(&temp_dir);
        let start = Instant::now();
        let summary = svc.get_quick_storage_summary().expect("quick summary should succeed");
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(summary.total_capacity_bytes > 0);
        assert!(summary.is_stale);
        assert!(!summary.scan_in_progress);
        assert!(summary.detailed_report.is_none());
    }

    #[test]
    fn test_single_flight_deduplication_prevents_overlapping_scans() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_single_flight_scan");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = std::fs::create_dir_all(&temp_dir);
        let svc = StorageService::new(&temp_dir);
        assert!(svc.try_begin_detailed_scan(true));
        assert!(!svc.try_begin_detailed_scan(true));
        assert!(!svc.try_begin_detailed_scan(false));
        assert_eq!(svc.total_scans_started(), 1);
        assert!(svc.get_quick_storage_summary().unwrap().scan_in_progress);
        let report = svc.execute_claimed_scan().expect("claimed scan should complete");
        assert!(report.total_capacity_bytes > 0);
        let after = svc.get_quick_storage_summary().unwrap();
        assert!(!after.scan_in_progress);
        assert!(!after.is_stale);
        assert!(after.detailed_report.is_some());
    }

    #[test]
    fn test_scan_cancellation_cleans_up_state() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_cancel_scan");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = std::fs::create_dir_all(&temp_dir);
        let svc = StorageService::new(&temp_dir);
        assert!(svc.try_begin_detailed_scan(true));
        svc.cancel_active_scan();
        let res = svc.execute_claimed_scan();
        assert_eq!(res.unwrap_err(), "storage scan cancelled");
        let summary = svc.get_quick_storage_summary().unwrap();
        assert!(!summary.scan_in_progress);
        assert!(summary.last_error.is_none());
    }

    #[test]
    fn test_cache_invalidation_marks_stale() {
        let temp_dir = std::env::temp_dir().join("ulvo_test_invalidate_storage");
        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = std::fs::create_dir_all(&temp_dir);
        let svc = StorageService::new(&temp_dir);
        assert!(svc.try_begin_detailed_scan(true));
        svc.execute_claimed_scan().unwrap();
        assert!(!svc.get_quick_storage_summary().unwrap().is_stale);
        svc.invalidate_cache();
        let after = svc.get_quick_storage_summary().unwrap();
        assert!(after.is_stale);
        assert!(after.detailed_report.is_none());
    }
}
