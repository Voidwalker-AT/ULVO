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
    // Artificially expire the plan and re-sign it
    plan.expires_at_unix = 1000; // Far in the past
    let hmac = svc.compute_plan_hmac(&plan).unwrap();
    plan.hmac_sha256 = Some(hmac);
    let plan_bytes = serde_json::to_vec_pretty(&plan).unwrap();
    fs::write(fix.config_root.join(format!("plans/{}.json", plan.plan_id)), plan_bytes).unwrap();

    let res = svc.apply_cleanup_plan(&plan.plan_id);
    assert!(res.is_err());
    let err = res.unwrap_err();
    assert!(err.contains("expired"), "Apply must refuse expired plan: {}", err);
    assert!(archive_dir.exists(), "Expired plan must not delete any files");
}

#[test]
fn test_tampered_plan_hmac_refusal() {
    let fix = TestFixture::new("tampered_plan");
    let svc = fix.service();

    let archive_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/tamper_cand");
    fs::create_dir_all(&archive_dir).unwrap();
    fs::write(archive_dir.join("test.txt"), b"tamper data").unwrap();

    let mut plan = svc.create_cleanup_plan(false).unwrap();
    // Tamper with the plan without re-signing
    plan.vault_root = fix.vault_root.join("forged").to_string_lossy().into_owned();
    let plan_bytes = serde_json::to_vec_pretty(&plan).unwrap();
    fs::write(fix.config_root.join(format!("plans/{}.json", plan.plan_id)), plan_bytes).unwrap();

    let res = svc.apply_cleanup_plan(&plan.plan_id);
    assert!(res.is_err());
    let err = res.unwrap_err();
    assert!(err.contains("plan authentication failed"), "Tampered plan must be refused: {}", err);
    assert!(archive_dir.exists(), "Tampered plan must not delete any files");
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
    assert_eq!(logged_args[2], "--token=[REDACTED_VALUE]");
    assert_eq!(logged_args[3], "--api-key=[REDACTED_VALUE]");
    assert_eq!(logged_args[4], "--safe-arg=value");

    // Verify secrets are redacted in message
    assert!(!event.message.contains("secret_bearer_token"));
    assert!(event.message.contains("[REDACTED sensitive line]"));
}

#[test]
fn test_positional_credential_and_url_auth_redaction() {
    let fix = TestFixture::new("positional_redact");
    let store = DiagnosticStore::new(fix.config_root.clone());

    let args = vec![
        "project".to_string(),
        "auth".to_string(),
        "--password".to_string(),
        "hunter2".to_string(),
        "-p".to_string(),
        "custom_secret_pass".to_string(),
        "--token".to_string(),
        "ghp_SecretGithubPAT123456789".to_string(),
        "https://myuser:mypassword123@internal.repo.com/org/repo.git".to_string(),
    ];

    let op_id = store
        .record_command("cli", "ulvo project auth", &args, 50, 0, None, None, None, "auth test")
        .unwrap();

    let event = store.show(&op_id).unwrap();
    let logged_args = event.arguments.unwrap();

    // Positional --password hunter2
    assert_eq!(logged_args[2], "[REDACTED_FLAG]");
    assert_eq!(logged_args[3], "[REDACTED_VALUE]");

    // Short flag -p custom_secret_pass
    assert_eq!(logged_args[4], "[REDACTED_FLAG]");
    assert_eq!(logged_args[5], "[REDACTED_VALUE]");

    // Positional --token ghp_...
    assert_eq!(logged_args[6], "[REDACTED_FLAG]");
    assert_eq!(logged_args[7], "[REDACTED_VALUE]");

    // URL credentials scrubbed
    assert_eq!(logged_args[8], "https://[REDACTED_AUTH]@internal.repo.com/org/repo.git");
    assert!(!logged_args[8].contains("mypassword123"));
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
    assert!(
        receipt.resources_skipped[0].reason.contains("handle-verified deletion failed")
            || receipt.resources_skipped[0].reason.contains("removal failed")
    );

    drop(locked_file);
}

#[test]
fn test_empty_expected_identities_refusal() {
    let fix = TestFixture::new("empty_identities");
    let svc = fix.service();

    let archive_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/test_cand");
    fs::create_dir_all(&archive_dir).unwrap();
    fs::write(archive_dir.join("file.txt"), b"data").unwrap();

    let mut plan = svc.create_cleanup_plan(false).unwrap();
    // Forging candidate with empty expected_identities (bypass attempt)
    plan.candidates[0].expected_identities.clear();
    let hmac = svc.compute_plan_hmac(&plan).unwrap();
    plan.hmac_sha256 = Some(hmac);
    let plan_bytes = serde_json::to_vec_pretty(&plan).unwrap();
    fs::write(fix.config_root.join(format!("plans/{}.json", plan.plan_id)), plan_bytes).unwrap();

    let receipt = svc.apply_cleanup_plan(&plan.plan_id).unwrap();
    assert_eq!(receipt.resources_removed, 0);
    assert_eq!(receipt.resources_skipped.len(), 1);
    assert!(receipt.resources_skipped[0].reason.contains("empty expected_identities"));
    assert!(archive_dir.join("file.txt").exists(), "Candidate with empty identities must not be deleted");
}

