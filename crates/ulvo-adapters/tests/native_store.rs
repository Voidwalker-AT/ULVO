use std::{collections::BTreeMap, path::PathBuf};
use ulvo_adapters::{native_store::*, shadow_resolution::{DecisionClass, Reason}, GatewayResolver};
use ulvo_core::{Abi, Architecture, Backend, Ecosystem, MemoryVaultRegistry, Ownership, Platform,
    Provenance, Resource, ResourceKind, UnifiedResourceRecord, VerificationStatus, VaultRegistry};

fn resource(eco:Ecosystem)->Resource {
    let mut r=Resource::new(ResourceKind::Executable,eco,"fixture",Some("1".into()),
        Platform::Windows,Architecture::X86_64,Backend::Windows,Abi::None,None,Some("uv".into()),
        Ownership::Managed,VerificationStatus::Verified,Some(Provenance {source_type:"offline-fixture".into(),
            canonical_url:None,expected_sha256:None,actual_sha256:None,manifest_path:None,notes:None}),vec![]);
    r.storage_profile=Some(UnifiedResourceRecord::new("fixture","uv",true));r
}
fn python()->PythonIdentity {
    PythonIdentity {implementation:"cpython".into(),version:"3.11.13".into(),python_tag:"cp311".into(),
        abi:"cp311".into(),platform:"win_amd64".into(),executable:PathBuf::from("fixture/python.exe")}
}
fn wheel()->WheelEvidence {
    WheelEvidence {name:"colorama".into(),version:"0.4.6".into(),tags:vec!["py2.py3-none-any".into()],
        editable:false,installer:Some("uv".into()),metadata_sha256:"a".repeat(64),local_source_sha256:None}
}
fn cargo()->CargoSnapshot {
    CargoSnapshot {cargo:"fixture/cargo.exe".into(),cargo_version:"cargo 1.96.0".into(),
        rustc:"fixture/rustc.exe".into(),rustc_version:"1.96.0".into(),host:"x86_64-pc-windows-gnu".into(),
        requested_target:"x86_64-pc-windows-gnu".into(),cargo_home:"fixture/cargo".into(),
        rustup_home:"fixture/rustup".into(),configured_toolchain:Some("1.96.0-x86_64-pc-windows-gnu".into()),
        registry:"fixture/cargo/registry".into(),git_cache:"fixture/cargo/git".into(),
        target_directory:Some("fixture/target".into()),profile:"dev".into(),features:vec![],
        linker:Some("gcc".into()),configuration_sha256:"a".repeat(64),unsupported_configuration:false,duration_micros:1}
}
#[test] fn pure_wheel_tags_and_exact_cpython_abi() {
    let p=python();
    assert_eq!(wheel_compatible("py2.py3-none-any",&p),Some(true));
    assert_eq!(wheel_compatible("cp311-cp311-win_amd64",&p),Some(true));
    assert_eq!(wheel_compatible("cp310-cp310-win_amd64",&p),Some(false));
    assert_eq!(wheel_compatible("cp311-cp311-win32",&p),Some(false));
    assert_eq!(wheel_compatible("cp39-abi3-win_amd64",&p),None);
    assert_eq!(wheel_compatible("garbage",&p),None);
}
#[test] fn wheel_metadata_never_authenticates_bytes() {
    let r=resource(Ecosystem::Python);let w=wheel();
    let d=resolve_uv_wheel(&r,&r,&w,&w,&python(),Some("owned-native-cache"));
    assert_eq!(d.class,DecisionClass::UnknownCompatibility);
    assert!(d.candidates[0].reasons.contains(&Reason::Verification));
    assert!(!d.candidates[0].physical_sharing_permitted);
}
#[test] fn python_version_abi_cuda_and_mutability_rejected() {
    let r=resource(Ecosystem::Python);let w=wheel();let mut v=w.clone();
    v.version="0.4.5".into();
    assert_eq!(resolve_uv_wheel(&r,&r,&w,&v,&python(),Some("native")).class,DecisionClass::Incompatible);
    v=w.clone();v.tags=vec!["cp310-cp310-win_amd64".into()];
    assert_eq!(resolve_uv_wheel(&r,&r,&w,&v,&python(),Some("native")).class,DecisionClass::Incompatible);
    v=w.clone();v.editable=true;
    assert_eq!(resolve_uv_wheel(&r,&r,&w,&v,&python(),Some("native")).class,DecisionClass::Incompatible);
    let mut a=w.clone();a.name="torch".into();a.version="2.5.1+cu124".into();
    let mut b=a.clone();b.version="2.5.1+cu121".into();
    assert_eq!(resolve_uv_wheel(&r,&r,&a,&b,&python(),Some("native")).class,DecisionClass::Incompatible);
}
#[test] fn missing_wheel_metadata_or_owner_fails_closed() {
    let r=resource(Ecosystem::Python);let w=wheel();let mut v=w.clone();v.installer=None;
    assert_eq!(resolve_uv_wheel(&r,&r,&w,&v,&python(),None).class,DecisionClass::UnknownCompatibility);
    assert!(read_wheel_metadata(&std::env::temp_dir().join("ulvo-nonexistent-wheel-metadata")).is_err());
}
#[test] fn bounded_metadata_tracks_installer_and_editable_provenance() {
    let root=std::env::temp_dir().join(format!("ulvo-native-metadata-{}",std::process::id()));
    assert!(!root.exists());std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("METADATA"),"Name: example\nVersion: 1.0\n").unwrap();
    std::fs::write(root.join("WHEEL"),"Tag: py3-none-any\n").unwrap();
    std::fs::write(root.join("INSTALLER"),"uv\n").unwrap();
    std::fs::write(root.join("direct_url.json"),r#"{"dir_info":{"editable":true},"url":"file:///private/not-exported"}"#).unwrap();
    let w=read_wheel_metadata(&root).unwrap();assert!(w.editable);assert_eq!(w.installer.as_deref(),Some("uv"));
    assert!(w.local_source_sha256.is_none());assert_eq!(w.metadata_sha256.len(),64);
    assert!(!serde_json::to_string(&w).unwrap().contains("private/not-exported"));
    std::fs::write(root.join("WHEEL"),"Tag: py3-none-any\n".repeat(65)).unwrap();
    assert!(read_wheel_metadata(&root).is_err());
    std::fs::remove_dir_all(&root).unwrap();
}
#[test] fn cargo_missing_inputs_and_unqualified_config_are_unknown() {
    let r=resource(Ecosystem::Rust);let c=cargo();
    assert_eq!(resolve_cargo_build(&r,&r,&c,&c,None,None).class,DecisionClass::UnknownCompatibility);
    let mut other=c.clone();other.unsupported_configuration=true;
    assert_eq!(resolve_cargo_build(&r,&r,&c,&other,Some("inputs"),Some("inputs")).class,DecisionClass::UnknownCompatibility);
}
#[test] fn cargo_target_flags_profile_features_and_inputs_differ() {
    let r=resource(Ecosystem::Rust);let c=cargo();
    let mut v=c.clone();v.requested_target="x86_64-pc-windows-msvc".into();
    assert_eq!(resolve_cargo_build(&r,&r,&c,&v,Some("inputs"),Some("inputs")).class,DecisionClass::Incompatible);
    for field in ["profile","features","flags"] {
        let mut v=c.clone();
        match field {"profile"=>v.profile="release".into(),"features"=>v.features.push("extra".into()),_=>()}
        // Discovery hashes these settings. Direct snapshot tampering is not an
        // authentication API; build inputs remain independently required.
        v.configuration_sha256="b".repeat(64);
        assert_eq!(resolve_cargo_build(&r,&r,&c,&v,Some("inputs"),Some("inputs")).class,DecisionClass::Incompatible);
    }
    assert_eq!(resolve_cargo_build(&r,&r,&c,&c,Some("one"),Some("two")).class,DecisionClass::Incompatible);
}
#[test] fn diagnostic_projection_contains_no_native_paths() {
    let s=NativeSummary {manager:NativeManager::Cargo,configuration_observed:true,runtime_observed:true,
        complete_build_inputs:false,duration_micros:1};
    let text=serde_json::to_string(&s).unwrap();
    assert!(!text.contains("fixture/") && !text.contains("configuration_sha256"));
    assert!(serde_json::from_str::<NativeSummary>(&text).is_ok());
}
#[test] fn missing_tools_do_not_create_stores() {
    let root=std::env::temp_dir().join("ulvo-not-a-native-store");
    assert!(!root.exists());
    assert!(discover_uv(&root.join("uv.exe"),None,&root,&[],&BTreeMap::new()).is_err());
    assert!(discover_cargo(&root.join("cargo.exe"),&root.join("rustc.exe"),&root,&[],&BTreeMap::new()).is_err());
    assert!(!root.exists());
}
#[test] fn excessive_cargo_ancestry_is_unknown_before_native_probes() {
    let mut deep=PathBuf::from(if cfg!(windows){"C:/"}else{"/"});
    for _ in 0..66 {deep.push("unqualified");}
    let error=discover_cargo(&deep.join("cargo.exe"),&deep.join("rustc.exe"),&deep,&[],&BTreeMap::new()).unwrap_err();
    assert!(error.contains("ancestry exceeds supported bound"));
}
#[test] fn empty_gateway_preserves_legacy_failure_and_shadow_privacy() {
    let registry=MemoryVaultRegistry::default();let gateway=GatewayResolver::new(&registry);
    assert!(gateway.build_command("missing-private-selector",&[]).is_err());
    let (command,shadow)=gateway.build_command_with_shadow("missing-private-selector",&[]);
    assert!(command.is_err());assert!(shadow.native.is_none());
    assert_eq!(shadow.decision.class,DecisionClass::NotFound);
    assert!(!serde_json::to_string(&shadow).unwrap().contains("private-selector"));
}

