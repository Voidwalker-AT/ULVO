use std::fs;
use ulvo_core::CleanupVerdict;
use ulvo_discovery::native_ecosystem_session::{
    compute_native_spec_hash, detect_native_ecosystem, run_native_ephemeral_session,
    NativeEcosystemKind,
};

#[test]
fn native_node_ephemeral_session_executes_and_cleans_up() {
    let base = std::env::temp_dir().join(format!("ulvo_ne_node_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let vault = base.join("vault");
    let proj = base.join("node_app");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&proj).unwrap();
    fs::write(proj.join("package.json"), r#"{"name":"node_app","version":"1.0.0"}"#).unwrap();
    fs::write(proj.join("index.js"), "console.log('NODE_NATIVE_OK:' + (6 * 7));").unwrap();

    assert_eq!(detect_native_ecosystem(&proj), Some(NativeEcosystemKind::NodeTypeScript));
    let h1 = compute_native_spec_hash(&proj, NativeEcosystemKind::NodeTypeScript).unwrap();
    assert_eq!(h1.len(), 64);

    let (receipt, stdout, _stderr) = run_native_ephemeral_session(
        &vault,
        &proj,
        NativeEcosystemKind::NodeTypeScript,
        &["node".into(), "index.js".into()],
    )
    .unwrap();
    assert_eq!(receipt.native_exit_code, 0);
    assert_eq!(stdout.trim(), "NODE_NATIVE_OK:42");
    assert_eq!(receipt.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(!vault.join("scratch").join("sessions").join(&receipt.session_id).exists());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn native_dotnet_ephemeral_session_detects_fingerprints_and_executes() {
    let base = std::env::temp_dir().join(format!("ulvo_ne_dotnet_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let vault = base.join("vault");
    let proj = base.join("dotnet_app");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&proj).unwrap();
    fs::write(
        proj.join("App.csproj"),
        r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net8.0</TargetFramework></PropertyGroup></Project>"#,
    )
    .unwrap();

    assert_eq!(detect_native_ecosystem(&proj), Some(NativeEcosystemKind::DotNetCSharp));
    let h1 = compute_native_spec_hash(&proj, NativeEcosystemKind::DotNetCSharp).unwrap();
    assert_eq!(h1.len(), 64);

    let (receipt, stdout, _stderr) = run_native_ephemeral_session(
        &vault,
        &proj,
        NativeEcosystemKind::DotNetCSharp,
        &["dotnet".into(), "--version".into()],
    )
    .unwrap();
    assert_eq!(receipt.native_exit_code, 0);
    assert!(!stdout.trim().is_empty());
    assert_eq!(receipt.cleanup_verdict, CleanupVerdict::ReclaimedSuccess);
    assert!(!vault.join("scratch").join("sessions").join(&receipt.session_id).exists());

    let _ = fs::remove_dir_all(&base);
}