#[test]
fn test_out_of_bounds_candidate_path_refusal() {
    let fix = TestFixture::new("out_of_bounds");
    let svc = fix.service();

    // Create an environment directory (which is protected)
    let env_dir = fix.vault_root.join("environments/active_env");
    fs::create_dir_all(&env_dir).unwrap();
    fs::write(env_dir.join("python.exe"), b"executable").unwrap();

    let mut plan = svc.create_cleanup_plan(false).unwrap();
    // Forging candidate pointing to environments/ directory
    plan.candidates.push(ulvo_core::lifecycle::CacheCleanupCandidate {
        relative_path: "environments/active_env".into(),
        full_path: env_dir.to_string_lossy().into_owned(),
        category: "forged_env".into(),
        ownership_proof: "forged".into(),
        logical_bytes: 10,
        physical_bytes: 10,
        file_count: 1,
        offline_impact: "high".into(),
        expected_identities: vec![ulvo_core::lifecycle::ExpectedFileIdentity {
            relative_path: "python.exe".into(),
            file_index: None,
            volume_serial_number: None,
            size_bytes: 10,
            link_count: 1,
        }],
    });
    plan.total_candidates = plan.candidates.len();
    let hmac = svc.compute_plan_hmac(&plan).unwrap();
    plan.hmac_sha256 = Some(hmac);
    let plan_bytes = serde_json::to_vec_pretty(&plan).unwrap();
    fs::write(fix.config_root.join(format!("plans/{}.json", plan.plan_id)), plan_bytes).unwrap();

    let receipt = svc.apply_cleanup_plan(&plan.plan_id).unwrap();
    let env_skip = receipt.resources_skipped.iter().find(|s| s.path.contains("environments"));
    assert!(env_skip.is_some(), "Forged candidate outside disposable roots must be skipped");
    assert!(env_skip.unwrap().reason.contains("outside authorized disposable cache roots"));
    assert!(env_dir.join("python.exe").exists(), "Protected environment must not be deleted");
}

#[test]
fn test_unreviewed_file_in_directory_prevents_deletion() {
    let fix = TestFixture::new("unreviewed_file");
    let svc = fix.service();

    let archive_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/cand_unreviewed");
    fs::create_dir_all(&archive_dir).unwrap();
    fs::write(archive_dir.join("file1.txt"), b"planned file").unwrap();

    let plan = svc.create_cleanup_plan(false).unwrap();
    assert_eq!(plan.total_candidates, 1);

    // A concurrent process adds an unreviewed file after plan generation
    fs::write(archive_dir.join("unreviewed_secret.txt"), b"do not delete me").unwrap();

    let receipt = svc.apply_cleanup_plan(&plan.plan_id).unwrap();
    assert_eq!(receipt.resources_removed, 0);
    assert_eq!(receipt.resources_skipped.len(), 1);
    assert!(receipt.resources_skipped[0].reason.contains("unreviewed files detected"));
    assert!(archive_dir.join("file1.txt").exists());
    assert!(archive_dir.join("unreviewed_secret.txt").exists());
}

#[test]
fn test_offline_cache_classification_shared_not_disposable() {
    let fix = TestFixture::new("offline_cache");
    let svc = fix.service();

    let uv_cache = fix.vault_root.join("packages/python/uv-cache");
    fs::create_dir_all(uv_cache.join("wheels-v7")).unwrap();
    fs::create_dir_all(uv_cache.join("sdists-v10")).unwrap();
    fs::write(uv_cache.join("wheels-v7/torch.whl"), b"wheel binary").unwrap();
    fs::write(uv_cache.join("sdists-v10/source.tar.gz"), b"source tarball").unwrap();

    let report = svc.list_caches().unwrap();
    let wheels_entry = report.entries.iter().find(|e| e.name == "uv-cache/wheels-v7").unwrap();
    assert!(!wheels_entry.is_disposable, "wheels-v7 must not be disposable");
    assert_eq!(wheels_entry.resource_class, ulvo_core::lifecycle::CacheResourceClass::UlvoOwnedShared);

    let sdists_entry = report.entries.iter().find(|e| e.name == "uv-cache/sdists-v10").unwrap();
    assert!(!sdists_entry.is_disposable, "sdists-v10 must not be disposable");
    assert_eq!(sdists_entry.resource_class, ulvo_core::lifecycle::CacheResourceClass::UlvoOwnedShared);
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

#[test]
fn test_scoped_cleanup_plan_ecosystems() {
    let fix = TestFixture::new("scoped_ecosystems");
    let svc = fix.service();

    // 1. Python unreferenced archive
    let py_dir = fix.vault_root.join("packages/python/uv-cache/archive-v0/py_pkg");
    fs::create_dir_all(&py_dir).unwrap();
    fs::write(py_dir.join("pkg.py"), b"print(1)").unwrap();

    // Test Python scope
    let py_plan = svc.create_scoped_cleanup_plan(false, Some("python")).unwrap();
    assert_eq!(py_plan.target_scope, "Python");
    assert_eq!(py_plan.total_candidates, 1);
    assert_eq!(py_plan.candidates[0].category, "python:unreferenced_uv_archive");

    // Test Go scope (not configured)
    let go_plan = svc.create_scoped_cleanup_plan(false, Some("go")).unwrap();
    assert_eq!(go_plan.target_scope, "Go");
    assert_eq!(go_plan.total_candidates, 0);
    assert!(go_plan.offline_impact_summary.contains("NOT CONFIGURED"));

    // Test .NET scope (not configured)
    let dotnet_plan = svc.create_scoped_cleanup_plan(false, Some("dotnet")).unwrap();
    assert_eq!(dotnet_plan.target_scope, ".NET");
    assert_eq!(dotnet_plan.total_candidates, 0);

    // Test All scope
    let all_plan = svc.create_scoped_cleanup_plan(true, None).unwrap();
    assert_eq!(all_plan.target_scope, "All");
    assert!(all_plan.total_candidates >= 1);
}
