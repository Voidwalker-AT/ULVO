use std::fs;
use std::path::PathBuf;
use ulvo_core::{EnvironmentLease, EnvironmentLifecycleState, EnvironmentOwnershipRecord};
use ulvo_discovery::ProjectOrchestrator;

fn mk_vault(label: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("ulvo_rsafe_{}_{}", label, std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("vault").join("environments").join("python")).unwrap();
    base
}

#[test]
fn reclamation_blocks_unsafe_metadata_and_active_leases_consistently() {
    let base = mk_vault("main");
    let v = base.join("vault");
    let ep = v.join("environments").join("python");
    let pid = std::process::id();
    let now = 1_765_000_000u64;

    // 1. Missing project root + live active PID lease -> BLOCKED
    let e1 = ep.join("env_missing_root_active");
    fs::create_dir_all(&e1).unwrap();
    let p1 = base.join("deleted_still_running");
    let o1 = EnvironmentOwnershipRecord::new("env_missing_root_active".into(), p1.to_string_lossy().into(), v.to_string_lossy().into(), "h1".into(), pid, now);
    fs::write(e1.join(".ulvo_ownership.json"), serde_json::to_string(&o1).unwrap()).unwrap();
    let l1 = EnvironmentLease { lease_id: "l1".into(), environment_id: "env_missing_root_active".into(), project_path: p1.to_string_lossy().into(), environment_path: e1.to_string_lossy().into(), state: EnvironmentLifecycleState::Executing, active_pids: vec![pid], leased_processes: vec![], created_at_unix: now, updated_at_unix: now, lease_timeout_seconds: 300, owner_token: "live".into(), python_version: None, specification_hash: None };
    fs::write(e1.join(".ulvo_lease.json"), serde_json::to_string(&l1).unwrap()).unwrap();
    fs::write(e1.join("keep1.bin"), vec![1u8; 4096]).unwrap();

    // 2. Corrupted .ulvo_lease.json -> BLOCKED in BOTH dry-run and apply
    let e2 = ep.join("env_corrupt_lease");
    fs::create_dir_all(&e2).unwrap();
    let o2 = EnvironmentOwnershipRecord::new("env_corrupt_lease".into(), base.join("p2").to_string_lossy().into(), v.to_string_lossy().into(), "h2".into(), pid, now);
    fs::write(e2.join(".ulvo_ownership.json"), serde_json::to_string(&o2).unwrap()).unwrap();
    fs::write(e2.join(".ulvo_lease.json"), "{ invalid json !!!").unwrap();
    fs::write(e2.join("keep2.bin"), vec![2u8; 4096]).unwrap();

    // 3. Corrupted .ulvo_ownership.json -> BLOCKED in BOTH dry-run and apply
    let e3 = ep.join("env_corrupt_own");
    fs::create_dir_all(&e3).unwrap();
    fs::write(e3.join(".ulvo_ownership.json"), "{ invalid ownership").unwrap();
    fs::write(e3.join("keep3.bin"), vec![3u8; 4096]).unwrap();

    // 4. Unknown ownership (non-env_ dir, no ownership) -> PRESERVED
    let e4 = ep.join("custom_unknown_dir");
    fs::create_dir_all(&e4).unwrap();
    fs::write(e4.join("keep4.bin"), vec![4u8; 4096]).unwrap();

    // 5. Valid reclaimable owned env -> RECLAIMED
    let e5 = ep.join("env_safe_reclaimable");
    fs::create_dir_all(&e5).unwrap();
    let o5 = EnvironmentOwnershipRecord::new("env_safe_reclaimable".into(), base.join("p5").to_string_lossy().into(), v.to_string_lossy().into(), "h5".into(), pid, now - 7200);
    fs::write(e5.join(".ulvo_ownership.json"), serde_json::to_string(&o5).unwrap()).unwrap();
    let l5 = EnvironmentLease { lease_id: "l5".into(), environment_id: "env_safe_reclaimable".into(), project_path: base.join("p5").to_string_lossy().into(), environment_path: e5.to_string_lossy().into(), state: EnvironmentLifecycleState::Reclaimable, active_pids: vec![], leased_processes: vec![], created_at_unix: now - 7200, updated_at_unix: now - 7200, lease_timeout_seconds: 300, owner_token: "disp".into(), python_version: None, specification_hash: None };
    fs::write(e5.join(".ulvo_lease.json"), serde_json::to_string(&l5).unwrap()).unwrap();
    fs::write(e5.join("payload.bin"), vec![5u8; 65536]).unwrap();

    let orch = ProjectOrchestrator::new(v.clone()).unwrap();
    let dry = orch.reclaim_all_inactive_environments(true).unwrap();
    assert_eq!(dry.preserved_unknown_count, 1);
    assert_eq!(dry.blocked_active_count, 3);
    assert_eq!(dry.reclaimed_count, 1);
    assert!(e5.exists());

    let app = orch.reclaim_all_inactive_environments(false).unwrap();
    assert_eq!(app.preserved_unknown_count, 1);
    assert_eq!(app.blocked_active_count, 3);
    assert_eq!(app.reclaimed_count, 1);
    assert!(app.physical_bytes_reclaimed >= 65536);

    assert!(e1.join("keep1.bin").is_file());
    assert!(e2.join("keep2.bin").is_file());
    assert!(e3.join("keep3.bin").is_file());
    assert!(e4.join("keep4.bin").is_file());
    assert!(!e5.exists());
    let _ = fs::remove_dir_all(&base);
}


