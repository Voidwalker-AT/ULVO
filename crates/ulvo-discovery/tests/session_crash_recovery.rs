use std::fs;
use std::path::PathBuf;
use ulvo_core::{
    CleanupVerdict, EnvironmentOwnershipRecord, SessionRecord, SessionStatus,
};
use ulvo_discovery::ProjectOrchestrator;

fn mk_vault(label: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("ulvo_scr_{}_{}", label, std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("vault").join("scratch").join("sessions")).unwrap();
    base
}

fn write_materializing_session(
    scratch_sessions: &PathBuf,
    sid: &str,
    owner_pid: u32,
    corrupt_ownership: bool,
) -> PathBuf {
    let sdir = scratch_sessions.join(sid);
    let env_dir = sdir.join("env");
    fs::create_dir_all(&env_dir).unwrap();
    fs::write(env_dir.join("partial_pkg.bin"), vec![42u8; 8192]).unwrap();

    let inst_id = format!("inst_{sid}");
    if corrupt_ownership {
        fs::write(sdir.join(".ulvo_session_ownership.json"), "{ corrupted ownership").unwrap();
    } else {
        let own = EnvironmentOwnershipRecord::new(
            inst_id.clone(),
            scratch_sessions.parent().unwrap().to_string_lossy().into_owned(),
            scratch_sessions.to_string_lossy().into_owned(),
            "spec_crash_test".into(),
            owner_pid,
            1_765_000_000,
        );
        fs::write(
            sdir.join(".ulvo_session_ownership.json"),
            serde_json::to_string_pretty(&own).unwrap(),
        )
        .unwrap();
    }

    let rec = SessionRecord {
        schema_version: 1,
        session_id: sid.into(),
        instance_id: inst_id,
        project_root: scratch_sessions.parent().unwrap().to_string_lossy().into_owned(),
        project_name: "crash_fixture".into(),
        spec_hash: "spec_crash_test".into(),
        portable_spec_hash: "pspec_crash_test".into(),
        runtime_executable: "python".into(),
        materialized_path: env_dir.to_string_lossy().into_owned(),
        scratch_root: scratch_sessions.to_string_lossy().into_owned(),
        owner_pid,
        owner_pid_creation_time: None,
        created_at_unix: 1_765_000_000,
        updated_at_unix: 1_765_000_000,
        status: SessionStatus::Materializing,
        command_count: 0,
        materialization_ms: 0,
        resolved_resources: vec![],
    };
    fs::write(
        sdir.join(".ulvo_session.json"),
        serde_json::to_string_pretty(&rec).unwrap(),
    )
    .unwrap();
    sdir
}

#[test]
fn interrupted_materialization_recovery_protects_live_and_corrupt_while_reclaiming_abandoned() {
    let base = mk_vault("main");
    let v = base.join("vault");
    let ss = v.join("scratch").join("sessions");

    // 1. Abandoned interrupted Materializing session (dead PID 999_999) -> discoverable & reclaimed
    let s_dead = write_materializing_session(&ss, "sess_dead_mat_01", 999_999, false);

    // 2. Active in-flight Materializing session (current live PID) -> protected
    let s_live = write_materializing_session(&ss, "sess_live_mat_02", std::process::id(), false);

    // 3. Corrupted ownership Materializing session -> fail closed (NOT deleted)
    let s_corrupt = write_materializing_session(&ss, "sess_corrupt_mat_03", 999_999, true);

    let orch = ProjectOrchestrator::new(v.clone()).unwrap();
    let listed = orch.session_list().unwrap();
    assert_eq!(listed.len(), 3, "all 3 materializing sessions must be discoverable");

    // Live session close MUST skip
    let live_rep = orch.session_close("sess_live_mat_02").unwrap();
    assert_eq!(live_rep.cleanup_verdict, CleanupVerdict::SkippedActiveLeases);
    assert!(s_live.exists());

    // Corrupted ownership close MUST fail closed
    assert!(orch.session_close("sess_corrupt_mat_03").is_err());
    assert!(s_corrupt.exists());

    // Prune stale sessions reclaims ONLY sess_dead_mat_01
    let pruned = orch.session_reclaim_stale().unwrap();
    assert_eq!(pruned, 1);
    assert!(!s_dead.exists(), "abandoned materializing session must be reclaimed");
    assert!(s_live.exists(), "live materializing session must remain protected");
    assert!(s_corrupt.exists(), "corrupted ownership session must remain protected");

    // Idempotent second prune reclaims 0
    assert_eq!(orch.session_reclaim_stale().unwrap(), 0);

    let _ = fs::remove_dir_all(&base);
}
