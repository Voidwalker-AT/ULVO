use std::fs;
use std::path::{Path, PathBuf};
use ulvo_core::lifecycle::{
    ReclamationPlanKind, ReclamationPreviewPlan, ReclamationTargetOutcomeStatus,
};
use ulvo_core::{EnvironmentLease, EnvironmentLifecycleState, EnvironmentOwnershipRecord};
use ulvo_discovery::ProjectOrchestrator;

fn mk_vault(label: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("ulvo_pbind_{}_{}", label, std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("vault").join("environments").join("python")).unwrap();
    fs::create_dir_all(
        base.join("vault")
            .join("packages")
            .join("python")
            .join("uv-cache")
            .join("archive-v0"),
    )
    .unwrap();
    base
}

fn create_reclaimable_env(base: &Path, vault: &Path, env_id: &str, active_pid: Option<u32>) -> PathBuf {
    let ep = vault.join("environments").join("python").join(env_id);
    fs::create_dir_all(&ep).unwrap();
    let proj = base.join(format!("proj_{env_id}"));
    let now = 1_765_000_000u64;
    let own = EnvironmentOwnershipRecord::new(
        env_id.to_string(),
        proj.to_string_lossy().into_owned(),
        vault.to_string_lossy().into_owned(),
        format!("spec_{env_id}"),
        std::process::id(),
        now - 7200,
    );
    fs::write(ep.join(".ulvo_ownership.json"), serde_json::to_string(&own).unwrap()).unwrap();
    let lease = EnvironmentLease {
        lease_id: format!("lease_{env_id}"),
        environment_id: env_id.to_string(),
        project_path: proj.to_string_lossy().into_owned(),
        environment_path: ep.to_string_lossy().into_owned(),
        state: if active_pid.is_some() {
            EnvironmentLifecycleState::Executing
        } else {
            EnvironmentLifecycleState::Reclaimable
        },
        active_pids: active_pid.into_iter().collect(),
        leased_processes: vec![],
        created_at_unix: now - 7200,
        updated_at_unix: now - 7200,
        lease_timeout_seconds: 300,
        owner_token: "test".into(),
        python_version: None,
        specification_hash: Some(format!("spec_{env_id}")),
    };
    fs::write(ep.join(".ulvo_lease.json"), serde_json::to_string(&lease).unwrap()).unwrap();
    fs::write(ep.join("payload.bin"), vec![7u8; 32768]).unwrap();
    ep
}

fn create_cache_archive(vault: &Path, archive_id: &str, pkg_name: &str) -> PathBuf {
    let dir = vault
        .join("packages")
        .join("python")
        .join("uv-cache")
        .join("archive-v0")
        .join(archive_id);
    let dist_info = dir.join(format!("{pkg_name}-1.0.0.dist-info"));
    fs::create_dir_all(&dist_info).unwrap();
    fs::write(
        dist_info.join("METADATA"),
        format!("Metadata-Version: 2.1\nName: {pkg_name}\nVersion: 1.0.0\n"),
    )
    .unwrap();
    fs::write(dir.join("lib.bin"), vec![9u8; 65536]).unwrap();
    dir
}