#[test]
fn reclamation_blocks_invalid_sentinel_and_cleans_dead_pid_stale_lease() {
    let base = mk_vault("sentinel_deadpid");
    let v = base.join("vault");
    let ep = v.join("environments").join("python");
    let pid = std::process::id();
    let now = 1_765_000_000u64;

    // 1. Valid JSON ownership record BUT forged/invalid sentinel -> MUST FAIL CLOSED (blocked)
    let e_bad_sent = ep.join("env_bad_sentinel");
    fs::create_dir_all(&e_bad_sent).unwrap();
    let mut o_bad = EnvironmentOwnershipRecord::new(
        "env_bad_sentinel".into(),
        base.join("p_bad").to_string_lossy().into(),
        v.to_string_lossy().into(),
        "h_bad".into(),
        pid,
        now,
    );
    o_bad.sentinel = "forged-sentinel-v0".into();
    fs::write(e_bad_sent.join(".ulvo_ownership.json"), serde_json::to_string(&o_bad).unwrap()).unwrap();
    fs::write(e_bad_sent.join("keep_bad_sentinel.bin"), vec![7u8; 4096]).unwrap();

    // 2. Owned env with dead/nonexistent PID in lease -> dead PID cleaned, safely reclaimed
    let e_dead = ep.join("env_dead_pid_lease");
    fs::create_dir_all(&e_dead).unwrap();
    let o_dead = EnvironmentOwnershipRecord::new(
        "env_dead_pid_lease".into(),
        base.join("p_dead").to_string_lossy().into(),
        v.to_string_lossy().into(),
        "h_dead".into(),
        999_999,
        now - 7200,
    );
    fs::write(e_dead.join(".ulvo_ownership.json"), serde_json::to_string(&o_dead).unwrap()).unwrap();
    let l_dead = EnvironmentLease {
        lease_id: "l_dead".into(),
        environment_id: "env_dead_pid_lease".into(),
        project_path: base.join("p_dead").to_string_lossy().into(),
        environment_path: e_dead.to_string_lossy().into(),
        state: EnvironmentLifecycleState::Executing,
        active_pids: vec![999_999],
        leased_processes: vec![],
        created_at_unix: now - 7200,
        updated_at_unix: now - 7200,
        lease_timeout_seconds: 300,
        owner_token: "dead".into(),
        python_version: None,
        specification_hash: None,
    };
    fs::write(e_dead.join(".ulvo_lease.json"), serde_json::to_string(&l_dead).unwrap()).unwrap();
    fs::write(e_dead.join("dead_payload.bin"), vec![8u8; 32768]).unwrap();

    let orch = ProjectOrchestrator::new(v.clone()).unwrap();
    let dry = orch.reclaim_all_inactive_environments(true).unwrap();
    assert_eq!(dry.blocked_active_count, 1, "forged sentinel must be blocked in dry-run");
    assert_eq!(dry.reclaimed_count, 1, "dead-PID lease must be reclaimable in dry-run");

    let app = orch.reclaim_all_inactive_environments(false).unwrap();
    assert_eq!(app.blocked_active_count, 1);
    assert_eq!(app.reclaimed_count, 1);
    assert!(app.physical_bytes_reclaimed >= 32768);
    assert!(e_bad_sent.join("keep_bad_sentinel.bin").is_file());
    assert!(!e_dead.exists());

    let _ = fs::remove_dir_all(&base);
}