/// Explicitly invoked qualification only; regular tests never inspect live
/// native caches or execute a discovered host tool.
#[test] #[ignore="requires operator-owned Phase 1 fixture root and managed executables"]
fn native_operational_qualification() {
    let root=PathBuf::from(std::env::var_os("ULVO_PHASE1_ROOT").expect("qualification root"));
    assert_eq!(std::fs::read_to_string(root.join("OWNER")).unwrap(),"ULVO_PHASE1_5bae4978954d4b268d54e4212df00547");
    let repo=PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().to_path_buf();
    let uv=repo.join("vault/bin/uv.exe");
    // Resolve the inspected managed alias explicitly. Discovery rejects
    // unqualified reparse traversal; no alias is modified.
    let python=repo.join("vault/runtimes/python/cpython-3.11-windows-x86_64-none/python.exe").canonicalize().unwrap();
    let tools=repo.join("vault/runtimes/rust/rustup/toolchains/1.96.0-x86_64-pc-windows-gnu/bin");
    let mut env=BTreeMap::new();
    env.insert("UV_CACHE_DIR".into(),root.join("env-cache").display().to_string());
    env.insert("UV_NO_CACHE".into(),"false".into());
    let config=root.join("uv.toml");
    std::fs::write(&config,format!("cache-dir = '{}'\n",root.join("config-cache").display())).unwrap();
    let cli_cache=root.join("cli-cache");
    let args=vec!["--config-file".into(),config.display().to_string(),"--cache-dir".into(),cli_cache.display().to_string()];
    let u=discover_uv(&uv,Some(&python),&root,&args,&env).unwrap();
    assert_eq!(u.effective_cache,cli_cache);assert_eq!(u.python.as_ref().unwrap().abi,"cp311");
    assert!(!cli_cache.exists(),"cache-root query must not provision its missing cache");
    let e=discover_uv(&uv,None,&root,&["--config-file".into(),config.display().to_string()],&env).unwrap();
    assert_eq!(e.effective_cache,root.join("env-cache"));
    assert!(discover_uv(&uv,None,&root,&["--no-cache".into()],&env).is_err());
    assert!(discover_uv(&uv,None,&root,&["pip".into(),"--project".into(),root.display().to_string()],&env).is_err());
    let mut project_env=env.clone();project_env.insert("UV_PROJECT".into(),root.display().to_string());
    assert!(discover_uv(&uv,None,&root,&["pip".into(),"list".into()],&project_env).is_err());
    env.insert("UV_NO_CACHE".into(),"true".into());
    assert!(discover_uv(&uv,None,&root,&[],&env).is_err());
    env.insert("UV_NO_CACHE".into(),"false".into());
    env.insert("CARGO_HOME".into(),repo.join(".cargo-local").display().to_string());
    env.insert("RUSTUP_HOME".into(),repo.join("vault/runtimes/rust/rustup").display().to_string());
    env.insert("RUSTUP_TOOLCHAIN".into(),"1.96.0-x86_64-pc-windows-gnu".into());
    env.insert("RUSTC".into(),tools.join("rustc.exe").display().to_string());
    env.insert("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER".into(),repo.join("vault/toolchains/msys2/ucrt64/bin/gcc.exe").display().to_string());
    let c=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&[],&env).unwrap();
    assert_eq!(c.host,"x86_64-pc-windows-gnu");assert!(c.registry.is_dir());
    let config_dir=root.join(".cargo");std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(config_dir.join("config.toml"),"[build]\ntarget=\"x86_64-pc-windows-msvc\"\ntarget-dir=\"config-target\"\n[target.x86_64-pc-windows-gnu]\nlinker=\"config-linker\"\n").unwrap();
    let mut priority=env.clone();priority.insert("CARGO_BUILD_TARGET".into(),"aarch64-pc-windows-msvc".into());
    priority.insert("CARGO_TARGET_DIR".into(),root.join("env-target").display().to_string());
    let cli_target=root.join("cli-target");
    let flags=vec!["--target=x86_64-pc-windows-gnu".into(),"--target-dir".into(),cli_target.display().to_string()];
    let precedence=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&flags,&priority).unwrap();
    assert_eq!(precedence.requested_target,"x86_64-pc-windows-gnu");assert_eq!(precedence.target_directory,Some(cli_target));
    assert_ne!(precedence.linker.as_deref(),Some("config-linker"));
    let from_env=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&[],&priority).unwrap();
    assert_eq!(from_env.requested_target,"aarch64-pc-windows-msvc");
    let from_config=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&[],&env).unwrap();
    assert_eq!(from_config.requested_target,"x86_64-pc-windows-msvc");
    // Restore only this test's owned configuration before timing/negative cases.
    std::fs::remove_file(config_dir.join("config.toml")).unwrap();
    let missing_home=root.join("missing-native-cargo-home");assert!(!missing_home.exists());
    let mut missing_env=env.clone();missing_env.insert("CARGO_HOME".into(),missing_home.display().to_string());
    let missing=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&[],&missing_env).unwrap();
    assert!(!missing.registry.exists() && !missing_home.exists(),"discovery must not create a competing Cargo store");
    for flags in [vec!["-Fextra"],vec!["-F","extra"],vec!["rustc","--","-C","opt-level=2"]] {
        let args:Vec<_>=flags.into_iter().map(str::to_string).collect();
        let other=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&args,&env).unwrap();
        assert_ne!(c.configuration_sha256,other.configuration_sha256);
        assert_eq!(resolve_cargo_build(&resource(Ecosystem::Rust),&resource(Ecosystem::Rust),&c,&other,Some("input"),Some("input")).class,DecisionClass::Incompatible);
    }
    for key in ["CARGO_PROFILE_DEV_OPT_LEVEL","CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS"] {
        let mut changed=env.clone();changed.insert(key.into(),"2".into());
        let other=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&[],&changed).unwrap();
        assert_ne!(c.configuration_sha256,other.configuration_sha256);
    }
    for flags in [vec!["--release"],vec!["--features","extra"],vec!["--target","x86_64-pc-windows-msvc"]] {
        let flags:Vec<_>=flags.into_iter().map(str::to_string).collect();
        let different=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&flags,&env).unwrap();
        assert_eq!(resolve_cargo_build(&resource(Ecosystem::Rust),&resource(Ecosystem::Rust),&c,&different,Some("input"),Some("input")).class,DecisionClass::Incompatible);
    }
    let mut registry=MemoryVaultRegistry::default();let mut r=resource(Ecosystem::Python);
    r.name="uv".into();r.installation_path=Some(uv.display().to_string());r.resource_kind=ResourceKind::PackageManager;
    registry.register(r.clone()).unwrap();
    let gateway=GatewayResolver::new(&registry).with_vault_root(repo.join("vault"));
    let plain=gateway.build_command(r.resource_id.as_str(),&args).unwrap();
    let (shadow,report)=gateway.build_command_with_shadow(r.resource_id.as_str(),&args);
    let shadow=shadow.unwrap();
    assert_eq!(plain.get_program(),shadow.get_program());assert_eq!(plain.get_args().collect::<Vec<_>>(),shadow.get_args().collect::<Vec<_>>());
    assert_eq!(plain.get_envs().collect::<Vec<_>>(),shadow.get_envs().collect::<Vec<_>>());
    assert!(report.native.is_some());assert_eq!(report.native_decision.as_ref().unwrap().class,DecisionClass::UnknownCompatibility);
    let dist_info=root.join("python-native-default-1/env1/Lib/site-packages/colorama-0.4.6.dist-info");
    let wheel=if dist_info.is_dir(){Some(read_wheel_metadata(&dist_info).unwrap())}else{None};
    let mut timings=Vec::new();
    for _ in 0..5 {
        let u=discover_uv(&uv,Some(&python),&root,&args,&env).unwrap();
        let c=discover_cargo(&tools.join("cargo.exe"),&tools.join("rustc.exe"),&root,&[],&env).unwrap();
        let start=std::time::Instant::now();let _=gateway.build_command(r.resource_id.as_str(),&args).unwrap();let plain=start.elapsed().as_micros();
        let start=std::time::Instant::now();let (_,s)=gateway.build_command_with_shadow(r.resource_id.as_str(),&args);let shadow=start.elapsed().as_micros();
        assert!(s.native.is_some());timings.push(serde_json::json!({"uv_discovery_us":u.duration_micros,"cargo_discovery_us":c.duration_micros,"plain_command_us":plain,"shadow_command_us":shadow}));
    }
    let start=std::time::Instant::now();let build=resource(Ecosystem::Rust);
    for _ in 0..200 {
        assert_eq!(resolve_cargo_build(&build,&build,&c,&c,None,None).class,DecisionClass::UnknownCompatibility);
    }
    let matcher_us=start.elapsed().as_micros();
    std::fs::write(root.join("native-discovery.json"),serde_json::to_vec_pretty(&serde_json::json!({"uv":u,"cargo":c,"shadow":report,"installed_wheel":wheel,"timings":timings,"cargo_precedence":precedence,"matcher_iterations":200,"matcher_total_us":matcher_us})).unwrap()).unwrap();
}
