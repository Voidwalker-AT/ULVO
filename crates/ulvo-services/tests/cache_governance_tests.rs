use std::fs;
use std::path::PathBuf;

use ulvo_core::lifecycle::CacheResourceClass;
use ulvo_services::{CacheGovernanceService, DiagnosticStore};

struct TestFixture {
    temp_dir: PathBuf,
    vault_root: PathBuf,
    config_root: PathBuf,
}

impl TestFixture {
    fn new(name: &str) -> Self {
        let temp_dir = std::env::temp_dir().join(format!("ulvo_cache_test_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&temp_dir);
        let vault_root = temp_dir.join("vault");
        let config_root = temp_dir.join("config");
        fs::create_dir_all(&vault_root).unwrap();
        fs::create_dir_all(&config_root).unwrap();
        Self {
            temp_dir,
            vault_root,
            config_root,
        }
    }

    fn service(&self) -> CacheGovernanceService {
        CacheGovernanceService::new(&self.vault_root, &self.config_root).unwrap()
    }
}

impl Drop for TestFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.temp_dir);
    }
}

#[test]
fn test_empty_cache_listing_and_planning() {
    let fix = TestFixture::new("empty");
    let svc = fix.service();

    let list_rep = svc.list_caches().unwrap();
    assert_eq!(list_rep.entries.len(), 0);
    assert_eq!(list_rep.total_physical_bytes, 0);
    assert_eq!(list_rep.disposable_physical_bytes, 0);

    let plan = svc.create_cleanup_plan(false).unwrap();
    assert_eq!(plan.total_candidates, 0);
    assert_eq!(plan.estimated_physical_bytes, 0);
    assert!(plan.plan_id.starts_with("plan_cache_"));
}

#[test]
fn test_active_and_shared_hardlink_cache_is_excluded() {
    let fix = TestFixture::new("shared_hardlink");
    let svc = fix.service();

    // Create uv-cache/archive-v0/torch_shared with a file
    let archive_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/torch_shared");
    fs::create_dir_all(&archive_dir).unwrap();
    let file1 = archive_dir.join("torch_cpu.dll");
    fs::write(&file1, b"torch binary data simulation").unwrap();

    // Simulate an active environment hardlinking this file
    let env_dir = fix.vault_root.join("environments/python/env_test/Lib/site-packages");
    fs::create_dir_all(&env_dir).unwrap();
    let hardlink_dest = env_dir.join("torch_cpu.dll");

    #[cfg(windows)]
    {
        // Create NTFS hardlink
        let res = fs::hard_link(&file1, &hardlink_dest);
        assert!(res.is_ok(), "hardlink creation should succeed on Windows NTFS: {:?}", res);
    }

    // List caches: should be classified as UlvoOwnedShared
    let list_rep = svc.list_caches().unwrap();
    let shared_entry = list_rep
        .entries
        .iter()
        .find(|e| e.name.contains("archive-v0 (referenced)"));
    assert!(shared_entry.is_some(), "Shared hardlinked archive must be listed as referenced");
    let entry = shared_entry.unwrap();
    assert_eq!(entry.resource_class, CacheResourceClass::UlvoOwnedShared);
    assert!(!entry.is_disposable, "Referenced archive must NOT be disposable");

    // Create plan: MUST NOT include torch_shared in cleanup candidates!
    let plan = svc.create_cleanup_plan(false).unwrap();
    assert_eq!(
        plan.total_candidates, 0,
        "Active hardlinked archive must be completely excluded from cleanup plan"
    );
}

#[test]
fn test_unreferenced_disposable_cache_preview_and_apply() {
    let fix = TestFixture::new("unreferenced_apply");
    let svc = fix.service();

    // Create an unreferenced archive in archive-v0
    let archive_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/old_wheel_xyz");
    fs::create_dir_all(&archive_dir).unwrap();
    let sample_file = archive_dir.join("module.py");
    fs::write(&sample_file, b"print('hello old package')").unwrap();

    // 1. Preview (Dry Run)
    let plan = svc.create_cleanup_plan(false).unwrap();
    assert_eq!(plan.total_candidates, 1);
    assert!(plan.estimated_physical_bytes > 0);
    assert_eq!(plan.candidates[0].file_count, 1);
    assert!(sample_file.is_file(), "Dry run plan creation must not delete files");

    // 2. Apply plan
    let receipt = svc.apply_cleanup_plan(&plan.plan_id).unwrap();
    assert_eq!(receipt.resources_selected, 1);
    assert_eq!(receipt.resources_removed, 1);
    assert_eq!(receipt.resources_skipped.len(), 0);
    assert_eq!(receipt.exit_status, "SUCCESS");
    assert!(!sample_file.exists(), "Revalidated file must be deleted upon apply");
    assert!(!archive_dir.exists(), "Candidate directory must be removed upon apply");

    // 3. Verify receipt persistence and inspection
    let fetched_receipt = svc.get_receipt(&receipt.operation_id).unwrap();
    assert_eq!(fetched_receipt.operation_id, receipt.operation_id);
    assert_eq!(fetched_receipt.plan_id, plan.plan_id);

    // 4. Verify plan cannot be re-applied
    let reapply = svc.apply_cleanup_plan(&plan.plan_id);
    assert!(reapply.is_err(), "Consumed plan cannot be applied twice");
}

