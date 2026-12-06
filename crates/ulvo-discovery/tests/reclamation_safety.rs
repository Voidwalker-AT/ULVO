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
