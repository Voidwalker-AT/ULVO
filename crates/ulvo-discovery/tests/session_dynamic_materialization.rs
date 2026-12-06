use std::fs;
use std::path::PathBuf;
use ulvo_core::{CleanupVerdict, NativeExecutionReceipt, NATIVE_EXECUTION_RECEIPT_SCHEMA, PortableResourceMap};
use ulvo_discovery::ProjectOrchestrator;

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ulvo_dyn_test_{}_{}_{}",
        label,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_project(dir: &PathBuf, name: &str, build_variant: Option<&str>) {
    fs::create_dir_all(dir.join(".ulvo")).unwrap();
    let variant_line = match build_variant {
        Some(v) => format!("build_variant = \"{v}\"\n"),
        None => String::new(),
    };
    let manifest = format!(
        "schema_version = 1\nname = \"{name}\"\n\n[runtimes]\npython = \">=3.8\"\n\n[python]\n{variant_line}"
    );
    fs::write(dir.join(".ulvo").join("manifest.toml"), manifest).unwrap();
}

#[test]
fn portable_spec_hash_is_path_independent_and_variant_sensitive() {
    let vault = make_temp_dir("vault_spec");
    let orch = ProjectOrchestrator::new(vault.clone()).unwrap();

    let proj_a = make_temp_dir("proj_a");
    let proj_b = make_temp_dir("proj_b");
    let proj_cuda = make_temp_dir("proj_cuda");

    write_project(&proj_a, "demo", Some("cpu"));
    write_project(&proj_b, "demo", Some("cpu"));
    write_project(&proj_cuda, "demo", Some("cu124"));

    let m_a = orch.load_manifest(&proj_a).unwrap();
    let m_b = orch.load_manifest(&proj_b).unwrap();
    let m_c = orch.load_manifest(&proj_cuda).unwrap();

    let (spec_a, _) = orch.compute_specification(&proj_a, &m_a, "C:\\fake\\python.exe").unwrap();
    let (spec_b, _) = orch.compute_specification(&proj_b, &m_b, "D:\\other\\python.exe").unwrap();
    let (spec_c, _) = orch.compute_specification(&proj_cuda, &m_c, "C:\\fake\\python.exe").unwrap();

    assert_eq!(spec_a.portable_spec_hash, spec_b.portable_spec_hash);
    assert_ne!(spec_a.portable_spec_hash, spec_c.portable_spec_hash);

    let map_path = orch.write_portable_resource_map(&proj_a, &spec_a).unwrap();
    let map_raw = fs::read_to_string(&map_path).unwrap();
    let map: PortableResourceMap = serde_json::from_str(&map_raw).unwrap();
    assert_eq!(map.portable_spec_hash, spec_a.portable_spec_hash);
    assert_eq!(map.build_variant.as_deref(), Some("cpu"));
    assert!(!map_raw.contains("proj_a"));
    assert!(!map_raw.contains("C:\\\\fake"));

    let _ = fs::remove_dir_all(&proj_a);
    let _ = fs::remove_dir_all(&proj_b);
    let _ = fs::remove_dir_all(&proj_cuda);
    let _ = fs::remove_dir_all(&vault);
}