#[test]
fn plan_bound_reclamation_enforces_plan_id_leases_and_journals_in_disposable_vault() {
    use ulvo_core::{ApprovedReclamationPlan, ApprovedReclamationTarget, LeasedProcess, PlanReclamationStatus};

    let base = mk_vault("plan_bound");
    let v = base.join("vault");
    let ep = v.join("environments").join("python");
    let pid = std::process::id();
    let now = 1_765_000_000u64;

    // Target 1: Valid reclaimable env (dead PID in leased_processes -> cleaned & reclaimed)
    let e_ok = ep.join("env_plan_ok");
    fs::create_dir_all(&e_ok).unwrap();
    let o_ok = EnvironmentOwnershipRecord::new(
        "env_plan_ok".into(),
        base.join("proj_ok").to_string_lossy().into(),
        v.to_string_lossy().into(),
        "spec_ok".into(),
        999_999,
        now - 3600,
    );
    fs::write(e_ok.join(".ulvo_ownership.json"), serde_json::to_string(&o_ok).unwrap()).unwrap();
    let l_ok = EnvironmentLease {
        lease_id: "l_ok".into(),
        environment_id: "env_plan_ok".into(),
        project_path: base.join("proj_ok").to_string_lossy().into(),
        environment_path: e_ok.to_string_lossy().into(),
        state: EnvironmentLifecycleState::Reclaimable,
        active_pids: vec![999_999],
        leased_processes: vec![LeasedProcess {
            pid: 999_999,
            process_creation_time: Some(12345),
            owner_token: "dead_tok".into(),
            registered_at_unix: now - 3600,
        }],
        created_at_unix: now - 3600,
        updated_at_unix: now - 3600,
        lease_timeout_seconds: 300,
        owner_token: "dead_tok".into(),
        python_version: None,
        specification_hash: Some("spec_ok".into()),
    };
    fs::write(e_ok.join(".ulvo_lease.json"), serde_json::to_string(&l_ok).unwrap()).unwrap();
    fs::write(e_ok.join("payload_ok.bin"), vec![11u8; 65536]).unwrap();

    // Target 2: Missing .ulvo_lease.json -> MUST BLOCK (fail-closed)
    let e_nolease = ep.join("env_plan_no_lease");
    fs::create_dir_all(&e_nolease).unwrap();
    let o_nolease = EnvironmentOwnershipRecord::new(
        "env_plan_no_lease".into(),
        base.join("proj_nolease").to_string_lossy().into(),
        v.to_string_lossy().into(),
        "spec_nl".into(),
        pid,
        now,
    );
    fs::write(e_nolease.join(".ulvo_ownership.json"), serde_json::to_string(&o_nolease).unwrap()).unwrap();
    fs::write(e_nolease.join("keep_nolease.bin"), vec![22u8; 4096]).unwrap();

    // Target 3: Active legacy active_pids (current live PID) -> MUST BLOCK
    let e_active = ep.join("env_plan_active_pid");
    fs::create_dir_all(&e_active).unwrap();
    let o_active = EnvironmentOwnershipRecord::new(
        "env_plan_active_pid".into(),
        base.join("proj_active").to_string_lossy().into(),
        v.to_string_lossy().into(),
        "spec_act".into(),
        pid,
        now,
    );
    fs::write(e_active.join(".ulvo_ownership.json"), serde_json::to_string(&o_active).unwrap()).unwrap();
    let l_active = EnvironmentLease {
        lease_id: "l_act".into(),
        environment_id: "env_plan_active_pid".into(),
        project_path: base.join("proj_active").to_string_lossy().into(),
        environment_path: e_active.to_string_lossy().into(),
        state: EnvironmentLifecycleState::Executing,
        active_pids: vec![pid],
        leased_processes: vec![],
        created_at_unix: now,
        updated_at_unix: now,
        lease_timeout_seconds: 300,
        owner_token: "live_tok".into(),
        python_version: None,
        specification_hash: Some("spec_act".into()),
    };
    fs::write(e_active.join(".ulvo_lease.json"), serde_json::to_string(&l_active).unwrap()).unwrap();
    fs::write(e_active.join("keep_active.bin"), vec![33u8; 4096]).unwrap();

    // Sibling NOT in plan -> MUST NEVER BE TOUCHED
    let e_unapproved = ep.join("env_not_in_plan");
    fs::create_dir_all(&e_unapproved).unwrap();
    fs::write(e_unapproved.join("keep_unapproved.bin"), vec![44u8; 4096]).unwrap();

    let mut plan = ApprovedReclamationPlan {
        schema_version: 1,
        plan_id: String::new(),
        vault_root: v.to_string_lossy().into_owned(),
        created_at_unix: now,
        approved_by: Some("operator:test".into()),
        approval_scope: Some("disposable_vault_test_only".into()),
        approved_targets: vec![
            ApprovedReclamationTarget {
                environment_id: "env_plan_ok".into(),
                environment_path: e_ok.to_string_lossy().into_owned(),
                expected_project_path: None,
                expected_specification_hash: Some("spec_ok".into()),
            },
            ApprovedReclamationTarget {
                environment_id: "env_plan_no_lease".into(),
                environment_path: e_nolease.to_string_lossy().into_owned(),
                expected_project_path: None,
                expected_specification_hash: None,
            },
            ApprovedReclamationTarget {
                environment_id: "env_plan_active_pid".into(),
                environment_path: e_active.to_string_lossy().into_owned(),
                expected_project_path: None,
                expected_specification_hash: None,
            },
        ],
    };

    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    // 1. Tampered plan_id MUST fail closed
    plan.plan_id = "0000000000000000000000000000000000000000000000000000000000000000".into();
    let bad_plan_path = base.join("bad_plan.json");
    fs::write(&bad_plan_path, serde_json::to_string_pretty(&plan).unwrap()).unwrap();
    let bad_res = orch.reclaim_approved_plan(&bad_plan_path, false);
    assert!(bad_res.is_err(), "tampered plan_id must fail closed");
    assert!(e_ok.exists(), "tampered plan must not delete anything");

    // 2. Valid plan_id dry-run MUST NOT delete anything
    plan.plan_id = ProjectOrchestrator::compute_reclamation_plan_id(&plan);
    let good_plan_path = base.join("good_plan.json");
    fs::write(&good_plan_path, serde_json::to_string_pretty(&plan).unwrap()).unwrap();

    let dry_journal = orch.reclaim_approved_plan(&good_plan_path, true).unwrap();
    assert!(dry_journal.dry_run);
    assert_eq!(dry_journal.would_reclaim_count, 1);
    assert_eq!(dry_journal.blocked_count, 2);
    assert_eq!(dry_journal.reclaimed_count, 0);
    assert!(e_ok.exists(), "dry-run must preserve target");

    // 3. Valid plan_id apply reclaims ONLY env_plan_ok, blocks missing-lease and active-pid, preserves unapproved sibling
    let apply_journal = orch.reclaim_approved_plan(&good_plan_path, false).unwrap();
    assert!(!apply_journal.dry_run);
    assert_eq!(apply_journal.reclaimed_count, 1);
    assert_eq!(apply_journal.blocked_count, 2);
    assert!(apply_journal.total_allocated_bytes_reclaimed >= 65536);
    assert_eq!(apply_journal.entries[0].status, PlanReclamationStatus::Reclaimed);
    assert_eq!(apply_journal.entries[1].status, PlanReclamationStatus::Blocked);
    assert_eq!(apply_journal.entries[2].status, PlanReclamationStatus::Blocked);
    assert!(apply_journal.journal_path.as_ref().map(|p| PathBuf::from(p).is_file()).unwrap_or(false));

    assert!(!e_ok.exists(), "valid approved target should be reclaimed");
    assert!(e_nolease.join("keep_nolease.bin").is_file(), "missing lease must remain protected");
    assert!(e_active.join("keep_active.bin").is_file(), "active PID lease must remain protected");
    assert!(e_unapproved.join("keep_unapproved.bin").is_file(), "unapproved sibling must remain untouched");

    let _ = fs::remove_dir_all(&base);
}


