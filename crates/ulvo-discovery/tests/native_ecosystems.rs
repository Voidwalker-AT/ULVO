use std::fs;
use std::time::Duration;
use ulvo_core::{CleanupVerdict, EnvironmentLifecycleState};
use ulvo_discovery::native_ecosystem_session::{
    compute_native_spec_hash, detect_native_ecosystem, run_native_ephemeral_session,
    run_native_ephemeral_session_with_options, NativeEcosystemKind,
};

#[test]
fn node_session_isolates_mutations_resolves_runtime_and_handles_concurrent_sessions() {
    let base = std::env::temp_dir().join(format!("ulvo_ne_node_adv_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let vault = base.join("vault");
    let proj = base.join("node_app");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&proj).unwrap();
    fs::write(proj.join("package.json"), r#"{"name":"node_app","version":"1.0.0"}"#).unwrap();
    // Script mutates its own working directory (creating node_modules/mutated.txt) — original project MUST stay clean!
    fs::write(
        proj.join("index.js"),
        "const fs=require('fs'); fs.mkdirSync('node_modules',{recursive:true}); fs.writeFileSync('node_modules/mutated.txt','x'); console.log('NODE_ISO_OK:' + process.env.ULVO_NATIVE_SESSION_ID);",
    )
    .unwrap();

    assert_eq!(detect_native_ecosystem(&proj), Some(NativeEcosystemKind::NodeTypeScript));

    let v1 = vault.clone();
    let p1 = proj.clone();
    let t1 = std::thread::spawn(move || {
        run_native_ephemeral_session_with_options(
            &v1,
            &p1,
            NativeEcosystemKind::NodeTypeScript,
            &["node".into(), "index.js".into()],
            Some("exec_caller_1"),
            Duration::from_secs(30),
        )
        .unwrap()
    });
    let (r2, out2, _) = run_native_ephemeral_session_with_options(
        &vault,
        &proj,
        NativeEcosystemKind::NodeTypeScript,
        &["node".into(), "index.js".into()],
        Some("exec_caller_2"),
        Duration::from_secs(30),
    )
    .unwrap();
    let (r1, out1, _) = t1.join().unwrap();

    assert_ne!(r1.session_id, r2.session_id, "concurrent sessions must have unique session IDs");
    assert_eq!(r1.execution_id.as_deref(), Some("exec_caller_1"));
    assert_eq!(r2.execution_id.as_deref(), Some("exec_caller_2"));
    assert_eq!(r1.native_exit_code, 0);
    assert_eq!(r2.native_exit_code, 0);
    assert!(out1.contains(&r1.session_id));
    assert!(out2.contains(&r2.session_id));
    assert_eq!(r1.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert_eq!(r1.lease_state, EnvironmentLifecycleState::Reclaimed);
    assert!(r1.resolved_resources.iter().any(|x| x.starts_with("runtime:node:") && x.contains('@')));
    assert!(!proj.join("node_modules").exists(), "original project must NOT be mutated by session execution");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn node_session_enforces_timeout_and_records_timed_out_receipt() {
    let base = std::env::temp_dir().join(format!("ulvo_ne_timeout_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let vault = base.join("vault");
    let proj = base.join("slow_app");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&proj).unwrap();
    fs::write(proj.join("package.json"), r#"{"name":"slow_app","version":"1.0.0"}"#).unwrap();

    let (receipt, _, _) = run_native_ephemeral_session_with_options(
        &vault,
        &proj,
        NativeEcosystemKind::NodeTypeScript,
        &["node".into(), "-e".into(), "setTimeout(()=>{}, 10000)".into()],
        Some("exec_timeout_probe"),
        Duration::from_millis(500),
    )
    .unwrap();

    assert!(receipt.timed_out, "timeout must be recorded in receipt");
    assert_eq!(receipt.native_exit_code, 124);
    assert_eq!(receipt.execution_id.as_deref(), Some("exec_timeout_probe"));
    assert_eq!(receipt.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(!vault.join("scratch").join("sessions").join(&receipt.session_id).exists());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn dotnet_session_fingerprints_transitive_props_and_isolates_real_csharp_build() {
    let base = std::env::temp_dir().join(format!("ulvo_ne_dotnet_adv_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let vault = base.join("vault");
    let proj = base.join("cs_app");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&proj).unwrap();
    fs::write(
        proj.join("App.csproj"),
        r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net8.0</TargetFramework><ImplicitUsings>enable</ImplicitUsings></PropertyGroup></Project>"#,
    )
    .unwrap();
    fs::write(proj.join("Program.cs"), "Console.WriteLine(\"DOTNET_ISO_OK:\" + (12 * 12));").unwrap();

    let h_before = compute_native_spec_hash(&proj, NativeEcosystemKind::DotNetCSharp).unwrap();
    fs::write(proj.join("Directory.Build.props"), "<Project></Project>").unwrap();
    let h_after = compute_native_spec_hash(&proj, NativeEcosystemKind::DotNetCSharp).unwrap();
    assert_ne!(h_before, h_after, "Directory.Build.props must affect transitive spec hash");

    let (receipt, stdout, stderr) = run_native_ephemeral_session(
        &vault,
        &proj,
        NativeEcosystemKind::DotNetCSharp,
        &["dotnet".into(), "run".into(), "--no-restore".into()],
    )
    .unwrap_or_else(|_| {
        // Fallback if first-time restore is required on net8.0
        run_native_ephemeral_session(
            &vault,
            &proj,
            NativeEcosystemKind::DotNetCSharp,
            &["dotnet".into(), "run".into()],
        )
        .unwrap()
    });
    // If --no-restore failed with non-zero exit, run with restore
    let (receipt, stdout, _stderr) = if receipt.native_exit_code != 0 {
        run_native_ephemeral_session(
            &vault,
            &proj,
            NativeEcosystemKind::DotNetCSharp,
            &["dotnet".into(), "run".into()],
        )
        .unwrap()
    } else {
        (receipt, stdout, stderr)
    };

    assert_eq!(receipt.native_exit_code, 0, "dotnet run stdout={stdout}");
    assert!(stdout.contains("DOTNET_ISO_OK:144"), "unexpected stdout: {stdout}");
    assert!(receipt.resolved_resources.iter().any(|x| x.starts_with("runtime:dotnet:") && x.contains('@')));
    assert_eq!(receipt.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(!proj.join("bin").exists(), "original project bin/ must NOT be created");
    assert!(!proj.join("obj").exists(), "original project obj/ must NOT be created");

    let _ = fs::remove_dir_all(&base);
}


#[test]
fn node_session_kills_grandchild_process_tree_on_timeout_and_reuses_canonical_npm_cache() {
    let base = std::env::temp_dir().join(format!("ulvo_ne_tree_cache_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let vault = base.join("vault");
    let proj = base.join("tree_app");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&proj).unwrap();
    fs::write(proj.join("package.json"), r#"{"name":"tree_app","version":"1.0.0"}"#).unwrap();

    // Spawn a child node process that spawns a grandchild node process and prints grandchild PID
    let marker_file = base.join("grandchild_pid.txt");
    let script = format!(
        "const {{spawn}}=require('child_process'), fs=require('fs'); const gc=spawn(process.execPath,['-e','setTimeout(()=>{{}},30000)'],{{stdio:'ignore'}}); fs.writeFileSync({}, String(gc.pid)); setTimeout(()=>{{}},30000);",
        serde_json::to_string(&marker_file.to_string_lossy().into_owned()).unwrap()
    );

    let (receipt, _, _) = run_native_ephemeral_session_with_options(
        &vault,
        &proj,
        NativeEcosystemKind::NodeTypeScript,
        &["node".into(), "-e".into(), script],
        Some("exec_tree_kill"),
        Duration::from_millis(1200),
    )
    .unwrap();

    assert!(receipt.timed_out);
    assert_eq!(receipt.native_exit_code, 124);
    assert_eq!(receipt.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);

    assert!(marker_file.is_file(), "grandchild PID marker file must be written before timeout");
    let gc_pid: u32 = fs::read_to_string(&marker_file)
        .expect("read grandchild marker")
        .trim()
        .parse()
        .expect("parse grandchild PID");
    std::thread::sleep(Duration::from_millis(150));
    let liveness = ulvo_adapters::check_process_liveness(gc_pid, None);
    assert!(!liveness.blocks_reclamation(), "grandchild PID {gc_pid} must be terminated on timeout (got {liveness:?})");

    // Verify canonical npm cache path in vault (shared across sessions, NOT session-local)
    let expected_cache = vault.join("packages").join("node").join("npm-cache");
    assert!(expected_cache.is_dir(), "canonical npm cache must live under vault/packages/node/npm-cache");
    assert!(receipt.resolved_resources.iter().any(|r| r.starts_with("cache:npm:")));

    let _ = fs::remove_dir_all(&base);
}


#[test]
fn node_session_parent_exit_with_descendant_retaining_stdout_does_not_hang_and_kills_tree() {
    let base = std::env::temp_dir().join(format!("ulvo_ne_adv_stdout_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let vault = base.join("vault");
    let proj = base.join("adv_app");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&proj).unwrap();
    fs::write(proj.join("package.json"), r#"{"name":"adv_app","version":"1.0.0"}"#).unwrap();

    // 1. Immediate child exit
    let (imm_receipt, _, _) = run_native_ephemeral_session_with_options(
        &vault,
        &proj,
        NativeEcosystemKind::NodeTypeScript,
        &["node".into(), "-e".into(), "process.exit(0)".into()],
        Some("exec_imm_exit"),
        Duration::from_secs(10),
    )
    .unwrap();
    assert!(!imm_receipt.timed_out);
    assert_eq!(imm_receipt.native_exit_code, 0);
    assert_eq!(imm_receipt.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);

    // 2. Parent spawns descendant inheriting stdout/stderr and exits immediately
    let marker_file = base.join("retained_gc_pid.txt");
    let script = format!(
        "const {{spawn}}=require('child_process'), fs=require('fs'); const gc=spawn(process.execPath,['-e','setTimeout(()=>{{}},15000)'],{{stdio:'inherit'}}); fs.writeFileSync({}, String(gc.pid)); process.exit(0);",
        serde_json::to_string(&marker_file.to_string_lossy().into_owned()).unwrap()
    );
    let start = std::time::Instant::now();
    let (receipt, _, _) = run_native_ephemeral_session_with_options(
        &vault,
        &proj,
        NativeEcosystemKind::NodeTypeScript,
        &["node".into(), "-e".into(), script],
        Some("exec_parent_exit_retained_stdout"),
        Duration::from_secs(10),
    )
    .unwrap();
    assert!(start.elapsed() < Duration::from_secs(5), "parent exit must not hang waiting on descendant stdout handle");
    assert!(!receipt.timed_out);
    assert_eq!(receipt.native_exit_code, 0);
    assert_eq!(receipt.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(marker_file.is_file(), "descendant PID marker must be written");
    let gc_pid: u32 = fs::read_to_string(&marker_file).unwrap().trim().parse().unwrap();
    std::thread::sleep(Duration::from_millis(150));
    let liveness = ulvo_adapters::check_process_liveness(gc_pid, None);
    assert!(!liveness.blocks_reclamation(), "descendant PID {gc_pid} must be terminated on parent exit (got {liveness:?})");

    let _ = fs::remove_dir_all(&base);
}