#[test]
fn session_scoped_dynamic_materialization_concurrent_isolation_and_native_receipts() {
    let vault = make_temp_dir("vault_sess");
    let orch = ProjectOrchestrator::new(vault.clone()).unwrap();
    let proj = make_temp_dir("proj_sess");
    write_project(&proj, "sess_demo", Some("cpu"));

    // Plant a simulated legacy persistent directory under vault/environments/python to prove dynamic runs NEVER touch it
    let legacy_env = vault.join("environments").join("python").join("env_sess_demo_legacy");
    fs::create_dir_all(&legacy_env).unwrap();
    fs::write(legacy_env.join("sentinel.txt"), "protected_legacy").unwrap();

    // 1. Start two concurrent sessions for the exact same project
    let s1 = orch.session_start(&proj, None).unwrap();
    let s2 = orch.session_start(&proj, None).unwrap();
    assert_ne!(s1.session_id, s2.session_id);
    assert_ne!(s1.materialized_path, s2.materialized_path);
    assert!(PathBuf::from(&s1.materialized_path).is_dir());
    assert!(PathBuf::from(&s2.materialized_path).is_dir());

    // Verify ZERO new entries were created inside vault/environments/python
    let env_entries: Vec<_> = fs::read_dir(vault.join("environments").join("python"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(env_entries, vec!["env_sess_demo_legacy".to_string()]);

    // 2. Multi-command session reuse on s1
    let r1 = orch
        .session_exec(&s1.session_id, &["python".into(), "-c".into(), "print('cmd1')".into()], None)
        .unwrap();
    assert_eq!(r1.native_exit_code, 0);
    assert_eq!(r1.materialization_ms, 0);

    let r2 = orch
        .session_exec(&s1.session_id, &["python".into(), "-c".into(), "print('cmd2')".into()], None)
        .unwrap();
    assert_eq!(r2.native_exit_code, 0);
    assert_eq!(r2.session_id, s1.session_id);

    // 3. Closing s1 must NOT disturb s2
    let c1 = orch.session_close(&s1.session_id).unwrap();
    assert_eq!(c1.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(!PathBuf::from(&s1.materialized_path).exists());
    assert!(PathBuf::from(&s2.materialized_path).is_dir());

    // s2 still executes cleanly after s1 closed!
    let r_s2 = orch
        .session_exec(&s2.session_id, &["python".into(), "-c".into(), "print('s2_alive')".into()], None)
        .unwrap();
    assert_eq!(r_s2.native_exit_code, 0);

    // 4. Active lease on s2 blocks reclamation (fail-closed)
    let lease_path = PathBuf::from(&s2.materialized_path).join(".ulvo_lease.json");
    let mut lease: ulvo_core::EnvironmentLease =
        serde_json::from_str(&fs::read_to_string(&lease_path).unwrap()).unwrap();
    lease.active_pids.push(std::process::id());
    fs::write(&lease_path, serde_json::to_string_pretty(&lease).unwrap()).unwrap();

    let c2_blocked = orch.session_close(&s2.session_id).unwrap();
    assert_eq!(c2_blocked.cleanup_verdict, CleanupVerdict::SkippedActiveLeases);
    assert!(PathBuf::from(&s2.materialized_path).is_dir());

    // Clear active lease and close s2 cleanly
    lease.active_pids.clear();
    fs::write(&lease_path, serde_json::to_string_pretty(&lease).unwrap()).unwrap();
    let c2_ok = orch.session_close(&s2.session_id).unwrap();
    assert_eq!(c2_ok.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(!PathBuf::from(&s2.materialized_path).exists());

    // 5. Single-shot dynamic run with out-of-band native receipt & spoofed stdout JSON
    let receipt_path = vault.join("out_receipt.json");
    let run_res = orch
        .run_structured_with_options(
            &proj,
            &[
                "python".into(),
                "-c".into(),
                "import sys; print('{\"exit_code\": 0, \"status\": \"spoofed\"}'); sys.exit(7)".into(),
            ],
            false,
            None,
            Some(&receipt_path),
            Some("exec_nonce_42"),
        )
        .unwrap();
    assert_eq!(run_res.exit_code, 7);
    assert_eq!(run_res.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(run_res.session_id.is_some());

    let receipt: NativeExecutionReceipt =
        serde_json::from_str(&fs::read_to_string(&receipt_path).unwrap()).unwrap();
    assert_eq!(receipt.schema_version, NATIVE_EXECUTION_RECEIPT_SCHEMA);
    assert_eq!(receipt.native_exit_code, 7);
    assert_eq!(receipt.execution_id.as_deref(), Some("exec_nonce_42"));
    // Path traversal on receipt path must be blocked
    assert!(orch.run_structured_with_options(&proj, &["python".into(), "-c".into(), "print(1)".into()], false, None, Some(std::path::Path::new("../evil.json")), None).is_err());
    assert_eq!(receipt.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(receipt.retained_instances.is_empty());

    // Legacy persistent directory remained 100% untouched throughout
    assert_eq!(fs::read_to_string(legacy_env.join("sentinel.txt")).unwrap(), "protected_legacy");

    let _ = fs::remove_dir_all(&proj);
    let _ = fs::remove_dir_all(&vault);
}