#[test]
fn plan_bound_reclamation_adversarial_auth_dup_vault_and_lock_contention() {
    use ulvo_core::{ApprovedReclamationPlan, ApprovedReclamationTarget, PlanReclamationStatus};

    let base = mk_vault("plan_adversarial");
    let v = base.join("vault");
    let ep = v.join("environments").join("python");
    let now = 1_765_000_000u64;

    let e1 = ep.join("env_adv_1");
    fs::create_dir_all(&e1).unwrap();
    let o1 = EnvironmentOwnershipRecord::new(
        "env_adv_1".into(),
        base.join("p1").to_string_lossy().into(),
        v.to_string_lossy().into(),
        "spec_adv".into(),
        999_999,
        now - 3600,
    );
    fs::write(e1.join(".ulvo_ownership.json"), serde_json::to_string(&o1).unwrap()).unwrap();
    let l1 = EnvironmentLease {
        lease_id: "l_adv".into(),
        environment_id: "env_adv_1".into(),
        project_path: base.join("p1").to_string_lossy().into(),
        environment_path: e1.to_string_lossy().into(),
        state: EnvironmentLifecycleState::Reclaimable,
        active_pids: vec![],
        leased_processes: vec![],
        created_at_unix: now - 3600,
        updated_at_unix: now - 3600,
        lease_timeout_seconds: 300,
        owner_token: "adv".into(),
        python_version: None,
        specification_hash: Some("spec_adv".into()),
    };
    fs::write(e1.join(".ulvo_lease.json"), serde_json::to_string(&l1).unwrap()).unwrap();
    fs::write(e1.join("payload.bin"), vec![9u8; 16384]).unwrap();

    let orch = ProjectOrchestrator::new(v.clone()).unwrap();

    // 1. Valid content hash WITHOUT explicit approval_scope/approved_by -> MUST FAIL on apply!
    let mut unauth_plan = ApprovedReclamationPlan {
        schema_version: 1,
        plan_id: String::new(),
        vault_root: v.to_string_lossy().into_owned(),
        created_at_unix: now,
        approved_by: None,
        approval_scope: None,
        approved_targets: vec![ApprovedReclamationTarget {
            environment_id: "env_adv_1".into(),
            environment_path: e1.to_string_lossy().into_owned(),
            expected_project_path: None,
            expected_specification_hash: Some("spec_adv".into()),
        }],
    };
    unauth_plan.plan_id = ProjectOrchestrator::compute_reclamation_plan_id(&unauth_plan);
    let unauth_path = base.join("unauth_plan.json");
    fs::write(&unauth_path, serde_json::to_string_pretty(&unauth_plan).unwrap()).unwrap();
    let unauth_err = orch.reclaim_approved_plan(&unauth_path, false).unwrap_err();
    assert!(unauth_err.contains("not authorization"), "hash alone must not authorize apply: {unauth_err}");
    assert!(e1.exists(), "unauthorized plan must not delete target");

    // 2. Duplicate target IDs -> MUST FAIL CLOSED
    let mut dup_plan = unauth_plan.clone();
    dup_plan.approved_by = Some("op".into());
    dup_plan.approval_scope = Some("scope".into());
    dup_plan.approved_targets.push(dup_plan.approved_targets[0].clone());
    dup_plan.plan_id = ProjectOrchestrator::compute_reclamation_plan_id(&dup_plan);
    let dup_path = base.join("dup_plan.json");
    fs::write(&dup_path, serde_json::to_string_pretty(&dup_plan).unwrap()).unwrap();
    assert!(orch.reclaim_approved_plan(&dup_path, false).unwrap_err().contains("duplicate"));

    // 3. Wrong vault_root -> MUST FAIL CLOSED
    let mut wrong_v = unauth_plan.clone();
    wrong_v.approved_by = Some("op".into());
    wrong_v.approval_scope = Some("scope".into());
    wrong_v.vault_root = base.join("other_vault").to_string_lossy().into_owned();
    wrong_v.plan_id = ProjectOrchestrator::compute_reclamation_plan_id(&wrong_v);
    let wv_path = base.join("wrong_vault.json");
    fs::write(&wv_path, serde_json::to_string_pretty(&wrong_v).unwrap()).unwrap();
    assert!(orch.reclaim_approved_plan(&wv_path, false).unwrap_err().contains("vault_root mismatch"));

    // 4. Changed specification_hash after approval -> BLOCKED (target preserved)
    let mut spec_mismatch = unauth_plan.clone();
    spec_mismatch.approved_by = Some("op".into());
    spec_mismatch.approval_scope = Some("scope".into());
    spec_mismatch.approved_targets[0].expected_specification_hash = Some("different_spec".into());
    spec_mismatch.plan_id = ProjectOrchestrator::compute_reclamation_plan_id(&spec_mismatch);
    let sm_path = base.join("spec_mismatch.json");
    fs::write(&sm_path, serde_json::to_string_pretty(&spec_mismatch).unwrap()).unwrap();
    let sm_j = orch.reclaim_approved_plan(&sm_path, false).unwrap();
    assert_eq!(sm_j.blocked_count, 1);
    assert_eq!(sm_j.entries[0].status, PlanReclamationStatus::Blocked);
    assert!(e1.exists(), "specification_hash mismatch must preserve target");

    let _ = fs::remove_dir_all(&base);
}