#[test]
fn test_a_preview_deterministic_and_readonly() {
    let base = mk_vault("case_a");
    let v = base.join("vault");
    let e1 = create_reclaimable_env(&base, &v, "env_det_1", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let p1 = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    let p2 = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    assert_eq!(p1.plan_id, p2.plan_id, "preview plan_id must be deterministic");
    assert_eq!(p1.plan_id.len(), 64);
    assert_eq!(p1.total_candidates, 1);
    assert!(p1.total_reclaimable_bytes > 0);
    assert!(e1.exists(), "preview must never delete resources");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_b_apply_with_exact_plan_id_emits_receipt() {
    let base = mk_vault("case_b");
    let v = base.join("vault");
    let e1 = create_reclaimable_env(&base, &v, "env_ok_1", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let plan = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    let receipt = orch
        .apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::Environments))
        .unwrap();
    assert_eq!(receipt.plan_id, plan.plan_id);
    assert_eq!(receipt.reclaimed_count, 1);
    assert_eq!(receipt.skipped_or_blocked_count, 0);
    assert!(!e1.exists(), "approved candidate must be reclaimed");
    let rpath = PathBuf::from(receipt.receipt_path.expect("receipt_path must be persisted"));
    assert!(rpath.is_file(), "receipt file must exist on disk");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_c_invalid_missing_empty_plan_id_fails_closed() {
    let base = mk_vault("case_c");
    let v = base.join("vault");
    let e1 = create_reclaimable_env(&base, &v, "env_keep_c", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    assert!(orch.apply_reclamation_plan("", Some(ReclamationPlanKind::Environments)).is_err());
    assert!(orch.apply_reclamation_plan("../escape", Some(ReclamationPlanKind::Environments)).is_err());
    assert!(orch
        .apply_reclamation_plan(&"0".repeat(64), Some(ReclamationPlanKind::Environments))
        .is_err());
    assert!(e1.exists(), "invalid plan_id must not delete anything");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_d_tampered_plan_json_fails_closed() {
    let base = mk_vault("case_d");
    let v = base.join("vault");
    let e1 = create_reclaimable_env(&base, &v, "env_tamp_1", None);
    let e2 = create_reclaimable_env(&base, &v, "env_tamp_2", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let plan = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    let plan_file = v
        .join("receipts")
        .join("reclamation-plans")
        .join(format!("{}.json", plan.plan_id));
    let mut tampered: ReclamationPreviewPlan =
        serde_json::from_str(&fs::read_to_string(&plan_file).unwrap()).unwrap();
    tampered.candidates[0].resource_id = "env_injected".into();
    fs::write(&plan_file, serde_json::to_string_pretty(&tampered).unwrap()).unwrap();

    let err = orch
        .apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::Environments))
        .unwrap_err();
    assert!(err.contains("integrity check failed"), "unexpected err: {err}");
    assert!(e1.exists() && e2.exists(), "tampered plan must delete nothing");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_e_expired_stale_plan_fails_closed() {
    let base = mk_vault("case_e");
    let v = base.join("vault");
    let e1 = create_reclaimable_env(&base, &v, "env_exp_1", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let plan = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    let plan_file = v
        .join("receipts")
        .join("reclamation-plans")
        .join(format!("{}.json", plan.plan_id));
    let mut stale: ReclamationPreviewPlan =
        serde_json::from_str(&fs::read_to_string(&plan_file).unwrap()).unwrap();
    stale.created_at_unix = 1_000;
    stale.expires_at_unix = 1_100;
    fs::write(&plan_file, serde_json::to_string_pretty(&stale).unwrap()).unwrap();

    let err = orch
        .apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::Environments))
        .unwrap_err();
    assert!(err.contains("stale/expired"), "unexpected err: {err}");
    assert!(e1.exists(), "expired plan must delete nothing");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_f_replay_consumed_plan_fails_closed() {
    let base = mk_vault("case_f");
    let v = base.join("vault");
    let _e1 = create_reclaimable_env(&base, &v, "env_rep_1", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let plan = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    orch.apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::Environments))
        .unwrap();

    // Recreate env_rep_1 and attempt to replay the exact same plan_id
    let e1_recreated = create_reclaimable_env(&base, &v, "env_rep_1", None);
    let err = orch
        .apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::Environments))
        .unwrap_err();
    assert!(err.contains("already been applied"), "unexpected err: {err}");
    assert!(e1_recreated.exists(), "replayed plan must not delete recreated env");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_g_post_preview_new_resource_never_deleted() {
    let base = mk_vault("case_g");
    let v = base.join("vault");
    let e_old = create_reclaimable_env(&base, &v, "env_before_preview", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let plan = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    assert_eq!(plan.total_candidates, 1);

    // New eligible environment appears AFTER preview
    let e_new = create_reclaimable_env(&base, &v, "env_after_preview", None);

    let receipt = orch
        .apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::Environments))
        .unwrap();
    assert_eq!(receipt.reclaimed_count, 1);
    assert!(!e_old.exists(), "previewed env should be reclaimed");
    assert!(e_new.exists(), "post-preview env MUST NOT be deleted by earlier plan_id");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_h_previewed_env_becomes_active_lease_blocked_fail_closed() {
    let base = mk_vault("case_h");
    let v = base.join("vault");
    let e1 = create_reclaimable_env(&base, &v, "env_becomes_active", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let plan = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    assert_eq!(plan.total_candidates, 1);

    // After preview, a live process acquires a lease on e1
    let lease_file = e1.join(".ulvo_lease.json");
    let mut lease: EnvironmentLease =
        serde_json::from_str(&fs::read_to_string(&lease_file).unwrap()).unwrap();
    lease.state = EnvironmentLifecycleState::Executing;
    lease.active_pids = vec![std::process::id()];
    fs::write(&lease_file, serde_json::to_string(&lease).unwrap()).unwrap();

    let receipt = orch
        .apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::Environments))
        .unwrap();
    assert_eq!(receipt.reclaimed_count, 0);
    assert_eq!(receipt.skipped_or_blocked_count, 1);
    assert_eq!(receipt.results[0].status, ReclamationTargetOutcomeStatus::BlockedActive);
    assert!(e1.exists(), "actively leased env must survive apply");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_i_previewed_cache_archive_becomes_pinned_blocked_fail_closed() {
    let base = mk_vault("case_i");
    let v = base.join("vault");
    let arch = create_cache_archive(&v, "arch_pin_1", "samplepkg");
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let plan = orch.preview_reclamation_plan(ReclamationPlanKind::CachePrune, None).unwrap();
    assert_eq!(plan.total_candidates, 1);

    // After preview, archive is pinned via .ulvo_pinned marker
    fs::write(arch.join(".ulvo_pinned"), "pinned").unwrap();

    let receipt = orch
        .apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::CachePrune))
        .unwrap();
    assert_eq!(receipt.reclaimed_count, 0);
    assert_eq!(receipt.skipped_or_blocked_count, 1);
    assert_eq!(receipt.results[0].status, ReclamationTargetOutcomeStatus::BlockedProtected);
    assert!(arch.exists(), "newly pinned cache archive must survive apply");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_j_post_preview_reparse_point_or_boundary_escape_blocked() {
    let base = mk_vault("case_j");
    let v = base.join("vault");
    let outside = base.join("outside_sensitive_dir");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "do_not_delete").unwrap();

    let e1 = create_reclaimable_env(&base, &v, "env_swap_link", None);
    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    let plan = orch.preview_reclamation_plan(ReclamationPlanKind::Environments, None).unwrap();
    assert_eq!(plan.total_candidates, 1);

    // Replace e1 with a directory junction / symlink pointing outside the vault
    fs::remove_dir_all(&e1).unwrap();
    #[cfg(target_os = "windows")]
    {
        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &e1.to_string_lossy(),
                &outside.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J must succeed for adversarial test");
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::os::unix::fs::symlink(&outside, &e1).unwrap();
    }

    let receipt = orch
        .apply_reclamation_plan(&plan.plan_id, Some(ReclamationPlanKind::Environments))
        .unwrap();
    assert_eq!(receipt.reclaimed_count, 0);
    assert_eq!(receipt.skipped_or_blocked_count, 1);
    assert_eq!(
        receipt.results[0].status,
        ReclamationTargetOutcomeStatus::BlockedBoundaryOrLink
    );
    assert!(
        outside.join("secret.txt").is_file(),
        "outside target behind junction MUST NOT be deleted"
    );
    let _ = fs::remove_dir_all(&base);
}