#[test]
fn test_stale_expired_plan_refusal() {
    let fix = TestFixture::new("expired_plan");
    let svc = fix.service();

    let archive_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/stale_cand");
    fs::create_dir_all(&archive_dir).unwrap();
    fs::write(archive_dir.join("test.txt"), b"stale data").unwrap();

    let mut plan = svc.create_cleanup_plan(false).unwrap();
    // Artificially expire the plan
    plan.expires_at_unix = 1000; // Far in the past
    let plan_bytes = serde_json::to_vec_pretty(&plan).unwrap();
    fs::write(fix.config_root.join(format!("plans/{}.json", plan.plan_id)), plan_bytes).unwrap();

    let res = svc.apply_cleanup_plan(&plan.plan_id);
    assert!(res.is_err());
    let err = res.unwrap_err();
    assert!(err.contains("expired"), "Apply must refuse expired plan: {}", err);
    assert!(archive_dir.exists(), "Expired plan must not delete any files");
}

#[test]
fn test_changed_file_identity_refusal() {
    let fix = TestFixture::new("identity_change");
    let svc = fix.service();

    let archive_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/mutate_cand");
    fs::create_dir_all(&archive_dir).unwrap();
    let file = archive_dir.join("data.bin");
    fs::write(&file, b"initial version").unwrap();

    // 1. Generate plan
    let plan = svc.create_cleanup_plan(false).unwrap();
    assert_eq!(plan.total_candidates, 1);

    // 2. Modify the file after plan generation
    fs::write(&file, b"mutated data with different length and modified timestamps").unwrap();

    // 3. Apply: pre-mutation revalidation must detect the size/identity change and skip
    let receipt = svc.apply_cleanup_plan(&plan.plan_id).unwrap();
    assert_eq!(receipt.resources_removed, 0);
    assert_eq!(receipt.resources_skipped.len(), 1);
    assert!(receipt.resources_skipped[0].reason.contains("file size changed"));
    assert_eq!(receipt.exit_status, "REFUSED");
    assert!(file.exists(), "Modified candidate must be preserved safely");
}

#[test]
fn test_invalid_plan_id_and_traversal_rejection() {
    let fix = TestFixture::new("traversal");
    let svc = fix.service();

    assert!(svc.get_plan("../evil_plan").is_err());
    assert!(svc.get_plan("plan_cache_evil/../root").is_err());
    assert!(svc.get_plan("random_name").is_err());
    assert!(svc.apply_cleanup_plan("../escape").is_err());
}

#[test]
fn test_diagnostic_store_command_logging_and_redaction() {
    let fix = TestFixture::new("logging_redact");
    let store = DiagnosticStore::new(fix.config_root.clone());

    let args = vec![
        "cache".to_string(),
        "clear".to_string(),
        "--token=ghp_SecretGitHubToken123456789".to_string(),
        "--api-key=sk-ProjSecretKey987654321".to_string(),
        "--safe-arg=value".to_string(),
    ];

    let op_id = store
        .record_command(
            "cli",
            "ulvo cache clear",
            &args,
            120,
            0,
            Some(&fix.vault_root),
            None,
            Some(vec!["reclaimed archive-v0/old_wheel (1024 bytes)".into()]),
            "Cache clear dry run completed with Authorization: Bearer secret_bearer_token",
        )
        .unwrap();

    let event = store.show(&op_id).unwrap();
    assert_eq!(event.classification, "VERIFIED");
    assert_eq!(event.duration_ms, Some(120));
    assert_eq!(event.exit_code, Some(0));

    // Verify secrets are redacted in arguments
    let logged_args = event.arguments.unwrap();
    assert_eq!(logged_args[2], "[REDACTED_ARG]");
    assert_eq!(logged_args[3], "[REDACTED_ARG]");
    assert_eq!(logged_args[4], "--safe-arg=value");

    // Verify secrets are redacted in message
    assert!(!event.message.contains("secret_bearer_token"));
    assert!(event.message.contains("[REDACTED sensitive line]"));
}

#[test]
fn test_json_purity_of_plan_and_receipt() {
    let fix = TestFixture::new("json_purity");
    let svc = fix.service();

    let plan = svc.create_cleanup_plan(false).unwrap();
    let json_plan = serde_json::to_string_pretty(&plan).unwrap();
    assert!(!json_plan.contains("\x1b["), "JSON plan must not contain ANSI escape sequences");

    let parsed_plan: ulvo_core::lifecycle::CacheCleanupPlan = serde_json::from_str(&json_plan).unwrap();
    assert_eq!(parsed_plan.plan_id, plan.plan_id);
}

#[test]
#[cfg(windows)]
fn test_locked_file_partial_cleanup() {
    use std::os::windows::fs::OpenOptionsExt;
    let fix = TestFixture::new("locked_file");
    let svc = fix.service();

    let archive_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/locked_cand");
    std::fs::create_dir_all(&archive_dir).unwrap();
    let file1 = archive_dir.join("file1.txt");
    let file2 = archive_dir.join("file2.txt");
    std::fs::write(&file1, b"normal file").unwrap();
    std::fs::write(&file2, b"locked file").unwrap();

    let plan = svc.create_cleanup_plan(false).unwrap();
    assert_eq!(plan.total_candidates, 1);

    // share_mode = 0 prevents deletion while handle is open
    let locked_file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&file2)
        .unwrap();

    let receipt = svc.apply_cleanup_plan(&plan.plan_id).unwrap();
    assert_eq!(receipt.resources_removed, 0);
    assert_eq!(receipt.resources_skipped.len(), 1);
    assert_eq!(receipt.exit_status, "REFUSED");
    assert!(receipt.resources_skipped[0].reason.contains("removal failed"));

    drop(locked_file);
}

#[test]
fn test_retention_and_rotation_under_budget() {
    let fix = TestFixture::new("retention");
    let store = DiagnosticStore::new(fix.config_root.clone());

    for i in 0..105 {
        store.record("cli", "VERIFIED", &format!("event #{i}")).unwrap();
    }

    let list = store.list().unwrap();
    assert!(list.len() <= 100, "DiagnosticStore must enforce MAX_OPERATIONS budget: got {}", list.len());
}
